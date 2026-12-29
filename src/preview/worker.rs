use super::gpu_frame::{MAX_JOINTS, Weight};
use super::{
    gpu::Renderer,
    gpu_frame::{Batch, Frame, Image, Vertex},
};
use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, cast_slice, cast_slice_mut};
use std::{
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const REQUEST: [u8; 4] = *b"VCL6";
const RESPONSE: [u8; 4] = *b"VCR3";
const MAX_RENDER_EDGE: u32 = 4096;
const MAX_TEXTURE_EDGE: u32 = 8192;
const MAX_VERTICES: usize = 2_000_000;
const MAX_BATCHES: usize = 4096;
const MAX_TEXTURES: usize = 512;
const MAX_TEXTURE_BYTES: usize = 1024 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 16 * 1024;
const RENDER_TIMEOUT: Duration = Duration::from_secs(15);

static WORKER: Mutex<Option<Client>> = Mutex::new(None);
const IDLE_GRACE: Duration = Duration::from_secs(5);
static RETIREMENT: Mutex<Retirement> = Mutex::new(Retirement {
    state: ViewerState::Active,
    deadline: None,
    timer: None,
});

#[derive(Default, PartialEq)]
enum ViewerState {
    #[default]
    Active,
    Idle,
    Stopped,
}

#[derive(Default)]
struct Retirement {
    state: ViewerState,
    deadline: Option<Instant>,
    timer: Option<JoinHandle<()>>,
}

impl Retirement {
    fn schedule(&mut self, now: Instant) {
        self.state = ViewerState::Idle;
        self.deadline = Some(now + IDLE_GRACE);
    }

    fn cancel(&mut self) {
        if self.state == ViewerState::Idle {
            self.state = ViewerState::Active;
            self.deadline = None;
        }
    }

    fn take_due(&mut self, now: Instant) -> bool {
        self.deadline.take_if(|deadline| *deadline <= now).is_some()
    }
}

// Never hold the timer lock while waiting for IPC or shutting down a child.
// When both locks are needed, always take WORKER first.
fn requested_worker() -> Result<std::sync::MutexGuard<'static, Option<Client>>> {
    let worker = WORKER
        .lock()
        .map_err(|_| anyhow::anyhow!("GPU preview worker lock is poisoned"))?;
    let mut idle = RETIREMENT.lock().unwrap_or_else(|e| e.into_inner());
    ensure!(
        idle.state != ViewerState::Stopped,
        "GPU preview is shutting down"
    );
    // A queued request can reach IPC after its document has closed, even
    // after the old worker exited. Only a live viewer cancels retirement.
    if idle.state == ViewerState::Idle && idle.deadline.is_none() {
        schedule_retirement(&mut idle);
    }
    Ok(worker)
}

pub fn viewer_active() {
    RETIREMENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cancel();
}

/// Give a quick reopen a chance to reuse the device without blocking GPUI.
pub fn retire_when_idle() {
    let mut idle = RETIREMENT.lock().unwrap_or_else(|e| e.into_inner());
    if idle.state != ViewerState::Stopped {
        schedule_retirement(&mut idle);
    }
}

fn schedule_retirement(idle: &mut Retirement) {
    idle.schedule(Instant::now());
    if idle.timer.is_none() {
        idle.timer = thread::Builder::new()
            .name("preview-retirement".into())
            .spawn(retire_worker)
            .ok();
    }
}

fn retire_worker() {
    loop {
        let deadline = {
            let mut idle = RETIREMENT.lock().unwrap_or_else(|e| e.into_inner());
            if idle.timer.as_ref().map(|t| t.thread().id()) != Some(thread::current().id()) {
                return;
            }
            let Some(deadline) = idle.deadline else {
                idle.timer = None;
                return;
            };
            deadline
        };
        let now = Instant::now();
        if deadline > now {
            thread::park_timeout(deadline - now);
            continue;
        }
        let client = {
            let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
            let mut idle = RETIREMENT.lock().unwrap_or_else(|e| e.into_inner());
            if !idle.take_due(Instant::now()) {
                continue;
            }
            worker.take()
        };
        if let Some(client) = client {
            client.close();
        }
    }
}

#[derive(Clone, Copy, Default)]
struct SceneMemory {
    used: usize,
    restore: Option<usize>,
}

impl SceneMemory {
    fn reusable(self, target_bytes: usize, limit: usize) -> bool {
        // Match fit_budget_reserved: prefer a larger texture over MSAA.
        let minimum = self.used + target_bytes * 3;
        minimum <= limit && self.restore.is_none_or(|extra| minimum + extra > limit)
    }
}

struct Client {
    resident: Option<(u64, usize, usize)>,
    memory: SceneMemory,
    spare: Option<(u64, SceneMemory)>,
    child: Child,
    queue: Option<mpsc::SyncSender<Request>>,
    response: mpsc::Receiver<Result<Output>>,
    io_thread: Option<JoinHandle<()>>,
}

type Output = (Vec<u8>, String);

type Transform = [[f32; 4]; 4];

type Bone = [[f32; 4]; 6];

thread_local! {
    static PRESENT: std::cell::RefCell<(usize,usize,Vec<[f32;5]>)> = const { std::cell::RefCell::new((0,0,Vec::new())) };
}
pub fn present<T>(surface: Option<&gpui::NativeFrame>, render: impl FnOnce() -> T) -> T {
    let old = PRESENT.replace((
        surface.map_or(0, |v| v.handle()),
        surface.map_or(0, |v| v.serial()),
        Vec::new(),
    ));
    let result = render();
    PRESENT.replace(old);
    result
}
pub(super) fn presenting() -> bool {
    PRESENT.with_borrow(|p| p.0 != 0)
}
pub(super) fn overlay(lines: impl Iterator<Item = [glam::Vec2; 2]>, floor: bool) {
    PRESENT.with_borrow_mut(|p| {
        p.2.extend(lines.map(|[a, b]| [a.x, a.y, b.x, b.y, if floor { 1. } else { 0. }]))
    });
}
struct Request {
    second: Option<Frame>,
    surface: (usize, usize, Vec<[f32; 5]>),
    cache: u8,
    target: Option<[u32; 3]>,
    bones: Vec<Bone>,
    weights: Vec<Weight>,
    frame: Option<Frame>,
    transform: Option<Transform>,
    expected: usize,
}

fn process_path() -> Result<PathBuf> {
    #[cfg(test)]
    {
        std::env::var_os("VCLOTH_WORKER_EXE")
            .map(PathBuf::from)
            .context("Set VCLOTH_WORKER_EXE to test the isolated GPU worker")
    }
    #[cfg(not(test))]
    {
        Ok(std::env::current_exe()?)
    }
}

// One outstanding request per worker. The response pipe publishes the completed
// copy, and the next command cannot arrive until the client has copied it out.
const SHARED_BYTES: usize = 2048 * 2048 * 4;
struct SharedFrame(windows::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS);
// The creating thread transfers sole ownership to the IPC thread.
unsafe impl Send for SharedFrame {}
impl SharedFrame {
    fn open(name: &str, create: bool) -> Option<Self> {
        use windows::Win32::{Foundation::*, System::Memory::*};
        let name = windows::core::HSTRING::from(name);
        unsafe {
            let handle = if create {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    SHARED_BYTES as u32,
                    &name,
                )
            } else {
                OpenFileMappingW(FILE_MAP_WRITE.0, false, &name)
            }
            .ok()?;
            let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, SHARED_BYTES);
            let _ = CloseHandle(handle);
            (!view.Value.is_null()).then_some(Self(view))
        }
    }
}
impl Drop for SharedFrame {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Memory::UnmapViewOfFile(self.0);
        }
    }
}
impl Client {
    fn start() -> Result<Self> {
        let mut command = Command::new(process_path()?);
        command
            .arg("--render-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let name = format!("Local\\vcloth-{}", uuid::Uuid::new_v4());
        command.env_remove("VCLOTH_FRAME_MAP");
        let shared = SharedFrame::open(&name, true);
        if shared.is_some() {
            command.env("VCLOTH_FRAME_MAP", name);
        }
        // There is exactly one outstanding render. Reuse both one-slot queues
        // across frames. Any failed exchange (including timeout) retires Client.
        let (sender, receiver) = mpsc::sync_channel::<Request>(1);
        let (result, response) = mpsc::sync_channel(1);
        let mut client = Self {
            memory: SceneMemory::default(),
            spare: None,
            resident: None,
            child: command.spawn().context("Starting GPU preview worker")?,
            queue: None,
            response,
            io_thread: None,
        };
        let stdin = client
            .child
            .stdin
            .take()
            .context("GPU worker input pipe is missing")?;
        let stdout = client
            .child
            .stdout
            .take()
            .context("GPU worker output pipe is missing")?;
        let io_thread = thread::Builder::new()
            .name("gpu-preview-ipc".into())
            .spawn(move || {
                let mut writer = BufWriter::new(stdin);
                let mut reader = BufReader::new(stdout);
                let mut textures = Vec::new();
                while let Ok(request) = receiver.recv() {
                    let output = exchange(
                        &mut writer,
                        &mut reader,
                        request,
                        &mut textures,
                        shared.as_ref(),
                    );
                    let failed = output.is_err();
                    if result.send(output).is_err() || failed {
                        break;
                    }
                }
            })
            .context("Starting GPU preview IPC thread")?;
        client.queue = Some(sender);
        client.io_thread = Some(io_thread);
        Ok(client)
    }

    fn close(mut self) {
        self.queue.take();
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                _ => break,
            }
        }
        // Drop reaps the child, forcibly stopping it if it ignored pipe EOF.
    }

    fn render(&mut self, request: Request) -> Result<Output> {
        self.queue
            .as_ref()
            .context("GPU preview worker is closed")?
            .send(request)
            .map_err(|_| anyhow::anyhow!("GPU preview worker disconnected"))?;
        match self.response.recv_timeout(RENDER_TIMEOUT) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => anyhow::bail!("GPU preview worker timed out"),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                anyhow::bail!("GPU preview worker disconnected")
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.queue.take();
        // Terminate first to unblock either half of the pipe even after a worker hang.
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(handle) = self.io_thread.take() {
            let _ = handle.join();
        }
    }
}

pub(super) fn render(frame: Frame) -> Result<Output> {
    validate(&frame)?;
    let mut worker = requested_worker()?;
    render_with(&mut worker, frame)
}

fn render_with(worker: &mut Option<Client>, frame: Frame) -> Result<Output> {
    render_batch(worker, frame, None)
}
pub(super) fn render_pair(first: Frame, second: Frame) -> Result<Output> {
    validate(&first)?;
    validate(&second)?;
    let mut worker = requested_worker()?;
    render_batch(&mut worker, first, Some(second))
}
fn render_batch(
    worker: &mut Option<Client>,
    frame: Frame,
    second: Option<Frame>,
) -> Result<Output> {
    let count = if second.is_some() { 2 } else { 1 };
    if worker.is_none() {
        *worker = Some(Client::start()?);
    }
    let client = worker.as_mut().unwrap();
    client.resident = None;
    client.spare = None;
    let expected = rgba_bytes(frame.width, frame.height, MAX_RENDER_EDGE)? * count;
    let output = client.render(Request {
        second,
        surface: Default::default(),
        cache: b'D',
        target: None,
        frame: Some(frame),
        transform: None,
        bones: Vec::new(),
        weights: Vec::new(),
        expected,
    });
    if output.is_err() {
        worker.take();
    }
    output
}

pub(super) fn orbit(
    target: [u32; 4],
    id: u64,
    transform: Transform,
    build: impl FnOnce() -> Result<(Frame, Option<usize>)>,
) -> Result<Output> {
    let mut worker = requested_worker()?;
    resident_with(&mut worker, id, transform, Vec::new(), Some(target), || {
        let (frame, restore) = build()?;
        Ok((frame, Vec::new(), restore))
    })
}

#[cfg(test)]
fn orbit_with(
    worker: &mut Option<Client>,
    id: u64,
    transform: Transform,
    build: impl FnOnce() -> Result<Frame>,
) -> Result<Output> {
    resident_with(worker, id, transform, Vec::new(), None, || {
        Ok((build()?, Vec::new(), None))
    })
}

pub(super) fn skinned(
    id: u64,
    transform: Transform,
    bones: Vec<Bone>,
    build: impl FnOnce() -> Result<(Frame, Vec<Weight>)>,
) -> Result<Output> {
    validate_bones(&bones)?;
    let mut worker = requested_worker()?;
    resident_with(&mut worker, id, transform, bones, None, || {
        let (frame, weights) = build()?;
        Ok((frame, weights, None))
    })
}

fn resident_with(
    worker: &mut Option<Client>,
    id: u64,
    transform: Transform,
    bones: Vec<Bone>,
    target: Option<[u32; 4]>,
    build: impl FnOnce() -> Result<(Frame, Vec<Weight>, Option<usize>)>,
) -> Result<Output> {
    validate_transform(&transform)?;
    if worker.is_none() {
        *worker = Some(Client::start()?);
    }
    let client = worker.as_mut().unwrap();
    let count = bones.len();
    let mut resize = None;
    let mut cached = client.resident;
    // No spare means there is nothing for the worker to discard. Sending D
    // on every camera tick would reset its empty StaticScene repeatedly.
    let mut cache = if client.spare.is_some() { b'D' } else { b'H' };
    let mut spare = None;
    let mut memory = client.memory;
    if let Some([w, h, mut ms, budget]) = target {
        let bytes = rgba_bytes(w, h, MAX_RENDER_EDGE)?;
        let limit = (budget as usize) << 20;
        let cost = |n: u32| bytes * (2 * n as usize + if n > 1 { 2 } else { 1 });
        let swap = client.spare.filter(|(key, _)| *key == id);
        if let Some((_, size)) = swap {
            memory = size;
            cached = Some((id, bytes, 0));
        }
        while ms > 1 && memory.used + cost(ms) > limit {
            ms /= 2;
        }
        if !memory.reusable(bytes, limit) {
            cached = None;
        }
        if cached.is_some_and(|(key, _, n)| key == id && n == count) {
            if swap.is_some()
                && (client.memory.used > 64 << 20
                    || client.memory.used + memory.used + cost(ms) > limit)
            {
                cache = b'Y';
            } else if swap.is_some() {
                cache = b'X';
                if let Some((key, _, 0)) = client.resident {
                    spare = Some((key, client.memory));
                }
            } else if let Some((key, size)) = client.spare
                && size.used + memory.used + cost(ms) <= limit
            {
                cache = b'H';
                spare = Some((key, size));
            }
            resize = Some([w, h, ms]);
            cached = Some((id, bytes, count));
        }
    }
    let (frame, expected, weights) = match cached {
        Some((key, bytes, n)) if key == id && n == count => (None, bytes, Vec::new()),
        _ => {
            let (frame, weights, restore) = build()?;
            if count != 0 {
                validate_weights(&weights, frame.vertices.len(), count)?;
            }
            validate(&frame)?;
            let expected = rgba_bytes(frame.width, frame.height, MAX_RENDER_EDGE)?;
            memory = SceneMemory {
                used: frame.estimated_bytes(1) - expected * 3,
                restore,
            };
            if let Some([_, _, _, budget]) = target
                && let Some((key, _, 0)) = client.resident
                && key != id
                && client.memory.used <= 64 << 20
                && client.memory.used + frame.estimated_bytes(frame.samples)
                    <= (budget as usize) << 20
            {
                cache = b'K';
                spare = Some((key, client.memory));
            }
            (Some(frame), expected, weights)
        }
    };
    let output = client.render(Request {
        second: None,
        surface: PRESENT.take(),
        cache,
        target: resize,
        frame,
        transform: Some(transform),
        bones,
        weights,
        expected,
    });
    if output.is_ok() {
        client.spare = spare;
        client.memory = memory;
        client.resident = Some((id, expected, count));
    } else {
        worker.take();
    }
    output
}

fn validate_bones(bones: &[Bone]) -> Result<()> {
    ensure!(
        (1..=MAX_JOINTS).contains(&bones.len())
            && bones.iter().flatten().flatten().all(|v| v.is_finite()),
        "Invalid skinning palette"
    );
    Ok(())
}

fn validate_weights(weights: &[Weight], vertices: usize, count: usize) -> Result<()> {
    ensure!(
        weights.len() == vertices && vertices <= MAX_VERTICES,
        "Invalid GPU skinning stream length"
    );
    ensure!(
        weights.iter().all(|w| w.valid(count)),
        "Invalid GPU skinning joint"
    );
    Ok(())
}

// S precedes either an O upload or an R camera update. The palette varies
// per pose. Only O includes the vertex weights after the ordinary frame.
fn read_palette(reader: &mut impl BufRead) -> Result<Vec<Bone>> {
    if reader.fill_buf()?.first() != Some(&b'S') {
        return Ok(Vec::new());
    }
    reader.consume(1);
    let count = read_u32(reader)? as usize;
    ensure!((1..=MAX_JOINTS).contains(&count), "Invalid GPU bone count");
    let bones = read_pod(reader, count)?;
    validate_bones(&bones)?;
    Ok(bones)
}

fn read_weights(reader: &mut impl Read, vertices: usize, count: usize) -> Result<Vec<Weight>> {
    let n = read_u32(reader)? as usize;
    ensure!(
        n == vertices && n <= MAX_VERTICES,
        "Invalid GPU weight count"
    );
    let weights = read_pod(reader, n)?;
    validate_weights(&weights, vertices, count)?;
    Ok(weights)
}

fn validate_transform(transform: &Transform) -> Result<()> {
    ensure!(
        transform.iter().flatten().all(|x| x.is_finite()),
        "Invalid GPU camera transform"
    );
    Ok(())
}

// A regular VCL6 packet remains self-contained. O prefixes a new resident
// scene, while R carries only a camera update for the last resident scene.
fn read_camera(reader: &mut impl BufRead) -> Result<Option<(Transform, bool)>> {
    let Some(&tag @ (b'O' | b'R')) = reader.fill_buf()?.first() else {
        return Ok(None);
    };
    reader.consume(1);
    let mut transform = Transform::default();
    reader.read_exact(bytemuck::bytes_of_mut(&mut transform))?;
    validate_transform(&transform)?;
    Ok(Some((transform, tag == b'R')))
}

/// Hold an idle device while Open is on screen. Dialog cancellation and
/// failed loads must restore retirement even if no viewer is ever mounted.
pub struct PickerWarmup(Option<JoinHandle<()>>);

impl Drop for PickerWarmup {
    fn drop(&mut self) {
        if let Some(startup) = self.0.take() {
            let _ = startup.join();
        }
        retire_when_idle();
    }
}

pub fn warm_for_picker() -> Option<PickerWarmup> {
    let mut idle = RETIREMENT.lock().unwrap_or_else(|e| e.into_inner());
    if idle.state != ViewerState::Idle {
        return None;
    }
    idle.cancel();
    drop(idle);
    // Start the device alongside the native dialog, even on a slow driver.
    let startup = thread::Builder::new()
        .name("preview-warmup".into())
        .spawn(warm_up)
        .ok();
    Some(PickerWarmup(startup))
}

/// Run alongside GPUI startup. A failed launch leaves the normal lazy retry intact.
pub fn warm_up() {
    if let Ok(mut worker) = WORKER.try_lock()
        && worker.is_none()
        && RETIREMENT.lock().unwrap_or_else(|e| e.into_inner()).state != ViewerState::Stopped
    {
        *worker = Client::start().ok();
    }
}

pub fn shutdown() {
    let timer = {
        let mut idle = RETIREMENT.lock().unwrap_or_else(|e| e.into_inner());
        idle.cancel();
        // Tests also use shutdown to reset the shared device between cases.
        if !cfg!(test) {
            idle.state = ViewerState::Stopped;
        }
        idle.timer.take()
    };
    if let Some(timer) = timer {
        timer.thread().unpark();
        let _ = timer.join();
    }
    let client = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(client) = client {
        client.close();
    }
}

// After upload the renderer owns the vertex buffer and material bindings.
// Keep draw ranges, target settings and a fixed cost for future resize reports.
struct ResidentFrame {
    frame: Frame,
    static_bytes: usize,
}

impl ResidentFrame {
    fn uploaded(mut frame: Frame, skinned: bool, history: &mut Vec<Image>) -> Self {
        let skin = if skinned { frame.skin_bytes() } else { 0 };
        let bytes = frame.estimated_bytes(1) + skin;
        frame.vertices = Vec::new();
        *history = std::mem::take(&mut frame.textures);
        Self {
            static_bytes: bytes - frame.estimated_bytes(1),
            frame,
        }
    }

    fn estimated_bytes(&self, samples: u32) -> usize {
        self.static_bytes + self.frame.estimated_bytes(samples)
    }
}

pub fn serve() -> Result<()> {
    let mut shared = std::env::var("VCLOTH_FRAME_MAP")
        .ok()
        .and_then(|name| SharedFrame::open(&name, false));
    let mut reader = BufReader::new(io::stdin().lock());
    let mut writer = BufWriter::new(io::stdout().lock());
    // Compile shaders while the editor loads its first document. Keep device
    // failures for the first response so the editor can explain CPU fallback.
    let mut renderer = Renderer::new();
    let mut textures = Vec::new();
    let mut resident: Option<ResidentFrame> = None;
    let mut spare = None;
    let mut saved = super::gpu::StaticScene::default();
    let mut bone_count = 0;
    let profiling = std::env::var_os("VCLOTH_PROFILE").is_some();
    let mut previous_label = None;
    while !reader.fill_buf()?.is_empty() {
        let mut delivered = 0;
        let mut replacing = false;
        let result = (|| -> Result<Output> {
            let pair = reader.fill_buf()?.first() == Some(&b'P');
            if pair {
                reader.consume(1);
            }
            let start = profiling.then(Instant::now);
            let mut handle = 0;
            let mut serial = 0;
            let mut lines = Vec::<[f32; 5]>::new();
            if reader.fill_buf()?.first() == Some(&b'G') {
                reader.consume(1);
                let mut raw = [0; 8];
                reader.read_exact(&mut raw)?;
                handle = u64::from_le_bytes(raw) as usize;
                reader.read_exact(&mut raw)?;
                serial = u64::from_le_bytes(raw);
                let count = read_u32(&mut reader)? as usize;
                ensure!(handle != 0 && count <= 16384, "Invalid surface request");
                lines.resize(count, [0.; 5]);
                reader.read_exact(cast_slice_mut(&mut lines))?;
                ensure!(
                    lines.iter().flatten().all(|x| x.is_finite()),
                    "Invalid overlay"
                );
            }
            // K parks the old scene, X swaps it back, D releases the spare.
            // Delta texture history tracks the last full packet independently.
            if let Some(&op @ (b'K' | b'X' | b'Y' | b'D')) = reader.fill_buf()?.first() {
                replacing = op == b'K';
                reader.consume(1);
                if op != b'X' && op != b'Y' {
                    spare = None;
                    // K can reuse matching resources from the evicted spare.
                    if !replacing {
                        saved = Default::default();
                    }
                }
                if op != b'D' {
                    ensure!(bone_count == 0, "Cannot swap a skinned scene");
                    std::mem::swap(&mut spare, &mut resident);
                    if let Ok(gpu) = renderer.as_mut() {
                        gpu.swap_scene(&mut saved);
                    }
                    if op == b'Y' {
                        spare = None;
                        saved = Default::default();
                    }
                }
            }
            let target = if reader.fill_buf()?.first() == Some(&b'T') {
                reader.consume(1);
                let w = read_u32(&mut reader)?;
                let h = read_u32(&mut reader)?;
                let ms = read_u32(&mut reader)?;
                rgba_bytes(w, h, MAX_RENDER_EDGE)?;
                ensure!(matches!(ms, 1 | 2 | 4), "Invalid target samples");
                Some((w, h, ms))
            } else {
                None
            };
            let bones = read_palette(&mut reader)?;
            let camera = read_camera(&mut reader)?;
            ensure!(
                bones.is_empty() || camera.is_some(),
                "Missing skinning camera"
            );
            // Resident updates use the immutable D3D buffer from the first upload.
            let mut weights = Vec::new();
            let mut cached_bytes = 0;
            let frame = if matches!(camera, Some((_, true))) {
                ensure!(
                    bone_count == bones.len(),
                    "Resident skinning palette mismatch"
                );
                let cached = resident.take().context("No resident GPU scene")?;
                cached_bytes = cached.static_bytes;
                let mut frame = cached.frame;
                if let Some((w, h, ms)) = target {
                    frame.width = w;
                    frame.height = h;
                    frame.samples = ms;
                }
                frame
            } else {
                resident = None;
                let frame = read_frame_delta(&mut reader, &mut textures)?;
                bone_count = bones.len();
                if bone_count != 0 {
                    weights = read_weights(&mut reader, frame.vertices.len(), bone_count)?;
                }
                frame
            };
            let renderer = renderer
                .as_mut()
                .map_err(|error| anyhow::anyhow!("{error:#}"))?;
            if replacing {
                renderer.prepare_replacement(&frame, &saved);
            }
            if handle != 0 {
                ensure!(
                    camera.is_some() && frame.samples == 1,
                    "Invalid presentation frame"
                );
                renderer.set_surface(handle, serial, lines)?;
            }
            let bytes = rgba_bytes(frame.width, frame.height, MAX_RENDER_EDGE)?;
            ensure!(
                !pair || (camera.is_none() && handle == 0 && bytes <= SHARED_BYTES / 2),
                "Invalid batch"
            );
            let length = bytes * if pair { 2 } else { 1 };
            let direct = handle == 0 && shared.is_some() && length <= SHARED_BYTES;
            if direct || pair {
                renderer.defer_copy();
            }
            let prepared = start.map(|t| t.elapsed());
            let mut pixels = match camera {
                Some((transform, reuse)) if !bones.is_empty() => {
                    renderer.render_skinned(&frame, transform, reuse, &weights, &bones)?
                }
                Some((transform, reuse)) => renderer.render_orbit(&frame, transform, reuse)?,
                None => renderer.render(&frame)?,
            };
            let mut frame = frame;
            if pair {
                renderer.rotate_staging()?;
                textures = frame.textures;
                let next = read_frame_delta(&mut reader, &mut textures)?;
                ensure!(
                    (next.width, next.height, next.samples)
                        == (frame.width, frame.height, frame.samples),
                    "Mismatched batch targets"
                );
                renderer.render(&next)?;
                frame = next;
            }
            if direct {
                // Only the worker writes this mapping. The response publishes it to the waiting client.
                let view = shared.as_mut().unwrap();
                let dest =
                    unsafe { std::slice::from_raw_parts_mut(view.0.Value.cast::<u8>(), length) };
                renderer.finish_copy(dest, pair)?;
                delivered = length;
            } else if pair {
                pixels.resize(length, 0);
                renderer.finish_copy(&mut pixels, true)?;
            }
            ensure!(
                pixels.len() + delivered == if handle != 0 { 0 } else { length },
                "Unexpected GPU output size"
            );
            let samples = renderer.samples();
            let used = if let Some((_, reuse)) = camera {
                let cached = if reuse {
                    ResidentFrame {
                        frame,
                        static_bytes: cached_bytes,
                    }
                } else {
                    ResidentFrame::uploaded(frame, bone_count != 0, &mut textures)
                };
                let used = cached.estimated_bytes(samples);
                resident = Some(cached);
                used
            } else {
                let used = frame.estimated_bytes(samples);
                textures = frame.textures;
                used
            };
            let mib = used.div_ceil(1 << 20);
            // The adapter is fixed for this worker's lifetime.
            let key = (samples, mib);
            if !matches!(&previous_label, Some((old, _)) if *old == key) {
                previous_label = Some((
                    key,
                    format!("{} · {samples}× · ~{mib} MiB", renderer.name()),
                ));
            }
            let mut label = previous_label.as_ref().unwrap().1.clone();
            if let (Some(start), Some(prepared)) = (start, prepared) {
                label.push_str(&format!(
                    " prepare_us={} draw_us={} reused={}",
                    prepared.as_micros(),
                    start.elapsed().saturating_sub(prepared).as_micros(),
                    matches!(camera, Some((_, true)))
                ));
            }
            Ok((pixels, label))
        })();
        let failed = result.is_err();
        let pixels = respond(&mut writer, result, if failed { 0 } else { delivered })?;
        writer.flush()?;
        if failed {
            break;
        }
        if let Ok(renderer) = renderer.as_mut() {
            renderer.recycle_readback(pixels);
        }
    }
    Ok(())
}

fn exchange(
    writer: &mut impl Write,
    reader: &mut impl Read,
    request: Request,
    textures: &mut Vec<Image>,
    shared: Option<&SharedFrame>,
) -> Result<Output> {
    let Request {
        second,
        surface: (handle, serial, lines),
        cache,
        target,
        bones,
        weights,
        frame,
        transform,
        expected,
    } = request;
    if second.is_some() {
        writer.write_all(b"P")?;
    }
    if handle != 0 {
        writer.write_all(b"G")?;
        writer.write_all(&(handle as u64).to_le_bytes())?;
        writer.write_all(&(serial as u64).to_le_bytes())?;
        write_u32(writer, lines.len().try_into()?)?;
        writer.write_all(cast_slice(&lines))?;
    }
    if cache != b'H' {
        writer.write_all(&[cache])?;
    }
    if let Some(target) = target {
        writer.write_all(b"T")?;
        for v in target {
            write_u32(writer, v)?;
        }
    }
    if !bones.is_empty() {
        writer.write_all(b"S")?;
        write_u32(writer, bones.len() as u32)?;
        writer.write_all(cast_slice(&bones))?;
    }
    if let Some(matrix) = transform {
        writer.write_all(if frame.is_some() { b"O" } else { b"R" })?;
        writer.write_all(bytemuck::bytes_of(&matrix))?;
    }
    if let Some(frame) = frame {
        write_frame_delta(writer, &frame, textures).context("Sending the GPU preview frame")?;
        if !bones.is_empty() {
            write_u32(writer, weights.len() as u32)?;
            writer.write_all(cast_slice(&weights))?;
        }
        *textures = frame.textures;
        if let Some(next) = second {
            write_frame_delta(writer, &next, textures)?;
            *textures = next.textures;
        }
    }
    writer.flush()?;
    receive(reader, if handle == 0 { expected } else { 0 }, shared)
        .context("Reading the GPU preview worker response")
}

fn rgba_bytes(width: u32, height: u32, limit: u32) -> Result<usize> {
    ensure!(
        (1..=limit).contains(&width) && (1..=limit).contains(&height),
        "Invalid GPU image dimensions"
    );
    Ok(width as usize * height as usize * 4)
}

fn validate(frame: &Frame) -> Result<()> {
    ensure!(matches!(frame.samples, 1 | 2 | 4), "Invalid sample count");
    rgba_bytes(frame.width, frame.height, MAX_RENDER_EDGE)?;
    ensure!(
        frame.vertices.len() <= MAX_VERTICES
            && frame.batches.len() <= MAX_BATCHES
            && frame.textures.len() <= MAX_TEXTURES,
        "GPU frame exceeds preview limits"
    );
    validate_batches(frame.vertices.len(), frame.textures.len(), &frame.batches)?;
    let mut remaining = MAX_TEXTURE_BYTES;
    for image in &frame.textures {
        let size = image.transfer_bytes()?;
        remaining = remaining
            .checked_sub(size)
            .context("GPU textures exceed preview budget")?;
    }
    Ok(())
}

fn validate_batches(vertices: usize, textures: usize, batches: &[Batch]) -> Result<()> {
    let mut end = 0usize;
    for batch in batches {
        let first = batch.first as usize;
        let count = batch.count as usize;
        ensure!(
            first >= end
                && first.is_multiple_of(3)
                && count > 0
                && count.is_multiple_of(3)
                && first + count <= vertices
                && (batch.texture as usize) < textures
                && [batch.normal, batch.specular]
                    .into_iter()
                    .all(|i| i == u32::MAX || (i as usize) < textures),
            "Invalid GPU batch"
        );
        end = first + count;
    }
    Ok(())
}

fn read_u32(reader: &mut impl Read) -> Result<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn write_u32(writer: &mut impl Write, value: u32) -> Result<()> {
    writer.write_all(&value.to_le_bytes())?;
    Ok(())
}

fn read_bytes(reader: &mut impl Read, length: usize) -> Result<Vec<u8>> {
    let mut data = vec![0; length];
    reader.read_exact(&mut data)?;
    Ok(data)
}

fn read_pod<T: Pod>(reader: &mut impl Read, count: usize) -> Result<Vec<T>> {
    let mut data = vec![T::zeroed(); count];
    reader.read_exact(cast_slice_mut(&mut data))?;
    Ok(data)
}

// Keep triangle boundaries aligned. Each block is independently decodable
// and bounded, even when a scene switches materials on every face.
const BLOCK: usize = 192;

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Geometry {
    position: [f32; 3],
    uv: [f32; 2],
    normal: [f32; 3],
}

fn shared_fields(mut vertex: Vertex) -> Vertex {
    vertex.position = [0.; 3];
    vertex.uv = [0.; 2];
    vertex.normal = [0.; 3];
    vertex
}

// A normal-mapped triangle shares its tangent basis across all three corners.
type Basis = [[f32; 3]; 2];

// Compare shared attribute bytes in place. Keep signed zero bit-exact on the wire.
fn same_attributes(a: &Vertex, b: &Vertex, per_triangle_basis: bool) -> bool {
    use std::mem::offset_of;
    let start = offset_of!(Vertex, diffuse);
    let end = offset_of!(Vertex, normal);
    let tail = if per_triangle_basis {
        offset_of!(Vertex, key)
    } else {
        offset_of!(Vertex, tangent)
    };
    let (a, b) = (bytemuck::bytes_of(a), bytemuck::bytes_of(b));
    a[start..end] == b[start..end] && a[tail..] == b[tail..]
}

fn triangle_bases(block: &[Vertex], bases: &mut [Basis]) -> bool {
    if block.len() < 3 || !block.len().is_multiple_of(3) {
        return false;
    }
    let common = &block[0];
    for (tri, basis) in block.as_chunks::<3>().0.iter().zip(bases) {
        *basis = [tri[0].tangent, tri[0].bitangent];
        for v in tri {
            if !same_attributes(v, common, true)
                || bytemuck::bytes_of(&[v.tangent, v.bitangent]) != bytemuck::bytes_of(basis)
            {
                return false;
            }
        }
    }
    true
}

fn write_vertices(writer: &mut impl Write, vertices: &[Vertex]) -> Result<()> {
    let mut geometry = [Geometry::default(); BLOCK];
    for block in vertices.chunks(BLOCK) {
        let shared = shared_fields(block[0]);
        let compact = block.len() > 1
            && block
                .iter()
                .skip(1)
                .all(|v| same_attributes(v, &shared, false));
        let mut bases = [[[0.; 3]; 2]; BLOCK / 3];
        let mode = if compact {
            1
        } else if triangle_bases(block, &mut bases) {
            2
        } else {
            0
        };
        writer.write_all(&[mode])?;
        if mode != 0 {
            for (out, v) in geometry.iter_mut().zip(block) {
                *out = Geometry {
                    position: v.position,
                    uv: v.uv,
                    normal: v.normal,
                };
            }
            writer.write_all(bytemuck::bytes_of(&shared))?;
            writer.write_all(cast_slice(&geometry[..block.len()]))?;
            if mode == 2 {
                writer.write_all(cast_slice(&bases[..block.len() / 3]))?;
            }
        } else {
            writer.write_all(cast_slice(block))?;
        }
    }
    Ok(())
}

fn read_vertices(reader: &mut impl Read, count: usize) -> Result<Vec<Vertex>> {
    ensure!(count <= MAX_VERTICES, "GPU vertex limit");
    let mut vertices = Vec::with_capacity(count);
    let mut geometry = [Geometry::default(); BLOCK];
    while vertices.len() < count {
        let start = vertices.len();
        let n = (count - start).min(BLOCK);
        let mut mode = [0];
        reader.read_exact(&mut mode)?;
        match mode[0] {
            0 => {
                vertices.resize(start + n, Vertex::default());
                reader.read_exact(cast_slice_mut(&mut vertices[start..]))?;
            }
            1 | 2 => {
                let mut shared = Vertex::default();
                reader.read_exact(bytemuck::bytes_of_mut(&mut shared))?;
                reader.read_exact(cast_slice_mut(&mut geometry[..n]))?;
                let mut bases = [[[0.; 3]; 2]; BLOCK / 3];
                if mode[0] == 2 {
                    ensure!(n.is_multiple_of(3), "Incomplete GPU triangle");
                    reader.read_exact(cast_slice_mut(&mut bases[..n / 3]))?;
                }
                vertices.extend(geometry[..n].iter().enumerate().map(|(i, v)| {
                    if mode[0] == 2 {
                        [shared.tangent, shared.bitangent] = bases[i / 3];
                    }
                    Vertex {
                        position: v.position,
                        uv: v.uv,
                        normal: v.normal,
                        ..shared
                    }
                }));
            }
            _ => anyhow::bail!("Invalid GPU vertex block"),
        }
        // Check the freshly decoded block while it is still in CPU cache.
        ensure!(
            super::gpu::finite_vertices(&vertices[start..]),
            "Non-finite GPU vertex"
        );
    }
    Ok(vertices)
}

#[cfg(test)]
fn write_frame(writer: &mut impl Write, frame: &Frame) -> Result<()> {
    write_frame_delta(writer, frame, &[])
}

fn write_frame_delta(writer: &mut impl Write, frame: &Frame, previous: &[Image]) -> Result<()> {
    writer.write_all(&REQUEST)?;
    for value in [
        frame.width,
        frame.height,
        frame.vertices.len() as u32,
        frame.batches.len() as u32,
        frame.textures.len() as u32,
        frame.samples,
    ] {
        write_u32(writer, value)?;
    }
    write_vertices(writer, &frame.vertices)?;
    writer.write_all(cast_slice(&frame.batches))?;
    for (index, image) in frame.textures.iter().enumerate() {
        // Zero reuses the slot. Otherwise the count includes the base
        // image, keeping one-level VCL6 messages unchanged.
        let unchanged = previous.get(index) == Some(image);
        write_u32(
            writer,
            if unchanged {
                0
            } else {
                image.levels.len() as u32 + 1
            },
        )?;
        write_u32(writer, image.width)?;
        write_u32(writer, image.height)?;
        if !unchanged {
            writer.write_all(&image.rgba)?;
            for pixels in &image.levels {
                writer.write_all(pixels)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
fn read_frame(reader: &mut impl Read) -> Result<Frame> {
    read_frame_delta(reader, &mut Vec::new())
}

fn read_frame_delta(reader: &mut impl Read, previous: &mut Vec<Image>) -> Result<Frame> {
    let mut magic = [0; 4];
    reader.read_exact(&mut magic)?;
    ensure!(magic == REQUEST, "Invalid GPU request marker");
    let width = read_u32(reader)?;
    let height = read_u32(reader)?;
    rgba_bytes(width, height, MAX_RENDER_EDGE)?;
    let vertex_count = read_u32(reader)? as usize;
    let batch_count = read_u32(reader)? as usize;
    let texture_count = read_u32(reader)? as usize;
    let samples = read_u32(reader)?;
    ensure!(matches!(samples, 1 | 2 | 4), "Invalid sample count");
    ensure!(
        vertex_count <= MAX_VERTICES && batch_count <= MAX_BATCHES && texture_count <= MAX_TEXTURES,
        "GPU frame exceeds preview limits"
    );
    let vertices = read_vertices(reader, vertex_count)?;
    let batches: Vec<Batch> = read_pod(reader, batch_count)?;
    validate_batches(vertex_count, texture_count, &batches)?;
    let mut textures = Vec::with_capacity(texture_count);
    let mut remaining = MAX_TEXTURE_BYTES;
    let mut previous = std::mem::take(previous).into_iter();
    for _ in 0..texture_count {
        let kind = read_u32(reader)?;
        let old = previous.next();
        let width = read_u32(reader)?;
        let height = read_u32(reader)?;
        let size = rgba_bytes(width, height, MAX_TEXTURE_EDGE)?;
        ensure!(
            kind <= 1 + width.max(height).ilog2(),
            "Invalid GPU mip count"
        );
        let image = if kind == 0 {
            let old = old.context("Missing GPU texture for reuse")?;
            ensure!(
                old.width == width && old.height == height,
                "Invalid GPU texture reuse dimensions"
            );
            remaining = remaining
                .checked_sub(old.transfer_bytes()?)
                .context("GPU textures exceed preview budget")?;
            old
        } else {
            let mut read_level = |bytes| -> Result<std::sync::Arc<Vec<u8>>> {
                remaining = remaining
                    .checked_sub(bytes)
                    .context("GPU textures exceed preview budget")?;
                Ok(read_bytes(reader, bytes)?.into())
            };
            let rgba = read_level(size)?;
            let mut levels = Vec::new();
            for i in 1..kind {
                levels.push(read_level(
                    ((width >> i).max(1) * (height >> i).max(1) * 4) as usize,
                )?);
            }
            Image {
                width,
                height,
                rgba,
                levels,
            }
        };
        textures.push(image);
    }
    Ok(Frame {
        samples,
        width,
        height,
        vertices,
        batches,
        textures,
    })
}

#[cfg(test)]
fn write_response(writer: &mut impl Write, result: Result<Output>) -> Result<Vec<u8>> {
    respond(writer, result, 0)
}
fn respond(writer: &mut impl Write, result: Result<Output>, delivered: usize) -> Result<Vec<u8>> {
    writer.write_all(&RESPONSE)?;
    let (kind, message, pixels) = match result {
        Ok((pixels, adapter)) => (0, adapter, pixels),
        Err(error) => (1, format!("{error:#}"), Vec::new()),
    };
    let message = message.as_bytes();
    let length = message.len().min(MAX_TEXT_BYTES);
    write_u32(writer, if delivered > 0 { 2 } else { kind })?;
    write_u32(writer, length as u32)?;
    write_u32(writer, (pixels.len() + delivered) as u32)?;
    writer.write_all(&message[..length])?;
    if delivered == 0 {
        writer.write_all(&pixels)?;
    }
    Ok(pixels)
}

#[cfg(test)]
fn read_response(reader: &mut impl Read, expected: usize) -> Result<Output> {
    receive(reader, expected, None)
}
fn receive(
    reader: &mut impl Read,
    expected: usize,
    shared: Option<&SharedFrame>,
) -> Result<Output> {
    let mut magic = [0; 4];
    reader.read_exact(&mut magic)?;
    ensure!(magic == RESPONSE, "Invalid GPU response marker");
    let kind = read_u32(reader)?;
    let length = read_u32(reader)? as usize;
    let size = read_u32(reader)? as usize;
    ensure!(
        length <= MAX_TEXT_BYTES,
        "GPU worker response message is oversized"
    );
    match kind {
        0 | 2 => ensure!(
            size == expected,
            "GPU worker response has invalid pixel size"
        ),
        1 => ensure!(size == 0, "GPU worker error response contains pixels"),
        _ => anyhow::bail!("Invalid GPU worker response type"),
    }
    let message = String::from_utf8(read_bytes(reader, length)?)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());
    if kind == 2 {
        let view = shared
            .filter(|_| size <= SHARED_BYTES)
            .context("Invalid shared frame")?;
        let mut pixels = Vec::<u8>::with_capacity(size);
        unsafe {
            std::ptr::copy_nonoverlapping(view.0.Value.cast(), pixels.as_mut_ptr(), size);
            pixels.set_len(size);
        }
        return Ok((pixels, message));
    }
    ensure!(kind == 0, "{message}");
    Ok((read_bytes(reader, size)?, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retirement_respects_reopens_and_repeated_closes() {
        let mut idle = Retirement::default();
        let start = Instant::now();
        idle.schedule(start);
        assert!(!idle.take_due(start + Duration::from_secs(4)));
        idle.schedule(start + Duration::from_secs(1));
        assert!(!idle.take_due(start + IDLE_GRACE));
        assert!(idle.take_due(start + Duration::from_secs(6)));
        assert!(!idle.take_due(start + Duration::from_secs(7)));
        assert!(idle.state == ViewerState::Idle);
        idle.cancel();
        assert!(idle.state == ViewerState::Active);
        idle.schedule(start);
        idle.cancel();
        assert!(!idle.take_due(start + IDLE_GRACE));
    }

    fn frame() -> Frame {
        let vertices = [[-1., -1., 0.5], [1., -1., 0.5], [0., 1., 0.5]]
            .into_iter()
            .map(|position| Vertex {
                position,
                diffuse: [1.; 3],
                edge: [1.; 3],
                tint: [1.; 3],
                ..Vertex::default()
            })
            .collect();
        Frame {
            samples: 2,
            width: 2,
            height: 3,
            vertices,
            batches: vec![Batch {
                first: 0,
                count: 3,
                texture: 0,
                normal: u32::MAX,
                specular: u32::MAX,
            }],
            textures: vec![Image {
                width: 1,
                height: 1,
                levels: Vec::new(),
                rgba: vec![10, 20, 30, 255].into(),
            }],
        }
    }

    #[test]
    fn resident_drops_cpu_geometry_and_preserves_resize_cost() {
        for skinned in [false, true] {
            let mut reference = frame();
            let mut history = Vec::new();
            let mut cached = ResidentFrame::uploaded(frame(), skinned, &mut history);
            assert_eq!(cached.frame.vertices.capacity(), 0);
            assert_eq!(cached.frame.textures.capacity(), 0);
            assert_eq!(history, reference.textures);
            assert_eq!(cached.frame.batches.len(), reference.batches.len());
            for samples in [1, 2, 4] {
                reference.width += 128;
                cached.frame.width = reference.width;
                let skin = if skinned { reference.skin_bytes() } else { 0 };
                assert_eq!(
                    cached.estimated_bytes(samples),
                    reference.estimated_bytes(samples) + skin
                );
            }
        }
    }

    #[test]
    #[ignore = "Requires VCLOTH_WORKER_EXE and a D3D11 adapter"]
    fn hardware_paired_readback() -> Result<()> {
        let mut worker = None;
        for samples in [1, 4] {
            let make = |red| {
                let mut f = Frame {
                    width: 513,
                    height: 257,
                    samples,
                    ..frame()
                };
                f.textures[0].rgba = vec![red, 82, 130, 255].into();
                f
            };
            let first = render_with(&mut worker, make(20))?.0;
            let second = render_with(&mut worker, make(190))?.0;
            assert!(first != second);
            let both = render_batch(&mut worker, make(20), Some(make(190)))?.0;
            assert!(both == [first, second].concat());
            assert!(render_with(&mut worker, make(20))?.0 == both[..both.len() / 2]);
        }
        worker.unwrap().close();
        Ok(())
    }

    #[test]
    #[ignore = "Requires VCLOTH_WORKER_EXE and D3D11"]
    fn hardware_direct_surface() -> Result<()> {
        let gpu = Renderer::new()?;
        let fixture = std::env::var_os("VCLOTH_BENCH_FRAME")
            .map(std::fs::read)
            .transpose()?;
        let buffered = std::env::var_os("VCLOTH_BENCH_BUFFERED").is_some();
        let mut worker = None;
        let mut camera = glam::Mat4::IDENTITY.to_cols_array_2d();
        camera[3] = [1., 1., 1., 8.];
        let mut render = |w, h| {
            resident_with(
                &mut worker,
                77,
                camera,
                Vec::new(),
                Some([w, h, 1, 256]),
                || {
                    let base = if let Some(data) = &fixture {
                        read_frame(&mut data.as_slice())?
                    } else {
                        frame()
                    };
                    Ok((
                        Frame {
                            width: w,
                            height: h,
                            samples: 1,
                            ..base
                        },
                        Vec::new(),
                        None,
                    ))
                },
            )
        };
        for [w, h] in [
            [800, 800],
            [1280, 720],
            [1280, 1280],
            [1920, 1080],
            [2048, 2048],
        ] {
            let surface = gpui::NativeFrame::new(gpu.test_device(), w, h)?;
            let handle = surface.handle();
            let expected = render(w, h)?.0;
            if fixture.is_some() {
                ensure!(
                    expected.chunks_exact(4).any(|pixel| pixel[3] != 0),
                    "Benchmark fixture rendered no visible pixels at {w}x{h}"
                );
            }
            let fence = gpu.surface_fence(handle)?;
            let mut times = Vec::new();
            for i in 0..55 {
                let now = Instant::now();
                if buffered {
                    let result = render(w, h)?;
                    assert_eq!(result.0.len(), expected.len());
                } else {
                    let result = present(Some(&surface), || render(w, h))?;
                    assert!(result.0.is_empty());
                    fence()?;
                }
                if i >= 5 {
                    times.push(now.elapsed());
                }
            }
            times.sort();
            if buffered {
                eprintln!(
                    "buffered {w}x{h} median {:?} p95 {:?}",
                    times[25], times[47]
                );
                continue;
            }
            let actual = gpu.snapshot(handle, [w, h])?;
            ensure!(actual == expected, "Shared texture differs at {w}x{h}");
            eprintln!("direct {w}x{h} median {:?} p95 {:?}", times[25], times[47]);
            present(Some(&surface), || {
                overlay(
                    [[glam::Vec2::ZERO, glam::Vec2::new(40., 0.)]].into_iter(),
                    true,
                );
                overlay(
                    [[glam::Vec2::Y, glam::Vec2::new(40., 1.)]].into_iter(),
                    false,
                );
                render(w, h)
            })?;
            let pixels = gpu.snapshot(handle, [w, h])?;
            assert_eq!(&pixels[..4], &[156, 133, 103, 150]);
            assert_eq!(&pixels[w as usize * 4..][..4], &[64, 174, 255, 255]);
        }
        worker.unwrap().close();
        Ok(())
    }

    #[test]
    fn resized_target_rebuilds_only_when_reduced_maps_can_improve() -> Result<()> {
        let mut scene = Frame {
            width: 4096,
            height: 2730,
            textures: vec![image::RgbaImage::new(128, 128).into()],
            ..frame()
        };
        // At this target size only 32 KiB is available for vertices and maps.
        let restore = scene.fit_budget_reserved(128, 4, 0)?;
        assert_eq!(restore, Some(128 * 128 * 4));
        let memory = SceneMemory {
            used: scene.estimated_bytes(1) - 4096 * 2730 * 12,
            restore,
        };
        assert!(memory.reusable(4096 * 2730 * 4, 128 << 20));
        assert!(memory.reusable(4096 * 2729 * 4, 128 << 20));
        assert!(!memory.reusable(4096 * 2728 * 4, 128 << 20));
        assert!(!memory.reusable(4096 * 2731 * 4, 128 << 20));

        let reduced = SceneMemory {
            used: 16 << 20,
            restore: Some(48 << 20),
        };
        assert!(reduced.reusable(3840 * 2160 * 4, 128 << 20));
        assert!(!reduced.reusable(2048 * 2048 * 4, 128 << 20));
        let original = SceneMemory {
            used: 64 << 20,
            restore: None,
        };
        assert!(original.reusable(2048 * 2048 * 4, 128 << 20));
        Ok(())
    }

    #[test]
    #[ignore = "Requires VCLOTH_WORKER_EXE and a D3D11 adapter"]
    fn hardware_resize_and_swap() -> Result<()> {
        let mut worker = None;
        let mut camera = glam::Mat4::IDENTITY.to_cols_array_2d();
        camera[3] = [1., 1., 1., 0.];
        let mut render = |id, w, h, build| {
            resident_with(
                &mut worker,
                id,
                camera,
                Vec::new(),
                Some([w, h, 1, 256]),
                || {
                    ensure!(build, "unexpected geometry rebuild");
                    let mut scene = Frame {
                        width: w,
                        height: h,
                        samples: 1,
                        ..frame()
                    };
                    for v in &mut scene.vertices {
                        v.tint = if id == 1 { [1., 0., 0.] } else { [0., 1., 0.] };
                    }
                    Ok((scene, Vec::new(), None))
                },
            )
        };
        let first = render(1, 64, 64, true)?.0;
        let other = render(2, 64, 64, true)?.0;
        assert!(first != other);
        assert_eq!(render(1, 128, 64, false)?.0.len(), 128 * 64 * 4);
        assert!(render(1, 64, 64, false)?.0 == first);
        assert!(render(2, 64, 64, false)?.0 == other);
        worker.unwrap().close();
        Ok(())
    }

    #[test]
    #[ignore = "Requires VCLOTH_WORKER_EXE and a D3D11 adapter"]
    fn hardware_frame_delivery() -> Result<()> {
        let mut worker = None;
        let mut camera = glam::Mat4::IDENTITY.to_cols_array_2d();
        camera[3] = [1., 1., 1., 0.];
        for (id, (width, height, samples)) in [(800, 600, 1), (1920, 1080, 1), (1920, 1080, 4)]
            .into_iter()
            .enumerate()
        {
            let id = id as u64 + 1;
            let baseline = orbit_with(&mut worker, id, camera, || {
                Ok(Frame {
                    width,
                    height,
                    samples,
                    ..frame()
                })
            })?;
            assert!(baseline.0.iter().any(|&v| v != 0));
            let mut times = Vec::new();
            for _ in 0..31 {
                let start = Instant::now();
                let output = orbit_with(&mut worker, id, camera, || {
                    anyhow::bail!("Unexpected scene rebuild")
                })?;
                times.push(start.elapsed());
                assert!(output.0 == baseline.0);
            }
            times.sort();
            eprintln!(
                "{width}x{height} {} median {:?} p95 {:?}",
                baseline.1, times[15], times[29]
            );
        }
        worker.take().unwrap().close();
        Ok(())
    }

    #[test]
    fn skin_packets_reject_invalid_counts_joints_and_nonfinite_values() -> Result<()> {
        let mut data = b"S".to_vec();
        write_u32(&mut data, 1)?;
        data.extend_from_slice(bytemuck::bytes_of(&Bone::default()));
        data.push(b'R');
        let mut reader = data.as_slice();
        assert_eq!(read_palette(&mut reader)?, vec![Bone::default()]);
        assert_eq!(reader, b"R");
        for n in [0, MAX_JOINTS as u32 + 1, u32::MAX] {
            data[1..5].copy_from_slice(&n.to_le_bytes());
            assert!(read_palette(&mut data.as_slice()).is_err());
        }
        data[1..5].copy_from_slice(&1u32.to_le_bytes());
        data[5..9].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(read_palette(&mut data.as_slice()).is_err());
        let mut stream = Vec::new();
        write_u32(&mut stream, 1)?;
        let last = Weight {
            uv_slot: 682,
            indices: [0, 0, 0, 681],
            values: [0, 0, 0, 255],
        };
        assert!(
            !Weight {
                uv_slot: 683,
                ..last
            }
            .valid(682)
        );
        stream.extend_from_slice(bytemuck::bytes_of(&last));
        assert!(read_weights(&mut stream.as_slice(), 2, 682).is_err());
        assert!(read_weights(&mut stream.as_slice(), 1, 681).is_err());
        assert!(read_weights(&mut &stream[..19], 1, 682).is_err());
        assert_eq!(read_weights(&mut stream.as_slice(), 1, 682)?, vec![last]);
        Ok(())
    }

    #[test]
    fn orbit_packets_preserve_frame_boundary_and_reject_invalid_transforms() -> Result<()> {
        let mut matrix = Transform::default();
        for (tag, reuse) in [(b'O', false), (b'R', true)] {
            let mut bytes = vec![tag];
            bytes.extend_from_slice(bytemuck::bytes_of(&matrix));
            assert!(read_camera(&mut &bytes[..64]).is_err());
            bytes.extend_from_slice(&REQUEST);
            let mut input = bytes.as_slice();
            assert_eq!(read_camera(&mut input)?, Some((matrix, reuse)));
            assert_eq!(read_camera(&mut input)?, None);
            assert_eq!(input, REQUEST);
        }
        matrix[3][3] = f32::NAN;
        let mut bytes = vec![b'R'];
        bytes.extend_from_slice(bytemuck::bytes_of(&matrix));
        assert!(read_camera(&mut bytes.as_slice()).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_WORKER_EXE to a built executable and run on a GPU-ready system"]
    fn isolated_orbit_reuses_only_current_scene() -> Result<()> {
        let mut worker = None;
        let mut identity = glam::Mat4::IDENTITY.to_cols_array_2d();
        identity[3] = [1., 1., 1., 0.];
        let first = orbit_with(&mut worker, 1, identity, || Ok(frame()))?;
        let second = orbit_with(&mut worker, 1, identity, || {
            panic!("rebuilt resident geometry")
        })?;
        assert_eq!(first.0, second.0);
        render_with(&mut worker, frame())?;
        assert!(orbit_with(&mut worker, 1, identity, || anyhow::bail!("must rebuild")).is_err());
        worker.take().unwrap().close();
        Ok(())
    }

    #[test]
    fn mapped_triangles_share_basis_losslessly() -> Result<()> {
        let mut input = vec![frame().vertices[0]; BLOCK + 6];
        for (i, v) in input.iter_mut().enumerate() {
            v.position[0] = i as f32;
            v.tangent = [(i / 3) as f32, -0., 1.];
            v.bitangent[2] = -(i as f32 / 3.).floor();
        }
        let mut bytes = Vec::new();
        write_vertices(&mut bytes, &input)?;
        assert_eq!(bytes[0], 2);
        assert!(bytes.len() < std::mem::size_of_val(input.as_slice()) / 3);
        let output = read_vertices(&mut bytes.as_slice(), input.len())?;
        assert_eq!(
            cast_slice::<Vertex, u8>(&input),
            cast_slice::<Vertex, u8>(&output)
        );
        assert!(read_vertices(&mut &bytes[..bytes.len() - 1], input.len()).is_err());
        assert!(read_vertices(&mut bytes.as_slice(), 5).is_err());
        Ok(())
    }

    #[test]
    fn ipc_rejects_nonfinite_vertex_in_final_partial_block() -> Result<()> {
        let mut input = vec![frame().vertices[0]; BLOCK + 1];
        input[BLOCK].scale[2] = f32::NAN;
        let mut encoded = Vec::new();
        write_vertices(&mut encoded, &input)?;
        assert!(read_vertices(&mut encoded.as_slice(), input.len()).is_err());
        Ok(())
    }

    #[test]
    fn ipc_compact_and_raw_blocks_are_bit_exact() -> Result<()> {
        let mut input = vec![frame().vertices[0]; BLOCK * 2 + 1];
        for (i, v) in input.iter_mut().enumerate() {
            v.position[0] = i as f32;
            v.normal[1] = -(i as f32);
            v.uv[0] = i as f32 / 100.;
        }
        input[BLOCK + 1].tangent[2] = -0.;
        let mut encoded = Vec::new();
        write_vertices(&mut encoded, &input)?;
        assert_eq!(encoded[0], 1);
        assert_eq!(
            encoded[1 + std::mem::size_of::<Vertex>() + BLOCK * std::mem::size_of::<Geometry>()],
            0
        );
        assert!(encoded.len() < std::mem::size_of_val(input.as_slice()) * 2 / 3);
        let decoded = read_vertices(&mut encoded.as_slice(), input.len())?;
        assert_eq!(
            cast_slice::<Vertex, u8>(&decoded),
            cast_slice::<Vertex, u8>(&input)
        );
        assert!(read_vertices(&mut &encoded[..40], input.len()).is_err());
        encoded[0] = 3;
        assert!(read_vertices(&mut encoded.as_slice(), input.len()).is_err());
        Ok(())
    }

    #[test]
    fn ipc_roundtrip_and_persistent_message_framing() -> Result<()> {
        let frame = frame();
        let mut request = Vec::new();
        validate(&frame)?;
        write_frame(&mut request, &frame)?;
        write_frame(&mut request, &frame)?;
        let mut input = request.as_slice();
        for _ in 0..2 {
            let decoded = read_frame(&mut input)?;
            assert_eq!(decoded.samples, 2);
            assert_eq!((decoded.width, decoded.height), (2, 3));
            assert_eq!(decoded.vertices[1].position[0], 1.);
            assert_eq!(decoded.batches[0].count, 3);
            assert_eq!(decoded.textures[0].rgba.as_slice(), [10, 20, 30, 255]);
        }
        assert!(input.is_empty());
        let mut response = Vec::new();
        write_response(&mut response, Ok((vec![42; 24], "Test adapter".into())))?;
        write_response(&mut response, Err(anyhow::anyhow!("device lost")))?;
        let mut input = response.as_slice();
        assert_eq!(
            read_response(&mut input, 24)?,
            (vec![42; 24], "Test adapter".into())
        );
        assert_eq!(
            read_response(&mut input, 24).unwrap_err().to_string(),
            "device lost"
        );
        assert!(input.is_empty());
        Ok(())
    }

    #[test]
    fn authored_mip_transfer_checks_lengths_and_delta_identity() -> Result<()> {
        let mut f = frame();
        f.textures[0] = Image {
            width: 5,
            height: 1,
            rgba: vec![10; 20].into(),
            levels: vec![vec![20; 8].into(), vec![30; 4].into()],
        };
        validate(&f)?;
        let mut encoded = Vec::new();
        write_frame(&mut encoded, &f)?;
        assert!(read_frame(&mut &encoded[..encoded.len() - 1]).is_err());
        let mut old = read_frame(&mut encoded.as_slice())?.textures;
        assert_eq!(old, f.textures);
        let mut delta = Vec::new();
        write_frame_delta(&mut delta, &f, &old)?;
        assert_eq!(encoded.len() - delta.len(), 32);
        f.textures[0].levels[1] = vec![40; 4].into();
        delta.clear();
        write_frame_delta(&mut delta, &f, &old)?;
        assert_eq!(delta.len(), encoded.len());
        assert_eq!(
            read_frame_delta(&mut delta.as_slice(), &mut old)?.textures,
            f.textures
        );
        f.textures[0].levels.push(vec![50; 4].into());
        assert!(validate(&f).is_err());
        encoded.clear();
        write_frame(&mut encoded, &f)?;
        assert!(read_frame(&mut encoded.as_slice()).is_err());
        f.textures[0].levels = vec![vec![0; 7].into()];
        assert!(validate(&f).is_err());
        Ok(())
    }

    #[test]
    fn texture_delta_reuses_and_replaces_bytes() -> Result<()> {
        let first = frame();
        let mut full = Vec::new();
        write_frame_delta(&mut full, &first, &[])?;
        let mut decoded = read_frame_delta(&mut full.as_slice(), &mut Vec::new())?;
        let mut delta = Vec::new();
        write_frame_delta(&mut delta, &first, &first.textures)?;
        assert_eq!(full.len() - delta.len(), 4);
        assert!(read_frame_delta(&mut delta.as_slice(), &mut Vec::new()).is_err());
        let reused = read_frame_delta(&mut delta.as_slice(), &mut decoded.textures)?;
        assert_eq!(reused.textures[0].rgba, first.textures[0].rgba);
        let mut changed = frame();
        std::sync::Arc::make_mut(&mut changed.textures[0].rgba)[0] = 99;
        delta.clear();
        write_frame_delta(&mut delta, &changed, &reused.textures)?;
        assert_eq!(delta.len(), full.len());
        let replaced = read_frame_delta(&mut delta.as_slice(), &mut { reused.textures })?;
        assert_eq!(replaced.textures[0].rgba[0], 99);
        Ok(())
    }

    #[test]
    fn ipc_rejects_oversized_truncated_and_invalid_data() -> Result<()> {
        let original = frame();
        let mut request = Vec::new();
        write_frame(&mut request, &original)?;
        assert!(read_frame(&mut &request[..request.len() - 1]).is_err());
        let mut bad_samples = request.clone();
        bad_samples[24..28].copy_from_slice(&3u32.to_le_bytes());
        assert!(read_frame(&mut bad_samples.as_slice()).is_err());
        let mut oversized = request.clone();
        oversized[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_frame(&mut oversized.as_slice()).is_err());
        let mut frame = frame();
        frame.batches[0].texture = 1;
        request.clear();
        write_frame(&mut request, &frame)?;
        assert!(validate(&frame).is_err());
        assert!(read_frame(&mut request.as_slice()).is_err());
        frame.batches[0].texture = 0;
        for (normal, specular) in [(1, u32::MAX), (u32::MAX, 1)] {
            frame.batches[0].normal = normal;
            frame.batches[0].specular = specular;
            request.clear();
            write_frame(&mut request, &frame)?;
            assert!(validate(&frame).is_err());
            assert!(read_frame(&mut request.as_slice()).is_err());
        }
        frame.batches[0].specular = u32::MAX;
        frame.vertices[0].position[0] = f32::NAN;
        request.clear();
        write_frame(&mut request, &frame)?;
        assert!(read_frame(&mut request.as_slice()).is_err());
        let mut response = Vec::new();
        write_response(&mut response, Ok((vec![0; 4], "adapter".into())))?;
        assert!(read_response(&mut response.as_slice(), 24).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_WORKER_EXE to a built executable and run on a GPU-ready system"]
    fn isolated_worker_restarts_after_termination() -> Result<()> {
        let mut worker = None;
        let (first, _) = render_with(&mut worker, frame())?;
        assert_eq!(first.len(), 24);
        assert!(first.as_chunks::<4>().0.contains(&[10, 20, 30, 255]));
        let client = worker.as_mut().unwrap();
        client.child.kill()?;
        assert!(!client.child.wait()?.success());
        assert!(render_with(&mut worker, frame()).is_err());
        assert!(worker.is_none());
        let (recovered, adapter) = render_with(&mut worker, frame())?;
        assert_eq!(recovered, first);
        assert!(!adapter.is_empty());
        worker.take().unwrap().close();
        Ok(())
    }
}
