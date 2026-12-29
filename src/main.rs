#![recursion_limit = "256"]
#![cfg_attr(windows, windows_subsystem = "windows")]

// Keep a single archive in the executable across the fitting and preview paths.
static FREEMODE_ZIP: &[u8] = include_bytes!("../assets/freemode.zip");

#[cfg(windows)]
mod accessibility;
#[cfg(all(test, feature = "ui-tests"))]
mod accessibility_navigation_tests;
#[cfg(all(windows, test, feature = "ui-tests"))]
mod accessibility_zoom_tests;
mod advanced_duplicates;
mod altv;
mod audit;
mod batch_review;
mod bulk;
mod catalog;
mod change_view;
mod dct;
mod dct_decode;
mod details;
mod diagnostics;
mod dlc;
mod durty_picker;
mod editor_preset;
mod extras;
mod fit;
mod frame_rate;
mod grzy;
mod import_review;
mod import_scan;
mod library_images;
mod mcp;
mod mcp_http;
mod modals;
mod oiv;
mod outfit;
mod override_check;
mod pack;
mod pack_optimise;
mod package;
mod placement;
mod port_view;
mod preview;
mod profile;
mod progress;
mod project;
mod publish;
mod quick_look;
mod resource_report;
mod rpf;
mod session;
mod shop_review;
mod shortcuts;
mod snapshot;
mod start;
mod tab_conflicts;
mod tattoo;
mod texture;
mod texture_export;
mod tools;
mod ui;
mod updates;
mod uv_repack;
mod verify;
mod viewport_overlay;
mod wardrobe;
mod workbench;
use anyhow::Result;
use gpui::{prelude::*, *};
use project::Project;
use ui::rgb;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const BASE: u32 = ui::BG_CANVAS;
const PANEL: u32 = ui::BG_PANEL;
const ACTIVE: u32 = ui::BG_CONTROL_HOVER;
const MUTED: u32 = ui::TEXT_MUTED;
fn row() -> Div {
    div().flex().items_center().gap_1()
}
fn col() -> Div {
    div().flex().flex_col().gap_3()
}
fn note(s: impl Into<SharedString>) -> Div {
    div().text_color(rgb(MUTED)).child(s.into())
}
fn slot_name(slot: &str) -> &str {
    match slot {
        "head" => "Face",
        "berd" => "Masks",
        "hair" => "Hair",
        "uppr" => "Torso and arms",
        "lowr" => "Pants",
        "hand" => "Bags",
        "feet" => "Shoes",
        "teef" => "Accessories",
        "accs" => "Undershirts",
        "task" => "Body armor",
        "decl" => "Decals",
        "jbib" => "Tops",
        "p_head" => "Hats",
        "p_eyes" => "Glasses",
        "p_ears" => "Earrings",
        "p_mouth" => "Mouth",
        "p_lhand" => "Left hand",
        "p_rhand" => "Right hand",
        "p_lwrist" => "Watches",
        "p_rwrist" => "Bracelets",
        "p_hip" => "Hip",
        "p_lfoot" => "Left foot",
        "p_rfoot" => "Right foot",
        "p_ph_l_hand" => "Left hand prop",
        "p_ph_r_hand" => "Right hand prop",
        other => other,
    }
}
fn category_options() -> impl Iterator<Item = Option<&'static str>> {
    const COMMON: [&str; 12] = [
        "jbib", "lowr", "feet", "hair", "berd", "uppr", "accs", "hand",
        "teef", "task", "p_head", "p_eyes",
    ];
    let others = pack::SLOTS.into_iter().filter(|slot| !COMMON.contains(slot));
    std::iter::once(None).chain(COMMON.into_iter().chain(others).map(Some))
}

const CATEGORY_ROW_HEIGHT: f32 = 30.;

fn category_page(height: Pixels) -> usize {
    ((f32::from(height) * 0.28 - 10.) / CATEGORY_ROW_HEIGHT).clamp(3., 7.) as usize
}

fn garment_title(item: &pack::Item) -> String {
    if let Some(name) = item.labels.get("en").filter(|name| !name.trim().is_empty()) {
        name.clone()
    } else if item.reserved_drawable {
        "Reserved ID".into()
    } else {
        asset_leaf(&item.model)
    }
}
// Holding Enter to finish a filter must not also confirm its results.
// Preserve key repeat for typing, deletion and list navigation.
fn review_key(event: &KeyDownEvent, text: bool) -> Option<&str> {
    let key = &event.keystroke;
    if key.modifiers != gpui::Modifiers::default()
        && !(text && key.modifiers == gpui::Modifiers::shift() && key.key.chars().count() == 1)
    {
        return None;
    }
    match key.key.as_str() {
        "ime-commit" if text => key.key_char.as_deref().filter(|s| s.chars().count() == 1),
        "ime-commit" => None,
        "enter" | "escape" | "f2" if event.is_held => None,
        key if event.is_held && !text && (key == "space" || key.len() == 1) => None,
        _ => Some(&key.key),
    }
}

// Keep keyboard focus visible without fighting manual scrolling on redraw.
#[track_caller]
fn review_scroll(window: &mut Window, cx: &mut App, page: usize, row: usize) -> ScrollHandle {
    let state = window.use_state(cx, |_, _| {
        (ScrollHandle::new(), std::cell::Cell::new(None))
    });
    let (scroll, previous) = state.read(cx);
    let current = Some((page, row, window.viewport_size()));
    if previous.replace(current) != current {
        scroll.scroll_to_item(row);
    }
    scroll.clone()
}

fn filename(s: &str) -> String {
    Path::new(s)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn asset_leaf(path: &str) -> String {
    let name = filename(path);
    if let Some((prefix, leaf)) = name.rsplit_once('^')
        && !leaf.is_empty()
        && prefix.starts_with("mp_")
    {
        return leaf.to_owned();
    }
    name
}

struct AssetHint(String);
impl Render for AssetHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(560.))
            .bg(rgb(PANEL))
            .text_color(rgb(0xffffff))
            .text_sm()
            .rounded_md()
            .px_3()
            .py_2()
            .child(self.0.clone())
    }
}
struct ButtonHint(SharedString);

impl Render for ButtonHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(PANEL))
            .text_color(rgb(0xffffff))
            .text_sm()
            .border_1()
            .border_color(rgb(0x707070))
            .rounded_md()
            .px_3()
            .py_2()
            .max_w(px(500.))
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ItemSection {
    Texture,
    Files,
    Identifiers,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum SetupChoice {
    Addon,
    Stable,
    Replacement,
}
impl SetupChoice {
    fn settings(self) -> (bool, bool, bool) {
        match self {
            Self::Addon => (true, false, false),
            Self::Stable => (true, true, true),
            Self::Replacement => (false, false, false),
        }
    }
    fn selected(self, p: &Project) -> bool {
        self.settings() == (p.addon, p.keep_ids_on_remove, p.fill_reserved_ids)
    }
    fn apply(self, p: &mut Project) {
        (p.addon, p.keep_ids_on_remove, p.fill_reserved_ids) = self.settings();
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn guided_setup_preserves_unrelated_preferences() {
    let mut p = Project {
        female: true,
        category_folders: true,
        collection_name: "summer".into(),
        ..Default::default()
    };
    for choice in [
        SetupChoice::Stable,
        SetupChoice::Replacement,
        SetupChoice::Addon,
    ] {
        choice.apply(&mut p);
        assert!(choice.selected(&p));
        assert!(p.female && p.category_folders);
        assert_eq!(p.collection_name, "summer");
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum FitAction {
    TogglePanel,
    PickSourceBody,
    PickTargetBody,
    UseVisibleSource,
    UseVisibleTarget,
    RunFit,
    CancelFit,
    ToggleBeforeAfter,
    StrengthDelta(i8),
    ClearanceDelta(i8),
    Undo,
    Redo,
    Reset,
    ToggleAdvanced,
    ToggleEnhancedContact,
    ToggleRegion(usize),
    PickMap,
    ClearMap,
    AcknowledgeWarnings,
    ExportYdd,
    ExportProjectCopy,
    BatchFitSelected,
}

#[derive(Clone, Copy)]
enum MenuTarget {
    Garment(usize),
    Project(usize),
    Variation(usize),
    Finding(usize),
}

#[derive(Clone, Copy)]
enum Action {
    Browser(wardrobe::Change),
    WorkspaceLayout(wardrobe::layouts::Command),
    Shortcut(shortcuts::Command),
    Setup(SetupChoice),
    ProjectDetails,
    ResourceSizeCap,
    FinishDetails(bool),
    ToggleSection(ItemSection),
    CancelOperation,
    Commands,
    ImportOptions,
    New,
    NewFromSettings,
    NewFromPreset,
    ExportEditorPreset,
    Tab(usize),
    HistoryLog,
    CloseTab,
    ResolveClose(Option<AnyWindowHandle>),
    QuickLook,
    QuickStep(i32),
    CloseQuick,
    QuickWire,
    QuickMesh(preview::Visibility),
    QuickReset,
    QuickFit,
    Open,
    Save,
    Import,
    ReviewImport,
    RecoverAudio,
    RecoverFlags,
    RecoverShop,
    ShopPage(i8),
    ShopToggle(usize),
    ShopAll(bool),
    PackDecision(bool),
    ShopApply,
    ShopCancel,
    ChooseMatches(bool),
    ReviewSearch(bool),
    ReviewCursor(usize),
    ToggleModel(usize),
    SelectModels(bool),
    ArtworkPage(usize),
    ToggleArtwork(usize),
    SelectArtwork(bool),
    CancelReview,
    CommitReview,
    MergeReview,
    DropFiles,
    Build,
    Gender(bool),
    Mode,
    Select(usize),
    Next,
    Prev,
    Undo,
    Redo,
    Remove,
    Duplicate,
    ToggleFillIds,
    ToggleCategoryFolders,
    ToggleClothesDump,
    ToggleTattoosDump,
    ToggleGroupFolders,
    ToggleLinkedAssets,
    ToggleKeepIds,
    ToggleAutoCompressImports,
    ToggleReviewDuplicates,
    ToggleDraftAutosave,
    CopyShop(bool),
    RepairIds,
    ResolveIds,
    ReserveMarked,
    ReserveGarment(bool),
    Texture,
    PreviousTexture,
    PickTexture(usize),
    ChangeAsset(pack::Asset),
    ClearPhysics,
    ReserveTexture(bool),
    MoveTexture(usize, usize),
    Detach,
    Left,
    Right,
    Up,
    Down,
    ZoomIn,
    ZoomOut,
    WheelZoom(f32),
    Reset,
    FitView,
    Turntable,
    Floor,
    PinFloor,
    ViewAngle(i8),
    Snapshot,
    ComparisonPng,
    FourViews,
    TurntableGif,
    CameraSlot(usize),
    SaveCamera,
    RecallCamera,
    Expand,
    Renderer,
    Antialiasing,
    NativeMotion,
    GpuBudget,
    TextureQuality,
    Resolution,
    Transparency,
    CycleBackdrop,
    Renumber,
    Flip,
    Refresh,
    MovePrompt,
    RestrictionsPrompt,
    ToggleRestriction(&'static str),
    ClearRestrictions,
    StorePrompt,
    SetStore(usize),
    PricePrompt,
    SetPrice(u32),
    BlockPrompt,
    MoveBlock(usize),
    MoveGarment(usize, usize),
    Earlier,
    Later,
    BrowseLocalCopies,
    RecoverLocal(usize),
    BrowseVersions,
    CompareVersion(usize),
    RestoreVersion(usize),
    Recover(usize),
    Search,
    FilterGender(bool),
    FilterKind(bool),
    ClearSearch,
    ReviewMarks,
    Resume,
    Recent(usize),
    CompareProject,
    ChangePage(i8),
    PortPage(i8),
    MigrationTab(usize),
    MigrationRecord(Option<usize>),
    PortSort,
    PortClear,
    CancelPort,
    ExportMerge,
    PublishPort,
    OpenChangedGarment(usize),
    CloseChanges,
    ExportChanges,
    CompareSaved,
    RestoreSnapshot,
    MergeProject,
    ReloadProject,
    LocateAssets,
    SaveAs,
    SnapshotProject,
    SaveLook,
    RepackUv,
    RepackUvOptimized,
    Fit(FitAction),
    OpenLook,
    RemoveLookGap,
    RenameLook,
    DeleteLook,
    CrashReport,
    ExportDiagnostics,
    AutoClipping,
    ThirdPartyNotices,
    GithubUpdate,
    InstallUpdate(AnyWindowHandle),
    CheckUpdate,
    ShowUpdate,
    PreferUpdate(bool),
    ConfigureUpdate(bool),
    PrepareUpdate,
    RestoreBuild,
    ImportArchive,
    FromClothProject,
    FromGrzyFolder,
    PickDurty,
    FromDurtyFolder,
    DurtyRow(usize),
    DurtyAll(bool),
    DurtyReview,
    DurtySettings,
    DurtyVersion(usize),
    DurtyClearVisible,
    DurtyCancel,
    DurtyImport,
    DurtyMerge,
    FromFiveM,
    Mcp,
    CopyConnection,
    RevealOutput,
    RevealAsset(usize, Option<usize>),
    CopyOutput,
    CopyEnsure,
    OpenBuildWizard,
    SelectBuildTarget(u8),
    RunBuildWizard,
    OpenSettings,
    SettingsSection(usize),
    CloseModals,
    ToggleAdvanced(u8),
    FilterSlot(Option<&'static str>),
    ToggleIssuesOnly,
    ToggleSlotPicker,
    ToggleRowCheck(usize),
    SelectRowRange(usize),
    CloseContextMenu,
    ToggleSidebar(bool),
    ResizeSidebar { library: bool, widths: [f32; 2] },
    ToggleToolsMenu,
    ToggleFolderView,
    ToggleCategoryCollapse(&'static str),
    ToggleSubfolderCollapse(usize),
    StartSubfolder(&'static str),
    OpenLookNamed(usize),
    Tool(tools::Tool),
}
fn session_file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("vClothTool")
            .join("last-project.txt"),
    )
}
fn report_path() -> Option<PathBuf> {
    Some(session_file()?.with_file_name("last-crash.json"))
}
fn last_project() -> Option<PathBuf> {
    let path = PathBuf::from(std::fs::read_to_string(session_file()?).ok()?);
    path.is_file().then_some(path)
}
// Camera jobs borrow an immutable snapshot. Edits during a draw detach
// from that snapshot, while orbiting only clones a reference.
struct SharedScene(
    Arc<preview::Preview>,
    #[cfg(windows)] Arc<preview::PlaybackCache>,
);
impl From<preview::Preview> for SharedScene {
    fn from(view: preview::Preview) -> Self {
        Self(
            Arc::new(view),
            #[cfg(windows)]
            Default::default(),
        )
    }
}
impl std::ops::Deref for SharedScene {
    type Target = preview::Preview;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for SharedScene {
    fn deref_mut(&mut self) -> &mut Self::Target {
        #[cfg(windows)]
        {
            self.1 = Default::default();
        }
        Arc::make_mut(&mut self.0)
    }
}

// Export belongs to the window session, even when the active tab is replaced.
enum PendingClose {
    Window(AnyWindowHandle),
    PromptOnly(AnyWindowHandle),
}

struct ImageExport {
    close_prompt: Option<AnyWindowHandle>,
    cancel: Option<progress::Cancellation>,
    status: progress::Progress,
}
impl gpui::Global for ImageExport {}

#[derive(Clone)]
struct DesktopRenderer {
    backdrop: preview::Backdrop,
    quality: preview::TextureQuality,
    samples: u32,
    budget_mib: u32,
    auto_budget: bool,
    native_motion: bool,
    accelerated: bool,
    cpu_only: bool,
    status: String,
    failure: Option<(String, std::time::Instant)>,
    retry_generation: u64,
}
#[derive(PartialEq)]
struct RetryState {
    generation: u64,
    accelerated: bool,
    quality: preview::TextureQuality,
    samples: u32,
    budget_mib: u32,
    deadline: Option<std::time::Instant>,
}
impl Default for DesktopRenderer {
    fn default() -> Self {
        let cpu_only =
            std::env::var_os("VCLOTH_CPU_ONLY").as_deref() == Some(std::ffi::OsStr::new("1"));
        Self {
            samples: if cfg!(test) { 1 } else { 4 },
            budget_mib: if cfg!(test) { 256 } else { 1024 },
            native_motion: false,
            auto_budget: cfg!(windows) && !cfg!(test),
            quality: if cfg!(test) {
                Default::default()
            } else {
                preview::TextureQuality::Original
            },
            backdrop: Default::default(),
            accelerated: cfg!(windows) && !cfg!(test) && !cpu_only,
            cpu_only,
            status: String::new(),
            failure: None,
            retry_generation: 0,
        }
    }
}
impl DesktopRenderer {
    #[cfg(windows)]
    fn effective_budget(&self) -> u32 {
        if self.auto_budget {
            preview::budget::auto_budget()
        } else {
            self.budget_mib
        }
    }

    fn retry_state(&self) -> RetryState {
        RetryState {
            generation: self.retry_generation,
            accelerated: self.accelerated,
            quality: self.quality,
            samples: self.samples,
            budget_mib: self.budget_mib,
            deadline: self.failure.as_ref().map(|(_, deadline)| *deadline),
        }
    }

    fn reset_retry(&mut self) -> bool {
        self.retry_generation = self.retry_generation.wrapping_add(1);
        self.failure.take().is_some()
    }

    fn finish_retry(&mut self, submitted: RetryState, completed: &mut Self, accepted: bool) {
        // A superseded image can still report a fresh worker failure. Respect
        // explicit retries, settings changes and newer foreground results.
        if (accepted || completed.failure.is_some()) && self.retry_state() == submitted {
            self.failure = completed.failure.take();
        }
    }

    fn render(
        &mut self,
        v: &preview::Preview,
        camera: preview::ViewportCamera,
        size: [usize; 2],
    ) -> Vec<u8> {
        self.render_target(v, camera, size, false)
    }
    fn turntable_gif(
        &mut self,
        view: &preview::Preview,
        camera: preview::ViewportCamera,
        transparent: bool,
        path: &Path,
    ) -> Result<()> {
        use image::{
            Delay, Frame, RgbaImage,
            codecs::gif::{GifEncoder, Repeat},
        };
        use std::io::Write;
        anyhow::ensure!(view.has_geometry(), "Load a 3D garment first.");
        anyhow::ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("gif")),
            "Choose a .gif file."
        );
        anyhow::ensure!(!path.try_exists()?, "Choose a new GIF filename.");
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        let mut writer = std::io::BufWriter::new(file.as_file_mut());
        let mut encoder = GifEncoder::new_with_speed(&mut writer, 10);
        encoder.set_repeat(Repeat::Infinite)?;
        const FRAMES: usize = 60;
        #[cfg(windows)]
        let mut pending = None;
        for frame in 0..FRAMES {
            progress::checkpoint()?;
            progress::report(format_args!("Rendering frame {} of {FRAMES}", frame + 1));
            let angle = |i: usize| camera.orbit(std::f32::consts::TAU * (i as f32 / FRAMES as f32));
            #[cfg(windows)]
            let paired = pending.take().or_else(|| {
                if frame % 2 != 0 || !self.gpu_ready(std::time::Instant::now()) {
                    return None;
                }
                let [first, second] = view
                    .turntable_pair(
                        [angle(frame), angle(frame + 1)],
                        self.effective_budget(),
                        if transparent { 1 } else { self.samples },
                        self.quality,
                    )
                    .ok()?;
                pending = Some(second);
                Some(first)
            });
            #[cfg(not(windows))]
            let paired: Option<Vec<u8>> = None;
            let mut pixels = paired
                .unwrap_or_else(|| self.render_target(view, angle(frame), [512, 512], transparent));
            if transparent {
                // GIF supports only binary transparency.
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    if pixel[3] < 128 {
                        *pixel = [0; 4]
                    } else {
                        pixel[3] = 255
                    }
                }
            } else {
                preview::Preview::matte(&mut pixels, self.backdrop);
            }
            let rgba = RgbaImage::from_raw(512, 512, pixels)
                .ok_or_else(|| anyhow::anyhow!("Invalid turntable frame"))?;
            encoder.encode_frame(Frame::from_parts(
                rgba,
                0,
                0,
                Delay::from_numer_denom_ms(50, 1),
            ))?;
        }
        drop(encoder);
        writer.flush()?;
        drop(writer);
        progress::begin_commit()?;
        file.persist_noclobber(path)?;
        Ok(())
    }
    fn four_views(
        &mut self,
        v: &preview::Preview,
        mut angles: [f32; 3],
        pan: [f32; 2],
        [width, height]: [usize; 2],
        cutout: bool,
    ) -> Vec<u8> {
        let [w, h] = [width / 2, height / 2];
        let mut sheet = vec![0; width * height * 4];
        let yaw = angles[0];
        for index in 0..4 {
            angles[0] = yaw + index as f32 * std::f32::consts::FRAC_PI_2;
            let camera = preview::ViewportCamera::new(angles, pan);
            let tile = self.render_target(v, camera, [w, h], cutout);
            for (y, row) in tile.chunks_exact(w * 4).enumerate() {
                let start = ((index / 2 * h + y) * width + index % 2 * w) * 4;
                sheet[start..start + w * 4].copy_from_slice(row);
            }
        }
        sheet
    }
    #[cfg(windows)]
    fn gpu_ready(&self, now: std::time::Instant) -> bool {
        !self.cpu_only
            && self.accelerated
            && self.failure.as_ref().is_none_or(|(_, retry)| now >= *retry)
    }

    #[cfg(windows)]
    fn gpu_result<T>(&mut self, result: Option<Result<T>>) -> Option<T> {
        // None means the resident path does not support this scene. Leave
        // the regular GPU path eligible to handle it.
        match result? {
            Ok(value) => {
                self.failure = None;
                Some(value)
            }
            Err(error) => {
                // Start the cooldown after the worker returns, even if it timed out.
                self.failure = Some((
                    format!("{error:#}"),
                    std::time::Instant::now() + std::time::Duration::from_secs(2),
                ));
                None
            }
        }
    }

    fn render_target(
        &mut self,
        v: &preview::Preview,
        camera: preview::ViewportCamera,
        size: [usize; 2],
        cutout: bool,
    ) -> Vec<u8> {
        let start = std::time::Instant::now();
        let mut label = "CPU";
        #[cfg(windows)]
        if self.gpu_ready(start) {
            let budget = self.effective_budget();
            if v.supports_acceleration() && v.image_fits_gpu(size, budget) {
                let result = v.accelerated(
                    camera,
                    size,
                    budget,
                    if cutout { 1 } else { self.samples },
                    self.quality,
                );
                if let Some((pixels, adapter)) = self.gpu_result(Some(result)) {
                    self.status = format!(
                        "GPU · {adapter} · {budget} MiB · {} ms",
                        start.elapsed().as_millis()
                    );
                    return pixels;
                }
            } else {
                label = "CPU · unsupported image";
            }
        }
        let pixels = v.render_viewport(camera, size);
        self.status = format!("{label} · {} ms", start.elapsed().as_millis());
        pixels
    }
}
#[cfg(all(test, windows))]
mod renderer_retry_tests {
    use super::DesktopRenderer;
    use std::time::Instant;

    #[test]
    fn forced_cpu_skips_gpu_without_reporting_device_failure() {
        let renderer = DesktopRenderer {
            cpu_only: true,
            accelerated: true,
            status: "CPU · 12 ms".into(),
            ..Default::default()
        };
        assert!(!renderer.gpu_ready(Instant::now()));
        let status = super::FrameStatus::capture(&renderer);
        assert_eq!(status.label, "CPU  12 ms");
        assert!(status.detail.contains("VCLOTH_CPU_ONLY"));
    }

    #[test]
    fn resident_error_suppresses_second_gpu_attempt_until_retry() {
        let mut renderer = DesktopRenderer {
            accelerated: true,
            cpu_only: false,
            ..Default::default()
        };
        assert!(renderer.gpu_result::<()>(None).is_none());
        assert!(renderer.gpu_ready(Instant::now()));

        let failure = anyhow::anyhow!("GPU preview worker timed out");
        assert!(renderer.gpu_result::<()>(Some(Err(failure))).is_none());
        assert!(!renderer.gpu_ready(Instant::now()));
        let (message, retry) = renderer.failure.as_ref().unwrap();
        assert!(message.contains("timed out"));
        assert!(renderer.gpu_ready(*retry));
        assert_eq!(renderer.gpu_result(Some(Ok(42))), Some(42));
        assert!(renderer.failure.is_none());
    }

    #[test]
    fn superseded_frame_preserves_worker_cooldown_but_respects_manual_retry() {
        let mut renderer = DesktopRenderer {
            accelerated: true,
            cpu_only: false,
            ..Default::default()
        };
        let submitted = renderer.retry_state();
        let mut job = renderer.clone();
        let timeout = anyhow::anyhow!("worker timed out");
        assert!(job.gpu_result::<()>(Some(Err(timeout))).is_none());
        let mut late = job.clone();
        renderer.finish_retry(submitted, &mut job, false);
        assert!(!renderer.gpu_ready(Instant::now()));
        let submitted = renderer.retry_state();
        assert!(renderer.reset_retry());
        renderer.finish_retry(submitted, &mut late, false);
        assert!(renderer.gpu_ready(Instant::now()));

        let submitted = renderer.retry_state();
        assert!(!renderer.reset_retry());
        renderer.finish_retry(submitted, &mut late, true);
        assert!(renderer.failure.is_none());
        let submitted = renderer.retry_state();
        renderer.budget_mib *= 2;
        renderer.finish_retry(submitted, &mut late, false);
        assert!(renderer.failure.is_none());
    }
}
#[derive(PartialEq)]
struct StillKey {
    scene: tools::SelectionStill,
    wire: bool,
    camera: preview::ViewportCamera,
    size: [usize; 2],
    floor: bool,
    pinned: Option<f32>,
    shadow: bool,
    renderer: RetryState,
    backdrop: preview::Backdrop,
    budget: u32,
}

struct SelectionFrame {
    key: StillKey,
    image: Arc<RenderImage>,
    status: String,
    clearance: Option<i32>,
    projection: Option<preview::GroundShadow>,
}

#[derive(Default)]
struct FrameStatus {
    label: String,
    detail: SharedString,
    color: u32,
}

impl FrameStatus {
    fn backend(renderer: &DesktopRenderer) -> (&'static str, u32) {
        if renderer.status.starts_with("GPU") {
            ("GPU", ui::TEXT_MUTED)
        } else if renderer.accelerated && !renderer.cpu_only {
            ("CPU fallback", 0xffcc80)
        } else {
            ("CPU", ui::TEXT_MUTED)
        }
    }

    fn capture(renderer: &DesktopRenderer) -> Self {
        let (backend, color) = Self::backend(renderer);
        let time = renderer
            .status
            .rsplit(" · ")
            .find(|part| part.ends_with(" ms"))
            .unwrap_or_default();
        let detail = match &renderer.failure {
            Some((reason, _)) => format!("{} · {reason}", renderer.status),
            None => renderer.status.clone(),
        };
        let hint = if renderer.cpu_only {
            "Restart without VCLOTH_CPU_ONLY=1 to enable GPU previews."
        } else {
            "Use Ctrl+K and search for renderer to switch or retry."
        };
        Self {
            label: format!("{backend}  {time}"),
            detail: format!("{detail}\nLast preview render time. {hint}").into(),
            color,
        }
    }
}

#[derive(Default)]
struct LibraryQuery {
    // Active filters can outlive focus in the search box.
    editing: bool,
    text: String,
    female: Option<bool>,
    props: Option<bool>,
    slot: Option<&'static str>,
    terms: Vec<LibraryTerm>,
    cache: Option<(u64, usize, Arc<Vec<usize>>)>,
    searchable: Option<(u64, usize, Vec<Option<String>>)>,
}

struct LibraryTerm {
    word: String,
    is_slot: bool,
    filename: bool,
    numeric: Option<(usize, String)>,
}

impl LibraryTerm {
    fn matches_filename(&self, item: &pack::Item) -> bool {
        if self.word.is_empty() {
            return false;
        }
        let matches = |path: &String| {
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
            name.eq_ignore_ascii_case(&self.word)
                || (!name.is_ascii() && name.to_lowercase() == self.word)
        };
        matches(&item.model)
            || item.alternates.iter().any(matches)
            || item.textures.iter().any(matches)
            || item.physics.as_ref().is_some_and(matches)
            || item.durty_origin.as_ref().is_some_and(|origin| {
                matches(&origin.model) || origin.textures.iter().any(|(_, name)| matches(name))
            })
    }

    fn matches_model(&self, model: &str) -> bool {
        let Some((anchor, compact)) = &self.numeric else {
            return false;
        };
        // Anchor on a required digit, then compare outwards without
        // allocating a lowercase, separator-free copy of every ASCII path.
        if model.is_ascii() {
            let digit = compact.as_bytes()[*anchor] as char;
            let before = &compact[..*anchor];
            let after = &compact[*anchor + 1..];
            let significant = |b: &u8| !matches!(b, b'_' | b'-');
            return model.match_indices(digit).any(|(at, _)| {
                model[..at]
                    .bytes()
                    .rev()
                    .filter(significant)
                    .take(before.len())
                    .map(|b| b.to_ascii_lowercase())
                    .eq(before.bytes().rev())
                    && model[at + 1..]
                        .bytes()
                        .filter(significant)
                        .take(after.len())
                        .map(|b| b.to_ascii_lowercase())
                        .eq(after.bytes())
            });
        }
        model
            .to_lowercase()
            .replace(['_', '-'], "")
            .contains(compact)
    }
}

impl From<&str> for LibraryQuery {
    fn from(text: &str) -> Self {
        let mut query = Self::default();
        query.change(|s| s.push_str(text));
        query
    }
}

impl LibraryQuery {
    fn change(&mut self, edit: impl FnOnce(&mut String)) {
        edit(&mut self.text);
        self.cache = None;
        self.terms.clear();
        // Quoted filenames are literal, even when they contain filter words.
        for (i, part) in self.text.to_lowercase().split('"').enumerate() {
            if i % 2 == 1 {
                self.terms.push(LibraryTerm {
                    word: part.to_owned(),
                    is_slot: false,
                    filename: true,
                    numeric: None,
                });
            } else {
                self.add_words(part);
            }
        }
    }

    fn add_words(&mut self, text: &str) {
        // Resolve multi-word category names before interpreting game codes such
        // as "hand" (bags) or "head" (face).
        let mut words = text.split_whitespace().peekable();
        while let Some(word) = words.next() {
            let mut term = word;
            if matches!(word, "left" | "right") && words.peek() == Some(&"hand") {
                words.next();
                let prop = words.peek() == Some(&"prop");
                if prop {
                    words.next();
                }
                term = match (word, prop) {
                    ("left", true) => "p_ph_l_hand",
                    ("left", false) => "p_lhand",
                    (_, true) => "p_ph_r_hand",
                    (_, false) => "p_rhand",
                };
            }
            let compact = term.replace(['_', '-'], "");
            let numeric = compact
                .as_bytes()
                .iter()
                .rposition(u8::is_ascii_digit)
                .map(|at| (at, compact));
            self.terms.push(LibraryTerm {
                is_slot: pack::SLOTS.contains(&term),
                filename: false,
                word: term.to_owned(),
                numeric,
            });
        }
    }

    fn toggle(&mut self, gender: bool, value: bool) {
        let facet = if gender {
            &mut self.female
        } else {
            &mut self.props
        };
        *facet = (*facet != Some(value)).then_some(value);
        if !gender && self.props.is_some_and(|props| {
            self.slot.is_some_and(|slot| slot.starts_with("p_") != props)
        }) {
            self.slot = None;
        }
        self.cache = None;
    }

    fn build_searchable(x: &pack::Item) -> String {
        let mut text = format!(
            "{} {} {} {} {} {} {}",
            Path::new(&x.model)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            x.gender,
            x.slot,
            x.index,
            x.tags.join(" "),
            x.source_group,
            slot_name(&x.slot)
        );
        for label in x.labels.values().chain(x.texture_labels.values()) {
            text.push(' ');
            text.push_str(label);
        }
        if text.is_ascii() {
            text.make_ascii_lowercase();
            return text;
        }
        text.to_lowercase()
    }

    fn matches(&self, x: &pack::Item) -> bool {
        let mut local = None;
        self.matches_with(x, &mut local)
    }

    fn matches_with(&self, x: &pack::Item, searchable: &mut Option<String>) -> bool {
        if self
            .female
            .is_some_and(|female| x.gender != if female { "female" } else { "male" })
            || self
                .props
                .is_some_and(|prop| x.slot.starts_with("p_") != prop)
            || self.slot.is_some_and(|slot| x.slot != slot)
        {
            return false;
        }
        if self
            .text
            .get(..6)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("group:"))
        {
            return x
                .source_group
                .trim()
                .eq_ignore_ascii_case(self.text[6..].trim());
        }
        if let Some(label) = self
            .text
            .get(..4)
            .filter(|p| p.eq_ignore_ascii_case("tag:"))
            .map(|_| &self.text[4..])
        {
            return x
                .tags
                .iter()
                .any(|t| t.trim().eq_ignore_ascii_case(label.trim()) && !bulk::reserved(t.trim()));
        }
        self.terms.iter().all(|term| match term.word.as_str() {
            _ if term.filename => term.matches_filename(x),
            "male" | "female" => x.gender == term.word,
            "props" | "prop" => x.slot.starts_with("p_"),
            "clothing" => !x.slot.starts_with("p_"),
            "reserved" => x.reserved_drawable || !x.reserved_textures.is_empty(),
            word if word.starts_with("collection:") => x
                .collection
                .eq_ignore_ascii_case(&word["collection:".len()..]),
            "durty" => x.durty_origin.is_some(),
            "durty-changed" => x
                .durty_origin
                .as_ref()
                .is_some_and(|o| !o.changed_at_import.is_empty()),
            "options-pending" => x.durty_options.as_ref().is_some_and(|o| !o.reviewed),
            "audio-pending" => x.behavior.pending_durty_audio.is_some(),
            code if term.is_slot => x.slot == code,
            word => {
                let fields = searchable.get_or_insert_with(|| Self::build_searchable(x));
                let matches = |s: &str| {
                    if s.is_ascii() && word.is_ascii() && !word.is_empty() {
                        s.as_bytes()
                            .windows(word.len())
                            .any(|w| w.eq_ignore_ascii_case(word.as_bytes()))
                    } else {
                        s.to_lowercase().contains(word)
                    }
                };
                // Keep large texture lists out of the per-garment search cache.
                let file_matches = |path: &String| path.rsplit(['/', '\\']).next().is_some_and(matches);
                fields.contains(word)
                    || term.matches_model(&x.model)
                    || (word.ends_with(".ytd") && x.textures.iter().any(file_matches))
                    || (word.ends_with(".ydd") && x.alternates.iter().any(file_matches))
                    || x.durty_origin.as_ref().is_some_and(|origin| {
                        matches(&origin.model)
                            || origin
                                .creator
                                .as_ref()
                                .is_some_and(|credit| matches(&credit.name))
                            || origin.textures.iter().any(|(_, name)| matches(name))
                    })
            }
        })
    }

    fn rows(&mut self, items: &[pack::Item], revision: u64) -> Option<Arc<Vec<usize>>> {
        if self.terms.is_empty()
            && self.female.is_none()
            && self.props.is_none()
            && self.slot.is_none()
        {
            return None;
        }
        if let Some((version, count, rows)) = &self.cache
            && *version == revision
            && *count == items.len()
        {
            return Some(rows.clone());
        }
        let started = std::env::var_os("VCLOTH_PROFILE").map(|_| std::time::Instant::now());
        let mut index = match self.searchable.take() {
            Some((v, c, buf)) if v == revision && c == items.len() => buf,
            _ => vec![None; items.len()],
        };
        let filter = |offset: usize, fields: &mut [Option<String>]| {
            fields
                .iter_mut()
                .enumerate()
                .filter_map(|(i, text)| {
                    let row = offset + i;
                    self.matches_with(&items[row], text).then_some(row)
                })
                .collect::<Vec<_>>()
        };
        const CHUNK: usize = 4096;
        let rows = Arc::new(if items.len() < 4 * CHUNK {
            filter(0, &mut index)
        } else {
            use rayon::prelude::*;
            // Each worker fills only its own range of the lazy text index.
            // Indexed collection keeps project order even for uneven matches.
            let parts: Vec<_> = index
                .par_chunks_mut(CHUNK)
                .enumerate()
                .map(|(n, fields)| filter(n * CHUNK, fields))
                .collect();
            let mut rows = Vec::with_capacity(parts.iter().map(Vec::len).sum());
            for part in parts {
                rows.extend(part);
            }
            rows
        });
        self.searchable = Some((revision, items.len(), index));
        self.cache = Some((revision, items.len(), rows.clone()));
        if let Some(started) = started {
            eprintln!(
                "library rows={} matches={} search_us={}",
                items.len(),
                rows.len(),
                started.elapsed().as_micros()
            );
        }
        Some(rows)
    }
}

fn panel_target(panel: Size<Pixels>, scale_factor: f32) -> Option<[usize; 2]> {
    let width = f32::from(panel.width) * scale_factor;
    let height = f32::from(panel.height) * scale_factor;
    if !width.is_finite() || !height.is_finite() || width < 1. || height < 1. {
        return None;
    }
    let scale = 1.0_f32
        .min(2048. / (width * height).sqrt())
        .min(3072. / width.max(height));
    Some([width, height].map(|n| (n * scale).round().max(1.) as usize))
}

// The original capture includes the wide panel's empty margins. Remove
// symmetric transparent borders once at pin time so the narrower comparison
// pane can fit the garment without changing the captured camera center.
fn comparison_still(frame: &Arc<RenderImage>) -> Arc<RenderImage> {
    let Some(bytes) = frame.as_bytes(0) else {
        return frame.clone();
    };
    let size = frame.size(0);
    let (w, h) = (size.width.0 as usize, size.height.0 as usize);
    let (mut mx, mut my) = (w, h);
    for (y, row) in bytes.chunks_exact(w * 4).enumerate() {
        for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] != 0 {
                mx = mx.min(x.min(w - 1 - x));
                my = my.min(y.min(h - 1 - y));
            }
        }
    }
    if mx == w {
        return frame.clone();
    }
    let trim =
        |dim: usize, margin: usize| margin.saturating_sub(((dim - 2 * margin) * 9).div_ceil(182));
    let (x, y) = (trim(w, mx), trim(h, my));
    if x == 0 && y == 0 {
        return frame.clone();
    }
    let (width, height) = (w - 2 * x, h - 2 * y);
    let data = image::RgbaImage::from_fn(width as u32, height as u32, |u, v| {
        let at = ((v as usize + y) * w + u as usize + x) * 4;
        image::Rgba([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    });
    Arc::new(RenderImage::new(vec![image::Frame::new(data)]))
}

// Match vWeaponsStudio's exponential wheel response. Equal travel produces
// the same magnification whether GPUI coalesces events or sends fine deltas.
fn wheel_zoom(current: f32, pixels: f32, maximum: f32) -> f32 {
    if !pixels.is_finite() {
        return current;
    }
    (current * (pixels * 0.0025).exp()).clamp(0.1, maximum)
}

fn contained_point(
    bounds: Bounds<Pixels>,
    pos: Point<Pixels>,
    [w, h]: [usize; 2],
) -> Option<[f32; 2]> {
    let scale =
        (f32::from(bounds.size.width) / w as f32).min(f32::from(bounds.size.height) / h as f32);
    if !scale.is_finite() || scale <= 0. {
        return None;
    }
    Some([
        0.5 + f32::from(pos.x - bounds.center().x) / (w as f32 * scale),
        0.5 + f32::from(pos.y - bounds.center().y) / (h as f32 * scale),
    ])
}

#[derive(Default)]
struct PendingRender(Option<std::sync::Weak<()>>);

// One timer follows the last camera change in a burst. Its weak ticket
// also lets a background tab recover if the callback ran in another tab.
#[derive(Default)]
struct CameraSettle {
    pending: PendingRender,
    deadline: Option<std::time::Instant>,
}

impl CameraSettle {
    const DELAY: std::time::Duration = std::time::Duration::from_millis(150);

    fn active(&self) -> bool {
        self.pending.active()
    }

    fn moved(&mut self, now: std::time::Instant) -> Option<Arc<()>> {
        self.deadline = Some(now + Self::DELAY);
        (!self.active()).then(|| self.pending.begin())
    }

    fn remaining(&self, marker: &Arc<()>, now: std::time::Instant) -> Option<std::time::Duration> {
        let ticket = self.pending.0.as_ref()?;
        if !ticket.ptr_eq(&Arc::downgrade(marker)) {
            return None;
        }
        Some(self.deadline?.saturating_duration_since(now))
    }
}

#[derive(Default)]
struct SelectionRequest(progress::Cancellation);

impl Drop for SelectionRequest {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

// Only the selected row owns the strong request. Skip obsolete queued I/O
// and drop superseded meshes on the worker instead of the GPUI thread.
fn decode_selection<T>(
    request: &std::sync::Weak<SelectionRequest>,
    decode: impl FnOnce() -> T,
) -> Option<T> {
    let token = request.upgrade()?.0.clone();
    let result = progress::with_cancellation(Some(token), decode);
    (request.strong_count() != 0).then_some(result)
}

// An empty viewport has no previous image to identify the request. Match the
// decoded scene instead, so a late result cannot overwrite a failed selection.
enum RenderOrigin {
    Image(Arc<RenderImage>),
    Empty(std::sync::Weak<preview::Preview>),
}

impl RenderOrigin {
    fn matches(&self, image: Option<&Arc<RenderImage>>, scene: Option<&SharedScene>) -> bool {
        match self {
            Self::Image(old) => image.is_some_and(|current| Arc::ptr_eq(current, old)),
            Self::Empty(old) => {
                image.is_none() && scene.is_some_and(|v| old.as_ptr() == Arc::as_ptr(&v.0))
            }
        }
    }
}

impl PendingRender {
    fn active(&self) -> bool {
        self.0.as_ref().is_some_and(|job| job.strong_count() != 0)
    }

    fn requested(&mut self, dirty: bool) -> bool {
        // A dialog or another tab can receive and discard our callback.
        // An expired, unacknowledged ticket requests one replacement frame.
        if self.active() {
            return false;
        }
        self.0.take().is_some() || dirty
    }

    fn begin(&mut self) -> Arc<()> {
        let ticket = Arc::new(());
        self.0 = Some(Arc::downgrade(&ticket));
        ticket
    }

    fn finish(&mut self, ticket: &Arc<()>) -> bool {
        if self
            .0
            .as_ref()
            .is_some_and(|job| job.ptr_eq(&Arc::downgrade(ticket)))
        {
            self.0 = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod viewport_size_tests {
    #[test]
    fn superseded_selection_skips_queued_decode_and_discards_inflight_result() {
        use std::sync::Arc;
        let selected = Arc::new(super::SelectionRequest::default());
        let request = Arc::downgrade(&selected);
        assert_eq!(super::decode_selection(&request, || 42), Some(42));
        let discarded = super::decode_selection(&request, || {
            drop(selected);
            assert!(crate::progress::checkpoint().is_err());
            43
        });
        assert_eq!(discarded, None);
        assert!(crate::progress::checkpoint().is_ok());
        let skipped: Option<()> = super::decode_selection(&request, || panic!("obsolete decode"));
        assert!(skipped.is_none());
    }

    #[test]
    fn empty_viewport_rejects_replaced_and_failed_scenes() {
        use super::{RenderOrigin, SharedScene, preview::Preview};
        let first = SharedScene::from(Preview::default());
        let origin = RenderOrigin::Empty(std::sync::Arc::downgrade(&first.0));
        assert!(origin.matches(None, Some(&first)));
        drop(first);
        assert!(!origin.matches(None, None));
        let next = SharedScene::from(Preview::default());
        assert!(!origin.matches(None, Some(&next)));
    }

    #[test]
    fn orbit_burst_extends_one_deadline_and_ignores_old_callbacks() {
        use super::CameraSettle;
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let mut timer = CameraSettle::default();
        let marker = timer.moved(now).unwrap();
        for i in 1..=120 {
            assert!(timer.moved(now + Duration::from_millis(i)).is_none());
        }
        assert_eq!(
            timer.remaining(&marker, now + CameraSettle::DELAY),
            Some(Duration::from_millis(120))
        );
        assert_eq!(
            timer.remaining(&marker, now + Duration::from_secs(1)),
            Some(Duration::ZERO)
        );
        assert!(timer.pending.finish(&marker));
        let next = timer.moved(now).unwrap();
        assert_eq!(timer.remaining(&marker, now), None);
        drop(next);
        assert!(timer.pending.requested(false));
    }

    #[test]
    fn discarded_frame_is_retried_once_on_return() {
        let mut editor = super::PendingRender::default();
        let mut other = super::PendingRender::default();
        assert!(!editor.requested(false));
        assert!(editor.requested(true));
        let job = editor.begin();
        assert!(!editor.requested(true));
        let unrelated = other.begin();
        assert!(!other.finish(&job));
        assert!(other.active());
        drop(job);
        assert!(editor.requested(false));
        assert!(!editor.requested(false));
        let retry = editor.begin();
        assert!(!editor.finish(&unrelated));
        assert!(editor.finish(&retry));
        drop(retry);
        assert!(!editor.requested(false));
        assert!(other.finish(&unrelated));
    }

    use super::{contained_point, panel_target, wheel_zoom};
    use gpui::{Bounds, point, px, size};

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires Windows GPUI. Use an isolated desktop to include maximized windows."]
    fn simulated_monitor_dpi_changes() {
        use gpui::{AppContext, Application, TitlebarOptions, WindowOptions};
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        use windows::Win32::{Foundation::{LPARAM, RECT, WPARAM}, UI::WindowsAndMessaging::*};
        let finished = Arc::new(AtomicBool::new(false));
        let passed = finished.clone();
        Application::new().run(move |cx| {
            let title = format!("vClothTool DPI test {}", std::process::id());
            let handle = cx.open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: Some(TitlebarOptions {
                        title: Some(title.clone().into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| super::Studio::blank(cx.focus_handle())),
            ).unwrap();
            cx.spawn(async move |cx| {
                let hwnd = unsafe { FindWindowW(None, &windows::core::HSTRING::from(title)) }.unwrap();
                let mut pid = 0;
                unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
                assert_eq!(pid, std::process::id());
                for maximized in [false, true] {
                    if maximized {
                        if !std::env::var("VCLOTH_TEST_DESKTOP").is_ok_and(|s| s.starts_with("vcloth-test-")) {
                            break;
                        }
                        unsafe { let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED); }
                        assert!(unsafe { IsZoomed(hwnd) }.as_bool());
                    }
                    for dpi in [96usize, 120, 144, 192, 96] {
                        let mut outer = RECT::default();
                        let mut client = RECT::default();
                        // Keep device dimensions fixed so Windows may omit WM_SIZE.
                        unsafe {
                            GetWindowRect(hwnd, &mut outer).unwrap();
                            SendMessageW(hwnd, WM_DPICHANGED, Some(WPARAM(dpi | (dpi << 16))),
                                Some(LPARAM(&outer as *const RECT as isize)));
                            GetClientRect(hwnd, &mut client).unwrap();
                        }
                        let scale = dpi as f32 / 96.;
                        handle.update(cx, |_, window, _| {
                            assert_eq!(window.scale_factor(), scale);
                            let viewport = window.viewport_size();
                            assert_eq!((f32::from(viewport.width) * scale).round() as i32, client.right);
                            assert_eq!((f32::from(viewport.height) * scale).round() as i32, client.bottom);
                        }).unwrap();
                    }
                }
                passed.store(true, Ordering::SeqCst);
                cx.update(|cx| cx.quit());
            }).detach();
        });
        assert!(finished.load(Ordering::SeqCst));
    }

    #[test]
    fn wheel_zoom_tracks_distance_and_stops_at_limits() {
        let fine = (0..48).fold(1., |zoom, _| wheel_zoom(zoom, 1., 8.));
        let step = wheel_zoom(1., 48., 8.);
        assert!((fine - step).abs() < 0.00001);
        assert!(wheel_zoom(1., 1., 8.) < 1.003);
        assert!((wheel_zoom(step, -48., 8.) - 1.).abs() < 0.00001);
        assert_eq!(wheel_zoom(0.1, -48., 8.), 0.1);
        assert_eq!(wheel_zoom(8., 48., 8.), 8.);
        assert_eq!(wheel_zoom(10., 48., 10.), 10.);
        assert_eq!(wheel_zoom(1., f32::NAN, 8.), 1.);
    }

    #[test]
    fn monitor_scale_preserves_pointer_alignment_and_work_area() {
        let panel = Bounds::new(point(px(17.), px(39.)), size(px(720.), px(400.)));
        let pointer = point(px(197.), px(339.));
        for dpi in [1., 1.25, 1.5, 2.] {
            let target = panel_target(panel.size, dpi).unwrap();
            assert_eq!(target, [(720. * dpi) as usize, (400. * dpi) as usize]);
            assert_eq!(contained_point(panel, pointer, target), Some([0.25, 0.75]));
            let large = panel_target(size(px(2500.), px(1200.)), dpi).unwrap();
            assert!(large[0] <= 3072 && large[0] * large[1] <= 4_200_000);

            let desktop = Bounds::new(
                point(px(-1920. / dpi), px(24.)),
                size(px(1920. / dpi), px(1040. / dpi)),
            );
            let initial = super::studio_window_bounds(desktop);
            assert_eq!(initial.center(), desktop.center());
            assert!(initial.size.width + px(20.) <= desktop.size.width);
            assert!(initial.size.height + px(48.) <= desktop.size.height);
            if dpi == 1. {
                assert_eq!(initial.size, size(px(1260.), px(820.)));
            }
        }
    }

    #[test]
    fn aspect_and_pointer_follow_the_displayed_frame() {
        assert_eq!(panel_target(size(px(0.), px(800.)), 1.), None);
        assert_eq!(panel_target(size(px(400.), px(400.)), 1.), Some([400, 400]));
        for (w, h) in [(400., 900.), (900., 400.), (1800., 320.), (800., 800.)] {
            let [x, y] = panel_target(size(px(w), px(h)), 1.).unwrap();
            assert!(x.max(y) <= 3072 && x * y <= 4200000);
            assert!(x as f32 >= w && y as f32 >= h);
            assert!((x as f32 / y as f32 - w / h).abs() < 0.02);
        }
        let b = Bounds::new(point(px(20.), px(40.)), size(px(900.), px(400.)));
        assert_eq!(contained_point(b, b.center(), [900, 400]), Some([0.5, 0.5]));
        assert_eq!(contained_point(b, b.origin, [900, 400]), Some([0., 0.]));
        // While resizing, the previous square frame is still centered.
        assert_eq!(
            contained_point(b, point(px(270.), px(40.)), [800, 800]),
            Some([0., 0.])
        );
    }
}

#[cfg(test)]
mod query_tests {
    use super::{Arc, LibraryQuery, pack};
    #[test]
    fn searches_durty_import_names() {
        let mut item = pack::Item::default();
        assert!(!LibraryQuery::from("durty").matches(&item));
        item.durty_origin = Some(Box::new(crate::dct::Origin {
            creator: Some(Box::new(crate::dct::Creator {
                name: "Coastal Studio".into(),
                description: String::new(),
                support_url: String::new(),
                website_url: String::new(),
            })),
            model: "Lost_Jacket.ydd".into(),
            drawable: 5,
            gender: "male".into(),
            slot: "jbib".into(),
            textures: vec![(7, "SEA_Blue.ytd".into())],
            changed_at_import: vec!["Texture 07".into()],
        }));
        assert!(LibraryQuery::from("durty jacket sea_blUE COASTAL").matches(&item));
        assert!(LibraryQuery::from("durty-changed jacket").matches(&item));
        assert!(LibraryQuery::from(r#"durty "SEA_Blue.ytd""#).matches(&item));
        assert!(!LibraryQuery::from("durty red").matches(&item));
        item.textures = vec!["a.ytd".into(); 8];
        assert_eq!(item.texture_label(7), Some("SEA_Blue.ytd"));
        item.set_texture_label(7, "Café red").unwrap();
        assert!(LibraryQuery::from("CAFÉ red").matches(&item));
        item.move_texture(7, 1).unwrap();
        assert_eq!(item.texture_label(1), Some("Café red"));
        assert_eq!(item.texture_label(7), None);
        item.remove_texture(0).unwrap();
        assert_eq!(item.texture_label(0), Some("Café red"));
        item.set_texture_label(0, "").unwrap();
        assert_eq!(item.texture_label(0), None);
        assert!(item.set_texture_label(0, "bad\nname").is_err());
        assert!(item.set_texture_label(0, &"é".repeat(257)).is_err());
        item.reserved_textures.insert(0);
        assert!(item.set_texture_label(0, "reserved").is_err());
    }
    #[test]
    fn pending_audio_filter() {
        let mut i = pack::Item {
            slot: "jbib".into(),
            ..Default::default()
        };
        let q = LibraryQuery::from("audio-pending jbib");
        assert!(!q.matches(&i));
        i.durty_options = Some(Box::new(crate::dct::ImportedOptions {
            switches: vec!["Motorcycle helmet".into()],
            reviewed: false,
        }));
        assert!(LibraryQuery::from("options-pending").matches(&i));
        i.durty_options.as_mut().unwrap().reviewed = true;
        assert!(!LibraryQuery::from("options-pending").matches(&i));
        i.behavior.pending_durty_audio = Some(42);
        assert!(q.matches(&i));
        assert!(!LibraryQuery::from("audio-pending feet").matches(&i));
    }

    #[test]
    fn tag_query_is_exact_and_excludes_behavior() {
        let item = pack::Item {
            source_group: " Summer street ".into(),
            tags: vec!["Summer street".into(), "hides-hair".into()],
            ..Default::default()
        };
        assert!(LibraryQuery::from("group:summer STREET").matches(&item));
        assert!(!LibraryQuery::from("group:summer").matches(&item));
        assert!(LibraryQuery::from("tag:summer STREET").matches(&item));
        assert!(!LibraryQuery::from("tag:summer").matches(&item));
        assert!(!LibraryQuery::from("tag:hides-hair").matches(&item));
        assert!(LibraryQuery::from("summer").matches(&item));
    }

    #[test]
    fn numeric_model_search_matches_original_path_normalization() {
        for input in [
            "0", "_0-", "000", "0_0-0_u", "JBIB000U", "00-u.ydd", "1a1", "11a11", "11a12",
            "1_1a-11B", "1/2", r"1\2", "1.2", "1–2", "ÉTÉ42", "İ7", "帽子3", "٢", "abc", "---",
        ] {
            let query = LibraryQuery::from(input);
            let [term] = query.terms.as_slice() else {
                panic!("Expected one search term for {input:?}");
            };
            let word = input.to_lowercase();
            for model in [
                "",
                "0",
                "___---",
                "JBIB__0-0_0--U.YDD",
                "jbib0_00",
                "000000_u.ydd",
                "11a11a11B",
                "1_a_1-1-A1_1--b",
                "11a12",
                "11a1",
                "1_/2",
                r"C:\Pack1\2\coat.ydd",
                "1-.2",
                "1–2",
                "1 2",
                "ÉTÉ_4-2/coat.ydd",
                "İ_7.ydd",
                "帽子-3.ydd",
                "٢",
                "abc",
            ] {
                let expected = word.bytes().any(|b| b.is_ascii_digit())
                    && model
                        .to_lowercase()
                        .replace(['_', '-'], "")
                        .contains(&word.replace(['_', '-'], ""));
                assert_eq!(
                    term.matches_model(model),
                    expected,
                    "{input:?} in {model:?}"
                );
            }
        }
    }

    #[test]
    fn separator_search_keeps_filters() {
        let item = pack::Item {
            model: "accs_000_u.ydd".into(),
            slot: "accs".into(),
            gender: "female".into(),
            ..Default::default()
        };
        for text in ["accs000", "accs-000", "accs_000"] {
            let mut q = LibraryQuery::from(text);
            q.female = Some(true);
            q.slot = Some("accs");
            assert!(q.matches_with(&item, &mut None));
            q.change(String::clear);
            assert_eq!((q.female, q.slot), (Some(true), Some("accs")));
        }
    }

    #[test]
    fn filters_separate_gender_slot_and_free_text() {
        let items: Vec<_> = [
            ("male", "jbib"),
            ("female", "jbib"),
            ("male", "p_head"),
            ("male", "head"),
        ]
        .into_iter()
        .map(|(gender, slot)| pack::Item {
            gender: gender.into(),
            slot: slot.into(),
            model: "female_head_009.ydd".into(),
            tags: vec!["Blue".into()],
            collection: "summer".into(),
            source_group: "Uniform".into(),
            ..Default::default()
        })
        .collect();
        for (text, expected) in [
            ("collection:summer male tops", vec![0]),
            ("collection:other", vec![]),
            ("male blue tops", vec![0]),
            ("TOPS female", vec![1]),
            ("head", vec![3]),
            ("uniform props blue", vec![2]),
            ("p_head male", vec![2]),
        ] {
            assert_eq!(
                LibraryQuery::from(text).rows(&items, 0).unwrap().as_ref(),
                &expected
            );
        }
        let mut q = LibraryQuery::default();
        q.toggle(true, false);
        assert_eq!(&**q.rows(&items, 0).unwrap(), &[0, 2, 3]);
        q.toggle(false, true);
        assert_eq!(&**q.rows(&items, 0).unwrap(), &[2]);
        q.toggle(true, true);
        assert!(q.rows(&items, 0).unwrap().is_empty());
        q.toggle(true, true);
        q.toggle(false, true);
        assert!(q.rows(&items, 0).is_none());
    }
    #[test]
    fn library_titles_prefer_display_names_and_identify_reserved_drawables() {
        let mut item = pack::Item {
            model: "mp_m_freemode_01^jbib_014_u.ydd".into(),
            ..Default::default()
        };
        assert_eq!(super::garment_title(&item), "jbib_014_u.ydd");
        item.labels.insert("en".into(), "Denim jacket".into());
        assert_eq!(super::garment_title(&item), "Denim jacket");
        assert!(LibraryQuery::from("jbib_014_u.ydd").matches(&item));
        item.labels.insert("en".into(), "  ".into());
        item.reserved_drawable = true;
        assert_eq!(super::garment_title(&item), "Reserved ID");
    }

    #[test]
    fn library_search_finds_texture_and_alternate_filenames_without_parent_folders() {
        let item = pack::Item {
            model: "tee.ydd".into(),
            textures: vec!["".into(), "archive/Café_blue.ytd".into()],
            alternates: vec!["archive/short_sleeve.ydd".into()],
            ..Default::default()
        };
        assert!(LibraryQuery::from("CAFÉ_blue.YTD tee").matches(&item));
        assert!(LibraryQuery::from("short_sleeve.ydd").matches(&item));
        assert!(!LibraryQuery::from("archive/Café_blue.ytd").matches(&item));
        assert!(!LibraryQuery::from("blue").matches(&item));
    }

    #[test]
    fn quoted_filenames_keep_spaces_punctuation_and_filter_words_literal() {
        let item = pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: r"C:\Pack\male prop (1).ydd".into(),
            alternates: vec!["archive/left hand prop.ydd".into()],
            textures: vec![String::new(), "archive/Café  [A]+#1.ytd".into()],
            physics: Some("pack/top 1.yld".into()),
            ..Default::default()
        };
        for text in [
            r#""male prop (1).YDD""#,
            r#"female "left hand prop.ydd" jbib"#,
            r#""CAFÉ  [a]+#1.ytd" "top 1.yld""#,
        ] {
            let mut fields = None;
            assert!(LibraryQuery::from(text).matches_with(&item, &mut fields), "{text}");
            assert!(fields.is_none());
        }
        for text in [
            r#""prop (1).ydd""#,
            r#""archive/left hand prop.ydd""#,
            r#"male "male prop (1).ydd""#,
            r#""Café [A]+#1.ytd""#,
            r#""""#,
        ] {
            assert!(!LibraryQuery::from(text).matches(&item), "{text}");
        }
        let mut query = LibraryQuery::from(r#""male prop (1).ydd""#);
        query.toggle(true, false);
        assert!(!query.matches(&item));
    }

    #[test]
    fn category_search_accepts_creator_names_and_game_codes() {
        for slot in pack::SLOTS {
            let item = pack::Item {
                slot: slot.into(),
                ..Default::default()
            };
            assert!(LibraryQuery::from(slot).matches(&item));
            assert!(LibraryQuery::from(super::slot_name(slot)).matches(&item));
        }
        let top = pack::Item {
            slot: "jbib".into(),
            ..Default::default()
        };
        assert!(LibraryQuery::from("TOPS").matches(&top));
        assert!(!LibraryQuery::from("shoes").matches(&top));
    }
    #[test]
    fn large_library_search_keeps_order_and_filter_semantics_across_chunks() {
        let mut items = vec![pack::Item::default(); 20_501];
        for (i, item) in items.iter_mut().enumerate() {
            item.gender = if i % 2 == 0 { "female" } else { "male" }.into();
            item.model = format!("shirts/tee_{:03}_u.ydd", i % 64);
            if i % 3 == 0 {
                item.tags.push("Café".into());
            }
            if i % 4096 == 0 {
                item.textures = ('a'..='z').map(|letter| format!("tee_diff_000_{letter}.ytd")).collect();
            }
        }
        let mut query = LibraryQuery::default();
        for text in ["female", "tee", "tee03", "tag:Café", "male café", "missing", "diff_000_z.ytd"] {
            query.change(|s| *s = text.to_owned());
            let expected: Vec<_> = items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| query.matches(item).then_some(i))
                .collect();
            let found = query.rows(&items, 1).unwrap();
            assert_eq!(*found, expected, "{text}");
            assert!(Arc::ptr_eq(&found, &query.rows(&items, 1).unwrap()));
        }
    }

    #[test]
    fn library_query_reuses_rows_and_tracks_edits_at_scale() {
        let mut items = vec![pack::Item::default(); 100_000];
        items[99_999].tags.push("Café Denim".into());
        let mut query = LibraryQuery::default();
        assert!(query.rows(&items, 0).is_none());
        query.change(|text| text.push_str("CAFÉ d"));
        let first = query.rows(&items, 0).unwrap();
        assert_eq!(&*first, &[99_999]);
        assert!(Arc::ptr_eq(&first, &query.rows(&items, 0).unwrap()));
        items.swap(0, 99_999);
        assert_eq!(&*query.rows(&items, 1).unwrap(), &[0]);
        query.change(|text| text.push('x'));
        assert!(query.rows(&items, 1).unwrap().is_empty());
        query.change(String::clear);
        assert!(query.rows(&items, 1).is_none());
    }
}
#[derive(Clone, Copy)]
struct GarmentDrag {
    tab: usize,
    revision: u64,
    from: usize,
}

impl Render for GarmentDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .px_3()
            .py_2()
            .bg(rgb(ACTIVE))
            .text_color(rgb(0xffffff))
            .child(format!("Garment {}", self.from + 1))
    }
}
#[derive(Clone, Copy)]
struct VariationDrag {
    tab: usize,
    garment: usize,
    revision: u64,
    from: usize,
}

impl Render for VariationDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .px_3()
            .py_2()
            .bg(rgb(ACTIVE))
            .text_color(rgb(0xffffff))
            .child(format!("Texture {}", self.from + 1))
    }
}

// Keep the finer Windows timer resolution scoped to the motion task.
// Dropping a cancelled GPUI future also releases the request.
#[cfg(windows)]
mod playback_clock {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(period: u32) -> u32;
        fn timeEndPeriod(period: u32) -> u32;
    }

    pub(super) struct Resolution(());

    pub(super) fn acquire() -> Option<Resolution> {
        // Both functions take a millisecond value and retain no pointers.
        (unsafe { timeBeginPeriod(1) } == 0)
            .then_some(())
            .map(Resolution)
    }

    impl Drop for Resolution {
        fn drop(&mut self) {
            // Each successful request must be balanced with the same period.
            unsafe {
                timeEndPeriod(1);
            }
        }
    }
}

enum HistoryEntry {
    Project(Box<project::history::Snapshot>),
    Look(outfit::library::history::Change),
    Rename(outfit::library::rename::Rename),
}

impl HistoryEntry {
    fn snapshot(&self) -> Option<&project::history::Snapshot> {
        match self {
            Self::Project(p) => Some(p),
            _ => None,
        }
    }
    fn snapshot_mut(&mut self) -> Option<&mut project::history::Snapshot> {
        match self {
            Self::Project(p) => Some(p),
            _ => None,
        }
    }
}

// Automation and export jobs still require a completed frame.
thread_local! {
    static INTERACTIVE_DRAW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(windows)]
#[derive(Default)]
struct PresentationPool {
    device: Option<windows::Win32::Graphics::Direct3D11::ID3D11Device>,
    size: [usize; 2],
    frames: Vec<Arc<gpui::NativeFrame>>,
}

#[cfg(windows)]
impl PresentationPool {
    fn acquire(&mut self, size: [usize; 2]) -> Option<Arc<gpui::NativeFrame>> {
        let device = self.device.as_ref()?;
        if self.size != size {
            self.frames.clear();
            self.size = size;
        }
        if let Some(frame) = self.frames.iter().find(|v| Arc::strong_count(v) == 1) {
            return Some(frame.clone());
        }
        if self.frames.len() >= 3 {
            return None;
        }
        let frame = Arc::new(gpui::NativeFrame::new(device, size[0] as u32, size[1] as u32).ok()?);
        self.frames.push(frame.clone());
        Some(frame)
    }
}

#[derive(Clone)]
enum LibraryRow {
    Category {
        slot: &'static str,
        count: usize,
        expanded: bool,
    },
    Subfolder {
        key_idx: usize,
        name: String,
        count: usize,
        expanded: bool,
    },
    Item(usize),
}

#[derive(Clone, Copy)]
struct LibraryThumb {
    top: f32,
    height: f32,
    travel: f32,
    maximum: f32,
    offset: f32,
}

#[derive(Clone, Copy)]
struct LibraryDrag {
    start_y: f32,
    start_offset: f32,
    maximum: f32,
    travel: f32,
}

impl LibraryThumb {
    fn new(track: f32, viewport: f32, maximum: f32, offset: f32) -> Self {
        let height = if maximum > 0. {
            (track * viewport / (viewport + maximum)).max(track * 0.08)
        } else {
            track
        };
        let travel = (track - height).max(0.);
        let offset = offset.clamp(0., maximum);
        let top = if maximum > 0. {
            travel * (offset / maximum)
        } else {
            0.
        };
        Self {
            top,
            height,
            travel,
            maximum,
            offset,
        }
    }

    fn begin(self, y: f32, origin: f32) -> Option<LibraryDrag> {
        if self.travel <= 0. || self.maximum <= 0. {
            return None;
        }
        let local = y - origin;
        // Grab anywhere on the thumb without moving the list. A click on the
        // track centers the thumb at the pointer before dragging.
        let start_offset = if (self.top..=self.top + self.height).contains(&local) {
            self.offset
        } else {
            ((local - self.height / 2.) / self.travel).clamp(0., 1.) * self.maximum
        };
        Some(LibraryDrag {
            start_y: y,
            start_offset,
            maximum: self.maximum,
            travel: self.travel,
        })
    }
}

impl LibraryDrag {
    fn offset(self, y: f32) -> f32 {
        (self.start_offset + (y - self.start_y) / self.travel * self.maximum)
            .clamp(0., self.maximum)
    }

    fn apply(self, scroll: &UniformListScrollHandle, y: Pixels) {
        let state = scroll.0.borrow();
        let mut point = state.base_handle.offset();
        point.y = -px(self.offset(f32::from(y)));
        state.base_handle.set_offset(point);
    }
}

#[cfg(test)]
mod library_thumb_tests {
    use super::LibraryThumb;
    #[test]
    fn library_thumb_tracks_grab_position_and_clamps_to_viewport() {
        let thumb = LibraryThumb::new(500., 500., 5_000_000., 2_500_000.);
        assert_eq!((thumb.top, thumb.height), (230., 40.));
        for y in [330., 337., 350., 370.] {
            let drag = thumb.begin(y, 100.).unwrap();
            assert_eq!(drag.offset(y), 2_500_000.);
            assert_eq!(drag.offset(y + 230.), 5_000_000.);
            assert_eq!(drag.offset(y - 230.), 0.);
            assert_eq!(drag.offset(y + 600.), 5_000_000.);
        }
        let top = LibraryThumb::new(500., 500., 500., 0.);
        assert_eq!(top.begin(350., 100.).unwrap().offset(350.), 0.);
        assert_eq!(top.begin(475., 100.).unwrap().offset(475.), 500.);
        assert!(
            LibraryThumb::new(500., 500., 0., 0.)
                .begin(5., 0.)
                .is_none()
        );
    }
}
struct LibraryCache<T> {
    revision: u64,
    count: usize,
    visible: Option<Arc<Vec<usize>>>,
    rows: Arc<Vec<T>>,
}

impl<T> LibraryCache<T> {
    fn matches(&self, revision: u64, count: usize, visible: Option<&Arc<Vec<usize>>>) -> bool {
        self.revision == revision
            && self.count == count
            && match (&self.visible, visible) {
                (None, None) => true,
                (Some(previous), Some(current)) => Arc::ptr_eq(previous, current),
                _ => false,
            }
    }
}

#[derive(Default, Clone)]
enum UpdateStatus {
    #[default]
    Pending,
    Hidden,
    Ready,
    Failed,
    Reveal(PathBuf),
}

impl UpdateStatus {
    fn badge(&self) -> Option<(&'static str, ui::Tone)> {
        match self {
            Self::Ready => Some(("Update ready", ui::Tone::Success)),
            Self::Failed => Some(("Update failed", ui::Tone::Warning)),
            _ => None,
        }
    }

    // A startup check may finish while a native dialog owns the document.
    // Never overwrite a newer manual check with the earlier startup result.
    fn finish_startup(&mut self, result: Self) {
        if matches!(self, Self::Pending) {
            *self = result;
        }
    }
}

struct Studio {
    #[cfg(windows)]
    presentation: Arc<std::sync::Mutex<PresentationPool>>,
    #[cfg(test)]
    new_project_picker: Option<Option<PathBuf>>,
    // Only the foreground studio owns the flat list of inactive documents.
    tabs: Vec<Studio>,
    active: usize,
    server: Option<mcp_http::LocalServer>,
    update_status: UpdateStatus,
    stamp: project::Stamp,
    recent: Option<PathBuf>,
    recents: Vec<PathBuf>,
    session: Option<session::Session>,
    settle: CameraSettle,
    camera_dirty: bool,
    motion_frame_ready: bool,
    preview_dirty: bool,
    frame_scene: std::sync::Weak<preview::Preview>,
    panel_render_size: [usize; 2],
    tab_layout_changed: bool,
    pending_render: PendingRender,
    pending_selection: Option<Arc<SelectionRequest>>,
    selection_frames: std::collections::VecDeque<SelectionFrame>,
    // The previous garment stays visible through both decode and GPU rendering.
    awaiting_selection_frame: bool,
    decoding: std::sync::Weak<()>,
    orbit: Option<Point<Pixels>>,
    floor: bool,
    pinned_floor: Option<f32>,
    clearance_mm: Option<i32>,
    turntable: Option<(std::time::Instant, f32)>,
    motion_timer: Option<std::time::Instant>,
    busy: bool,
    pending_close: Option<PendingClose>,
    cancellation: Option<progress::Cancellation>,
    recovery_index: Option<usize>,
    dropped: Vec<PathBuf>,
    quick: Option<quick_look::Viewer>,
    review: Option<import_review::Review>,
    import_job: std::sync::Weak<import_scan::Job>,
    texture_sizes: Option<(Arc<import_scan::Job>, Box<import_scan::SizeReview>)>,
    pending_update: Option<updates::github::Pending>,
    scanned_import: Option<Box<import_scan::Prepared>>,
    local_copies: Option<Vec<session::LocalCopy>>,
    history_panel: Option<[Vec<String>; 2]>,
    history_warnings: Vec<String>,
    versions: Option<Vec<project::backups::Entry>>,
    changes: Option<change_view::Viewer>,
    batch_review: Option<Box<batch_review::BatchReview>>,
    pack_review: Option<Box<pack_optimise::Review>>,
    shop_review: Option<shop_review::Review>,
    port_review: Option<port_view::Review>,
    durty_picker: Option<durty_picker::Picker>,
    fit: fit::session::FitSession,
    details: Option<details::Draft>,
    tools: tools::State,
    // Undo and draft snapshots may still refer to a generated YTD after a save.
    generated_variations: Vec<tempfile::TempDir>,
    palette: Option<shortcuts::Palette>,
    import_options: bool,
    build_wizard: bool,
    build_target: u8,
    settings_modal: bool,
    settings_section: usize,
    modal_cursor: Option<usize>,
    keyboard_region: Option<(usize, usize)>,
    advanced_item: bool,
    advanced_texture: bool,
    advanced_outfit: bool,
    issues_only: bool,
    slot_picker_open: bool,
    slot_cursor: usize,
    context_menu: Option<(MenuTarget, Point<Pixels>)>,
    library_collapsed: bool,
    inspector_collapsed: bool,
    wardrobe: wardrobe::Wardrobe,
    library_width: f32,
    inspector_width: f32,
    resizing_sidebar: Option<(bool, f32, f32)>,
    library_drag: Option<LibraryDrag>,
    tools_menu_open: bool,
    file_menu: Option<bool>,
    file_cursor: usize,
    group_by_category: bool,
    collapsed_categories: std::collections::BTreeSet<String>,
    collapsed_subfolders: std::collections::BTreeSet<String>,
    subfolder_keys: Vec<String>,
    library_positions: Vec<usize>,
    subfolder_draft: Option<(&'static str, ui::TextInput)>,
    search_input: ui::TextInput,
    cached_asset_sizes: Option<(usize, usize, u64, u64, u64)>,
    query: Option<LibraryQuery>,
    thumbnail_epoch: std::time::Instant,
    start_focus: Option<usize>,
    focus: FocusHandle,
    path: Option<PathBuf>,
    p: Project,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    dirty: bool,
    pending_draft: bool,
    draft_revision: u64,
    autosave: project::autosave::Session,
    index: usize,
    texture: usize,
    view: Option<SharedScene>,
    frame: Option<Arc<RenderImage>>,
    // Pointer hits must use the projection of the published frame while
    // the worker is rendering a newer camera position.
    frame_camera: preview::ViewportCamera,
    frame_status: FrameStatus,
    frame_rate: frame_rate::Meter,
    camera_slot: usize,
    camera: [f32; 3],
    pan: [f32; 2],
    expanded: bool,
    item_section: Option<ItemSection>,
    uhd: bool,
    transparent: bool,
    renderer: DesktopRenderer,
    message: String,
    notice: (String, bool),
    diagnostic: String,
}
impl Studio {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut studio = Self::blank(cx.focus_handle());
        studio.recent = last_project();
        if let Some(path) = session_file() {
            studio.recents = session::recent_projects(&path.with_file_name("recent.json"));
        }
        studio
    }
    fn blank(focus: FocusHandle) -> Self {
        Self {
            #[cfg(test)]
            new_project_picker: None,
            tabs: vec![],
            active: 0,
            server: None,
            update_status: UpdateStatus::Pending,
            stamp: None,
            recent: None,
            recents: Vec::new(),
            session: None,
            #[cfg(windows)]
            presentation: Default::default(),
            settle: CameraSettle::default(),
            camera_dirty: false,
            motion_frame_ready: false,
            preview_dirty: false,
            frame_scene: Default::default(),
            panel_render_size: [800; 2],
            tab_layout_changed: false,
            pending_render: Default::default(),
            pending_selection: None,
            selection_frames: Default::default(),
            awaiting_selection_frame: false,
            decoding: Default::default(),
            orbit: None,
            floor: false,
            pinned_floor: None,
            clearance_mm: None,
            turntable: None,
            motion_timer: None,
            busy: false,
            pending_close: None,
            cancellation: None,
            recovery_index: None,
            dropped: vec![],
            quick: None,
            review: None,
            import_job: Default::default(),
            texture_sizes: None,
            pending_update: None,
            scanned_import: None,
            local_copies: None,
            history_panel: None,
            history_warnings: Vec::new(),
            versions: None,
            changes: None,
            batch_review: None,
            pack_review: None,
            shop_review: None,
            port_review: None,
            durty_picker: None,
            fit: fit::session::FitSession::default(),
            details: None,
            tools: Default::default(),
            generated_variations: Vec::new(),
            palette: None,
            import_options: false,
            build_wizard: false,
            build_target: 0,
            settings_modal: false,
            settings_section: 0,
            modal_cursor: None,
            keyboard_region: None,
            advanced_item: false,
            advanced_texture: false,
            advanced_outfit: false,
            issues_only: false,
            slot_picker_open: false,
            slot_cursor: 0,
            context_menu: None,
            library_collapsed: false,
            inspector_collapsed: false,
            wardrobe: wardrobe::Wardrobe::default(),
            library_width: 278.,
            inspector_width: 356.,
            resizing_sidebar: None,
            library_drag: None,
            tools_menu_open: false,
            file_menu: None,
            file_cursor: 0,
            group_by_category: true,
            collapsed_categories: Default::default(),
            collapsed_subfolders: Default::default(),
            subfolder_keys: Vec::new(),
            library_positions: Vec::new(),
            subfolder_draft: None,
            search_input: ui::TextInput::default(),
            cached_asset_sizes: None,
            query: None,
            thumbnail_epoch: std::time::Instant::now(),
            start_focus: None,
            focus,
            path: None,
            p: Project::default(),
            undo: vec![],
            redo: vec![],
            dirty: false,
            pending_draft: false,
            draft_revision: 0,
            autosave: Default::default(),
            index: 0,
            texture: 0,
            view: None,
            frame: None,
            frame_camera: preview::ViewportCamera::new([0., 0., 1.], [0., 0.]),
            frame_status: FrameStatus::default(),
            frame_rate: Default::default(),
            camera_slot: 0,
            camera: [0., 0., 1.],
            pan: [0., 0.],
            expanded: false,
            item_section: None,
            uhd: false,
            transparent: true,
            renderer: DesktopRenderer::default(),
            message: "Your project filename becomes the FiveM resource name.".into(),
            notice: Default::default(),
            diagnostic: String::new(),
        }
    }
    fn has_export_content(&self) -> bool {
        !self.p.items.is_empty() || !self.p.tattoos.is_empty() || !self.p.makeup.is_empty()
    }

    #[cfg(test)]
    fn commands(&self, filter: &str) -> Vec<(&str, Action)> {
        self.window_commands(filter, f32::INFINITY)
    }

    fn window_commands(&self, filter: &str, width: f32) -> Vec<(&str, Action)> {
        if let Some(query) = filter.strip_prefix("Presets > ") {
            return self.preset_commands(query);
        }
        if let Some(query) = filter.strip_prefix("Clips > ") {
            return self.clip_commands(query);
        }
        use crate::Action::*;
        if let Some(rows) = shortcuts::menu(filter) {
            return rows;
        }
        if let Some(value) = filter.strip_prefix("Tags > ") {
            let filter = value.to_ascii_uppercase().replace(' ', "_");
            let tags = self
                .p
                .items
                .get(self.index)
                .and_then(|i| i.restrictions(self.texture).ok())
                .unwrap_or_default();
            let mut options: Vec<_> = pack::shop::RESTRICTIONS
                .iter()
                .copied()
                .filter(|s| s.contains(&filter))
                .map(|s| (s, ToggleRestriction(s)))
                .collect();
            options.sort_by_key(|(s, _)| (!tags.iter().any(|t| t == s), *s != filter));
            if !tags.is_empty() && "CLEAR_ALL_RESTRICTIONS".starts_with(&filter) {
                options.insert(
                    tags.len().min(options.len()),
                    ("Clear all restrictions", ClearRestrictions),
                );
            }
            return options;
        }
        if let Some(value) = filter.strip_prefix("Store > ") {
            let filter = value.to_ascii_lowercase();
            return pack::shop::STORES
                .iter()
                .enumerate()
                .filter(|(_, s)| s.0.to_ascii_lowercase().contains(&filter))
                .map(|(i, s)| (s.0, SetStore(i)))
                .collect();
        }
        if let Some(value) = filter.strip_prefix("Price  $ ") {
            return value
                .parse::<i32>()
                .ok()
                .filter(|v| *v >= 0)
                .map(|v| vec![("Apply shop price", SetPrice(v as u32))])
                .unwrap_or_default();
        }
        if let Some(value) = filter.strip_prefix("Start at ") {
            return value
                .parse::<usize>()
                .ok()
                .filter(|i| {
                    (1..=self.p.items.len().saturating_sub(self.tools.selected.len()) + 1)
                        .contains(i)
                })
                .map(|i| vec![("Move marked here", MoveBlock(i - 1))])
                .unwrap_or_default();
        }
        if let Some(value) = filter.strip_prefix("Position ") {
            return value
                .parse::<usize>()
                .ok()
                .filter(|i| (1..=self.p.items.len()).contains(i))
                .map(|i| vec![("Move here", MoveGarment(self.index, i - 1))])
                .unwrap_or_default();
        }
        let mut commands = vec![("New project", New), ("Open project", Open)];
        if self.path.is_none() {
            commands.push(("Quick preview", QuickLook));
        }
        commands.extend([
            ("Settings", OpenSettings),
            (
                "Import project ZIP, FiveM ZIP or clothing ZIPs and RPFs",
                ImportArchive,
            ),
            ("From FiveM resource", FromFiveM),
            (
                "Import grzyClothTool JSON or Durty Cloth Tool project",
                FromClothProject,
            ),
            ("Import grzy folder", FromGrzyFolder),
            ("Select Durty garments", PickDurty),
            ("Import Durty folder", FromDurtyFolder),
            ("Select grzy garments", PickDurty),
            ("MCP connection settings", SettingsSection(2)),
            ("Recover local edits", BrowseLocalCopies),
            ("Export diagnostics", ExportDiagnostics),
            ("Save crash report", CrashReport),
            ("Save third-party notices", ThirdPartyNotices),
            ("Check for GitHub updates", GithubUpdate),
            ("Check private update", CheckUpdate),
            ("Show staged update", ShowUpdate),
            ("Use staged update on startup", PreferUpdate(true)),
            ("Use original version on startup", PreferUpdate(false)),
            ("Configure private updates", ConfigureUpdate(false)),
            ("Disable private updates", ConfigureUpdate(true)),
            ("Prepare portable update", PrepareUpdate),
            ("Restore previous build", RestoreBuild),
            ("New from editor preset", NewFromPreset),
        ]);
        if self.path.is_some() {
            commands.extend([
                ("Close project tab   Ctrl+W", CloseTab),
                ("Operation history", HistoryLog),
                ("Project settings", SettingsSection(1)),
            ]);
            commands.push(("New from settings", NewFromSettings));
            commands.push(("Export editor preset", ExportEditorPreset));
            commands.push(("New project group", Tool(tools::Tool::CreateName(true))));
            commands.push(("New project tag", Tool(tools::Tool::CreateName(false))));
            commands.push(("Browse garment groups", Tool(tools::Tool::GroupCatalog)));
            commands.push(("Browse project tags", Tool(tools::Tool::TagCatalog)));
            if !self.tools.profiles.is_empty() {
                commands.push(("Build copy elsewhere", Tool(tools::Tool::ProfileCopy)));
                commands.push(("Update managed resource", Tool(tools::Tool::Managed(false))));
                if let Some(profile) = self.tools.profiles.get(self.tools.profile) {
                    if profile.can_rollback() {
                        commands.push(("Roll back export", Tool(tools::Tool::Managed(true))));
                    }
                    if profile.can_redo() {
                        commands.push(("Redo export", Tool(tools::Tool::RedoExport)));
                    }
                }
                if self.tools.profiles.len() > 1 {
                    commands.push(("Next export profile", Tool(tools::Tool::ProfileNext)));
                }
            }
            if self.p.items.is_empty() && (!self.p.tattoos.is_empty() || !self.p.makeup.is_empty())
            {
                commands.push(("Build resource", Build));
                commands.push(("Validate project", Tool(tools::Tool::Check)));
                commands.push(("Save validation report", Tool(tools::Tool::Report)));
            }
            if (!self.p.makeup.is_empty() || !self.p.tattoos.is_empty())
                && (self.p.items.is_empty() || self.p.addon)
            {
                commands.extend([
                    ("Build alt:V resource", Tool(tools::Tool::AltV)),
                    (
                        "Build single-player DLC",
                        Tool(tools::Tool::Dlc(dlc::Target::SinglePlayer)),
                    ),
                    (
                        "Build RAGE MP DLC",
                        Tool(tools::Tool::Dlc(dlc::Target::RageMp)),
                    ),
                ]);
            }
            commands.extend([
                ("Toggle Legacy and Enhanced builds", Tool(tools::Tool::Dual)),
                ("Choose Enhanced folder", Tool(tools::Tool::ChooseEnhanced)),
            ]);
            if self.has_export_content() {
                commands.extend([
                    ("Export project ZIP", Tool(tools::Tool::Archive(false))),
                    ("Export FiveM ZIP", Tool(tools::Tool::ExportZip)),
                ]);
            }
            commands.push(("Add makeup to project", Tool(tools::Tool::AttachMakeup)));
            commands.push(("Assign makeup file", Tool(tools::Tool::AssignMakeup)));
            if !self.p.makeup.is_empty() {
                commands.push((
                    "Replace selected makeup YTD",
                    Tool(tools::Tool::ReplaceMakeup(
                        self.tools.makeup_index.min(self.p.makeup.len() - 1),
                    )),
                ));
                commands.push((
                    "Build selected makeup",
                    Tool(tools::Tool::BuildMakeup(
                        self.tools.makeup_index.min(self.p.makeup.len() - 1),
                    )),
                ));
            }
            if let Some(index) = if self.p.tattoos.len() == 1 {
                Some(0)
            } else {
                self.p
                    .tattoos
                    .iter()
                    .position(|d| d.spec.identity() == self.tools.tattoo.identity())
            } {
                commands.push((
                    "Build saved tattoo or badge",
                    Tool(tools::Tool::BuildDesign(index)),
                ));
            }
            if self.p.items.is_empty() && self.p.tattoos.is_empty() {
                commands.extend([
                    ("Setup add on", Setup(SetupChoice::Addon)),
                    ("Setup stable IDs", Setup(SetupChoice::Stable)),
                    ("Setup replacement", Setup(SetupChoice::Replacement)),
                ]);
            }
            if self.p.addon {
                commands.push(("Toggle fill reserved IDs on import", ToggleFillIds));
            }
            if self.p.tattoos.len() == 1 {
                commands.push(("Edit tattoo details", Tool(tools::Tool::TattooDetails(0))));
            }
            if self.p.addon && !self.p.items.is_empty() {
                commands.push((
                    "Set garment collection",
                    Tool(tools::Tool::CollectionName(
                        tools::CollectionTarget::Current,
                    )),
                ));
                if !self.tools.selected.is_empty() {
                    commands.push((
                        "Set marked collection",
                        Tool(tools::Tool::CollectionName(tools::CollectionTarget::Marked)),
                    ));
                }
            }
            if self.p.addon {
                commands.push(("Toggle Durty clothes dump", ToggleClothesDump));
            }
            commands.extend([
                ("Default to male for unprefixed imports", Gender(false)),
                ("Default to female for unprefixed imports", Gender(true)),
                ("Project details and notes", ProjectDetails),
                ("Toggle FiveM group folders", ToggleGroupFolders),
                ("Toggle FiveM category folders", ToggleCategoryFolders),
                ("Toggle Durty tattoos dump", ToggleTattoosDump),
                ("Toggle linked assets", ToggleLinkedAssets),
                ("Toggle Auto DXT on import", ToggleAutoCompressImports),
                ("Toggle duplicate model review", ToggleReviewDuplicates),
                ("Toggle draft autosave", ToggleDraftAutosave),
                ("Toggle keep IDs on remove", ToggleKeepIds),
                ("Save project", Save),
                ("Undo project edit", Undo),
                ("Redo project edit", Redo),
                ("Save as   Ctrl+Shift+S", SaveAs),
                ("Browse project backups", BrowseVersions),
                ("Restore backup", Recover(1)),
                ("Restore autosaved draft", Recover(0)),
                ("Restore backup 2 saves ago", Recover(2)),
                ("Restore backup 3 saves ago", Recover(3)),
                ("Restore backup 4 saves ago", Recover(4)),
                ("Restore backup 5 saves ago", Recover(5)),
                ("Pull shared revision", Tool(tools::Tool::Pull)),
                ("Publish shared revision", Tool(tools::Tool::Publish)),
                (
                    "Open numbered revision",
                    Tool(tools::Tool::CheckoutRevision),
                ),
                ("Inspect ped or makeup", Tool(tools::Tool::ExtraCheck)),
                ("Build ped or makeup", Tool(tools::Tool::ExtraBuild)),
                ("Create tattoo", Tool(tools::Tool::TattooPanel)),
                ("Import tattoo folder", Tool(tools::Tool::TattooFolder)),
                (
                    "Resource report for open projects",
                    Tool(tools::Tool::ResourceReport),
                ),
                ("Import folder", Import),
                ("Review folder for duplicate models", ReviewImport),
                ("Recover Durty sounds from FiveM", RecoverAudio),
                ("Recover Durty flags from FiveM", RecoverFlags),
                ("Recover Durty shop from FiveM", RecoverShop),
                ("Import files", Tool(tools::Tool::Files)),
                ("Find garment", Search),
                ("Compare with saved", CompareSaved),
                ("Compare projects", CompareProject),
                ("Restore snapshot", RestoreSnapshot),
                ("Merge projects into a new copy", MergeProject),
                ("Reload from disk", ReloadProject),
                ("Locate missing assets", LocateAssets),
                ("Save snapshot", SnapshotProject),
                ("Export catalogue", Tool(tools::Tool::Catalog(false))),
                ("Import translations", Tool(tools::Tool::Catalog(true))),
                ("Verify resource", Tool(tools::Tool::Verify)),
                (
                    "Extract makeup folder",
                    Tool(tools::Tool::MakeupFolder(true)),
                ),
                (
                    "Build makeup folder",
                    Tool(tools::Tool::MakeupFolder(false)),
                ),
                (
                    "Build makeup from PNG folder or DDS images",
                    Tool(tools::Tool::MakeupPngs),
                ),
                ("Open makeup stack", Tool(tools::Tool::MakeupStack(false))),
                ("Preview makeup layer", Tool(tools::Tool::MakeupTry(true))),
                ("Makeup from PNG", Tool(tools::Tool::Makeup)),
                ("Port FiveM resource", Tool(tools::Tool::Port)),
                ("Port for grzy", Tool(tools::Tool::PortGrzy)),
                (
                    "Migrate merged and optimised IDs",
                    Tool(tools::Tool::MigrateIds(
                        crate::port_view::MigrationMode::Combined,
                    )),
                ),
                (
                    "Verify migration backup",
                    Tool(tools::Tool::MigrationBackup(false)),
                ),
                (
                    "Restore migration backup",
                    Tool(tools::Tool::MigrationBackup(true)),
                ),
                (
                    "Migrate clothing IDs",
                    Tool(tools::Tool::MigrateIds(
                        crate::port_view::MigrationMode::Plain,
                    )),
                ),
                (
                    "Migrate optimised clothing IDs",
                    Tool(tools::Tool::MigrateIds(
                        crate::port_view::MigrationMode::Optimised,
                    )),
                ),
                (
                    "Migrate merged clothing IDs",
                    Tool(tools::Tool::MigrateIds(
                        crate::port_view::MigrationMode::Merged,
                    )),
                ),
            ]);
            if let Some((index, layer)) = self.tools.makeup_layers.iter().enumerate().next_back() {
                commands.push(("Save makeup stack", Tool(tools::Tool::MakeupStack(true))));
                if self.tools.makeup_layers.iter().any(|l| l.visible && l.opacity > 0) {
                    commands.push(("Export makeup layers PNG", Tool(tools::Tool::MakeupExport(false))));
                    commands.push(("Build makeup layers", Tool(tools::Tool::MakeupExport(true))));
                }
                if self.p.items.get(self.index).is_some_and(|item| {
                    self.tools.makeup_active(item, item.textures.get(self.texture).map(Path::new))
                }) {
                    use extras::LayerEdit::*;
                    let edit = |op| Tool(tools::Tool::MakeupEdit(index, op));
                    commands.push(("Remove last makeup layer", Tool(tools::Tool::MakeupTry(false))));
                    commands.push((if layer.visible {
                        "Hide top makeup layer"
                    } else {
                        "Show top makeup layer"
                    }, edit(Toggle)));
                    if layer.opacity > 0 {
                        commands.push(("Decrease makeup opacity", edit(Dim)));
                    }
                    if layer.opacity < 100 {
                        commands.push(("Increase makeup opacity", edit(Brighten)));
                    }
                    if index > 0 {
                        commands.push(("Move top makeup layer down", edit(Down)));
                    }
                }
            }
            {
                use wardrobe::layouts::{Command::*, Slot::*};
                commands.extend([
                    ("Browse workspace", WorkspaceLayout(Recall(Browse))),
                    ("Textures workspace", WorkspaceLayout(Recall(Textures))),
                    ("Issues workspace", WorkspaceLayout(Recall(Issues))),
                    (
                        "Save current layout as browse workspace",
                        WorkspaceLayout(Store(Browse)),
                    ),
                    (
                        "Save current layout as textures workspace",
                        WorkspaceLayout(Store(Textures)),
                    ),
                    (
                        "Save current layout as issues workspace",
                        WorkspaceLayout(Store(Issues)),
                    ),
                    ("Reset browse workspace", WorkspaceLayout(Reset(Browse))),
                    ("Reset textures workspace", WorkspaceLayout(Reset(Textures))),
                    ("Reset issues workspace", WorkspaceLayout(Reset(Issues))),
                ]);
                if !self.p.items.is_empty() && !self.expanded && !self.tools.tattoo_open
                    && self.quick.is_none() && !self.busy && self.tools.editor.is_none()
                {
                    let (left, right) = self.sidebar_widths(width);
                    // Start from the displayed sizes, just like dragging a divider.
                    let space = width - 340.
                        - if self.library_collapsed { 0. } else { left + 6. }
                        - if self.inspector_collapsed { 0. } else { right + 6. };
                    let grow = space.clamp(0., 24.);
                    for (label, library, delta) in [
                        ("Widen library panel", true, grow),
                        ("Narrow library panel", true, -24.),
                        ("Widen inspector panel", false, grow),
                        ("Narrow inspector panel", false, -24.),
                    ] {
                        let widths = if library && !self.library_collapsed {
                            [wardrobe::layouts::library_width(left + delta), right]
                        } else if !library && !self.inspector_collapsed {
                            [left, wardrobe::layouts::inspector_width(right + delta)]
                        } else {
                            continue;
                        };
                        if widths != [left, right] {
                            commands.push((label, ResizeSidebar { library, widths }));
                        }
                    }
                }
            }
            commands.extend([
                (
                    "Garment grid",
                    Browser(wardrobe::Change::Layout(wardrobe::Mode::Grid)),
                ),
                (
                    "Garment catalogue",
                    Browser(wardrobe::Change::Layout(wardrobe::Mode::Catalogue)),
                ),
                (
                    "Garment list",
                    Browser(wardrobe::Change::Layout(wardrobe::Mode::List)),
                ),
                (
                    "Compare marked garments",
                    Browser(wardrobe::Change::Layout(wardrobe::Mode::Compare)),
                ),
                ("Toggle favourite", Browser(wardrobe::Change::Favourite)),
            ]);
            for &(label, name) in crate::outfit::BUNDLED_MOTIONS
                .iter()
                .chain(crate::outfit::MOTION_TRANSITIONS)
            {
                commands.push((label, Tool(tools::Tool::LoadMotion(name))));
            }
            commands.push(("Find motion preset", Tool(tools::Tool::BrowseMotionPresets)));
            commands.push(("Open motion preset", Tool(tools::Tool::OpenMotionPreset)));
            commands.push(("Save motion preset", Tool(tools::Tool::SaveMotionPreset)));
            commands.push(("Find animation clip", Tool(tools::Tool::BrowseClips)));
            commands.push(("Load YCD or XML", Tool(tools::Tool::Clips)));
            commands.push((
                "Scan motion for clipping",
                Tool(tools::Tool::ScanClipping(false)),
            ));
            commands.push((
                "Detailed clipping scan",
                Tool(tools::Tool::ScanClipping(true)),
            ));
            commands.push((
                "Refine clipping around pose",
                Tool(tools::Tool::RefineClipping),
            ));
            commands.push(("Full clipping timeline", Tool(tools::Tool::FullTimeline)));
            commands.push(("Worst clipped pose", Tool(tools::Tool::ClippingStep(0))));
            commands.push(("Frame crossings", Tool(tools::Tool::FrameCrossings)));
            commands.push(("Next clipped pose", Tool(tools::Tool::ClippingStep(1))));
            commands.push(("Previous clipped pose", Tool(tools::Tool::ClippingStep(-1))));
            commands.push((
                "Toggle clipping pair view",
                Tool(tools::Tool::ClippingPairs),
            ));
            commands.push(("Next clipping layer", Tool(tools::Tool::ClippingLayer(1))));
            commands.push((
                "Previous clipping layer",
                Tool(tools::Tool::ClippingLayer(-1)),
            ));
            commands.push(("Clear clipping scan", Tool(tools::Tool::ClearScan)));
            commands.push((
                "Switch clipping between body and garment pairs",
                Tool(tools::Tool::BetweenGarments),
            ));
            commands.push(("Auto-check clipping", AutoClipping));
            commands.push(("Highlight clipping", Tool(tools::Tool::DetectClipping)));
            for (label, kind) in wardrobe::SCANS {
                commands.push((label, Tool(tools::Tool::AdvancedDuplicates(kind))));
            }
            if self.p.items.len() > 1 {
                commands.push((
                    "Inspect duplicate groups",
                    Tool(tools::Tool::DuplicateGroups),
                ));
                if let Some(group) = self.tools.duplicate_groups.get(self.tools.duplicate_index) {
                    commands.push((
                        "Previous duplicate group",
                        Tool(tools::Tool::StepDuplicate(true)),
                    ));
                    commands.push((
                        "Next duplicate group",
                        Tool(tools::Tool::StepDuplicate(false)),
                    ));
                    if self.p.addon && self.tools.selected.iter().eq(group.iter()) {
                        commands.push((
                            "Remove exact copies in group",
                            Tool(tools::Tool::CleanGroup),
                        ));
                    }
                }
                commands.push(("Move garment to position", MovePrompt));
                if !self.tools.selected.is_empty() {
                    commands.push(("Move marked garments to position", BlockPrompt));
                }
            }
            if !self.p.items.is_empty() {
                if let Some(item) = self.p.items.get(self.index) {
                    if item.textures.get(self.texture).is_some() {
                        commands.push(("Paint YTD texture", Tool(tools::Tool::Start)));
                    }
                    if self.tools.lod_model.is_some() && self.view.is_some() {
                        commands.push(("Paint embedded YDD texture", Tool(tools::Tool::StartEmbedded)));
                    }
                    if self.view.as_ref().is_some_and(|view| view.section_count() > 0) {
                        use preview::Visibility;
                        if self.tools.editor.is_none() && !self.tools.comparing && !self.tools.tattoo_open {
                            commands.push(("Inspect surface at target (M)", Tool(tools::Tool::MeshPick)));
                        }
                        commands.extend([
                            ("Next mesh", Tool(tools::Tool::MeshStep(1))),
                            ("Previous mesh", Tool(tools::Tool::MeshStep(-1))),
                            ("Hide or show selected mesh", Tool(tools::Tool::MeshVisibility(Visibility::Toggle))),
                            ("Solo selected mesh", Tool(tools::Tool::MeshVisibility(Visibility::Solo))),
                            ("Show all meshes", Tool(tools::Tool::MeshVisibility(Visibility::All))),
                        ]);
                    }
                    if !self.tools.selected.is_empty()
                        && matches!(item.slot.as_str(), "feet" | "p_head" | "berd")
                    {
                        commands.push(("Copy fit to marked", Tool(tools::Tool::CopyFit)));
                    }
                    if matches!(item.slot.as_str(), "berd" | "p_head") {
                        commands.push(("Try with hair", Tool(tools::Tool::TryHair)));
                    }
                    if item.slot == "berd" {
                        commands.push((
                            if item.hides_hair() {
                                "Keep hair with mask"
                            } else {
                                "Hide hair with mask"
                            },
                            Tool(tools::Tool::HideHair),
                        ));
                    }
                    let labels = match item.slot.as_str() {
                        "feet" => Some((
                            "Increase heel height by 0.01",
                            "Decrease heel height by 0.01",
                        )),
                        "p_head" => Some((
                            "Increase hair compression by 0.01",
                            "Decrease hair compression by 0.01",
                        )),
                        _ => None,
                    };
                    if let Some((up, down)) = labels {
                        commands.extend([
                            (up, Tool(tools::Tool::Fit(1))),
                            (down, Tool(tools::Tool::Fit(-1))),
                        ]);
                    }
                }
                commands.extend([
                    ("Copy shop to all variations", CopyShop(false)),
                    ("Copy shop to marked garments", CopyShop(true)),
                    ("Edit shop restrictions", RestrictionsPrompt),
                    ("Assign texture store", StorePrompt),
                    ("Set texture shop price", PricePrompt),
                    ("Build resource", Build),
                    (
                        "Build separate collections",
                        Tool(tools::Tool::BuildCollections),
                    ),
                    ("Build marked garments", Tool(tools::Tool::BuildMarked)),
                    ("Renumber all by gender and slot", Renumber),
                    ("Duplicate garment or prop", Duplicate),
                    ("Fill missing drawable IDs", RepairIds),
                    ("Resolve source IDs", ResolveIds),
                    ("Reserve new drawable ID", ReserveGarment(true)),
                    ("Clear garment and keep drawable ID", ReserveGarment(false)),
                    ("Clear marked garments and keep IDs", ReserveMarked),
                    ("Texture options", ToggleSection(ItemSection::Texture)),
                    ("Model files and physics", ToggleSection(ItemSection::Files)),
                    (
                        "Source and export IDs",
                        ToggleSection(ItemSection::Identifiers),
                    ),
                    ("Replace base drawable", ChangeAsset(pack::Asset::Model)),
                    (
                        "Replace texture variation",
                        ChangeAsset(pack::Asset::Texture(self.texture)),
                    ),
                    (
                        "Attach alternate drawable",
                        ChangeAsset(pack::Asset::AddAlternate),
                    ),
                    (
                        "Attach or replace physics",
                        ChangeAsset(pack::Asset::Physics),
                    ),
                    ("Export marked FiveM ZIP", Tool(tools::Tool::MarkedZip)),
                    (
                        "Package marked project ZIP",
                        Tool(tools::Tool::Archive(true)),
                    ),
                    ("Validate project", Tool(tools::Tool::Check)),
                    ("Verify project from disk", Tool(tools::Tool::CheckDisk)),
                    ("Save validation report", Tool(tools::Tool::Report)),
                    ("Next issue   F8", Tool(self.tools.issue_action(false))),
                    (
                        "Previous issue   Shift+F8",
                        Tool(self.tools.issue_action(true)),
                    ),
                    ("Outfit layers", Tool(tools::Tool::OutfitSection(0))),
                    ("Camera and lighting", Tool(tools::Tool::OutfitSection(1))),
                    ("Motion and animation", Tool(tools::Tool::OutfitSection(2))),
                    (
                        "Clothing rules and alternates",
                        Tool(tools::Tool::OutfitSection(3)),
                    ),
                    ("Split textures", Tool(tools::Tool::SplitTextures)),
                    ("Split all over 26 textures", Tool(tools::Tool::SplitAll)),
                    ("Edit garment name", Tool(tools::Tool::EditName)),
                    ("Edit texture name", Tool(tools::Tool::EditTextureName)),
                    (
                        "Add texture variations",
                        ChangeAsset(pack::Asset::AddTexture),
                    ),
                    ("Reserve new texture slot", ReserveTexture(true)),
                    ("Clear texture and keep slot", ReserveTexture(false)),
                    ("Rename marked garments", Tool(tools::Tool::RenameMarked)),
                    ("Mark search results", Tool(tools::Tool::MarkMatches)),
                    ("Mark over 26 textures", Tool(tools::Tool::MarkOverflow)),
                    ("Find matching models", Tool(tools::Tool::MatchingModels)),
                    ("Merge marked duplicates", Tool(tools::Tool::Merge)),
                    ("Remove all duplicates", Tool(tools::Tool::CleanAll)),
                    (
                        "Remove exact duplicate copies",
                        Tool(tools::Tool::Deduplicate),
                    ),
                    (
                        "Mark oversized YTD textures",
                        Tool(tools::Tool::MarkOversized(false)),
                    ),
                    (
                        "Mark oversized embedded YDD textures",
                        Tool(tools::Tool::MarkOversized(true)),
                    ),
                    (
                        "Mark garments over map limits",
                        Tool(tools::Tool::MarkMapLimits),
                    ),
                    ("Remove tag", Tool(tools::Tool::RemoveTag)),
                    ("Set source group", Tool(tools::Tool::SetGroup)),
                    (
                        "Rename current group",
                        Tool(tools::Tool::RenameCurrentGroup),
                    ),
                    (
                        "Clear current group membership",
                        Tool(tools::Tool::ClearCurrentGroup),
                    ),
                    ("Save preview PNG", Snapshot),
                    ("Save comparison PNG", ComparisonPng),
                    ("Save four views PNG", FourViews),
                    ("Export turntable GIF", TurntableGif),
                    ("Pin texture", Tool(tools::Tool::PinTexture)),
                    ("Compare textures", Tool(tools::Tool::CompareTextures)),
                    ("Pin render", Tool(tools::Tool::Pin)),
                    ("Pin 3D reference", Tool(tools::Tool::PinScene)),
                    ("Compare game screenshot…", Tool(tools::Tool::GameCapture)),
                    ("Before/after wipe", Tool(tools::Tool::Wipe)),
                    ("Ground shadow", Tool(tools::Tool::GroundShadow)),
                    ("Side by side", Tool(tools::Tool::SideBySide)),
                    ("Clear pinned render", Tool(tools::Tool::ClearPin)),
                    ("Optimise entire pack…", Tool(tools::Tool::OptimisePack)),
                    (
                        "Optimise YDD and YTD textures together",
                        Tool(tools::Tool::BatchResources),
                    ),
                    (
                        "Limit texture on export",
                        Tool(tools::Tool::BuildYtdLimit(true)),
                    ),
                    (
                        "Export original texture size",
                        Tool(tools::Tool::BuildYtdLimit(false)),
                    ),
                    (
                        "Limit selected model textures on export",
                        Tool(tools::Tool::BuildYddLimit(true)),
                    ),
                    (
                        "Reset selected model size limits",
                        Tool(tools::Tool::BuildYddLimit(false)),
                    ),
                    (
                        "Repair texture overrides",
                        Tool(tools::Tool::RepairOverrides),
                    ),
                    ("Export UV template", Tool(tools::Tool::Template)),
                    ("Repack UVs in a project copy", RepackUv),
                    ("Repack UVs + auto DXT in a project copy", RepackUvOptimized),
                    ("Fit to Body", Fit(FitAction::TogglePanel)),
                    (
                        "Export all source files including physics and masks",
                        Tool(tools::Tool::SourceOriginals(texture_export::Format::All)),
                    ),
                    (
                        "Export original YDD models",
                        Tool(tools::Tool::SourceOriginals(texture_export::Format::Ydd)),
                    ),
                    (
                        "Export original YTD dictionaries",
                        Tool(tools::Tool::SourceOriginals(texture_export::Format::Ytd)),
                    ),
                    (
                        "Export source textures as PNG",
                        Tool(tools::Tool::SourceOriginals(texture_export::Format::Png)),
                    ),
                    (
                        "Export source textures as DDS",
                        Tool(tools::Tool::SourceOriginals(texture_export::Format::Dds)),
                    ),
                    ("Export thumbnails", Tool(tools::Tool::Thumbs)),
                    (
                        "Toggle alternate thumbnails",
                        Tool(tools::Tool::ThumbnailAlternates),
                    ),
                    (
                        "Export variation thumbnails",
                        Tool(tools::Tool::VariationThumbs),
                    ),
                    (
                        "Keep preview / unpin garment",
                        Tool(tools::Tool::KeepPreview),
                    ),
                    ("Clear preview pins", Tool(tools::Tool::ClearPins)),
                    ("Save outfit", Tool(tools::Tool::PresetSave)),
                    ("Load outfit", Tool(tools::Tool::PresetLoad)),
                    ("Save look in project", SaveLook),
                    ("Open look or repair missing garments", OpenLook),
                    ("Remove a missing garment from a saved look", RemoveLookGap),
                    ("Rename saved look", RenameLook),
                    ("Delete saved look", DeleteLook),
                    ("Add body meshes", Tool(tools::Tool::Base)),
                    ("Add body folder", Tool(tools::Tool::BodyFolder)),
                    (
                        "Save visible ped defaults",
                        Tool(tools::Tool::SaveVisibleDefaults),
                    ),
                    (
                        "Restore ped defaults",
                        Tool(tools::Tool::RestoreBodyDefaults),
                    ),
                    ("Clear ped defaults", Tool(tools::Tool::ClearBodyDefaults)),
                    ("Fit view   F", FitView),
                    (
                        "Toggle fit on selection / keep camera",
                        Tool(tools::Tool::FitSelection),
                    ),
                    ("Toggle preview statistics", Tool(tools::Tool::ViewStats)),
                    (
                        "Preview default character",
                        Tool(tools::Tool::CharacterMode(0)),
                    ),
                    ("Preview custom body", Tool(tools::Tool::CharacterMode(1))),
                    ("Preview garment only", Tool(tools::Tool::CharacterMode(2))),
                    ("Toggle skeleton", Tool(tools::Tool::Skeleton)),
                    ("Toggle mesh pose", Tool(tools::Tool::Pose)),
                    (
                        "Forward reach pose",
                        Tool(tools::Tool::FittingPose(
                            preview::animation::FittingPose::ReachForward,
                        )),
                    ),
                    (
                        "Overhead reach pose",
                        Tool(tools::Tool::FittingPose(
                            preview::animation::FittingPose::ReachOverhead,
                        )),
                    ),
                    (
                        "Torso twist pose",
                        Tool(tools::Tool::FittingPose(
                            preview::animation::FittingPose::TorsoTwist,
                        )),
                    ),
                    (
                        "Crouched idle",
                        Tool(tools::Tool::FittingPose(
                            preview::animation::FittingPose::CrouchedIdle,
                        )),
                    ),
                    (
                        "Seated idle",
                        Tool(tools::Tool::FittingPose(
                            preview::animation::FittingPose::SeatedIdle,
                        )),
                    ),
                    (
                        "Crouch pose",
                        Tool(tools::Tool::FittingPose(
                            preview::animation::FittingPose::Crouch,
                        )),
                    ),
                    (
                        "Sit pose",
                        Tool(tools::Tool::FittingPose(
                            preview::animation::FittingPose::Sit,
                        )),
                    ),
                    (
                        "Use current clip for crouch",
                        Tool(tools::Tool::SaveMotion(
                            preview::animation::FittingPose::Crouch,
                        )),
                    ),
                    (
                        "Use current clip for sit",
                        Tool(tools::Tool::SaveMotion(
                            preview::animation::FittingPose::Sit,
                        )),
                    ),
                    (
                        "Reset crouch shortcut",
                        Tool(tools::Tool::ResetMotion(
                            preview::animation::FittingPose::Crouch,
                        )),
                    ),
                    (
                        "Reset sit shortcut",
                        Tool(tools::Tool::ResetMotion(
                            preview::animation::FittingPose::Sit,
                        )),
                    ),
                    ("Play animation", Tool(tools::Tool::Playback)),
                    (
                        if self.tools.frames.is_empty() {
                            "Load OBJ frame sequence"
                        } else {
                            "Close OBJ frame sequence"
                        },
                        Tool(tools::Tool::Frames),
                    ),
                    ("Previous OBJ frame", Tool(tools::Tool::Step(-1))),
                    ("Next OBJ frame", Tool(tools::Tool::Step(1))),
                    (
                        "Animation speed quarter",
                        Tool(tools::Tool::PlaybackSpeed(tools::MotionSpeed::Quarter)),
                    ),
                    (
                        "Animation speed half",
                        Tool(tools::Tool::PlaybackSpeed(tools::MotionSpeed::Half)),
                    ),
                    (
                        "Animation speed normal",
                        Tool(tools::Tool::PlaybackSpeed(tools::MotionSpeed::Normal)),
                    ),
                    (
                        "Animation speed double",
                        Tool(tools::Tool::PlaybackSpeed(tools::MotionSpeed::Double)),
                    ),
                    ("Toggle wireframe", Tool(tools::Tool::Wire)),
                    ("Reset camera", Reset),
                    (
                        "Lit preview",
                        Tool(tools::Tool::RenderMode(preview::RenderMode::Lit)),
                    ),
                    (
                        "Unlit preview",
                        Tool(tools::Tool::RenderMode(preview::RenderMode::Unlit)),
                    ),
                    (
                        "Clay preview",
                        Tool(tools::Tool::RenderMode(preview::RenderMode::Clay)),
                    ),
                    (
                        "Show mesh normals",
                        Tool(tools::Tool::RenderMode(preview::RenderMode::Normals)),
                    ),
                    (
                        "UV grid",
                        Tool(tools::Tool::RenderMode(preview::RenderMode::Checker)),
                    ),
                    ("Auto-rotate camera   R", Turntable),
                    (
                        "Show hidden outfit garments",
                        Tool(tools::Tool::RestoreLayers),
                    ),
                    (
                        "Only selected garment / restore outfit",
                        Tool(tools::Tool::OnlyActive),
                    ),
                    (
                        "Garment sound and drawable flags",
                        Tool(tools::Tool::BehaviorPanel(true)),
                    ),
                    (
                        "Preview GTA defaults for drawable flags",
                        Tool(tools::Tool::UsualFlags),
                    ),
                    ("Toggle floor grid", Floor),
                    ("Pin or release fitting floor", PinFloor),
                    ("Front view", ViewAngle(0)),
                    ("Side view", ViewAngle(1)),
                    ("Back view", ViewAngle(2)),
                    ("Opposite side view", ViewAngle(-1)),
                    ("Next lighting preset", Tool(tools::Tool::LightNext)),
                    (
                        "Matte skin highlights",
                        Tool(tools::Tool::SkinLight(
                            preview::lighting::SkinHighlights::Matte,
                        )),
                    ),
                    (
                        "Soft skin highlights",
                        Tool(tools::Tool::SkinLight(
                            preview::lighting::SkinHighlights::Soft,
                        )),
                    ),
                    (
                        "Original skin highlights",
                        Tool(tools::Tool::SkinLight(
                            preview::lighting::SkinHighlights::Original,
                        )),
                    ),
                    (
                        "Overcast lighting",
                        Tool(tools::Tool::Light(
                            preview::lighting::LightingPreset::Overcast,
                        )),
                    ),
                    (
                        "Neutral lighting",
                        Tool(tools::Tool::Light(
                            preview::lighting::LightingPreset::Neutral,
                        )),
                    ),
                    (
                        "Game preview lighting",
                        Tool(tools::Tool::Light(preview::lighting::LightingPreset::Game)),
                    ),
                    (
                        "Studio lighting",
                        Tool(tools::Tool::Light(
                            preview::lighting::LightingPreset::Studio,
                        )),
                    ),
                    (
                        "Daylight at noon",
                        Tool(tools::Tool::Light(preview::lighting::LightingPreset::Hour(
                            12,
                        ))),
                    ),
                    (
                        "Golden hour lighting",
                        Tool(tools::Tool::Light(preview::lighting::LightingPreset::Hour(
                            17,
                        ))),
                    ),
                    (
                        "Night lighting",
                        Tool(tools::Tool::Light(preview::lighting::LightingPreset::Hour(
                            0,
                        ))),
                    ),
                    (
                        "Highlight missing maps",
                        Tool(tools::Tool::HighlightMissing),
                    ),
                    (
                        "Choose shared YTD folder",
                        Tool(tools::Tool::SharedMaps(true)),
                    ),
                    (
                        "Clear shared YTD folder",
                        Tool(tools::Tool::SharedMaps(false)),
                    ),
                    ("Attach shared YTD", Tool(tools::Tool::AttachShared(false))),
                    (
                        "Attach shared YTDs to marked",
                        Tool(tools::Tool::AttachShared(true)),
                    ),
                    ("Load HDR lighting", Tool(tools::Tool::LightHdr)),
                    ("Clear HDR lighting", Tool(tools::Tool::LightClear)),
                    ("Camera view 1", CameraSlot(0)),
                    ("Camera view 2", CameraSlot(1)),
                    ("Camera view 3", CameraSlot(2)),
                    ("Save camera", SaveCamera),
                    ("Recall camera", RecallCamera),
                    ("Expand or restore viewport", Expand),
                    ("Switch CPU or GPU renderer", Renderer),
                    ("Cycle antialiasing", Antialiasing),
                    ("Toggle native motion resolution", NativeMotion),
                    ("Cycle GPU memory budget", GpuBudget),
                    ("Cycle texture quality", TextureQuality),
                    ("Toggle 4K PNG", Resolution),
                    ("Cycle background colour", CycleBackdrop),
                    ("Toggle PNG transparency", Transparency),
                ]);
                if self.p.addon
                    && self
                        .p
                        .items
                        .get(self.index)
                        .is_some_and(|i| i.supports_equip_effects())
                {
                    commands.push(("Edit put on effect", Tool(tools::Tool::EditEquip(true))));
                    commands.push(("Edit take off effect", Tool(tools::Tool::EditEquip(false))));
                }
                if self.p.addon
                    && self
                        .p
                        .items
                        .get(self.index)
                        .is_some_and(|i| i.supports_first_person_mask())
                {
                    if !self.tools.selected.is_empty() {
                        commands.push((
                            "Clear marked first person masks",
                            Tool(tools::Tool::BatchMask(pack::MaskEdit::Clear)),
                        ));
                        if self.p.items[self.index].first_person_mask.is_some() {
                            for (label, mode) in [
                                ("Copy mask model to marked", pack::MaskEdit::Model),
                                ("Copy mask offset to marked", pack::MaskEdit::Offset),
                                ("Copy mask and offset to marked", pack::MaskEdit::Both),
                            ] {
                                commands.push((label, Tool(tools::Tool::BatchMask(mode))));
                            }
                        }
                    }
                    for &(label, model) in pack::STOCK_MASKS {
                        commands.push((label, Tool(tools::Tool::MaskPreset(model))));
                    }
                    commands.push(("Set first person mask model", Tool(tools::Tool::MaskName)));
                    commands.push((
                        "Import first person mask assets",
                        Tool(tools::Tool::MaskImport),
                    ));
                    if self.p.items[self.index].first_person_mask.is_some() {
                        commands.push((
                            "Clear first person mask model",
                            Tool(tools::Tool::MaskClear),
                        ));
                    }
                }
                if let Some(item) = self
                    .p
                    .items
                    .get(self.index)
                    .filter(|i| !i.alternates.is_empty())
                {
                    commands.push((
                        "First person model: automatic",
                        Tool(tools::Tool::FirstPersonAlt(None)),
                    ));
                    commands.push((
                        "First person model: off",
                        Tool(tools::Tool::FirstPersonAlt(Some(0))),
                    ));
                    if let Ok(n) = u8::try_from(self.tools.alt)
                        && n > 0
                        && self.tools.alt <= item.alternates.len()
                    {
                        commands.push((
                            "Use shown alternate for first person",
                            Tool(tools::Tool::FirstPersonAlt(Some(n))),
                        ));
                    }
                }
                if let Some(opts) = self
                    .p
                    .items
                    .get(self.index)
                    .and_then(|i| i.durty_options.as_ref())
                {
                    commands.push((
                        "Mark matching Durty settings",
                        Tool(tools::Tool::MarkMatchingOptions),
                    ));
                    if !self.tools.selected.is_empty() {
                        commands.push((
                            if opts.reviewed {
                                "Reopen marked Durty settings"
                            } else {
                                "Review marked Durty settings"
                            },
                            Tool(tools::Tool::ReviewMarkedOptions(!opts.reviewed)),
                        ));
                    }
                    commands.push((
                        if opts.reviewed {
                            "Reopen Durty settings review"
                        } else {
                            "Mark Durty settings reviewed"
                        },
                        Tool(tools::Tool::ReviewOptions),
                    ));
                }
                if let Some(item) = self.p.items.get(self.index)
                    && item.behavior.pending_durty_audio.is_some()
                {
                    commands.push((
                        "Mark matching Durty audio presets",
                        Tool(tools::Tool::MarkAudioPreset),
                    ));
                    commands.extend(
                        pack::audio::presets(&item.slot)
                            .iter()
                            .map(|&name| (name, Tool(tools::Tool::Sound(name)))),
                    );
                }
                commands.extend(
                    tools::INSPECTOR_TABS
                        .iter()
                        .enumerate()
                        .map(|(page, &(_, _, label))| (label, Tool(tools::Tool::Page(page as u8)))),
                );
            }
        }
        commands.push(("Keyboard shortcuts", Shortcut(shortcuts::Command::Menu)));
        if !self.p.items.is_empty() {
            commands.extend([
                (
                    "Copy garment properties",
                    Shortcut(shortcuts::Command::Copy),
                ),
                (
                    "Paste garment properties",
                    Shortcut(shortcuts::Command::Paste),
                ),
                (
                    "Open containing folder · garment",
                    RevealAsset(self.index, None),
                ),
            ]);
            if self
                .p
                .items
                .get(self.index)
                .is_some_and(|item| self.texture < item.textures.len())
            {
                commands.push((
                    "Open containing folder · texture",
                    RevealAsset(self.index, Some(self.texture)),
                ));
            }
        }
        let filter = filter.to_lowercase();
        // Prefer the typed command over incidental substrings in other labels.
        let phrase = filter.split_whitespace().collect::<Vec<_>>().join(" ");
        if !phrase.is_empty() {
            // Match the wording on the start screen and in the inspectors too.
            // Keep the original action list so unavailable commands stay hidden.
            commands.retain(|(label, action)| {
                let aliases = match action {
                    QuickLook => "quick look",
                    FromFiveM => "import fivem resource folder",
                    Tool(tools::Tool::Files) => "choose files import loose ydd ytd",
                    Tool(tools::Tool::Start | tools::Tool::StartEmbedded) => "edit paint brush",
                    Tool(tools::Tool::Check) => "check project validation",
                    Search => "search library",
                    ResizeSidebar { .. } => "resize sidebar width",
                    Build => "export fivem resource",
                    _ => "",
                };
                let label = label.to_lowercase();
                phrase
                    .split_whitespace()
                    .all(|word| label.contains(word) || aliases.contains(word))
            });
            commands.sort_by_cached_key(|(label, _)| {
                let label = label.to_lowercase();
                if label == phrase {
                    0
                } else if label.starts_with(&phrase) {
                    1
                } else if label.contains(&phrase) {
                    2
                } else if !phrase.split_whitespace().all(|word| label.contains(word)) {
                    // An alias must never displace an existing Enter shortcut.
                    usize::MAX
                } else {
                    // With scattered words, prefer the command with less unrelated text.
                    3 + label.len()
                }
            });
        }
        // Append camera shortcuts after ranked results so existing Enter choices stay put.
        if self.path.is_some()
            && !self.p.items.is_empty()
            && self.view.as_ref().is_some_and(|view| view.has_geometry())
        {
            for (label, action) in [
                ("Tilt up", Up),
                ("Tilt down", Down),
                ("Zoom in", ZoomIn),
                ("Zoom out", ZoomOut),
            ] {
                let name = label.to_ascii_lowercase();
                if phrase.split_whitespace().all(|word| name.contains(word)) {
                    commands.push((label, action));
                }
            }
        }
        commands
    }
    fn library_rows(&mut self, visible: Option<&Arc<Vec<usize>>>) -> Arc<Vec<LibraryRow>> {
        // Hold the visible list so copy-on-write edits cannot change a cached
        // layout in place. Only the current layout owns the subfolder keys.
        if let Some(layout) = &self.tools.library_layout
            && layout.matches(self.draft_revision, self.p.items.len(), visible)
        {
            return layout.rows.clone();
        }
        self.tools.library_layout = None;
        let keys = &mut self.subfolder_keys;
        let n = self.p.items.len();
        let mut rows_model: Vec<LibraryRow> = Vec::new();
        keys.clear();
        let source_indices = (0..visible.map_or(n, |v| v.len()))
            .map(|i| visible.map_or(i, |v| v[i]));
        if self.group_by_category && source_indices.len() != 0 {
            let mut by_slot: std::collections::BTreeMap<&str, Vec<usize>> =
                std::collections::BTreeMap::new();
            for idx in source_indices {
                by_slot
                    .entry(self.p.items[idx].slot.as_str())
                    .or_default()
                    .push(idx);
            }
            // Order known GTA slots cleanly, then any custom slots.
            let mut ordered_slots: Vec<(&'static str, Vec<usize>)> = Vec::new();
            for &slot in pack::SLOTS.iter() {
                if let Some(indices) = by_slot.remove(slot) {
                    ordered_slots.push((slot, indices));
                }
            }
            for (slot, indices) in ordered_slots {
                let expanded = !self.collapsed_categories.contains(slot);
                rows_model.push(LibraryRow::Category {
                    slot,
                    count: indices.len(),
                    expanded,
                });
                if !expanded {
                    continue;
                }
                let mut root_items = Vec::new();
                let mut subfolders: std::collections::BTreeMap<&str, Vec<usize>> =
                    std::collections::BTreeMap::new();
                for idx in indices {
                    let grp = self.p.items[idx].source_group.trim();
                    if grp.is_empty() {
                        root_items.push(idx);
                    } else {
                        subfolders.entry(grp).or_default().push(idx);
                    }
                }
                for (sub_name, sub_items) in subfolders {
                    let key = format!("{slot}/{sub_name}");
                    let sub_expanded = !self.collapsed_subfolders.contains(&key);
                    let key_idx = keys.len();
                    keys.push(key);
                    rows_model.push(LibraryRow::Subfolder {
                        key_idx,
                        name: sub_name.to_owned(),
                        count: sub_items.len(),
                        expanded: sub_expanded,
                    });
                    if sub_expanded {
                        for idx in sub_items {
                            rows_model.push(LibraryRow::Item(idx));
                        }
                    }
                }
                for idx in root_items {
                    rows_model.push(LibraryRow::Item(idx));
                }
            }
            for (_other_slot, indices) in by_slot {
                for idx in indices {
                    rows_model.push(LibraryRow::Item(idx));
                }
            }
        } else {
            for idx in source_indices {
                rows_model.push(LibraryRow::Item(idx));
            }
        }

        // Keep keyboard selection and auto-scroll on the same cached layout.
        // A sentinel distinguishes a collapsed or filtered garment from row zero.
        self.library_positions.clear();
        self.library_positions.resize(n, usize::MAX);
        for (pos, row) in rows_model.iter().enumerate() {
            if let LibraryRow::Item(index) = row {
                self.library_positions[*index] = pos;
            }
        }
        let rows = Arc::new(rows_model);
        self.tools.library_layout = Some(LibraryCache {
            revision: self.draft_revision,
            count: n,
            visible: visible.cloned(),
            rows: rows.clone(),
        });
        rows
    }

    fn library_position(&self, index: usize) -> Option<usize> {
        self.library_positions
            .get(index)
            .copied()
            .filter(|&pos| pos != usize::MAX)
    }

    // None starts at the first (or last) visible garment, including when the
    // active row was hidden by folding a category or changing a filter.
    fn library_step(&mut self, current: Option<usize>, forward: bool) -> Option<usize> {
        let visible = self.filtered_rows();
        if self.wardrobe.mode == wardrobe::Mode::List && self.group_by_category {
            let rows = self.library_rows(visible.as_ref());
            let position = current.and_then(|j| self.library_position(j));
            let item = |row: &LibraryRow| match row {
                LibraryRow::Item(index) => Some(*index),
                _ => None,
            };
            return if forward {
                let (head, tail) = rows.split_at(position.map_or(0, |p| p + 1));
                tail.iter().chain(head).find_map(item)
            } else {
                let (head, tail) = rows.split_at(position.unwrap_or(rows.len()));
                head.iter().rev().chain(tail.iter().rev()).find_map(item)
            };
        }
        let n = visible
            .as_ref()
            .map_or(self.p.items.len(), |rows| rows.len());
        if n == 0 {
            return None;
        }
        let pos = current.and_then(|j| match &visible {
            Some(rows) => self.wardrobe.row_position(rows, j),
            None => (j < n).then_some(j),
        });
        let target = match (pos, forward) {
            (Some(i), true) => (i + 1) % n,
            (None, true) => 0,
            (Some(i), false) if i > 0 => i - 1,
            _ => n - 1,
        };
        Some(visible.map_or(target, |rows| rows[target]))
    }

    fn assign_subfolder(&mut self, slot: &str, name: &str) {
        let name = name.trim();
        let mut targets: Vec<_> = if self.tools.selected.is_empty() {
            vec![self.index]
        } else {
            self.tools.selected.iter().copied().collect()
        };
        targets.retain(|&idx| self.p.items.get(idx).is_some_and(|item| item.slot == slot));
        if targets.is_empty() {
            self.message = format!("Select a garment in {} first.", slot_name(slot));
            return;
        }
        if let Err(err) = bulk::check_group_names(name, name) {
            self.message = err.to_string();
            return;
        }
        targets.retain(|&idx| self.p.items[idx].source_group != name);
        if targets.is_empty() {
            self.message = "The selected garments are already in this subfolder.".into();
            return;
        }
        self.edit();
        for &idx in &targets {
            name.clone_into(&mut self.p.items[idx].source_group);
        }
        self.message = format!(
            "Assigned {} item(s) in {} to subfolder '{name}'.",
            targets.len(),
            slot_name(slot),
        );
    }

    fn mark_range(&mut self, idx: usize) {
        let anchor = self
            .tools
            .last_clicked_row
            .or(Some(self.index))
            .filter(|&i| i < self.p.items.len())
            .unwrap_or(idx);
        let visible = self.filtered_rows();
        if self.wardrobe.mode != wardrobe::Mode::List {
            if let Some(indices) = visible {
                let Some(end) = self.wardrobe.row_position(&indices, idx) else {
                    return;
                };
                let start = self.wardrobe.row_position(&indices, anchor).unwrap_or(end);
                self.tools
                    .selected
                    .extend(indices[start.min(end)..=start.max(end)].iter().copied());
            } else {
                self.tools
                    .selected
                    .extend(anchor.min(idx)..=anchor.max(idx));
            }
            return;
        }
        if !self.group_by_category && visible.is_none() {
            self.tools
                .selected
                .extend(anchor.min(idx)..=anchor.max(idx));
            return;
        }
        let rows = self.library_rows(visible.as_ref());
        let position = |target| self.library_position(target);
        let Some(end) = position(idx) else { return };
        // A folded or filtered-out anchor must not expand the range to unrelated garments.
        let start = position(anchor).unwrap_or(end);
        self.tools
            .selected
            .extend(
                rows[start.min(end)..=start.max(end)]
                    .iter()
                    .filter_map(|row| match row {
                        LibraryRow::Item(j) => Some(*j),
                        _ => None,
                    }),
            );
    }

    // Filter membership in project order, independent of folder presentation.
    fn filtered_rows(&mut self) -> Option<Arc<Vec<usize>>> {
        let base_visible = self.tools.marked_rows.clone().or_else(|| {
            self.query
                .as_mut()
                .and_then(|q| q.rows(&self.p.items, self.draft_revision))
        });

        let base_visible = self.wardrobe.cached_rows(
            &self.p.items,
            self.draft_revision,
            base_visible,
            &self.tools.selected,
        );
        if self.issues_only {
            Some(self.issues_for(base_visible))
        } else {
            base_visible
        }
    }

    fn issues_for(&mut self, base_visible: Option<Arc<Vec<usize>>>) -> Arc<Vec<usize>> {
        if let Some(cache) = &self.tools.issue_rows
            && cache.matches(
                self.draft_revision,
                self.p.items.len(),
                base_visible.as_ref(),
            )
        {
            return cache.rows.clone();
        }
        let issue = |&idx: &usize| self.item_health(idx).is_some();
        let rows = Arc::new(match &base_visible {
            Some(rows) => rows.iter().copied().filter(issue).collect::<Vec<_>>(),
            None => (0..self.p.items.len()).filter(issue).collect(),
        });
        self.tools.issue_rows = Some(LibraryCache {
            revision: self.draft_revision,
            count: self.p.items.len(),
            visible: base_visible,
            rows: rows.clone(),
        });
        rows
    }

    #[cfg(test)]
    fn matches_query(&self, x: &pack::Item) -> bool {
        self.query.as_ref().is_none_or(|q| q.matches(x))
    }
    fn record_edit(&mut self, entry: HistoryEntry) {
        if self.undo.len() >= 40 {
            self.undo.remove(0);
        }
        self.undo.push(entry);
        self.redo.clear();
    }
    fn record_look(&mut self, change: outfit::library::history::Change) {
        self.record_edit(HistoryEntry::Look(change));
    }
    fn previous_snapshot(&self) -> Option<&project::history::Snapshot> {
        self.undo.iter().rev().find_map(HistoryEntry::snapshot)
    }
    fn edit(&mut self) {
        let snapshot = project::history::Snapshot::capture(&self.p, self.previous_snapshot());
        self.record_project_edit(snapshot);
    }
    fn record_project_edit(&mut self, snapshot: project::history::Snapshot) {
        self.tools.invalidate_checks();
        self.commit_project_edit(snapshot);
    }
    // Only for settings that cannot change row indices, texture slots or duplicate membership.
    fn edit_preserving_review(&mut self) {
        if !self.tools.reviewing_duplicates() {
            self.edit();
            return;
        }
        let snapshot = project::history::Snapshot::capture(&self.p, self.previous_snapshot());
        self.tools.invalidate_settings_checks();
        self.commit_project_edit(snapshot);
    }
    fn commit_project_edit(&mut self, snapshot: project::history::Snapshot) {
        self.record_edit(HistoryEntry::Project(Box::new(snapshot)));
        self.dirty = true;
        self.pending_draft = true;
        self.draft_revision = self.draft_revision.wrapping_add(1);
    }
    fn review_marks(&mut self) {
        self.wardrobe.reset();
        self.wardrobe.mode = wardrobe::Mode::List;
        let t = &mut self.tools;
        let rows: Vec<_> = t
            .selected
            .iter()
            .copied()
            .filter(|&i| i < self.p.items.len())
            .collect();
        if rows.is_empty() {
            t.marked_rows = None;
            return;
        }
        if t.marked_rows.is_none() {
            self.issues_only = false;
            self.slot_picker_open = false;
            self.search_input.clear();
        }
        self.query = None;
        if !t.selected.contains(&self.index) {
            let next = rows.partition_point(|&i| i < self.index);
            self.index = rows[next.min(rows.len() - 1)];
            self.texture = t.preview_variation(&self.p.items, self.index);
        }
        t.marked_rows = Some(Arc::new(rows));
    }
    fn load(&mut self) {
        self.load_preview(false);
    }
    fn load_preview(&mut self, defer_render: bool) {
        self.install_preview(defer_render, None);
    }
    fn install_preview(&mut self, defer_render: bool, prepared: Option<preview::Preview>) {
        self.fit.show_after = false;
        if let Some(rows) = &self.tools.marked_rows {
            if self.tools.reviewing_duplicates() {
                // Switching between pair members must keep unticked rows visible.
                if !rows.contains(&self.index) {
                    self.tools.restore_review_marks(&mut self.wardrobe.mode);
                }
            } else if rows.len() != self.tools.selected.len() {
                self.review_marks();
            } else if !self.tools.selected.contains(&self.index) {
                self.tools.marked_rows = None;
            }
        }
        // Retain the last complete image until the selected scene is ready.
        // The render queue discards earlier results when preview_dirty is set.
        self.tools.equip_edit = None;
        self.pending_selection = None;
        if prepared.is_none()
            && self.tools.fit_selection
            && self
                .tools
                .last_selection
                .is_some_and(|last| last != self.index)
        {
            self.tools.garment_focus = true;
            self.camera[2] = 1.;
            self.pan = [0.; 2];
        }
        self.tools.last_selection = Some(self.index);
        self.tools.mesh_cursor = None;
        let previous = self.frame.take();
        self.awaiting_selection_frame = false;
        self.view = None;
        self.diagnostic.clear();
        self.index = self.index.min(self.p.items.len().saturating_sub(1));
        let Some(i) = self.p.items.get(self.index) else {
            return;
        };
        self.tools.end_texture_edit();
        self.texture = self.texture.min(i.textures.len().saturating_sub(1));
        self.tools
            .sync_switches(&self.p.items, self.index, self.draft_revision);
        self.tools.sync_asset(i, self.texture);
        self.tools.remember(self.index, self.texture);
        if defer_render && self.quick.is_none() && self.tools.selection_model(i).is_some() {
            self.pending_selection = Some(Arc::new(SelectionRequest::default()));
            self.awaiting_selection_frame = true;
            self.preview_dirty = true;
            self.frame = previous;
            return;
        }
        match prepared.map_or_else(|| self.interactive_scene(None), Ok) {
            Ok(view) => {
                self.view = Some(view.into());
                if defer_render && self.quick.is_none() {
                    self.frame = previous;
                    self.awaiting_selection_frame = true;
                    self.preview_dirty = true;
                } else {
                    self.draw();
                }
            }
            Err(e) => self.diagnostic = format!("Preview unavailable. {e:#}"),
        }
    }
    // A tab owns the request. If its editor is temporarily offscreen or on
    // a project worker, the next render can resume it after the ticket expires.
    fn submit_selection(&mut self, cx: &mut Context<Self>) {
        if self.decoding.strong_count() != 0 || self.quick.is_some() {
            return;
        }
        let Some(request) = self.pending_selection.as_ref().map(Arc::downgrade) else {
            return;
        };
        let Some(item) = self.p.items.get(self.index) else {
            self.pending_selection = None;
            return;
        };
        let Some(model) = self.tools.selection_model(item).map(Path::to_owned) else {
            self.load();
            return;
        };
        let texture = item.textures.get(self.texture).map(PathBuf::from);
        let zoom = self.camera[2];
        let decode = self
            .tools
            .selection_job(&self.p.items, self.index, model, texture, zoom);
        let ticket = Arc::new(());
        self.decoding = Arc::downgrade(&ticket);
        let selection = (self.index, self.texture, self.draft_revision);
        let job = cx.background_spawn(async move {
            let result = decode_selection(&request, decode);
            (request, result)
        });
        cx.spawn(async move |this, cx| {
            let (request, decoded) = job.await;
            let _ = this.update(cx, |s, cx| {
                if !s.decoding.ptr_eq(&Arc::downgrade(&ticket)) {
                    return;
                }
                s.decoding = Default::default();
                let Some(decoded) = decoded.filter(|_| {
                    s.pending_selection
                        .as_ref()
                        .is_some_and(|r| Arc::as_ptr(r) == request.as_ptr())
                }) else {
                    s.submit_selection(cx);
                    return;
                };
                if selection != (s.index, s.texture, s.draft_revision) {
                    s.load_preview(true);
                    s.submit_selection(cx);
                    cx.notify();
                    return;
                }
                if decoded
                    .as_ref()
                    .is_ok_and(|v| v.view.changes_detail(s.camera[2]))
                    && zoom != s.camera[2]
                {
                    s.submit_selection(cx);
                    return;
                }
                s.pending_selection = None;
                match decoded.and_then(|mut v| {
                    let still = v.still.take();
                    s.interactive_scene(Some(v)).map(|view| (view, still))
                }) {
                    Ok((view, still)) => {
                        s.view = Some(view.into());
                        s.preview_dirty = true;
                        if let Some(draw) = s.submit_camera_with_still(cx, still) {
                            draw.detach();
                        }
                    }
                    Err(e) => {
                        s.frame = None;
                        s.awaiting_selection_frame = false;
                        s.preview_dirty = false;
                        s.diagnostic = format!("Preview unavailable. {e:#}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn accept_sequence(
        &mut self,
        previous: &std::sync::Weak<preview::Preview>,
        next: usize,
        decoded: anyhow::Result<preview::Preview>,
    ) {
        if self.tools.playing.is_none()
            || self.tools.frames.is_empty()
            || self
                .view
                .as_ref()
                .is_none_or(|v| !previous.ptr_eq(&Arc::downgrade(&v.0)))
        {
            return;
        }
        let Some(item) = self.p.items.get(self.index) else {
            return;
        };
        let tex = item.textures.get(self.texture).map(Path::new);
        match decoded.and_then(|v| {
            self.tools.finish_scene(
                &self.p.items,
                self.index,
                (item, tex),
                self.camera[2],
                v,
                None,
                None,
            )
        }) {
            Ok(scene) => {
                self.tools.frame = next;
                self.view = Some(scene.into());
                self.camera_dirty = true;
            }
            Err(e) => {
                self.tools.playing = None;
                self.diagnostic = format!("Playback stopped at frame {}. {e:#}", next + 1);
                self.message = self.diagnostic.clone();
            }
        }
    }
    fn motion_tick(&mut self, timer: std::time::Instant, now: std::time::Instant) -> bool {
        if self.busy || self.motion_timer != Some(timer) {
            return false;
        }
        // Leave the worker's shared scene untouched. The next tick catches
        // up from elapsed time without cloning the animated mesh.
        if self.pending_render.active() {
            return self.tools.playing.is_some() || self.turntable.is_some();
        }
        if let Some((start, yaw)) = self.turntable {
            let revolutions = now.saturating_duration_since(start).as_secs_f64() / 12.;
            self.camera[0] = (yaw + revolutions.fract() as f32 * std::f32::consts::TAU)
                .rem_euclid(std::f32::consts::TAU);
        }
        if let Some(clip) = self.tools.playing {
            return self.playback_tick(clip);
        }
        if self.turntable.is_some() {
            self.camera_dirty = true;
            return true;
        }
        false
    }
    fn displayed_size(&self) -> [usize; 2] {
        self.frame.as_ref().map_or(self.panel_render_size, |img| {
            let size = img.size(0);
            [size.width.0 as usize, size.height.0 as usize]
        })
    }
    fn load_project_camera(&mut self) {
        self.camera_slot = 0;
        self.tools.garment_focus = self.p.camera.is_some_and(|c| c.garment_focus);
        self.camera = self.p.camera.map_or([0., 0., 1.], |c| c.angles_zoom);
        self.pan = self.p.camera.map_or([0., 0.], |c| c.pan);
    }
    fn selected_camera(&self) -> Option<project::SavedCamera> {
        match self.camera_slot {
            0 => self.p.camera,
            n => self.p.detail_views[n - 1],
        }
    }
    fn viewport_camera(&self) -> preview::ViewportCamera {
        preview::ViewportCamera::new(self.camera, self.pan)
    }
    fn zoom_changes_detail(&self, a: Action) -> bool {
        let zoom = match a {
            Action::ZoomIn => self.camera[2] * 1.2,
            Action::ZoomOut => self.camera[2] / 1.2,
            Action::WheelZoom(target) => target,
            Action::Reset | Action::FitView => 1.,
            _ => return false,
        };
        self.tools.editor.is_none()
            && self.tools.frames.is_empty()
            && self.view.as_ref().is_some_and(|v| v.changes_detail(zoom))
    }
    // Keep the current image visible while the background renderer catches up.
    // A changed scene invalidates the in-flight image, unlike a continuous drag.
    fn queue_preview(&mut self) {
        if self.quick.is_some() {
            self.draw();
        } else {
            self.preview_dirty = true;
        }
    }
    // Don't spend a whole display interval drawing the previous frame just to
    // start the next one. While a job is running its completion consumes the
    // latest camera pose, so rapid pointer events never queue stale frames.
    fn request_camera_frame(&mut self, cx: &mut Context<Self>) {
        self.camera_dirty = true;
        if let Some(job) = self.submit_camera(cx) {
            job.detach();
        }
    }

    fn submit_camera(&mut self, cx: &mut Context<Self>) -> Option<gpui::Task<()>> {
        self.submit_camera_with_still(cx, None)
    }
    fn submit_camera_with_still(
        &mut self,
        cx: &mut Context<Self>,
        still: Option<tools::SelectionStill>,
    ) -> Option<gpui::Task<()>> {
        if self.pending_selection.is_some() && self.quick.is_none() {
            return None;
        }
        // A different tab or dialog can receive the settle callback. Recover
        // its full-quality frame when this document becomes visible again.
        if self.quick.is_none()
            && self.settle.pending.requested(false)
            && !self.camera_dirty
            && self.view.is_some()
        {
            self.preview_dirty = true;
        }
        let edit = self.preview_dirty && self.quick.is_none();
        // GPUI consumes the last image before we queue another one. Camera
        // and pose updates still accumulate until render() releases this gate.
        let skeletal =
            self.quick.is_none() && self.tools.playing.is_some() && self.tools.frames.is_empty();
        if self.motion_frame_ready
            && !edit
            && self.quick.is_none()
            && (self.orbit.is_some() || skeletal || self.turntable.is_some())
        {
            return None;
        }
        if !self.pending_render.requested(self.camera_dirty || edit) {
            return None;
        }
        let moving =
            self.camera_dirty && !edit && self.quick.is_none() && self.tools.playing.is_none();
        self.camera_dirty = false;
        if edit {
            self.preview_dirty = false;
        }
        let (scene, camera, previous) = if let Some(q) = &self.quick {
            (
                Some(&q.view),
                preview::ViewportCamera::new(q.camera, q.pan),
                Some(&q.frame),
            )
        } else {
            (
                self.view.as_ref(),
                self.viewport_camera(),
                self.frame.as_ref(),
            )
        };
        let scene = scene?;
        #[cfg(windows)]
        let playback = skeletal.then(|| scene.1.clone());
        let scene = scene.0.clone();
        let origin = match previous {
            Some(image) => RenderOrigin::Image(image.clone()),
            None => RenderOrigin::Empty(Arc::downgrade(&scene)),
        };
        let size = self
            .quick
            .as_ref()
            .map_or(self.panel_render_size, |q| q.target);
        let floor = self.floor && self.quick.is_none();
        let shadow = self.tools.ground_shadow && self.quick.is_none() && !floor;
        let pinned = self.pinned_floor;
        let retry = self.renderer.retry_state();
        let mut renderer = self.renderer.clone();
        let size = if moving {
            if let Some(marker) = self.settle.moved(std::time::Instant::now()) {
                cx.spawn(async move |this, cx| {
                    let mut delay = CameraSettle::DELAY;
                    loop {
                        cx.background_executor().timer(delay).await;
                        let next = this.update(cx, |s, cx| {
                            if s.quick.is_some() {
                                return None;
                            }
                            let left = s.settle.remaining(&marker, std::time::Instant::now())?;
                            if !left.is_zero() {
                                return Some(left);
                            }
                            s.settle.pending.finish(&marker);
                            if !s.camera_dirty && s.view.is_some() {
                                s.preview_dirty = true;
                                cx.notify();
                            }
                            None
                        });
                        let Ok(Some(left)) = next else { break };
                        delay = left;
                    }
                })
                .detach();
            }
            renderer.samples = 1;
            let edge = if !renderer.accelerated
                || renderer.failure.is_some()
                || !scene.supports_acceleration()
            {
                960.0
            } else if renderer.native_motion {
                size[0].max(size[1]) as f32
            } else {
                1280.0
            };
            let scale = (edge / size[0].max(size[1]) as f32).min(1.);
            size.map(|v| ((v as f32 * scale).round() as usize).max(1))
        } else {
            if self.quick.is_none() {
                self.settle = CameraSettle::default();
            }
            size
        };
        // Never retain native presentation textures or replay a fallback after
        // a worker failure. Ordinary full-quality stills are immutable BGRA.
        let key = still
            .filter(|_| {
                edit && self.tools.playing.is_none()
                    && renderer.failure.is_none()
                    && size[0] * size[1] <= 4_194_304
            })
            .map(|scene| StillKey {
                scene,
                wire: self.tools.wire,
                camera,
                size,
                floor,
                pinned,
                shadow,
                renderer: self.renderer.retry_state(),
                backdrop: renderer.backdrop,
                #[cfg(windows)]
                budget: renderer.effective_budget(),
                #[cfg(not(windows))]
                budget: renderer.budget_mib,
            });
        if let Some(pos) = key
            .as_ref()
            .and_then(|k| self.selection_frames.iter().position(|e| e.key == *k))
        {
            let hit = self.selection_frames.remove(pos).unwrap();
            self.frame_scene = Arc::downgrade(&self.view.as_ref()?.0);
            self.frame = Some(hit.image.clone());
            self.frame_camera = camera;
            self.renderer.status.clone_from(&hit.status);
            self.frame_status = FrameStatus::capture(&self.renderer);
            self.clearance_mm = hit.clearance;
            self.tools.shadow_projection = hit.projection;
            self.awaiting_selection_frame = false;
            if std::env::var_os("VCLOTH_PROFILE").is_some() {
                eprintln!(
                    "viewport {}x{} moving=false cached=true selection=hit {} image={}",
                    size[0], size[1], self.renderer.status, hit.image.id.0
                );
            }
            self.selection_frames.push_back(hit);
            return None;
        }
        #[cfg(windows)]
        let pool = self.presentation.clone();
        let submitted = std::time::Instant::now();
        let ticket = self.pending_render.begin();
        // Keep all scene traversal, IPC, readback and pixel conversion off
        // the window thread, including the software fallback.
        let task = cx.background_spawn(async move {
            let start = std::time::Instant::now();
            #[cfg(windows)]
            // Skeletal playback can present the resident texture directly too.
            // Pausing queues a regular still for pixel inspection and export.
            let surface = if (moving || playback.is_some())
                && renderer.gpu_ready(start)
                && std::env::var_os("VCLOTH_DISABLE_NATIVE").is_none()
            {
                pool.lock().ok().and_then(|mut p| p.acquire(size))
            } else {
                None
            };
            let mut live_shadow = None;
            #[cfg(windows)]
            let resident = if renderer.gpu_ready(start) {
                let budget = renderer.effective_budget();
                // Store the resolved tier only in this frame's renderer clone.
                renderer.budget_mib = budget;
                // Shared D3D presentation textures are single-sample. The
                // renderer here is a per-frame copy, so pause restores MSAA.
                if surface.is_some() {
                    renderer.samples = 1;
                }
                let output = if floor {
                    preview::GpuOutput::BgraWithFloor(pinned)
                } else {
                    preview::GpuOutput::Bgra
                };
                let result = preview::worker::present(surface.as_deref(), || {
                    playback
                        .and_then(|cache| {
                            cache.render(
                                &scene,
                                camera,
                                size,
                                (budget, renderer.samples, renderer.quality),
                                output,
                                shadow.then_some(&mut live_shadow),
                            )
                        })
                        .or_else(|| {
                            scene.orbit_gpu(
                                camera,
                                size,
                                budget,
                                renderer.samples,
                                renderer.quality,
                                output,
                                shadow.then_some(&mut live_shadow),
                            )
                        })
                });
                renderer.gpu_result(result)
            } else {
                None
            };
            #[cfg(not(windows))]
            let resident: Option<(Vec<u8>, String)> = None;
            let display_ready = resident.is_some();
            let mut pixels = if let Some((pixels, adapter)) = resident {
                renderer.status = format!(
                    "GPU · {adapter} · resident · {} MiB · {:.2} ms",
                    renderer.budget_mib,
                    start.elapsed().as_secs_f64() * 1000.
                );
                pixels
            } else {
                renderer.render(&scene, camera, size)
            };
            if floor && !display_ready {
                scene.draw_floor(camera, size, &mut pixels, pinned);
            }
            if !display_ready {
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
            }
            #[cfg(windows)]
            let native = surface
                .filter(|_| display_ready && pixels.is_empty())
                .map(|frame| {
                    renderer.status.push_str(" · direct");
                    Arc::new(RenderImage::from_native(frame))
                });
            #[cfg(not(windows))]
            let native = None;
            let image = native.or_else(|| {
                image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, pixels)
                    .map(|buf| Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
            });
            let clearance = if floor {
                pinned.and_then(|z| {
                    scene
                        .fitting_base()
                        .map(|base| ((base - z) * 1000.).round() as i32)
                })
            } else {
                None
            };
            let projection = if display_ready {
                live_shadow
            } else if shadow {
                scene.ground_shadow(camera, size)
            } else {
                None
            };
            (renderer, image, clearance, projection, start.elapsed())
        });
        Some(cx.spawn(async move |this, cx| {
            let (mut renderer, image, clearance, projection, rendered) = task.await;
            let _ = this.update(cx, |s, cx| {
                if !s.pending_render.finish(&ticket) {
                    return;
                }
                let current = s.quick.as_ref().map(|q| &q.frame).or(s.frame.as_ref());
                let image = image.filter(|_| {
                    (s.quick.is_some() || !s.preview_dirty)
                        && origin.matches(current, s.view.as_ref())
                });
                s.renderer
                    .finish_retry(retry, &mut renderer, image.is_some());
                if let Some(image) = image {
                    if std::env::var_os("VCLOTH_PROFILE").is_some() {
                        eprintln!(
                            "viewport {}x{} moving={moving} render_us={} submit_to_accept_us={} {} image={}",
                            size[0],
                            size[1],
                            rendered.as_micros(),
                            submitted.elapsed().as_micros(),
                            renderer.status,
                            image.id.0
                        );
                    }
                    s.renderer.status = renderer.status;
                    if let Some(q) = &mut s.quick {
                        q.present(image, camera);
                    } else {
                        s.clearance_mm = clearance;
                        s.tools.shadow_projection = projection;
                        s.frame_status = FrameStatus::capture(&s.renderer);
                        if let Some(key) = key.filter(|_| s.renderer.failure.is_none()) {
                            let bytes = |k: &StillKey| k.size[0] * k.size[1] * 4;
                            let mut used = s
                                .selection_frames
                                .iter()
                                .map(|e| bytes(&e.key))
                                .sum::<usize>();
                            while s.selection_frames.len() >= 8 || used + bytes(&key) > 32 << 20 {
                                used -= bytes(&s.selection_frames.pop_front().unwrap().key);
                            }
                            s.selection_frames.push_back(SelectionFrame {
                                key,
                                image: image.clone(),
                                clearance,
                                projection,
                                status: s.renderer.status.clone(),
                            });
                        }
                        s.frame_scene = s.view.as_ref().map(|v| Arc::downgrade(&v.0)).unwrap_or_default();
                        s.frame = Some(image);
                        s.frame_camera = camera;
                        s.motion_frame_ready = moving || skeletal;
                        s.awaiting_selection_frame = false;
                    }
                }
                // Edits and discarded frames can proceed immediately.
                if let Some(next) = s.submit_camera(cx) {
                    next.detach();
                }
                cx.notify();
            });
        }))
    }
    fn draw(&mut self) {
        if INTERACTIVE_DRAW.get() && self.quick.is_none() {
            self.preview_dirty = true;
            // An interactive redraw can still be showing the previous garment.
            // Only publishing its replacement makes that frame safe to pin or pick.
            self.awaiting_selection_frame |= self.frame.is_none();
            return;
        }
        if let Some(v) = &self.view {
            let camera = self.viewport_camera();
            let size = self.panel_render_size;
            let mut pixels = {
                let _timing = profile::span("preview.draw.sync");
                self.renderer.render(v, camera, size)
            };
            if self.floor {
                v.draw_floor(camera, size, &mut pixels, self.pinned_floor);
                self.clearance_mm = self.pinned_floor.and_then(|z| {
                    v.fitting_base()
                        .map(|base| ((base - z) * 1000.).round() as i32)
                });
            }
            for p in pixels.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            if let Some(buf) = image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, pixels) {
                self.frame = Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])));
                self.frame_scene = Arc::downgrade(&v.0);
                self.frame_camera = camera;
                self.tools.shadow_projection = (self.tools.ground_shadow && !self.floor)
                    .then(|| v.ground_shadow(camera, size))
                    .flatten();
                self.frame_status = FrameStatus::capture(&self.renderer);
                self.awaiting_selection_frame = false;
            }
        }
    }
    fn documents(&self) -> impl Iterator<Item = &Self> {
        self.tabs[..self.active]
            .iter()
            .chain(std::iter::once(self))
            .chain(&self.tabs[self.active..])
    }
    fn record_tabs(&mut self) {
        self.tabs_changed();
        if self.session.is_none() {
            return;
        }
        let paths: Vec<_> = self.documents().filter_map(|t| t.path.clone()).collect();
        if let Some(session) = &mut self.session {
            let _ = session.record(&paths, self.active);
        }
    }
    fn replace_document(&mut self, mut next: Self, index: usize) -> Self {
        self.tools.cancel_check();
        next.tabs = std::mem::take(&mut self.tabs);
        next.active = index;
        next.tab_layout_changed = true;
        next.server = self.server.take();
        next.update_status = std::mem::take(&mut self.update_status);
        next.recent = self.recent.take();
        next.recents = std::mem::take(&mut self.recents);
        next.session = self.session.take();
        self.active = 0;
        self.tools.library_layout = None;
        self.tools.issue_rows = None;
        self.subfolder_keys = Vec::new();
        self.library_positions = Vec::new();
        self.orbit = None;
        self.turntable = None;
        self.motion_timer = None;
        self.tools.playing = None;
        self.palette = None;
        std::mem::replace(self, next)
    }
    fn switch_tab(&mut self, index: usize) {
        if index == self.active || index > self.tabs.len() {
            return;
        }
        let old = self.active;
        let next = self
            .tabs
            .remove(if index < old { index } else { index - 1 });
        let previous = self.replace_document(next, index);
        self.tabs.insert(old - usize::from(index < old), previous);
        self.record_tabs();
    }
    fn close_document(&mut self) -> Self {
        let index = self.active.min(self.tabs.len().saturating_sub(1));
        let next = if self.tabs.is_empty() {
            Self::blank(self.focus.clone())
        } else {
            self.tabs.remove(index)
        };
        let closed = self.replace_document(next, index);
        self.record_tabs();
        closed
    }
    fn needs_close_prompt(&self, all: bool) -> bool {
        self.dirty || self.tools.makeup_dirty
            || (all && self.tabs.iter().any(|tab| tab.dirty || tab.tools.makeup_dirty))
    }
    fn finish_window(&mut self, handle: AnyWindowHandle, cx: &mut Context<Self>) -> bool {
        if cx.try_global::<ImageExport>().is_some() {
            self.message = if self.needs_close_prompt(true) {
                cx.global_mut::<ImageExport>().close_prompt = Some(handle);
                "Studio will ask about unsaved changes after the image export.".into()
            } else {
                "Finish the image export before closing.".into()
            };
            cx.notify();
            return false;
        }
        if !self.confirm_close(Some(handle), cx) {
            return false;
        }
        if let Some(session) = &self.session {
            session.finish();
        }
        true
    }
    fn can_close(&mut self, window: Option<AnyWindowHandle>, cx: &mut Context<Self>) -> bool {
        if !self.busy {
            self.save_workspace();
            self.save_thumbnail();
            if window.is_some() {
                for tab in &self.tabs {
                    tab.save_workspace();
                    tab.save_thumbnail();
                }
            }
        }
        if self.details.is_some() {
            self.message = "Apply or cancel project details before closing.".into();
            cx.notify();
            return false;
        }
        if self.tools.label.is_some() {
            self.message = "Apply or cancel the garment name first.".into();
            cx.notify();
            return false;
        }
        if self.busy {
            return false;
        }
        if self
            .tools
            .editor
            .as_ref()
            .is_some_and(|ed| !ed.layers().is_empty())
        {
            self.message = "Apply or discard texture layers before closing.".into();
            cx.notify();
            return false;
        }
        true
    }
    fn confirm_close(&mut self, window: Option<AnyWindowHandle>, cx: &mut Context<Self>) -> bool {
        if !self.can_close(window, cx) {
            return false;
        }
        if self.needs_close_prompt(window.is_some()) {
            self.spawn_native(Action::ResolveClose(window), cx);
            return false;
        }
        true
    }

    // Invoked on the native-dialog worker with exclusive ownership of all tabs.
    fn resolve_close(&mut self, all: bool) -> Result<()> {
        // Decide on separate stacks before discarding any project recovery drafts.
        anyhow::ensure!(
            self.tools.confirm_makeup(self.path.as_deref(), None)?,
            "Close cancelled."
        );
        if all {
            for tab in &mut self.tabs {
                anyhow::ensure!(tab.tools.confirm_makeup(tab.path.as_deref(), None)?, "Close cancelled.");
            }
        }
        let mut projects = vec![];
        if self.dirty {
            projects.push(self.active)
        }
        if all {
            projects.extend(
                self.documents()
                    .enumerate()
                    .filter_map(|(i, tab)| (tab.dirty && i != self.active).then_some(i)),
            )
        }
        if !projects.is_empty() {
            self.resolve_project_changes(projects)?;
        }
        if !all {
            self.close_document();
        }
        Ok(())
    }

    fn resolve_project_changes(&mut self, projects: Vec<usize>) -> Result<()> {
        let paths = projects
            .iter()
            .filter_map(|&i| self.documents().nth(i)?.path.as_ref())
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        use rfd::MessageDialogResult::{No, Yes};
        let choice = rfd::MessageDialog::new()
            .set_title("Save project changes?")
            .set_description(format!(
                "{paths}\n\nChoose Yes to save all listed changes or No to discard them."
            ))
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show();
        if !matches!(choice, Yes | No) {
            anyhow::bail!("Close cancelled.");
        }
        self.apply_close_choice(projects, choice == Yes)
            .map_err(|err| anyhow::anyhow!("Could not close project. {err:#}"))?;
        Ok(())
    }
    fn apply_close_choice(&mut self, projects: Vec<usize>, save: bool) -> Result<()> {
        for (position, &index) in projects.iter().enumerate() {
            self.switch_tab(index);
            if save {
                self.run(Action::Save)?;
            } else if let Err(error) = self.discard_draft() {
                // Earlier discards removed their recovery files, but the tabs
                // stay open on failure. The failed tab is now the active one.
                for &previous in &projects[..position] {
                    let tab = &mut self.tabs[previous - usize::from(previous > self.active)];
                    tab.pending_draft = tab.dirty;
                }
                return Err(error);
            } else {
                self.pending_draft = false;
            }
        }
        Ok(())
    }
    fn discard_draft(&mut self) -> Result<()> {
        if let Some(path) = &self.path {
            self.autosave.discard(path)?;
        }
        Ok(())
    }
    fn needs_draft(&self) -> bool {
        self.dirty && self.pending_draft && !self.p.disable_draft_autosave
    }

    fn draft_targets(&self) -> Vec<project::autosave::JobInfo> {
        self.documents()
            .filter(|tab| tab.needs_draft())
            .filter_map(|tab| Some(tab.autosave.info(tab.path.as_deref()?, tab.draft_revision)))
            .collect()
    }

    fn prepare_draft(&self, target: &project::autosave::JobInfo) -> Option<project::autosave::Job> {
        // The user may have switched, saved or closed tabs during the previous
        // write. Capture the latest edit only for the original session.
        let tab = self.documents().find(|tab| tab.autosave.current(target))?;
        if !tab.needs_draft() || tab.path.as_ref() != Some(&target.path) {
            return None;
        }
        let job = tab.autosave.queue(
            &target.path,
            &tab.p,
            &tab.stamp,
            tab.draft_revision,
            tab.previous_snapshot(),
        );
        Some(job.with_generated(&tab.generated_variations))
    }

    #[cfg(test)]
    fn draft_jobs(&self) -> Vec<project::autosave::Job> {
        self.draft_targets()
            .iter()
            .filter_map(|target| self.prepare_draft(target))
            .collect()
    }

    fn finish_draft(&mut self, job: &project::autosave::JobInfo, result: Result<()>) {
        let tab = if self.autosave.current(job) {
            self
        } else if let Some(tab) = self.tabs.iter_mut().find(|t| t.autosave.current(job)) {
            tab
        } else {
            return;
        };
        if tab.draft_revision != job.revision {
            return;
        }
        match result {
            Ok(()) => tab.pending_draft = false,
            Err(e) => {
                tab.message = format!(
                    "Draft failed for {}. Retrying automatically. {e:#}",
                    job.path.display()
                )
            }
        }
    }
    fn save_copy(&mut self, dest: PathBuf, open: bool) -> Result<()> {
        let dest = std::path::absolute(dest)?;
        anyhow::ensure!(
            dest.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("vcloth")),
            "Use a .vcloth filename."
        );
        anyhow::ensure!(
            !dest.try_exists()?
                && !project::open_paths::occupied(
                    &dest,
                    self.documents().filter_map(|tab| tab.path.as_deref()),
                ),
            "Choose a new filename to preserve the existing project."
        );
        anyhow::ensure!(
            !project::draft_path(&dest).try_exists()?,
            "A recovery draft exists for this name. Choose another filename."
        );
        let mut snapshot = self.p.clone();
        if !open {
            snapshot.link_assets = false;
        }
        let source = self
            .path
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Open a project first"))?;
        project::save_copy_with_generated(&dest, source, snapshot, &self.generated_variations)?;
        if open {
            self.set_project(dest.clone(), false).map_err(|e| {
                anyhow::anyhow!("Copy saved to {}. Could not open it. {e:#}", dest.display())
            })?;
            self.message = "Editing the copy. Original kept in its tab.".into();
        } else {
            self.message = format!("Saved snapshot to {}", dest.display());
        }
        Ok(())
    }
    fn reload_project(&mut self, snapshot: Option<PathBuf>) -> Result<()> {
        use anyhow::Context as _;
        let path = self.path.clone().context("Open a project first")?;
        let (saved, current) = project::reload(&path)?;
        progress::checkpoint()?;
        let changed = self.dirty || self.stamp != current;
        if self.dirty {
            let dest = snapshot.context("Choose a snapshot for the unsaved changes")?;
            self.save_copy(dest, false)?;
        }
        self.autosave.accept_reload(&path, &current)?;
        let selected = self.p.items.get(self.index);
        let next = selected.and_then(|old| {
            saved.items.iter().position(|i| {
                i.model == old.model
                    && i.index == old.index
                    && i.slot == old.slot
                    && i.gender == old.gender
            })
        });
        let texture = next.and_then(|n| {
            let old = selected?.textures.get(self.texture)?;
            saved.items[n].textures.iter().position(|p| p == old)
        });
        if changed {
            self.edit();
        }
        self.stamp = current;
        self.thumbnail_epoch = std::time::Instant::now();
        self.p = saved;
        self.tools.reset_for_reload();
        self.tools.restore_editions(&path, &mut self.p);
        self.tools.profiles = publish::recent(&path).unwrap_or_default();
        self.index = next.unwrap_or(0);
        self.texture =
            texture.unwrap_or_else(|| self.tools.preview_variation(&self.p.items, self.index));
        self.query = None;
        self.expanded = false;
        self.item_section = None;
        self.load_project_camera();
        self.dirty = false;
        self.pending_draft = false;
        self.load();
        self.message = if changed {
            "Reloaded from disk. Ctrl+Z restores the previous version."
        } else {
            "Reloaded from disk."
        }
        .into();
        Ok(())
    }

    fn set_project(&mut self, path: PathBuf, create: bool) -> Result<()> {
        self.open_or_create(
            path,
            create.then(|| Project {
                addon: true,
                ..Default::default()
            }),
        )
    }
    fn retry_asset_search(error: &anyhow::Error) -> bool {
        rfd::MessageDialog::new()
            .set_title("Choose another asset folder?")
            .set_description(format!(
                "{error:#}\n\nTry another folder? Your project is unchanged."
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    }

    fn repair_manifest(
        path: &Path,
        stamp: &project::Stamp,
        local: bool,
    ) -> Result<Option<(project::Project, usize)>> {
        loop {
            progress::checkpoint()?;
            let Some(roots) = rfd::FileDialog::new()
                .set_title(
                    "Choose the moved .assets folder or select replacement folders with Ctrl",
                )
                .pick_folders()
            else {
                return Ok(None);
            };
            let result = if local {
                session::recover_local(stamp, &roots)
            } else {
                project::relink_captured(path, &roots, stamp)
            };
            progress::checkpoint()?;
            anyhow::ensure!(
                project::stamp_matches(path, stamp)?,
                "The file changed during recovery. Reopen the project."
            );
            match result {
                Ok(repaired) => return Ok(Some(repaired)),
                Err(error) => {
                    if !Self::retry_asset_search(&error) {
                        return Ok(None);
                    }
                }
            }
        }
    }

    fn open_or_create(&mut self, path: PathBuf, setup: Option<Project>) -> Result<()> {
        self.open_document(path, setup, true)
    }

    fn open_document(&mut self, path: PathBuf, setup: Option<Project>, interactive: bool) -> Result<()> {
        let _timing = profile::span("project.open_or_create");
        let create = setup.is_some();
        let path = std::path::absolute(path)?;
        let path = if !create && path.is_dir() {
            project::in_folder(&path)?
                .ok_or_else(|| anyhow::anyhow!("No .vcloth project in this folder."))?
        } else {
            path
        };
        anyhow::ensure!(
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("vcloth")),
            "Choose a .vcloth project file."
        );
        let existing = project::open_paths::matching(
            &path,
            self.documents().filter_map(|tab| tab.path.as_deref()),
        );
        if let Some(existing) = existing {
            anyhow::ensure!(
                !create,
                "This project is already open. Choose a different name."
            );
            let index = self
                .documents()
                .position(|tab| tab.path.as_deref() == Some(existing));
            if let Some(index) = index {
                if !interactive {
                    progress::begin_commit()?;
                }
                self.switch_tab(index);
            }
            return Ok(());
        }
        let mut before = if create { None } else { project::stamp(&path)? };
        let draft = project::draft_path(&path);
        let observed = if create {
            None
        } else {
            project::stamp(&draft)?
        };
        let mut relinked = 0;
        let mut recovery = None;
        let mut local = false;
        let mut undo_saved = None;
        if !create {
            let options = session::recovery_options(&path, &observed)?;
            anyhow::ensure!(
                interactive || options.is_empty(),
                "Recovery copies need review. Open this project in Studio first."
            );
            for (i, file) in options.iter().enumerate() {
                let is_local = file != &draft;
                let label = if is_local {
                    "local copy from a failed save"
                } else {
                    "draft"
                };
                let description = format!(
                    "{}\n\nOpen the newer {label} for review? The last save will stay unchanged.",
                    path.display()
                );
                if std::thread::spawn(move || {
                    rfd::MessageDialog::new()
                        .set_title(if is_local {
                            "Recover local edits?"
                        } else {
                            "Recover unsaved edits?"
                        })
                        .set_description(description)
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                })
                .join()
                .unwrap_or(rfd::MessageDialogResult::No)
                    != rfd::MessageDialogResult::Yes
                {
                    break;
                }
                let mut captured = observed.clone();
                let result = if is_local {
                    session::capture_local(file, &before).and_then(|stamp| {
                        captured = stamp;
                        session::recover_local(&captured, &[]).map(|(p, _)| p)
                    })
                } else {
                    project::open_captured(file, &observed)
                };
                let recovered = match result {
                    Ok(project) => Some(project),
                    Err(error) => {
                        progress::checkpoint()?;
                        let title = if is_local {
                            "Locate missing local assets?"
                        } else {
                            "Locate missing draft assets?"
                        };
                        let description = format!(
                            "{error:#}\n\nLocate the missing files to recover your edits? \
                             The saved project will stay unchanged."
                        );
                        let repaired = if error.is::<project::MissingAsset>()
                            && rfd::MessageDialog::new()
                                .set_title(title)
                                .set_description(description)
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show()
                                == rfd::MessageDialogResult::Yes
                        {
                            Self::repair_manifest(file, &captured, is_local)?
                        } else {
                            None
                        };
                        if let Some((repaired, count)) = repaired {
                            relinked = count;
                            Some(repaired)
                        } else {
                            let question = if i + 1 < options.len() {
                                "Review the next recovery copy?"
                            } else {
                                "Open saved project instead?"
                            };
                            let description = format!(
                                "{}\n\nCould not load the {label}. {error:#}\n\n\
                                 {question} The copy will stay on disk.",
                                path.display()
                            );
                            if rfd::MessageDialog::new()
                                .set_title(question)
                                .set_description(description)
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show()
                                != rfd::MessageDialogResult::Yes
                            {
                                return Err(error);
                            }
                            None
                        }
                    }
                };
                if let Some(project) = recovered {
                    local = is_local;
                    if local {
                        anyhow::ensure!(
                            project::stamp_matches(file, &captured)?,
                            "The local copy changed during recovery. Reopen the project."
                        );
                    }
                    if let Ok(saved) = project::open_captured(&path, &before) {
                        undo_saved = Some(project::history::Snapshot::from_owned(saved, None));
                    }
                    recovery = Some(project);
                    break;
                }
            }
        }
        let recover = recovery.is_some();
        let mut backup_loaded = None;
        let mut p = if let Some(project) = recovery {
            project
        } else if let Some(p) = setup {
            before = project::create_new(&path, &p)?;
            p
        } else {
            match project::open_captured(&path, &before) {
                Ok(p) => p,
                Err(e) if !interactive => return Err(e),
                Err(e) => {
                    progress::checkpoint()?;
                    let previous = project::backups::newest_usable(&path)?;
                    progress::checkpoint()?;
                    if before.is_none() && previous.is_none() {
                        anyhow::bail!(
                            "Project not found. Reconnect the drive or use Open to locate {}.",
                            path.display()
                        );
                    }
                    let can_relink = e.is::<project::MissingAsset>();
                    let decline = if can_relink {
                        "No lets you locate missing assets."
                    } else {
                        "No cancels opening the project."
                    };
                    if !can_relink && previous.is_none() {
                        rfd::MessageDialog::new()
                            .set_level(rfd::MessageLevel::Error)
                            .set_title("Cannot open project")
                            .set_description(format!(
                                "{}\n\n{e:#}\n\nNo usable backup found. The project is unchanged.",
                                path.display()
                            ))
                            .show();
                        return Err(e);
                    }
                    if let Some((depth,previous)) = previous && rfd::MessageDialog::new()
                        .set_title(if depth == 1 {"Open the previous save?"} else {"Open an older backup?"})
                        .set_description(format!("The current project could not load. {e:#}\n\nBackup {depth} is the newest usable save. It contains {} garments and {} tattoos.\n\nYes opens it without saving. {decline}",previous.items.len(),previous.tattoos.len()))
                        .set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes {
                        backup_loaded=Some(depth);
                        previous
                    } else if !can_relink {
                        return Err(e);
                    } else {
                        let Some((repaired, n)) = Self::repair_manifest(&path, &before,false)? else { return Err(e) };
                        relinked = n;
                        repaired
                    }
                }
            }
        };
        anyhow::ensure!(
            project::stamp_matches(&path, &before)?,
            "Project changed while opening. Reopen it."
        );
        let mut tools = tools::State::default();
        tools.restore_editions(&path, &mut p);
        progress::checkpoint()?;
        progress::begin_commit()?;
        if self.path.is_some() {
            let index = self.tabs.len() + 1;
            let old = self.active;
            let previous = self.replace_document(Self::blank(self.focus.clone()), index);
            self.tabs.insert(old, previous);
        }
        self.autosave = project::autosave::Session::opened(observed, recover && !local);
        self.stamp = before;
        self.recent = Some(path.clone());
        if !cfg!(test)
            && let Some(file) = session_file()
            && let Some(parent) = file.parent()
            && std::fs::create_dir_all(parent).is_ok()
        {
            if let Ok(entries) = session::remember(&file.with_file_name("recent.json"), &path) {
                self.recents = entries;
            }
            let _ = std::fs::write(file, path.to_string_lossy().as_bytes());
        }
        self.tools = tools;
        self.tools.profiles = publish::recent(&path).unwrap_or_default();
        self.query = None;
        self.quick = None;
        self.path = Some(path);
        self.record_tabs();
        self.thumbnail_epoch = std::time::Instant::now();
        self.p = p;
        self.history_warnings.clear();
        self.history_panel = None;
        self.undo.clear();
        self.redo.clear();
        self.index = 0;

        self.dirty = recover || backup_loaded.is_some() || relinked > 0;
        // Keep the original recovery draft until a deliberate edit or save.
        self.pending_draft = relinked > 0 && !recover;
        self.message = if local {
            "Recovered local edits. Save As to keep a separate copy."
        } else if recover {
            "Recovered draft. Save to keep these changes."
        } else if self.p.items.is_empty() {
            if self.p.makeup.is_empty() && self.p.tattoos.is_empty() {
                "Project ready. Import a clothing folder."
            } else {
                "Artwork loaded. Press F8 to check the project."
            }
        } else {
            "Project loaded."
        }
        .into();

        if let Some(depth) = backup_loaded {
            self.message = format!(
                "Recovered backup {depth}. Use Save As to keep the damaged project intact."
            );
        }
        if relinked > 0 {
            self.message = format!("Relinked {relinked} assets. Save to keep changes.");
        }
        if let Some(snapshot) = undo_saved {
            // The journal describes the last save, before the recovered edits.
            self.restore_history(snapshot.garments().len());
            self.record_edit(HistoryEntry::Project(Box::new(snapshot)));
            self.message.push_str(" Ctrl+Z returns to the last save.");
        } else if !self.dirty && !create {
            self.restore_history(self.p.items.len());
        }
        self.texture = self.tools.preview_variation(&self.p.items, self.index);
        self.load_project_camera();
        self.load_workspace();
        if let Some(i) = self.p.items.get(self.index) {
            self.wardrobe.visit(i);
        }
        self.load();
        Ok(())
    }
    fn attach_textures(&mut self, paths: &[PathBuf]) -> Result<()> {
        if let Some(batch) = import_scan::VariationTarget::capture(self)?.prepare(paths)? {
            batch.commit(self)?;
        }
        Ok(())
    }
    fn change_asset(&mut self, asset: pack::Asset, path: &Path) -> Result<()> {
        use pack::Asset::*;
        let mut item = self
            .p
            .items
            .get(self.index)
            .ok_or_else(|| anyhow::anyhow!("Select a garment"))?
            .clone();
        if matches!(asset, AddAlternate) && !item.alternates.is_empty() {
            anyhow::ensure!(
                self.p.addon && !item.slot.starts_with("p_"),
                "Multiple alternates require a clothing component in add-on mode"
            );
        }
        let generated = if let Texture(index) = asset {
            let selected = (!self.tools.names.is_empty()
                && self.tools.dictionary.as_ref() == item.textures.get(index)
                && !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd")))
            .then_some(self.tools.entry);
            item.replace_variation(index, path, selected)?
        } else {
            pack::replace(&mut item, asset, path)?;
            None
        };
        self.edit();
        self.generated_variations.extend(generated);
        match asset {
            Model | Alternate(_) | AddAlternate => {
                self.tools.preview_rules = false;
                self.tools.alt = match asset {
                    Alternate(i) => i + 1,
                    AddAlternate => item.alternates.len(),
                    _ => 0,
                };
            }
            AddTexture => self.texture = item.textures.len() - 1,
            Texture(i) => self.texture = i,
            Physics => {}
        }
        self.p.items[self.index] = item;
        self.load();
        self.message = match asset {
            AddTexture => "Attached a texture. Review collection assignments before building.",
            AddAlternate => "Attached an alternate. Assign its trigger in Outfit.",
            _ => "Updated the asset in place. Ctrl+Z restores the previous assignment.",
        }
        .into();
        Ok(())
    }
    fn choose_resource() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose a clothing resource containing fxmanifest.lua or __resource.lua")
            .pick_folder()
    }
    fn resource_destination(source: &Path) -> Result<Option<PathBuf>> {
        if project::paired_roots(source)?.is_none() {
            pack::read_manifest(source)?;
        }
        let name = source
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| pack::validate_name(s).is_ok())
            .unwrap_or("clothing");
        let suggested = format!("{}_project", &name[..name.len().min(40)]);
        Ok(rfd::FileDialog::new()
            .set_title("Save editable add-on in a new folder outside the resource")
            .set_file_name(suggested)
            .save_file())
    }
    fn resource_setup(&mut self, source: PathBuf) -> Result<()> {
        let Some(dest) = Self::resource_destination(&source)? else {
            return Ok(());
        };
        self.open_resource_copy(&source, &dest)
    }
    fn open_resource_copy(&mut self, source: &Path, dest: &Path) -> Result<()> {
        let (path, warnings) = project::from_resource(source, dest)?;
        self.open_imported_copy(path, warnings, dest, false)
    }
    fn open_imported_copy(
        &mut self,
        path: PathBuf,
        warnings: Vec<String>,
        dest: &Path,
        archive: bool,
    ) -> Result<()> {
        self.set_project(path, false)?;
        self.message = if archive {
            format!("Imported {} from ZIP.", self.imported_contents())
        } else {
            format!(
                "Imported {} garments, {} decorations and {} makeup slots.",
                self.p.items.len(),
                self.p.tattoos.len(),
                self.p.makeup.len()
            )
        };
        if dest.join("Enhanced").is_dir() {
            self.tools.dual = true;
            self.message
                .push_str(" Enhanced files saved in the project's Enhanced folder.");
        }
        self.report_import_warnings(warnings);
        Ok(())
    }
    fn report_import_warnings(&mut self, warnings: Vec<String>) {
        self.tools.issue_indices.take();
        self.tools.warnings = warnings;
        if !self.tools.warnings.is_empty() {
            self.tools.page = 2;
            self.message.push_str(&format!(
                " Review {} warnings in Checks.",
                self.tools.warnings.len()
            ));
        }
    }
    fn locate_assets(&mut self, roots: &[PathBuf]) -> Result<()> {
        let paths = project::locate_checked_assets(&mut self.p, roots, &self.tools.known_assets)?;
        if paths.is_empty() {
            self.message = "All project assets are available.".into();
            return Ok(());
        }
        self.edit();
        self.p.rebind(&paths);
        self.tools.rebind(&paths);
        self.wardrobe.rebind(&paths);
        self.load();
        self.message = format!(
            "Located {} missing files. Review and save to keep the changes. Ctrl+Z to undo.",
            paths.len()
        );
        Ok(())
    }
    fn import_clothing(&mut self, paths: &[PathBuf]) -> Result<()> {
        if self.p.review_duplicates {
            return self.review_import(paths, false);
        }
        let (items, warnings, skipped, artwork) = Self::scan_import(&self.p, paths)?;
        progress::begin_commit()?;
        self.finish_import(items, warnings, skipped, Default::default(), artwork);
        Ok(())
    }
    fn scan_import(
        project: &Project,
        paths: &[PathBuf],
    ) -> Result<(Vec<pack::Item>, Vec<String>, usize, import_review::Artwork)> {
        let mut artwork = import_review::Artwork::default();
        let expanded;
        let paths = if paths
            .iter()
            .any(|p| package::clothing::archive(p) && !p.is_dir())
        {
            let scratch = tempfile::tempdir()?;
            expanded = package::clothing::expand(paths, scratch.path())?;
            artwork.generated = Some(scratch);
            expanded.as_slice()
        } else {
            paths
        };
        let collect_slots = matches!(paths,[folder] if folder.is_dir());
        let has_folder = collect_slots || paths.iter().any(|path| path.is_dir());
        let recover_ink = project.addon && has_folder;
        if has_folder && artwork.generated.is_none() {
            artwork.generated = Some(tempfile::tempdir()?);
        }
        let scratch = artwork.generated.as_ref().map(|dir| dir.path());
        let recovery = scratch
            .filter(|_| recover_ink)
            .map(|dir| (dir, &mut artwork.ink));
        let (mut items, mut warnings) = pack::scan_import(
            paths,
            if project.female { "female" } else { "male" },
            recovery,
            collect_slots.then_some((&mut artwork.slots, scratch)),
            scratch.filter(|_| !project.addon),
        )?;
        let designs = artwork.ink.designs.len();
        if designs > 0 {
            let mut known: std::collections::HashSet<_> =
                project.tattoos.iter().map(|d| d.spec.identity()).collect();
            artwork
                .ink
                .designs
                .retain(|d| known.insert(d.spec.identity()));
            let duplicates = designs - artwork.ink.designs.len();
            if duplicates > 0 {
                warnings.push(format!(
                    "Skipped {duplicates} duplicate tattoo or badge designs."
                ));
            }
        }
        let found = artwork.slots.len();
        artwork
            .slots
            .retain(|name, _| !project.makeup.contains_key(name));
        if found > artwork.slots.len() {
            warnings.push(format!(
                "Kept {} existing makeup slots. Use Add makeup to project to replace them.",
                found - artwork.slots.len()
            ));
        }
        if project.addon {
            let mut incoming = project::Project {
                items,
                addon: true,
                ..Default::default()
            };
            if let [root] = paths
                && root.join("stream").is_dir()
                && (root.join("fxmanifest.lua").is_file() || root.join("__resource.lua").is_file())
            {
                incoming.recover_layout(root, &mut warnings);
                for item in &mut incoming.items {
                    if item.collection.is_empty() {
                        let female =
                            item.gender == "female" && !incoming.female_collection_name.is_empty();
                        item.collection.clone_from(if female {
                            &incoming.female_collection_name
                        } else {
                            &incoming.collection_name
                        });
                    }
                }
            } else {
                incoming.recover_group_folders();
            }
            items = incoming.items;
        }
        let rules = pack::conditional_switches(&items)?.len();
        let existing: std::collections::HashSet<_> =
            project.items.iter().map(|i| i.model.as_str()).collect();
        let scanned = items.len();
        items.retain(|i| !existing.contains(i.model.as_str()));
        let skipped = scanned - items.len();
        if items.is_empty() && artwork.is_empty() {
            if designs > 0 {
                anyhow::bail!("All matching designs are already in this project.");
            }
            if found > 0 {
                anyhow::bail!(
                    "Already imported. Use Add makeup to project to replace existing slots."
                );
            }
            anyhow::bail!("All {scanned} models are already in this project.");
        }
        anyhow::ensure!(
            skipped == 0 || pack::conditional_switches(&items).is_ok_and(|r| r.len() == rules),
            "Some conditional garments are already present. Import the resource into a new project to keep its relationships"
        );
        Ok((items, warnings, skipped, artwork))
    }
    fn finish_import(
        &mut self,
        items: Vec<pack::Item>,
        warnings: Vec<String>,
        skipped: usize,
        replacements: std::collections::BTreeMap<usize, pack::Item>,
        mut artwork: import_review::Artwork,
    ) {
        self.edit();
        let mut items = items;
        import_review::apply_compression(&self.p, &mut items);
        let added = artwork.summary();
        if let Some(dir) = artwork.generated.take()
            && !dir
                .path()
                .read_dir()
                .is_ok_and(|mut entries| entries.next().is_none())
        {
            self.generated_variations.push(dir);
        }
        if !added.is_empty() {
            let has_makeup = !artwork.slots.is_empty();
            artwork.apply(&mut self.p);
            if has_makeup {
                self.tools.makeup_index = 0;
            }
            if items.is_empty() && replacements.is_empty() {
                self.tools.warnings = warnings;
                self.message = format!("Added {added}. Ctrl+Z to undo.");
                return;
            }
        }
        let starting_empty = self.p.items.is_empty() && self.p.addon;
        self.index = if items.is_empty() {
            replacements.keys().next().copied().unwrap_or(0)
        } else {
            self.p.items.len()
        };
        for (row, item) in replacements {
            self.p.items[row] = item;
        }
        self.query = None;
        self.tools.marked_rows = None;
        self.message = format!("Imported {} models.", items.len());
        if !added.is_empty() {
            self.message.push_str(&format!(" Added {added}."));
        }
        if skipped > 0 {
            self.message
                .push_str(&format!(" Skipped {skipped} existing."));
        }
        self.report_import_warnings(warnings);
        if !items.is_empty() && self.p.addon && self.p.fill_reserved_ids {
            let (first, rows) = self.p.import_with_reservations(items);
            self.index = first;
            let filled = rows.len();
            for idx in rows {
                self.tools.selected.remove(&idx);
            }
            if filled > 0 {
                self.message
                    .push_str(&format!(" Filled {filled} reserved IDs."));
            }
        } else {
            self.p.items.extend(items);
        }
        if starting_empty {
            self.p.recover_group_folders();
        }
        self.texture = self.tools.preview_variation(&self.p.items, self.index);
        self.load();
    }
    fn imported_contents(&self) -> String {
        let contents = [
            (self.p.items.len(), "garment"),
            (self.p.tattoos.len(), "design"),
            (self.p.makeup.len(), "makeup replacement"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, label)| format!("{n} {label}{}", if n == 1 { "" } else { "s" }))
        .collect::<Vec<_>>()
        .join(", ");
        if contents.is_empty() {
            "an empty project".into()
        } else {
            contents
        }
    }
    fn choose_archive() -> Option<Vec<PathBuf>> {
        rfd::FileDialog::new()
            .set_title("Choose clothing archives or one project ZIP")
            .add_filter("ZIP or RPF archives", &["zip", "rpf"])
            .pick_files()
    }
    fn archive_destination() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose a new folder for the imported project")
            .set_file_name("imported_pack")
            .save_file()
    }
    fn import_archives(&mut self, paths: &[PathBuf]) -> Result<()> {
        if let [path] = paths
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            return self.import_project_zip(path);
        }
        if self.path.is_some() {
            return self.import_clothing(paths);
        }
        let Some(dest) = Self::archive_destination() else {
            return Ok(());
        };
        let scratch = tempfile::tempdir()?;
        let roots = package::clothing::expand(paths, scratch.path())?;
        let (items, warnings) =
            pack::scan_paths(&roots, if self.p.female { "female" } else { "male" })?;
        let project = project::Project {
            female: items.iter().all(|i| i.gender == "female"),
            items,
            addon: true,
            ..Default::default()
        };
        let saved = project::save_import(project, &dest)?;
        self.open_imported_copy(saved, warnings, &dest, false)
    }
    fn import_project_zip(&mut self, path: &Path) -> Result<()> {
        let Some(dest) = Self::archive_destination() else {
            return Ok(());
        };
        let (project, warnings) =
            package::import_archive_as(path, &dest, if self.p.female { "female" } else { "male" })?;
        self.open_imported_copy(project, warnings, &dest, true)
    }

    fn read_cloth_project(
        source: &Path,
        defer: bool,
        selection: Option<durty_picker::Selection<'_>>,
    ) -> Result<Option<(project::Project, tempfile::TempDir, Option<dct::Report>)>> {
        let scratch = tempfile::tempdir()?;
        let durty_save = dct::folder_save(source)?;
        let folder_save = if durty_save.is_none() {
            grzy::folder_save(source)?
        } else {
            None
        };
        let folder = source;
        let source = durty_save
            .as_deref()
            .or(folder_save.as_deref())
            .unwrap_or(source);
        let mut chosen_folder = None;
        let root = if durty_save.is_some() {
            dct::asset_root(folder)?
        } else if let Some(data) = dct::backup_root(source)? {
            data
        } else if folder_save.is_some()
            && source
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("autosave.json"))
        {
            folder.to_owned()
        } else if dct::archived(source) {
            scratch.path().to_owned()
        } else {
            chosen_folder = session_file().map(|p| p.with_file_name("import-folders.json"));
            let mut picker = rfd::FileDialog::new()
                .set_title("Choose the clothing folder this project may read");
            if let Some(root) = chosen_folder
                .as_deref()
                .and_then(|p| session::import_folder(p, source))
            {
                picker = picker.set_directory(root);
            }
            let Some(root) = picker.pick_folder() else {
                return Ok(None);
            };
            root
        };
        let mut verification = None;
        let imported = if dct::archived(source)
            || source
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("dctproj"))
        {
            let (project, matched, report) =
                dct::read_for_import(source, &root, scratch.path(), true, defer, true, selection)?;
            let detail = if matched == 0 {
                String::new()
            } else {
                format!(
                    "\n{matched} files matched by original filename only. Verify these assets before building.\n"
                )
            };
            let prompt = format!(
                "Import {} garments, {} decorations and {} makeup replacements?{detail}\n\n{}",
                project.items.len(),
                project.tattoos.len(),
                project.makeup.len(),
                report.warnings.join("\n")
            );
            if rfd::MessageDialog::new()
                .set_title("Import Durty clothing?")
                .set_description(prompt)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                != rfd::MessageDialogResult::Yes
            {
                return Ok(None);
            }
            verification = defer.then_some(report);
            project
        } else {
            let load = |source: &Path| {
                grzy::read_selected_with_relocation(
                    source,
                    &root,
                    scratch.path(),
                    selection,
                    |count| {
                        Ok(rfd::MessageDialog::new()
                        .set_title("Reserve encrypted garment IDs?")
                        .set_description(format!("Skip {count} encrypted garments and keep their IDs blank? Each blank needs an unlocked garment of the same gender and category in this import."))
                        .set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes)
                    },
                    |old, resolved| {
                        Ok(rfd::MessageDialog::new().set_title("Reconnect moved clothing?")
                        .set_description(format!("Original folder\n{}\n\nUse this folder instead?\n{}\n\nFilenames and subfolders must match.",old.display(),resolved.display()))
                        .set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes)
                    },
                )
            };
            match load(source) {
                Ok(Some(project)) => project,
                Ok(None) => return Ok(None),
                Err(original) if folder_save.is_some() && selection.is_none() => {
                    progress::checkpoint()?;
                    let external = source
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("autosave.external.json"));
                    let Some((backup, project)) = grzy::recover(folder, external, load)
                        .map_err(|error| anyhow::anyhow!("{original:#}\n{error:#}"))?
                    else {
                        return Ok(None);
                    };
                    if rfd::MessageDialog::new().set_title("Recover grzy backup?")
                        .set_description(format!("The current save could not open.\n{original}\n\nImport {} garments from {} into a new copy?",project.items.len(),backup.file_name().unwrap_or_default().to_string_lossy()))
                        .set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{
                        return Ok(None);
                    }
                    project
                }
                Err(error) => return Err(error),
            }
        };
        if let Some(prefs) = chosen_folder {
            let _ = session::remember_import(&prefs, source, &root);
        }
        Ok(Some((imported, scratch, verification)))
    }
    fn choose_merge(&self) -> Result<Option<import_scan::Prepared>> {
        let Some(other) = rfd::FileDialog::new()
            .add_filter(
                "Clothing projects and ZIPs",
                &[
                    "vcloth",
                    "zip",
                    "dctproj",
                    "dctexport",
                    "dctpackage",
                    "json",
                ],
            )
            .set_title("Choose the project to add")
            .pick_file()
        else {
            return Ok(None);
        };
        self.prepare_merge(other, None)
    }
    fn prepare_merge(
        &self,
        other: PathBuf,
        selection: Option<durty_picker::Selection<'_>>,
    ) -> Result<Option<import_scan::Prepared>> {
        let Some(dest) = rfd::FileDialog::new()
            .set_title("Save both projects in a new folder")
            .set_file_name("merged_pack")
            .save_file()
        else {
            return Ok(None);
        };
        let (incoming, mut warnings, scratch) = if selection.is_some()
            || other.extension().is_some_and(|e| {
                (dct::archived(&other) && !e.eq_ignore_ascii_case("zip"))
                    || e.eq_ignore_ascii_case("dctproj")
                    || e.eq_ignore_ascii_case("json")
            }) {
            let Some((project, scratch, _)) = Self::read_cloth_project(&other, false, selection)?
            else {
                return Ok(None);
            };
            (project, Vec::new(), Some((scratch, None)))
        } else {
            package::merge_source(&other, &dest)?
        };
        let count = incoming.items.len();
        let mut merged = self.p.clone().merge(incoming)?;
        let assets = project::MergeAssets::collect(
            &mut merged,
            self.p.items.len(),
            self.path
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("Open a project before merging."))?,
            &other,
            scratch.as_ref().map(|(dir, _)| dir),
        )?;
        assets.report(&mut warnings);
        progress::checkpoint()?;
        progress::report(format_args!("Copying merged clothing assets…"));
        import_scan::Managed::merge(merged, &dest, assets, count, warnings).map(Some)
    }
    fn import_cloth_project(&mut self, source: &Path) -> Result<()> {
        self.import_selection(source, None)
    }
    fn import_selection(
        &mut self,
        source: &Path,
        selection: Option<durty_picker::Selection<'_>>,
    ) -> Result<()> {
        if let Some(prepared) = Self::prepare_cloth_import(source, selection)? {
            self.accept_import(prepared)?;
        }
        Ok(())
    }

    fn prepare_cloth_import(
        source: &Path,
        selection: Option<durty_picker::Selection<'_>>,
    ) -> Result<Option<import_scan::Prepared>> {
        progress::report(format_args!("Reading clothing project…"));
        let Some((mut imported, scratch, verification)) =
            Self::read_cloth_project(source, true, selection)?
        else {
            return Ok(None);
        };
        if verification.is_none() && std::mem::take(&mut imported.link_assets) {
            match rfd::MessageDialog::new()
                .set_title("Keep grzy asset links?")
                .set_description("Yes links files beneath the new project folder. Other files are copied. No creates an independent managed copy.")
                .set_buttons(rfd::MessageButtons::YesNoCancel)
                .show() {
                rfd::MessageDialogResult::Yes => {
                    let Some(path) = rfd::FileDialog::new()
                        .set_title("Save in or above the clothing folder")
                        .add_filter("vClothTool", &["vcloth"])
                        .set_file_name("clothing_project.vcloth")
                        .save_file() else { return Ok(None) };
                    progress::report(format_args!("Preparing linked clothing…"));
                    let linked = project::LinkedImport::prepare(&path, imported, Some(scratch.path()))?;
                    return Ok(Some(import_scan::Prepared::Linked(linked)));
                }
                rfd::MessageDialogResult::No => {}
                _ => return Ok(None),
            }
        }
        let Some(dest) = rfd::FileDialog::new()
            .set_title("Save a managed copy in a new folder")
            .set_file_name(
                verification
                    .as_ref()
                    .map(|report| report.suggested_project_name.as_str())
                    .unwrap_or("clothing_project"),
            )
            .save_file()
        else {
            return Ok(None);
        };
        progress::checkpoint()?;
        progress::report(format_args!("Copying clothing assets…"));
        import_scan::Managed::prepare(imported, &dest, verification, |n| {
            rfd::MessageDialog::new().set_title("Import changed assets?").set_description(format!("{n} models or textures differ from the Durty save. Keep these copies? Search durty-changed to review them.")).set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes
        })
    }
    fn choose_open_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(
                "Clothing projects",
                &[
                    "vcloth",
                    "dctproj",
                    "dctexport",
                    "dctpackage",
                    "json",
                    "zip",
                ],
            )
            .pick_file()
    }
    fn open_paths(&mut self, paths: Vec<PathBuf>) -> Result<()> {
        if self.path.is_none()
            && !paths.is_empty()
            && paths.iter().all(|p| quick_look::supported(p))
        {
            return self.open_quick(paths, 0);
        }
        if self.path.is_some()
            && self.index < self.p.items.len()
            && import_scan::texture_paths(&paths)
            && paths.iter().all(|p| p.is_file())
        {
            return self.attach_textures(&paths);
        }
        if self.path.is_none()
            && !paths.is_empty()
            && paths
                .iter()
                .all(|p| package::clothing::archive(p) && !p.is_dir())
        {
            return self.import_archives(&paths);
        }
        if let [path] = paths.as_slice() {
            if path.is_dir() {
                match project::folder_projects(path)? {
                    project::FolderProjects::One(file) => {
                        progress::checkpoint()?;
                        return self.set_project(file, false);
                    }
                    project::FolderProjects::Multiple => {
                        let Some(file) = rfd::FileDialog::new()
                            .set_title("Choose a clothing project")
                            .set_directory(path)
                            .add_filter("vClothTool", &["vcloth"])
                            .pick_file()
                        else {
                            return Ok(());
                        };
                        progress::checkpoint()?;
                        return self.set_project(file, false);
                    }
                    project::FolderProjects::None if dct::folder_save(path)?.is_some() => {
                        self.durty_picker = Some(durty_picker::Picker::folder(path.clone())?);
                        return Ok(());
                    }
                    project::FolderProjects::None if grzy::folder_save(path)?.is_some() => {
                        return self.import_cloth_project(path);
                    }
                    project::FolderProjects::None
                        if self.path.is_none() || project::paired_roots(path)?.is_some() =>
                    {
                        return self.resource_setup(path.clone());
                    }
                    project::FolderProjects::None => {}
                }
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
            {
                return self.import_project_zip(path);
            } else if path.extension().is_some_and(|ext| {
                dct::archived(path)
                    || ext.eq_ignore_ascii_case("dctproj")
                    || ext.eq_ignore_ascii_case("json")
            }) {
                return self.import_cloth_project(path);
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("vcloth"))
            {
                progress::checkpoint()?;
                return self.set_project(path.clone(), false);
            }
        }
        anyhow::ensure!(
            self.path.is_some(),
            "Create a project before dropping clothing files."
        );
        self.import_clothing(&paths)
    }
    fn run(&mut self, a: Action) -> Result<()> {
        self.run_action(a, false)
    }
    fn take_version(&mut self, index: usize) -> Result<(project::Project, String)> {
        use anyhow::Context as _;
        let versions = self
            .versions
            .take()
            .context("Browse project backups first")?;
        let entry = versions.get(index).context("Select an available backup")?;
        let path = self.path.as_ref().context("Open a project first")?;
        Ok((entry.read_version(path)?, entry.label()))
    }

    fn run_action(&mut self, a: Action, defer_camera: bool) -> Result<()> {
        use crate::Action::*;
        if !matches!(a, Tool(tools::Tool::MeshPick) | ZoomIn | ZoomOut | WheelZoom(_)) {
            self.tools.mesh_cursor = None;
        }
        if matches!(
            a,
            FilterGender(_)
                | FilterKind(_)
                | FilterSlot(_)
                | ToggleIssuesOnly
                | Select(_)
                | SelectRowRange(_)
                | ToggleRowCheck(_)
                | Browser(_)
        ) && let Some(query) = &mut self.query
        {
            query.editing = false;
        }
        let n = self.p.items.len();
        let previous_index = self.index;
        let dialog = || rfd::FileDialog::new().add_filter("vClothTool", &["vcloth"]);
        match a {
            Setup(choice) => {
                anyhow::ensure!(
                    self.path.is_some() && self.p.items.is_empty() && self.p.tattoos.is_empty(),
                    "Use setup before importing garments or tattoos"
                );
                if !choice.selected(&self.p) {
                    self.edit();
                    choice.apply(&mut self.p);
                    self.message =
                        "Setup updated. Choose a folder or drop clothing files here.".into();
                }
                return Ok(());
            }
            ToggleFillIds => {
                anyhow::ensure!(
                    self.p.addon,
                    "Automatic filling requires an add-on project."
                );
                self.edit();
                self.p.fill_reserved_ids = !self.p.fill_reserved_ids;
                self.message = if self.p.fill_reserved_ids {
                    "Add-on imports fill reserved clothing and texture IDs first."
                } else {
                    "Imports append new garments."
                }
                .into();
                return Ok(());
            }
            ToggleGroupFolders => {
                self.edit();
                self.p.group_folders = !self.p.group_folders;
                self.message = if self.p.group_folders {
                    "Stream folders by gender, group and category."
                } else {
                    "Group folders off."
                }
                .into();
                return Ok(());
            }
            ToggleClothesDump => {
                self.edit();
                self.p.clothes_dump = !self.p.clothes_dump;
                self.message = if self.p.clothes_dump {
                    "Durty dump enabled: FiveM add-ons, v5 build preset 75, no other custom packs."
                } else {
                    "Durty dump off."
                }
                .into();
                return Ok(());
            }
            ToggleTattoosDump => {
                self.edit();
                self.p.tattoos_dump = !self.p.tattoos_dump;
                self.message = if self.p.tattoos_dump {
                    "Durty tattoos dump enabled for FiveM tattoos and badges."
                } else {
                    "Durty tattoos dump off."
                }
                .into();
                return Ok(());
            }
            ToggleCategoryFolders => {
                self.edit();
                self.p.group_folders = false;
                self.p.category_folders = !self.p.category_folders;
                self.message = if self.p.category_folders {
                    "FiveM clothing files grouped by category."
                } else {
                    "FiveM clothing files share one stream folder."
                }
                .into();
                return Ok(());
            }
            ToggleLinkedAssets => {
                self.edit();
                self.p.link_assets = !self.p.link_assets;
                self.message = if self.p.link_assets {
                    "Files under this project folder stay linked. Other files are copied on save."
                } else {
                    "Save to copy linked files into the project."
                }
                .into();
                return Ok(());
            }
            ToggleDraftAutosave => {
                self.edit();
                self.p.disable_draft_autosave = !self.p.disable_draft_autosave;
                self.message = if self.p.disable_draft_autosave {
                    self.autosave.cancel_pending();
                    "Draft autosave off. Save manually with Ctrl+S."
                } else {
                    "Draft autosave on. Ctrl+S saves the project."
                }
                .into();
                return Ok(());
            }
            ToggleAutoCompressImports => {
                self.edit();
                self.p.auto_compress_imports = !self.p.auto_compress_imports;
                self.message = if self.p.auto_compress_imports {
                    "New garments will use Auto DXT on export."
                } else {
                    "New garments will keep their original compression."
                }
                .into();
                return Ok(());
            }
            ToggleReviewDuplicates => {
                self.edit();
                self.p.review_duplicates = !self.p.review_duplicates;
                self.message = if self.p.review_duplicates {
                    "Matching models will open for review before import."
                } else {
                    "Matching models will import automatically."
                }
                .into();
                return Ok(());
            }
            ToggleKeepIds => {
                self.edit();
                self.p.keep_ids_on_remove = !self.p.keep_ids_on_remove;
                self.message = if self.p.keep_ids_on_remove {
                    "Remove and Detach now leave blank slots."
                } else {
                    "Remove and Detach now close gaps."
                }
                .into();
                return Ok(());
            }
            ProjectDetails | ResourceSizeCap => {
                self.show_details(matches!(a, ResourceSizeCap));
                return Ok(());
            }
            FinishDetails(apply) => return self.finish_details(apply),
            CancelOperation => return Ok(()),
            Shortcut(cmd) => return shortcuts::run(self, cmd),
            Commands => {
                self.palette = self.palette.is_none().then(Default::default);
                return Ok(());
            }
            ImportOptions => {
                self.import_options = !self.import_options;
                return Ok(());
            }
            Tab(index) => {
                self.switch_tab(index);
                return Ok(());
            }
            ResolveClose(window) => return self.resolve_close(window.is_some()),
            WorkspaceLayout(cmd) => return wardrobe::layouts::run(self, cmd),
            Browser(c) => {
                self.change_browser(c);
                return Ok(());
            }
            HistoryLog => {
                self.history_panel = Some(self.operation_history());
                return Ok(());
            }
            CloseTab => return Ok(()),
            CycleBackdrop => {
                self.renderer.backdrop = self.renderer.backdrop.next();
                self.message = format!(
                    "{} background · {} exports",
                    self.renderer.backdrop.label(),
                    if self.transparent {
                        "Transparent"
                    } else {
                        "Opaque"
                    }
                );
                return Ok(());
            }
            QuickLook | QuickStep(_) | CloseQuick | QuickMesh(_) | QuickWire | QuickReset
            | QuickFit => {
                return self.quick_action(a, defer_camera);
            }
            DropFiles => {
                let paths = std::mem::take(&mut self.dropped);
                if let Some(active) = self.recovery_index.take() {
                    let marker = self.session.take();
                    let selected = paths.get(active).cloned();
                    let mut errors = Vec::new();
                    for path in paths {
                        if let Err(err) = self.open_or_create(path.clone(), None) {
                            errors.push(format!("{} · {err}", path.display()));
                        }
                    }
                    let index = self.documents().position(|t| t.path == selected);
                    if let Some(index) = index {
                        self.switch_tab(index);
                    }
                    self.session = marker;
                    self.record_tabs();
                    anyhow::ensure!(errors.is_empty(), "Could not restore {}", errors.join("\n"));
                    return Ok(());
                }
                return self.open_paths(paths);
            }
            PickDurty | DurtyRow(_) | DurtyAll(_) | DurtyReview | DurtySettings
            | DurtyVersion(_) | DurtyClearVisible | DurtyCancel | DurtyImport | DurtyMerge => {
                return self.pick_durty(a);
            }
            FromDurtyFolder | FromGrzyFolder | FromClothProject => {
                if let Some(prepared) = Self::choose_cloth_import(a)? {
                    self.accept_import(prepared)?;
                }
                return Ok(());
            }
            FromFiveM => {
                let Some(source) = Self::choose_resource() else {
                    return Ok(());
                };
                return self.resource_setup(source);
            }
            ImportArchive => {
                let Some(path) = Self::choose_archive() else {
                    return Ok(());
                };
                return self.import_archives(&path);
            }
            CheckUpdate | ShowUpdate | PreferUpdate(_) | ConfigureUpdate(_) => {
                let root = session_file()
                    .ok_or_else(|| anyhow::anyhow!("Missing local settings directory"))?
                    .with_file_name("updates");
                let outcome = match a {
                    ConfigureUpdate(disable) => updates::configure(&root, disable),
                    PreferUpdate(true) => updates::activate(&root),
                    PreferUpdate(false) => updates::deactivate(&root),
                    ShowUpdate => updates::verified_stage(&root).map(|file| {
                        self.update_status = UpdateStatus::Reveal(file);
                        None
                    }),
                    _ => updates::checked(&root).map(|(message, ready)| {
                        self.update_status = if ready {
                            UpdateStatus::Ready
                        } else {
                            UpdateStatus::Hidden
                        };
                        Some(message)
                    }),
                };
                let result = match outcome {
                    Ok(Some(message)) => {
                        match a {
                            ConfigureUpdate(true) => self.update_status = UpdateStatus::Hidden,
                            ConfigureUpdate(false) | PreferUpdate(true) => {
                                self.update_status = UpdateStatus::Ready;
                            }
                            _ => {}
                        }
                        message
                    }
                    Ok(None) => return Ok(()),
                    Err(error) => {
                        self.update_status = UpdateStatus::Failed;
                        format!("Update check failed. {error:#}")
                    }
                };
                rfd::MessageDialog::new()
                    .set_title("Private update status")
                    .set_description(format!(
                        "Current version {}\n\n{result}",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .show();
                return Ok(());
            }
            PrepareUpdate | RestoreBuild => {
                let outcome = updates::portable(matches!(a, RestoreBuild));
                let (title, message) = match outcome {
                    Ok(Some(message)) => ("Portable build ready", message),
                    Ok(None) => return Ok(()),
                    Err(e) => ("Portable build unavailable", format!("{e:#}")),
                };
                rfd::MessageDialog::new()
                    .set_title(title)
                    .set_description(format!(
                        "{message}\n\nThe running installation is unchanged."
                    ))
                    .show();
                self.message = message;
                return Ok(());
            }
            GithubUpdate => return Ok(()),
            InstallUpdate(_) => {
                let update = self
                    .pending_update
                    .take()
                    .ok_or_else(|| anyhow::anyhow!("Missing update"))?;
                if self.needs_close_prompt(true) {
                    self.resolve_close(true)?;
                }
                update.install()?;
                return Ok(());
            }
            ThirdPartyNotices => {
                if let Some(output) = rfd::FileDialog::new()
                    .add_filter("Text", &["txt"])
                    .set_file_name("THIRD-PARTY-NOTICES.txt")
                    .save_file()
                {
                    anyhow::ensure!(
                        output
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("txt")),
                        "Choose a .txt file."
                    );
                    let mut file =
                        tempfile::NamedTempFile::new_in(output.parent().unwrap_or(Path::new(".")))?;
                    std::io::Write::write_all(
                        &mut file,
                        include_bytes!("../assets/THIRD-PARTY-NOTICES.txt"),
                    )?;
                    file.persist_noclobber(&output)
                        .map_err(|err| anyhow::anyhow!("Choose a new filename. {}", err.error))?;
                    self.message = "Saved third-party notices.".into();
                }
                return Ok(());
            }
            AutoClipping | ExportDiagnostics => unreachable!("handled in act"),
            CrashReport => {
                let source = report_path()
                    .filter(|p| p.is_file())
                    .ok_or_else(|| anyhow::anyhow!("No crash report available."))?;
                if let Some(output) = rfd::FileDialog::new()
                    .set_title("Save version, OS, architecture and source line")
                    .add_filter("JSON", &["json"])
                    .set_file_name("vClothTool-crash.json")
                    .save_file()
                {
                    session::export_report(&source, &output)?;
                    self.message =
                        "Saved a local crash report without project paths or panic text.".into();
                }
                return Ok(());
            }
            Recent(index) => {
                let path = self
                    .recents
                    .get(index)
                    .ok_or_else(|| anyhow::anyhow!("Recent project unavailable"))?
                    .clone();
                return self.set_project(path, false);
            }
            Resume => {
                return self.set_project(
                    self.recent
                        .clone()
                        .ok_or_else(|| anyhow::anyhow!("No recent project"))?,
                    false,
                );
            }
            Mcp => anyhow::bail!("Start MCP from the desktop window."),
            ExportEditorPreset => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Editor preset", &["json"])
                    .set_file_name("editor-preset.json")
                    .save_file()
                {
                    editor_preset::Preset::capture(self).save(&path)?;
                    self.message = "Editor preset saved with author and workflow settings.".into();
                }
                return Ok(());
            }
            NewFromPreset => {
                let Some(file) = rfd::FileDialog::new()
                    .add_filter("Editor preset", &["json"])
                    .pick_file()
                else {
                    return Ok(());
                };
                let preset = editor_preset::Preset::read(&file)?;
                if let Some(path) = dialog()
                    .set_title(
                        "Save new project · Filename becomes the resource name (e.g. city_clothes)",
                    )
                    .set_file_name("wardrobe.vcloth")
                    .save_file()
                {
                    preset.create(self, path)?;
                }
                return Ok(());
            }
            New | NewFromSettings | Open => {
                let create = matches!(a, New | NewFromSettings);
                #[cfg(windows)]
                let _warmup = if !create && self.renderer.gpu_ready(std::time::Instant::now()) {
                    preview::worker::warm_for_picker()
                } else {
                    None
                };
                let Some(path) = (if create {
                    let pick = || {
                        dialog().set_title("Save new project · Filename becomes the resource name (e.g. city_clothes)").set_file_name("wardrobe.vcloth").save_file()
                    };
                    #[cfg(test)]
                    let pick = || match self.new_project_picker.take() {
                        Some(answer) => {
                            assert_eq!(std::thread::current().name(), Some("native-dialog"));
                            answer
                        }
                        None => pick(),
                    };
                    #[cfg(test)]
                    let mut pick = pick;
                    pick()
                } else {
                    Self::choose_open_file()
                }) else {
                    return Ok(());
                };
                if create {
                    let name = path.file_stem().unwrap_or_default().to_string_lossy();
                    if pack::validate_name(&name).is_err() {
                        rfd::MessageDialog::new().set_title("Resource name").set_description("You can save this project. Choose a valid name such as city_clothes when building.").show();
                    }
                }
                return if matches!(a, NewFromSettings) {
                    self.open_or_create(path, Some(self.p.new_from_settings()))
                } else if create {
                    self.set_project(path, true)
                } else {
                    self.open_paths(vec![path])
                };
            }
            Antialiasing | NativeMotion | GpuBudget | TextureQuality | Renderer
                if self.renderer.cpu_only =>
            {
                self.message = "Restart without VCLOTH_CPU_ONLY=1 to enable GPU previews.".into();
                return Ok(());
            }
            NativeMotion => {
                self.renderer.native_motion = !self.renderer.native_motion;
                self.message = if self.renderer.native_motion {
                    "GPU motion uses the viewport resolution."
                } else {
                    "GPU motion limited to 1,280 px on the longest edge."
                }
                .into();
                self.queue_preview();
                return Ok(());
            }
            Antialiasing | GpuBudget | TextureQuality => {
                if matches!(a, TextureQuality) {
                    self.renderer.quality = self.renderer.quality.next();
                } else if matches!(a, Antialiasing) {
                    self.renderer.samples = match self.renderer.samples {
                        1 => 2,
                        2 => 4,
                        _ => 1,
                    };
                } else if self.renderer.auto_budget {
                    self.renderer.auto_budget = false;
                    self.renderer.budget_mib = 128;
                } else if self.renderer.budget_mib == 1024 {
                    self.renderer.auto_budget = true;
                } else {
                    self.renderer.budget_mib *= 2;
                }
                self.renderer.reset_retry();
                self.renderer.accelerated = true;
                self.queue_preview();
                self.message = format!(
                    "{} · Requested {}× MSAA · {}",
                    self.renderer.quality.label(),
                    self.renderer.samples,
                    if self.renderer.auto_budget {
                        "Auto GPU budget".to_owned()
                    } else {
                        format!("{} MiB budget", self.renderer.budget_mib)
                    }
                );
                return Ok(());
            }
            Renderer => {
                if !self.renderer.reset_retry() {
                    self.renderer.accelerated = !self.renderer.accelerated;
                }
                self.queue_preview();
                self.message = if self.renderer.accelerated {
                    "GPU preview requested"
                } else {
                    "CPU preview requested"
                }
                .into();
                return Ok(());
            }
            // Settings and local recovery are available from Welcome.
            _ if self.path.is_none()
                && !matches!(
                    a,
                    OpenSettings
                        | Tool(tools::Tool::MeshPick)
                        | SettingsSection(0 | 2)
                        | BrowseLocalCopies
                        | RecoverLocal(_)
                        | CloseModals
                ) =>
            {
                return Ok(());
            }
            Tool(t) => return self.tool(t),
            LocateAssets => {
                while let Some(roots) = rfd::FileDialog::new()
                    .set_title("Locate missing assets")
                    .pick_folders()
                {
                    let Err(error) = self.locate_assets(&roots) else {
                        break;
                    };
                    progress::checkpoint()?;
                    if !Self::retry_asset_search(&error) {
                        break;
                    }
                    progress::checkpoint()?;
                }
                return Ok(());
            }
            ReloadProject => {
                let snapshot = if self.dirty {
                    let Some(dest) = dialog()
                        .set_title("Save unsaved edits before reloading")
                        .set_file_name("before_reload.vcloth")
                        .save_file()
                    else {
                        return Ok(());
                    };
                    Some(dest)
                } else {
                    None
                };
                return self.reload_project(snapshot);
            }
            MergeProject => {
                if let Some(prepared) = self.choose_merge()? {
                    self.accept_import(prepared)?;
                }
                return Ok(());
            }
            RecoverShop => {
                anyhow::ensure!(self.p.addon, "Shop recovery requires an add-on project.");
                anyhow::ensure!(
                    self.p
                        .items
                        .iter()
                        .any(|i| i.durty_origin.is_some() && !i.reserved_drawable),
                    "Import Durty garments first."
                );
                let Some(folder) = rfd::FileDialog::new()
                    .set_title("Choose a FiveM resource or parent folder")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let plan = audit::shop_recovery::plan(&self.p.items, &folder)?;
                let summary = format!(
                    "{} resources · {} garments to update · {} conflicts · {} unavailable",
                    plan.resources, plan.matched, plan.conflicts, plan.missing
                );
                let warning = plan
                    .warnings
                    .first()
                    .map(|w| format!("\n{w}"))
                    .unwrap_or_default();
                if plan.matched == 0 {
                    self.message = format!("{summary}{warning}");
                    return Ok(());
                }
                self.shop_review = Some(shop_review::Review::new(plan));
                self.message =
                    "Select the variations to update. Unlisted fields stay unchanged.".into();
                return Ok(());
            }
            PackDecision(apply) if self.batch_review.is_some() => {
                return self.finish_batch_review(apply);
            }
            PackDecision(apply) => return self.finish_pack_review(apply),
            ShopApply => {
                let review = self
                    .shop_review
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Open shop recovery first"))?;
                progress::checkpoint()?;
                let snapshot =
                    project::history::Snapshot::capture(&self.p, self.previous_snapshot());
                let count = review
                    .plan
                    .apply_selected(&mut self.p.items, &review.selected)?;
                self.record_project_edit(snapshot);
                self.shop_review = None;
                self.message = format!("Updated {count} shop entries. Ctrl+Z to undo.");
                return Ok(());
            }
            ShopPage(_) | ShopToggle(_) | ShopAll(_) | ShopCancel => {
                if let Some(review) = &mut self.shop_review {
                    match a {
                        ShopPage(step) => review.page(step),
                        ShopToggle(index) => review.toggle(index),
                        ShopAll(value) => review.select_all(value),
                        ShopCancel => {
                            self.shop_review = None;
                            self.message = "Shop recovery cancelled.".into();
                        }
                        _ => unreachable!(),
                    }
                }
                return Ok(());
            }
            RecoverAudio | RecoverFlags => {
                let flags = matches!(a, RecoverFlags);
                let mode = if flags {
                    audit::Recovery::Flags
                } else {
                    audit::Recovery::Audio
                };
                anyhow::ensure!(
                    self.p.items.iter().any(|i| mode.eligible(i)),
                    "No pending garments for this recovery."
                );
                let Some(folder) = rfd::FileDialog::new()
                    .set_title("Choose a FiveM resource or parent folder")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let plan = audit::recovery_plan(&self.p.items, &folder, mode)?;
                let summary = format!(
                    "{} resources · {} matches · {} conflicts · {} unavailable",
                    plan.resources, plan.matched, plan.conflicts, plan.missing
                );
                if plan.matched == 0 {
                    self.message = format!("{summary} · {} unchanged", plan.unchanged);
                    return Ok(());
                }
                let warning = plan
                    .warnings
                    .first()
                    .map(|w| format!("\nResource warning: {w}"))
                    .unwrap_or_default();
                if rfd::MessageDialog::new()
                    .set_title(if flags{"Recover Durty flags?"}else{"Recover Durty sounds?"})
                    .set_description(if flags{format!("{summary}{warning}\nAdd missing flags across unreviewed garments?\n{}",plan.flag_summary())}else{format!("{summary}{warning}\nApply sounds to matching models across the project?")})
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes
                {
                    progress::checkpoint()?;
                    self.edit();
                    plan.apply(&mut self.p.items);
                    self.message = format!("Updated {} garments. Ctrl+Z to undo.", plan.matched);
                }
                return Ok(());
            }
            BrowseLocalCopies => {
                self.local_copies = Some(session::local_copies()?);
                self.modal_cursor = None;
                return Ok(());
            }
            RecoverLocal(index) => {
                use anyhow::Context as _;
                let copies = self
                    .local_copies
                    .as_mut()
                    .context("Open local recovery first")?;
                let entry = copies.get_mut(index).context("Select a recovery copy")?;
                if !entry.available() {
                    return Ok(());
                }
                let captured = entry
                    .capture()
                    .inspect_err(|_| entry.mark_unavailable("File changed or unavailable"))?;
                let (mut project, count) = match session::recover_local(&captured, &[]) {
                    Ok(p) => p,
                    Err(err) if err.is::<project::MissingAsset>() => {
                        let Some(repaired) = Self::repair_manifest(&entry.file, &captured, true)?
                        else {
                            return Ok(());
                        };
                        repaired
                    }
                    Err(err) => {
                        entry.mark_unavailable("Cannot open this project");
                        return Err(err.context("Unable to read the local recovery copy"));
                    }
                };
                let Some(folder) = rfd::FileDialog::new()
                    .set_title("Choose a new folder for the recovered project")
                    .set_file_name("recovered_clothing")
                    .save_file()
                else {
                    return Ok(());
                };
                anyhow::ensure!(
                    project::stamp_matches(&entry.file, &captured)?,
                    "Local copy changed. Refresh the list and choose it again."
                );
                project.link_assets = false;
                let path = project::save_import(project, &folder)?;
                self.set_project(path, false)?;
                self.local_copies = None;
                self.message = format!(
                    "Recovered a separate project. {count} assets relinked. Local copy retained."
                );
                return Ok(());
            }
            BrowseVersions => {
                use anyhow::Context as _;
                let path = self.path.as_ref().context("Open a project first")?;
                self.versions = Some(project::backups::inventory(path)?);
                self.modal_cursor = None;
                return Ok(());
            }
            CompareProject | CompareSaved | CompareVersion(_) => {
                let saved = matches!(a, CompareSaved);
                let source = if let CompareVersion(index) = a {
                    let (disk, label) = self.take_version(index)?;
                    Some((disk, label))
                } else {
                    let other = if saved {
                        self.path.clone()
                    } else {
                        dialog().pick_file()
                    };
                    other
                        .map(|path| {
                            project::open(&path)
                                .map(|p| (p, filename(&path.to_string_lossy()).to_string()))
                        })
                        .transpose()?
                };
                if let Some((disk, label)) = source {
                    let (before, after) = if saved {
                        (&disk, &self.p)
                    } else {
                        (&self.p, &disk)
                    };
                    let (_, changes) = project::compare::collect(before, after, 0, u64::MAX)?;
                    self.message =
                        "Click a change for details. Enter opens the selected garment.".into();
                    self.changes = Some(change_view::Viewer::new(
                        changes,
                        &self.p.items,
                        &disk.items,
                        saved,
                        if saved {
                            "Saved → Current".into()
                        } else {
                            format!("Current → {label}")
                        },
                    ));
                }
                return Ok(());
            }
            OpenChangedGarment(index) => {
                anyhow::ensure!(
                    index < self.p.items.len(),
                    "Garment unavailable in this project."
                );
                self.changes = None;
                self.query = None;
                self.tools.marked_rows = None;
                self.message = format!(
                    "Garment {} · {}",
                    index + 1,
                    garment_title(&self.p.items[index])
                );
                return self.run(Select(index));
            }
            CloseChanges => {
                self.changes = None;
                self.message = "Comparison closed.".into();
                return Ok(());
            }
            ExportMerge => {
                return self
                    .port_review
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Review a merge first"))?
                    .export_merge();
            }
            CancelPort => {
                self.port_review = None;
                self.message.clear();
                return Ok(());
            }
            MigrationRecord(record) => {
                if let Some(review) = &mut self.port_review {
                    review.select_record(record);
                }
                return Ok(());
            }
            MigrationTab(tab) => {
                if let Some(review) = &mut self.port_review {
                    review.select_tab(tab);
                }
                return Ok(());
            }
            PortSort | PortClear => {
                if let Some(review) = &mut self.port_review {
                    if matches!(a, PortSort) {
                        review.toggle_sort();
                    } else {
                        review.clear();
                    }
                }
                return Ok(());
            }
            PortPage(delta) => {
                if let Some(review) = &mut self.port_review {
                    review.step(delta);
                }
                return Ok(());
            }
            PublishPort => {
                if let Some(review) = &self.port_review {
                    let output = review.publish()?;
                    self.port_review = None;
                    self.message = format!(
                        "Copied resource to {}. Collection IDs preserved.",
                        output.display()
                    );
                    self.tools.record_output(output);
                }
                return Ok(());
            }
            ChangePage(step) => {
                if let Some(viewer) = &mut self.changes {
                    viewer.step(step);
                }
                return Ok(());
            }
            ExportChanges => {
                if let Some(viewer) = &self.changes
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .set_file_name("changes.json")
                        .save_file()
                {
                    viewer.save(&path)?;
                    self.message = "All changes exported.".into();
                }
                return Ok(());
            }
            SaveLook | OpenLook | RemoveLookGap | RenameLook | DeleteLook => {
                return self.project_look(a);
            }
            RepackUv | RepackUvOptimized => {
                return self.repack_uv_copy(matches!(a, RepackUvOptimized));
            }
            Fit(fa) => {
                return self.fit_action(fa);
            }
            SaveAs | SnapshotProject => {
                let open = matches!(a, SaveAs);
                let name = if open {
                    let stem = self
                        .path
                        .as_deref()
                        .and_then(Path::file_stem)
                        .unwrap_or_default()
                        .to_string_lossy();
                    format!("{stem}_copy.vcloth")
                } else {
                    "snapshot.vcloth".to_owned()
                };
                let title = if open {
                    "Save as and open in a new tab"
                } else {
                    "Save a snapshot"
                };
                if let Some(dest) = dialog().set_title(title).set_file_name(name).save_file() {
                    self.save_copy(dest, open)?;
                }
                return Ok(());
            }
            Save => {
                let (stamp, paths) = self.autosave.save_edits(
                    self.path.as_ref().unwrap(),
                    &self.p,
                    &self.stamp,
                    &self.generated_variations,
                    self.dirty,
                )?;
                self.stamp = stamp;
                self.p.rebind(&paths);
                self.tools.rebind(&paths);
                self.wardrobe.rebind(&paths);
                // Numeric queries include the model path. Managed saves can
                // relocate it without changing the editing revision.
                if !paths.is_empty()
                    && let Some(query) = &mut self.query
                {
                    query.cache = None;
                    query.searchable = None;
                }
                project::history::rebind(
                    self.undo
                        .iter_mut()
                        .chain(&mut self.redo)
                        .filter_map(HistoryEntry::snapshot_mut),
                    &paths,
                );
                self.dirty = false;
                self.pending_draft = false;
                self.message = "Project saved.".into();
                self.persist_history();
                self.save_workspace();
                return Ok(());
            }
            ReviewSearch(_) | ReviewCursor(_) | ToggleModel(_) | SelectModels(_)
            | ArtworkPage(_) | ToggleArtwork(_) | SelectArtwork(_) => {
                if let Some(review) = &mut self.review {
                    review.choose_rows(a);
                }
                return Ok(());
            }
            ChooseMatches(skip) => return self.choose_matches(skip),
            CommitReview => return self.commit_review(false),
            MergeReview => return self.commit_review(true),
            CancelReview => {
                self.review = None;
                self.message = "Import cancelled.".into();
                return Ok(());
            }
            Import | ReviewImport => {
                if let Some(prepared) = self.scanned_import.take() {
                    return self.accept_import(*prepared);
                }
                let mut dialog = rfd::FileDialog::new();
                if matches!(a, ReviewImport) {
                    dialog = dialog.set_title("Review a clothing folder");
                }
                let Some(dir) = dialog.pick_folder() else {
                    return Ok(());
                };
                if project::paired_roots(&dir)?.is_some() {
                    return self.resource_setup(dir);
                }
                if matches!(a, ReviewImport) {
                    return self.review_import(&[dir], true);
                }
                return self.import_clothing(&[dir]);
            }
            Gender(female) => {
                if self.p.female != female {
                    self.edit();
                    self.p.female = female;
                }
                return Ok(());
            }
            Mode => {
                self.edit();
                self.p.addon = !self.p.addon;
                self.build_target = self.selected_build_target();
                return Ok(());
            }
            Undo | Redo => {
                let (from, to) = if matches!(a, Undo) {
                    (&mut self.undo, &mut self.redo)
                } else {
                    (&mut self.redo, &mut self.undo)
                };
                if from.is_empty() {
                    self.message = if matches!(a, Undo) {
                        "Nothing to undo."
                    } else {
                        "Nothing to redo."
                    }
                    .into();
                    return Ok(());
                }
                // A failed disk edit stays on its original stack for retry.
                if let Some(entry) = from.last_mut()
                    && entry.snapshot().is_none()
                {
                    let path = self
                        .path
                        .as_deref()
                        .ok_or_else(|| anyhow::anyhow!("Open a project first"))?;
                    let name = match entry {
                        HistoryEntry::Look(change) => {
                            change.exchange(path)?;
                            change.name()
                        }
                        HistoryEntry::Rename(change) => {
                            change.exchange(path)?;
                            change.name()
                        }
                        HistoryEntry::Project(_) => unreachable!(),
                    };
                    self.message = format!(
                        "{} · {name}",
                        if matches!(a, Undo) {
                            "Undid look edit"
                        } else {
                            "Redid look edit"
                        }
                    );
                    to.push(from.pop().unwrap());
                    if self.history_panel.is_some() {
                        self.history_panel = Some(self.operation_history());
                    }
                    return Ok(());
                }
                if let Some(HistoryEntry::Project(p)) = from.pop() {
                    self.tools.reset_selection();
                    if p.metadata.zone_meshes != self.p.zone_meshes {
                        self.tools.tattoo_open = false;
                        self.tools.tattoo_group = None;
                    }
                    self.wardrobe.rebind_rows(p.wardrobe_rows(&self.p));
                    to.push(HistoryEntry::Project(Box::new(p.exchange(&mut self.p))));
                    self.message = if matches!(a, Undo) {
                        "Undid project edit. Ctrl+Y to redo."
                    } else {
                        "Redid project edit. Ctrl+Z to undo."
                    }
                    .into();
                    if self.p.disable_draft_autosave {
                        self.autosave.cancel_pending();
                        self.message.push_str(" Draft autosave is off.");
                    }
                    self.dirty = true;
                    self.pending_draft = true;
                    self.draft_revision = self.draft_revision.wrapping_add(1);
                    if self.history_panel.is_some() {
                        self.history_panel = Some(self.operation_history());
                    }
                }
            }
            ReviewMarks if self.tools.marked_rows.is_none() => {
                self.review_marks();
                self.load();
                return Ok(());
            }
            FilterGender(value) | FilterKind(value) => {
                self.exit_duplicate_review();
                self.tools.marked_rows = None;
                self.query
                    .get_or_insert_with(LibraryQuery::default)
                    .toggle(matches!(a, FilterGender(_)), value);
                return Ok(());
            }
            ClearSearch | ReviewMarks => {
                // Compare marked is itself a filter. Restore the previous
                // browser before releasing the temporary duplicate marks.
                if self.wardrobe.mode == wardrobe::Mode::Compare {
                    self.change_browser(wardrobe::Change::CloseComparison);
                }
                self.exit_duplicate_review();
                self.wardrobe.reset();
                self.tools.marked_rows = None;
                self.search_input.clear();
                self.query = None;
                self.issues_only = false;
                self.slot_picker_open = false;
                return Ok(());
            }
            Search => {
                if n == 0 {
                    self.message = "Import clothing to search the library.".into();
                    return Ok(());
                }
                self.expanded = false;
                self.library_collapsed = false;
                self.exit_duplicate_review();
                self.slot_picker_open = false;
                self.tools.marked_rows = None;
                self.query.get_or_insert_with(LibraryQuery::default).editing = true;
                return Ok(());
            }
            FilterSlot(slot) => {
                self.exit_duplicate_review();
                self.slot_picker_open = false;
                self.tools.marked_rows = None;
                let q = self.query.get_or_insert_with(LibraryQuery::default);
                q.slot = if q.slot == slot { None } else { slot };
                if let (Some(slot), Some(props)) = (q.slot, q.props)
                    && slot.starts_with("p_") != props
                {
                    q.props = None;
                }
                q.cache = None;
                return Ok(());
            }
            ToggleIssuesOnly => {
                self.issues_only = !self.issues_only;
                return Ok(());
            }
            ToggleSlotPicker => {
                self.slot_picker_open = !self.slot_picker_open;
                if self.slot_picker_open {
                    let current = self.query.as_ref().and_then(|q| q.slot);
                    self.slot_cursor = category_options().position(|slot| slot == current).unwrap_or(0);
                }
                return Ok(());
            }
            ToggleRowCheck(idx) | SelectRowRange(idx) => {
                if idx < self.p.items.len() {
                    if matches!(a, ToggleRowCheck(_)) {
                        self.tools.toggle_mark(idx);
                    } else {
                        self.mark_range(idx);
                    }
                    self.tools.last_clicked_row = Some(idx);
                    // Comparison filters by the pair, independently of ticks.
                    if self.tools.marked_rows.is_some() && !self.tools.reviewing_duplicates() {
                        self.review_marks();
                        if self.index != previous_index {
                            self.load_preview(true);
                            return Ok(());
                        }
                    }
                    self.tools
                        .sync_switches(&self.p.items, self.index, self.draft_revision);
                    self.preview_dirty = true;
                }
                return Ok(());
            }
            OpenBuildWizard => {
                self.settings_modal = false;
                self.context_menu = None;
                self.modal_cursor = None;
                self.build_target = self.selected_build_target();
                self.build_wizard = true;
                return Ok(());
            }
            SelectBuildTarget(target) => {
                self.modal_cursor = None;
                self.build_target = target;
                return Ok(());
            }
            OpenSettings | SettingsSection(_) => {
                self.build_wizard = false;
                self.context_menu = None;
                self.modal_cursor = None;
                self.settings_section = match a {
                    SettingsSection(i) => i,
                    _ => 0,
                };
                self.settings_modal = !self.settings_modal;
                return Ok(());
            }
            CloseModals => {
                self.history_panel = None;
                self.local_copies = None;
                self.versions = None;
                self.build_wizard = false;
                self.settings_modal = false;
                self.context_menu = None;
                return Ok(());
            }
            CloseContextMenu => {
                self.context_menu = None;
                return Ok(());
            }
            ToggleAdvanced(which) => {
                match which {
                    0 => self.advanced_item = !self.advanced_item,
                    1 => self.advanced_texture = !self.advanced_texture,
                    _ => self.advanced_outfit = !self.advanced_outfit,
                }
                return Ok(());
            }
            ResizeSidebar { library, widths } => {
                [self.library_width, self.inspector_width] = widths;
                let (panel, size) = if library {
                    ("Library", self.library_width)
                } else {
                    ("Inspector", self.inspector_width)
                };
                self.message = format!("{panel} width {size:.0} pixels.");
                self.save_workspace();
                return Ok(());
            }
            ToggleSidebar(left) => {
                if left {
                    self.library_collapsed = !self.library_collapsed;
                } else {
                    self.inspector_collapsed = !self.inspector_collapsed;
                }
                return Ok(());
            }
            ToggleToolsMenu => {
                self.tools_menu_open = !self.tools_menu_open;
                return Ok(());
            }
            ToggleFolderView => {
                self.tools.library_layout = None;
                self.group_by_category = !self.group_by_category;
                return Ok(());
            }
            ToggleCategoryCollapse(slot) => {
                self.tools.library_layout = None;
                let key = slot.to_owned();
                if !self.collapsed_categories.insert(key.clone()) {
                    self.collapsed_categories.remove(&key);
                }
                return Ok(());
            }
            ToggleSubfolderCollapse(idx) => {
                self.tools.library_layout = None;
                if let Some(key) = self.subfolder_keys.get(idx).cloned()
                    && !self.collapsed_subfolders.insert(key.clone())
                {
                    self.collapsed_subfolders.remove(&key);
                }
                return Ok(());
            }
            StartSubfolder(slot) => {
                self.subfolder_draft = Some((slot, ui::TextInput::default().with_max_len(48)));
                self.message = format!(
                    "Type a subfolder name for {} and press Enter (Esc to cancel).",
                    slot_name(slot)
                );
                return Ok(());
            }
            OpenLookNamed(idx) => {
                use anyhow::Context as _;
                let project_path = self.path.as_deref().context("Open a project first.")?;
                let names = outfit::library::names(project_path)?;
                let name = names
                    .get(idx)
                    .context("This saved outfit is no longer available.")?;
                let path = outfit::library::path(project_path, name)?;
                let missing = self
                    .open_available_outfit(&path)
                    .with_context(|| format!("Could not open saved outfit '{name}'"))?;
                self.message = if missing.is_empty() {
                    format!("Wore saved outfit '{name}'.")
                } else {
                    format!("Wore '{name}' · {} missing item(s).", missing.len())
                };
                return Ok(());
            }
            CopyEnsure | RunBuildWizard | RevealAsset(..) => return Ok(()),
            Recover(_) | RestoreSnapshot | RestoreVersion(_) => {
                let chosen = if let RestoreVersion(index) = a {
                    Some(self.take_version(index)?.0)
                } else {
                    None
                };
                use anyhow::Context as _;
                let project_path = self.path.as_ref().context("Open a project first")?;
                let backup = matches!(a, Recover(_) | RestoreVersion(_));
                let old = if let Some(p) = chosen {
                    p
                } else if let Recover(depth) = a {
                    project::backups::restore(project_path, depth)?
                } else {
                    let Some(source) = dialog()
                        .set_title("Choose a snapshot to restore")
                        .set_directory(project_path.parent().unwrap_or(Path::new(".")))
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    let old = project::open(&source).context("Could not open this snapshot.")?;
                    progress::checkpoint()?;
                    let title = source.file_name().unwrap_or_default().to_string_lossy();
                    let message = format!(
                        "Load {title} into the current tab?\n{} garments · {} tattoos\n\nCtrl+Z reverses this change. Save to replace the current project.",
                        old.items.len(),
                        old.tattoos.len()
                    );
                    if rfd::MessageDialog::new()
                        .set_title("Restore snapshot?")
                        .set_description(message)
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        != rfd::MessageDialogResult::Yes
                    {
                        return Ok(());
                    }
                    old
                };
                progress::checkpoint()?;
                let profiles = publish::recent(project_path).unwrap_or_default();
                progress::checkpoint()?;
                self.edit();
                self.p = old;
                self.tools.reset_for_reload();
                self.tools.profiles = profiles;
                self.thumbnail_epoch = std::time::Instant::now();
                self.index = 0;
                self.texture = self.tools.preview_variation(&self.p.items, self.index);
                self.query = None;
                self.item_section = None;
                self.expanded = false;
                self.load_project_camera();
                self.message = if matches!(a, Recover(0)) {
                    "Loaded draft. Undo to return or save to keep it."
                } else if backup {
                    "Loaded backup. Undo to return or save to keep it."
                } else {
                    "Snapshot restored. Undo to return or save to keep it."
                }
                .into();
            }
            _ if n == 0
                && !(matches!(a, Build)
                    && (!self.p.tattoos.is_empty() || !self.p.makeup.is_empty())) =>
            {
                return Ok(());
            }
            Build => {
                let _snapshot = crate::snapshot::begin();
                let name = publish::project_resource_name(
                    self.path.as_deref(),
                    &self.p,
                    self.tools.inspector,
                )?;
                let (_scratch, build, checked) = self.tools.check_fivem_export(&self.p)?;
                let Some(dir) = rfd::FileDialog::new()
                    .set_title(format!("Choose a parent folder for the new resource '{name}'"))
                    .pick_folder()
                else {
                    return Ok(());
                };
                let target = publish::new_target(&dir, name)?;
                let Some(enhanced) = self.tools.enhanced_for_build() else {
                    return Ok(());
                };
                if !self.confirm_build(
                    &build,
                    checked,
                    &target,
                    "Build resource",
                    self.tools.inspector,
                    enhanced.as_deref(),
                )? {
                    return Ok(());
                }
                let profile = publish::build(&dir, name, &build, self.tools.inspector, enhanced)?;
                self.record_build(profile);
                return Ok(());
            }
            Select(_) | Next | Prev => {
                self.index = if let Select(i) = a {
                    i
                } else if let Some(i) = self.library_step(Some(self.index), matches!(a, Next)) {
                    i
                } else {
                    return Ok(());
                };
                if let Some(item) = self.p.items.get(self.index) {
                    self.wardrobe.visit(item);
                }
            }
            CopyShop(marked) => {
                anyhow::ensure!(self.p.addon, "Select an add-on project.");
                let edit = pack::shop::ShopEdit::read(&self.p.items[self.index], self.texture)?;
                let rows = if marked {
                    self.tools.selected.clone()
                } else {
                    [self.index].into()
                };
                anyhow::ensure!(!rows.is_empty(), "Mark garments first.");
                let mut changes = Vec::new();
                let mut count = 0;
                for idx in rows {
                    progress::checkpoint()?;
                    let mut item = self
                        .p
                        .items
                        .get(idx)
                        .ok_or_else(|| anyhow::anyhow!("Invalid garment selection"))?
                        .clone();
                    let changed = edit.apply(&mut item)?;
                    if changed > 0 {
                        count += changed;
                        changes.push((idx, item));
                    }
                }
                if count == 0 {
                    self.message = "No shop changes needed.".into();
                    return Ok(());
                }
                if rfd::MessageDialog::new().set_title("Copy shop settings?").set_description(format!("Replace store, price and restrictions for {count} textures on {} garments? Reserved slots stay unchanged.",changes.len())).set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{return Ok(());}
                progress::begin_commit()?;
                self.edit();
                for (idx, item) in changes {
                    self.p.items[idx] = item;
                }
                self.message = format!("Updated {count} shop entries. Ctrl+Z to undo.");
                return Ok(());
            }
            ResolveIds => {
                anyhow::ensure!(self.p.addon, "Select an add-on project");
                let plan = pack::impact::resolve_ids(&self.p.items, self.index)?;
                let current = &self.p.items[self.index];
                let preview = plan
                    .changes
                    .iter()
                    .take(6)
                    .map(|(row, old, new)| format!("Row {} · {old:03} → {new:03}", row + 1))
                    .collect::<Vec<_>>()
                    .join("\n");
                let message = format!(
                    "{} {} · {} duplicate IDs · {} rows move.\nKeep the first occurrence and give duplicates the nearest free IDs. Sort this category by source ID. Export order may change.\n{preview}\n{} gaps remain. Use Fill missing IDs separately.",
                    current.gender,
                    current.slot,
                    plan.changes.len(),
                    plan.moved,
                    plan.gaps
                );
                if rfd::MessageDialog::new()
                    .set_title("Resolve source IDs?")
                    .set_description(message)
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    != rfd::MessageDialogResult::Yes
                {
                    return Ok(());
                }
                progress::begin_commit()?;
                self.edit();
                self.p.items = plan.items;
                self.index = plan.selected;
                self.tools.reset_selection();
                self.query = None;
                self.load();
                self.message = format!(
                    "Resolved {} duplicates. {} gaps remain.",
                    plan.changes.len(),
                    plan.gaps
                );
                return Ok(());
            }
            RepairIds => {
                anyhow::ensure!(self.p.addon, "Gap repair requires an add-on project.");
                let plan = pack::impact::gap_plan(&self.p.items, self.index)?;
                let count = plan.len();
                let current = &self.p.items[self.index];
                if rfd::MessageDialog::new().set_title("Fill missing drawable IDs?").set_description(format!("Insert {count} invisible copies for {} {} in collection {}?\nReserved IDs: {}\nEach copy retains the template model. Existing source IDs stay unchanged.",current.gender,current.slot,if current.collection.is_empty() {"default"} else {&current.collection},plan.slot_summary())).set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{return Ok(());}
                let tmp = tempfile::tempdir()?;
                let (items, selected) = plan.apply(&self.p.items, tmp.path())?;
                progress::begin_commit()?;
                self.edit();
                self.generated_variations.push(tmp);
                self.p.items = items;
                self.index = selected;
                self.tools.reset_selection();
                self.query = None;
                self.load();
                self.message = format!("Reserved {count} missing drawable IDs.");
                return Ok(());
            }
            ReserveMarked => {
                let count = self.tools.selected.len();
                anyhow::ensure!(count > 0, "Mark garments first.");
                if rfd::MessageDialog::new().set_title("Reserve marked IDs?").set_description(format!("Clear {count} marked garments, their textures and switches? Blank copies keep their IDs and retain template data. Source files stay unchanged.")).set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{return Ok(());}
                let tmp = tempfile::tempdir()?;
                let mut items = self.p.items.clone();
                let changed = bulk::clear_drawables(&mut items, &self.tools.selected, tmp.path())?;
                if changed > 0 {
                    progress::begin_commit()?;
                    self.edit();
                    self.generated_variations.push(tmp);
                    self.p.items = items;
                    self.texture = 0;
                    self.tools.reset_selection();
                    self.query = None;
                    self.load();
                }
                self.message = format!("Reserved {changed} drawable IDs.");
                return Ok(());
            }
            ReserveGarment(append) => {
                let current = &self.p.items[self.index];
                let index = if append {
                    bulk::duplicate(&self.p.items, self.index)?.index
                } else {
                    current.index
                };
                let tmp = tempfile::tempdir()?;
                let blank = current.reservation(tmp.path(), index)?;
                let change = if append {
                    "Append a blank drawable?"
                } else {
                    "Clear this garment, its textures and switches while keeping its drawable ID?"
                };
                if rfd::MessageDialog::new().set_title("Reserve drawable ID?").set_description(format!("{change}\n\nThe exported copy retains template data with invisible triangles. Source files stay unchanged.")).set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{return Ok(());}
                let mut items = self.p.items.clone();
                let target = if append {
                    items.len()
                } else {
                    pack::remove_conditional_item(&mut items, self.index)?;
                    self.index
                };
                items.insert(target, blank);
                self.edit();
                self.generated_variations.push(tmp);
                self.p.items = items;
                self.index = target;
                self.texture = 0;
                self.tools.reset_selection();
                self.query = None;
                self.load();
                self.message = "Reserved drawable. Choose Replace model to fill it.".into();
                return Ok(());
            }
            Duplicate => {
                let copy = bulk::duplicate(&self.p.items, self.index)?;
                let linked = copy.tags.len() != self.p.items[self.index].tags.len();
                self.edit();
                self.index = self.p.items.len();
                self.p.items.push(copy);
                self.tools.reset_selection();
                self.query = None;
                self.tools.page = 0;
                self.expanded = false;
                self.load();
                self.message = if linked {
                    "Copy selected. Clothing switches stayed on the original."
                } else {
                    "Copy selected. Ctrl+Z to undo."
                }
                .into();
                return Ok(());
            }
            Remove => {
                let impact = pack::impact::removal(&self.p.items, self.p.addon, self.index)?;
                if rfd::MessageDialog::new().set_title("Remove garment?").set_description(format!("{}\n\n{impact}\n\nSource files will be kept. Ctrl+Z restores this garment.",filename(&self.p.items[self.index].model))).set_buttons(rfd::MessageButtons::OkCancel).show()!=rfd::MessageDialogResult::Ok{return Ok(());}
                let mut items = self.p.items.clone();
                pack::remove_conditional_item(&mut items, self.index)?;
                self.edit();
                self.p.items = items;
                self.tools.reset_selection();
            }
            RestrictionsPrompt | StorePrompt | PricePrompt => {
                anyhow::ensure!(
                    self.p.addon
                        && self
                            .p
                            .items
                            .get(self.index)
                            .is_some_and(|i| self.texture < i.textures.len()),
                    "Select an add-on texture first."
                );
                let prompt = match a {
                    RestrictionsPrompt => {
                        self.p.items[self.index].restrictions(self.texture)?;
                        "Tags > "
                    }
                    StorePrompt => "Store > ",
                    _ => "Price  $ ",
                };
                self.palette = Some(shortcuts::Palette::prompt(prompt));
                return Ok(());
            }
            ToggleRestriction(_) | ClearRestrictions => {
                let mut item = self.p.items[self.index].clone();
                let mut tags = item.restrictions(self.texture)?;
                if let ToggleRestriction(tag) = a {
                    if let Some(pos) = tags.iter().position(|s| s.eq_ignore_ascii_case(tag)) {
                        tags.remove(pos);
                    } else {
                        tags.push(tag.into());
                    }
                } else {
                    tags.clear();
                }
                item.set_restrictions(self.texture, &tags)?;
                self.edit();
                self.p.items[self.index] = item;
                self.message = format!(
                    "Variation {} · {} restrictions",
                    self.texture + 1,
                    tags.len()
                );
                return Ok(());
            }
            SetStore(n) => {
                anyhow::ensure!(self.p.addon, "Stores require add-on mode");
                let (label, key) = pack::shop::STORES[n];
                let mut item = self.p.items[self.index].clone();
                item.set_store(self.texture, key)?;
                self.edit();
                self.p.items[self.index] = item;
                self.message = format!("Variation {} · Store {label}", self.texture + 1);
                return Ok(());
            }
            SetPrice(price) => {
                anyhow::ensure!(self.p.addon, "Shop prices require add-on mode");
                let mut item = self.p.items[self.index].clone();
                item.set_shop_price(self.texture, price)?;
                self.edit();
                self.p.items[self.index] = item;
                self.message = format!("Variation {} · Shop price ${price}", self.texture + 1);
                return Ok(());
            }
            BlockPrompt => {
                self.palette = Some(shortcuts::Palette::prompt("Start at "));
                return Ok(());
            }
            MoveBlock(start) => {
                let order = bulk::block_order(n, &self.tools.selected, start)?;
                if order.iter().enumerate().all(|(i, &j)| i == j) {
                    return Ok(());
                }
                self.edit();
                self.tools
                    .remap_rows(|i| order.get(i).copied().unwrap_or(i));
                bulk::apply_order(&mut self.p.items, order);
                self.index = start;
            }
            MovePrompt => {
                self.palette = Some(shortcuts::Palette::prompt("Position "));
                return Ok(());
            }
            Earlier | Later | MoveGarment(..) => {
                let (from, to) = match a {
                    MoveGarment(from, to) => (from, to),
                    Earlier => (self.index, self.index.saturating_sub(1)),
                    _ => (self.index, (self.index + 1).min(n - 1)),
                };
                if from >= n || to >= n || from == to {
                    return Ok(());
                }
                self.edit();
                if from < to {
                    self.p.items[from..=to].rotate_left(1);
                } else {
                    self.p.items[to..=from].rotate_right(1);
                }
                self.tools.moved_garment(from, to);
                self.index = to;
            }
            Flip => {
                let (items, _) = bulk::edit(
                    &self.p.items,
                    &std::collections::BTreeSet::from([self.index]),
                    bulk::Operation::Flip,
                    "",
                )?;
                self.edit();
                self.p.items = items;
            }
            Renumber => {
                self.edit();
                bulk::renumber(&mut self.p.items);
            }
            ChangeAsset(asset) => {
                use pack::Asset::{
                    AddAlternate, AddTexture, Alternate, Model, Physics, Texture as Variation,
                };
                if matches!(asset, AddTexture) {
                    let Some(paths) = import_scan::choose_textures() else {
                        return Ok(());
                    };
                    return self.attach_textures(&paths);
                }
                let (title, ext) = match asset {
                    Model => ("Replace base drawable", "ydd"),
                    Alternate(_) => ("Replace alternate drawable", "ydd"),
                    AddAlternate => ("Add alternate drawable", "ydd"),
                    Variation(_) => ("Replace texture in its current slot", "ytd"),
                    AddTexture => ("Attach a texture variation", "ytd"),
                    Physics => ("Attach or replace physics", "yld"),
                };
                let dialog = rfd::FileDialog::new().set_title(title);
                let dialog = if matches!(asset, Variation(_)) {
                    dialog.add_filter(
                        "YTD or matching image",
                        &["ytd", "png", "jpg", "jpeg", "dds"],
                    )
                } else {
                    dialog.add_filter(title, &[ext])
                };
                if let Some(path) = dialog.pick_file() {
                    self.change_asset(asset, &path)?;
                }
                return Ok(());
            }
            ClearPhysics => {
                if self.p.items[self.index].physics.is_some() {
                    self.edit();
                    self.p.items[self.index].physics = None;
                    self.message = "Physics detached. Source file kept.".into();
                }
                return Ok(());
            }
            ReserveTexture(append) => {
                let mut item = self.p.items[self.index].clone();
                let tmp = tempfile::tempdir()?;
                let idx = item.reserve_texture(self.texture, append, tmp.path(), self.p.addon)?;
                progress::begin_commit()?;
                self.edit();
                self.generated_variations.push(tmp);
                self.p.items[self.index] = item;
                self.texture = idx;
                self.load();
                self.message = format!(
                    "Reserved variation {}. Use Replace YTD to fill it.",
                    idx + 1
                );
                return Ok(());
            }
            MoveTexture(from, to) => {
                if to == from {
                    return Ok(());
                }
                let prev_tex = self.p.items[self.index].textures.get(self.texture).cloned();
                let mut item = self.p.items[self.index].clone();
                item.move_texture(from, to)?;
                self.edit();
                let next_tex = item.textures.get(to).cloned();
                self.p.items[self.index] = item;
                self.texture = to;
                if prev_tex != next_tex {
                    self.load_preview(false);
                }
                self.message = format!(
                    "Texture moved to variation {}. Existing outfits may need updating.",
                    to + 1
                );
                return Ok(());
            }
            Detach => {
                if !self.p.items[self.index].textures.is_empty() {
                    self.edit();
                    self.p.items[self.index].remove_texture(self.texture)?;
                }
            }
            Texture | PreviousTexture | PickTexture(_) => {
                let count = self.p.items[self.index].textures.len();
                if count == 0 {
                    return Ok(());
                }
                let target = match a {
                    PickTexture(index) => index,
                    PreviousTexture => self.texture.checked_sub(1).unwrap_or(count - 1),
                    _ => (self.texture + 1) % count,
                };
                anyhow::ensure!(target < count, "This variation is no longer available.");
                if target == self.texture {
                    return Ok(());
                }
                self.texture = target;
                self.load_preview(defer_camera);
                return Ok(());
            }
            ToggleSection(section) => {
                self.expanded = false;
                self.tools.page = if section == ItemSection::Texture {
                    3
                } else {
                    0
                };
                self.inspector_collapsed = false;
                self.tools.folded.remove("Variations");
                self.tools.categories = false;
                self.item_section = (self.item_section != Some(section)).then_some(section);
                return Ok(());
            }
            Expand => {
                self.expanded = !self.expanded;
                return Ok(());
            }
            Transparency => {
                self.transparent = !self.transparent;
                self.message = if self.transparent {
                    "Transparent PNG background"
                } else {
                    "Opaque PNG background"
                }
                .into();
                return Ok(());
            }
            Resolution => {
                self.uhd = !self.uhd;
                self.message = if self.uhd {
                    "PNG size 3840 × 2160"
                } else {
                    "PNG size 1600 × 1600"
                }
                .into();
                return Ok(());
            }
            CameraSlot(slot) => {
                anyhow::ensure!(slot <= self.p.detail_views.len(), "Unknown camera view");
                self.camera_slot = slot;
                if self.selected_camera().is_some() {
                    return self.run(RecallCamera);
                }
                self.message = format!(
                    "View {} is empty. Position the model and choose Save camera.",
                    slot + 1
                );
                return Ok(());
            }
            SaveCamera => {
                let camera = project::SavedCamera {
                    garment_focus: self.tools.garment_focus,
                    angles_zoom: self.camera,
                    pan: self.pan,
                };
                camera.validate()?;
                if self.selected_camera() != Some(camera) {
                    self.edit_preserving_review();
                    if self.camera_slot == 0 {
                        self.p.camera = Some(camera);
                    } else {
                        self.p.detail_views[self.camera_slot - 1] = Some(camera);
                    }
                }
                self.message = format!(
                    "View {} stored. Save the project to keep it.",
                    self.camera_slot + 1
                );
                return Ok(());
            }
            RecallCamera => {
                let saved = self
                    .selected_camera()
                    .ok_or_else(|| anyhow::anyhow!("Save a camera viewpoint first."))?;
                self.camera = saved.angles_zoom;
                self.pan = saved.pan;
                self.tools.garment_focus = saved.garment_focus;
                self.apply_camera_focus();
                self.queue_preview();
                return Ok(());
            }
            Snapshot | ComparisonPng | FourViews | TurntableGif => {
                anyhow::bail!("Image export needs the desktop window.")
            }
            PinFloor => {
                if self.pinned_floor.is_some() {
                    self.pinned_floor = None;
                } else {
                    let z = self
                        .view
                        .as_ref()
                        .filter(|v| v.has_geometry())
                        .and_then(|v| v.fitting_base())
                        .ok_or_else(|| anyhow::anyhow!("Select a 3D garment first."))?;
                    self.pinned_floor = Some(z);
                    self.floor = true;
                }
                self.queue_preview();
                return Ok(());
            }
            Floor => {
                anyhow::ensure!(
                    self.view.as_ref().is_some_and(|v| v.has_geometry()),
                    "Select a 3D garment first."
                );
                self.floor = !self.floor;
                if !self.floor {
                    self.pinned_floor = None;
                    self.clearance_mm = None;
                }
                self.queue_preview();
                return Ok(());
            }
            Turntable => {
                if self.turntable.take().is_none() {
                    anyhow::ensure!(
                        self.view.as_ref().is_some_and(|v| v.has_geometry()),
                        "Select a 3D garment first."
                    );
                    self.turntable = Some((std::time::Instant::now(), self.camera[0]));
                }
                return Ok(());
            }
            Refresh => {
                self.cached_asset_sizes = None;
                self.tools.layer_cache.invalidate();
                self.thumbnail_epoch = std::time::Instant::now();
                self.load_preview(defer_camera);
                return Ok(());
            }
            _ => {
                let change_detail = self.zoom_changes_detail(a);
                match a {
                    ViewAngle(quarter) => {
                        self.camera[0] = f32::from(quarter) * std::f32::consts::FRAC_PI_2;
                        self.camera[1] = 0.;
                    }
                    Left => self.camera[0] -= 0.3,
                    Right => self.camera[0] += 0.3,
                    Up => self.camera[1] = (self.camera[1] + 0.2).clamp(-1.57, 1.57),
                    Down => self.camera[1] = (self.camera[1] - 0.2).clamp(-1.57, 1.57),
                    ZoomIn => self.camera[2] *= 1.2,
                    ZoomOut => self.camera[2] /= 1.2,
                    WheelZoom(target) => self.camera[2] = target,
                    FitView => {
                        self.camera[2] = 1.;
                        self.pan = [0.; 2];
                    }
                    Reset => {
                        self.camera = [0., 0., 1.];
                        self.pan = [0., 0.];
                    }
                    _ => unreachable!(),
                };
                self.camera[2] = self.camera[2].clamp(0.1, 8.);
                if change_detail && let Some(item) = self.p.items.get(self.index) {
                    let texture = item.textures.get(self.texture).map(Path::new);
                    match self.scene(item, texture) {
                        Ok(view) => {
                            self.view = Some(view.into());
                            self.diagnostic.clear();
                        }
                        Err(err) => self.diagnostic = format!("Kept prior detail level. {err:#}"),
                    }
                }
                if matches!(a, FitView | Reset) {
                    self.tools.garment_focus = matches!(a, FitView);
                    self.apply_camera_focus();
                }
                // GPUI coalesces button and keyboard input with pending drags.
                // Worker jobs and the first frame still need a completed image.
                if defer_camera && self.quick.is_none() {
                    self.camera_dirty = true;
                } else {
                    self.draw();
                }
                return Ok(());
            }
        }
        let selecting = defer_camera && matches!(a, Select(_) | Next | Prev);
        // Wrapping a one-row filter must preserve the current variation and decode.
        // Allow another click to retry a failed load.
        if selecting
            && self.index == previous_index
            && (self.pending_selection.is_some() || self.view.is_some())
        {
            return Ok(());
        }
        self.texture = self.tools.preview_variation(&self.p.items, self.index);
        self.load_preview(selecting);
        Ok(())
    }
    fn export_image(&mut self, action: Action, cx: &mut Context<Self>) {
        let sheet = matches!(action, Action::FourViews);
        let gif = matches!(action, Action::TurntableGif);
        if cx.try_global::<ImageExport>().is_some() {
            self.message = "An image export is already open.".into();
            cx.notify();
            return;
        }
        let Some(scene) = self
            .view
            .as_ref()
            .filter(|v| !(sheet || gif) || v.has_geometry())
        else {
            self.message = "Load a 3D garment first.".into();
            cx.notify();
            return;
        };
        let comparison = if matches!(action, Action::ComparisonPng) {
            match self.comparison_png() {
                Ok(capture) => Some(capture),
                Err(error) => {
                    self.message = error.to_string();
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let view = Arc::clone(&scene.0);
        let mut renderer = self.renderer.clone();
        let (angles, pan, transparent) = (self.camera, self.pan, self.transparent);
        let size = if self.uhd { [3840, 2160] } else { [1600, 1600] };
        let cancel = gif.then(progress::Cancellation::default);
        let status = progress::Progress::default();
        cx.set_global(ImageExport {
            close_prompt: None,
            cancel: cancel.clone(),
            status: status.clone(),
        });
        if gif {
            let observer = Arc::downgrade(&status);
            cx.spawn(async move |this, cx| {
                let mut last = String::new();
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(150))
                        .await;
                    let Some(value) = observer.upgrade() else {
                        break;
                    };
                    let current = value.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if current != last {
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                        last = current;
                    }
                }
            })
            .detach();
        }
        self.message = "Exporting image… You can keep editing.".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            // The GPUI pool may already have an incompatible COM apartment.
            std::thread::Builder::new()
                .name("image-export".into())
                .stack_size(16 * 1024 * 1024)
                .spawn(move || {
                    progress::attach(status);
                    if let Some(handle) = cancel {
                        let Some(path) = rfd::FileDialog::new()
                            .add_filter("Animated GIF", &["gif"])
                            .set_file_name("turntable.gif")
                            .save_file()
                        else {
                            return Ok(None);
                        };
                        handle.attach();
                        renderer.turntable_gif(
                            &view,
                            preview::ViewportCamera::new(angles, pan),
                            transparent,
                            &path,
                        )?;
                        return Ok(Some(path));
                    }
                    let Some(path) = rfd::FileDialog::new()
                        .add_filter("PNG", &["png"])
                        .set_file_name(if comparison.is_some() {
                            "comparison.png"
                        } else if sheet {
                            "four-views.png"
                        } else {
                            "preview.png"
                        })
                        .save_file()
                    else {
                        return Ok(None);
                    };
                    if let Some(capture) = comparison {
                        capture.save(&path)?;
                        return Ok(Some(path));
                    }
                    let pixels = if sheet {
                        renderer.four_views(&view, angles, pan, size, transparent)
                    } else {
                        renderer.render_target(
                            &view,
                            preview::ViewportCamera::new(angles, pan),
                            size,
                            transparent,
                        )
                    };
                    preview::Preview::write_png(
                        &path,
                        size.map(|n| n as u32),
                        pixels,
                        transparent,
                        renderer.backdrop,
                    )?;
                    Ok::<_, anyhow::Error>(Some(path))
                })?
                .join()
                .map_err(|_| anyhow::anyhow!("Image export stopped unexpectedly."))?
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let job = cx.remove_global::<ImageExport>();
                let completed =
                    result.is_ok() || job.cancel.as_ref().is_some_and(|c| c.is_cancelled());
                s.message = match result {
                    Ok(Some(path)) => format!("Saved {}", path.display()),
                    Ok(None) => "Image export cancelled.".into(),
                    Err(_) if job.cancel.is_some_and(|c| c.is_cancelled()) => {
                        "GIF export cancelled.".into()
                    }
                    Err(error) => format!("Could not save image. {error:#}"),
                };
                // Editing remains live during export. Recheck the current tabs and
                // never exit automatically if the user saved them in the meantime.
                if completed && let Some(handle) = job.close_prompt {
                    if s.busy {
                        // A later explicit window close takes precedence.
                        s.pending_close
                            .get_or_insert(PendingClose::PromptOnly(handle));
                    } else {
                        s.confirm_close(Some(handle), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn act(&mut self, a: Action, cx: &mut Context<Self>) {
        if !self.busy
            && matches!(a, Action::CancelOperation)
            && let Some(handle) = cx
                .try_global::<ImageExport>()
                .and_then(|job| job.cancel.as_ref())
        {
            handle.cancel();
            cx.notify();
            return;
        }
        if matches!(
            a,
            Action::Search | Action::New | Action::Open | Action::CloseTab | Action::Tab(_)
                | Action::Commands
        ) {
            self.keyboard_region = None;
        }
        if !matches!(
            a,
            Action::Setup(_)
                | Action::Gender(_)
                | Action::OpenSettings
                | Action::SettingsSection(_)
                | Action::CloseModals
        ) {
            self.start_focus = None;
        }
        if self.history_panel.is_some()
            && !matches!(
                a,
                Action::Undo | Action::Redo | Action::CloseModals | Action::CancelOperation
            )
        {
            return;
        }
        if (self.pack_review.is_some() || self.batch_review.is_some())
            && !matches!(a, Action::PackDecision(_) | Action::CancelOperation)
        {
            return;
        }
        if self.local_copies.is_some()
            && !matches!(
                a,
                Action::BrowseLocalCopies
                    | Action::RecoverLocal(_)
                    | Action::CloseModals
                    | Action::CancelOperation
            )
        {
            return;
        }
        if self.versions.is_some()
            && !matches!(
                a,
                Action::CompareVersion(_)
                    | Action::RestoreVersion(_)
                    | Action::BrowseVersions
                    | Action::CloseModals
                    | Action::CancelOperation
            )
        {
            return;
        }
        if self.port_review.as_ref().is_some_and(|r| r.is_results())
            && matches!(a, Action::PublishPort)
        {
            return;
        }
        if self.port_review.is_some()
            && !self.port_review.as_ref().is_some_and(|r| {
                if r.merge.is_some() {
                    matches!(a, Action::Tool(tools::Tool::Merge) | Action::ExportMerge)
                } else {
                    r.is_results() && matches!(a, Action::RevealOutput | Action::CopyOutput)
                }
            })
            && !matches!(
                a,
                Action::MigrationTab(_)
                    | Action::MigrationRecord(_)
                    | Action::PortPage(_)
                    | Action::PortSort
                    | Action::PortClear
                    | Action::CancelPort
                    | Action::PublishPort
                    | Action::CancelOperation
            )
        {
            return;
        }
        if self.shop_review.is_some()
            && !matches!(
                a,
                Action::ShopPage(_)
                    | Action::ShopToggle(_)
                    | Action::ShopAll(_)
                    | Action::ShopCancel
                    | Action::ShopApply
                    | Action::CancelOperation
            )
        {
            return;
        }
        if self.changes.is_some()
            && !matches!(
                a,
                Action::ChangePage(_)
                    | Action::OpenChangedGarment(_)
                    | Action::CloseChanges
                    | Action::ExportChanges
                    | Action::CancelOperation
            )
        {
            return;
        }
        if self.details.is_some() && !matches!(a, Action::FinishDetails(_)) {
            return;
        }
        if self.durty_picker.is_some()
            && !matches!(
                a,
                Action::DurtyRow(_)
                    | Action::DurtyAll(_)
                    | Action::DurtyReview
                    | Action::DurtySettings
                    | Action::DurtyVersion(_)
                    | Action::DurtyClearVisible
                    | Action::DurtyCancel
                    | Action::DurtyImport
                    | Action::DurtyMerge
                    | Action::CancelOperation
            )
        {
            return;
        }
        if self.review.is_some()
            && self.batch_review.is_none()
            && !matches!(
                a,
                Action::CancelReview
                    | Action::CommitReview
                    | Action::MergeReview
                    | Action::ChooseMatches(_)
                    | Action::ReviewSearch(_)
                    | Action::ReviewCursor(_)
                    | Action::ToggleModel(_)
                    | Action::SelectModels(_)
                    | Action::ArtworkPage(_)
                    | Action::ToggleArtwork(_)
                    | Action::SelectArtwork(_)
                    | Action::CancelOperation
            )
        {
            return;
        }
        if self.busy {
            if matches!(a, Action::CancelOperation)
                && let Some(handle) = &self.cancellation
            {
                handle.cancel();
                cx.notify();
            }
            return;
        }
        if self.tools.label.is_some()
            && !matches!(
                a,
                Action::Tool(
                    tools::Tool::NameField(_)
                        | tools::Tool::ReviewName(_)
                        | tools::Tool::ApplyName(_)
                        | tools::Tool::CancelName
                )
            )
        {
            self.message = "Apply or cancel the garment name first.".into();
            cx.notify();
            return;
        }
        if matches!(a, Action::RunBuildWizard) {
            self.build_wizard = false;
            let next = match self.selected_build_target() {
                1 => Action::Tool(tools::Tool::ExportZip),
                2 => Action::Tool(tools::Tool::AltV),
                3 => Action::Tool(tools::Tool::Dlc(dlc::Target::RageMp)),
                4 => Action::Tool(tools::Tool::Dlc(dlc::Target::SinglePlayer)),
                _ => Action::Build,
            };
            self.act(next, cx);
            return;
        }
        if matches!(a, Action::CopyEnsure) {
            if let Some(cmd) = self.ensure_command() {
                cx.write_to_clipboard(ClipboardItem::new_string(cmd.clone()));
                self.message = format!("Copied '{cmd}' to clipboard. Paste into your server.cfg.");
                cx.notify();
            }
            return;
        }
        if matches!(
            a,
            Action::Commands
                | Action::ImportOptions
                | Action::OpenBuildWizard
                | Action::SelectBuildTarget(_)
                | Action::OpenSettings
                | Action::SettingsSection(_)
                | Action::CloseModals
                | Action::CloseContextMenu
                | Action::ToggleAdvanced(_)
                | Action::FilterSlot(_)
                | Action::ToggleIssuesOnly
                | Action::ToggleSlotPicker
                | Action::ToggleRowCheck(_)
                | Action::SelectRowRange(_)
                | Action::ToggleSidebar(_)
                | Action::ResizeSidebar { .. }
                | Action::ToggleToolsMenu
                | Action::ToggleFolderView
                | Action::ToggleCategoryCollapse(_)
                | Action::ToggleSubfolderCollapse(_)
                | Action::StartSubfolder(_)
        ) {
            if self.tools.editor.is_none()
                || matches!(a, Action::CloseModals | Action::CloseContextMenu)
            {
                let _ = self.run(a);
                cx.notify();
            }
            return;
        }
        if let Action::RevealAsset(index, texture) = a {
            let file = self.p.items.get(index).and_then(|item| match texture {
                Some(n) => item.textures.get(n),
                None => Some(&item.model),
            });
            if let Some(path) = file.map(Path::new).filter(|p| p.is_file()) {
                cx.reveal_path(path);
            } else {
                self.message = "The selected asset has moved or was removed.".into();
            }
            cx.notify();
            return;
        }
        if matches!(a, Action::RevealOutput | Action::CopyOutput) {
            if let Some(path) = self.tools.output.as_ref().map(|output| &output.path) {
                if matches!(a, Action::CopyOutput) {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
                    self.message = "Copied path.".into();
                } else if path.exists() {
                    cx.reveal_path(path);
                } else {
                    self.message = "The file or folder has moved or was removed.".into();
                }
            }
            cx.notify();
            return;
        }
        if matches!(a, Action::Mcp) {
            if let Err(error) = self.toggle_mcp(cx) {
                self.message = format!("{error:#}");
            }
            cx.notify();
            return;
        }
        if matches!(a, Action::CopyConnection) {
            if let Some(server) = &self.server {
                let config = serde_json::json!({"mcpServers":{"vclothtool":{"url":server.endpoint(),"headers":{"Authorization":format!("Bearer {}",server.token())}}}});
                cx.write_to_clipboard(ClipboardItem::new_string(config.to_string()));
                self.message = "Copied private MCP settings. Stop MCP to revoke this token.".into();
                cx.notify();
            }
            return;
        }
        if matches!(a, Action::AutoClipping) {
            self.tools.auto_clipping = !self.tools.auto_clipping;
            cx.notify();
            return;
        }
        if matches!(a, Action::ExportDiagnostics) {
            self.export_diagnostics(cx);
            return;
        }
        if self.tools.editor.is_some()
            && !matches!(a, |Action::Tool(
                tools::Tool::Layer(_)
                | tools::Tool::Pin
                | tools::Tool::SideBySide
                | tools::Tool::Wipe
                | tools::Tool::ClearPin
                | tools::Tool::Compare
                | tools::Tool::Paint
                | tools::Tool::RestoreBrush
                | tools::Tool::Color
                | tools::Tool::PickColor
                | tools::Tool::BrushPreset(_)
                | tools::Tool::Replace
                | tools::Tool::Png
                | tools::Tool::SaveStack
                | tools::Tool::LoadStack
                | tools::Tool::Wire
                | tools::Tool::OnlyActive
                | tools::Tool::LinkPng
                | tools::Tool::OpenLinked
                | tools::Tool::WatchLinks
                | tools::Tool::Dds(None)
                | tools::Tool::UndoPaint
                | tools::Tool::Optimize
                | tools::Tool::Apply
                | tools::Tool::Cancel,
            )| Action::Floor
                | Action::PinFloor
                | Action::ViewAngle(_)
                | Action::Left
                | Action::Right
                | Action::Up
                | Action::Down
                | Action::ZoomIn
                | Action::ZoomOut
                | Action::WheelZoom(_)
                | Action::Reset
                | Action::FitView
                | Action::Snapshot
                | Action::ComparisonPng
                | Action::FourViews
                | Action::TurntableGif
                | Action::Expand
                | Action::Renderer
                | Action::GpuBudget
                | Action::TextureQuality
                | Action::Antialiasing
                | Action::NativeMotion
                | Action::Resolution
                | Action::CycleBackdrop
                | Action::Transparency
                | Action::CameraSlot(_)
                | Action::RecallCamera)
        {
            if self
                .tools
                .editor
                .as_ref()
                .is_some_and(|ed| ed.layers().is_empty())
            {
                self.tools.end_texture_edit();
                self.message.clear();
            } else {
                self.message =
                    "Unsaved layers · Apply to a copy, discard or keep editing in Textures.".into();
                cx.notify();
                return;
            }
        }
        if matches!(a, Action::CloseTab) {
            if self.path.is_some() && self.confirm_close(None, cx) {
                let closed = self.close_document();
                // Releasing millions of texture paths can stall the window.
                // Keep draft cancellation and temporary assets on this thread.
                let data = (closed.p, closed.undo, closed.redo, closed.query);
                cx.background_spawn(async move { drop(data) }).detach();
                cx.notify()
            }
            return;
        }
        use tools::Tool as T;
        if matches!(a, Action::Tool(T::Check | T::CheckDisk)) {
            self.tools.page = 2;
            self.inspector_collapsed = false;
            self.expanded = false;
            self.start_check(cx, matches!(a, Action::Tool(T::CheckDisk)));
            return;
        }
        if !matches!(
            a,
            Action::Tool(
                T::OnlyActive
                    | T::Playback
                    | T::PlaybackSpeed(_)
                    | T::Light(_)
                    | T::SkinLight(_)
                    | T::LightHour(_)
                    | T::LightNext
                    | T::LightClear
            ) | Action::Turntable
                | Action::Floor
                | Action::PinFloor
                | Action::ViewAngle(_)
                | Action::Expand
                | Action::Left
                | Action::Right
                | Action::Up
                | Action::Down
                | Action::ZoomIn
                | Action::ZoomOut
                | Action::WheelZoom(_)
        ) {
            self.tools.playing = None;
        }
        if !matches!(
            a,
            Action::Turntable
                | Action::ZoomIn
                | Action::ZoomOut
                | Action::WheelZoom(_)
                | Action::Expand
                | Action::Tool(
                    T::Playback
                        | T::PlaybackSpeed(_)
                        | T::Light(_)
                        | T::SkinLight(_)
                        | T::LightHour(_)
                        | T::LightNext
                        | T::LightClear
                )
        ) {
            self.turntable = None;
        }
        if !matches!(a, Action::Tool(T::ShowPinned)) {
            self.tools.comparing = false;
        }
        if !matches!(a, Action::Tool(T::Difference)) {
            self.tools.comparison = None;
        }
        if matches!(
            a,
            Action::Tool(
                T::Playback
                    | T::Clips
                    | T::ClipStep(_)
                    | T::ClipSeek(_)
                    | T::ClipClear
                    | T::LoadRun
                    | T::LoadMotion(_)
                    | T::OpenMotionPreset
                    | T::RecallMotionPreset(_)
                    | T::FittingPose(_)
                    | T::Pose
                    | T::OnlyActive
                    | T::BetweenGarments
                    | T::DetectClipping
            )
        ) {
            self.clear_scan();
        }
        if let Action::Tool(T::ScanClipping(detailed)) = a {
            self.start_clipping_scan(detailed, false, cx);
            return;
        }
        if let Action::Tool(T::RefineClipping) = a {
            self.start_clipping_scan(true, true, cx);
            return;
        }
        let a = match a {
            Action::Tool(T::Playback)
                if self.tools.playing.is_none()
                    && self.tools.frames.is_empty()
                    && self.view.as_ref().is_some_and(|v| v.animation.is_none()) =>
            {
                Action::Tool(T::LoadRun)
            }
            Action::Remove if self.p.keep_ids_on_remove => Action::ReserveGarment(false),
            Action::Detach if self.p.keep_ids_on_remove => Action::ReserveTexture(false),
            other => other,
        };
        if matches!(
            a,
            Action::Snapshot | Action::ComparisonPng | Action::FourViews | Action::TurntableGif
        ) {
            self.export_image(a, cx);
            return;
        }
        if self.texture_sizes.is_some() {
            return;
        }
        if matches!(a, Action::GithubUpdate) {
            self.check_github(false, cx);
            return;
        }
        // Shell dialogs pump their own message loop. Never enter it from a GPUI callback.
        if self.path.is_some()
            && self.quick.is_none()
            && (matches!(
                a,
                Action::Open
                    | Action::Recent(_)
                    | Action::Resume
                    | Action::Import
                    | Action::ChangeAsset(pack::Asset::AddTexture)
                    | Action::ReviewImport
                    | Action::Tool(T::Files)
                    | Action::ImportArchive
                    | Action::FromFiveM
                    | Action::FromDurtyFolder
                    | Action::FromGrzyFolder
                    | Action::FromClothProject
                    | Action::PickDurty
                    | Action::DurtyImport
                    | Action::DurtyMerge
                    | Action::MergeProject
            ) || (matches!(a, Action::DropFiles) && self.route_drop_to_scan()))
        {
            self.start_import_scan(a, cx);
            return;
        }
        let look_history = match a {
            Action::Undo => self.undo.last(),
            Action::Redo => self.redo.last(),
            _ => None,
        }
        .is_some_and(|entry| entry.snapshot().is_none());
        if look_history
            || matches!(a, Action::Fit(action) if action.needs_worker(&self.fit))
            || matches!(
                a,
                Action::New
                    | Action::NewFromSettings
                    | Action::NewFromPreset
                    | Action::ExportEditorPreset
                    | Action::Save
                    | Action::CrashReport
                    | Action::ThirdPartyNotices
                    | Action::ConfigureUpdate(_)
                    | Action::CheckUpdate
                    | Action::ShowUpdate
                    | Action::PreferUpdate(_)
                    | Action::PrepareUpdate
                    | Action::RestoreBuild
                    | Action::Recent(_)
                    | Action::Resume
                    | Action::ImportArchive
                    | Action::FromGrzyFolder
                    | Action::FromClothProject
                    | Action::FromDurtyFolder
                    | Action::PickDurty
                    | Action::DurtyImport
                    | Action::DurtyMerge
                    | Action::FromFiveM
                    | Action::SaveAs
                    | Action::SnapshotProject
                    | Action::SaveLook
                    | Action::RepackUv
                    | Action::RepackUvOptimized
                    | Action::OpenLook
                    | Action::RemoveLookGap
                    | Action::DeleteLook
                    | Action::RenameLook
                    | Action::MergeProject
                    | Action::PublishPort
                    | Action::ExportMerge
                    | Action::CompareProject
                    | Action::ExportChanges
                    | Action::CompareSaved
                    | Action::BrowseLocalCopies
                    | Action::RecoverLocal(_)
                    | Action::BrowseVersions
                    | Action::CompareVersion(_)
                    | Action::RestoreVersion(_)
                    | Action::RestoreSnapshot
                    | Action::Recover(_)
                    | Action::ReloadProject
                    | Action::LocateAssets
                    | Action::Open
                    | Action::QuickLook
                    | Action::QuickStep(_)
                    | Action::DropFiles
                    | Action::Import
                    | Action::RecoverFlags
                    | Action::RecoverShop
                    | Action::PackDecision(_)
                    | Action::ShopApply
                    | Action::RecoverAudio
                    | Action::ReviewImport
                    | Action::CommitReview
                    | Action::MergeReview
                    | Action::Build
                    | Action::CopyShop(_)
                    | Action::ResolveIds
                    | Action::RepairIds
                    | Action::ReserveMarked
                    | Action::ReserveGarment(_)
                    | Action::ReserveTexture(_)
                    | Action::ChangeAsset(_)
                    | Action::Remove
                    | Action::Tool(
                        T::Catalog(_)
                            | T::ChooseEnhanced
                            | T::ExportZip
                            | T::MarkedZip
                            | T::Archive(_)
                            | T::BuildCollections
                            | T::BuildDesign(_)
                            | T::BuildMakeup(_)
                            | T::BuildMarked
                            | T::ProfileCopy
                            | T::Managed(_)
                            | T::RedoExport
                            | T::ListTextures(_)
                            | T::CompareTextures
                            | T::EmbeddedEntry(_)
                            | T::StartEmbedded
                            | T::Embedded(_)
                            | T::ReplaceEmbedded(_)
                            | T::RenameEmbedded
                            | T::Batch
                            | T::SplitTextures
                            | T::SplitAll
                            | T::SplitOne(_)
                            | T::MarkOversized(_)
                            | T::MarkMapLimits
                            | T::ApplyMapLimits(_)
                            | T::AdvancedDuplicates(_)
                            | T::DuplicateGroups
                            | T::DuplicateFor(..)
                            | T::CleanGroup
                            | T::CleanAll
                            | T::Deduplicate
                            | T::MatchingModels
                            | T::BatchResources
                            | T::OptimisePack
                            | T::OptimizeOne(_)
                            | T::ResizeIssue(_)
                            | T::CopyVariation
                            | T::RepairOverrides
                            | T::RepairOne(_)
                            | T::CopyEmbedded
                            | T::CopyAllVariations
                            | T::BatchModels
                            | T::Verify
                            | T::Entry(_)
                            | T::Lod
                            | T::PickLod(_)
                            | T::Merge
                            | T::PresetSave
                            | T::PresetLoad
                            | T::Template
                            | T::Base
                            | T::BetweenGarments
                            | T::DetectClipping
                            | T::ReduceClipping
                            | T::BodyFolder
                            | T::BodyTextures(_)
                            | T::SaveBodyDefault(_)
                            | T::ClearSlotDefault(_)
                            | T::RestoreBodyDefaults
                            | T::SaveVisibleDefaults
                            | T::ClearBodyDefaults
                            | T::MaskImport
                            | T::FaceTemplate
                            | T::FaceLoad
                            | T::Clips
                            | T::OpenMotionPreset
                            | T::SaveMotionPreset
                            | T::Frames
                            | T::Obj
                            | T::Thumbs
                            | T::VariationThumbs
                            | T::SourceOriginals(_)
                            | T::SharedMaps(_)
                            | T::AttachShared(_)
                            | T::LightHdr
                            | T::GameCapture
                            | T::ResourceReport
                            | T::Report
                            | T::Server
                            | T::Oiv
                            | T::Port
                            | T::PortGrzy
                            | T::MigrateIds(_)
                            | T::MigrationBackup(_)
                            | T::MakeupStack(_)
                            | T::MakeupExport(_)
                            | T::MakeupTry(_)
                            | T::MakeupEdit(..)
                            | T::AttachMakeup
                            | T::AssignMakeup
                            | T::ReplaceMakeup(_)
                            | T::MakeupPngs
                            | T::MakeupFolder(_)
                            | T::Makeup
                            | T::ExtraCheck
                            | T::Dlc(_)
                            | T::TattooPick(_)
                            | T::TattooUpdate(_)
                            | T::TattooClear
                            | T::TattooBody
                            | T::TattooPanel
                            | T::TattooMesh
                            | T::TattooArt
                            | T::UsualFlags
                            | T::TattooFolder
                            | T::TattooAdd
                            | T::TattooExport
                            | T::AltV
                            | T::TattooTemplate
                            | T::TattooBuild
                            | T::ExtraBuild
                            | T::CheckoutRevision
                            | T::Publish
                            | T::Pull
                            | T::Files
                            | T::WriteMaterial
                            | T::Png
                            | T::SaveStack
                            | T::LoadStack
                            | T::LinkPng
                            | T::OpenLinked
                            | T::Layer(tools::LayerAction::Reload | tools::LayerAction::Discard)
                            | T::Dds(_)
                            | T::Replace
                            | T::Apply
                    )
            )
        {
            self.spawn_native(a, cx);
            return;
        }
        let previous = INTERACTIVE_DRAW.replace(true);
        let result = self.run_action(a, true);
        INTERACTIVE_DRAW.set(previous);
        if let Err(e) = result {
            self.message = format!("{e:#}");
        } else if self.tools.page == 2
            && self.tools.error_count.is_none()
            && matches!(
                a,
                Action::Tool(
                    T::MapLimit(..)
                        | T::TextureLimit(_)
                        | T::ToggleYtdAdvice
                        | T::ToggleEmbeddedAdvice
                        | T::ToggleTextureAdvice
                ) | Action::Undo
                    | Action::Redo
            )
        {
            self.start_check(cx, false);
        } else if matches!(
            a,
            Action::Select(_)
                | Action::Refresh
                | Action::Next
                | Action::Prev
                | Action::Texture
                | Action::PreviousTexture
                | Action::PickTexture(_)
        ) {
            self.submit_selection(cx);
            // Start the GPU job while GPUI updates the newly selected row.
            if let Some(draw) = self.submit_camera(cx) {
                draw.detach();
            }
        } else if matches!(a, Action::Tool(T::WatchLinks)) {
            self.start_link_watch(cx);
        } else if matches!(
            a,
            Action::Tool(T::LoadMotion(_) | T::LoadRun | T::Playback | T::PlaybackSpeed(_))
                | Action::Turntable
        ) && (self.tools.playing.is_some() || self.turntable.is_some())
        {
            self.start_motion(cx);
        }
        cx.notify();
    }

    fn check_github(&mut self, startup: bool, cx: &mut Context<Self>) {
        use updates::github::Check;
        if !startup {
            self.message = "Checking GitHub for updates…".into();
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { updates::github::check(startup) })
                .await;
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(Check::Message(text)) if !startup => s.message = text,
                    Ok(Check::Message(_)) => return,
                    Err(e) => s.message = format!("Update failed. {e:#}"),
                    Ok(Check::Ready(update)) => {
                        let Some(handle) = cx.windows().first().copied() else {
                            return;
                        };
                        if s.busy
                            || s.import_job.upgrade().is_some()
                            || cx.try_global::<ImageExport>().is_some()
                        {
                            s.message =
                                "Finish the current operation, then check for updates again."
                                    .into();
                        } else if s.can_close(Some(handle), cx) {
                            s.pending_update = Some(update);
                            s.spawn_native(Action::InstallUpdate(handle), cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn spawn_native(&mut self, a: Action, cx: &mut Context<Self>) {
        self.spawn_native_request(a, cx, None);
    }

    fn spawn_native_request(
        &mut self,
        a: Action,
        cx: &mut Context<Self>,
        request: Option<mcp::desktop::Request>,
    ) {
        use tools::Tool as T;
        self.tools.cancel_check();
        let recheck = self.tools.page == 2
            && matches!(
                a,
                Action::Tool(
                    T::SplitOne(_)
                        | T::SplitAll
                        | T::RepairOne(_)
                        | T::OptimizeOne(_)
                        | T::ResizeIssue(_)
                        | T::CleanAll
                        | T::Deduplicate
                )
            );
        let revision = self.draft_revision;
        let mut placeholder = Self::blank(self.focus.clone());
        placeholder.update_status = self.update_status.clone();
        placeholder.path = self.path.clone();
        placeholder.p.details.title = self.p.details.title.clone();
        if !self.tools.tattoo_open {
            placeholder.frame = self.frame.clone();
        }
        placeholder.busy = true;
        let operation = match a {
            Action::ConfigureUpdate(false) => "Configure private updates",
            Action::ConfigureUpdate(true) => "Disable private updates",
            Action::InstallUpdate(_) => "Installing update and restarting…",
            Action::CheckUpdate => "Check private update",
            Action::ShowUpdate => "Verify staged update",
            Action::PreferUpdate(true) => "Verify startup update",
            Action::PreferUpdate(false) => "Restore original startup version",
            Action::PrepareUpdate => "Verify portable update",
            Action::RestoreBuild => "Verify rollback copy",
            Action::SaveAs | Action::SnapshotProject => "Save project copy",
            Action::SaveLook => "Save project outfit",
            Action::RepackUv => "Repack UVs and textures",
            Action::RepackUvOptimized => "Repack UVs and optimise textures",
            Action::Fit(_) => "Fit to Body",
            Action::OpenLook => "Open project outfit",
            Action::RemoveLookGap => "Review missing garments",
            Action::DeleteLook => "Delete saved look",
            Action::RenameLook => "Rename saved look",
            Action::Undo | Action::Redo => "Restore saved look",
            Action::ReloadProject => "Reload project",
            Action::LocateAssets => "Locate missing assets",
            Action::BrowseLocalCopies => "Find local recovery copies",
            Action::RecoverLocal(_) => "Recover a separate project",
            Action::BrowseVersions => "Read project backups",
            Action::CompareVersion(_) | Action::CompareSaved | Action::CompareProject => {
                "Compare projects"
            }
            Action::ExportMerge => "Export merge mapping",
            Action::ExportChanges => "Export comparison",
            Action::RestoreVersion(_) | Action::Recover(_) | Action::RestoreSnapshot => {
                "Restore project"
            }
            Action::New | Action::NewFromSettings | Action::NewFromPreset => "Create project",
            Action::ExportEditorPreset => "Export editor preset",
            Action::FromDurtyFolder
            | Action::PickDurty
            | Action::DurtyImport
            | Action::FromGrzyFolder
            | Action::FromClothProject => "Import clothing project",
            Action::FromFiveM => "Import FiveM resource",
            Action::QuickLook | Action::QuickStep(_) => "Preview loose files",
            Action::Open | Action::Recent(_) | Action::Resume => "Open project",
            Action::Save => "Save project",
            Action::ResolveClose(_) => "Close project",
            Action::MergeProject | Action::DurtyMerge => "Merge projects",
            Action::RecoverFlags => "Match FiveM flags",
            Action::RecoverShop => "Match FiveM shop entries",
            Action::PackDecision(true) if self.review.is_some() => "Import reviewed models",
            Action::PackDecision(false) if self.review.is_some() => "Return to import",
            Action::PackDecision(true) => "Apply optimisation",
            Action::PackDecision(false) => "Discard staged copies",
            Action::ShopApply => "Verify selected shop entries",
            Action::RecoverAudio => "Match FiveM sounds",
            Action::ReviewImport => "Compare incoming models",
            Action::CommitReview => "Import selected models",
            Action::MergeReview => "Merge matching textures",
            Action::Import | Action::DropFiles | Action::Tool(T::Files) => "Import assets",
            Action::Build
            | Action::Tool(
                T::BuildCollections | T::BuildMarked | T::BuildDesign(_) | T::BuildMakeup(_),
            ) => "Build FiveM resource",
            Action::Tool(T::Dlc(_)) => "Build clothing DLC",
            Action::Tool(T::AltV) => "Build alt:V resource",
            Action::Tool(T::TattooBuild) => "Create tattoo overlay",
            Action::Tool(T::Port) => "Review FiveM resource",
            Action::Tool(T::PortGrzy) => "Review resource for grzy",
            Action::Tool(T::MigrationBackup(false)) => "Verify migration backup",
            Action::Tool(T::MigrationBackup(true)) => "Restore migration backup",
            Action::Tool(T::MigrateIds(_)) => "Migrate clothing IDs",
            Action::PublishPort => "Copy FiveM resource",
            Action::Tool(T::Verify) => "Verify resource",
            Action::Tool(T::Report) => "Check project",
            Action::Tool(T::SplitTextures | T::SplitAll | T::SplitOne(_)) => {
                "Split texture variations"
            }
            Action::Tool(T::MarkOversized(_) | T::MarkMapLimits) => "Scan texture sizes",
            Action::Tool(T::OptimisePack) => "Optimise entire pack",
            Action::Tool(T::AdvancedDuplicates(_) | T::DuplicateGroups | T::DuplicateFor(..)) => {
                "Inspect duplicate groups"
            }
            Action::Tool(T::CleanAll) => "Review duplicate models and textures",
            Action::Tool(T::CleanGroup | T::Deduplicate) => "Find exact copies",
            Action::Tool(T::Merge) if self.port_review.is_some() => "Verify and apply changes",
            Action::Tool(T::Merge) => "Review marked garments",
            Action::Tool(T::MatchingModels) => "Find matching models",
            Action::Tool(T::SourceOriginals(texture_export::Format::Ydd)) => {
                "Export original YDD models"
            }
            Action::Tool(T::SourceOriginals(texture_export::Format::All)) => {
                "Export all garment source files"
            }
            Action::Tool(T::SourceOriginals(_)) => "Export source textures",
            Action::Tool(T::Layer(tools::LayerAction::Discard)) => "Confirm layer discard",
            Action::Tool(T::Png) => "Export texture PNG",
            Action::Tool(T::Dds(_)) => "Export original DDS",
            Action::Tool(T::Apply) => "Save edited texture copy",
            Action::Tool(T::Thumbs) => "Export thumbnails",
            Action::Tool(T::VariationThumbs) => "Export variation thumbnails",
            Action::ChangeAsset(pack::Asset::AddTexture) => "Add texture variations",
            Action::Tool(T::ApplyMapLimits(_)) => "Review export limits",
            Action::Tool(T::CompareTextures) => "Compare textures",
            Action::Tool(T::SaveVisibleDefaults | T::SaveBodyDefault(_)) => "Save ped defaults",
            Action::Tool(T::ClearBodyDefaults) => "Clear ped defaults",
            Action::Tool(T::ClearSlotDefault(_)) => "Clear slot default",
            Action::Tool(T::RestoreBodyDefaults) => "Restore ped defaults",
            Action::Tool(
                T::Batch
                | T::BatchResources
                | T::OptimizeOne(_)
                | T::ResizeIssue(_)
                | T::CopyVariation
                | T::RepairOverrides
                | T::RepairOne(_)
                | T::CopyEmbedded
                | T::CopyAllVariations
                | T::BatchModels
                | T::Embedded(_)
                | T::RenameEmbedded
                | T::ReplaceEmbedded(_),
            ) => "Process textures",
            Action::Tool(T::Archive(_) | T::ExportZip | T::MarkedZip) | Action::ImportArchive => {
                "Process ZIP archive"
            }
            _ => "Project operation",
        };
        placeholder.message = operation.to_owned();
        let progress = request.as_ref().and_then(|r| r.progress.clone()).unwrap_or_default();
        let cancellation = matches!(
            a,
            Action::Build
                | Action::Fit(FitAction::ExportProjectCopy | FitAction::BatchFitSelected)
                | Action::Tool(
                    T::ExportZip
                        | T::AltV
                        | T::Dlc(_)
                        | T::Oiv
                        | T::ProfileCopy
                        | T::Managed(false)
                )
                | Action::ReloadProject
                | Action::LocateAssets
                | Action::Open
                | Action::Recent(_)
                | Action::Resume
                | Action::Import
                | Action::RecoverFlags
                | Action::RecoverShop
                | Action::PackDecision(true)
                | Action::ShopApply
                | Action::RecoverAudio
                | Action::ReviewImport
                | Action::MergeProject
                | Action::CommitReview
                | Action::MergeReview
                | Action::ChangeAsset(pack::Asset::AddTexture)
                | Action::ImportArchive
                | Action::FromGrzyFolder
                | Action::FromClothProject
                | Action::FromDurtyFolder
                | Action::PickDurty
                | Action::DurtyImport
                | Action::DurtyMerge
                | Action::FromFiveM
                | Action::QuickLook
                | Action::QuickStep(_)
                | Action::DropFiles
                | Action::Tool(
                    T::Files
                        | T::Archive(_)
                        | T::BuildCollections
                        | T::BuildDesign(_)
                        | T::BuildMakeup(_)
                        | T::BuildMarked
                        | T::MarkedZip
                )
                | Action::Tool(
                    T::Report
                        | T::SplitTextures
                        | T::SplitAll
                        | T::SplitOne(_)
                        | T::MarkOversized(_)
                        | T::MarkMapLimits
                        | T::AdvancedDuplicates(_)
                        | T::Merge
                        | T::DuplicateGroups
                        | T::DuplicateFor(..)
                        | T::CleanGroup
                        | T::CleanAll
                        | T::Deduplicate
                        | T::MatchingModels
                        | T::Thumbs
                        | T::VariationThumbs
                        | T::SourceOriginals(_)
                        | T::Batch
                        | T::BatchResources
                        | T::OptimisePack
                        | T::OptimizeOne(_)
                        | T::ResizeIssue(_)
                        | T::CopyVariation
                        | T::RepairOverrides
                        | T::RepairOne(_)
                        | T::CopyEmbedded
                        | T::CopyAllVariations
                        | T::BatchModels
                )
        )
        .then(progress::Cancellation::default);
        let cancellation = request.as_ref().map(|r| r.cancel.clone()).or(cancellation);
        placeholder.cancellation = cancellation.clone();
        let observer = progress.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                if Arc::strong_count(&observer) == 1 {
                    break;
                }
                let status = observer.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if this
                    .update(cx, |s, cx| {
                        if s.busy {
                            s.message = operation.to_owned();
                            s.diagnostic = status;
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut editor = std::mem::replace(self, placeholder);
        let task = cx.background_spawn(async move {
            let result = std::thread::scope(|scope| {
                std::thread::Builder::new()
                    .name("native-dialog".into())
                    .stack_size(16 * 1024 * 1024)
                    .spawn_scoped(scope, || {
                        progress::attach(progress);
                        if let Some(handle) = cancellation.clone() {
                            handle.attach();
                        }
                        match &request {
                            Some(request) => request.run(&mut editor),
                            None => editor.run(a),
                        }
                    })
                    .map_err(anyhow::Error::from)
                    .and_then(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(anyhow::anyhow!("Dialog failed. Please retry."))
                        })
                    })
            });
            let succeeded = result.is_ok();
            if let Err(e) = result {
                // Reveal the normal error notice when an external look changed.
                if matches!(a, Action::Undo | Action::Redo) {
                    editor.history_panel = None;
                }
                editor.message = match a {
                    _ if cancellation.as_ref().is_some_and(|handle| handle.is_cancelled()) =>
                        "Cancelled. Project unchanged.".into(),
                    Action::Build | Action::Tool(tools::Tool::ExportZip | tools::Tool::AltV | tools::Tool::Dlc(_)) =>
                        format!("Export failed. {e:#} Check Issues and the destination folder, then reopen Build pack to retry."),
                    _ => format!("{e:#}"),
                };
            }
            (editor, succeeded, request)
        });
        cx.spawn(async move |this, cx| {
            let (mut editor, succeeded, request) = task.await;
            let _ = this.update(cx, |s, cx| {
                let pending = s.pending_close.take();
                let opened = matches!(
                    a,
                    Action::Open | Action::Recent(_) | Action::Resume | Action::DropFiles
                ) && s.path != editor.path
                    && !editor.p.items.is_empty();
                editor
                    .update_status
                    .finish_startup(std::mem::take(&mut s.update_status));
                *s = editor;
                if let Some(request) = request {
                    request.complete(s, succeeded);
                }
                if let UpdateStatus::Reveal(file) = &s.update_status {
                    cx.reveal_path(file);
                    s.update_status = UpdateStatus::Ready;
                }
                if succeeded && (opened || (recheck && s.draft_revision != revision)) {
                    s.start_check(cx, false);
                }
                // Keep failures visible. Only the restored document owns
                // the dirty tabs and the recovery marker.
                let close = match a {
                    Action::InstallUpdate(handle) | Action::ResolveClose(Some(handle))
                        if succeeded =>
                    {
                        if let Some(session) = &s.session {
                            session.finish();
                        }
                        Some(handle)
                    }
                    _ if succeeded => pending.and_then(|request| match request {
                        PendingClose::Window(handle) => {
                            s.finish_window(handle, cx).then_some(handle)
                        }
                        PendingClose::PromptOnly(handle) => {
                            s.confirm_close(Some(handle), cx);
                            None
                        }
                    }),
                    _ => None,
                };
                if let Some(handle) = close {
                    App::defer(cx, move |app| {
                        let _ = handle.update(app, |_, window, _| window.remove_window());
                    });
                }
                if close.is_none()
                    && !s.busy
                    && s.motion_timer.is_some()
                    && (s.turntable.is_some() || s.tools.playing.is_some())
                {
                    // The busy placeholder stops the old timer. A fresh token also
                    // invalidates an old tick if the dialog completed immediately.
                    s.start_motion(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn start_motion(&mut self, cx: &mut Context<Self>) {
        // One render per tick even when a clip and camera are moving together.
        let start = std::time::Instant::now();
        self.motion_timer = Some(start);
        // Standalone rotation and skeletal animation both use direct GPU
        // frames. Only an actively playing OBJ sequence advances by file.
        let sequence = self.tools.playing.is_some() && !self.tools.frames.is_empty();
        let gpu_motion = !sequence
            && self.renderer.accelerated
            && !self.renderer.cpu_only
            && self.renderer.failure.is_none();
        let fps = if sequence {
            (24. * self.tools.motion_speed.factor()) as u32
        } else if gpu_motion {
            165
        } else {
            60
        };
        let interval = std::time::Duration::from_secs_f64(1. / fps as f64);
        cx.spawn(async move |this, cx| {
            #[cfg(windows)]
            let _resolution = playback_clock::acquire();
            let mut deadline = start + interval;
            let mut rendering = None;
            loop {
                // Decode one OBJ ahead while the current frame is displayed.
                let sequence = this
                    .update(cx, |s, cx| {
                        if s.busy
                            || s.motion_timer != Some(start)
                            || s.tools.playing.is_none()
                            || s.tools.frames.is_empty()
                        {
                            return None;
                        }
                        let previous = Arc::downgrade(&s.view.as_ref()?.0);
                        let next = (s.tools.frame + 1) % s.tools.frames.len();
                        let path = s.tools.frames[next].clone();
                        let tex =
                            s.p.items
                                .get(s.index)?
                                .textures
                                .get(s.texture)
                                .map(PathBuf::from);
                        let entry = s.tools.entry;
                        let zoom = s.camera[2];
                        let task = cx.background_spawn(async move {
                            preview::Preview::load_with_maps(
                                &path,
                                tex.as_deref(),
                                None,
                                entry,
                                zoom,
                                None,
                            )
                        });
                        Some((previous, next, task))
                    })
                    .ok()
                    .flatten();
                // Schedule against elapsed time so late wakeups do not
                // permanently slow playback. Skip missed ticks on slow GPUs.
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if !remaining.is_zero() {
                    if cfg!(windows) && gpu_motion {
                        // The Windows dispatcher can round sub-10 ms waits to
                        // 15.6 ms. Sleep off the UI thread using Rust's timer.
                        cx.background_spawn(async move {
                            std::thread::sleep(remaining);
                        })
                        .await;
                    } else {
                        cx.background_executor().timer(remaining).await;
                    }
                }
                // The timer and GPU job overlap. A slow draw starts the next
                // tick on completion instead of losing a full timer period.
                if let Some(task) = rendering.take() {
                    task.await;
                }
                let decoded = match sequence {
                    Some((previous, next, task)) => Some((previous, next, task.await)),
                    None => None,
                };
                let Ok((running, job)) = this.update(cx, |s, cx| {
                    let running = s.motion_tick(start, std::time::Instant::now());
                    if !running || s.pending_render.active() {
                        return (running, None);
                    }
                    if let Some((previous, next, result)) = decoded {
                        s.accept_sequence(&previous, next, result);
                        if s.tools.playing.is_none() {
                            cx.notify();
                        }
                    }
                    (running, s.submit_camera(cx))
                }) else {
                    break;
                };
                if !running {
                    break;
                }
                rendering = job;
                deadline += interval;
                let now = std::time::Instant::now();
                if deadline <= now {
                    // Resume on the next phase boundary. A late GPU completion
                    // should not add another full interval of idle time.
                    let skipped = (now - deadline).as_nanos() / interval.as_nanos();
                    deadline += interval * (skipped as u32 + 1);
                }
            }
        })
        .detach();
    }
    fn replace_brush_hex(&mut self, text: &str) {
        let Some(code) = &mut self.tools.hex else { return };
        let value = text.trim().trim_start_matches('#');
        if value.len() == 6 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
            *code = value.to_ascii_uppercase();
        } else {
            self.message = "Enter a six-digit hex colour.".into();
        }
    }

    // Keep shortcuts out of inspector values and validate a paste before replacing a selection.
    fn focus_library_search(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.library_accepts_input() || self.subfolder_draft.is_some() {
            return false;
        }
        self.keyboard_region = None;
        if !self.query.as_ref().is_some_and(|q| q.editing) || self.slot_picker_open {
            self.act(Action::Search, cx);
        }
        let Some(query) = self.query.as_ref().filter(|q| q.editing) else { return false };
        if self.search_input.text != query.text {
            self.search_input.set_text(query.text.clone());
        }
        cx.notify();
        true
    }

    fn inline_edit_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        use tools::{InlineEdit, InlineValue::*, Tool};
        let k = &event.keystroke;
        let t = &mut self.tools;
        let plain = k.modifiers == Modifiers::default();
        let Some(InlineEdit { mut value, limit, allowed, submit }) = t.inline_edit() else {
            return false;
        };
        if matches!(submit, Some(Tool::ApplyEquip))
            && k.key == "tab" && (plain || k.modifiers == Modifiers::shift())
        {
            let Some((_, _, fields, focus)) = &mut t.equip_edit else { return false };
            *focus = (*focus + if k.modifiers.shift { 3 } else { 1 }) % fields.len();
            cx.notify();
            return true;
        }
        match k.key.as_str() {
            "escape" | "enter" if event.is_held => return true,
            "escape" if plain => match submit {
                None => t.rename = None,
                Some(Tool::MaskName) => t.mask_name = None,
                Some(Tool::CollectionName(_)) => {
                    t.collection_draft = None;
                    self.message = "Collection edit cancelled.".into();
                }
                Some(Tool::RenameEmbedded) => {
                    t.embedded_draft = None;
                    self.message = "Rename cancelled.".into();
                }
                Some(Tool::LoadOrder) => t.order_draft = None,
                Some(Tool::ApplyEquip) => t.equip_edit = None,
                Some(Tool::CustomCycle) => t.cycle_name = None,
                Some(Tool::SubmitTag) => t.cancel_tag(),
                _ => unreachable!(),
            },
            "enter" if plain => {
                if let Some(tool) = submit {
                    self.act(Action::Tool(tool), cx);
                } else {
                    self.rename_layer();
                }
            }
            key => {
                match &mut value {
                    Short(field) if plain && key == "backspace" => {
                        field.pop();
                        cx.notify();
                        return true;
                    }
                    Short(field) if plain && key == "delete" && matches!(submit, Some(Tool::ApplyEquip)) => {
                        field.clear();
                        cx.notify();
                        return true;
                    }
                    Name(field) if !k.modifiers.alt && !k.modifiers.platform
                        && (matches!(key, "left" | "right" | "home" | "end" | "backspace" | "delete")
                            || (!event.is_held && k.modifiers == Modifiers::control()
                                && (key == "a" || (matches!(key, "c" | "x") && field.selection().is_some())))) =>
                    {
                        field.handle_key(event, || None, |text| cx.write_to_clipboard(ClipboardItem::new_string(text)));
                        cx.notify();
                        return true;
                    }
                    _ => {}
                }
                let paste = key == "v" && !event.is_held && k.modifiers == Modifiers::control();
                let clipboard;
                let uppercase;
                let text = if paste {
                    let Some(raw) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                        return true;
                    };
                    clipboard = raw;
                    clipboard.trim_end_matches(['\r', '\n'])
                } else if plain || k.modifiers == Modifiers::shift() {
                    let text = match key {
                        "space" => " ",
                        "-" if k.modifiers.shift => "_",
                        _ => k.key_char.as_deref().unwrap_or(key),
                    };
                    if text.chars().count() != 1 {
                        return true;
                    }
                    if k.modifiers.shift && k.key_char.is_none() {
                        uppercase = text.to_ascii_uppercase();
                        &uppercase
                    } else {
                        text
                    }
                } else {
                    return true;
                };
                let retained = match &value {
                    Name(f) => f.text.len() - f.selection().map_or(0, |(a, b)| b - a),
                    Short(f) => f.len(),
                };
                if !text.is_empty() && text.len() <= limit.saturating_sub(retained)
                    && text.chars().all(allowed)
                {
                    match value {
                        Name(f) => f.insert_str(text),
                        Short(f) => f.push_str(text),
                    }
                } else if paste {
                    self.message = "Can't paste here. Check the length and characters.".into();
                }
            }
        }
        cx.notify();
        true
    }

    // A missing action opens the Import submenu. Navigation and rendering use the same order.
    fn file_rows(&self, imports: bool) -> Vec<(&'static str, Option<Action>)> {
        use crate::Action::*;
        if imports {
            return vec![
                ("Clothing ZIPs, RPFs or project ZIP…", Some(ImportArchive)),
                ("FiveM resource…", Some(FromFiveM)),
                ("grzy JSON or Durty project…", Some(FromClothProject)),
                ("grzy folder…", Some(FromGrzyFolder)),
                ("Select grzy or Durty garments…", Some(PickDurty)),
                ("Durty folder…", Some(FromDurtyFolder)),
            ];
        }
        let mut rows = vec![("New project", Some(New)), ("Open project…", Some(Open))];
        if self.path.is_none() {
            rows.push(("Quick preview…", Some(QuickLook)));
        }
        rows.push(("Check for updates…", Some(GithubUpdate)));
        if self.path.is_some() {
            rows.extend([("Save", Some(Save)), ("Save as…", Some(SaveAs)), ("Close project", Some(CloseTab))]);
        }
        rows.push(("Import", None));
        if self.path.is_some() && self.has_export_content() {
            rows.push(if self.p.items.is_empty() {
                ("Build resource…", Some(Build))
            } else {
                ("Build pack…", Some(OpenBuildWizard))
            });
            rows.push(("Project ZIP…", Some(Tool(tools::Tool::Archive(false)))));
            rows.push(("FiveM ZIP…", Some(Tool(tools::Tool::ExportZip))));
        }
        rows
    }

    fn file_key(&mut self, imports: bool, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers != Modifiers::default()
            && !(k.key == "tab" && k.modifiers == Modifiers::shift())
        {
            return;
        }
        let rows = self.file_rows(imports);
        let n = rows.len();
        match k.key.as_str() {
            "left" | "escape" if imports && !e.is_held => {
                self.file_menu = Some(false);
                self.file_cursor = self.file_rows(false).iter().position(|r| r.1.is_none()).unwrap_or(0);
            }
            "escape" if !e.is_held => self.file_menu = None,
            "up" | "down" | "tab" => {
                let back = k.key == "up" || k.modifiers.shift;
                self.file_cursor = (self.file_cursor + if back { n - 1 } else { 1 }) % n;
            }
            "home" => self.file_cursor = 0,
            "end" => self.file_cursor = n - 1,
            "right" if !imports => {
                self.file_menu = Some(true);
                self.file_cursor = 0;
            }
            "enter" | "space" if !e.is_held => {
                if let Some((_, action)) = rows.get(self.file_cursor) {
                    if let Some(action) = action {
                        self.file_menu = None;
                        self.act(*action, cx);
                    } else {
                        self.file_menu = Some(true);
                        self.file_cursor = 0;
                    }
                }
            }
            _ => return,
        }
        cx.notify();
    }

    fn file_dropdown(&self, imports: bool, cx: &Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let item = |label: &'static str, action, focused| {
            let button = div().id(label);
            #[cfg(all(test, feature = "ui-tests"))]
            let button = button.debug_selector(move || label.to_owned());
            start::highlight(button.border_1().border_color(rgb(PANEL)), focused)
                .accessible_name(label)
                .cursor_pointer()
                .px_2()
                .py_1()
                .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                .flex()
                .items_center()
                .gap_2()
                .child(ui::icon(match action {
                    New => "\u{e710}",
                    Open => "\u{e8e5}",
                    QuickLook => "\u{e7b3}",
                    Save | SaveAs => "\u{e74e}",
                    CloseTab => "\u{e711}",
                    Build
                    | OpenBuildWizard
                    | Tool(tools::Tool::ExportZip | tools::Tool::Archive(false)) => "\u{e898}",
                    _ => "\u{e8b5}",
                }))
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.file_menu = None;
                    s.act(action, cx);
                }))
        };
        let heading = |label: &'static str| {
            div()
                .px_2()
                .py_1()
                .text_color(rgb(MUTED))
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .items_center()
                .gap_2()
                .child(ui::icon(if label == "Project" {
                    "\u{e8b7}"
                } else {
                    "\u{e898}"
                }))
                .child(label)
        };
        let panel = |id: &'static str| {
            col()
                .id(id)
                .gap_0()
                .w(rems(218. / 16.))
                .bg(rgb(PANEL))
                .border_1()
                .border_color(rgb(ui::BORDER_STRONG))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let mut project = panel("project-menu").child(heading("Project"));
        for (i, (label, action)) in self.file_rows(false).into_iter().enumerate() {
            if let Some(action) = action {
                if matches!(action, Build | OpenBuildWizard) {
                    project = project.child(ui::divider()).child(heading("Export"));
                }
                project = project.child(item(label, action, !imports && self.file_cursor == i));
            } else {
                let trigger = div().id("third-party").border_1().border_color(rgb(PANEL));
                #[cfg(all(test, feature = "ui-tests"))]
                let trigger = trigger.debug_selector(|| "third-party".to_owned());
                let trigger = start::highlight(trigger, !imports && self.file_cursor == i)
                    .accessible_name(if imports { "Import submenu, expanded" } else { "Import submenu, Right to open" })
                    .px_2()
                    .py_1()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                    .when(imports, |d| d.bg(rgb(ui::BG_CONTROL)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(ui::icon("\u{e8b5}"))
                    .child(div().flex_1().child("Import"))
                    .child(ui::icon("\u{e76c}"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.file_menu = Some(!imports);
                        s.file_cursor = if imports { i } else { 0 };
                        cx.notify();
                    }));
                project = project.child(ui::divider()).child(
                    div().relative().child(trigger).when(imports, |d| {
                        let choices = self.file_rows(true).into_iter().enumerate();
                        d.child(
                            panel("import-menu")
                                .absolute()
                                .left(relative(1.))
                                .top_0()
                                .w(rems(252. / 16.))
                                .children(choices.filter_map(|(i, (label, a))| {
                                    a.map(|action| item(label, action, self.file_cursor == i))
                                })),
                        )
                    }),
                );
            }
        }
        div()
            .id("file-dismiss")
            .accessible_scope()
            .occlude()
            .absolute()
            .inset_0()
            .pt(px(33.))
            .pl_2()
            .text_xs()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.file_menu = None;
                    cx.notify();
                }),
            )
            .child(project)
    }

    fn button(label: &'static str, a: Action, primary: bool, cx: &Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let hint = match a {
            AutoClipping => "Check the current pose after selection or playback stops",
            Browser(wardrobe::Change::Variation(_, true)) => "Previous texture on this garment",
            Browser(wardrobe::Change::Variation(_, false)) => "Next texture on this garment",
            ReserveMarked => "Replace marked garments with blank slots and preserve their IDs",
            Tool(tools::Tool::Clear) => "Remove marks without changing the garments",
            Tool(tools::Tool::CleanGroup) => "Review exact copies in this duplicate group",
            Tool(tools::Tool::Merge) => {
                "Preview merging compatible marked models and their textures"
            }
            Tool(tools::Tool::MatchingModels) => {
                "Mark models matching the current garment in the same gender and slot"
            }
            Tool(tools::Tool::DuplicateGroups) => {
                "Review matching models from the latest project check"
            }
            Tool(tools::Tool::Group) => "Sort the entire project by group",
            Tool(tools::Tool::MarkOverflow) => "Mark garments with more than 26 textures",
            Tool(tools::Tool::SplitTextures) => {
                "Split marked or current garments into slots of up to 26 textures"
            }
            Tool(tools::Tool::LayerMarked) => "Toggle marked garments in the viewport",
            Tool(tools::Tool::SourceOriginals(_)) => {
                "Export from the marked garments or the current garment"
            }
            Browser(wardrobe::Change::Favourite) => "Toggle favourite on the current garment",
            Browser(wardrobe::Change::Collection) => "Filter by the current garment’s collection",
            Browser(wardrobe::Change::Size) => "Cycle thumbnail size",
            Browser(wardrobe::Change::Layout(wardrobe::Mode::Catalogue)) => {
                "Show garments on the default character"
            }
            Tool(tools::Tool::LayerPage(_)) => match label {
                "First" => "First page of outfit layers",
                "Last" => "Last page of outfit layers",
                "‹" => "Previous page of outfit layers",
                _ => "Next page of outfit layers",
            },
            Tool(tools::Tool::GameCapture) => {
                "Pin a local screenshot beside the live garment and enable game preview lighting"
            }
            Tool(tools::Tool::PinScene) => {
                "Freeze this garment and pose. Match the camera after orbit and zoom"
            }
            Tool(tools::Tool::Wipe) => {
                "Drag or press Shift+Left/Right to move the divider. Esc closes the comparison."
            }
            Tool(tools::Tool::GroundShadow) => {
                "Follow the feet in lit mode. Hidden during floor measurements."
            }
            Tool(tools::Tool::SkinLight(_)) => {
                "Adjust head, upper body and default leg and foot highlights. Game preview uses the original settings."
            }
            Tool(tools::Tool::Light(preview::lighting::LightingPreset::Game)) => {
                "Preview authored normal and specular maps under directional light. The game’s post-processing may differ."
            }
            GpuBudget => {
                "Use the Windows graphics budget automatically or select a fixed memory limit."
            }
            Tool(tools::Tool::KeepPreview) => "Pin this garment in the preview",
            Tool(tools::Tool::Deduplicate) => "Remove exact copies and keep all source files",
            Tool(tools::Tool::CleanAll) => {
                "Review identical models, combine compatible textures and keep original files"
            }
            Tool(tools::Tool::DuplicateFor(..)) => {
                "Switch between the original and the copy without changing your framing"
            }
            Tool(tools::Tool::RepairOne(_)) => {
                "Remove unmatched texture overrides from this garment"
            }
            Tool(tools::Tool::SplitOne(_)) => {
                "Split this garment into drawables of up to 26 textures"
            }
            Tool(tools::Tool::ReviewIssue(_)) => "Show the full issue and recommended steps",
            Tool(tools::Tool::ShowFinding(_)) => "Go to the affected garment or texture",
            Tool(tools::Tool::EditName) => "Rename garment",
            Tool(tools::Tool::CollectionName(tools::CollectionTarget::Current)) => {
                "Edit collection"
            }
            Tool(tools::Tool::Mark) => "Select for bulk edits and export",
            New => "Create a project   Ctrl+N",
            QuickLook => "Preview YDD models or YTD textures without a project",
            FromFiveM => "Create an editable project from a FiveM resource folder",
            CheckUpdate => "Show the current version and recheck your private update channel",
            ShowUpdate => "Verify the staged build and show its executable in Explorer",
            PreferUpdate(true) => "Use the verified private update on the next launch",
            PreferUpdate(false) => "Start the original version on the next launch",
            PrepareUpdate => {
                "Check a newer portable build against trusted checksums and keep a rollback copy"
            }
            RestoreBuild => {
                "Verify rollback.exe against trusted release checksums and restore to a new file"
            }
            ImportArchive => "Import clothing ZIPs or RPFs, or open one project ZIP",
            FromClothProject => "Import a complete grzy or Durty project",
            PickDurty => "Choose individual garments from a grzy or Durty project",
            Open => "Open a project   Ctrl+O",
            Save => "Save this project   Ctrl+S",
            RenameLook => "Change the filename of a saved look",
            DeleteLook => "Remove a saved look from this project",
            RemoveLookGap => "Remove a missing garment from a saved look",
            Undo => "Undo the last edit   Ctrl+Z",
            Redo => "Restore the last undone edit   Ctrl+Y",
            Build => "Build this project   Ctrl+B",
            Tool(tools::Tool::Start) => "Paint the selected YTD texture and save a new copy",
            Tool(tools::Tool::StartEmbedded) => "Paint the selected map inside the YDD model",
            Tool(tools::Tool::ListTextures(true)) => {
                "Browse textures stored inside this model without a separate YTD"
            }
            Tool(tools::Tool::ToggleSquareSnap) => {
                "Use 1024 after 1536 for square maps. Off uses half size, 768."
            }
            Tool(tools::Tool::OptimizeOne(_)) => "Preview smaller copies for this garment only",
            Tool(tools::Tool::OptimisePack) => {
                "Review disk and VRAM savings for all garments before linking DXT1 and DXT5 copies"
            }
            Tool(tools::Tool::ResizeIssue(_)) => "Resize this garment to its map warning limits",
            Tool(tools::Tool::BatchResources) => {
                "Preview smaller model and texture copies for the current selection"
            }
            Tool(tools::Tool::Embedded(true)) => {
                "Write a smaller YDD copy using the maximum texture size"
            }
            Tool(tools::Tool::Wire) => "Overlay triangle edges to inspect the mesh",
            Tool(tools::Tool::BrowseClips) => {
                "Search the loaded YCD or XML, or the bundled movements for this character"
            }
            Tool(tools::Tool::Playback) => "Play the loaded animation or start running",
            Tool(tools::Tool::SaveMotionPreset) => "Save this movement at the current frame",
            Tool(tools::Tool::BrowseMotionPresets) => "Search saved frames for this character",
            Tool(tools::Tool::OpenMotionPreset) => {
                "Restore a named movement at its saved frame, paused"
            }
            Tool(tools::Tool::SaveMotion(_)) => {
                "Save this clip and frame for this gender. Keeps a local copy of the imported dictionary."
            }
            Tool(tools::Tool::ResetMotion(_)) => {
                "Remove the local shortcut for this gender and restore the built-in pose"
            }
            Tool(tools::Tool::FittingPose(pose)) if pose.upper_body() => {
                "Inspect sleeves and seams with planted feet. Play clip to cycle through the movement."
            }
            Tool(tools::Tool::FittingPose(pose)) if pose.idle() => {
                "Stay in position while shifting weight and breathing. Press Play clip to start."
            }
            Tool(tools::Tool::FittingPose(_)) => {
                "Load the saved clip and frame for this gender, or use the built-in fitting pose"
            }
            Tool(tools::Tool::Compare) => {
                "Switch between original and edited texture. Painting pauses."
            }
            Tool(tools::Tool::Apply) => {
                "Choose a new file and assign the painted copy to this garment"
            }
            Tool(tools::Tool::Check) => {
                "Scan for issues. Ctrl+K → Verify project from disk rereads every file."
            }
            Tool(tools::Tool::MarkMapLimits) => {
                "Select garments that exceed the warning limits without changing files"
            }
            Commands => "Find any tool   Ctrl+K",
            Import => "Add clothing from a folder",
            RecoverFlags => "Add missing flags from matching FiveM models",
            RecoverShop => "Fill default shop values from matching FiveM models and textures",
            RecoverAudio => "Recover pending sounds from matching FiveM models",
            ReviewImport => "Check for matching models before importing",
            CameraSlot(_) => "Select this camera slot and recall its view if saved",
            Left => "Rotate left   ←",
            Right => "Rotate right   →",
            Up => "Tilt up",
            Down => "Tilt down",
            ZoomIn => "Zoom in   ·   Scroll up",
            ZoomOut => "Zoom out   ·   Scroll down",
            FitView | QuickFit => "Fit to window at the current angle (F)",
            Reset => "Reset rotation, zoom and position",
            Expand => "Toggle full preview   F10",
            Snapshot => "Export the current view as a PNG",
            ComparisonPng => "Save the displayed comparison at viewport resolution to a new PNG",
            TurntableGif => "Save one rotation as a looping 512 × 512 GIF",
            Flip => "Switch the garment between male and female",
            MovePrompt => "Move to a project position",
            Earlier => "Move this garment up one place",
            Later => "Move this garment down one place",
            ReserveTexture(true) => "Append a transparent variation",
            ReserveTexture(false) => {
                "Replace this variation with a transparent copy and keep its ID"
            }
            Detach => "Remove the selected texture from this garment",
            MoveTexture(from, to) if from > to => "Move this texture one place earlier",
            MoveTexture(..) => "Move this texture one place later",
            ToggleSection(ItemSection::Texture) => "Replace, detach or reorder textures",
            _ => "",
        };
        let glyph = match a {
            Tool(tools::Tool::RenameMarked | tools::Tool::RenameCurrentGroup) => Some("\u{e70f}"),
            Tool(tools::Tool::MarkMatches) => Some("\u{e762}"),
            Tool(tools::Tool::Clear) => Some("\u{e711}"),
            Tool(tools::Tool::LayerMarked) => Some("\u{e7b3}"),
            Tool(tools::Tool::Tag) => Some("\u{e710}"),
            Tool(tools::Tool::RemoveTag) => Some("\u{e738}"),
            Tool(tools::Tool::SetGroup) => Some("\u{e8b7}"),
            Tool(tools::Tool::MatchingModels) => Some("\u{e721}"),
            Tool(tools::Tool::Merge) => Some("\u{e8c8}"),
            ReserveMarked => Some("\u{e74d}"),
            Earlier => Some("\u{e74a}"),
            Later => Some("\u{e74b}"),
            MovePrompt => Some("\u{e7c2}"),
            DeleteLook | Tool(tools::Tool::RemoveBody(_)) => Some("\u{e74d}"),
            RenameLook
            | Tool(
                tools::Tool::CollectionName(_) | tools::Tool::Start | tools::Tool::EditTextureName,
            ) => Some("\u{e70f}"),
            Tool(tools::Tool::ShowFinding(_)) => Some("\u{e8a7}"),

            Tool(tools::Tool::Dds(_) | tools::Tool::PresetSave | tools::Tool::Report)
            | Snapshot
            | ComparisonPng => Some("\u{e898}"),
            Tool(tools::Tool::OutfitSection(0)) => Some("\u{e81e}"),
            Tool(tools::Tool::OutfitSection(2)) => Some("\u{e768}"),
            Tool(tools::Tool::OutfitSection(3)) => Some("\u{e9e9}"),
            Action::ToggleSection(ItemSection::Texture) => Some("\u{e712}"),
            Action::ImportOptions | Action::ToggleSection(_) => {
                Some(if primary { "\u{e70d}" } else { "\u{e76c}" })
            }
            Action::Tool(tools::Tool::EditName) => Some("\u{e70f}"),
            Action::ChangeAsset(pack::Asset::AddTexture) => Some("\u{e710}"),
            Action::ReloadProject | Action::Refresh => Some("\u{e72c}"),
            Action::Remove => Some("\u{e74d}"),
            Action::Duplicate => Some("\u{e8c8}"),
            Action::Setup(_) if primary => Some("\u{e73e}"),
            Action::Setup(_) => Some("\u{e739}"),
            Action::New | Action::NewFromSettings => Some("\u{e710}"),
            Action::FromGrzyFolder | Action::FromClothProject | Action::Import => Some("\u{e8b5}"),
            Action::QuickLook => Some("\u{e7b3}"),
            Action::PickDurty => Some("\u{e762}"),
            Action::FromFiveM => Some("\u{e8b7}"),
            Action::Open => Some("\u{e8e5}"),
            Action::ImportArchive => Some("\u{e7b8}"),
            Action::Resume => Some("\u{e81c}"),
            Action::Save => Some("\u{e74e}"),
            Action::Undo => Some("\u{e7a7}"),
            Action::Redo => Some("\u{e7a6}"),
            Action::Search | Action::Commands => Some("\u{e721}"),
            Action::Build => Some("\u{e898}"),
            Action::Tool(tools::Tool::Files) => Some("\u{e8e5}"),
            _ => None,
        };
        let danger = matches!(
            a,
            Action::Remove
                | Action::Detach
                | Action::ClearPhysics
                | Action::DeleteLook
                | Action::Tool(
                    tools::Tool::Layer(tools::LayerAction::Discard)
                        | tools::Tool::ClearEquip
                        | tools::Tool::MaskClear
                        | tools::Tool::DetachAlt
                        | tools::Tool::RemoveMakeup(_)
                )
        );
        let button = row().id(label);
        #[cfg(all(test, feature = "ui-tests"))]
        let button = button.debug_selector(|| label.to_owned());
        let compact = matches!(
            a,
            Earlier
                | Later
                | MovePrompt
                | RenameLook
                | DeleteLook
                | Tool(
                    tools::Tool::ShowFinding(_)
                        | tools::Tool::CollectionName(tools::CollectionTarget::Current)
                )
        ) || (label == "Rename" && glyph.is_some());
        let hint = if hint.is_empty() && compact {
            label
        } else {
            hint
        };
        button
            .accessible_name(if compact || label.trim().is_empty() { hint } else { label })
            .when(!hint.is_empty(), |d| {
                d.tooltip(move |_, cx| cx.new(|_| ButtonHint(hint.into())).into())
            })
            .when_some(glyph, |d, g| d.child(ui::icon(g)))
            .flex_none()
            .rounded(px(2.))
            .text_xs()
            .px(px(6.))
            .py(px(2.))
            .cursor_pointer()
            .border_1()
            .border_color(rgb(if primary {
                ui::BORDER_STRONG
            } else if danger {
                ui::DANGER_BORDER
            } else {
                ui::BORDER_SUBTLE
            }))
            .bg(rgb(if primary {
                ui::BG_CONTROL_HOVER
            } else if danger {
                ui::DANGER_BG
            } else {
                ui::BG_CONTROL
            }))
            .text_color(rgb(if primary {
                0xffffff
            } else if danger {
                ui::DANGER_TEXT
            } else {
                ui::TEXT_PRIMARY
            }))
            .hover(move |s| {
                s.bg(rgb(if primary {
                    ui::strong_hover()
                } else if danger {
                    ui::DANGER_HOVER
                } else {
                    ui::BG_CONTROL_HOVER
                }))
            })
            .when(!compact, |d| {
                d.child(if matches!(a, Action::Tool(tools::Tool::Sound(_))) {
                    let mut text = label.trim_start_matches("cloth_").replace('_', " ");
                    if let Some(first) = text.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    SharedString::from(text)
                } else {
                    SharedString::from(label)
                })
            })
            .on_click(cx.listener(move |s, _, _, cx| s.act(a, cx)))
    }
}
impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::Action::*;
        let line_height = ui::apply_text_scale(window);
        let (library_width, inspector_width) = self.sidebar_widths(window.viewport_size().width.into());
        self.refresh_tab_checks(cx);
        self.sync_fit_selection();
        if self.fit.poll_completion() {
            self.refresh_fit_preview();
        }
        if self.fit.running && self.fit.poll_timer.strong_count() == 0 {
            // Orbiting can render many frames during one poll interval.
            let ticket = Arc::new(());
            self.fit.poll_timer = Arc::downgrade(&ticket);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(80))
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.fit.running && s.fit.poll_timer.ptr_eq(&Arc::downgrade(&ticket)) {
                        drop(ticket);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        if !self.busy && self.message != self.notice.0 {
            let issue = self.tools.issue_cursor.is_some_and(|id| {
                if let Some(f) = self.tools.findings.get(id) {
                    self.message == f.detail || self.message == f.message()
                } else {
                    self.tools.warnings.get(id - self.tools.findings.len()) == Some(&self.message)
                }
            });
            let group_visible = self.tools.page == 5
                && !self.inspector_collapsed
                && !self.expanded
                && !self.tools.folded.contains("Duplicate review")
                && self.tools.duplicate_notice().as_ref() == Some(&self.message);
            self.notice = (
                self.message.clone(),
                !issue && !group_visible && !self.message.is_empty() && self.path.is_some(),
            );
            if self.notice.1 {
                let message = self.notice.0.clone();
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(5))
                        .await;
                    let _ = this.update(cx, |s, cx| {
                        if s.notice.0 == message {
                            s.notice.1 = false;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        #[cfg(windows)]
        {
            // Observe the live window, not the temporary document used while
            // a native dialog owns the editor. Keep startup warm on Welcome.
            let viewer = window.use_state(cx, |_, _| std::cell::Cell::new(false));
            let active = self.path.is_some() || self.quick.is_some();
            if !self.busy && viewer.read(cx).replace(active) != active {
                if active {
                    preview::worker::viewer_active();
                } else {
                    preview::worker::retire_when_idle();
                }
            }
        }
        #[cfg(windows)]
        if let Ok(mut pool) = self.presentation.try_lock() {
            let device = window.native_device();
            if pool.device != device {
                pool.frames.clear();
                pool.device = device;
            }
        }
        self.submit_selection(cx);
        let measuring = self.quick.is_none()
            && !self.busy
            && !self.tools.comparing
            && self.frame.is_some()
            && self.tools.comparison.is_none()
            && self.wardrobe.mode != wardrobe::Mode::Compare
            && (self.orbit.is_some() || self.tools.playing.is_some() || self.turntable.is_some());
        self.frame_rate.sample(measuring, std::time::Instant::now());
        if measuring && let Some(frame) = &self.frame {
            window.track_image_draw(frame, self.frame_rate.draws.clone());
        }
        // Start the latest coalesced drag while GPUI draws the accepted image.
        self.motion_frame_ready = false;
        // Submit redraws requested by layout changes or a newly visible tab.
        if let Some(job) = self.submit_camera(cx) {
            job.detach();
        }
        self.update_auto_clipping(cx);
        self.refresh_linked_pin(cx);
        // Atlas entries belong to this window across worker jobs and tab switches.
        let displayed = window.use_state(cx, |_, _| {
            std::cell::RefCell::new(Vec::<Arc<RenderImage>>::new())
        });
        let mut images: Vec<_> = self
            .frame
            .iter()
            .chain(self.tools.pinned.iter())
            .chain(self.tools.pinned_fit.iter())
            .chain(self.tools.placement.frame.iter())
            .chain(self.tools.embedded_preview.iter().map(|(_, _, image)| image))
            .cloned()
            .collect();
        if let Some(q) = &self.quick {
            images.push(q.frame.clone());
        }
        if let Some(frames) = self
            .pack_review
            .as_ref()
            .and_then(|r| r.comparison_images())
        {
            images.extend(frames.iter().cloned());
        }
        if let Some(pair) = &self.tools.comparison {
            images.extend(pair.images.iter().map(|(_, frame)| frame.clone()));
            if let Some((_, frame)) = &pair.difference {
                images.push(frame.clone());
            }
        }
        // Keep the last comparison pair resident in the window atlas. Dropping
        // either one forces GPUI to upload its pixels again on every A/B switch.
        // Only retain images already displayed, never pre-upload cached stills.
        // A different tab, eviction or a larger viewport releases them normally.
        let mut previous = displayed.read(cx).borrow_mut();
        for old in previous.drain(..) {
            if images.iter().any(|image| Arc::ptr_eq(image, &old)) {
                continue;
            }
            if self.selection_frames.iter().rev().take(2).any(|entry| {
                entry.key.size == self.panel_render_size && Arc::ptr_eq(&entry.image, &old)
            }) {
                images.push(old);
            } else {
                let _ = window.drop_image(old);
            }
        }
        *previous = images;
        drop(previous);
        let variations_cache = window.use_state(cx, |_, _| library_images::Cache::default());
        let comparisons = window.use_state(cx, |_, _| library_images::Cache::default());
        let thumbnails = window.use_state(cx, |_, _| library_images::Cache::default());
        let list = window.use_state(cx, |_, _| {
            (
                UniformListScrollHandle::default(),
                std::cell::Cell::new(None::<usize>),
            )
        });
        let scroll = list.read(cx).0.clone();
        // The busy screen temporarily replaces the inspector during saves.
        // Keep its GPUI handle on the window thread across that replacement.
        let mut inspector_paging = None;
        let inspector_state = window.use_state(cx, |_, _| {
            std::cell::RefCell::new(None::<(Option<PathBuf>, usize, (u8, bool), ScrollHandle)>)
        });
        let focus = self.start_focus;
        let start_scroll = window.use_state(cx, |_, _| start::StartScroll::default());
        let start_scroll = start_scroll.read(cx).clone();
        let home_count = start::START.len();
        let commands_index = home_count
            + self.recents.len()
            + usize::from(self.recents.is_empty() && self.recent.is_some());
        let recent_list =
            if self.path.is_none() && !self.recents.is_empty() {
                Some(ui::section_card("Recent projects").children(
                    self.recents.iter().enumerate().map(|(i, path)| {
                        let full = path.display().to_string();
                        div()
                            .id(("recent-project", i))
                            .accessible_name(format!("Recent project, {full}"))
                            .accessible_focused(focus == Some(home_count + i))
                            .child(start_scroll.marker(home_count + i))
                            .tooltip(move |_, cx| cx.new(|_| AssetHint(full.clone())).into())
                            .rounded_md()
                            .px_3()
                            .py_2()
                            .cursor_pointer()
                            .bg(rgb(ui::BG_PANEL))
                            .border_1()
                            .border_color(rgb(if focus == Some(home_count + i) {
                                ui::FOCUS_RING
                            } else {
                                ui::BORDER_SUBTLE
                            }))
                            .hover(|d| d.bg(rgb(ui::BG_CONTROL)))
                            .child(
                                row()
                                    .gap_2()
                                    .when_some(
                                        wardrobe::Wardrobe::path(path)
                                            .map(|p| p.with_extension("png"))
                                            .filter(|p| p.is_file()),
                                        |r, file| {
                                            r.child(
                                                img(file)
                                                    .size(px(38.))
                                                    .bg(rgb(0x45484d))
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                        },
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .max_w(px(350.))
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(ui::TEXT_PRIMARY))
                                            .child(filename(&path.to_string_lossy())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(ui::TEXT_MUTED))
                                            .truncate()
                                            .text_ellipsis_start()
                                            .min_w_0()
                                            .flex_1()
                                            .child(
                                                path.parent()
                                                    .map(|p| p.display().to_string())
                                                    .unwrap_or_default(),
                                            ),
                                    ),
                            )
                            .when(focus == Some(home_count + i), |d| {
                                d.bg(rgb(ui::ACCENT_SOFT))
                            })
                            .on_click(cx.listener(move |s, _, _, cx| s.act(Recent(i), cx)))
                    }),
                ))
            } else {
                None
            };
        let slot_menu = self.slot_picker_open.then(|| {
            let page = category_page(window.viewport_size().height);
            (page, review_scroll(window, cx, page, self.slot_cursor))
        });
        let btn = |label, a, primary| Self::button(label, a, primary, cx);
        let n = self.p.items.len();
        let (health_errors, health_warnings) = self.health_counts();
        let reviewing = self.port_review.is_some() || self.shop_review.is_some()
            || self.changes.is_some() || self.details.is_some() || self.durty_picker.is_some()
            || self.review.is_some();
        let editing = self.tools.editor.is_some() || self.tools.label.is_some();
        let file_button = ui::styled_button("file-menu", "File ▾", ui::BtnStyle::Ghost)
            .accessible_name("File")
            .when(self.file_menu.is_none() && self.keyboard_region.is_none() && self.palette.is_none(), |d| {
                d.tooltip(|_, cx| cx.new(|_| ButtonHint("File menu   Alt+F".into())).into())
            });
        #[cfg(all(test, feature = "ui-tests"))]
        let file_button = file_button.debug_selector(|| "file-menu".to_owned());
        let project_title = self.path.as_ref().map(|p| {
            let name = if self.p.details.title.is_empty() {
                p.file_stem().unwrap_or_default().to_string_lossy()
            } else {
                std::borrow::Cow::Borrowed(self.p.details.title.as_str())
            };
            let state = match (self.dirty, self.tools.makeup_dirty) {
                (true, true) => "  • Project and makeup unsaved",
                (true, false) => "  • Unsaved",
                (false, true) => "  • Makeup unsaved",
                _ => "",
            };
            format!("{name}{state}")
        });
        let mut bar = row()
            .overflow_hidden()
            .when(!reviewing && !self.busy && !editing, |d| d.child(file_button.on_click(cx.listener(|s, _, _, cx| {
                s.file_menu = Some(false);
                s.file_cursor = 0;
                cx.notify();
            }))))
            .px_2()
            .py(px(3.))
            .gap_1()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(ui::BORDER_SUBTLE))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(ui::TEXT_PRIMARY))
                    .child("vClothTool"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(ui::TEXT_MUTED))
                    .when_some(project_title, |title, name| {
                        title.accessible_name(format!("Project, {name}"))
                            .child(format!("  /  {name}"))
                    }),
            );
        if !reviewing && !editing && !self.busy && let Some((label, tone)) = self.update_status.badge() {
            let hint = if matches!(self.update_status, UpdateStatus::Ready) {
                "Check update details. Use Ctrl+K to show the staged update or select a startup version."
            } else {
                "Check the private update again and show details"
            };
            bar = bar.child(
                start::highlight(
                    div()
                        .id("private-update-status")
                        .accessible_name(label)
                        .flex_none()
                        .border_1()
                        .border_color(rgb(ui::BG_PANEL))
                        .cursor_pointer()
                        .child(ui::badge(label, tone))
                        .tooltip(move |_, cx| cx.new(|_| ButtonHint(hint.into())).into()),
                    self.path.is_none() && focus == Some(commands_index + 2),
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(CheckUpdate, cx))),
            );
        }
        if self.path.is_none() && !self.busy && !reviewing {
            bar = bar
                .child(
                    start::highlight(
                        ui::styled_button(
                            "start-commands",
                            "Commands  F1 / Ctrl+K",
                            ui::BtnStyle::Ghost,
                        ).accessible_name("Commands"),
                        focus == Some(commands_index),
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.act(Commands, cx))),
                )
                .child(
                    start::highlight(
                        ui::styled_button("start-settings", "⚙  Settings", ui::BtnStyle::Ghost)
                            .accessible_name("Settings"),
                        focus == Some(commands_index + 1),
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.act(OpenSettings, cx))),
                );
        }
        let body = if self.busy {
            div()
                .flex_1()
                .min_h_0()
                .bg(rgb(ui::BG_CANVAS))
                .flex()
                .items_center()
                .justify_center()
                .when_some(self.frame.clone(), |d, frame| {
                    d.child(img(frame).size_full().object_fit(ObjectFit::Contain))
                })
        } else if let Some(review) = &self.port_review {
            review.panel(window, cx)
        } else if let Some(review) = &self.shop_review {
            review.panel(&self.p.items, window, cx)
        } else if let Some(changes) = &self.changes {
            changes.panel(window, cx)
        } else if self.details.is_some() {
            self.details_panel(window, cx)
        } else if self.durty_picker.is_some() {
            self.durty_panel(window, cx)
        } else if self.review.is_some() {
            let scroll = window
                .use_state(cx, |_, _| UniformListScrollHandle::default())
                .read(cx)
                .clone();
            self.import_panel(&scroll, cx)
        } else if self.tools.tattoo_open {
            self.submit_placement(cx);
            let (form, designs) = window
                .use_state(cx, |_, _| (ScrollHandle::default(), UniformListScrollHandle::default()))
                .read(cx)
                .clone();
            inspector_paging = Some(form.clone());
            self.tattoo_panel(&form, &designs, cx)
        } else if let Some(quick) = &self.quick {
            quick.panel(
                if self.tools.mesh_cursor.is_some() { &self.message } else { &self.renderer.status },
                self.renderer.backdrop, self.tools.mesh_cursor, cx,
            )
        } else if self.path.is_some() && self.p.items.is_empty() && self.tools.catalog.is_some() {
            self.empty_catalog_panel(window, cx)
        } else if self.path.is_none() {
            let hero_card = |id: &'static str,
                             title: &'static str,
                             desc: &'static str,
                             shortcut: &'static str,
                             action: Action,
                             primary: bool,
                             index: usize| {
                let focused = focus == Some(index);
                let card = div().id(id);
                #[cfg(all(test, feature = "ui-tests"))]
                let card = card.debug_selector(|| title.to_owned());
                card.accessible_name(title)
                    .accessible_focused(focused)
                    .child(start_scroll.marker(index))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_4()
                    .rounded_xl()
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(if focused {
                        ui::FOCUS_RING
                    } else if primary {
                        ui::BORDER_STRONG
                    } else {
                        ui::BORDER_SUBTLE
                    }))
                    .bg(rgb(if focused {
                        ui::BG_CONTROL_HOVER
                    } else if primary {
                        ui::ACCENT_SOFT
                    } else {
                        ui::BG_CARD
                    }))
                    .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                    .child(title),
                            )
                            .when(!shortcut.is_empty(), |r| r.child(ui::kbd(shortcut).accessible_name(shortcut))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(if primary {
                                ui::TEXT_PRIMARY
                            } else {
                                ui::TEXT_MUTED
                            }))
                            .accessible_name(desc)
                            .child(desc),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.act(action, cx)))
            };
            let hero = row()
                .w_full()
                .gap_3()
                .items_stretch()
                .child(hero_card(
                    "hero-new",
                    start::START[0].0,
                    "Save a .vcloth project, then add loose clothing files. The filename sets your resource name.",
                    "Ctrl+N",
                    start::START[0].1,
                    true,
                    0,
                ))
                .child(hero_card(
                    "hero-open",
                    start::START[1].0,
                    "Continue working on an existing .vcloth project file.",
                    "Ctrl+O",
                    start::START[1].1,
                    false,
                    1,
                ))
                .child(hero_card(
                    "hero-quick",
                    start::START[2].0,
                    "Inspect one .ydd model, .ytd textures or both without creating a project.",
                    "",
                    start::START[2].1,
                    false,
                    2,
                ));
            let import_action = |index: usize| {
                let (label, action) = start::START[index];
                start::highlight(btn(label, action, false), focus == Some(index))
                    .child(start_scroll.marker(index))
            };
            let import_card = ui::section_card("Import from another tool or server")
                .child(note(
                    "Open a whole project or choose individual garments from a Durty project.",
                ))
                .child(
                    row()
                        .gap_2()
                        .children((3..6).map(|i| import_action(i).flex_1().justify_center())),
                )
                .child(import_action(6));
            let dropzone = div()
                .w_full()
                .px_4()
                .py_3()
                .rounded_lg()
                .border_1()
                .border_color(rgb(ui::BORDER_STRONG))
                .bg(rgb(ui::BG_PANEL))
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(ui::TEXT_MUTED))
                        .child("Drop a project, FiveM resource or archive here. Loose .ydd and .ytd files open in Quick preview."),
                );
            col().flex_1().min_h_0().child(
                col()
                    .id("start-scroll").track_scroll(&start_scroll.handle)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .items_center()
                    .child(
                        col()
                            .flex_none()
                            .my_auto()
                            .py_3()
                            .w_full()
                            .max_w(px(740.))
                            .gap_2()
                            .child(
                                col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_3xl()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(ui::TEXT_PRIMARY))
                                            .child("Clothing Studio"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(ui::TEXT_MUTED))
                                            .child("Create a clothing pack, open a saved project or preview a file."),
                                    ),
                            )
                            .child(hero)
                            .child(import_card)

                            .child(dropzone)
                            .when(self.recent.is_some() && self.recents.is_empty(), |d| {
                                d.child(start::highlight(
                                    btn("Resume last project", Resume, false)
                                        .child(start_scroll.marker(home_count)),
                                    focus == Some(home_count),
                                ))
                            })
                            .when_some(recent_list, |d, list| d.child(list)),
                    ),
            )
        } else {
            let issues = Tool(tools::Tool::Page(2));
            let (health_label, tone, health_action): (SharedString, _, _) =
                if self.tools.check_job.is_some() {
                    ("Checking…".into(), ui::Tone::Neutral, issues)
                } else if health_errors > 0 {
                    let plural = if health_errors == 1 { "" } else { "s" };
                    (format!("{health_errors} error{plural}").into(), ui::Tone::Danger, issues)
                } else if self.tools.error_count.is_none() {
                    let label = if self.tools.stale_check {
                        "Changes since last check · F8"
                    } else {
                        "Full check pending · F8"
                    };
                    (label.into(), ui::Tone::Warning, issues)
                } else if health_warnings > 0 {
                    let plural = if health_warnings == 1 { "" } else { "s" };
                    (format!("{health_warnings} warning{plural}").into(), ui::Tone::Warning, issues)
                } else {
                    ("Checked · F8".into(), ui::Tone::Success, Tool(tools::Tool::Check))
                };
            let health_pill = div()
                .id("top-health-pill")
                .accessible_name(health_label.clone())
                .cursor_pointer()
                .child(ui::badge(health_label, tone))
                .on_click(cx.listener(move |s, _, _, cx| s.act(health_action, cx)));
            // Outfit edits already changed the library on disk, but a
            // manual save also checkpoints their undo and redo history.
            let can_save = self.dirty
                || self.path.is_none()
                || self
                    .undo
                    .iter()
                    .chain(&self.redo)
                    .any(|entry| entry.snapshot().is_none());
            let can_undo = !self.undo.is_empty();
            let can_redo = !self.redo.is_empty();
            let narrow = window.viewport_size().width < px(1280.);
            bar = if let Some(editor) = &self.tools.editor {
                bar.child(note("Texture editor"))
                    .child(btn("Save layers", Tool(tools::Tool::SaveStack), false))
                    .child(if editor.layers().is_empty() {
                        btn("Back to textures · Esc", Tool(tools::Tool::Cancel), false)
                    } else {
                        btn("Apply to copy…", Tool(tools::Tool::Apply), true)
                    })
            } else if self.tools.label.is_some() {
                bar.child(note("Editing garment name · Enter to apply · Esc to cancel"))
            } else {
                bar
                .when(!narrow, |b| {
                    b.child({
                        let button = ui::styled_button("top-new", "New", ui::BtnStyle::Ghost);
                        #[cfg(all(test, feature = "ui-tests"))]
                        let button = button.debug_selector(|| "New".to_owned());
                        button.on_click(cx.listener(|s, _, _, cx| s.act(New, cx)))
                    })
                    .child(
                        ui::styled_button("top-open", "Open", ui::BtnStyle::Ghost)
                            .on_click(cx.listener(|s, _, _, cx| s.act(Open, cx))),
                    )
                })
                .child(
                    ui::styled_button_enabled("top-save", "Save", ui::BtnStyle::Ghost, can_save)
                        .when(can_save, |b| {
                            b.on_click(cx.listener(|s, _, _, cx| s.act(Save, cx)))
                        }),
                )
                .when(!narrow, |b| {
                    b.child(ui::vdivider())
                        .child(
                            ui::styled_button_enabled(
                                "top-undo",
                                "Undo",
                                ui::BtnStyle::Ghost,
                                can_undo,
                            )
                            .when(can_undo, |b| {
                                b.on_click(cx.listener(|s, _, _, cx| s.act(Undo, cx)))
                            }),
                        )
                        .child(
                            ui::styled_button_enabled(
                                "top-redo",
                                "Redo",
                                ui::BtnStyle::Ghost,
                                can_redo,
                            )
                            .when(can_redo, |b| {
                                b.on_click(cx.listener(|s, _, _, cx| s.act(Redo, cx)))
                            }),
                        )
                        .child(ui::vdivider())
                })
                .when(n > 0, |b| b.child(health_pill))
                .child(
                    ui::styled_button(
                        "top-tools-menu",
                        if self.tools_menu_open {
                            "Tools ▴"
                        } else {
                            "Tools ▾"
                        },
                        if self.tools_menu_open {
                            ui::BtnStyle::Chip(true)
                        } else {
                            ui::BtnStyle::Ghost
                        },
                    )
                    .accessible_name(if self.tools_menu_open { "Tools, expanded" } else { "Tools, collapsed" })
                    .on_click(cx.listener(|s, _, _, cx| s.act(ToggleToolsMenu, cx))),
                )
                .child(
                    ui::styled_button("top-settings", "Settings", ui::BtnStyle::Ghost)
                        .on_click(cx.listener(|s, _, _, cx| s.act(OpenSettings, cx))),
                )
                .child(
                    ui::styled_button(
                        "top-commands",
                        if window.viewport_size().width < px(1240.) {
                            "Commands"
                        } else {
                            "Commands  Ctrl+K"
                        },
                        ui::BtnStyle::Ghost,
                    )
                    .accessible_name("Commands")
                    .on_click(cx.listener(|s, _, _, cx| s.act(Commands, cx))),
                )
            };
            if n > 0 && !editing {
                bar = bar.child(
                    ui::styled_button("top-build-wizard", "Build pack", ui::BtnStyle::Primary)
                        .on_click(cx.listener(|s, _, _, cx| s.act(OpenBuildWizard, cx))),
                );
            }
            if n == 0 {
                let mut index = self.setup_mode_count();
                let mut sbtn = |label, a, primary| {
                    let button = start::highlight(btn(label, a, primary), focus == Some(index))
                        .child(start_scroll.marker(index));
                    index += 1;
                    button
                };
                let mode_card = |label: &'static str,
                                 desc: &'static str,
                                 choice: SetupChoice,
                                 selected: bool| {
                    div()
                        .id(label)
                        .accessible_name(format!("{label}. {}{desc}", if selected { "Selected. " } else { "" }))
                        .accessible_focused(focus == Some(choice as usize))
                        .child(start_scroll.marker(choice as usize))
                        .w_full()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_3()
                        .rounded_lg()
                        .cursor_pointer()
                        .border_1()
                        .border_color(rgb(if focus == Some(choice as usize) {
                            ui::TEXT_PRIMARY
                        } else if selected {
                            ui::BORDER_STRONG
                        } else {
                            ui::BORDER_SUBTLE
                        }))
                        .bg(rgb(if selected {
                            ui::ACCENT_SOFT
                        } else {
                            ui::BG_PANEL
                        }))
                        .hover(move |d| {
                            d.bg(rgb(if selected {
                                ui::ACCENT_SOFT
                            } else {
                                ui::BG_CONTROL_HOVER
                            }))
                        })
                        .child(
                            row()
                                .justify_between()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(ui::TEXT_PRIMARY))
                                        .child(label),
                                )
                                .when(selected, |r| {
                                    r.child(ui::badge("Selected", ui::Tone::Accent))
                                }),
                        )
                        .child(div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(desc))
                        .on_click(cx.listener(move |s, _, _, cx| s.act(Setup(choice), cx)))
                };
                let mut setup = col()
                    .w_full().max_w(px(640.))
                    .gap_4()
                    .child(
                        col()
                            .gap_1()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                    .child(if !self.p.makeup.is_empty() {
                                        "Makeup and overlays"
                                    } else if self.p.tattoos.is_empty() {
                                        "Set up your clothing pack"
                                    } else {
                                        "Tattoo project"
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(ui::TEXT_MUTED))
                                    .child(if self.p.tattoos.is_empty() && self.p.makeup.is_empty() {
                                        "Choose a mode before importing. Keep each .ydd model and its matching .ytd textures together."
                                    } else {
                                        "You can build artwork on its own or add clothing to the same resource."
                                    }),
                            ),
                    )
                    .when(self.setup_mode_count() > 0, |d| {
                        d.child(
                            ui::section_card("Step 1 · add new clothes or replace existing ones?").child(
                                col()
                                    .gap_2()
                                    .items_stretch()
                                    .child(mode_card(
                                        "Add-on",
                                        "Adds brand-new clothing slots. Best for most FiveM servers.",
                                        SetupChoice::Addon,
                                        SetupChoice::Addon.selected(&self.p),
                                    ))
                                    .child(mode_card(
                                        "Add-on with stable IDs",
                                        "Keeps other slot numbers when you delete clothing. New imports reuse the free slots.",
                                        SetupChoice::Stable,
                                        SetupChoice::Stable.selected(&self.p),
                                    ))
                                    .child(mode_card(
                                        "Replacement",
                                        "Replaces vanilla GTA clothing using the IDs in your filenames.",
                                        SetupChoice::Replacement,
                                        SetupChoice::Replacement.selected(&self.p),
                                    )),
                            ),
                        )
                    })
                    .child(
                        ui::section_card(if self.p.tattoos.is_empty() && self.p.makeup.is_empty() {"Step 2 · add your clothing files"} else {"Add clothing · optional"})
                            .child(
                                row()
                                    .justify_between()
                                    .child(
                                        col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                                    .child("Default gender"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(ui::TEXT_MUTED))
                                                    .child("Only for files without a gender prefix in the name or folder."),
                                            ),
                                    )
                                    .child(
                                        row()
                                            .gap_1()
                                            .child(sbtn("Male", Gender(false), !self.p.female)
                                                .accessible_name(if self.p.female { "Default gender, male" } else { "Default gender, male, selected" })
                                                .when(!self.p.female, |b| b.child(ui::icon("\u{e73e}"))))
                                            .child(sbtn("Female", Gender(true), self.p.female)
                                                .accessible_name(if self.p.female { "Default gender, female, selected" } else { "Default gender, female" })
                                                .when(self.p.female, |b| b.child(ui::icon("\u{e73e}")))),
                                    ),
                            )
                            .child(ui::divider())
                            .child(
                                row()
                                    .gap_2()
                                    .child(sbtn("Import folder", Import, true)).child(sbtn("Review folder",ReviewImport,false))
                                    .child(sbtn("Choose files", Tool(tools::Tool::Files), false)),
                            )
                            .child(note("Review folder lets you check duplicates and gender assignments before importing."))
                            .child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(ui::BG_PANEL))
                                    .border_1()
                                    .border_color(rgb(ui::BORDER_SUBTLE))
                                    .text_xs()
                                    .text_color(rgb(ui::TEXT_MUTED))
                                    .child(if self.p.link_assets {
                                        "Drop files here. Linked assets still need their original files after saving."
                                    } else {
                                        "Drop files here. Save to copy loose assets into your project."
                                    }),
                            ),
                    );
                let count = self.p.makeup.len();
                if count > 0 {
                    let k = self.tools.makeup_index.min(count - 1);
                    let slot = self.p.makeup.keys().nth(k).unwrap();
                    setup = setup.child(
                        ui::section_card("Makeup slots").child(
                            row()
                                .gap_2()
                                .when(count > 1, |r| {
                                    r.child(sbtn(
                                        "‹",
                                        Tool(tools::Tool::MakeupIndex((k + count - 1) % count)),
                                        false,
                                    ).accessible_name("Previous makeup slot"))
                                    .child(format!("{} / {count}", k + 1))
                                    .child(sbtn(
                                        "›",
                                        Tool(tools::Tool::MakeupIndex((k + 1) % count)),
                                        false,
                                    ).accessible_name("Next makeup slot"))
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .child(slot.clone()),
                                )
                                .child(sbtn(
                                    "Replace YTD",
                                    Tool(tools::Tool::ReplaceMakeup(k)),
                                    false,
                                ).accessible_name(format!("Replace YTD for makeup slot {slot}")))
                                .child(sbtn("Build", Tool(tools::Tool::BuildMakeup(k)), false)
                                    .accessible_name(format!("Build makeup slot {slot}")))
                                .child(sbtn("Remove", Tool(tools::Tool::RemoveMakeup(k)), false)
                                    .accessible_name(format!("Remove makeup slot {slot}"))),
                        ),
                    );
                }
                if !self.p.tattoos.is_empty() || count > 0 {
                    setup = setup.child(
                        row()
                            .gap_2()
                            .child(sbtn("Build resource", Build, true))
                            .child(sbtn(
                                "Project ZIP",
                                Tool(tools::Tool::Archive(false)),
                                false,
                            ))
                            .child(sbtn("Resource ZIP", Tool(tools::Tool::ExportZip), false)),
                    ).child(note("Build creates a deployable folder. Project ZIP keeps the editable project. Resource ZIP packages the build for deployment."));
                }
                setup = setup.child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .children(start::SETUP_TOOLS.map(|(label, action)| sbtn(label, action, false))),
                );
                col().flex_1().min_h_0().child(
                    col()
                        .id("setup-scroll")
                        .track_scroll(&start_scroll.handle)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .items_center()
                        .child(div().flex_none().w_full().max_w(px(640.)).my_auto().py_4().child(setup)),
                )
            } else {
                let visible = self.filtered_rows();
                let total_issues = if self.issues_only {
                    visible.as_ref().map_or(0, |rows| rows.len())
                } else if visible.is_some() && self.library_health().affected > 0 {
                    self.issues_for(visible.clone()).len()
                } else {
                    self.tools.issue_rows = None;
                    self.library_health().affected
                };
                let rows_model = if self.wardrobe.mode == wardrobe::Mode::List {
                    self.library_rows(visible.as_ref())
                } else {
                    Arc::new(Vec::new())
                };
                let i = &self.p.items[self.index];
                let inspector_scroll = {
                    let mut state = inspector_state.read(cx).borrow_mut();
                    let section = (self.tools.page, self.fit.open && self.tools.page == 3);
                    if state.as_ref().is_none_or(|(path, tab, page, _)| {
                        path != &self.path || *tab != self.active || *page != section
                    }) {
                        *state = Some((
                            self.path.clone(),
                            self.active,
                            section,
                            ScrollHandle::default(),
                        ));
                    }
                    state.as_ref().unwrap().3.clone()
                };
                let grid = self.wardrobe.mode != wardrobe::Mode::List;
                let columns = self.wardrobe.columns(library_width);
                let active = if grid {
                    visible
                        .as_ref()
                        .map_or(Some(self.index), |rows| {
                            self.wardrobe.row_position(rows, self.index)
                        })
                        .map(|j| j / columns)
                } else {
                    self.library_position(self.index)
                };
                if list.read(cx).1.replace(active) != active
                    && let Some(row) = active
                {
                    scroll.scroll_to_item(row, ScrollStrategy::Center)
                }
                let visible_count = visible.as_ref().map_or(n, |rows| rows.len());
                let q_female = self.query.as_ref().and_then(|q| q.female);
                let q_props = self.query.as_ref().and_then(|q| q.props);
                let q_slot = self.query.as_ref().and_then(|q| q.slot);
                let q_text = self
                    .query
                    .as_ref()
                    .map(|q| q.text.as_str())
                    .unwrap_or_default();
                let search_active = self.query.as_ref().is_some_and(|q| q.editing);
                let library_focus = self.library_keyboard_active();
                let library_disabled = self.library_disabled();
                let has_any_filter = self.tools.marked_rows.is_some()
                    || self.wardrobe.has_filter()
                    || !q_text.is_empty()
                    || q_female.is_some()
                    || q_props.is_some()
                    || q_slot.is_some()
                    || self.issues_only;

                let library = col()
                    .bg(rgb(PANEL))
                    .w(px(library_width))
                    .flex_none()
                    .p_1().gap_1()
                    .child(
                        row().flex_wrap()
                            .justify_between()
                            .child(
                                row()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(ui::TEXT_PRIMARY))
                                            .child("Clothing"),
                                    ),
                            )
                            .child(
                                row()
                                    .gap_1()
                                    .child(
                                        ui::styled_button(
                                            "lib-folder-mode",
                                            if self.group_by_category { "Folders" } else { "Flat" },
                                            ui::BtnStyle::Chip(self.group_by_category),
                                        )
                                        .accessible_name("Group garments by category")
                                        .accessible_checked(self.group_by_category)
                                        .accessible_disabled(editing)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.act(ToggleFolderView, cx)
                                        })),
                                    )
                                    .child(
                                        ui::styled_button("lib-import", "+ Import", ui::BtnStyle::Secondary)
                                            .accessible_name("Import clothing folder")
                                            .accessible_disabled(library_disabled)
                                            .on_click(cx.listener(|s, _, _, cx| s.act(Import, cx))),
                                    )
                                    .child(
                                        ui::styled_button(
                                            "lib-import-opts",
                                            "▾",
                                            ui::BtnStyle::Chip(self.import_options),
                                        )
                                        .accessible_name("Import options")
                                        .accessible_checked(self.import_options)
                                        .accessible_disabled(editing)
                                        .on_click(cx.listener(|s, _, _, cx| s.act(ImportOptions, cx))),
                                    )
                                    .child(
                                        ui::styled_button("lib-collapse", "◂", ui::BtnStyle::Ghost)
                                            .accessible_name("Collapse library")
                                            .accessible_disabled(editing)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.act(ToggleSidebar(true), cx)
                                            })),
                                    ),
                            ),
                    )
                    .when_some(self.subfolder_draft.as_ref(), |d, (slot, input)| {
                        d.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(rgb(ui::ACCENT_SOFT))
                                .border_1()
                                .border_color(rgb(ui::BORDER_STRONG))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(ui::TEXT_PRIMARY))
                                        .child(format!("New subfolder in {} ({slot})", slot_name(slot))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(ui::BG_INPUT))
                                        .border_1()
                                        .border_color(rgb(ui::BORDER_STRONG))
                                        .id("subfolder-name")
                                        .accessible_name(format!("New subfolder in {}", slot_name(slot)))
                                        .accessible_value(input.text.clone())
                                        .accessible_focused(library_focus)
                                        .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                                            if let Some((_, input)) = &mut s.subfolder_draft {
                                                input.clear();
                                                input.insert_str(text.as_str());
                                                cx.notify();
                                            }
                                        }))
                                        .child(input.render("Subfolder name…", true, cx, |s| s.subfolder_draft.as_mut().map(|(_, input)| input))),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(ui::TEXT_MUTED))
                                        .child("Enter assigns checked/active garment · Esc cancels"),
                                ),
                        )
                    })
                    .when(self.import_options, |d| {
                        d.child(
                            ui::section_card("Import options").child(div().text_xs().child("Fallback applies only when files and folders do not specify gender."))
                                .child(
                                    row()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(ui::TEXT_MUTED))
                                                .child("Fallback gender"),
                                        )
                                        .child(
                                            row()
                                                .gap_1()
                                                .child(
                                                    ui::styled_button(
                                                        "imp-male",
                                                        "Male",
                                                        ui::BtnStyle::Chip(!self.p.female),
                                                    )
                                                    .accessible_name(if self.p.female { "Fallback gender male" } else { "Fallback gender male, selected" })
                                                    .accessible_disabled(library_disabled)
                                                    .on_click(cx.listener(|s, _, _, cx| {
                                                        s.act(Gender(false), cx)
                                                    })),
                                                )
                                                .child(
                                                    ui::styled_button(
                                                        "imp-female",
                                                        "Female",
                                                        ui::BtnStyle::Chip(self.p.female),
                                                    )
                                                    .accessible_name(if self.p.female { "Fallback gender female, selected" } else { "Fallback gender female" })
                                                    .accessible_disabled(library_disabled)
                                                    .on_click(cx.listener(|s, _, _, cx| {
                                                        s.act(Gender(true), cx)
                                                    })),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_1()
                                        .child(btn("Choose files", Tool(tools::Tool::Files), false))
                                        .child(btn("Review folder", ReviewImport, false))
                                        .child(btn("Merge projects", MergeProject, false)),
                                )
                                .child(note("Review folder checks duplicates and gender before import.")),
                        )
                    })
                    .child(
                        div()
                            .id("library-search-box")
                            .accessible_name("Search garments")
                            .accessible_value(q_text.to_owned())
                            .accessible_disabled(!self.library_accepts_input() || self.subfolder_draft.is_some())
                            .on_accessible_selection(cx.listener(|s, &(anchor, cursor): &(usize, usize), _, cx| {
                                if s.focus_library_search(cx) {
                                    s.search_input.select(anchor, cursor);
                                }
                            }))
                            .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                                if !s.focus_library_search(cx) { return; }
                                if let Some(q) = s.query.as_mut().filter(|q| q.editing) {
                                    s.search_input.clear();
                                    s.search_input.insert_str(text.as_str());
                                    if q.text != s.search_input.text {
                                        q.change(|value| value.clone_from(&s.search_input.text));
                                    }
                                    cx.notify();
                                }
                            }))
                            .accessible_focused(search_active && library_focus && !self.slot_picker_open && self.subfolder_draft.is_none())
                            .tooltip(|_, cx| cx.new(|_| ButtonHint("Search names or tags. Use double quotes for an exact filename, including spaces.".into())).into())
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py(px(6.))
                            .rounded_md()
                            .cursor_pointer()
                            .bg(rgb(ui::BG_INPUT))
                            .border_1()
                            .border_color(rgb(if search_active {
                                ui::FOCUS_RING
                            } else {
                                ui::BORDER_SUBTLE
                            }))
                            .child(
                                div()
                                    .font_family("Segoe MDL2 Assets")
                                    .text_xs()
                                    .text_color(rgb(ui::TEXT_DIM))
                                    .child("\u{e721}"),
                            )
                            .child({
                                let mut display = self.search_input.clone();
                                if display.text != q_text {
                                    display.set_text(q_text);
                                }
                                display.render(
                                    if search_active {
                                        "Type to search…"
                                    } else {
                                        "Search garments · Ctrl+F"
                                    },
                                    search_active && library_focus && self.subfolder_draft.is_none() && !self.slot_picker_open,
                                    cx, |s| Some(&mut s.search_input),
                                )
                            })
                            .child(ui::badge(if visible_count == n {
                                n.to_string()
                            } else {
                                format!("{visible_count}/{n}")
                            },ui::Tone::Neutral).accessible_name(format!("{visible_count} of {n} garments")))
                            .when(has_any_filter, |d| {
                                d.child(
                                    div()
                                        .id("clear-search-x")
                                        .accessible_name("Reset all filters")
                                        .accessible_disabled(library_disabled)
                                        .size(px(24.)).flex_none().flex().items_center().justify_center()
                                        .text_xs()
                                        .text_color(rgb(ui::TEXT_MUTED))
                                        .hover(|h| h.text_color(rgb(ui::TEXT_PRIMARY)))
                                        .tooltip(|_,cx|cx.new(|_|ButtonHint("Reset all filters   Esc".into())).into())
                                        .child("✕")
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.act(ClearSearch, cx);
                                        })),
                                )
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.focus_library_search(cx);
                            })),
                    )
                    .when(self.tools.reviewing_duplicates(), |d| {
                        d.child(ui::styled_button("exit-duplicate-review","Exit comparison   Esc",ui::BtnStyle::Secondary)
                            .w_full().justify_center()
                            .on_click(cx.listener(|s, _, _, cx| s.act(ClearSearch, cx))))
                    })
                    .child({
                        let filter = |id:&'static str, label:&'static str, name:&'static str, active, action| {
                            ui::styled_button(id,label,ui::BtnStyle::Chip(active))
                                .accessible_name(name)
                                .accessible_disabled(library_disabled)
                                .when(id != "flt-cat-toggle", |d| d.accessible_checked(active))
                                .debug_selector(|| id.to_owned())
                                .tooltip(move |_,cx|cx.new(|_|ButtonHint(name.into())).into())
                                .on_click(cx.listener(move|s,_,_,cx|s.act(action,cx)))
                        };
                        let compact = library_width < 264.;
                        row().id("library-filters").flex_wrap().gap_1()
                            .child(filter("flt-male",if compact {"M"} else {"Male"},"Male",q_female==Some(false),FilterGender(false)))
                            .child(filter("flt-female",if compact {"F"} else {"Female"},"Female",q_female==Some(true),FilterGender(true)))
                            .child(filter("flt-clothing","Clothing","Clothing only",q_props==Some(false),FilterKind(false)))
                            .child(filter("flt-props","Props","Props only",q_props==Some(true),FilterKind(true)))
                            .child(row().flex_1().min_w(px(200.)).gap_1()
                                .child(
                                    filter(
                                        "flt-cat-toggle",
                                        "",
                                        "Filter by category   Alt+Down · Arrows to browse · Enter to apply",
                                        q_slot.is_some() || self.slot_picker_open,
                                        ToggleSlotPicker,
                                    )
                                    .accessible_name(format!("Category filter, {}, {}", q_slot.map_or("all categories", slot_name),
                                        if self.slot_picker_open { "expanded" } else { "collapsed" }))
                                    .accessible_disabled(editing)
                                    .flex_1()
                                    .min_w_0()
                                    .justify_between()
                                    .child(div().flex_1().min_w_0().truncate().child(if self.slot_picker_open {
                                        format!("↕ {} categories", pack::SLOTS.len())
                                    } else {
                                        q_slot.map_or("Category", slot_name).to_owned()
                                    }))
                                    .child(ui::icon(if self.slot_picker_open { "\u{e70e}" } else { "\u{e70d}" })),
                                )
                                .child(filter("flt-issues","Issues","Garments with issues",self.issues_only,ToggleIssuesOnly)
                                    .accessible_name(format!("Garments with issues, {total_issues}"))
                                    .accessible_disabled(editing)
                                    .child(total_issues.to_string())
                                    .when(total_issues>0,|d|d.text_color(rgb(ui::WARNING_TEXT)))))
                    })
                    .when_some(slot_menu, |d, (page, scroll)| {
                        let options = category_options().enumerate().map(|(index, slot)| {
                            let selected = q_slot == slot;
                            let label = slot.map_or_else(|| "All categories".into(), |code| {
                                format!("{} · {code}", slot_name(code))
                            });
                            div()
                                .id(("slot-opt", index))
                                .accessible_name(label.clone())
                                .accessible_checked(selected)
                                .accessible_focused(index == self.slot_cursor && library_focus && self.subfolder_draft.is_none())
                                .accessible_disabled(editing)
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .h(px(CATEGORY_ROW_HEIGHT))
                                .rounded_sm()
                                .cursor_pointer()
                                .text_xs()
                                .border_1()
                                .border_color(rgb(if selected { ui::ACCENT_BORDER } else { ui::BG_CARD }))
                                .when(selected, |r| {
                                    r.bg(rgb(ui::ACCENT_SOFT))
                                        .text_color(rgb(ui::TEXT_PRIMARY))
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .when(!selected, |r| {
                                    r.text_color(rgb(ui::TEXT_MUTED))
                                        .hover(|h| h.bg(rgb(ui::BG_CONTROL)).text_color(rgb(ui::TEXT_PRIMARY)))
                                })
                                .when(index == self.slot_cursor, |r| {
                                    r.border_color(rgb(ui::FOCUS_RING))
                                        .text_color(rgb(ui::TEXT_PRIMARY))
                                        .debug_selector(|| "slot-focus".to_owned())
                                })
                                .child(
                                    div()
                                        .w(px(14.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_color(rgb(ui::ACCENT_BORDER))
                                        .when(selected, |c| c.child(ui::icon("\u{e73e}"))),
                                )
                                .child(div().flex_1().truncate().child(label))
                                .on_click(cx.listener(move |s, _, _, cx| s.act(FilterSlot(slot), cx)))
                        });
                        d.child(div()
                            .id("slot-dropdown")
                            .debug_selector(|| "slot-dropdown".to_owned())
                            .max_h(px(page as f32 * CATEGORY_ROW_HEIGHT + 10.))
                            .track_scroll(&scroll)
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .p(px(4.))
                            .rounded_md()
                            .bg(rgb(ui::BG_CARD))
                            .border_1()
                            .border_color(rgb(ui::BORDER_STRONG))
                            .children(options))
                    })
                    .when(visible_count==0, |d| d.child(div().id("library-no-results").accessible_name("No matching garments").text_sm().child("No matching garments"))
                        .child(row().gap_1()
                            .when(!q_text.is_empty(),|r|r.child(ui::styled_button("clear-text","Clear text",ui::BtnStyle::Secondary)
                                .accessible_name("Clear search text")
                                .on_click(cx.listener(|s,_,_,cx|{s.search_input.clear(); if let Some(q)=&mut s.query {q.change(String::clear);} cx.notify();}))))
                            .child(btn("Reset all",ClearSearch,false).accessible_name("Reset all garment filters").accessible_disabled(library_disabled))))
                    .child(self.wardrobe_controls(cx))
                    .child(if grid {
                        let rows=visible.clone();
                        let count=visible_count;
                        if count==0 {div().flex_1().into_any_element()}else{
                        uniform_list("wardrobe-grid",count.div_ceil(columns),cx.processor(move |studio,range:std::ops::Range<usize>,window,cx|{
                            range.map(|k|{
                                let start=k*columns;
                                let end=(start+columns).min(count);
                                if let Some(rows)=&rows {studio.grid_row(&rows[start..end],columns,&thumbnails,window,cx)}
                                else {studio.grid_row(&(start..end).collect::<Vec<_>>(),columns,&thumbnails,window,cx)}
                            }).collect::<Vec<_>>()
                        })).track_scroll(&scroll).flex_1().min_h_0().into_any_element()}
                    }else{
                        let total_rows = rows_model.len();
                        let scroll_for_bar = scroll.clone();
                        let measured_scroll = scroll.0.borrow().base_handle.clone();
                        let show_track = total_rows > 0 && measured_scroll.max_offset().height > px(0.);
                        let painted = std::rc::Rc::new(std::cell::Cell::new(None));
                        let hit = painted.clone();
                        let scroll_for_paint = scroll.clone();
                        row()
                            .flex_1()
                            .min_h_0()
                            .gap_1()
                            .items_stretch()
                            .child(
                                uniform_list(
                                    "library",
                                    total_rows,
                                    cx.processor(
                                        move |studio, range: std::ops::Range<usize>, window, cx| {
                                            // Re-evaluate after the list measures a changed viewport.
                                            if (measured_scroll.max_offset().height > px(0.)) != show_track {
                                                window.request_animation_frame();
                                            }
                                            range
                                                .map(|k| match &rows_model[k] {
                                                    LibraryRow::Category {
                                                        slot,
                                                        count,
                                                        expanded,
                                                    } => {
                                                        let slot = *slot;
                                                        let count = *count;
                                                        let expanded = *expanded;
                                                        div()
                                                            .id(("cat-folder", k))
                                                            .accessible_name(format!("{} folder, {count} garments, {}", slot_name(slot),
                                                                if expanded { "expanded" } else { "collapsed" }))
                                                            .accessible_disabled(editing)
                                                            .w_full()
                                                            .h(px(54.))
                                                            .py(px(6.))
                                                            .flex()
                                                            .items_center()
                                                            .child(
                                                                row()
                                                                    .w_full()
                                                                    .h_full()
                                                                    .min_w_0()
                                                                    .px_2()
                                                                    .rounded_md()
                                                                    .cursor_pointer()
                                                                    .bg(rgb(ui::BG_CARD))
                                                                    .border_1()
                                                                    .border_color(rgb(
                                                                        ui::BORDER_SUBTLE,
                                                                    ))
                                                                    .hover(|s| {
                                                                        s.bg(rgb(
                                                                            ui::BG_CONTROL_HOVER,
                                                                        ))
                                                                    })
                                                                    .justify_between()
                                                                    .child(
                                                                        row()
                                                                            .gap_2()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .child(
                                                                                div()
                                                                                    .text_xs()
                                                                                    .text_color(rgb(
                                                                                        ui::TEXT_MUTED,
                                                                                    ))
                                                                                    .child(
                                                                                        if expanded {
                                                                                            "▾"
                                                                                        } else {
                                                                                            "▸"
                                                                                        },
                                                                                    ),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .text_xs()
                                                                                    .font_weight(
                                                                                        FontWeight::SEMIBOLD,
                                                                                    )
                                                                                    .text_color(rgb(
                                                                                        ui::TEXT_PRIMARY,
                                                                                    ))
                                                                                    .truncate()
                                                                                    .child(format!(
                                                                                        "{}  ({})",
                                                                                        slot_name(slot),
                                                                                        slot
                                                                                    )),
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        row()
                                                                            .gap_1()
                                                                            .child(ui::badge(
                                                                                format!("{count}"),
                                                                                ui::Tone::Neutral,
                                                                            ))
                                                                            .child(
                                                                                div()
                                                                                    .id(("new-sub", k))
                                                                                    .accessible_name(format!("New subfolder in {}", slot_name(slot)))
                                                                                    .accessible_disabled(editing)
                                                                                    .px(px(5.))
                                                                                    .py(px(1.))
                                                                                    .rounded(px(4.))
                                                                                    .text_xs()
                                                                                    .bg(rgb(ui::BG_PANEL))
                                                                                    .text_color(rgb(
                                                                                        ui::TEXT_MUTED,
                                                                                    ))
                                                                                    .hover(|h| {
                                                                                        h.bg(rgb(
                                                                                            ui::strong_hover(),
                                                                                        ))
                                                                                        .text_color(rgb(
                                                                                            0xffffff,
                                                                                        ))
                                                                                    })
                                                                                    .child("+ Folder")
                                                                                    .on_click(
                                                                                        cx.listener(
                                                                                            move |s, _, _, cx| {
                                                                                                cx.stop_propagation();
                                                                                                s.act(
                                                                                                    StartSubfolder(slot),
                                                                                                    cx,
                                                                                                );
                                                                                            },
                                                                                        ),
                                                                                    ),
                                                                            ),
                                                                    ),
                                                            )
                                                            .on_click(cx.listener(
                                                                move |s, _, _, cx| {
                                                                    s.act(
                                                                        ToggleCategoryCollapse(slot),
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                    }
                                                    LibraryRow::Subfolder {
                                                        key_idx,
                                                        name,
                                                        count,
                                                        expanded,
                                                    } => {
                                                        let key_idx = *key_idx;
                                                        let expanded = *expanded;
                                                        let count = *count;
                                                        let label = name.clone();
                                                        div()
                                                            .id(("sub-folder", k))
                                                            .accessible_name(format!("{label} subfolder, {count} garments, {}",
                                                                if expanded { "expanded" } else { "collapsed" }))
                                                            .accessible_disabled(editing)
                                                            .w_full()
                                                            .h(px(54.))
                                                            .py(px(7.))
                                                            .flex()
                                                            .items_center()
                                                            .child(
                                                                row()
                                                                    .w_full()
                                                                    .h_full()
                                                                    .min_w_0()
                                                                    .pl_5()
                                                                    .pr_2()
                                                                    .rounded_md()
                                                                    .cursor_pointer()
                                                                    .bg(rgb(ui::BG_PANEL))
                                                                    .border_1()
                                                                    .border_color(rgb(
                                                                        ui::BORDER_SUBTLE,
                                                                    ))
                                                                    .hover(|s| {
                                                                        s.bg(rgb(ui::BG_CONTROL))
                                                                    })
                                                                    .justify_between()
                                                                    .child(
                                                                        row()
                                                                            .gap_2()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .child(
                                                                                div()
                                                                                    .text_xs()
                                                                                    .text_color(rgb(
                                                                                        ui::TEXT_DIM,
                                                                                    ))
                                                                                    .child(
                                                                                        if expanded {
                                                                                            "▾"
                                                                                        } else {
                                                                                            "▸"
                                                                                        },
                                                                                    ),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .text_xs()
                                                                                    .font_weight(
                                                                                        FontWeight::MEDIUM,
                                                                                    )
                                                                                    .text_color(rgb(
                                                                                        ui::TEXT_MUTED,
                                                                                    ))
                                                                                    .truncate()
                                                                                    .child(label),
                                                                            ),
                                                                    )
                                                                    .child(ui::badge(
                                                                        format!("{count}"),
                                                                        ui::Tone::Neutral,
                                                                    )),
                                                            )
                                                            .on_click(cx.listener(
                                                                move |s, _, _, cx| {
                                                                    s.act(
                                                                        ToggleSubfolderCollapse(
                                                                            key_idx,
                                                                        ),
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                    }
                                                    LibraryRow::Item(j) => {
                                                        let j = *j;
                                                        let x = &studio.p.items[j];
                                                        let full = filename(&x.model);
                                                        let title = garment_title(x);
                                                        let health = studio.item_health(j);
                                                        let tile = library_images::tile(false,
                                                            studio.browser_texture(j),
                                                            &thumbnails,
                                                            x,
                                                            studio.thumbnail_epoch,
                                                            window,
                                                            cx,
                                                        );
                                                        let indented = studio.group_by_category
                                                            && !x.source_group.trim().is_empty();
                                                        row()
                                                            .id(("item", j))
                                                            .accessible_name(studio.library_item_name(j, &title))
                                                            .accessible_disabled(library_disabled)
                                                            .accessible_focused(studio.library_item_focused(j))
                                                            .w_full()
                                                            .h(px(54.))
                                                            .min_w_0()
                                                            .tooltip(move |_, cx| {
                                                                cx.new(|_| AssetHint(full.clone()))
                                                                    .into()
                                                            })
                                                            .gap_2()
                                                            .when(indented, |r| r.pl_5().pr_2())
                                                            .when(!indented, |r| r.px_2())
                                                            .py(px(3.))

                                                            .cursor_pointer()
                                                            .border_l_2()
                                                            .border_color(rgb(
                                                                if j == studio.index {
                                                                    ui::ACCENT_BORDER
                                                                } else {
                                                                    ui::BG_PANEL
                                                                },
                                                            ))
                                                            .when(j == studio.index, |s| {
                                                                s.bg(rgb(ui::ACCENT_SOFT))
                                                            })
                                                            .when(j != studio.index, |s| s.hover(|s| s.bg(rgb(ui::BG_CONTROL))))
                                                            .child(studio.garment_mark(j, &title, cx))
                                                            .child(tile)
                                                            .child(
                                                                col()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .gap(px(2.))
                                                                    .child(
                                                                        row()
                                                                            .gap_1()
                                                                            .child(
                                                                                div()
                                                                                    .flex_1()
                                                                                    .min_w_0()
                                                                                    .truncate()
                                                                                    .text_sm()
                                                                                    .font_weight(
                                                                                        if j == studio.index {
                                                                                            FontWeight::SEMIBOLD
                                                                                        } else {
                                                                                            FontWeight::NORMAL
                                                                                        },
                                                                                    )
                                                                                    .text_color(rgb(
                                                                                        ui::TEXT_PRIMARY,
                                                                                    ))
                                                                                    .child(title),
                                                                            )

                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_xs()
                                                                            .text_color(rgb(
                                                                                ui::TEXT_DIM,
                                                                            ))
                                                                            .truncate()
                                                                            .child(format!(
                                                                                "{} · {} #{:03} · {} tex",
                                                                                if x.gender == "female" {
                                                                                    "F"
                                                                                } else {
                                                                                    "M"
                                                                                },
                                                                                slot_name(&x.slot),
                                                                                x.index,
                                                                                x.textures.len(),
                                                                            )),
                                                                    ),
                                                            )
                                                            .child(div().w(px(16.)).flex_none().when_some(health,|d,tone|d.child(ui::severity(tone))))
                                                            .on_drag(
                                                                GarmentDrag {
                                                                    tab: studio.active,
                                                                    revision: studio.draft_revision,
                                                                    from: j,
                                                                },
                                                                |drag, _, _, cx| cx.new(|_| *drag),
                                                            )
                                                            .drag_over::<GarmentDrag>(
                                                                |style, _, _, _| {
                                                                    style.bg(rgb(ACTIVE))
                                                                },
                                                            )
                                                            .on_drop(cx.listener(
                                                                move |s, drag: &GarmentDrag, _, cx| {
                                                                    if !s.busy
                                                                        && drag.tab == s.active
                                                                        && drag.revision
                                                                            == s.draft_revision
                                                                    {
                                                                        s.act(
                                                                            MoveGarment(
                                                                                drag.from, j,
                                                                            ),
                                                                            cx,
                                                                        );
                                                                    }
                                                                },
                                                            ))
                                                            .on_mouse_down(
                                                                MouseButton::Right,
                                                                cx.listener(
                                                                    move |s, e: &MouseDownEvent, _, cx| {
                                                                        s.open_context(MenuTarget::Garment(j), e.position, cx);
                                                                    },
                                                                ),
                                                            )
                                                            .on_click(cx.listener(
                                                                move |s, e: &ClickEvent, _, cx| {
                                                                    s.click_garment(j,e,cx);
                                                                },
                                                            ))
                                                    }
                                                })
                                                .collect::<Vec<_>>()
                                        },
                                    ),
                                )
                                .flex_1()
                                .track_scroll(&scroll)
                                .min_h_0(),
                            )
                            .when(show_track, |r| {
                                r.child(
                                    div()
                                        .id("library-scrollbar")
                                        .w(px(12.))
                                        .flex_none()
                                        .relative()
                                        .rounded_full()
                                        .bg(rgb(ui::BG_INPUT))
                                        .border_1()
                                        .border_color(rgb(ui::BORDER_SUBTLE))
                                        .cursor_pointer()
                                        .child(
                                            canvas(
                                                |_,_,_| (),
                                                move |bounds,_,window,_| {
                                                    // The list prepaints before its scrollbar. Read the
                                                    // current pixel offset, including fractional wheel motion.
                                                    let state = scroll_for_paint.0.borrow();
                                                    let base = &state.base_handle;
                                                    let thumb = LibraryThumb::new(
                                                        bounds.size.height.into(),
                                                        base.bounds().size.height.into(),
                                                        base.max_offset().height.into(),
                                                        (-base.offset().y).into(),
                                                    );
                                                    painted.set(Some((thumb, f32::from(bounds.origin.y))));
                                                    let mut bar = bounds;
                                                    bar.origin.y += px(thumb.top);
                                                    bar.size.height = px(thumb.height);
                                                    window.paint_quad(fill(bar,rgb(ui::BORDER_STRONG)).corner_radii(px(5.)));
                                                },
                                            )
                                            .absolute()
                                            .size_full(),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                                                if let Some((thumb,origin))=hit.get()
                                                    && let Some(drag)=thumb.begin(e.position.y.into(),origin)
                                                {
                                                    s.library_drag=Some(drag);
                                                    drag.apply(&scroll_for_bar,e.position.y);
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                )
                            }).into_any_element()
                    })
                    .when(!self.tools.selected.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .p_2()
                                .rounded_lg()
                                .bg(rgb(ui::BG_CARD))
                                .border_1()
                                .border_color(rgb(ui::BORDER_STRONG))
                                .child(
                                    row()
                                        .flex_wrap()
                                        .gap_1()
                                        .justify_between()
                                        .child(ui::badge(
                                            format!("{} marked", self.tools.selected.len()),
                                            ui::Tone::Accent,
                                        ).accessible_name(format!("{} garments marked", self.tools.selected.len())))
                                        .child(
                                            row()
                                                .gap_1()
                                                .child(
                                                    ui::styled_button(
                                                        "bulk-view",
                                                        if self.tools.marked_rows.is_some() {
                                                            "Show all"
                                                        } else {
                                                            "Only marked"
                                                        },
                                                        ui::BtnStyle::Chip(
                                                            self.tools.marked_rows.is_some(),
                                                        ),
                                                    )
                                                    .accessible_name("Show only marked garments")
                                                    .accessible_checked(self.tools.marked_rows.is_some())
                                                    .accessible_disabled(library_disabled)
                                                    .on_click(cx.listener(|s, _, _, cx| {
                                                        s.act(ReviewMarks, cx)
                                                    })),
                                                )
                                                .child(
                                                    ui::styled_button(
                                                        "bulk-clear",
                                                        "Clear",
                                                        ui::BtnStyle::Ghost,
                                                    )
                                                    .accessible_name("Clear all garment marks")
                                                    .accessible_disabled(library_disabled)
                                                    .on_click(cx.listener(|s, _, _, cx| {
                                                        s.act(Tool(tools::Tool::Clear), cx)
                                                    })),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_1()
                                        .child(
                                            ui::styled_button(
                                                "bulk-flip",
                                                "Flip gender",
                                                ui::BtnStyle::Chip(false),
                                            )
                                            .accessible_name(format!("Flip gender of {} marked garments", self.tools.selected.len()))
                                            .accessible_disabled(library_disabled)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.act(Tool(tools::Tool::Bulk), cx)
                                            })),
                                        )
                                        .child(
                                            ui::styled_button(
                                                "bulk-opt",
                                                "Optimise",
                                                ui::BtnStyle::Chip(false),
                                            )
                                            .accessible_name(format!("Optimise {} marked garments", self.tools.selected.len()))
                                            .accessible_disabled(library_disabled)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.act(Tool(tools::Tool::BatchResources), cx)
                                            })),
                                        )
                                        .child(
                                            ui::styled_button(
                                                "bulk-more",
                                                "More batch…",
                                                ui::BtnStyle::Chip(false),
                                            )
                                            .accessible_name("More batch actions for marked garments")
                                            .accessible_disabled(library_disabled)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.act(Tool(tools::Tool::Page(5)), cx)
                                            })),
                                        ),
                                ),
                        )
                    });
                let paint = cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if s.tools.comparing {
                        return;
                    }
                    if s.tools.mesh_cursor.take().is_some() || s.tools.brush_cursor.take().is_some() {
                        cx.notify();
                    }
                    s.turntable = None;
                    s.orbit = Some(e.position);
                    s.paint(e.position, false, cx)
                });
                let orbit = cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                    if s.tools.dragging_wipe || s.tools.comparing || s.orbit.is_none() {
                        return;
                    }
                    if e.pressed_button == Some(MouseButton::Right) {
                        if let Some(last) = s.orbit.replace(e.position) {
                            let bounds = *s.tools.bounds.lock().unwrap();
                            let side = bounds.size.width.min(bounds.size.height);
                            if side > px(0.) {
                                let delta = e.position - last;
                                let previous = s.pan;
                                s.pan[0] = (s.pan[0] + delta.x / side).clamp(-4., 4.);
                                s.pan[1] = (s.pan[1] + delta.y / side).clamp(-4., 4.);
                                if previous != s.pan {
                                    s.request_camera_frame(cx);
                                }
                            }
                        }
                        return;
                    }
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.orbit = None;
                        return;
                    }
                    if let Some(last) = s.orbit.replace(e.position) {
                        let delta = e.position - last;
                        if s.tools.painting {
                            s.paint(e.position, true, cx);
                            return;
                        }
                        let previous = s.camera;
                        s.camera[0] += f32::from(delta.x) * 0.01;
                        s.camera[1] = (s.camera[1] + f32::from(delta.y) * 0.01).clamp(-1.57, 1.57);
                        if previous != s.camera {
                            s.request_camera_frame(cx);
                        }
                    }
                });
                let wheel = cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                    let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                    cx.stop_propagation();
                    if s.tools.comparing {
                        return;
                    }
                    let target = wheel_zoom(s.camera[2], dy, 8.);
                    if target == s.camera[2] {
                        return;
                    }
                    let action = WheelZoom(target);
                    if s.zoom_changes_detail(action) {
                        s.act(action, cx);
                    } else {
                        s.camera[2] = target;
                        s.request_camera_frame(cx);
                    }
                });
                let inspect =
                    |s: &mut Self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                        if s.busy || s.tools.comparing || s.awaiting_selection_frame {
                            return;
                        }
                        if e.button == MouseButton::Right {
                            s.orbit = Some(e.position);
                            return;
                        }
                        s.tools.mesh_cursor = None;
                        s.inspect_surface(e.position);
                        cx.notify();
                    };
                let pick = cx.listener(inspect);
                let middle = cx.listener(inspect);
                let variations = if !self.expanded && self.tools.page == 3 && i.textures.len() > 1 {
                    let count = i.textures.len();
                    let first = self.texture / 28 * 28;
                    let mut grid = col().gap_1().child(
                        row()
                            .child(Self::button("Previous", PreviousTexture, false, cx)
                                .accessible_name("Previous texture variation")
                                .accessible_disabled(library_disabled))
                            .child(div().flex_1().text_center().child(format!(
                                "{} / {}",
                                self.texture + 1,
                                count
                            )))
                            .child(Self::button("Next", Texture, false, cx)
                                .accessible_name("Next texture variation")
                                .accessible_disabled(library_disabled)),
                    );
                    for start in (first..count.min(first + 28)).step_by(7) {
                        let mut line = row().gap_1();
                        for index in start..count.min(start + 7) {
                            let active = index == self.texture;
                            line = line.child(
                                library_images::variation(
                                    &variations_cache,
                                    i,
                                    index,
                                    active,
                                    self.thumbnail_epoch,
                                    window,
                                    cx,
                                )
                                .accessible_disabled(library_disabled)
                                .w(px(34.))
                                .h(px(50.))
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .cursor_pointer()
                                .border_1()
                                .border_color(rgb(if active {
                                    ui::FOCUS_RING
                                } else {
                                    ui::BORDER_SUBTLE
                                }))
                                .bg(rgb(if active {
                                    ui::ACCENT_SOFT
                                } else {
                                    ui::BG_CONTROL
                                }))
                                .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                                .on_drag(
                                    VariationDrag {
                                        tab: self.active,
                                        garment: self.index,
                                        revision: self.draft_revision,
                                        from: index,
                                    },
                                    |drag, _, _, cx| cx.new(|_| *drag),
                                )
                                .drag_over::<VariationDrag>(|style, _, _, _| {
                                    style.bg(rgb(ACTIVE)).border_color(rgb(0xffffff))
                                })
                                .on_drop(cx.listener(move |s, drag: &VariationDrag, _, cx| {
                                    if !s.busy
                                        && drag.tab == s.active
                                        && drag.garment == s.index
                                        && drag.revision == s.draft_revision
                                    {
                                        s.act(MoveTexture(drag.from, index), cx);
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                                        s.open_context(
                                            MenuTarget::Variation(index),
                                            e.position,
                                            cx,
                                        );
                                    }),
                                )
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.act(PickTexture(index), cx)),
                                ),
                            );
                        }
                        grid = grid.child(line);
                    }
                    Some(grid)
                } else {
                    None
                };
                let marked_view = (self.wardrobe.mode == wardrobe::Mode::Compare
                    && self.tools.comparison.is_none())
                .then(|| {
                    self.compare_marked(
                        visible.as_deref().map_or(&[], Vec::as_slice),
                        &comparisons,
                        window,
                        cx,
                    )
                });
                let studio = cx.weak_entity();
                let bounds = self.tools.bounds.clone();
                let prior_size = self.panel_render_size;
                let tab_change = std::mem::take(&mut self.tab_layout_changed);
                let split = self.tools.side_by_side && self.tools.pinned.is_some();
                let character_available = tools::character_available(i.gender == "female");
                let custom_visible = self.tools.visible_bodies() > 0;
                let character_visible = !self.tools.only_active
                    && (custom_visible || (character_available && !self.tools.hide_default_ped));
                // Keep the Motion flyout anchored beside the canvas when opening
                // it inside would cover the character. Do not resize the scene
                // or change camera and pointer coordinates during a scan.
                let library_space = if self.library_collapsed {
                    0.
                } else {
                    library_width + 6.
                };
                let canvas_width = f32::from(window.viewport_size().width)
                    - library_space
                    - inspector_width
                    - 6.;
                // The active flyout takes paging priority over the inspector.
                let panel_scroll = (self.tools.comparison.is_none() && marked_view.is_none()
                    && (self.tools.motion_panel || self.tools.view_panel)).then(|| {
                    window.use_keyed_state(
                        ("viewport-panel-scroll", usize::from(self.tools.motion_panel)),
                        cx,
                        |_, _| ScrollHandle::default(),
                    ).read(cx).clone()
                });
                let btn = |label, a| Self::button(label, a, false, cx);
                let outside_motion = self.tools.motion_panel
                    && !self.expanded
                    && !self.inspector_collapsed
                    && self.tools.comparison.is_none()
                    && marked_view.is_none()
                    && (canvas_width < 1040. || split);
                let viewport = col()
                    .when(
                        visible
                            .as_ref()
                            .is_some_and(|rows| !rows.contains(&self.index)),
                        |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(ui::WARNING_TEXT))
                                    .child("Preview outside filters · Edits affect this garment"),
                            )
                        },
                    )
                    .flex_1()
                    .min_w_0()
                    .relative().p(px(2.))
                    .gap(px(2.))
                    .child(
                        row().flex_wrap()
                            .when(self.library_collapsed && !self.expanded, |r| {
                                r.child(
                                    ui::styled_button(
                                        "show-lib",
                                        "▸ Library",
                                        ui::BtnStyle::Chip(false),
                                    )
                                    .accessible_name("Show library")
                                    .accessible_disabled(editing)
                                    .on_click(
                                        cx.listener(|s, _, _, cx| s.act(ToggleSidebar(true), cx)),
                                    ),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                    .id("preview-garment-title")
                                    .child(if self.tools.comparing {
                                        format!("Pinned · {}", self.tools.pinned_label)
                                    } else {
                                        garment_title(i)
                                    })
                                    .tooltip({
                                        let full = if self.tools.comparing {
                                            self.tools.pinned_label.clone()
                                        } else {
                                            filename(&i.model)
                                        };
                                        move |_,cx| cx.new(|_| ButtonHint(full.clone().into())).into()
                                    }),
                            )
                            .when(self.tools.comparing, |r| {
                                r.child(btn("Back to live", Tool(tools::Tool::ShowPinned)))
                            })
                            .when(!self.tools.comparing && (split || self.tools.pinned.is_some()), |r| {
                                r.child(btn(
                                    if self.tools.wipe.is_some() { "End wipe" } else if split { "Single view" } else { "Side by side" },
                                    if self.tools.wipe.is_some() { Tool(tools::Tool::Wipe) } else { Tool(tools::Tool::SideBySide) },
                                ))
                            })
                            .child(btn(
                                if self.expanded { "Restore" } else { "Expand" },
                                Expand,
                            ))
                            .when(!self.tools.comparing, |r| {
                                r.child(btn(if self.uhd { "Save 4K" } else { "Save PNG" }, Snapshot))
                            })
                            .when(split || self.tools.wipe.is_some(), |r| {
                                r.child(btn("Save comparison", ComparisonPng))
                            })
                            .when(self.inspector_collapsed && !self.expanded, |r| {
                                r.child(
                                    ui::styled_button(
                                        "show-insp",
                                        "Inspector ◂",
                                        ui::BtnStyle::Chip(false),
                                    )
                                    .on_click(
                                        cx.listener(|s, _, _, cx| s.act(ToggleSidebar(false), cx)),
                                    ),
                                )
                            }),
                    )
                    .when(split, |d| {
                        d.child(
                            row()
                                .text_xs()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(format!("{} · {}",if self.tools.linked_pin.is_some() {"Linked"} else {"Pinned"}, self.tools.pinned_label)),
                                )
                                .child(div().flex_1().min_w_0().truncate().child(format!(
                                    "Live · {} · colour {}",
                                    filename(&i.model),
                                    self.texture + 1
                                ))),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .items_stretch()
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(rgb(ui::BORDER_SUBTLE))
                            .bg(gpui::rgb(self.renderer.backdrop.rgb()))
                            .when_some(
                                self.tools.pinned_fit.clone().filter(|_| split),
                                |d, still| {
                                    d.child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .border_r_1()
                                            .border_color(rgb(0x505050))
                                            .child(
                                                img(still)
                                                    .absolute()
                                                    .top_0()
                                                    .left_0()
                                                    .size_full()
                                                    .object_fit(ObjectFit::Contain),
                                            ),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .justify_center()
                                    .items_center()
                                    .relative()
                                    .overflow_hidden()
                                    .child(
                                        canvas(
                                            move |b, window, _| {
                                                *bounds.lock().unwrap() = b;
                                                if let Some(size) = panel_target(b.size, window.scale_factor())
                                                    && size != prior_size
                                                {
                                                    let owner = bounds.clone();
                                                    window.on_next_frame(move |_, cx| {
                                                        let _ = studio.update(cx, |s, cx| {
                                                            if !Arc::ptr_eq(&owner, &s.tools.bounds)
                                                                || s.busy
                                                                || s.quick.is_some()
                                                                || s.panel_render_size == size
                                                            {
                                                                return;
                                                            }
                                                            s.panel_render_size = size;
                                                            if s.view.is_some() {
                                                                // A tab strip appearing or disappearing is a discrete
                                                                // layout change. Skip the orbit preview and settle timer.
                                                                if tab_change {
                                                                    s.preview_dirty = true;
                                                                } else {
                                                                    s.camera_dirty = true;
                                                                }
                                                                cx.notify();
                                                            }
                                                        });
                                                    });
                                                }
                                            },
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .size_full(),
                                    )
                                    .on_mouse_down(MouseButton::Middle, middle)
                                    .on_mouse_down(MouseButton::Right, pick)
                                    .on_mouse_down(MouseButton::Left, paint)
                                    .on_mouse_move(orbit)
                                    .on_scroll_wheel(wheel)
                                    .when_some(self.tools.shadow_projection.filter(|_|
                                        self.tools.ground_shadow && !self.floor && self.frame.is_some()
                                            && !self.tools.comparing && self.tools.wipe.is_none()
                                    ), |d, projection| d.child(viewport_overlay::shadow(projection)))
                                    .when_some(
                                        if self.tools.comparing {
                                            self.tools.pinned.clone()
                                        } else {
                                            self.frame.clone()
                                        },
                                        |d, f| {
                                            d.child(
                                                img(f)
                                                    .absolute()
                                                    .top_0()
                                                    .left_0()
                                                    .size_full()
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                        },
                                    )
                                    .when_some(self.tools.wipe.zip(self.tools.pinned.clone()), |d, (x, pinned)| {
                                        d.child(self.wipe_overlay(x, pinned, cx))
                                    })
                                    .when_some(self.tools.mesh_cursor, |d, p| d.child(viewport_overlay::mesh_target(p)))
                                    .when_some(self.tools.brush_cursor.filter(|_| {
                                        (self.tools.painting || self.tools.sampling)
                                            && !self.tools.comparing && !self.awaiting_selection_frame
                                    }), |d, [x,y]| {
                                        d.child(div().absolute().left(relative(x)).top(relative(y))
                                            .ml(px(-8.)).mt(px(-8.)).size(px(16.)).rounded_full()
                                            .border_1().border_color(rgb(0))
                                            .child(div().size_full().rounded_full().border_2().border_color(gpui::rgb(0xffffff))))
                                    })
                                    .when(
                                        self.awaiting_selection_frame && !self.tools.comparing,
                                        |d| {
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .top_2()
                                                    .right_2()
                                                    .bg(ui::viewport_label(0x161418cc))
                                                    .border_1()
                                                    .border_color(rgb(ui::BORDER_SUBTLE))
                                                    .rounded_md()
                                                    .px_3()
                                                    .py_1()
                                                    .text_xs()
                                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                                    .child("Loading preview…"),
                                            )
                                        },
                                    )
                                    .when_some(self.auto_clipping_badge(cx), |d, badge| {
                                        d.child(badge)
                                    })
                                    .when(self.frame.is_none() && !self.tools.comparing, |d| {
                                        d.child(self.diagnostic.clone())
                                    })
                                    .when_some(
                                        self.view.as_ref().filter(|_| {
                                            !self.tools.comparing && self.tools.show_stats && !split
                                        }),
                                        |d, v| {
                                            let stats = v.mesh_stats();
                                            let (ydd_bytes, ytd_bytes) = match self.cached_asset_sizes {
                                                Some((idx, tex, rev, ydd, ytd))
                                                    if idx == self.index
                                                        && tex == self.texture
                                                        && rev == self.draft_revision =>
                                                {
                                                    (ydd, ytd)
                                                }
                                                _ => {
                                                    let ydd = std::fs::metadata(&i.model)
                                                        .map(|m| m.len())
                                                        .unwrap_or(0);
                                                    let ytd = i
                                                        .textures
                                                        .get(self.texture)
                                                        .and_then(|p| std::fs::metadata(p).ok())
                                                        .map(|m| m.len())
                                                        .unwrap_or(0);
                                                    self.cached_asset_sizes = Some((
                                                        self.index,
                                                        self.texture,
                                                        self.draft_revision,
                                                        ydd,
                                                        ytd,
                                                    ));
                                                    (ydd, ytd)
                                                }
                                            };
                                            let fmt_bytes = |b: u64| -> String {
                                                if b >= 1024 * 1024 {
                                                    format!(
                                                        "{:.2} MB",
                                                        b as f64 / (1024.0 * 1024.0)
                                                    )
                                                } else if b >= 1024 {
                                                    format!("{:.0} KB", b as f64 / 1024.0)
                                                } else {
                                                    format!("{b} B")
                                                }
                                            };
                                            let lod_label = self.tools.lod.map_or_else(
                                                || v.auto_detail_label(),
                                                |l| format!("LOD {l}"),
                                            );
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .top_2()
                                                    .left_2()
                                                    .px_3()
                                                    .py(px(6.))
                                                    .rounded_lg()
                                                    .bg(ui::viewport_label(0x161418d8))
                                                    .border_1()
                                                    .border_color(rgb(ui::BORDER_SUBTLE))
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(ui::TEXT_PRIMARY))
                                                            .child(format!(
                                                                "{} tris · {} verts · {}",
                                                                stats.triangles,
                                                                stats.vertices,
                                                                lod_label
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(ui::TEXT_MUTED))
                                                            .child(format!(
                                                                "Model {} · Texture {}",
                                                                fmt_bytes(ydd_bytes),
                                                                if ytd_bytes > 0 {
                                                                    fmt_bytes(ytd_bytes)
                                                                } else {
                                                                    "None".to_owned()
                                                                }
                                                            )),
                                                    ),
                                            )
                                        },
                                    ),
                            )
                            // Removing the last broken pin must not resize the scene.
                            .when(!self.tools.failed_pins.is_empty(), |d| {
                                d.child(
                                    row()
                                        .absolute()
                                        .top_2()
                                        .right_2()
                                        .occlude()
                                        .bg(rgb(ui::BG_PANEL))
                                        .pl_2()
                                        .text_xs()
                                        .text_color(rgb(ui::WARNING_TEXT))
                                        .child(format!(
                                            "{} skipped · row {}",
                                            self.tools.failed_pins.len(),
                                            self.tools.first_failed_pin + 1
                                        ))
                                        .child(btn(
                                            "Unpin",
                                            Action::Tool(tools::Tool::Unpin(self.tools.first_failed_pin)),
                                        )),
                                )
                            }),
                    )
                    .child(
                        div()
                            // Keep the camera fit and hit-test bounds above every row of controls.
                            .occlude().w_full().min_w_0().rounded(px(4.)).border_1()
                            .flex_none()
                            .flex_wrap()
                            .gap_1()
                            .justify_center()
                            .px_1()
                            .py(px(2.))

                            .bg(rgb(ui::BG_PANEL))
                            .border_color(rgb(ui::BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .child(
                                ui::styled_button(
                                    "vp-animate",
                                    if self.tools.playing.is_some() {
                                        "Pause motion"
                                    } else {
                                        if self.view.as_ref().is_some_and(|v| v.animation.is_some())
                                            || !self.tools.frames.is_empty()
                                        {
                                            "Play clip"
                                        } else {
                                            "Run"
                                        }
                                    },
                                    ui::BtnStyle::Chip(self.tools.playing.is_some()),
                                )
                                .tooltip(|_, cx| cx.new(|_| ButtonHint("Play or pause the selected clip. Run uses the character’s generic run_up animation.".into())).into())
                                    .on_click(
                                    cx.listener(|s, _, _, cx| {
                                        s.act(Tool(tools::Tool::Playback), cx)
                                    }),
                                ),
                            )
                    .child(Self::button("Motion",Tool(tools::Tool::OutfitSection(2)),self.tools.motion_panel,cx))
                            .child(
                                ui::styled_button(
                                    "vp-more",
                                    if self.tools.more_view {
                                        "Hide tools"
                                    } else {
                                        "View tools"
                                    },
                                    ui::BtnStyle::Chip(self.tools.more_view),
                                )
                                .tooltip(|_, cx| cx.new(|_| ButtonHint("Show or hide wireframe, camera, lighting background and animation controls.".into())).into())
                                    .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.tools.more_view = !s.tools.more_view;
                                        if !s.tools.more_view {s.tools.view_panel=false;}
                                        cx.notify()
                                    },
                                )),
                            )
                            .when(self.tools.more_view, |r| {
                                r.child(
                                    ui::styled_button(
                                        "vp-stats",
                                        "Mesh statistics",
                                        ui::BtnStyle::Chip(self.tools.show_stats),
                                    )
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Show the mesh counts for the current preview.".into())).into())
                                    .on_click(cx.listener(
                                        |s, _, _, cx| s.act(Tool(tools::Tool::ViewStats), cx),
                                    )),
                                )
                                .child(
                                    ui::styled_button(
                                        "vp-auto",
                                        if self.tools.fit_selection {
                                            "Fit on selection"
                                        } else {
                                            "Keep camera"
                                        },
                                        ui::BtnStyle::Chip(self.tools.fit_selection),
                                    )
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Choose whether switching garments reframes the camera or preserves your zoom.".into())).into())
                                    .on_click(cx.listener(
                                        |s, _, _, cx| s.act(Tool(tools::Tool::FitSelection), cx),
                                    )),
                                )

                            })
                            .child(
                                ui::styled_button(
                                    "vp-toggle-ped",
                                    if character_visible {
                                        "Hide character"
                                    } else {
                                        "Show character"
                                    },
                                    ui::BtnStyle::Chip(character_visible),
                                )
                                .tooltip(|_, cx| cx.new(|_| ButtonHint("Show the garment alone or on the character.".into())).into())
                                    .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        let action = if character_visible {
                                            tools::Tool::CharacterMode(2)
                                        } else if custom_visible {
                                            tools::Tool::CharacterMode(1)
                                        } else if character_available {
                                            tools::Tool::CharacterMode(0)
                                        } else {
                                            tools::Tool::BodyFolder
                                        };
                                        s.act(Tool(action), cx);
                                    },
                                )),
                            )
                            .when(self.tools.more_view, |r| {
                                r.child(
                                    ui::styled_button(
                                        "vp-ped-parts",
                                        "Body parts",
                                        ui::BtnStyle::Chip(
                                            self.tools.page == 1 && self.tools.outfit_section == 0,
                                        ),
                                    )
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Choose which body parts and hair appear under your clothes.".into())).into())
                                    .on_click(cx.listener(
                                        |s, _, _, cx| {
                                            s.act(Tool(tools::Tool::Page(1)), cx);
                                            s.act(Tool(tools::Tool::OutfitSection(0)), cx);
                                        },
                                    )),
                                )
                            })
                            .child(
                                ui::styled_button("vp-front", "Front", ui::BtnStyle::Chip(false))
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("View the outfit from the front.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(ViewAngle(0), cx))),
                            )
                            .child(
                                ui::styled_button("vp-side", "Side", ui::BtnStyle::Chip(false))
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("View the outfit from the side.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(ViewAngle(1), cx))),
                            )
                            .child(
                                ui::styled_button("vp-back", "Back", ui::BtnStyle::Chip(false))
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("View the outfit from behind.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(ViewAngle(2), cx))),
                            )
                            .child(
                                ui::styled_button(
                                    "vp-fit",
                                    "Fit garment",
                                    ui::BtnStyle::Chip(false),
                                )
                                .tooltip(|_, cx| cx.new(|_| ButtonHint("Centre the garment and adjust zoom to fit the preview.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(FitView, cx))),
                            )
                            .when(self.tools.more_view, |r| {
                                r.child(
                                    ui::styled_button(
                                        "vp-reset",
                                        "Reset camera",
                                        ui::BtnStyle::Chip(false),
                                    )
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Restore the starting camera angle, position and zoom.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(Reset, cx))),
                                )
                                .child(
                                    ui::styled_button(
                                        "vp-wire",
                                        "Wireframe",
                                        ui::BtnStyle::Chip(self.tools.wire),
                                    )
                                    .accessible_checked(self.tools.wire)
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Overlay triangle edges to inspect mesh density and seams.".into())).into())
                                    .on_click(
                                        cx.listener(|s, _, _, cx| {
                                            s.act(Tool(tools::Tool::Wire), cx)
                                        }),
                                    ),
                                )
                                .child(
                                    ui::styled_button(
                                        "vp-spin",
                                        if self.turntable.is_some() {"Stop rotation"} else {"Auto rotate"},
                                        ui::BtnStyle::Chip(self.turntable.is_some()),
                                    )
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Rotate the preview continuously to inspect every side.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(Turntable, cx))),
                                )
                                .child(
                                    ui::styled_button(
                                        "vp-floor",
                                        if self.floor {"Hide floor"} else {"Show floor"},
                                        ui::BtnStyle::Chip(self.floor),
                                    )
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Toggle the ground plane beneath the character.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(Floor, cx))),
                                )
                                .child(
                                    ui::styled_button(
                                        "vp-bg",
                                        format!("Background: {}", self.renderer.backdrop.label()),
                                        ui::BtnStyle::Chip(false),
                                    )
                                    .tooltip(|_, cx| cx.new(|_| ButtonHint("Cycle preview backgrounds to check contrast and transparent edges.".into())).into())
                                    .on_click(cx.listener(|s, _, _, cx| s.act(CycleBackdrop, cx))),
                                )
                                .child(Self::button("Camera and lighting", Tool(tools::Tool::OutfitSection(1)), self.tools.view_panel, cx))
                            }),
                    ).when_some(panel_scroll.as_ref(), |v, scroll| {
                        if self.tools.view_panel {
                            v.child(self.view_controls(cx).track_scroll(scroll))
                        } else if !outside_motion {
                            v.child(self.motion_controls(cx).track_scroll(scroll))
                        } else {
                            v
                        }
                    });
                let viewport = if let Some(compare) = &self.tools.comparison {
                    let mut header = row()
                        .child(div().flex_1().child(
                            if let Some((count, _)) = &compare.difference {
                                format!("{count} changed pixels")
                            } else {
                                "Different image sizes".to_owned()
                            },
                        ))
                        .when(compare.difference.is_some(), |h| {
                            h.child(btn(
                                if compare.show_difference {
                                    "Side by side"
                                } else {
                                    "Difference"
                                },
                                Tool(tools::Tool::Difference),
                            ))
                        });
                    header = header.child(btn("Close   Esc", Tool(tools::Tool::CloseComparison)));
                    let mut body = row().flex_1().min_h_0().items_stretch();
                    if compare.show_difference
                        && let Some((_, map)) = &compare.difference
                    {
                        body =
                            body.child(img(map.clone()).size_full().object_fit(ObjectFit::Contain));
                    } else {
                        for (label, frame) in &compare.images {
                            body = body.child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(label.clone()))
                                    .child(
                                        div().flex_1().min_h_0().child(
                                            img(frame.clone())
                                                .size_full()
                                                .object_fit(ObjectFit::Contain),
                                        ),
                                    ),
                            );
                        }
                    }
                    col().flex_1().min_w_0().p_3().child(header).child(body)
                } else {
                    marked_view.unwrap_or(viewport)
                };
                let texture_detail = self.fold(
                    "Variations",
                    ui::section_card_plain()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if i.textures.is_empty() {
                                    ui::WARNING_TEXT
                                } else {
                                    ui::TEXT_DIM
                                }))
                                .truncate()
                                .child(
                                    i.textures
                                        .get(self.texture)
                                        .map(|s| {
                                            if i.reserved_textures.contains(&self.texture) {
                                                "Reserved slot · Replace YTD".into()
                                            } else {
                                                asset_leaf(s)
                                            }
                                        })
                                        .unwrap_or_else(|| "No texture matched".into()),
                                ),
                        )
                        .when_some(variations, |d, grid| d.child(grid))
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn("Add texture", ChangeAsset(pack::Asset::AddTexture)))
                                .when(!i.textures.is_empty(), |r| {
                                    r.child(btn(
                                        "Texture options",
                                        ToggleSection(ItemSection::Texture),
                                    ))
                                }),
                        )
                        .when(
                            !i.textures.is_empty()
                                && self.item_section == Some(ItemSection::Texture),
                            |d| {
                                d.child(ui::divider())
                                    .child(
                                        btn(
                                            "Edit texture name",
                                            Action::Tool(tools::Tool::EditTextureName),
                                        )
                                        .child(
                                            i.texture_label(self.texture)
                                                .map(|v| format!(" · {v}"))
                                                .unwrap_or_default(),
                                        )
                                        .truncate(),
                                    )
                                    .when(self.p.addon, |d| {
                                        d.child(
                                            btn("Restrictions", RestrictionsPrompt).child(
                                                i.restrictions(self.texture)
                                                    .map(|v| format!(" · {}", v.len()))
                                                    .unwrap_or_else(|_| " · Imported".into()),
                                            ),
                                        )
                                        .when(i.shop_entries.contains_key(&self.texture), |d| {
                                            d.child(
                                                row()
                                                    .flex_wrap()
                                                    .when(i.textures.len() > 1, |r| {
                                                        r.child(btn(
                                                            "Copy to all colours",
                                                            CopyShop(false),
                                                        ))
                                                    })
                                                    .when(!self.tools.selected.is_empty(), |r| {
                                                        r.child(btn(
                                                            "Copy to marked",
                                                            CopyShop(true),
                                                        ))
                                                    }),
                                            )
                                        })
                                        .when(i.durty_origin.is_some(), |d| {
                                            d.child(btn("Recover shop from FiveM", RecoverShop))
                                        })
                                        .child(btn("Store", StorePrompt).child(format!(
                                                " · {}",
                                                i.store_label(self.texture)
                                                    .unwrap_or_else(|| "Unassigned".into())
                                            )))
                                        .child(
                                            btn("Shop price", PricePrompt).child(
                                                i.shop_price(self.texture)
                                                    .map(|v| format!("  ${v}"))
                                                    .unwrap_or_default(),
                                            ),
                                        )
                                    })
                                    .child(
                                        row()
                                            .flex_wrap()
                                            .child(btn(
                                                "Replace texture",
                                                ChangeAsset(pack::Asset::Texture(self.texture)),
                                            ))
                                            .when(!self.p.keep_ids_on_remove, |r| {
                                                r.child(btn("Detach", Detach))
                                            }),
                                    )
                                    .child(
                                        row()
                                            .flex_wrap()
                                            .child(btn("Clear slot", ReserveTexture(false)))
                                            .when(self.p.addon || i.textures.len() < 26, |r| {
                                                r.child(btn("Reserve slot", ReserveTexture(true)))
                                            }),
                                    )
                                    .when(i.textures.len() > 1, |d| {
                                        d.child(
                                            row()
                                                .flex_wrap()
                                                .when(self.texture > 0, |r| {
                                                    r.child(btn(
                                                        "Move earlier",
                                                        MoveTexture(self.texture, self.texture - 1),
                                                    ))
                                                })
                                                .when(self.texture + 1 < i.textures.len(), |r| {
                                                    r.child(btn(
                                                        "Move later",
                                                        MoveTexture(self.texture, self.texture + 1),
                                                    ))
                                                }),
                                        )
                                    })
                            },
                        ),
                    cx,
                );
                let detail = col().gap_0().child(
                    self.fold(
                        "Identity",
                        ui::section_card_plain()
                            .child(
                                row()
                                    .justify_between()
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                                    .truncate()
                                                    .child(garment_title(i)),
                                            )
                                            .when(garment_title(i) != asset_leaf(&i.model), |c| {
                                                c.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(ui::TEXT_DIM))
                                                        .truncate()
                                                        .child(asset_leaf(&i.model)),
                                                )
                                            }),
                                    )
                                    .child(btn("Rename", Action::Tool(tools::Tool::EditName))),
                            )
                            .child(ui::divider())
                            .child(
                                ui::property("Category").justify_between().child(
                                    row()
                                        .gap_2()
                                        .child(ui::badge(
                                            slot_name(&i.slot).to_owned(),
                                            ui::Tone::Neutral,
                                        ))
                                        .child(
                                            ui::styled_button(
                                                "cat-change",
                                                "Change",
                                                ui::BtnStyle::Chip(false),
                                            )
                                            .on_click(
                                                cx.listener(|s, _, _, cx| {
                                                    s.act(Action::Tool(tools::Tool::Categories), cx)
                                                }),
                                            ),
                                        ),
                                ),
                            )
                            .child(
                                ui::property("Gender").justify_between().child(
                                    row()
                                        .gap_1()
                                        .child(
                                            ui::styled_button(
                                                "item-male",
                                                "Male",
                                                ui::BtnStyle::Chip(i.gender != "female"),
                                            )
                                            .on_click(
                                                cx.listener(|s, _, _, cx| {
                                                    if s.p
                                                        .items
                                                        .get(s.index)
                                                        .is_some_and(|x| x.gender == "female")
                                                    {
                                                        s.act(Flip, cx);
                                                    }
                                                }),
                                            ),
                                        )
                                        .child(
                                            ui::styled_button(
                                                "item-female",
                                                "Female",
                                                ui::BtnStyle::Chip(i.gender == "female"),
                                            )
                                            .on_click(
                                                cx.listener(|s, _, _, cx| {
                                                    if s.p
                                                        .items
                                                        .get(s.index)
                                                        .is_some_and(|x| x.gender != "female")
                                                    {
                                                        s.act(Flip, cx);
                                                    }
                                                }),
                                            ),
                                        ),
                                ),
                            )
                            .when(n > 1, |d| {
                                d.child(
                                    row()
                                        .justify_between()
                                        .child(
                                            div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(
                                                format!("Order · #{} of {n}", self.index + 1),
                                            ),
                                        )
                                        .child(
                                            row()
                                                .gap_1()
                                                .when(self.index > 0, |r| {
                                                    r.child(btn("↑", Earlier))
                                                })
                                                .when(self.index + 1 < n, |r| {
                                                    r.child(btn("↓", Later))
                                                })
                                                .child(btn("Move…", MovePrompt)),
                                        ),
                                )
                            }),
                        cx,
                    ),
                );
                let show_advanced = self.advanced_item
                    || matches!(
                        self.item_section,
                        Some(ItemSection::Files | ItemSection::Identifiers)
                    );
                let advanced = col()
                    .gap_0()
                    .child(
                        ui::accordion_header(
                            "adv-item-toggle",
                            "Advanced model and export IDs",
                            show_advanced,
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.act(ToggleAdvanced(0), cx))),
                    )
                    .when(show_advanced, |d| {
                        d.child(
                            ui::section_card_plain()
                                .child(Self::button(
                                    "Model files and physics",
                                    ToggleSection(ItemSection::Files),
                                    self.item_section == Some(ItemSection::Files),
                                    cx,
                                ))
                                .when(self.item_section == Some(ItemSection::Files), |d| {
                                    let replace = match self.tools.alt {
                                        0 => {
                                            btn("Replace base YDD", ChangeAsset(pack::Asset::Model))
                                        }
                                        n => btn(
                                            "Replace shown alternate",
                                            ChangeAsset(pack::Asset::Alternate(n - 1)),
                                        ),
                                    };
                                    d.child(replace)
                                        .child(btn(
                                            "Add alternate YDD",
                                            ChangeAsset(pack::Asset::AddAlternate),
                                        ))
                                        .child(btn("Reload preview", Refresh))
                                        .child(
                                            div()
                                                .mt_2()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child("Physics"),
                                        )
                                        .child(btn(
                                            if i.physics.is_some() {
                                                "Replace physics"
                                            } else {
                                                "Attach physics"
                                            },
                                            ChangeAsset(pack::Asset::Physics),
                                        ))
                                        .when(i.physics.is_some(), |d| {
                                            d.child(btn("Detach physics", ClearPhysics))
                                        })
                                        .child(btn("Duplicate   Ctrl+D", Duplicate))
                                        .child(
                                            row()
                                                .child(btn("Reserve ID", ReserveGarment(true)))
                                                .child(btn(
                                                    "Clear, keep ID",
                                                    ReserveGarment(false),
                                                )),
                                        )
                                        .when(self.p.addon, |d| {
                                            d.child(
                                                row()
                                                    .child(btn("Resolve IDs", ResolveIds))
                                                    .child(btn("Fill missing IDs", RepairIds)),
                                            )
                                        })
                                        .when(!self.p.keep_ids_on_remove, |r| {
                                            r.child(btn("Remove model", Remove))
                                        })
                                })
                                .child(Self::button(
                                    "Source and export IDs",
                                    ToggleSection(ItemSection::Identifiers),
                                    self.item_section == Some(ItemSection::Identifiers),
                                    cx,
                                ))
                                .when(self.item_section == Some(ItemSection::Identifiers), |d| {
                                    d.child(note(format!("Source · {} {:03}", i.slot, i.index)))
                                        .when_some(i.durty_origin.as_deref(), |d, origin| {
                                            d.child(note(format!(
                                                "Durty · {} {} {:03}",
                                                origin.gender, origin.slot, origin.drawable
                                            )))
                                            .when_some(
                                                origin
                                                    .creator
                                                    .as_ref()
                                                    .filter(|c| !c.name.is_empty()),
                                                |d, c| {
                                                    d.child(note(format!("Creator · {}", c.name)))
                                                },
                                            )
                                            .when(!origin.changed_at_import.is_empty(), |d| {
                                                d.child(note(format!(
                                                    "Changed at import · {}",
                                                    origin.changed_at_import.join(", ")
                                                )))
                                            })
                                            .when(!origin.model.is_empty(), |d| {
                                                d.child(note(origin.model.clone()))
                                            })
                                            .children(origin.textures.iter().map(|(id, name)| {
                                                note(format!("{id:02} · {name}"))
                                            }))
                                        })
                                        .child(Self::button(
                                            "Renumber all by gender and slot",
                                            Renumber,
                                            false,
                                            cx,
                                        ))
                                        .child({
                                            let resource = self
                                                .path
                                                .as_deref()
                                                .and_then(Path::file_stem)
                                                .and_then(|s| s.to_str())
                                                .unwrap_or_default();
                                            match self.tools.export_ids.lookup(
                                                &self.p.items,
                                                self.index,
                                                self.texture,
                                                self.p.addon,
                                                &self.p.layout().collection(resource, &i.gender, 0),
                                            ) {
                                                Some((collection, id, texture_id)) => {
                                                    col()
                                                        .gap_1()
                                                        .child(div().truncate().child(format!(
                                                            "Export · {collection}"
                                                        )))
                                                        .child(note(format!(
                                                            "Drawable ID {id}  ·  Texture ID {}",
                                                            texture_id
                                                        )))
                                                }
                                                None => col().child(note(
                                                    "No export ID for this variation.",
                                                )),
                                            }
                                        })
                                }),
                        )
                    });
                let left_handle = div()
                    .id("resize-left")
                    .debug_selector(|| "resize-left".into())
                    .w(px(6.))
                    .flex_none()
                    .cursor_col_resize()
                    .bg(rgb(ui::BORDER_SUBTLE))
                    .hover(|d| d.bg(rgb(ui::BORDER_STRONG)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, _| {
                            s.resizing_sidebar =
                                Some((true, f32::from(e.position.x), library_width));
                        }),
                    );
                let right_handle = div()
                    .id("resize-right")
                    .debug_selector(|| "resize-right".into())
                    .w(px(6.))
                    .flex_none()
                    .cursor_col_resize()
                    .bg(rgb(ui::BORDER_SUBTLE))
                    .hover(|d| d.bg(rgb(ui::BORDER_STRONG)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, _| {
                            s.resizing_sidebar =
                                Some((false, f32::from(e.position.x), inspector_width));
                        }),
                    );
                inspector_paging = panel_scroll.clone().or_else(|| {
                    (!self.expanded && !self.inspector_collapsed && self.tools.comparison.is_none())
                        .then(|| inspector_scroll.clone())
                });
                row()
                    .relative()
                    .items_stretch()
                    .gap_0()
                    .flex_1()
                    .min_h_0()
                    .when(!self.expanded && !self.library_collapsed, |d| {
                        d.child(library).child(left_handle)
                    })
                    .child(viewport)
                    .when(!self.expanded && !self.inspector_collapsed, |d| {
                        d.child(right_handle).child(self.inspector(
                            detail,
                            advanced,
                            texture_detail,
                            &inspector_scroll,
                            window,
                            cx,
                        ))
                    })
                    .when_some(panel_scroll.as_ref().filter(|_| outside_motion), |d, scroll| {
                        let margin = ((inspector_width - 312.) / 2.).max(4.);
                        d.child(
                            self.motion_controls(cx)
                                .track_scroll(scroll)
                                .right(px(margin))
                                .w(px(inspector_width - 2. * margin)),
                        )
                    })
            }
        };
        // Let the shortcut recorder receive F7 while choosing a chord.
        window.set_accessible_navigation_enabled(
            !self.palette.as_ref().is_some_and(|p| shortcuts::assigning(&p.prefix)),
        );
        let (modal, modal_scroll) = self.modal(window, cx);
        let command_rows = self.palette.as_ref().map(|p| self.window_commands(&p.query(), window.viewport_size().width.into())).unwrap_or_default();
        #[cfg(windows)]
        window.set_accessible_status(
            self.accessible_status(modal_scroll.as_ref(), &command_rows),
            "Tab moves between actions. F6 changes region. F7 explores visible controls. Use Tab or Shift+Tab, then Enter or Space. Escape leaves navigation. F1 lists commands.",
        );
        col()
            .relative()
            .size_full()
            .gap_0()
            .font_family("Segoe UI")
            .font_features(FontFeatures(Arc::new(vec![("tnum".into(),1)])))
            .text_sm()
            .line_height(relative(line_height))
            .text_color(rgb(ui::TEXT_PRIMARY))
            .bg(rgb(BASE))
            .track_focus(&self.focus)
            .on_mouse_move(cx.listener({
                let scroll_for_window = scroll.clone();
                move |s, e: &MouseMoveEvent, _, cx| {
                    if s.drag_number(e, cx) {
                        return;
                    }
                    if s.tools.dragging_wipe {
                        s.move_wipe(e, cx);
                        return;
                    }
                    if let Some((left, start_x, start_w)) = s.resizing_sidebar {
                        if e.pressed_button != Some(MouseButton::Left) {
                            s.resizing_sidebar = None;
                            return;
                        }
                        let dx = f32::from(e.position.x) - start_x;
                        if left {
                            s.inspector_width = inspector_width;
                            s.library_width = wardrobe::layouts::library_width(start_w + dx);
                        } else {
                            s.library_width = library_width;
                            s.inspector_width = wardrobe::layouts::inspector_width(start_w - dx);
                        }
                        cx.notify();
                        return;
                    }
                    if let Some(drag) = s.library_drag {
                        if e.pressed_button == Some(MouseButton::Left) {
                            drag.apply(&scroll_for_window,e.position.y);
                        } else {
                            s.library_drag=None;
                        }
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|s, _, _, cx| {
                    if s.orbit.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    // End the measurement on release even when no further move arrives.
                    if s.orbit.take().is_some() {
                        cx.notify();
                    }
                    s.finish_number(cx);
                    s.tools.dragging_wipe = false;
                    s.resizing_sidebar = None;
                    if s.library_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| {
                if !s.busy && !s.settings_modal && !s.build_wizard && s.context_menu.is_none()
                    && s.file_menu.is_none() && s.texture_sizes.is_none() && s.tools.label.is_none()
                    && s.details.is_none() && s.durty_picker.is_none() && s.palette.is_none()
                    && s.history_panel.is_none() && s.batch_review.is_none() && s.pack_review.is_none() && s.local_copies.is_none() && s.versions.is_none() && s.port_review.is_none() && s.changes.is_none() && s.shop_review.is_none() && s.review.is_none() && s.tools.editor.is_none() {
                    s.dropped = paths.paths().to_vec();
                    s.act(Action::DropFiles, cx)
                }
            }))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, window, cx| {
                if s.texture_sizes.is_some() {
                    if let Some(key) = import_scan::SizeReview::shortcut(e) {
                        s.size_key(key, cx);
                    }
                    return;
                }
                if s.cancel_number_drag() {
                    cx.notify();
                    if e.keystroke.key == "escape" {
                        return;
                    }
                }
                let key = &e.keystroke;
                if key.key == "f11" && key.modifiers == Modifiers::default() {
                    if !e.is_held {
                        window.toggle_fullscreen();
                    }
                    return;
                }
                if e.is_held && matches!(key.key.as_str(), "escape" | "enter") {
                    return;
                }
                if s.busy {
                    if e.keystroke.key == "escape" {
                        s.act(CancelOperation, cx);
                    }
                    return;
                }
                if s.history_panel.is_some() {
                    if e.keystroke.modifiers == Modifiers::default() && let Some(scroll) = &modal_scroll {
                        scroll.page(&e.keystroke.key, cx);
                    }
                    if !e.is_held {
                        match (e.keystroke.modifiers == gpui::Modifiers::control(), e.keystroke.key.as_str()) {
                            (_, "escape") => s.act(CloseModals,cx),
                            (true, "z") if !s.undo.is_empty() => s.act(Undo,cx),
                            (true, "y") if !s.redo.is_empty() => s.act(Redo,cx),
                            (_, "z") if key.modifiers == Modifiers::control_shift() && !s.redo.is_empty() => s.act(Redo,cx),
                            _ => {}
                        }
                    }
                    return;
                }
                if let Some(review) = s.batch_review.as_mut() {
                    match e.keystroke.key.as_str() {
                        "escape" if !e.is_held => s.act(PackDecision(false), cx),
                        "enter" if !e.is_held && e.keystroke.modifiers == gpui::Modifiers::default() => {
                            s.act(PackDecision(true), cx);
                        }
                        key => {
                            review.key(key);
                            cx.notify();
                        }
                    }
                    return;
                }
                if let Some(review) = s.pack_review.as_mut() {
                    let key = e.keystroke.key.as_str();
                    if review.comparing_maps() {
                        if !e.is_held && e.keystroke.modifiers == gpui::Modifiers::default() {
                            review.comparison_key(key, cx);
                        }
                        return;
                    }
                    if e.keystroke.modifiers == gpui::Modifiers::control() {
                        match key {
                            "f" => review.find("", &s.p.items),
                            "v" if !e.is_held => if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                                review.find(text.trim(), &s.p.items);
                            },
                            "up" | "down" => review.move_row(key == "down"),
                            "enter" if !e.is_held && review.confirm_key() => s.act(PackDecision(true), cx),
                            _ => return,
                        }
                    } else if let Some(key) = review_key(e, true) {
                        match key {
                            "escape" => if !review.cancel_jump() { s.act(PackDecision(false), cx); },
                            "space" if !e.is_held && review.activate_row(s.index, s.texture, cx) => return,
                            _ => review.key(key, e.keystroke.key_char.as_deref(), &s.p.items),
                        }
                    }
                    cx.notify();
                    return;
                }
                if s.local_copies.is_some() || s.versions.is_some() || s.settings_modal {
                    s.modal_key(e, modal_scroll.as_ref(), window, cx);
                    return;
                }
                if let Some(imports) = s.file_menu {
                    s.file_key(imports, e, cx);
                    return;
                }
                if e.keystroke.key=="escape" && (s.tools.view_panel || s.tools.motion_panel) && s.palette.is_none() && !s.build_wizard && s.context_menu.is_none() {
                    s.tools.view_panel=false;
                    s.tools.motion_panel=false;
                    cx.notify();
                    return;
                }
                if e.keystroke.key == "escape"
                    && (s.build_wizard || s.context_menu.is_some())
                {
                    s.act(CloseModals, cx);
                    return;
                }
                if let Some((target, _)) = s.context_menu {
                    s.context_key(target, e, cx);
                    return;
                }
                if s.build_wizard {
                    if matches!(e.keystroke.key.as_str(), "tab" | "space") {
                        s.modal_key(e, modal_scroll.as_ref(), window, cx);
                        return;
                    }
                    if e.keystroke.modifiers == Modifiers::default() && let Some(scroll) = &modal_scroll {
                        scroll.page(&e.keystroke.key, cx);
                    }
                    if !e.is_held && matches!(review_key(e, false), Some("down" | "up")) {
                        let count = if s.p.addon { 5 } else { 2 };
                        let step = if e.keystroke.key == "up" { count-1 } else { 1 };
                        s.act(SelectBuildTarget((s.selected_build_target()+step)%count),cx);
                        if let Some(scroll) = &modal_scroll {
                            scroll.reveal(window, cx);
                        }
                    }
                    if e.keystroke.key == "enter" && !e.is_held && e.keystroke.modifiers == gpui::Modifiers::control() {
                        s.submit_build_dialog(cx);
                    }
                    if review_key(e, false) == Some("f8") && !e.is_held {
                        s.build_wizard = false;
                        s.act(Tool(tools::Tool::Check),cx);
                    }
                    return;
                }
                if s.tools.tattoo_open && let Some(group)=&mut s.tools.tattoo_group {
                    let key=&e.keystroke;
                    match key.key.as_str(){
                        "escape"=>s.act(Tool(tools::Tool::TattooGroupCancel),cx),
                        "enter"=>s.act(Tool(tools::Tool::TattooGroupApply),cx),
                        "backspace"=>{group.pop();},
                        "a" if key.modifiers.control=>group.clear(),
                        "v" if key.modifiers.control=>{
                            if let Some(text)=cx.read_from_clipboard().and_then(|item|item.text()){
                                let text=text.trim();
                                if text.bytes().all(|b| b.is_ascii_alphanumeric() || b==b'_'){group.push_str(text);}
                            }
                        }
                        k if !key.modifiers.control && !key.modifiers.alt=>{
                            let text=key.key_char.as_deref().unwrap_or(k);
                            if text.len()==1 && (text.as_bytes()[0].is_ascii_alphanumeric() || text=="_"){group.push_str(text);}
                        }
                        _=>{}
                    }
                    cx.notify();
                    return;
                }
                if let Some(review) = &mut s.port_review {
                    let key = &e.keystroke;
                    let action = if key.modifiers == gpui::Modifiers::control() {
                        match key.key.as_str() {
                            "v" if !e.is_held => {
                                if let Some(text) = cx.read_from_clipboard().and_then(|item|item.text()) {
                                    review.append(text.trim());
                                }
                                cx.notify();
                                return;
                            }
                            "s" if !e.is_held && review.merge.is_some() => ExportMerge,
                            "enter" if !e.is_held && review.merge.is_some() => Tool(tools::Tool::Merge),
                            "backspace" => PortClear,
                            _ => return,
                        }
                    } else {
                        match review_key(e, true) {
                            Some("f2") => PortSort,
                            Some("escape") => review.back(),
                            Some("left" | "pageup") => PortPage(-1),
                            Some("right" | "pagedown") => PortPage(1),
                            Some("enter") => match review.enter() {
                                Some(action) => action,
                                None => return,
                            },
                            Some(k) => {
                                review.key(k, key.key_char.as_deref());
                                cx.notify();
                                return;
                            }
                            None => return,
                        }
                    };
                    s.act(action,cx);
                    return;
                }
                if let Some(review)=&mut s.shop_review {
                    if let Some(action)=review_key(e, false).and_then(|key| review.key(key)) {
                        s.act(action,cx);
                    }
                    cx.notify();
                    return;
                }
                if let Some(viewer) = &mut s.changes {
                    let key = &e.keystroke;
                    if key.modifiers == gpui::Modifiers::control() {
                        match key.key.as_str() {
                            "v" if !e.is_held => {
                                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                                    viewer.append(text.trim());
                                }
                            }
                            "backspace" => viewer.clear(),
                            _ => return,
                        }
                    } else if let Some(k) = review_key(e, true) {
                        let input = if k.chars().count() == 1 {
                            key.key_char.as_deref().unwrap_or(k)
                        } else {
                            k
                        };
                        if let Some(action) = viewer.key(input) {
                            s.act(action, cx);
                        }
                    }
                    cx.notify();
                    return;
                }
                if !reviewing && !e.is_held && key.key == "f" && key.modifiers == Modifiers::alt()
                    && s.tools.editor.is_none() && s.tools.label.is_none() && s.palette.is_none() {
                    s.slot_picker_open = false;
                    s.file_menu = Some(false);
                    s.file_cursor = 0;
                    cx.notify();
                    return;
                }
                if s.quick.is_some() && s.palette.is_none()
                    && !(key.key == "f1" && key.modifiers == Modifiers::default()
                         || key.key == "k" && key.modifiers == Modifiers::control()) {
                    if s.viewport_key(e, cx) {
                        return;
                    }
                    if let Some(action) = quick_look::shortcut(&e.keystroke) {
                        s.act(action, cx);
                    }
                    return;
                }
                if s.details.is_some() {
                    s.details_key(e, cx);
                    return;
                }
                if s.durty_picker.is_some(){s.durty_key(e,cx);return;}
                if let Some(review) = &mut s.review {
                    let key = &e.keystroke;
                    if matches!(key.key.as_str(), "enter" | "escape") && review_key(e, false).is_none() {
                        return;
                    }
                    if review.search_key(
                        e,
                        || cx.read_from_clipboard().and_then(|item| item.text()),
                        |text| cx.write_to_clipboard(ClipboardItem::new_string(text)),
                    ) {
                        cx.notify();
                        return;
                    }
                    if let Some(action) = review_key(e, false).and_then(|key| review.shortcut(key)) {
                        s.act(action, cx);
                    }
                    return;
                }
                if key.modifiers == Modifiers::alt()
                    && matches!(key.key.as_str(), "pageup" | "pagedown" | "home" | "end")
                    && s.palette.is_none() && s.tools.comparison.is_none()
                    && !s.tools_menu_open && !s.slot_picker_open
                    && let Some(handle) = &inspector_paging
                {
                    tools::scroll_page(handle, &key.key, cx);
                    return;
                }
                if s.tools.comparison.is_some() && s.palette.is_none() && e.keystroke.key == "escape" {
                    s.act(Tool(tools::Tool::CloseComparison), cx);
                    return;
                }
                if let Some(draft) = &mut s.tools.label {
                    let labels = &s.p.items[s.index].labels;
                    let key = &e.keystroke;
                    if let Some(series) = &mut draft.series
                        && series.key(&key.key, key.modifiers.control) {
                        cx.notify();
                        return;
                    }
                    let result = match key.key.as_str() {
                        "escape" => {
                            s.act(Tool(tools::Tool::CancelName), cx);
                            return;
                        }
                        "tab" => {
                            draft.focus(!draft.editing_code);
                            Ok(())
                        }
                        "enter" if draft.editing_code => {
                            draft.focus(false);
                            Ok(())
                        }
                        "enter" => {
                            s.act(Tool(tools::Tool::ApplyName(false)), cx);
                            return;
                        }
                        "a" if key.modifiers.control => {
                            draft.selected = true;
                            Ok(())
                        }
                        "v" if key.modifiers.control => {
                            if let Some(text) =
                                cx.read_from_clipboard().and_then(|item| item.text())
                            {
                                draft.input(labels, Some(&text))
                            } else {
                                return;
                            }
                        }
                        _ if key.modifiers.control => return,
                        "backspace" => draft.input(labels, None),
                        "space" => draft.input(labels, Some(" ")),
                        k => {
                            let text = key.key_char.as_deref().unwrap_or(k);
                            if text.chars().count() != 1 {
                                return;
                            }
                            draft.input(labels, Some(text))
                        }
                    };
                    if let Err(e) = result {
                        s.message = e.to_string();
                    }
                    cx.notify();
                    return;
                }
                if let Some(mut palette) = s.palette.take() {
                    let key = &e.keystroke;
                    let assigning = shortcuts::assigning(&palette.prefix);
                    let jump = palette.input.text.is_empty() || key.modifiers.control;
                    match key.key.as_str() {
                        "escape" | "enter" if review_key(e, false).is_none() => {}
                        "escape" => {
                            cx.notify();
                            return;
                        }
                        "enter" => {
                            let action = s.window_commands(&palette.query(), window.viewport_size().width.into()).get(palette.selected).map(|r| r.1);
                            if let Some(a) = action {
                                s.act(a, cx);
                                cx.notify();
                                return;
                            }
                        }
                        "up" => palette.selected = palette.selected.saturating_sub(1),
                        "pageup" => {
                            let step = shortcuts::Palette::rows(window.viewport_size().height);
                            palette.selected = palette.selected.saturating_sub(step);
                        }
                        "home" if jump => palette.selected = 0,
                        "down" | "pagedown" | "end" if key.key != "end" || jump => {
                            let step = shortcuts::Palette::rows(window.viewport_size().height);
                            let last = s.window_commands(&palette.query(), window.viewport_size().width.into()).len().saturating_sub(1);
                            palette.selected = match key.key.as_str() {
                                "down" => (palette.selected + 1).min(last),
                                "pagedown" => (palette.selected + step).min(last),
                                _ => last,
                            };
                        }
                        k if assigning => {
                            if shortcuts::handle_picker(&mut palette.prefix, k, key.modifiers) {
                                palette.selected = 0;
                            }
                        }
                        _ => {
                            let before = palette.input.text.clone();
                            palette.input.handle_key(
                                e,
                                || cx.read_from_clipboard().and_then(|item| item.text()),
                                |text| cx.write_to_clipboard(ClipboardItem::new_string(text)),
                            );
                            if palette.input.text != before {
                                palette.selected = 0;
                            }
                        }
                    }
                    s.palette = Some(palette);
                    cx.notify();
                    return;
                }
                if let Some((slot, input)) = &mut s.subfolder_draft {
                    let slot = *slot;
                    match e.keystroke.key.as_str() {
                        "escape" => {
                            s.subfolder_draft = None;
                            s.message = "Subfolder cancelled.".into();
                        }
                        "enter" if key.modifiers == Modifiers::default() => {
                            let target_name = std::mem::take(&mut input.text);
                            s.subfolder_draft = None;
                            s.assign_subfolder(slot, &target_name);
                        }
                        _ => {
                            input.handle_key(
                                e,
                                || cx.read_from_clipboard().and_then(|item| item.text()),
                                |text| cx.write_to_clipboard(ClipboardItem::new_string(text)),
                            );
                        }
                    }
                    cx.notify();
                    return;
                }
                if s.tools.size_draft.is_some() {
                    let key = match e.keystroke.key.as_str() {
                        "escape" => 'x',
                        "backspace" => 'b',
                        "enter" => 'e',
                        "tab" => 't',
                        k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => {
                            char::from(k.as_bytes()[0])
                        }
                        _ => return,
                    };
                    s.act(Action::Tool(tools::Tool::SizeKey(key)), cx);
                    return;
                }
                if let Some(code) = &mut s.tools.hex {
                    let key = &e.keystroke;
                    match key.key.as_str() {
                        "escape" => s.tools.hex = None,
                        "enter" => match s.tools.commit_color() {
                            Ok(()) => s.message = "Brush colour updated.".into(),
                            Err(err) => s.message = err.to_string(),
                        },
                        "backspace" => {
                            code.pop();
                        }
                        "v" if key.modifiers.control => {
                            if let Some(text) =
                                cx.read_from_clipboard().and_then(|item| item.text())
                            {
                                s.replace_brush_hex(&text);
                            }
                        }
                        k if !key.modifiers.control
                            && k.len() == 1
                            && k.as_bytes()[0].is_ascii_hexdigit()
                            && code.len() < 6 =>
                        {
                            code.push_str(&k.to_ascii_uppercase())
                        }
                        _ => return,
                    }
                    cx.notify();
                    return;
                }
                if e.keystroke.key=="escape" && s.tools.editor.is_some() && !s.tools.sampling && s.tools.rename.is_none() {
                    if s.tools.wipe.is_some() {
                        s.act(Tool(tools::Tool::Wipe), cx);
                    } else if s.tools.side_by_side {
                        s.act(Tool(tools::Tool::SideBySide), cx);
                    } else if s.tools.editor.as_ref().unwrap().layers().is_empty() {
                        s.act(Tool(tools::Tool::Cancel),cx);
                    } else {
                        s.tools.painting=false;
                        s.message="Painting paused. Apply to a copy, discard or keep editing.".into();
                        cx.notify();
                    }
                    return;
                }
                if s.tools.sampling && e.keystroke.key == "escape" {
                    s.tools.sampling = false;
                    cx.notify();
                    return;
                }
                if s.inline_edit_key(e, cx) {
                    return;
                }
                if s.p.items.is_empty() && s.tools.catalog.is_some() && e.keystroke.key=="escape"{s.tools.catalog=None;cx.notify();return;}
                if s.tools.tattoo_open && s.tattoo_view_key(e, cx) {
                    return;
                }
                if s.tools.tattoo_open && !e.keystroke.modifiers.control {
                    let Some(key) = review_key(e, false) else { return };
                    match key {
                        "z" => s.act(Tool(tools::Tool::TattooZone), cx),
                        "x" => s.act(Tool(tools::Tool::TattooGender), cx),
                        "escape"=>s.act(Tool(tools::Tool::TattooPanel),cx),
                        "g" if !s.tools.tattoo.badge=>s.act(Tool(tools::Tool::TattooGroup),cx),
                        "c" if !s.tools.tattoo.badge=>s.act(Tool(tools::Tool::TattooFacing),cx),
                        "u"=>if let Some(i)=s.tools.tattoo.saved_index(&s.p.tattoos){
                            s.act(Tool(tools::Tool::TattooUpdate(i)),cx);
                        },
                        k if k.len()==1 && matches!(k.as_bytes()[0],b'1'..=b'9')=>{
                            let i=(k.as_bytes()[0]-b'1') as usize;
                            if i<s.p.tattoos.len(){s.act(Tool(tools::Tool::TattooPick(i)),cx);}
                        }
                        "p"=>s.act(Tool(tools::Tool::TattooArt),cx),
                        "a"=>s.act(Tool(tools::Tool::TattooAdd),cx),
                        "f"=>s.act(Tool(tools::Tool::TattooFolder),cx),
                        _=>{}
                    }
                    return;
                }
                let library_visible = !s.p.items.is_empty() && !s.expanded && !s.library_collapsed;
                if library_visible && !s.build_wizard && s.context_menu.is_none()
                    && s.tools.editor.is_none() && !s.tools.tattoo_open {
                    if e.keystroke.modifiers == Modifiers::alt() && e.keystroke.key == "down" {
                        if !e.is_held {
                            s.act(ToggleSlotPicker, cx);
                        }
                        return;
                    }
                    if s.slot_picker_open {
                        if matches!(e.keystroke.key.as_str(), "tab" | "f1" | "f6" | "f8") || e.keystroke.modifiers.control {
                            s.slot_picker_open = false;
                            cx.notify();
                        } else {
                            let last = pack::SLOTS.len();
                            let cursor = s.slot_cursor;
                            let page = category_page(window.viewport_size().height);
                            match review_key(e, false) {
                                Some("up") => s.slot_cursor = cursor.saturating_sub(1),
                                Some("down") => s.slot_cursor = (cursor + 1).min(last),
                                Some("pageup") => s.slot_cursor = cursor.saturating_sub(page),
                                Some("pagedown") => s.slot_cursor = (cursor + page).min(last),
                                Some("home") => s.slot_cursor = 0,
                                Some("end") => s.slot_cursor = last,
                                Some("escape") => s.slot_picker_open = false,
                                Some("enter" | "space") => {
                                    if let Some(slot) = category_options().nth(cursor) {
                                        s.act(FilterSlot(slot), cx);
                                    }
                                }
                                _ => return,
                            }
                            cx.notify();
                            return;
                        }
                    }
                }
                if library_visible && s.keyboard_region.is_some() && s.query.as_ref().is_some_and(|q| q.editing)
                    && !e.keystroke.modifiers.control && e.keystroke.key.chars().count() == 1 {
                    s.keyboard_region = None;
                }
                if !s.p.items.is_empty() && s.tools.editor.is_none() && !s.tools.tattoo_open
                    && !s.build_wizard && s.context_menu.is_none() && s.workspace_key(e,cx) {
                    s.tools.mesh_cursor = None;
                    return;
                }
                if library_visible && s.tools.editor.is_none() && !matches!(e.keystroke.key.as_str(), "up" | "down" | "f1" | "f8")
                    && !(e.keystroke.modifiers.control
                        && matches!(e.keystroke.key.as_str(), "k" | "f" | "w" | "s" | "z" | "y"))
                    && s.query.as_ref().is_some_and(|q| q.editing)
                {
                    match e.keystroke.key.as_str() {
                        "escape" if s.wardrobe.mode == wardrobe::Mode::Compare => {
                            s.query = None;
                            s.search_input.clear();
                        }
                        "escape" => s.act(ClearSearch, cx),
                        "enter" => {
                            if let Some(j) = s.library_step(None, true) {
                                s.act(Select(j), cx);
                            }
                        }
                        _ => {
                            if let Some(q) = &mut s.query {
                                if s.search_input.text != q.text {
                                    s.search_input.set_text(q.text.clone());
                                }
                                if s.search_input.handle_key(
                                    e,
                                    || cx.read_from_clipboard().and_then(|item| item.text()),
                                    |text| cx.write_to_clipboard(ClipboardItem::new_string(text)),
                                ) {
                                    if q.text != s.search_input.text {
                                        q.change(|text| text.clone_from(&s.search_input.text));
                                    }
                                } else {
                                    return;
                                }
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                if s.start_key(e, &start_scroll, cx) {
                    return;
                }
                if !s.p.items.is_empty() && !s.tools.tattoo_open && !s.build_wizard
                    && s.context_menu.is_none() && s.tools.rename.is_none() && s.viewport_key(e,cx) {
                    return;
                }
                if !s.p.items.is_empty() && s.tools.editor.is_none() && !s.tools.tattoo_open
                    && !s.build_wizard && s.context_menu.is_none() && s.keyboard_region.is_none()
                    && let Some(action) = shortcuts::lookup(e, s) {
                    s.act(action,cx);
                    return;
                }
                let mods = e.keystroke.modifiers;
                let name = e.keystroke.key.as_str();
                if mods.alt || mods.platform || mods.function
                    || (mods.shift && !matches!((mods.control, name),
                        (true, "s" | "tab" | "z") | (false, "space" | "f8" | "f10" | "left" | "right")))
                    || (e.is_held && (mods.control || !matches!(name, "left" | "right" | "up" | "down" | "pageup" | "pagedown" | "space" | "f8"))) {
                    return;
                }
                let a = match (mods.control, name) {
                    (false, "f1") | (true, "k") if s.tools.editor.is_none() => {
                        s.act(Commands, cx);
                        return;
                    }

                    (true, digit @ ("1" | "2" | "3" | "4" | "5" | "6"))
                        if !s.p.items.is_empty()
                            && s.tools.editor.is_none()
                            && !s.tools.tattoo_open
                            && !e.keystroke.modifiers.shift
                            && !e.keystroke.modifiers.alt =>
                    {
                        Tool(tools::Tool::Page(digit.as_bytes()[0] - b'1'))
                    }
                    (true, "tab") => Tab((s.active
                        + if e.keystroke.modifiers.shift {
                            s.tabs.len()
                        } else {
                            1
                        })
                        % (s.tabs.len() + 1)),
                    (false, "escape") if s.wardrobe.mode == wardrobe::Mode::Compare => Browser(wardrobe::Change::CloseComparison),
                    (false, "escape") if s.tools.marked_rows.is_some() || (library_visible
                        && (s.query.is_some() || s.issues_only || s.wardrobe.has_filter())) => ClearSearch,
                    (true, "w") => CloseTab,
                    (true, "a") if !s.p.items.is_empty() => Tool(tools::Tool::MarkMatches),
                    (true, "f") => Search,
                    (false, "f") if s.view.is_some() && !s.tools.tattoo_open => FitView,
                    (true, "n") => New,
                    (true, "o") => Open,
                    (true, "s") if s.tools.editor.is_some() => Tool(tools::Tool::SaveStack),
                    (true, "s") if e.keystroke.modifiers.shift => SaveAs,
                    (true, "s") => Save,
                    (true, "i") => Import,
                    (true, "b") => Build,
                    (true, "z") if mods.shift && s.tools.editor.is_some() => Tool(tools::Tool::Layer(tools::LayerAction::Redo)),
                    (true, "z") if mods.shift => Redo,
                    (true, "z") if s.tools.editor.is_some() => Tool(tools::Tool::UndoPaint),
                    (true, "y") if s.tools.editor.is_some() => {
                        Tool(tools::Tool::Layer(tools::LayerAction::Redo))
                    }
                    (true, "z") => Undo,
                    (true, "d") => Duplicate,
                    (true, "y") => Redo,
                    (false, key @ ("home" | "end" | "pageup" | "pagedown"))
                        if !s.p.items.is_empty() && !s.busy && s.tools.editor.is_none()
                            && !s.tools.tattoo_open && !s.build_wizard && s.context_menu.is_none()
                            && s.keyboard_region.is_none() && !e.keystroke.modifiers.alt
                            && !e.keystroke.modifiers.shift =>
                    {
                        let target = match key {
                            "home" | "end" => s.library_step(None, key == "home"),
                            _ => {
                                let height = scroll.0.borrow().last_item_size
                                    .map_or(0., |size| f32::from(size.item.height));
                                s.library_page(height, library_width, key == "pagedown")
                            }
                        };
                        if let Some(j) = target && j != s.index {
                            s.act(Select(j), cx);
                        }
                        return;
                    }
                    (false, "up") => Prev,
                    (false, "down") => Next,
                    (false, "r")
                        if !e.is_held && !s.p.items.is_empty() && s.tools.editor.is_none() =>
                    {
                        Turntable
                    }
                    (false, "escape") if s.turntable.is_some() => Turntable,
                    (false, key @ ("left" | "right"))
                        if e.keystroke.modifiers == gpui::Modifiers::shift() && s.tools.wipe.is_some() =>
                    {
                        let step = if key == "left" { -0.05 } else { 0.05 };
                        s.tools.wipe = s.tools.wipe.map(|x| (x + step).clamp(0.01, 0.99));
                        cx.notify();
                        return;
                    }
                    (false, "left") => Left,
                    (false, "right") => Right,
                    (false, "space") if e.keystroke.modifiers.shift => PreviousTexture,
                    (false, "space") => Texture,
                    (false, "delete") => Remove,
                    (false, "f8")
                        if (!s.p.items.is_empty() || !s.p.makeup.is_empty() || !s.p.tattoos.is_empty())
                            && s.tools.editor.is_none()
                            && !s.tools.tattoo_open =>
                    {
                        Tool(s.tools.issue_action(e.keystroke.modifiers.shift))
                    }
                    (false, "f5") => Refresh,
                    (false, "escape") if s.tools.comparing => Tool(tools::Tool::ShowPinned),
                    (false, "escape") if s.tools.wipe.is_some() => Tool(tools::Tool::Wipe),
                    (false, "escape") if s.tools.side_by_side => Tool(tools::Tool::SideBySide),
                    (false, "escape") if s.expanded => Expand,
                    (false, "escape") if cx.try_global::<ImageExport>().is_some_and(|job| job.cancel.is_some()) => CancelOperation,
                    (false, "escape") if s.import_job.strong_count() > 0 => {
                        s.cancel_import_scan(cx);
                        return;
                    }
                    (false, "escape") if s.tools_menu_open => ToggleToolsMenu,
                    (false, "f10") if e.keystroke.modifiers == gpui::Modifiers::shift() && !s.p.items.is_empty() && s.tools.editor.is_none() => {
                        if !e.is_held {
                            s.open_context(MenuTarget::Garment(s.index), point(px(24.), px(96.)), cx);
                        }
                        return;
                    }
                    (false, "f10") if !s.p.items.is_empty() => Expand,
                    _ => return,
                };
                s.act(a, cx)
            }))
            .child(bar)
            .when(!reviewing && !editing && !self.busy && !self.p.items.is_empty() && !self.tools.tattoo_open && self.quick.is_none(), |d| {
                d.when_some(self.keyboard_region, |d,(region,index)| {
                    let (name, actions) = self.region_actions(region);
                    d.child(row().id("workspace-keyboard").flex_wrap().bg(rgb(ui::BG_CARD)).px_3().py_1().gap_2()
                        .child(name)
                        .children(actions.iter().copied().enumerate().map(|(i,(label,action))| {
                            start::highlight(Self::button(label,action,false,cx), i == index)
                        }))
                        .child(note("F6 region   F7 controls   Tab move   Enter run   Esc close"))
                        .when(region == 1, |bar| bar.child(note("Ctrl+arrows pan · Ctrl+Shift+arrows orbit · +/− zoom"))))
                })
            })
            .when(!reviewing && !editing && self.tools_menu_open && self.path.is_some() && !self.busy, |d| {
                d.child(
                    row()
                        .flex_wrap()
                        .when(window.viewport_size().width < px(1280.), |b| {
                            b.children([("New", New, true), ("Open", Open, true), ("Undo", Undo, !self.undo.is_empty()), ("Redo", Redo, !self.redo.is_empty())].into_iter().map(|(label, action, enabled)| {
                                ui::styled_button_enabled(label,label,ui::BtnStyle::Chip(false),enabled)
                                    .when(enabled, |b| b.on_click(cx.listener(move |s,_,_,cx| {
                                        s.act(action,cx);
                                    })))
                            }))
                        })
                        .px_4()
                        .py_2()
                        .gap_2()
                        .bg(rgb(ui::BG_CARD))
                        .border_b_1()
                        .border_color(rgb(ui::BORDER_SUBTLE))
                        .child(
                            ui::styled_button("tb-tattoo", "Tattoo editor", ui::BtnStyle::Chip(false))
                                .on_click(cx.listener(|s, _, _, cx| s.act(Tool(tools::Tool::TattooPanel), cx))),
                        )
                        .child(
                            ui::styled_button("tb-makeup", "Makeup from PNG", ui::BtnStyle::Chip(false))
                                .on_click(cx.listener(|s, _, _, cx| s.act(Tool(tools::Tool::Makeup), cx))),
                        )
                        .child(
                            ui::styled_button("tb-port", "Port FiveM resource", ui::BtnStyle::Chip(false))
                                .on_click(cx.listener(|s, _, _, cx| s.act(Tool(tools::Tool::Port), cx))),
                        )
                        .child(
                            ui::styled_button("tb-compare", "Compare project", ui::BtnStyle::Chip(false))
                                .on_click(cx.listener(|s, _, _, cx| s.act(CompareProject, cx))),
                        )
                        .when(!self.p.items.is_empty() && self.tools.editor.is_none() && !self.tools.tattoo_open, |d| d.child(
                            ui::styled_button("tb-optimise", "Optimise entire pack…", ui::BtnStyle::Chip(false))
                                .on_click(cx.listener(|s, _, _, cx| s.act(Tool(tools::Tool::OptimisePack), cx))),
                        ))
                        .child({
                            let button = ui::styled_button("tb-fullproj", "Project panel", ui::BtnStyle::Chip(false));
                            #[cfg(all(test, feature = "ui-tests"))]
                            let button = button.debug_selector(|| "tb-fullproj".to_owned());
                            button.on_click(cx.listener(|s, _, _, cx| s.act(Tool(tools::Tool::Page(4)), cx)))
                        }),
                )
            })
            .when(
                self.path.is_some()
                    && !self.tabs.is_empty()
                    && !reviewing,
                |d| {
                    let mut strip = row().id("projects").overflow_x_scroll().flex_1().min_w_0();
                    for (index, tab) in self.documents().enumerate() {
                        let Some(path) = &tab.path else { continue };
                        let name = path.file_stem().unwrap_or_default().to_string_lossy();
                        let unsaved = tab.needs_close_prompt(false);
                        strip = strip.child(
                            div()
                                .id(("project", index))
                                .accessible_name(format!("Project tab, {}{}{}", path.display(),
                                    if index == self.active { ", active" } else { "" },
                                    if unsaved { ", unsaved" } else { "" }))
                                .flex_none()
                                .cursor_pointer()
                                .rounded_md()
                                .px_3()
                                .py_1()
                                .bg(rgb(if index == self.active {
                                    ui::ACCENT_SOFT
                                } else {
                                    ui::BG_PANEL
                                }))
                                .border_1()
                                .border_color(rgb(if index == self.active {
                                    ui::BORDER_STRONG
                                } else {
                                    ui::BORDER_SUBTLE
                                }))
                                .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                                .flex().items_center().gap_1().child(ui::icon("\u{e8a5}"))
                                    .child(format!("{}{}", name, if unsaved { " •" } else { "" }))
                                .on_mouse_down(MouseButton::Right,cx.listener(move |s,e: &MouseDownEvent,_,cx| {
                                    s.open_context(MenuTarget::Project(index), e.position, cx);
                                }))
                                .on_mouse_down(MouseButton::Middle,cx.listener(move |s,_,_,cx| {
                                    cx.stop_propagation();
                                    if !s.busy && s.active!=index {s.act(Tab(index),cx);}
                                    if !s.busy && s.active==index {s.act(CloseTab,cx);}
                                }))
                                .on_click(cx.listener(move |s, _, _, cx| s.act(Tab(index), cx))),
                        );
                    }
                    d.child(row().px_3().py_1().child(strip).child(Self::button(
                        "Close tab",
                        CloseTab,
                        false,
                        cx,
                    )))
                },
            )
            .child(body)
            .when_some(
                self.tools
                    .output
                    .as_ref()
                    .filter(|_| !self.busy && !reviewing),
                |d, output| {
                    let ensure_cmd = self.ensure_command();
                    let label = if output.path.file_name().is_some_and(|name| name == pack_optimise::REPORT_FILE) {
                        "Optimisation report"
                    } else {
                        "Exported"
                    };
                    d.child(
                        row()
                            .px_4()
                            .py_2()
                            .bg(rgb(ui::SUCCESS_BG))
                            .border_t_1()
                            .border_color(rgb(ui::SUCCESS_BORDER))
                            .child(ui::badge(label, ui::Tone::Success))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                    .child(output.path.display().to_string()),
                            )
                            .when_some(ensure_cmd, |r, cmd| {
                                r.child(
                                    ui::styled_button(
                                        "copy-ensure-btn",
                                        format!("Copy `{cmd}`"),
                                        ui::BtnStyle::Secondary,
                                    )
                                    .on_click(cx.listener(|s, _, _, cx| s.act(CopyEnsure, cx))),
                                )
                            })
                            .child(Self::button("Show in Explorer", RevealOutput, false, cx))
                            .child(Self::button("Copy path", CopyOutput, false, cx)),
                    )
                },
            )
            .child(
                row()
                    .bg(rgb(PANEL))
                    .border_t_1()
                    .border_color(rgb(ui::BORDER_SUBTLE))
                    .px_3()
                    .py(px(1.)).text_xs()
                    .when(
                        (n > 0 || !self.p.makeup.is_empty() || !self.p.tattoos.is_empty())
                            && !self.busy
                            && !reviewing
                            && self.tools.editor.is_none()
                            && !self.tools.tattoo_open
                            && !self.expanded,
                        |bar| {
                            let total = self.tools.visible_issue_count();
                                let ready=matches!(self.tools.issue_action(false),tools::Tool::StepIssue(_));
                                bar.child(ui::styled_button_enabled("issue-prev","Prev",ui::BtnStyle::Ghost,ready)
                                    .accessible_name("Previous issue")
                                    .when(ready,|b|b.on_click(cx.listener(|s,_,_,cx|s.act(Tool(tools::Tool::StepIssue(true)),cx)))))
                                .child(div().w(px(108.)).text_center().text_color(rgb(MUTED)).child(match self.tools.issue_cursor {
                                    Some(id)=>format!("{} / {total}",self.tools.issue_position(id)+1),
                                    None=>format!("{total} issue{}",if total==1{""}else{"s"}),
                                }))
                                .child(ui::styled_button_enabled("issue-next","Next",ui::BtnStyle::Ghost,ready)
                                    .accessible_name("Next issue")
                                    .when(ready,|b|b.on_click(cx.listener(|s,_,_,cx|s.act(Tool(tools::Tool::StepIssue(false)),cx)))))
                        },
                    )
                    .when(self.tools.editor.is_some() && !self.busy, |bar| {
                        if let Some(name) = &self.tools.rename {
                            return bar.child("Layer name").child(name.render("Type a name", true, cx, |s| s.tools.rename.as_mut())
                                .id("layer-name-input")
                                .accessible_name("Layer name")
                                .accessible_value(name.text.clone())
                                .accessible_focused(true)
                                .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                                    if let Some(input) = &mut s.tools.rename {
                                        let value = text.trim_end_matches(['\r', '\n']);
                                        if value.len() <= 80 && !value.chars().any(char::is_control) {
                                            input.set_text(value);
                                        } else {
                                            s.message = "Layer names allow up to 80 bytes and no control characters.".into();
                                        }
                                        cx.notify();
                                    }
                                })))
                                .child("Enter applies · Esc cancels");
                        }
                        if let Some(hex) = &self.tools.hex {
                            return bar.child(div().id("brush-colour-input")
                                .accessible_name("Brush colour, six hexadecimal digits")
                                .accessible_value(hex.clone())
                                .accessible_focused(true)
                                .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                                    s.replace_brush_hex(text);
                                    cx.notify();
                                }))
                                .child(format!("Brush colour #{hex} · Enter applies · Esc cancels")));
                        }
                        bar.child(div().min_w_0().truncate().child(if self.tools.sampling {
                            "Arrows move · Alt moves faster · Space picks colour · Esc cancels"
                        } else if self.tools.painting && self.tools.wipe.is_some() {
                            "Arrows move · Space dabs · Shift+Left/Right adjust wipe · Esc ends wipe"
                        } else if self.tools.painting {
                            "Arrows move · Alt moves faster · Space dabs · Shift+arrows draw · [ ] size · Ctrl+Enter applies to a copy"
                        } else {
                            "B paint · E restore · I pick · C colour · Ctrl+S save layers · Ctrl+Enter apply to copy · Ctrl+Delete discard…"
                        }))
                    })
                    .child(div().flex_1())
                    .when(n > 0 && !reviewing && !self.busy && self.tools.editor.is_none() && !self.tools.tattoo_open && self.keyboard_region.is_none() && self.quick.is_none(), |bar| {
                        bar.child(ui::styled_button("keyboard-controls","↑ ↓ garments   F8 issues   Ctrl+K commands   F6 regions   F7 controls",ui::BtnStyle::Ghost)
                            .accessible_name("F6 changes region. F7 explores visible controls. Arrow keys select garments. F8 checks issues. Ctrl+K opens Commands.")
                            .on_click(cx.listener(|s,_,_,cx| {s.keyboard_region=Some((0,0));cx.notify();})))
                    })
                    .when(
                        self.frame.is_some() && !self.busy && self.quick.is_none()
                            && !reviewing && !self.tools.tattoo_open
                            && !self.tools.comparing && !self.frame_status.label.is_empty(),
                        |bar| {
                            let detail = self.frame_rate.detail(&self.frame_status.detail);
                            let label = self.frame_rate.label(&self.frame_status.label);
                            bar.child(div().id("preview-renderer").flex_none().w(px(158.))
                                .accessible_name(format!("Preview renderer, {}", FrameStatus::backend(&self.renderer).0))
                                .text_right().pr_2().text_xs().text_color(rgb(self.frame_status.color))
                                .child(label)
                                .tooltip(move |_, cx| cx.new(|_| ButtonHint(detail.clone())).into()))
                        },
                    ),
            )
                    .when(!self.busy && cx.try_global::<ImageExport>().is_some_and(|job| job.cancel.is_some()), |bar| {
                        let job = cx.global::<ImageExport>();
                        let label = job.cancel.as_ref().and_then(|handle| handle.status());
                        let frame = job.status.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if frame.is_empty() { return bar; }
                        bar.child(row().absolute().bottom(px(32.)).left_2().bg(rgb(PANEL)).p_1().child(div().px_2().child(frame))
                           .child(Self::button(label.unwrap_or("Cancel GIF"),CancelOperation,false,cx)))
                    })
            .when_some(self.import_job.upgrade().filter(|_| !self.busy), |bar,job| {
                bar.child(self.import_progress(&job,cx))
            })
            .when(self.notice.1 && !self.busy,|d|{
                let full=SharedString::from(self.notice.0.clone());
                d.child(div().id("notice").absolute().right_2().bottom(px(72.)).max_w(relative(0.55))
                    .px_2().py_1().text_xs().bg(rgb(ui::BG_CONTROL)).border_1().border_color(rgb(ui::BORDER_STRONG))
                    .accessible_name(format!("Dismiss notice. {full}"))
                    .cursor_pointer().truncate().child(full.clone())
                    .tooltip(move|_,cx|cx.new(|_|ButtonHint(full.clone())).into())
                    .on_click(cx.listener(|s,_,_,cx|{s.notice.1=false;cx.notify();})))
            })
            .when_some(self.file_menu.filter(|_| !self.busy), |d, imports| d.child(self.file_dropdown(imports,cx)))
            .when_some(self.palette.as_ref(), |d, palette| {
                let q = &palette.query();
                let commands = command_rows;
                let count = commands.len();
                let rows = shortcuts::Palette::rows(window.viewport_size().height);
                let selected = palette.selected.min(count.saturating_sub(1));
                let first = selected / rows * rows;
                let moving = q.starts_with("Position ") || q.starts_with("Start at ");
                let block = q.starts_with("Start at ");
                let price = q.starts_with("Price  $ ");
                let assigning = shortcuts::assigning(q);
                let hint = if assigning {
                    "Ctrl or Ctrl+Shift and a letter or F-key · Tab for Ctrl · Backspace to go back · Enter to assign"
                } else if price {
                    "Enter to save · Esc to cancel"
                } else if q.starts_with("Clips > ") {
                    "↑ ↓ · Enter to select clip · Esc to close"
                } else if q.starts_with("Presets > ") {
                    "↑ ↓ · Enter to restore frame · Esc to close"
                } else if q.starts_with("Tags > ") {
                    "Enter to toggle · Esc to close"
                } else if q.starts_with("Store > ") {
                    "↑ ↓ · Enter to assign · Esc to cancel"
                } else if block || moving {
                    "Enter to move · Esc to cancel"
                } else {
                    "↑ ↓ · Enter to run · Esc to close"
                };
                let mut list = col().gap(px(2.)).p_2();
                if commands.is_empty() {
                    let message = if price {
                        "Enter a whole amount from 0 to 2147483647".to_owned()
                    } else if block {
                        format!(
                            "Enter the first position from 1 to {}",
                            self.p.items.len().saturating_sub(self.tools.selected.len())
                                + 1
                        )
                    } else if moving {
                        format!("Enter a project position from 1 to {}", self.p.items.len())
                    } else if q.starts_with("Clips > ") {
                        "No matching clips".to_owned()
                    } else if q == "Presets > " {
                        "No saved presets for this character. Use Motion → Save preset.".to_owned()
                    } else if q.starts_with("Presets > ") {
                        "No matching presets".to_owned()
                    } else if shortcuts::assigning(q) {
                        shortcuts::unavailable(q)
                    } else {
                        "No matching commands".to_owned()
                    };
                    list = list.child(
                        div()
                            .id("empty-commands")
                            .accessible_name(message.clone())
                            .accessible_focused(assigning)
                            .px_3()
                            .py_2()
                            .text_xs()
                            .text_color(rgb(ui::TEXT_MUTED))
                            .child(message),
                    );
                } else {
                    for (index, (label, a)) in commands
                        .into_iter()
                        .enumerate()
                        .skip(first)
                        .take(rows)
                    {
                        let active = index == selected;
                        let checked = matches!(a, Action::ToggleRestriction(tag) if self.p.items[self.index].restrictions(self.texture).is_ok_and(|v| v.iter().any(|x| x.eq_ignore_ascii_case(tag))));
                        list = list.child(
                            div()
                                .id(("command", index))
                                .accessible_name(label.to_owned())
                                .accessible_focused(active)
                                .when(matches!(a, Action::ToggleRestriction(_)), |row| row.accessible_checked(checked))
                                .cursor_pointer()

                                .px_3()
                                .py(px(3.))
                                .text_sm()
                                .bg(rgb(if active {
                                    ui::ACCENT_SOFT
                                } else {
                                    ui::BG_PANEL
                                }))
                                .border_1()
                                .border_color(rgb(if active {
                                    ui::FOCUS_RING
                                } else {
                                    ui::BG_PANEL
                                }))
                                .text_color(rgb(ui::TEXT_PRIMARY))
                                .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                                .child(if q.starts_with("Clips > ") {
                                    row().items_center().gap_2()
                                        .child(div().flex_1().min_w_0().truncate().child(label.to_owned()))
                                        .child(div().flex_none().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(self.clip_detail(a).unwrap_or_default()))
                                } else {
                                    div().child(if checked { format!("✓ {label}") } else {label.to_owned()})
                                })
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.palette = None;
                                    s.act(a, cx)
                                })),
                        );
                    }
                }
                d.child(
                    div()
                        .id("palette-backdrop")
                        .accessible_scope()
                        .occlude()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x09090999))
                        .flex()
                        .justify_center()
                        .items_start()
                        .pt(px(72.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, _, cx| {
                                s.palette = None;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .id("palette-card")
                                .w(px(560.))
                                .max_w(relative(0.92))
                                .rounded_xl()
                                .bg(rgb(ui::BG_PANEL))
                                .border_1()
                                .border_color(rgb(ui::BORDER_STRONG))
                                .shadow_lg()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_scroll_wheel(cx.listener(move |s, e: &ScrollWheelEvent, _, cx| {
                                    cx.stop_propagation();
                                    let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                                    if let Some(p) = &mut s.palette && dy != 0. {
                                        p.selected = if dy > 0. {
                                            p.selected.saturating_sub(1)
                                        } else {
                                            (p.selected + 1).min(count.saturating_sub(1))
                                        };
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    row()
                                        .px_4()
                                        .py_3()
                                        .gap_2()
                                        .bg(rgb(ui::BG_INPUT))
                                        .border_b_1()
                                        .border_color(rgb(ui::BORDER_SUBTLE))
                                        .when(!palette.prefix.is_empty(), |r| {
                                            r.child(div().text_xs().child(palette.prefix.clone()))
                                        })
                                        .when(!assigning, |r| {
                                            let placeholder = if moving || price { "Enter a number…" } else { "Type to search…" };
                                            let name = if price { "Price" } else if block { "First position" }
                                                else if moving { "Project position" } else { "Command search" };
                                            r.child(palette.input.render(placeholder, true, cx, |s| s.palette.as_mut().map(|p| &mut p.input))
                                                .id("command-input")
                                                .accessible_name(name)
                                                .accessible_value(palette.input.text.clone())
                                                .accessible_typing(true)
                                                .accessible_focused(count == 0)
                                                .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                                                    if let Some(p) = &mut s.palette
                                                        && !shortcuts::assigning(&p.prefix)
                                                    {
                                                        p.input.clear();
                                                        p.input.insert_str(text);
                                                        p.selected = 0;
                                                        cx.notify();
                                                    }
                                                })))
                                                .child(div().flex_none().text_xs().text_color(rgb(ui::TEXT_MUTED)).accessible_name(hint).child(hint))
                                        }),
                                )
                                .when(assigning, |card| card.child(note(hint).accessible_name(hint).text_xs().px_4().pt_2()))
                                .child(list)
                                .when(count > rows, |card| {
                                    let page = |id, label, index: Option<usize>| {
                                        ui::styled_button_enabled(id, label, ui::BtnStyle::Ghost, index.is_some())
                                            .when_some(index, |button, index| button.on_click(cx.listener(move |s, _, _, cx| {
                                                if let Some(p) = &mut s.palette {
                                                    p.selected = index;
                                                    cx.notify();
                                                }
                                            })))
                                    };
                                    card.child(row().px_3().pb_2()
                                        .child(page("commands-prev", "Previous", first.checked_sub(rows)))
                                        .child(note(format!("{}–{} of {} · PgUp / PgDn", first + 1, (first + rows).min(count), count)).text_xs().flex_1().text_center())
                                        .child(page("commands-next", "Next", (first + rows < count).then_some(first + rows))))
                                }),
                        ),
                )
            })
            .when_some(self.context_menu, |d, (idx, pos)| {
                d.child(self.context_menu_overlay(idx, pos, window, cx))
            })
            .children(modal)
            .when_some(self.batch_review.as_deref().filter(|_|!self.busy), |d,r|d.child(r.overlay(self,window.viewport_size(),cx)))
            .when_some(self.pack_review.as_deref().filter(|_|!self.busy), |d,r|d.child(r.overlay(self,window.viewport_size(),cx)))
            .when_some(self.texture_sizes.as_ref(), |d,(_,review)|d.child(review.overlay(window.viewport_size(),cx)))
            .when(self.busy, |d| d.child(self.busy_overlay(cx)))
    }
}
fn main() -> Result<()> {
    if let Some(result) = updates::dispatch() {
        return result;
    }
    let _report = profile::Report;
    let _total = profile::span("process");
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--render-worker")
    {
        return preview::worker::serve();
    }
    if std::env::args_os().nth(1).is_some_and(|a| a == "--mcp") {
        return mcp::serve();
    }
    if let Some(root) = session_file().map(|p| p.with_file_name("updates"))
        && updates::start_preferred(&root)
    {
        return Ok(());
    }
    if let Some(path) = report_path() {
        session::install_hook(path);
    }
    // AppKit requires the event loop on the process main thread.
    if cfg!(target_os = "macos") {
        run_ui();
        return Ok(());
    }
    let ui = std::thread::Builder::new()
        .name("gpui".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(run_ui)?;
    #[cfg(windows)]
    if DesktopRenderer::default().accelerated {
        preview::worker::warm_up();
    }
    let result = ui
        .join()
        .map_err(|_| anyhow::anyhow!("GPUI stopped unexpectedly"));
    #[cfg(windows)]
    preview::worker::shutdown();
    result
}
fn studio_window_bounds(work_area: Bounds<Pixels>) -> Bounds<Pixels> {
    // GPUI takes client dimensions. Leave room for native borders and the title bar.
    let available = work_area.size - size(px(20.), px(48.));
    let preferred = size(px(1260.), px(820.));
    Bounds::centered_at(work_area.center(), preferred.min(&available))
}

fn run_ui() {
    Application::new().run(|cx| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.open_window(
            WindowOptions {
                window_bounds: cx.primary_display().map(|display| {
                    WindowBounds::Windowed(studio_window_bounds(display.visible_bounds()))
                }),
                window_min_size: Some(size(px(1000.), px(640.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("vClothTool".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |w, cx| {
                let editor = cx.new(|cx| {
                    ui::track_text_scale(w, cx);
                    let mut s = Studio::new(cx);
                    let requested = std::env::args_os().nth(1).map(PathBuf::from);
                    if let Some(dir) = session_file().map(|p| p.with_file_name("sessions")) {
                        if requested.is_none()
                            && let Some((active, paths)) = session::interrupted(&dir)
                        {
                            s.recovery_index = Some(active);
                            s.dropped = paths;
                        }
                        s.session = session::Session::start(&dir).ok();
                    }
                    if let Some(path) = requested {
                        s.dropped = vec![path];
                    }
                    if !s.dropped.is_empty() {
                        s.act(Action::DropFiles, cx);
                    }
                    if let Some(local) = session_file() {
                        #[cfg(windows)]
                        s.check_github(true, cx);
                        cx.spawn(async move |this, cx| {
                            let status = match cx
                                .background_spawn(async move {
                                    updates::configured(&local.with_file_name("updates"), false)
                                })
                                .await
                            {
                                Ok(Some(_)) => UpdateStatus::Ready,
                                Ok(None) => UpdateStatus::Hidden,
                                Err(_) => UpdateStatus::Failed,
                            };
                            let _ = this.update(cx, |s, cx| {
                                s.update_status.finish_startup(status);
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                    #[cfg(windows)]
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(750))
                                .await;
                            if this
                                .update(cx, |s, cx| s.refresh_changed_sources(cx))
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_secs(45))
                                .await;
                            if let Ok(Some((path, stamp))) = this.update(cx, |s, _| {
                                s.path
                                    .clone()
                                    .filter(|_| !s.busy)
                                    .map(|path| (path, s.stamp.clone()))
                            }) {
                                let warning = cx
                                    .background_spawn(async move {
                                        let warning = session::disk_warning(&path, &stamp);
                                        (path, stamp, warning)
                                    })
                                    .await;
                                if let (path, stamp, Some(message)) = warning {
                                    let _ = this.update(cx, |s, cx| {
                                        if !s.busy
                                            && s.path.as_ref() == Some(&path)
                                            && match (&s.stamp, &stamp) {
                                                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                                                (None, None) => true,
                                                _ => false,
                                            }
                                        {
                                            s.message = message;
                                            cx.notify();
                                        }
                                    });
                                }
                            }
                            // Keep at most one frozen project in flight. Wait for native
                            // dialogs to return the tabs before resolving each session.
                            let mut targets = None;
                            let mut completed = None;
                            loop {
                                let Ok(step) = this.update(cx, |s, cx| {
                                    if s.busy {
                                        return None;
                                    }
                                    if let Some((job, result)) = completed.take() {
                                        s.finish_draft(&job, result);
                                        cx.notify();
                                    }
                                    let remaining = targets
                                        .get_or_insert_with(|| s.draft_targets().into_iter());
                                    Some(remaining.find_map(|target| s.prepare_draft(&target)))
                                }) else {
                                    return;
                                };
                                match step {
                                    Some(Some(job)) => {
                                        completed = Some(
                                            cx.background_spawn(async move { job.complete() })
                                                .await,
                                        );
                                    }
                                    Some(None) => break,
                                    None => {
                                        cx.background_executor()
                                            .timer(std::time::Duration::from_millis(250))
                                            .await
                                    }
                                }
                            }
                        }
                    })
                    .detach();
                    s.focus.focus(w, cx);
                    s
                });
                let weak = editor.downgrade();
                w.on_window_should_close(cx, move |window, cx| {
                    weak.upgrade().is_none_or(|editor| {
                        editor.update(cx, |s, cx| {
                            if s.busy {
                                s.pending_close =
                                    Some(PendingClose::Window(window.window_handle()));
                                cx.notify();
                                return false;
                            }
                            s.finish_window(window.window_handle(), cx)
                        })
                    })
                });
                editor
            },
        )
        .unwrap();
        updates::confirm_started();
        updates::github::confirm_restart();
        cx.activate(true);
    });
}

#[cfg(test)]
mod acceptance {
    use super::{Path, PathBuf, Project, Result, audit, pack, preview, project, texture};
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires the release worker, D3D11 and VCLOTH_REPLACE_SAMPLE"]
    fn hardware_gpu_recovery() -> Result<()> {
        let view = preview::Preview::load(
            &PathBuf::from(std::env::var("VCLOTH_REPLACE_SAMPLE")?),
            None,
        )?;
        let mut renderer = super::DesktopRenderer {
            accelerated: true,
            samples: 3,
            ..Default::default()
        };
        let camera = preview::ViewportCamera::new([0., 0., 1.], [0., 0.]);
        let draw =
            |r: &mut super::DesktopRenderer| r.render_target(&view, camera, [480, 320], false);
        let cpu = draw(&mut renderer);
        assert!(
            renderer
                .failure
                .as_ref()
                .unwrap()
                .0
                .contains("Invalid sample count")
        );
        renderer.samples = 1;
        assert_eq!(draw(&mut renderer), cpu);
        assert!(renderer.status.starts_with("CPU"));
        renderer.failure.as_mut().unwrap().1 = std::time::Instant::now();
        let pixels = draw(&mut renderer);
        assert!(renderer.status.starts_with("GPU"), "{:?}", renderer.failure);
        assert!(renderer.failure.is_none());
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        eprintln!("Recovered on {}", renderer.status);
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires the packaged D3D11 worker and two distinct real garments"]
    fn gpu_garment_switch_framing() -> Result<()> {
        preview::worker::warm_up();
        let model = PathBuf::from(std::env::var("VCLOTH_MATERIAL_YDD")?);
        let texture = PathBuf::from(std::env::var("VCLOTH_MATERIAL_YTD")?);
        let external = preview::Preview::load(&model, Some(&texture))?;
        let embedded =
            preview::Preview::load(&PathBuf::from(std::env::var("VCLOTH_EMBEDDED_YDD")?), None)?;
        let mut renderer = super::DesktopRenderer {
            accelerated: true,
            quality: preview::TextureQuality::Adaptive,
            ..Default::default()
        };
        let camera = preview::ViewportCamera::new([0., 0., 1.], [0.; 2]);
        for size @ [w, h] in [[480, 320], [320, 480]] {
            let mut first = None;
            for (step, view) in [&external, &embedded, &external].into_iter().enumerate() {
                let start = std::time::Instant::now();
                let pixels = renderer.render_target(view, camera, size, true);
                let elapsed = start.elapsed();
                assert!(renderer.status.starts_with("GPU"), "{:?}", renderer.failure);
                assert_eq!(pixels.len(), w * h * 4);
                let mut margins = [w, h, w, h];
                let mut visible = 0;
                for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    if pixel[3] != 0 {
                        visible += 1;
                        let (x, y) = (i % w, i / w);
                        for (edge, gap) in margins.iter_mut().zip([x, y, w - 1 - x, h - 1 - y]) {
                            *edge = (*edge).min(gap);
                        }
                    }
                }
                eprintln!(
                    "{w}×{h} step {step} {elapsed:?} {margins:?} {}",
                    renderer.status
                );
                assert!(
                    visible > 100 && !margins.contains(&0),
                    "Empty or clipped garment"
                );
                let [left, top, right, bottom] = margins;
                assert!(
                    left.abs_diff(right) <= 3 && top.abs_diff(bottom) <= 3,
                    "Off-centre garment: {margins:?}"
                );
                if let Some(original) = &first {
                    assert_eq!(&pixels == original, step == 2, "Stale frame at step {step}");
                } else {
                    first = Some(pixels);
                }
            }
        }
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires the release worker, D3D11 and matched material fixtures"]
    fn gpu_garment_comparison() -> Result<()> {
        let path = PathBuf::from(std::env::var("VCLOTH_MATERIAL_YDD")?);
        let tex = PathBuf::from(std::env::var("VCLOTH_MATERIAL_YTD")?);
        let external = preview::Preview::load(&path, Some(&tex))?;
        let embedded =
            preview::Preview::load(&PathBuf::from(std::env::var("VCLOTH_EMBEDDED_YDD")?), None)?;
        let mut renderer = super::DesktopRenderer {
            accelerated: true,
            ..Default::default()
        };
        let size = [480, 320];
        for (name, mut view) in [("external", external), ("embedded", embedded)] {
            let mut mapped = None;
            renderer.quality = preview::TextureQuality::Adaptive;
            let cam = preview::ViewportCamera::new([0., 0., 1.], [0.; 2]);
            let adaptive = renderer.render(&view, cam, size);
            eprintln!("{name} auto {}", renderer.status);
            assert!(renderer.status.starts_with("GPU"));
            assert_eq!(adaptive.len(), size[0] * size[1] * 4);
            renderer.quality = preview::TextureQuality::Original;
            let counts = view.material_map_counts();
            assert!(
                counts[1] > 0 && counts[2] > 0,
                "Expected normal and specular maps: {counts:?}"
            );
            use preview::RenderMode::*;
            use preview::lighting::LightingPreset::{Hour, Studio};
            for (maps, yaw, pan, wire, preset, mode) in [
                (true, 0., [0.; 2], false, Studio, Lit),
                (true, 0.35, [0.06, -0.08], true, Studio, Lit),
                (false, 0., [0.; 2], false, Studio, Lit),
                (false, 0.35, [0.06, -0.08], true, Studio, Lit),
                (true, 0., [0.; 2], false, Hour(17), Lit),
                (false, 0., [0.; 2], false, Hour(17), Lit),
                (true, 0., [0.; 2], false, Hour(0), Lit),
                (false, 0., [0.; 2], false, Hour(0), Lit),
                (true, 0., [0.; 2], false, Hour(0), Unlit),
                (true, 0., [0.; 2], false, Studio, Clay),
                (true, 0., [0.; 2], false, Studio, Normals),
                (true, 0., [0.; 2], false, Studio, Checker),
            ] {
                view.mode = mode;
                view.material_maps_enabled = maps;
                view.wireframe = wire;
                view.lighting.preset = preset;
                let camera = preview::ViewportCamera::new([yaw, 0.15, 1.1], pan);
                let reference = view.render_viewport(camera, size);
                let pixels = renderer.render(&view, camera, size);
                eprintln!("{} {name} maps={maps} {preset:?} {mode:?}", renderer.status);
                if mode == Lit && !wire && name == "embedded" {
                    if maps {
                        mapped = Some(pixels.clone());
                    } else {
                        assert!(
                            mapped.as_deref() != Some(&pixels[..]),
                            "Disabling maps should change embedded material lighting"
                        );
                    }
                }
                assert!(renderer.status.starts_with("GPU"), "{:?}", renderer.failure);
                assert_eq!(pixels.len(), reference.len());
                let mut visible = 0;
                let mut alpha = 0;
                let mut delta = 0u64;
                for (a, b) in pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(reference.as_chunks::<4>().0)
                {
                    if a[3] != 0 || b[3] != 0 {
                        visible += 1;
                        alpha += usize::from(a[3] != b[3]);
                        for k in 0..3 {
                            delta += u64::from(a[k].abs_diff(b[k]));
                        }
                    }
                }
                assert!(visible > 100);
                let mean = delta as f64 / (3 * visible) as f64;
                eprintln!("{alpha}/{visible} coverage differences; mean channel error {mean:.3}");
                assert!(alpha * 100 < visible, "GPU silhouette mismatch");
                assert!(mean < 4.0, "GPU colour mismatch");
            }
        }
        preview::worker::shutdown();
        Ok(())
    }
    #[test]
    #[ignore = "Set VCLOTH_SAMPLE to a folder of owned Legacy garments"]
    fn garment_round_trip() -> Result<()> {
        let root = PathBuf::from(std::env::var("VCLOTH_SAMPLE")?);
        let (items, _) = pack::scan_paths(&[root], "male")?;
        let mut item = items
            .into_iter()
            .find(|i| !i.textures.is_empty())
            .ok_or_else(|| anyhow::anyhow!("Missing sample"))?;
        let d = tempfile::tempdir()?;
        let tex = Path::new(&item.textures[0]);
        let original = std::fs::read(tex)?;
        let mut e = texture::TextureEditor::open(tex)?;
        let png = d.path().join("test.png");
        e.export_png(&png)?;
        e.replace_png(&png)?;
        let mut view = preview::Preview::load(Path::new(&item.model), Some(tex))?;
        let hit = (1..20)
            .flat_map(|x| (1..20).map(move |y| [x as f32 / 20., y as f32 / 20.]))
            .find_map(|p| view.pick_uv(0., 0., 1., p))
            .expect("No visible surface");
        e.paint(hit, 18, [255, 0, 0, 255]);
        e.paint(hit, 8, [0, 0, 255, 255]);
        e.undo();
        view.set_texture(e.image());
        let frame = view.render(0., 0., 1., 256, 256);
        assert!(frame.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let edited = d.path().join("edited.ytd");
        e.save(&edited)?;
        assert_eq!(std::fs::read(tex)?, original);
        let restored = texture::TextureEditor::open(&edited)?;
        assert_eq!(restored.image().dimensions(), e.image().dimensions());
        item.textures[0] = edited.to_string_lossy().into_owned();
        let p = Project {
            items: vec![item],
            addon: true,
            ..Default::default()
        };
        let file = d.path().join("sample.vcloth");
        project::save(&file, &p)?;
        let p = project::open(&file)?;
        assert!(!audit::check(&p)?.iter().any(|f| f.fatal));
        let output =
            pack::export_with_inspector(d.path(), "sample", true, &p.items, true, p.layout())?;
        assert!(output.join("fxmanifest.lua").is_file());
        Ok(())
    }
}

#[cfg(test)]
mod headless_project;

#[cfg(test)]
mod desktop_test {
    use super::{Action, ItemSection, Studio, pack, project, tools::Tool, ui};
    use gpui::{AppContext, Application, ScrollHandle, UniformListScrollHandle, WindowOptions};

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn private_update_status_survives_dialogs_and_tab_switches(cx: &mut gpui::TestAppContext) {
        use super::UpdateStatus;
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            assert!(s.update_status.badge().is_none());
            assert!(!matches!(
                s.start_actions().last(),
                Some(Action::CheckUpdate)
            ));
            let mut placeholder = s.update_status.clone();
            placeholder.finish_startup(UpdateStatus::Ready);
            s.update_status.finish_startup(placeholder);
            assert_eq!(s.update_status.badge().unwrap().0, "Update ready");
            assert!(matches!(
                s.start_actions().last(),
                Some(Action::CheckUpdate)
            ));
            s.replace_document(Studio::blank(cx.focus_handle()), 0);
            assert!(matches!(s.update_status, UpdateStatus::Ready));
            s.update_status = UpdateStatus::Failed;
            s.update_status.finish_startup(UpdateStatus::Ready);
            assert_eq!(s.update_status.badge().unwrap().0, "Update failed");
            assert!(matches!(
                s.commands("Show staged update").first(),
                Some((_, Action::ShowUpdate))
            ));
            for (name, expected) in [
                ("Use staged update on startup", true),
                ("Use original version on startup", false),
            ] {
                assert!(matches!(
                    s.commands(name).first(),
                    Some((_, Action::PreferUpdate(value))) if *value == expected
                ));
            }
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn browse_versions_checks_identity_compares_and_restores_in_memory(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            use Action::*;
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("history.vcloth");
            let mut p = project::Project::default();
            for name in ["first", "second", "third"] {
                p.catalog_tags = vec![name.to_string()];
                project::save(&path, &p).unwrap();
            }
            let mut s = Studio::blank(cx.focus_handle());
            s.path = Some(path.clone());
            s.p = p.clone();
            s.run(BrowseVersions).unwrap();
            assert_eq!(s.versions.as_ref().unwrap().len(), 2);
            s.run(CompareVersion(0)).unwrap();
            assert!(
                s.changes.is_some() && s.local_copies.is_none() && s.versions.is_none() && !s.dirty
            );
            s.run(CloseChanges).unwrap();
            s.run(BrowseVersions).unwrap();
            s.run(RestoreVersion(1)).unwrap();
            assert_eq!(s.p.catalog_tags, ["first"]);
            assert!(s.dirty);
            assert_eq!(project::open(&path).unwrap().catalog_tags, ["third"]);
            s.run(Undo).unwrap();
            assert_eq!(s.p.catalog_tags, ["third"]);
            s.run(BrowseVersions).unwrap();
            p.catalog_tags = vec!["fourth".into()];
            project::save(&path, &p).unwrap();
            assert!(
                s.run(RestoreVersion(0))
                    .unwrap_err()
                    .to_string()
                    .contains("Backup changed")
            );
            assert_eq!(s.p.catalog_tags, ["third"]);
            assert_eq!(project::open(&path).unwrap().catalog_tags, ["fourth"]);
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn subfolders_only_change_targeted_garments(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            for slot in ["jbib", "lowr", "lowr"] {
                s.p.items.push(pack::Item {
                    slot: slot.into(),
                    ..Default::default()
                });
            }
            s.assign_subfolder("lowr", "Pants");
            assert!(s.p.items.iter().all(|item| item.source_group.is_empty()));
            assert!(!s.dirty && s.undo.is_empty());
            s.tools.selected.insert(0);
            s.index = 1;
            s.assign_subfolder("lowr", "Pants");
            assert!(!s.dirty && s.undo.is_empty());
            s.tools.selected.insert(2);
            s.assign_subfolder("lowr", "Pants");
            assert!(s.p.items[0].source_group.is_empty());
            assert!(s.p.items[1].source_group.is_empty());
            assert_eq!(s.p.items[2].source_group, "Pants");
            s.assign_subfolder("lowr", "Pants");
            assert_eq!(s.undo.len(), 1);
            s.tools.selected.clear();
            s.assign_subfolder("lowr", " Jeans ");
            assert_eq!(s.p.items[1].source_group, "Jeans");
            assert_eq!(s.undo.len(), 2);
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn marked_filter_follows_row_checkboxes(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.path = Some("library.vcloth".into());
            s.p.items = vec![pack::Item::default(); 3];
            s.tools.selected.extend([0, 1, 2]);
            s.p.items[1].textures.push("clean.ytd".into());
            s.issues_only = true;
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [0, 2]);
            s.review_marks();
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [0, 1, 2]);
            s.run(Action::ToggleRowCheck(1)).unwrap();
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [0, 2]);
            s.run(Action::ToggleRowCheck(0)).unwrap();
            assert_eq!(s.index, 2);
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [2]);
            s.run(Action::Tool(Tool::MarkMatches)).unwrap();
            assert_eq!(s.tools.selected, [2].into());
            s.run(Action::ToggleRowCheck(2)).unwrap();
            assert!(s.filtered_rows().is_none());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn graphics_settings_work_before_import(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.renderer.cpu_only = false;
            for project in [None, Some("empty.vcloth".into())] {
                s.path = project;
                let native = s.renderer.native_motion;
                s.run(Action::NativeMotion).unwrap();
                assert_ne!(s.renderer.native_motion, native);
                let previous = s.renderer.quality;
                s.run(Action::TextureQuality).unwrap();
                assert_eq!(s.renderer.quality, previous.next());
                let samples = s.renderer.samples;
                s.run(Action::Antialiasing).unwrap();
                assert_ne!(s.renderer.samples, samples);
                let budget = s.renderer.budget_mib;
                s.run(Action::GpuBudget).unwrap();
                assert_ne!(s.renderer.budget_mib, budget);
                assert!(s.renderer.accelerated);
                s.run(Action::Renderer).unwrap();
                assert!(!s.renderer.accelerated);
            }
            s.renderer.cpu_only = true;
            s.run(Action::Renderer).unwrap();
            assert!(!s.renderer.accelerated && s.message.contains("VCLOTH_CPU_ONLY"));
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn refresh_invalidates_asset_sizes_without_a_project_edit(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.path = Some("stats.vcloth".into());
            s.p.items.push(pack::Item::default());
            s.cached_asset_sizes = Some((0, 0, s.draft_revision, 123, 456));
            s.run(Action::Refresh).unwrap();
            assert!(s.cached_asset_sizes.is_none());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn saved_look_click_reports_damage_and_removal(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("pack.vcloth");
        let folder = crate::outfit::library::directory(&project).unwrap();
        let preset = folder.join("Winter.voutfit");
        std::fs::write(&preset, b"broken").unwrap();
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        editor.update(view, |s, cx| {
            s.path = Some(project);
            s.act(Action::OpenLookNamed(0), cx);
            assert!(s.message.contains("Could not open saved outfit 'Winter'"));
            std::fs::remove_file(&preset).unwrap();
            s.act(Action::OpenLookNamed(0), cx);
            assert!(s.message.contains("no longer available"));
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn tattoo_only_catalog_actions_reach_project_validation(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.p.tattoos.push(crate::tattoo::Design {
                png: String::new(),
                template: String::new(),
                entry: 0,
                spec: Default::default(),
            });
            for import in [false, true] {
                let err = s.tool(Tool::Catalog(import)).unwrap_err();
                assert!(err.to_string().contains("Choose a project first"));
            }
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn build_wizard_only_keeps_available_targets(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.path = Some("pack.vcloth".into());
            for target in 0..=4 {
                s.p.addon = true;
                s.run(Action::OpenBuildWizard).unwrap();
                s.run(Action::SelectBuildTarget(target)).unwrap();
                s.run(Action::Mode).unwrap();
                let expected = if target <= 1 { target } else { 0 };
                assert_eq!(s.selected_build_target(), expected);
                s.run(Action::Mode).unwrap();
                assert_eq!(s.selected_build_target(), expected);
            }
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn ensure_command_only_for_direct_fivem_resources(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("summer");
            std::fs::create_dir(&root).unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.path = Some("project.vcloth".into());
            assert!(s.ensure_command().is_none());
            s.tools.record_fivem_folder(root.clone());
            assert!(s.ensure_command().is_none());
            std::fs::write(root.join("fxmanifest.lua"), b"game 'gta5'").unwrap();
            s.tools.record_fivem_folder(root.clone());
            assert_eq!(s.ensure_command().as_deref(), Some("ensure summer"));
            s.tools.record_output(root.clone());
            assert!(s.ensure_command().is_none());
            s.tools.record_output(root.with_extension("zip"));
            assert!(s.ensure_command().is_none());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn tab_conflicts_refresh_on_switch_edit_and_close(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        let dir = tempfile::tempdir().unwrap();
        let conflict = |s: &Studio| {
            assert!(s.tools.check_job.is_none());
            assert!(s.tools.error_count.is_some());
            s.tools
                .findings
                .iter()
                .any(|f| f.detail.starts_with("Open tab "))
        };
        editor.update(view, |s, cx| {
            s.set_project(dir.path().join("a.vcloth"), true).unwrap();
            s.p.addon = true;
            s.p.items.push(pack::Item {
                model: dir.path().join("a.ydd").display().to_string(),
                gender: "female".into(),
                slot: "jbib".into(),
                collection: "shared".into(),
                ..Default::default()
            });
            s.start_check(cx, false);
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert!(!conflict(s));
            let mut other = Studio::blank(cx.focus_handle());
            other.path = Some(dir.path().join("b.vcloth"));
            other.p = s.p.clone();
            s.tabs.push(other);
            s.record_tabs();
            s.refresh_tab_checks(cx);
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert!(conflict(s));
            s.switch_tab(1);
            s.edit();
            s.p.items[0].collection = "other".into();
            s.switch_tab(0);
            s.refresh_tab_checks(cx);
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert!(!conflict(s));
            s.switch_tab(1);
            s.edit();
            s.p.items[0].collection = "shared".into();
            s.switch_tab(0);
            s.refresh_tab_checks(cx);
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert!(conflict(s));
            s.switch_tab(1);
            s.refresh_tab_checks(cx);
            let pending = s.tools.check_job.clone().unwrap();
            s.close_document();
            assert!(pending.is_cancelled());
            s.refresh_tab_checks(cx);
        });
        view.run_until_parked();
        editor.update(view, |s, _| assert!(!conflict(s)));
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn background_check_keeps_editor_live_and_discards_stale_results(
        cx: &mut gpui::TestAppContext,
    ) {
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        let dir = tempfile::tempdir().unwrap();
        editor.update(view, |s, cx| {
            s.set_project(dir.path().join("check.vcloth"), true)
                .unwrap();
            s.p.items.push(pack::Item {
                model: dir
                    .path()
                    .join("missing.ydd")
                    .to_string_lossy()
                    .into_owned(),
                gender: "female".into(),
                slot: "teef".into(),
                ..Default::default()
            });
            s.act(Action::Tool(Tool::Check), cx);
            assert!(!s.busy);
            let first = s.tools.check_job.clone().unwrap();
            s.act(Action::Tool(Tool::Check), cx);
            assert!(std::sync::Arc::ptr_eq(
                &first,
                s.tools.check_job.as_ref().unwrap()
            ));
            s.act(Action::Tool(Tool::CancelCheck), cx);
            assert!(first.is_cancelled());
            s.act(Action::Tool(Tool::Check), cx);
            s.edit();
            assert!(s.tools.check_job.is_none());
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert_eq!(s.tools.error_count, None);
            s.act(Action::Tool(Tool::Check), cx);
            s.act(Action::Tool(Tool::Page(3)), cx);
        });
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert_eq!(s.tools.page, 3);
            assert!(s.tools.check_job.is_none());
            assert!(s.tools.error_count.unwrap() > 0);
        });
        editor.update(view, |s, cx| {
            s.p.items[0].model = dir
                .path()
                .join("changed.ydd")
                .to_string_lossy()
                .into_owned();
            s.p.items.push(pack::Item {
                model: "added.ydd".into(),
                ..Default::default()
            });
            s.act(Action::Tool(Tool::Check), cx);
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert!(
                s.tools
                    .findings
                    .iter()
                    .any(|f| f.asset.ends_with("changed.ydd"))
            );
            assert!(s.tools.findings.iter().any(|f| f.asset == "added.ydd"));
            s.p.items.truncate(1);
            s.act(Action::Tool(Tool::Check), cx);
            let pending = s.tools.check_job.clone().unwrap();
            s.act(Action::Tool(Tool::CheckDisk), cx);
            assert!(pending.is_cancelled());
            assert!(!s.busy && s.tools.check_job.is_some());
        });
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert!(!s.tools.findings.iter().any(|f| f.asset == "added.ydd"));
            assert!(
                s.tools
                    .findings
                    .iter()
                    .any(|f| f.asset.ends_with("changed.ydd"))
            );
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn library_search_requires_visible_input_and_reuses_rows_on_caret_moves(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.set_project(dir.path().join("library.vcloth"), true).unwrap();
            s
        });
        view.simulate_keystrokes("ctrl-f tab");
        editor.update(view, |s, _| {
            assert!(s.query.is_none() && s.start_focus.is_some());
            s.start_focus = None;
            s.p.items.push(pack::Item {
                model: "coat.ydd".into(),
                slot: "jbib".into(),
                gender: "female".into(),
                ..Default::default()
            });
            s.library_collapsed = true;
            s.expanded = true;
        });
        view.simulate_keystrokes("ctrl-f c o");
        let rows = editor.update(view, |s, _| {
            assert!(!s.library_collapsed && !s.expanded);
            assert_eq!(s.query.as_ref().unwrap().text, "co");
            s.filtered_rows().unwrap()
        });
        view.simulate_keystrokes("left shift-right");
        editor.update(view, |s, _| {
            assert!(std::sync::Arc::ptr_eq(&rows, &s.filtered_rows().unwrap()));
            assert_eq!(s.search_input.selection(), Some((1, 2)));
            s.run(Action::ToggleSlotPicker).unwrap();
            assert!(s.slot_picker_open);
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| {
            assert!(!s.slot_picker_open);
            assert_eq!(s.query.as_ref().unwrap().text, "co");
            s.run(Action::ToggleIssuesOnly).unwrap();
            s.tools.selected.insert(0);
            s.change_browser(super::wardrobe::Change::Layout(super::wardrobe::Mode::Compare));
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| {
            assert!(s.wardrobe.mode == super::wardrobe::Mode::List);
            assert!(s.issues_only);
            assert_eq!(s.query.as_ref().unwrap().text, "co");
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| {
            assert!(s.query.is_none() && !s.issues_only);
            assert!(s.tools.selected.contains(&0));
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn accessible_search_updates_rows_and_keyboard_caret(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.set_project(dir.path().join("search.vcloth"), true).unwrap();
            for model in ["coat.ydd", "café.ydd"] {
                s.p.items.push(pack::Item {
                    model: model.into(),
                    slot: "jbib".into(),
                    gender: "female".into(),
                    ..Default::default()
                });
            }
            s
        });
        view.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
        view.run_until_parked();
        let search = |window: &mut gpui::Window, _: &mut gpui::App| {
            window.accessible_controls().into_iter()
                .find(|control| control.name.as_str() == "Search garments").unwrap()
        };
        let field = view.update(search);
        assert!(field.writable);
        view.simulate_event(gpui::AccessibleRequest {
            selection: None,
            id: field.id,
            focus: false,
            value: Some("ca\r\nfé".into()),
        });
        let field = view.update(search);
        assert!(field.focused);
        assert_eq!(field.value.unwrap().as_str(), "café");
        editor.update(view, |s, _| {
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [1]);
            assert_eq!(s.search_input.cursor, "café".len());
            assert!(!s.library_item_focused(0));
        });
        view.simulate_keystrokes("backspace");
        assert_eq!(view.update(search).value.unwrap().as_str(), "caf");
        view.simulate_keystrokes("escape");
        editor.update(view, |s, cx| s.act(Action::StartSubfolder("jbib"), cx));
        view.run_until_parked();
        let draft = view.update(|window, _| {
            window.accessible_controls().into_iter()
                .find(|control| control.focused && control.writable).unwrap()
        });
        assert_eq!(draft.name.as_str(), "New subfolder in Tops");
        let blocked = view.update(search);
        assert!(blocked.disabled);
        view.simulate_event(gpui::AccessibleRequest {
            id: blocked.id, focus: true, selection: None, value: None,
        });
        view.simulate_event(gpui::AccessibleRequest {
            id: blocked.id, focus: false, selection: None, value: Some("wrong field".into()),
        });
        editor.update(view, |s, _| {
            assert!(s.subfolder_draft.as_ref().unwrap().1.text.is_empty());
            assert!(!s.query.as_ref().is_some_and(|q| q.editing));
        });
        view.simulate_event(gpui::AccessibleRequest {
            selection: None,
            id: draft.id,
            focus: false,
            value: Some("é".repeat(50).into()),
        });
        editor.update(view, |s, _| {
            assert_eq!(s.subfolder_draft.as_ref().unwrap().1.text, "é".repeat(48));
            assert!(s.p.items[0].source_group.is_empty());
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| assert!(s.subfolder_draft.is_none()));
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn library_filter_controls_fit_resized_sidebars(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.set_project(dir.path().join("filters.vcloth"), true).unwrap();
            s.p.items.push(pack::Item {
                model: "watch.ydd".into(),
                slot: "p_lwrist".into(),
                gender: "male".into(),
                ..Default::default()
            });
            s
        });
        view.simulate_resize(size(px(1280.), px(720.)));
        for width in [220., 278., 560.] {
            editor.update(view, |s, cx| {
                s.library_width = width;
                s.slot_picker_open = false;
                cx.notify();
            });
            view.run_until_parked();
            for id in ["flt-male", "flt-female", "flt-clothing", "flt-props", "flt-cat-toggle", "flt-issues"] {
                let b = view.debug_bounds(id).unwrap_or_else(|| panic!("missing {id}"));
                assert!(b.left() >= px(0.) && b.right() <= px(width) && b.size.width > px(0.),
                    "{id} at {width}: {b:?}");
            }
            let button = view.debug_bounds("flt-cat-toggle").unwrap();
            view.simulate_click(button.center(), gpui::Modifiers::default());
            view.run_until_parked();
            let menu = view.debug_bounds("slot-dropdown").unwrap();
            assert!(menu.top() >= button.bottom() && menu.bottom() <= px(720.)
                && menu.size.height > px(30.) && menu.size.height <= px(203.), "{menu:?}");
            view.simulate_keystrokes("end");
            view.run_until_parked();
            let focus = view.debug_bounds("slot-focus").unwrap();
            assert!(focus.top() >= menu.top() && focus.bottom() <= menu.bottom(), "{focus:?} in {menu:?}");
            view.simulate_keystrokes("escape");
            editor.update(view, |s, _| {
                assert!(!s.slot_picker_open);
                assert!(s.query.is_none());
            });
        }
        view.simulate_keystrokes("alt-down f1");
        editor.update(view, |s, _| assert!(s.palette.is_some() && !s.slot_picker_open));
        view.simulate_keystrokes("escape alt-down alt-f");
        editor.update(view, |s, _| assert!(s.file_menu.is_some() && !s.slot_picker_open));
        view.simulate_keystrokes("escape alt-down end space");
        editor.update(view, |s, _| {
            assert!(!s.slot_picker_open);
            assert_eq!(s.query.as_ref().unwrap().slot, Some("p_ph_r_hand"));
        });
        view.simulate_keystrokes("alt-down");
        editor.update(view, |s, _| assert_eq!(s.slot_cursor, pack::SLOTS.len()));
        view.simulate_keystrokes("home pagedown pageup down down up enter");
        editor.update(view, |s, _| {
            assert!(!s.slot_picker_open);
            assert_eq!(s.query.as_ref().unwrap().slot, Some("jbib"));
        });
        editor.update(view, |s, cx| {
            s.inspector_width = 580.;
            s.slot_picker_open = false;
            cx.notify();
        });
        for (width, height) in [(940., 472.), (1000., 640.), (1920., 640.)] {
            view.simulate_resize(size(px(width), px(height)));
            view.run_until_parked();
            let left = view.debug_bounds("resize-left").unwrap();
            let right = view.debug_bounds("resize-right").unwrap();
            assert!(right.left() - left.right() >= px(340.));
            assert!(left.left() >= px(220.) && right.right() <= px(width - 260.));
            if width == 1920. {
                assert_eq!(left.left(), px(560.));
                assert_eq!(right.right(), px(width - 580.));
            }
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn category_filter_closes_picker_and_replaces_conflicting_kind(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("categories.vcloth"), true).unwrap();
            for slot in pack::SLOTS {
                s.p.items.push(pack::Item {
                    slot: slot.into(),
                    gender: "female".into(),
                    ..Default::default()
                });
            }
            s.run(Action::FilterGender(true)).unwrap();
            s.run(Action::FilterKind(false)).unwrap();
            assert_eq!(s.filtered_rows().unwrap().len(), 12);
            s.run(Action::ToggleSlotPicker).unwrap();
            assert!(s.slot_picker_open);
            s.run(Action::FilterSlot(Some("p_ears"))).unwrap();
            assert!(!s.slot_picker_open);
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [14]);
            s.run(Action::FilterKind(false)).unwrap();
            assert_eq!(s.filtered_rows().unwrap().len(), 12);
            let query = s.query.as_ref().unwrap();
            assert_eq!(query.female, Some(true));
            assert_eq!(query.slot, None);
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn issue_shortcuts_work_during_library_search(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.set_project(dir.path().join("search.vcloth"), true)
                .unwrap();
            s.p.items.push(pack::Item {
                model: "coat.ydd".into(),
                slot: "jbib".into(),
                gender: "female".into(),
                ..Default::default()
            });
            s.tools.warnings = vec!["First".into(), "Second".into(), "Third".into()];
            s.tools.error_count = Some(0);
            s
        });
        view.simulate_keystrokes("ctrl-f f8");
        editor.update(view, |s, _| {
            assert!(s.query.as_ref().unwrap().text.is_empty());
            assert_eq!(s.tools.issue_cursor, Some(0));
        });
        view.simulate_keystrokes("c o f8");
        editor.update(view, |s, _| {
            assert_eq!(s.query.as_ref().unwrap().text, "co");
            assert_eq!(s.tools.issue_cursor, Some(1));
        });
        view.simulate_keystrokes("shift-f8");
        editor.update(view, |s, _| {
            assert_eq!(s.query.as_ref().unwrap().text, "co");
            assert_eq!(s.tools.issue_cursor, Some(0));
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn keyboard_panel_widths_respect_visible_space_and_hidden_panels(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("resize.vcloth".into());
            assert!(s.commands("resize sidebar").is_empty());
            s.p.items.push(pack::Item {
                model: "coat.ydd".into(), slot: "jbib".into(), gender: "female".into(),
                ..Default::default()
            });
            s
        });
        view.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(720.)));
        view.simulate_keystrokes("ctrl-k w i d e n space l i b enter");
        editor.update(view, |s, _| {
            assert_eq!((s.library_width, s.inspector_width), (302., 356.));
            assert!(s.message.contains("302"));
            assert_eq!(s.commands("resize sidebar").len(), 4);
            assert!(s.window_commands("widen", 900.).is_empty());
            assert!(s.undo.is_empty());
        });
        view.simulate_resize(gpui::size(gpui::px(900.), gpui::px(640.)));
        view.simulate_keystrokes("ctrl-k n a r r o w space i n s enter");
        editor.update(view, |s, _| {
            assert_eq!(s.library_width + s.inspector_width, 900. - 352. - 24.);
            s.library_collapsed = true;
            assert!(s.commands("resize library").is_empty());
            s.inspector_width = 260.;
            assert!(s.commands("narrow inspector").is_empty());
            assert_eq!(s.commands("widen inspector").len(), 1);
            s.expanded = true;
            assert!(s.commands("resize sidebar").is_empty());
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn keyboard_routes_file_menu_and_dialogs_before_folder_input(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s
        });
        view.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(640.)));
        view.simulate_keystrokes("alt-f end enter");
        view.run_until_parked();
        let bounds = view.debug_bounds("Durty folder…").unwrap();
        assert!(bounds.bottom() <= gpui::px(640.));
        let import = view.debug_bounds("third-party").unwrap();
        let first = view.debug_bounds("Clothing ZIPs, RPFs or project ZIP…").unwrap();
        assert!(first.left() >= import.right() && first.top() <= import.bottom());
        view.simulate_keystrokes("shift-tab");
        editor.update(view, |s, _| {
            assert_eq!(s.file_menu, Some(true));
            assert_eq!(s.file_cursor, s.file_rows(true).len() - 1);
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| {
            assert_eq!(s.file_menu, Some(false));
            assert!(s.file_rows(false)[s.file_cursor].1.is_none());
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, cx| {
            assert!(s.file_menu.is_none());
            s.set_project(dir.path().join("keys.vcloth"), true).unwrap();
            s.p.items.push(pack::Item {
                model: "coat.ydd".into(), slot: "jbib".into(), gender: "female".into(),
                ..Default::default()
            });
            s.inspector_collapsed = true;
            cx.notify();
        });
        view.simulate_keystrokes("ctrl-4 f6 ctrl-k");
        editor.update(view, |s, _| {
            assert!(!s.inspector_collapsed);
            assert_eq!(s.tools.page, 3);
            assert!(s.keyboard_region.is_none() && s.palette.is_some());
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, cx| s.act(Action::StartSubfolder("jbib"), cx));
        view.simulate_keystrokes("s e t alt-f right escape escape ctrl-enter");
        editor.update(view, |s, cx| {
            assert_eq!(s.subfolder_draft.as_ref().unwrap().1.text, "set");
            s.act(Action::OpenBuildWizard, cx);
        });
        view.simulate_keystrokes("enter escape");
        editor.update(view, |s, cx| {
            assert!(!s.build_wizard && s.p.items[0].source_group.is_empty());
            s.act(Action::Commands, cx);
        });
        view.simulate_keystrokes("escape enter");
        editor.update(view, |s, _| assert_eq!(s.p.items[0].source_group, "set"));
        view.simulate_keystrokes("ctrl-z");
        editor.update(view, |s, _| assert!(s.p.items[0].source_group.is_empty()));
        view.simulate_keystrokes("ctrl-shift-z");
        editor.update(view, |s, _| assert_eq!(s.p.items[0].source_group, "set"));
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn inline_fields_ignore_shortcuts_and_validate_pastes(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.tools.order_draft = Some("1".into());
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("23x".into()));
            s
        });
        view.simulate_keystrokes("ctrl-v ctrl-enter");
        editor.update(view, |s, cx| {
            assert_eq!(s.tools.order_draft.as_deref(), Some("1"));
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("23\r\n".into()));
        });
        view.simulate_keystrokes("ctrl-v");
        editor.update(view, |s, cx| {
            assert_eq!(s.tools.order_draft.as_deref(), Some("123"));
            s.tools.order_draft = None;
            s.tools.tag = Some(ui::TextInput::new("Summer "));
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("Café".into()));
        });
        view.simulate_keystrokes("ctrl-s ctrl-c ctrl-v");
        editor.update(view, |s, _| assert_eq!(s.tools.tag.as_ref().unwrap().text, "Summer Café"));
        view.simulate_keystrokes("ctrl-shift-left ctrl-x home ctrl-v space end backspace");
        editor.update(view, |s, _| assert_eq!(s.tools.tag.as_ref().unwrap().text, "Café Summer"));
        view.simulate_keystrokes("home shift-right ctrl-c end ctrl-v");
        editor.update(view, |s, _| assert_eq!(s.tools.tag.as_ref().unwrap().text, "Café SummerC"));
        view.simulate_keystrokes("left delete");
        editor.update(view, |s, _| assert_eq!(s.tools.tag.as_ref().unwrap().text, "Café Summer"));
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| assert!(s.tools.tag.is_none()));
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn inline_layer_rename_preserves_selection_on_invalid_paste(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.tools.rename = Some(ui::TextInput::new("a".repeat(78) + "é"));
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("abc".into()));
            s
        });
        view.simulate_keystrokes("shift-left ctrl-v");
        editor.update(view, |s, cx| {
            let input = s.tools.rename.as_ref().unwrap();
            assert!(input.text.ends_with('é'));
            assert_eq!(input.selection(), Some((78, 80)));
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("bc".into()));
        });
        view.simulate_keystrokes("ctrl-v");
        editor.update(view, |s, _| assert_eq!(s.tools.rename.as_ref().unwrap().text, "a".repeat(78) + "bc"));
        view.simulate_keystrokes("ctrl-a n e w");
        editor.update(view, |s, _| assert_eq!(s.tools.rename.as_ref().unwrap().text, "new"));
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| assert!(s.tools.rename.is_none()));
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn settings_and_artwork_exports(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s
        });
        for project in [false, true] {
            editor.update(view, |s, cx| {
                if project {
                    s.set_project(dir.path().join("makeup.vcloth"), true)
                        .unwrap();
                }
                s.act(Action::OpenSettings, cx);
            });
            view.run_until_parked();
            for (key, section) in [
                ("shift-tab", 2),
                ("right", 0),
                ("tab", if project { 1 } else { 2 }),
                ("left", 0),
            ] {
                view.simulate_keystrokes(key);
                editor.update(view, |s, _| assert_eq!(s.settings_section, section));
            }
            view.simulate_keystrokes("escape");
        }
        editor.update(view, |s, cx| {
            assert!(!s.settings_modal);
            s.file_menu = Some(false);
            cx.notify();
        });
        view.run_until_parked();
        assert!(view.debug_bounds("Save as…").is_some());
        assert!(view.debug_bounds("Project ZIP…").is_none());
        editor.update(view, |s, cx| {
            s.p.makeup.insert("blush".into(), "blush.ytd".into());
            cx.notify();
        });
        view.run_until_parked();
        for label in ["Build resource…", "Project ZIP…", "FiveM ZIP…"] {
            assert!(view.debug_bounds(label).is_some(), "{label}");
        }
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn compact_inspector_layout(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        for (width, height, panel) in [(1920., 1080., 356.), (1280., 720., 260.)] {
            let dir = tempfile::tempdir().unwrap();
            let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
            editor.update(view, |s, cx| {
                s.set_project(dir.path().join("layout.vcloth"), true)
                    .unwrap();
                s.p.items.push(pack::Item {
                    model: "mp_f_freemode_01_synergyclothing_01^teef_040_u.ydd".into(),
                    slot: "teef".into(),
                    gender: "female".into(),
                    textures: vec!["first.ytd".into(), "second.ytd".into()],
                    ..Default::default()
                });
                cx.notify();
            });
            view.simulate_resize(size(px(width), px(height)));
            for (page, control) in [
                (0, "Rename"),
                (1, "Remove gap"),
                (2, "JSON report"),
                (3, "Add texture"),
            ] {
                editor.update(view, |s, cx| {
                    s.inspector_width = panel;
                    s.tools.page = page;
                    cx.notify();
                });
                view.run_until_parked();
                let bounds = view
                    .debug_bounds(control)
                    .unwrap_or_else(|| panic!("missing {control}"));
                assert!(
                    bounds.left() >= px(width - panel)
                        && bounds.right() <= px(width)
                        && bounds.bottom() <= px(height),
                    "{control} at {width}: {bounds:?}"
                );
                assert_eq!(view.debug_bounds("Add texture").is_some(), page == 3);
            }
            editor.update(view, |s, cx| {
                s.act(Action::Tool(Tool::OutfitSection(1)), cx)
            });
            view.run_until_parked();
            assert!(view.debug_bounds("Studio").is_some());
            editor.update(view, |s, cx| {
                s.act(Action::Tool(Tool::OutfitSection(2)), cx)
            });
            view.run_until_parked();
            assert!(view.debug_bounds("Load YCD or XML").is_some());
            editor.update(view, |s, cx| {
                assert!(s.tools.motion_panel && !s.tools.view_panel);
                assert_eq!(s.tools.page, 3);
                s.act(Action::ToggleToolsMenu, cx);
            });
            view.run_until_parked();
            let project_button = view.debug_bounds("tb-fullproj").unwrap();
            view.simulate_click(project_button.center(), gpui::Modifiers::default());
            view.run_until_parked();
            editor.update(view, |s, _| {
                assert_eq!(s.tools.page, 4);
                assert!(s.tools_menu_open);
            });
            for selector in ["file-menu", "third-party"] {
                let button = view.debug_bounds(selector).unwrap();
                view.simulate_click(button.center(), gpui::Modifiers::default());
                view.run_until_parked();
            }
            editor.update(view, |s, _| assert_eq!(s.file_menu, Some(true)));
            view.simulate_click(
                gpui::point(px(width / 2.), px(400.)),
                gpui::Modifiers::default(),
            );
            view.run_until_parked();
            editor.update(view, |s, cx| {
                assert!(s.file_menu.is_none());
                assert!(s.tools_menu_open);
                s.act(Action::ToggleToolsMenu, cx);
                assert!(!s.tools_menu_open);
            });
        }
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn undo_redo_status_and_empty_stacks_preserve_preview(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("one.vcloth"), true).unwrap();
            s.run(Action::ToggleDraftAutosave).unwrap();
            s.run(Action::Undo).unwrap();
            assert!(!s.p.disable_draft_autosave && s.message.contains("Ctrl+Y"));
            s.run(Action::Redo).unwrap();
            assert!(s.p.disable_draft_autosave && s.message.contains("autosave is off"));
            s.undo.clear();
            s.p.items.push(pack::Item {
                textures: vec!["a.ytd".into(), "b.ytd".into()],
                ..Default::default()
            });
            s.texture = 1;
            for action in [Action::Undo, Action::Redo] {
                s.run(action).unwrap();
                assert_eq!(s.texture, 1);
                assert!(s.message.starts_with("Nothing to"));
            }
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn unsaved_makeup_is_independent_of_project_save_and_follows_its_tab(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("first.vcloth"), true).unwrap();
            s.tools.makeup_layers.push(crate::extras::MakeupLayer::new(
                "Brows".into(), image::RgbaImage::new(4, 4)
            ));
            s.tools.makeup_dirty = true;
            s.run(Action::Save).unwrap();
            assert!(!s.dirty && s.needs_close_prompt(false));
            s.reload_project(None).unwrap();
            assert!(s.needs_close_prompt(false));
            s.set_project(dir.path().join("second.vcloth"), true).unwrap();
            assert!(!s.needs_close_prompt(false));
            assert!(s.needs_close_prompt(true));
            s.switch_tab(0);
            assert_eq!(s.tools.makeup_layers[0].name, "Brows");
            assert!(s.needs_close_prompt(false));
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn missing_project_reuses_unsaved_tab_or_reports_how_to_reopen(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            let first = dir.path().join("one.vcloth");
            s.set_project(first.clone(), true).unwrap();
            s.edit();
            s.p.details.author = "Unsaved".into();
            std::fs::remove_file(&first).unwrap();
            s.set_project(dir.path().join("two.vcloth"), true).unwrap();
            assert!(s.set_project(first.clone(), true).is_err());
            s.set_project(first.clone(), false).unwrap();
            assert_eq!(s.active, 0);
            assert_eq!(s.tabs.len(), 1);
            assert!(s.dirty);
            assert_eq!(s.p.details.author, "Unsaved");
            assert!(!first.exists());

            let missing = dir.path().join("moved.vcloth");
            let error = s.set_project(missing, false).unwrap_err().to_string();
            assert!(error.contains("use Open") && error.contains("moved.vcloth"));
            assert!(s.dirty);
            assert_eq!(s.tabs.len(), 1);
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn draft_targets_follow_tabs_but_never_cross_sessions(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            let first = dir.path().join("one.vcloth");
            let second = dir.path().join("two.vcloth");
            for path in [&first, &second] {
                s.set_project(path.clone(), true).unwrap();
                s.edit();
            }
            let targets = s.draft_targets();
            assert_eq!(targets.len(), 2);
            s.switch_tab(0);
            let (info, result) = s.prepare_draft(&targets[1]).unwrap().complete();
            assert_eq!(info.path, second);
            assert!(result.is_ok());
            s.finish_draft(&info, result);
            assert!(!s.tabs[0].pending_draft);
            s.edit();
            s.p.details.author = "Latest".into();
            let (info, result) = s.prepare_draft(&targets[0]).unwrap().complete();
            assert!(result.is_ok());
            assert_ne!(info.revision, targets[0].revision);
            s.finish_draft(&info, result);
            assert_eq!(
                project::open(&project::draft_path(&first))
                    .unwrap()
                    .details
                    .author,
                "Latest"
            );
            s.edit();
            s.run(Action::Save).unwrap();
            s.edit();
            assert!(s.prepare_draft(&targets[0]).is_none());
            let fresh = s.draft_targets();
            s.discard_draft().unwrap();
            s.close_document();
            s.set_project(first, false).unwrap();
            s.edit();
            assert!(s.prepare_draft(&fresh[0]).is_none());
            assert_eq!(s.draft_targets().len(), 1);
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn partial_discard_rearms_recovery(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let first = dir.path().join("first.vcloth");
            let second = dir.path().join("second.vcloth");
            let mut s = Studio::blank(cx.focus_handle());
            for path in [&first, &second] {
                s.set_project(path.clone(), true).unwrap();
                s.edit();
                s.p.details.author = "Unsaved".into();
            }
            for job in s.draft_jobs() {
                let (job, result) = job.complete();
                assert!(result.is_ok());
                s.finish_draft(&job, result);
            }
            assert!(s.draft_jobs().is_empty());
            let draft = project::draft_path(&first);
            let bytes = std::fs::read(&draft).unwrap();
            let lock = std::fs::File::create(second.with_extension("vcloth.lock")).unwrap();
            lock.try_lock().unwrap();
            s.switch_tab(0);
            assert!(s.apply_close_choice(vec![0, 1], false).is_err());
            assert_eq!(s.active, 1);
            assert!(!draft.exists());
            assert!(project::draft_path(&second).exists());
            let jobs = s.draft_jobs();
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].info.path, first);
            jobs[0].run().unwrap();
            assert_eq!(std::fs::read(draft).unwrap(), bytes);
            drop(lock);
            s.apply_close_choice(vec![1, 0], false).unwrap();
            assert!(s.draft_jobs().is_empty());
            assert!(!project::draft_path(&first).exists());
            assert!(!project::draft_path(&second).exists());
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn managed_save_refreshes_numeric_path_matches(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join("batch_987654321");
            std::fs::create_dir(&source).unwrap();
            let original = source.join("shirt.ydd");
            std::fs::write(&original, b"original model").unwrap();
            let file = dir.path().join("pack.vcloth");
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(file.clone(), true).unwrap();
            s.edit();
            s.p.link_assets = false;
            s.p.items.push(pack::Item {
                model: original.display().to_string(),
                gender: "female".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            });
            s.query = Some(super::LibraryQuery::from("batch987654321"));
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [0]);
            s.run(Action::Save).unwrap();
            let managed = file.with_added_extension("assets").join("0/shirt.ydd");
            assert_eq!(std::path::Path::new(&s.p.items[0].model), managed);
            assert_eq!(std::fs::read(&managed).unwrap(), b"original model");
            assert_eq!(std::fs::read(original).unwrap(), b"original model");
            assert_eq!(
                project::open(&file).unwrap().items[0].model,
                s.p.items[0].model
            );
            assert!(s.filtered_rows().unwrap().is_empty());
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn project_findings_do_not_target_a_matching_garment(cx: &mut gpui::TestAppContext) {
        use crate::ui::Tone;
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("issues.vcloth"), true)
                .unwrap();
            for model in ["collision.ydd", "coat.ydd"] {
                s.p.items.push(pack::Item {
                    model: model.into(),
                    textures: vec!["diffuse.ytd".into()],
                    ..Default::default()
                });
            }
            s.tools.findings = vec![
                crate::audit::Finding {
                    item: 0,
                    project_level: true,
                    alternate: None,
                    asset: "collision.ydd".into(),
                    variation: None,
                    fatal: true,
                    detail: "Project conflict".into(),
                },
                crate::audit::Finding {
                    item: 1,
                    project_level: false,
                    alternate: None,
                    asset: "coat.ydd".into(),
                    variation: None,
                    fatal: false,
                    detail: "Garment advice".into(),
                },
            ];
            s.tools.error_count = Some(1);
            assert_eq!(s.health_counts(), (1, 1));
            assert_eq!(s.library_health().affected, 1);
            assert!(s.item_health(0).is_none());
            assert!(matches!(s.item_health(1), Some(Tone::Warning)));
            s.issues_only = true;
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [1]);

            s.index = 1;
            s.tools.selected.insert(1);
            s.tool(Tool::StepIssue(false)).unwrap();
            assert_eq!(s.tools.issue_cursor, Some(0));
            assert_eq!(s.tools.page, 2);
            assert_eq!(s.index, 1);
            assert!(s.message.contains("Project conflict"));
            assert!(s.tool(Tool::ShowFinding(0)).is_err());
            assert!(s.tool(Tool::MarkBlocking).is_err());
            assert_eq!(s.tools.selected, std::collections::BTreeSet::from([1]));
            assert!(matches!(
                s.commands("Save validation report").first(),
                Some((_, Action::Tool(Tool::Report)))
            ));
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn library_health_counts_distinct_visible_garments(cx: &mut gpui::TestAppContext) {
        use crate::ui::Tone;
        use std::sync::Arc;
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            for model in ["blue.ydd", "green.ydd", "bluecoat.ydd", "red.ydd"] {
                s.p.items.push(pack::Item {
                    model: model.into(),
                    textures: vec!["diffuse.ytd".into()],
                    ..Default::default()
                });
            }
            s.p.items[0].textures.clear();
            s.p.items[3].textures.clear();
            s.p.items[3].reserved_drawable = true;
            let finding = |item, fatal| crate::audit::Finding {
                project_level: false,
                alternate: None,
                item,
                variation: None,
                asset: "fixture".into(),
                fatal,
                detail: "Check garment".into(),
            };
            s.tools.findings = vec![finding(0, true), finding(0, false), finding(1, false)];
            s.tools.error_count = Some(1);
            s.tools.warnings.push("Project-wide advice".into());
            assert_eq!(s.health_counts(), (1, 3));
            assert_eq!(s.library_health().affected, 2);
            assert!(matches!(s.item_health(0), Some(Tone::Danger)));
            assert!(matches!(s.item_health(1), Some(Tone::Warning)));
            assert!(s.item_health(2).is_none() && s.item_health(3).is_none());

            s.issues_only = true;
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [0, 1]);
            s.query = Some(super::LibraryQuery::from("blue"));
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [0]);
            s.tools.marked_rows = Some(Arc::new(vec![1, 3]));
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [1]);
            s.tools.remap_rows(|i| 3 - i);
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [0]);
            s.tools.invalidate_checks();
            assert_eq!(s.health_counts(), (0, 1));
            assert!(matches!(s.item_health(0), Some(Tone::Warning)));
            assert!(s.item_health(1).is_none());
            s.edit();
            s.p.items[0].textures.push("restored.ytd".into());
            assert_eq!(s.library_health().affected, 0);
            assert!(s.filtered_rows().unwrap().is_empty());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn compare_replaces_previous_pair_and_filters(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let root = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(root.path().join("pairs.vcloth"), true)
                .unwrap();
            let mut rigs = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP)).unwrap();
            for i in 0..4 {
                let file = root.path().join(format!("{i}.ydd"));
                let slot = ["jbib", "hair"][i % 2];
                let name = format!("mp_m_freemode_01/{slot}_000_u.ydd");
                std::io::copy(
                    &mut rigs.by_name(&name).unwrap(),
                    &mut std::fs::File::create(&file).unwrap(),
                )
                .unwrap();
                s.p.items.push(pack::Item {
                    slot: slot.into(),
                    gender: "male".into(),
                    keep_preview: (i == 0).then_some(0),
                    source_group: "shirts".into(),
                    model: file.display().to_string(),
                    ..Default::default()
                });
            }
            let mut previous = None;
            for (first, second) in [(0, 2), (1, 3)] {
                s.tools.frames.push(s.p.items[0].model.clone().into());
                s.camera[2] = 3.;
                s.pan = [0.2, -0.3];
                s.issues_only = true;
                s.query = Some(super::LibraryQuery::from("old search"));
                s.collapsed_categories.insert("jbib".into());
                s.collapsed_subfolders.insert("jbib/shirts".into());
                s.tool(Tool::DuplicateFor(second, first)).unwrap();
                assert!(!s.issues_only && s.query.is_none());
                let shown = s.filtered_rows().unwrap();
                assert_eq!(shown.as_slice(), [first, second]);
                assert_eq!(s.index, second);
                assert_eq!(s.tools.page, 2);
                assert_eq!(s.camera[2], 1.);
                assert_eq!(s.pan, [0.; 2]);
                assert!(s.frame.is_some(), "{}", s.diagnostic);
                let view = s.view.as_ref().unwrap();
                assert!(!view.has_outfit_layers());
                let pixels = view.render(0., 0., 1., 128, 128);
                if let Some(old) = previous.replace(pixels.clone()) {
                    assert!(old != pixels, "Compare retained the previous model");
                }
                assert_eq!(
                    s.library_rows(Some(&shown))
                        .iter()
                        .filter(|row| matches!(row, super::LibraryRow::Item(_)))
                        .count(),
                    2
                );
                s.tools.fit_selection = true;
                s.camera[2] = 2.5;
                s.pan = [0.13, -0.08];
                for expected in [first, second] {
                    s.tool(Tool::DuplicateFor(second, first)).unwrap();
                    assert_eq!(s.index, expected);
                    assert_eq!(s.camera[2], 2.5);
                    assert_eq!(s.pan, [0.13, -0.08]);
                }
                assert_eq!(s.p.items[0].keep_preview, Some(0));
            }
            for row in [1, 3, 1] {
                s.run(super::Action::ToggleRowCheck(row)).unwrap();
                assert!(s.tools.reviewing_duplicates());
                assert_eq!(s.filtered_rows().unwrap().as_slice(), [1, 3]);
            }
            s.tool(Tool::MarkMatches).unwrap();
            assert!(s.tools.reviewing_duplicates());
            assert_eq!(s.tools.selected.iter().copied().collect::<Vec<_>>(), [1, 3]);
            s.run(super::Action::ClearSearch).unwrap();
            assert!(s.filtered_rows().is_none() && s.tools.selected.is_empty());
            assert!(!s.tools.reviewing_duplicates());
            s.tool(Tool::DuplicateFor(3, 1)).unwrap();
            use super::wardrobe::{Change, Mode};
            s.change_browser(Change::Layout(Mode::Grid));
            s.change_browser(Change::Layout(Mode::Compare));
            s.run(super::Action::ClearSearch).unwrap();
            assert!(s.wardrobe.mode == Mode::Grid);
            assert!(s.filtered_rows().is_none() && s.tools.selected.is_empty());
            assert!(!s.tools.reviewing_duplicates());
            s.tool(Tool::DuplicateFor(3, 1)).unwrap();
            s.change_browser(Change::Stars);
            s.run(super::Action::ToggleIssuesOnly).unwrap();
            assert!(s.wardrobe.has_filter() && s.issues_only);
            s.run(super::Action::ReviewMarks).unwrap();
            assert!(!s.wardrobe.has_filter() && !s.issues_only);
            assert!(s.filtered_rows().is_none() && s.tools.selected.is_empty());
            assert!(!s.tools.reviewing_duplicates());
            assert_eq!(s.p.items[0].keep_preview, Some(0));
            s.change_browser(Change::Layout(Mode::Catalogue));
            for number in ["000", "014"] {
                let path = root.path().join(format!("shirt-{number}.ytd"));
                let name = format!("mp_m_freemode_01/jbib_diff_{number}_a_uni.ytd");
                std::io::copy(
                    &mut rigs.by_name(&name).unwrap(),
                    &mut std::fs::File::create(&path).unwrap(),
                )
                .unwrap();
                s.p.items[2].textures.push(path.display().to_string());
            }
            s.tools.selected.insert(2);
            s.tools.last_clicked_row = Some(2);
            s.tools.remember(2, 1);
            s.tool(Tool::DuplicateFor(3, 1)).unwrap();
            s.run(super::Action::ToggleRowCheck(1)).unwrap();
            s.run(super::Action::Select(1)).unwrap();
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [1, 3]);
            s.tool(Tool::DuplicateFor(2, 0)).unwrap();
            s.tool(Tool::LayerMarked).unwrap();
            assert!(s.tools.reviewing_duplicates());
            s.run(super::Action::SaveCamera).unwrap();
            assert!(s.p.camera.is_some());
            assert!(s.tools.reviewing_duplicates());
            s.run(super::Action::ClearSearch).unwrap();
            assert!(s.wardrobe.mode == Mode::Catalogue);
            assert_eq!(s.tools.selected.iter().copied().collect::<Vec<_>>(), [2]);
            assert_eq!(s.tools.variation(2), 1);
            assert_eq!(s.tools.last_clicked_row, Some(2));
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn library_step_follows_visible_categories_and_subfolders(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("groups.vcloth"), true)
                .unwrap();
            for (slot, group) in [("jbib", ""), ("jbib", "B"), ("hair", ""), ("jbib", "A")] {
                s.p.items.push(pack::Item {
                    slot: slot.into(),
                    source_group: group.into(),
                    ..Default::default()
                });
            }
            // Hair, then the A and B subfolders, then the ungrouped top.
            assert_eq!(s.library_step(None, true), Some(2));
            assert_eq!(s.library_step(None, false), Some(0));
            for (from, to) in [(2, 3), (3, 1), (1, 0), (0, 2)] {
                assert_eq!(s.library_step(Some(from), true), Some(to));
                assert_eq!(s.library_step(Some(to), false), Some(from));
            }
            s.run(Action::ToggleSubfolderCollapse(0)).unwrap();
            assert_eq!(s.library_step(Some(2), true), Some(1));
            assert_eq!(s.library_step(Some(3), true), Some(2));
            assert_eq!(s.library_step(Some(3), false), Some(0));
            s.run(Action::ToggleCategoryCollapse("jbib")).unwrap();
            assert_eq!(s.library_step(Some(2), true), Some(2));
            s.run(Action::ToggleCategoryCollapse("hair")).unwrap();
            assert_eq!(s.library_step(Some(2), true), None);
            assert_eq!(s.library_step(None, false), None);
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn library_step_keeps_recent_grid_order_during_navigation(cx: &mut gpui::TestAppContext) {
        use super::wardrobe::{Change, Mode};
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("recent.vcloth"), true)
                .unwrap();
            for model in ["a", "b", "c", "unvisited"] {
                s.p.items.push(pack::Item {
                    slot: "jbib".into(),
                    model: model.into(),
                    ..Default::default()
                });
            }
            for item in &s.p.items[..3] {
                s.wardrobe.visit(item);
            }
            s.run(Action::ToggleCategoryCollapse("jbib")).unwrap();
            s.change_browser(Change::Layout(Mode::Grid));
            s.change_browser(Change::Recent);
            assert_eq!(s.library_step(Some(3), true), Some(2));
            assert_eq!(s.library_step(Some(3), false), Some(0));
            for (from, to) in [(2, 1), (1, 0), (0, 2)] {
                assert_eq!(s.library_step(Some(from), true), Some(to));
                s.wardrobe.visit(&s.p.items[to]);
                assert_eq!(s.library_step(Some(to), false), Some(from));
            }
            s.change_browser(Change::Recent);
            s.change_browser(Change::Recent);
            assert_eq!(s.library_step(Some(2), true), Some(0));
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn filtered_layout_and_issue_rows_follow_marks_and_checks(cx: &mut gpui::TestAppContext) {
        use std::sync::Arc;
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("filters.vcloth"), true)
                .unwrap();
            for (index, group) in ["A", "B", "C"].into_iter().enumerate() {
                s.p.items.push(pack::Item {
                    slot: "jbib".into(),
                    gender: "female".into(),
                    index: index as u32,
                    source_group: group.into(),
                    model: dir
                        .path()
                        .join(format!("{group}.ydd"))
                        .display()
                        .to_string(),
                    ..Default::default()
                });
            }
            s.issues_only = true;
            s.tools.marked_rows = Some(Arc::new(vec![0, 1]));
            let first = s.filtered_rows().unwrap();
            assert_eq!(first.as_slice(), [0, 1]);
            assert!(Arc::ptr_eq(&first, &s.filtered_rows().unwrap()));
            let layout = s.library_rows(Some(&first));
            assert!(Arc::ptr_eq(&layout, &s.library_rows(Some(&first))));
            assert_eq!(s.subfolder_keys, ["jbib/A", "jbib/B"]);

            // Only the issue cache holds the old marks when remap_rows writes.
            s.tools.remap_rows(|i| 2 - i);
            let second = s.filtered_rows().unwrap();
            assert_eq!(second.as_slice(), [1, 2]);
            assert_eq!(s.library_rows(Some(&second)).len(), 5);
            assert_eq!(s.subfolder_keys, ["jbib/B", "jbib/C"]);
            s.run(Action::ToggleSubfolderCollapse(0)).unwrap();
            assert_eq!(s.library_rows(Some(&second)).len(), 4);
            s.run(Action::ToggleSubfolderCollapse(0)).unwrap();
            assert_eq!(s.library_rows(Some(&second)).len(), 5);

            // A texture path suppresses the quick warning but is missing on disk.
            s.edit();
            s.p.items[1]
                .textures
                .push(dir.path().join("missing.ytd").display().to_string());
            let before = s.filtered_rows().unwrap();
            assert_eq!(before.as_slice(), [2]);
            s.tools.run_checks(&s.p).unwrap();
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [1, 2]);
            s.tools.invalidate_checks();
            assert_eq!(s.filtered_rows().unwrap().as_slice(), [2]);

            s.issues_only = false;
            let marked = s.filtered_rows().unwrap();
            assert_eq!(s.library_rows(Some(&marked)).len(), 5);
            drop(marked);
            s.tools.remap_rows(|i| 2 - i);
            let marked = s.filtered_rows().unwrap();
            assert_eq!(s.library_rows(Some(&marked)).len(), 5);
            assert_eq!(s.subfolder_keys, ["jbib/A", "jbib/B"]);
            s.edit();
            s.p.items[0].source_group = "B".into();
            assert_eq!(s.library_rows(Some(&marked)).len(), 4);
            assert_eq!(s.subfolder_keys, ["jbib/B"]);
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn library_layout_tracks_visibility_and_project_edits(cx: &mut gpui::TestAppContext) {
        use std::sync::Arc;
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("layout.vcloth"), true)
                .unwrap();
            s.p.items = vec![
                pack::Item {
                    slot: "jbib".into(),
                    source_group: "One".into(),
                    ..Default::default()
                };
                2
            ];
            let first = s.library_rows(None);
            assert_eq!(first.len(), 4);
            assert!(Arc::ptr_eq(&first, &s.library_rows(None)));
            s.run(Action::ToggleSubfolderCollapse(0)).unwrap();
            assert_eq!(s.library_rows(None).len(), 2);
            s.run(Action::ToggleCategoryCollapse("jbib")).unwrap();
            assert_eq!(s.library_rows(None).len(), 1);
            s.run(Action::ToggleCategoryCollapse("jbib")).unwrap();
            s.edit();
            s.p.items[0].source_group = "Two".into();
            assert_eq!(s.library_rows(None).len(), 4);
            assert_eq!(s.library_rows(Some(&std::sync::Arc::new(vec![0]))).len(), 3);
            assert_eq!(s.subfolder_keys, ["jbib/Two"]);
            assert_eq!(s.library_rows(None).len(), 4);
            assert_eq!(s.subfolder_keys, ["jbib/One", "jbib/Two"]);
            s.run(Action::ToggleFolderView).unwrap();
            assert_eq!(s.library_rows(None).len(), 2);
            s.p.items.pop();
            assert_eq!(s.library_rows(None).len(), 1);
        });
    }

    #[test]
    #[ignore = "Windows release profiling: 100k synthetic rows with 28 repeated texture paths"]
    fn foreground_library_profile() {
        use std::hint::black_box;
        use std::time::Instant;
        let complete = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let passed = complete.clone();
        Application::new().run(move |cx| {
            let mut s = Studio::blank(cx.focus_handle());
            let row = pack::Item {
                slot: "jbib".into(),
                textures: vec!["example_diffuse_a_uni.ytd".into(); 28],
                ..Default::default()
            };
            s.p.items = vec![row; 100_000];
            for (i, item) in s.p.items.iter_mut().enumerate() {
                item.model = format!("example_{i}.ydd");
                item.source_group = format!("collection-{}", i % 100);
            }
            for _ in 0..31 {
                let start = Instant::now();
                let rows = s.library_rows(None);
                let build = start.elapsed().as_micros();
                assert_eq!(rows.len(), 100_101);
                assert_eq!(s.subfolder_keys.len(), 100);
                let start = Instant::now();
                let active = rows
                    .iter()
                    .position(|r| matches!(r,super::LibraryRow::Item(i) if *i==black_box(99_999)));
                let lookup = start.elapsed().as_micros();
                assert_eq!(active, Some(100_100));
                let start = Instant::now();
                assert_eq!(black_box(s.health_counts()), (0, 100_000));
                eprintln!(
                    "library_us {build} {lookup} {}",
                    start.elapsed().as_micros()
                );
            }
            s.tools.invalidate_checks();
            // Time ten visible warnings on a fully checked, large pack.
            s.tools.findings = (0..s.p.items.len())
                .map(|item| crate::audit::Finding {
                    project_level: false,
                    alternate: None,
                    item,
                    variation: None,
                    asset: String::new(),
                    fatal: false,
                    detail: String::new(),
                })
                .collect();
            s.tools.error_count = Some(0);
            for frame in 0..31 {
                let start = Instant::now();
                for idx in frame * 10..frame * 10 + 10 {
                    assert!(matches!(
                        black_box(s.item_health(idx)),
                        Some(crate::ui::Tone::Warning)
                    ));
                }
                eprintln!("indicators_us {}", start.elapsed().as_micros());
            }
            s.tools.invalidate_checks();
            let snapshot = project::history::Snapshot::capture(&s.p, None);
            for change in [false, true] {
                if change {
                    for item in &mut s.p.items {
                        item.source_group.clear();
                    }
                }
                for _ in 0..5 {
                    let start = Instant::now();
                    let current = project::history::Snapshot::capture(&s.p, Some(&snapshot));
                    let capture = start.elapsed().as_micros();
                    let start = Instant::now();
                    drop(black_box(current));
                    eprintln!(
                        "snapshot_us {change} {capture} {}",
                        start.elapsed().as_micros()
                    );
                }
            }
            passed.store(true, std::sync::atomic::Ordering::SeqCst);
            cx.quit();
        });
        assert!(complete.load(std::sync::atomic::Ordering::SeqCst));
    }

    fn with_studio(test: impl FnOnce(&mut Studio, &mut gpui::Context<Studio>) + 'static) {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let complete = Arc::new(AtomicBool::new(false));
        let passed = complete.clone();
        Application::new().run(move |cx| {
            cx.new(move |cx| {
                let mut s = Studio::blank(cx.focus_handle());
                test(&mut s, cx);
                passed.store(true, Ordering::SeqCst);
                s
            });
            cx.quit();
        });
        assert!(complete.load(Ordering::SeqCst));
    }

    #[test]
    #[ignore = "Requires Windows GPUI"]
    fn unused_catalog_actions() {
        with_studio(|s, _| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("names.vcloth");
            s.set_project(path.clone(), true).unwrap();
            let model = dir.path().join("top.ydd");
            std::fs::write(&model, b"catalog fixture").unwrap();
            s.p.items.push(pack::Item {
                gender: "female".into(),
                slot: "jbib".into(),
                model: model.to_str().unwrap().into(),
                ..Default::default()
            });
            s.p.catalog_tags = vec!["Future".into()];
            s.p.catalog_groups = vec!["Unused".into(), "New".into()];
            s.tool(Tool::TagCatalog).unwrap();
            assert_eq!(s.p.name_catalog(false)[0].1, 0);
            s.tool(Tool::UseName(0)).unwrap();
            s.tool(Tool::SubmitTag).unwrap();
            assert_eq!(s.p.items[0].tags, ["Future"]);
            s.tool(Tool::GroupCatalog).unwrap();
            s.tool(Tool::ForgetName(1)).unwrap();
            assert_eq!(s.p.catalog_groups, ["New"]);
            s.run(Action::Undo).unwrap();
            assert_eq!(s.p.catalog_groups, ["Unused", "New"]);
            s.tool(Tool::GroupCatalog).unwrap();
            s.tool(Tool::RenameTag(1)).unwrap();
            let name = s.tools.tag.as_mut().unwrap();
            assert_eq!(name.selection(), Some((0, name.text.len())));
            name.insert_str("Weekend");
            s.tool(Tool::SubmitTag).unwrap();
            s.tool(Tool::UseName(1)).unwrap();
            s.tool(Tool::SubmitTag).unwrap();
            s.run(Action::Save).unwrap();
            let reopened = project::open(&path).unwrap();
            assert_eq!(
                reopened.name_catalog(true),
                vec![("New".into(), 0), ("Weekend".into(), 1)]
            );
            assert_eq!(reopened.name_catalog(false), vec![("Future".into(), 1)]);
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI and VCLOTH_MATERIAL_YDD / VCLOTH_MATERIAL_YTD"]
    fn queued_brush() {
        use std::sync::Arc;
        with_studio(|s, cx| {
            let dir = tempfile::tempdir().unwrap();
            s.path = Some(dir.path().join("brush.vcloth"));
            s.p.items.push(pack::Item {
                model: std::env::var("VCLOTH_MATERIAL_YDD").unwrap(),
                textures: vec![std::env::var("VCLOTH_MATERIAL_YTD").unwrap()],
                ..Default::default()
            });
            s.panel_render_size = [800, 800];
            s.load();
            s.tool(Tool::Start).unwrap();
            let before = s.tools.editor.as_ref().unwrap().image();
            let view = s.view.as_ref().unwrap();
            let point = (1..10)
                .flat_map(|y| (1..10).map(move |x| [x as f32 / 10., y as f32 / 10.]))
                .find(|&p| {
                    view.pick_texture_color(
                        s.viewport_camera(),
                        [800, 800],
                        p,
                        s.tools.entry,
                        false,
                    )
                    .is_some()
                })
                .expect("No visible garment texture");
            *s.tools.bounds.lock().unwrap() = gpui::Bounds::new(
                gpui::point(gpui::px(0.), gpui::px(0.)),
                gpui::size(gpui::px(800.), gpui::px(800.)),
            );
            if !s.tools.painting {
                s.tool(Tool::Paint).unwrap();
            }
            s.camera_dirty = false;
            let old = s.frame.clone().unwrap();
            let pan = s.pan;
            s.pan = [2., 2.];
            assert_ne!(s.viewport_camera(), s.frame_camera);
            s.paint(
                gpui::point(gpui::px(point[0] * 800.), gpui::px(point[1] * 800.)),
                false,
                cx,
            );
            assert!(s.camera_dirty && Arc::ptr_eq(&old, s.frame.as_ref().unwrap()));
            s.pan = pan;
            let painted = s.tools.editor.as_ref().unwrap().image();
            assert!(painted != before);
            s.act(Action::Tool(Tool::Wire), cx);
            assert!(s.view.as_ref().unwrap().wireframe);
            assert!(s.tools.editor.as_ref().unwrap().image() == painted);
            s.act(Action::Tool(Tool::RestoreBrush), cx);
            s.paint(
                gpui::point(gpui::px(point[0] * 800.), gpui::px(point[1] * 800.)),
                false,
                cx,
            );
            assert!(s.tools.editor.as_ref().unwrap().image() == before);
            s.act(Action::Tool(Tool::UndoPaint), cx);
            assert!(s.tools.editor.as_ref().unwrap().image() == painted);
            s.act(Action::Tool(Tool::UndoPaint), cx);
            assert!(s.tools.editor.as_ref().unwrap().image() == before);
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI and VCLOTH_LOD_SAMPLE"]
    fn direct_lod_selection() {
        with_studio(|s, _| {
            s.p.items.push(pack::Item {
                model: std::env::var("VCLOTH_LOD_SAMPLE").unwrap(),
                ..Default::default()
            });
            s.load();
            s.tool(Tool::Lod).unwrap();
            assert!(s.tools.lods.len() > 1);
            for row in s.tools.lods.clone().into_iter().rev() {
                s.tool(Tool::PickLod(Some(row.level))).unwrap();
                assert_eq!(s.tools.lod, Some(row.level));
                let mesh = s.view.as_ref().unwrap().mesh_stats();
                assert_eq!(
                    (mesh.vertices, mesh.triangles),
                    (row.vertices, row.triangles)
                );
            }
            s.tool(Tool::PickLod(None)).unwrap();
            assert!(s.tools.lod.is_none());
            assert!(s.tool(Tool::PickLod(Some(4))).is_err());
            assert!(s.tools.lod.is_none());
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI and VCLOTH_RIG_SAMPLE"]
    fn alternate_shader_edit() {
        with_studio(|s, _| {
            let temp = tempfile::tempdir().unwrap();
            let file = temp.path().join("material.vcloth");
            s.set_project(file.clone(), true).unwrap();
            let model = std::env::var("VCLOTH_RIG_SAMPLE").unwrap();
            let original = std::fs::read(&model).unwrap();
            let alt = temp.path().join("alt.ydd");
            std::fs::write(&alt, &original).unwrap();
            s.p.addon = true;
            s.p.items.push(pack::Item {
                model: model.clone(),
                alternates: vec![alt.display().to_string(), model.clone()],
                gender: "female".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            });
            s.load();
            s.tool(Tool::Alt).unwrap();
            assert_eq!(s.tools.alt, 1);
            let before = s.view.as_ref().unwrap().shine_values.clone();
            s.tool(Tool::Shine(0.25)).unwrap();
            s.tool(Tool::Falloff(1.)).unwrap();
            let expected = s.view.as_ref().unwrap().shine_values.clone();
            assert_ne!(before, expected);
            assert!(s.save_shader_copy(&alt).is_err());
            let out = temp.path().join("edited.ydd");
            s.save_shader_copy(&out).unwrap();
            assert_eq!(s.p.items[0].model, model);
            assert_eq!(s.p.items[0].alternates[1], model);
            let thumbs = temp.path().join("alternate-thumbnails");
            s.tool(Tool::ThumbnailAlternates).unwrap();
            assert_eq!(s.variation_thumbnails(&thumbs).unwrap(), 3);
            let records = std::fs::read_to_string(thumbs.join("thumbnails.jsonl")).unwrap();
            let rows: Vec<serde_json::Value> = records
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert!(rows[0].get("alternate").is_none());
            assert_eq!(rows[1]["alternate"], 0);
            assert_eq!(rows[1]["model"], "edited.ydd");
            assert_eq!(rows[2]["alternate"], 1);
            assert_eq!(rows[2]["drawable_id"], rows[0]["drawable_id"]);
            assert_eq!(s.tools.alt, 1);
            assert_eq!(s.view.as_ref().unwrap().shine_values, expected);
            assert_eq!(std::fs::read(&alt).unwrap(), original);
            s.run(Action::Undo).unwrap();
            assert_eq!(s.p.items[0].alternates[0], alt.display().to_string());
            s.run(Action::Redo).unwrap();
            s.run(Action::Save).unwrap();
            let saved = project::open(&file).unwrap();
            let values = super::preview::material::Material::open(std::path::Path::new(
                &saved.items[0].alternates[0],
            ))
            .unwrap()
            .values;
            assert_eq!(values, expected);
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI and VCLOTH_RIG_SAMPLE"]
    fn locate_open_project_assets() {
        with_studio(|s, _| {
            let temp = tempfile::tempdir().unwrap();
            let file = temp.path().join("live.vcloth");
            s.set_project(file.clone(), true).unwrap();
            s.p.items.push(pack::Item {
                model: std::env::var("VCLOTH_RIG_SAMPLE").unwrap(),
                gender: "female".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            });
            s.run(Action::Save).unwrap();
            let before = std::fs::read(&file).unwrap();
            let original = s.p.items[0].model.clone();
            let tree = temp.path().join("live.vcloth.assets");
            let backup = temp.path().join("moved");
            std::fs::create_dir(&backup).unwrap();
            std::fs::rename(&tree, backup.join("live.vcloth.assets")).unwrap();
            s.edit();
            s.p.items[0].tags.push("Unsaved".into());
            s.locate_assets(std::slice::from_ref(&backup)).unwrap();
            assert_ne!(s.p.items[0].model, original);
            assert!(s.frame.is_some(), "{}", s.diagnostic);
            assert_eq!(before, std::fs::read(&file).unwrap());
            s.run(Action::Undo).unwrap();
            assert_eq!(s.p.items[0].model, original);
            assert_eq!(s.p.items[0].tags, ["Unsaved"]);
            s.run(Action::Redo).unwrap();
            assert!(s.frame.is_some());
            s.run(Action::Save).unwrap();
            std::fs::remove_dir_all(backup).unwrap();
            let saved = project::open(&file).unwrap();
            assert_eq!(saved.items[0].tags, ["Unsaved"]);
            assert_eq!(
                std::fs::read(&saved.items[0].model).unwrap(),
                std::fs::read(std::env::var("VCLOTH_RIG_SAMPLE").unwrap()).unwrap()
            );
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI and VCLOTH_RIG_SAMPLE"]
    fn selection_frame_guard() {
        use std::sync::Arc;
        with_studio(|s, _| {
            let temp = tempfile::tempdir().unwrap();
            s.set_project(temp.path().join("switch.vcloth"), true)
                .unwrap();
            let model = std::env::var("VCLOTH_RIG_SAMPLE").unwrap();
            for index in 0..2 {
                s.p.items.push(pack::Item {
                    model: model.clone(),
                    index,
                    ..Default::default()
                });
            }
            s.load();
            let previous = s.frame.clone().unwrap();
            // Queue multiple variation changes before GPUI can finish a decode.
            // These paths must never be read synchronously by run_action.
            s.p.items[0].textures = vec!["a.ytd".into(), "b.ytd".into()];
            for (action, expected) in [
                (Action::Texture, 1),
                (Action::PreviousTexture, 0),
                (Action::PickTexture(1), 1),
            ] {
                let prior = s.pending_selection.clone();
                s.run_action(action, true).unwrap();
                assert_eq!(s.texture, expected);
                let request = s.pending_selection.as_ref().unwrap();
                assert!(prior.is_none_or(|old| !Arc::ptr_eq(&old, request)));
                assert!(s.awaiting_selection_frame);
                assert!(Arc::ptr_eq(&previous, s.frame.as_ref().unwrap()));
            }
            let request = s.pending_selection.clone().unwrap();
            s.tools.marked_rows = Some(Arc::new(vec![0]));
            for action in [Action::Select(0), Action::Next, Action::Prev] {
                s.run_action(action, true).unwrap();
                assert_eq!(s.texture, 1);
                assert!(Arc::ptr_eq(&request, s.pending_selection.as_ref().unwrap()));
            }
            s.tools.marked_rows = None;
            s.p.items[0].textures.clear();
            s.frame = None;
            s.run_action(Action::Next, true).unwrap();
            assert!(s.pending_selection.is_some() && s.frame.is_none());
            assert!(s.awaiting_selection_frame);
            s.run_action(Action::Prev, true).unwrap();
            s.frame = Some(previous.clone());
            s.run_action(Action::Next, true).unwrap();
            assert_eq!(s.index, 1);
            assert!(s.pending_selection.is_some());
            assert!(Arc::ptr_eq(&previous, s.frame.as_ref().unwrap()));
            assert!(s.tool(Tool::Pin).is_err());
            assert!(s.tool(Tool::SideBySide).is_err());
            assert!(s.tool(Tool::Wipe).is_err());
            assert!(s.tools.pinned.is_none());
            // A completed decode alone does not replace the displayed frame.
            s.pending_selection = None;
            s.view = Some(
                super::preview::Preview::load(model.as_ref(), None)
                    .unwrap()
                    .into(),
            );
            assert!(s.tool(Tool::Pin).is_err());
            // An intervening interactive redraw queues work without publishing.
            let interactive = super::INTERACTIVE_DRAW.replace(true);
            s.draw();
            super::INTERACTIVE_DRAW.set(interactive);
            assert!(s.awaiting_selection_frame);
            assert!(Arc::ptr_eq(&previous, s.frame.as_ref().unwrap()));
            assert!(s.tool(Tool::Pin).is_err());
            assert!(s.tool(Tool::SideBySide).is_err());
            s.draw();
            s.tool(Tool::Pin).unwrap();
            let pinned = s.tools.pinned.as_ref().unwrap();
            assert!(!Arc::ptr_eq(&previous, pinned));
            assert!(Arc::ptr_eq(s.frame.as_ref().unwrap(), pinned));
            s.tool(Tool::Wipe).unwrap();
            assert_eq!(s.tools.wipe, Some(0.5));
            s.tool(Tool::SideBySide).unwrap();
            assert!(s.tools.side_by_side && s.tools.wipe.is_none());
            s.tool(Tool::Wipe).unwrap();
            assert!(!s.tools.side_by_side && s.tools.wipe.is_some());
            s.tool(Tool::ClearPin).unwrap();
            assert!(s.tools.wipe.is_none() && s.tools.pinned.is_none());
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI and VCLOTH_REPLACE_SAMPLE"]
    fn timed_preview() {
        use std::sync::Arc;
        with_studio(|s, cx| {
            let model = std::env::var("VCLOTH_REPLACE_SAMPLE").unwrap();
            s.view = Some(
                super::preview::Preview::load(model.as_ref(), None)
                    .unwrap()
                    .into(),
            );
            let start = std::time::Instant::now();
            s.motion_timer = Some(start);
            s.turntable = Some((start, 0.));
            s.tools.playing = Some(start);
            let ticket = s.pending_render.begin();
            let scene = s.view.as_ref().unwrap().0.clone();
            let now = start + std::time::Duration::from_secs(3);
            assert!(s.motion_tick(start, now));
            assert!(Arc::ptr_eq(&scene, &s.view.as_ref().unwrap().0));
            drop(scene);
            drop(ticket);
            assert!(s.motion_tick(start, now));
            assert!(s.camera_dirty && s.frame.is_none());
            assert!(s.view.as_ref().unwrap().pose_phase.is_some());
            assert!((s.camera[0] - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
            s.p.items.push(pack::Item {
                model,
                ..Default::default()
            });
            s.draw();
            let old = s.frame.clone().unwrap();
            let ticket = s.pending_render.begin();
            let mesh = Arc::as_ptr(&s.view.as_ref().unwrap().0);
            let original = s.view.as_ref().unwrap().wireframe;
            for expected in [!original, original] {
                s.tool(super::tools::Tool::Wire).unwrap();
                let view = s.view.as_ref().unwrap();
                assert_eq!(view.wireframe, expected);
                assert_eq!(mesh, Arc::as_ptr(&view.0));
                assert!(s.preview_dirty);
                assert!(Arc::ptr_eq(&old, s.frame.as_ref().unwrap()));
            }
            s.tool(super::tools::Tool::SurfaceMaps).unwrap();
            s.tool(super::tools::Tool::HighlightMissing).unwrap();
            assert!(s.preview_dirty);
            assert!(s.submit_camera(cx).is_none());
            assert!(Arc::ptr_eq(&old, s.frame.as_ref().unwrap()));
            drop(ticket);
            assert!(s.submit_camera(cx).is_some());
            assert!(!s.preview_dirty);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("frame_001.obj");
            std::fs::write(&path, "v 0 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 3\n").unwrap();
            s.tools.frames = vec![dir.path().join("frame_000.obj"), path.clone()];
            let prior = Arc::downgrade(&s.view.as_ref().unwrap().0);
            s.accept_sequence(&prior, 1, super::preview::Preview::load(&path, None));
            assert_eq!(s.tools.frame, 1, "{}", s.diagnostic);
            assert!(s.view.as_ref().unwrap().has_geometry());
            s.accept_sequence(&prior, 0, Err(anyhow::anyhow!("stale")));
            assert!(s.tools.playing.is_some());
            let current = Arc::downgrade(&s.view.as_ref().unwrap().0);
            s.accept_sequence(
                &current,
                0,
                super::preview::Preview::load(&s.tools.frames[0], None),
            );
            assert!(s.tools.playing.is_none());
            assert!(s.diagnostic.contains("frame 1"));
            assert_eq!(s.tools.frame, 1);
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI"]
    fn tattoo_export_choices() {
        with_studio(|s, cx| {
            let temp = tempfile::tempdir().unwrap();
            let file = temp.path().join("choices.vcloth");
            s.set_project(file.clone(), true).unwrap();
            assert!(s.p.tattoo_outputs.all());
            let form = ScrollHandle::default();
            let designs = UniformListScrollHandle::default();
            drop(s.tattoo_panel(&form, &designs, cx));
            let esx = crate::tattoo::Output::Esx;
            s.run(Action::Tool(Tool::DesignOutput(Some(esx)))).unwrap();
            assert!(s.p.tattoo_outputs.all());
            assert!(
                !s.tools
                    .tattoo
                    .companion_formats
                    .as_ref()
                    .unwrap()
                    .0
                    .contains(&esx)
            );
            drop(s.tattoo_panel(&form, &designs, cx));
            s.run(Action::Tool(Tool::DesignOutput(None))).unwrap();
            assert!(s.tools.tattoo.companion_formats.is_none());
            for (output, _) in crate::tattoo::OUTPUTS {
                s.run(Action::Tool(Tool::TattooOutput(output))).unwrap();
            }
            assert!(s.p.tattoo_outputs.0.is_empty());
            s.run(Action::Undo).unwrap();
            assert_eq!(s.p.tattoo_outputs.0.len(), 1);
            s.run(Action::Redo).unwrap();
            s.run(Action::Save).unwrap();
            assert!(project::open(&file).unwrap().tattoo_outputs.0.is_empty());
        });
    }

    #[test]
    #[ignore = "Requires Windows GPUI and VCLOTH_MODEL pointing to a Legacy YDD"]
    fn automatic_import_review() {
        let model = std::env::var_os("VCLOTH_MODEL").unwrap();
        with_studio(move |s, cx| {
            let temp = tempfile::tempdir().unwrap();
            let file = temp.path().join("review.vcloth");
            s.set_project(file.clone(), true).unwrap();
            s.run(Action::ToggleReviewDuplicates).unwrap();
            s.run(Action::Save).unwrap();
            assert!(project::open(&file).unwrap().review_duplicates);
            s.run(Action::ToggleDraftAutosave).unwrap();
            assert!(s.dirty && s.pending_draft && s.draft_jobs().is_empty());
            s.run(Action::Save).unwrap();
            assert!(project::open(&file).unwrap().disable_draft_autosave);
            s.run(Action::ToggleDraftAutosave).unwrap();
            assert_eq!(s.draft_jobs().len(), 1);
            s.run(Action::Save).unwrap();
            let add = |id| {
                let folder = temp.path().join(format!("batch-{id}"));
                std::fs::create_dir(&folder).unwrap();
                std::fs::copy(&model, folder.join(format!("jbib_{id:03}_u.ydd"))).unwrap();
                folder
            };
            s.open_paths(vec![add(0)]).unwrap();
            assert!(s.review.is_none());
            assert_eq!(s.p.items.len(), 1);
            s.run(Action::ToggleAutoCompressImports).unwrap();
            s.run(Action::Save).unwrap();
            assert!(project::open(&file).unwrap().auto_compress_imports);
            assert!(!s.p.items[0].auto_compress);
            let folder = add(1);
            let before = s.undo.len();
            s.open_paths(vec![folder.clone()]).unwrap();
            assert!(s.review.is_some());
            drop(s.import_panel(&gpui::UniformListScrollHandle::default(), cx));
            s.run(Action::CancelReview).unwrap();
            assert_eq!(s.undo.len(), before);
            assert_eq!(s.p.items.len(), 1);
            s.import_clothing(&[folder]).unwrap();
            let skip = s.review.as_ref().unwrap().shortcut("s").unwrap();
            s.run(skip).unwrap();
            assert!(s.review.as_ref().unwrap().shortcut("enter").is_none());
            assert!(s.review.as_ref().unwrap().shortcut("m").is_none());
            assert!(s.run(Action::CommitReview).is_err());
            let keep = s.review.as_ref().unwrap().shortcut("k").unwrap();
            s.run(keep).unwrap();
            assert!(matches!(
                s.review.as_ref().unwrap().shortcut("m"),
                Some(Action::MergeReview)
            ));
            let import = s.review.as_ref().unwrap().shortcut("enter").unwrap();
            s.run(import).unwrap();
            assert_eq!(s.p.items.len(), 2);
            s.tools.selected.extend([0, 1]);
            s.run(Action::Tool(Tool::AutoCompress(true))).unwrap();
            assert!(s.p.items.iter().all(|i| i.auto_compress));
            s.run(Action::Undo).unwrap();
            assert!(!s.p.items[0].auto_compress && s.p.items[1].auto_compress);
            s.run(Action::Undo).unwrap();
            assert_eq!(s.p.items.len(), 1);
            assert!(s.p.review_duplicates);
            s.run(Action::ToggleReviewDuplicates).unwrap();
            assert!(s.p.auto_compress_imports);
            s.run(Action::ToggleAutoCompressImports).unwrap();
            s.open_paths(vec![add(2)]).unwrap();
            assert!(!s.p.items[1].auto_compress);
            assert!(s.review.is_none());
            assert_eq!(s.p.items.len(), 2);
        });
    }
    #[test]
    #[ignore = "Requires a Windows desktop and VCLOTH_SAMPLE"]
    fn garment_layer_visibility() {
        let root = std::path::PathBuf::from(std::env::var("VCLOTH_SAMPLE").unwrap());
        let (mut items, _) = pack::scan_paths(&[root], "female").unwrap();
        items.truncate(2);
        assert_eq!(items.len(), 2);
        let complete = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let passed = complete.clone();
        Application::new().run(move |cx| {
            let mut s = Studio::blank(cx.focus_handle());
            let temp = tempfile::tempdir().unwrap();
            s.set_project(temp.path().join("layers.vcloth"), true)
                .unwrap();
            s.p.items = items;
            s.p.addon = true;
            s.run(Action::Tool(Tool::Mark)).unwrap();
            s.run(Action::Select(1)).unwrap();
            assert_eq!(s.index, 1);
            assert!(s.tools.selected.contains(&0));
            let render = |s: &Studio| {
                let item = &s.p.items[1];
                let view = s
                    .scene(item, item.textures.first().map(std::path::Path::new))
                    .unwrap();
                (view.has_outfit_layers(), view.render(0.5, 0., 1., 256, 256))
            };
            let original = render(&s);
            assert!(original.0);
            s.run(Action::Tool(Tool::ToggleLayer(0))).unwrap();
            let hidden = render(&s);
            assert!(!hidden.0 && hidden.1 != original.1);
            assert!(s.tools.selected.contains(&0));
            s.run(Action::Tool(Tool::RestoreLayers)).unwrap();
            assert!(render(&s) == original);
            passed.store(true, std::sync::atomic::Ordering::SeqCst);
            cx.quit();
        });
        assert!(complete.load(std::sync::atomic::Ordering::SeqCst));
    }
    #[test]
    #[ignore = "Requires a Windows desktop and VCLOTH_SAMPLE"]
    fn studio_workflow() {
        let root = std::path::PathBuf::from(std::env::var("VCLOTH_SAMPLE").unwrap());
        let (mut items, _) = pack::scan_paths(&[root], "male").unwrap();
        items.truncate(2);
        assert_eq!(items.len(), 2);
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("test.vcloth");
        let complete = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let passed = complete.clone();
        Application::new().run(move |cx| {
            cx.open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                move |window, cx| {
                    let handle=window.window_handle();
                    cx.new(move |cx| {
                        // Exercise the actual desktop action handlers with real preview assets.
                        // The filesystem stress tests separately cover unique paths and bytes.
                        {
                            {
                                let mut filtered=Studio::new(cx);
                                filtered.set_project(temp.path().join("filtered.vcloth"),true).unwrap();
                                filtered.p.items=vec![items[0].clone(); 3];
                                filtered.p.items[0].textures.clear();
                                filtered.p.items[2].textures.clear();
                                filtered.issues_only=true;
                                assert_eq!(filtered.filtered_rows().unwrap().as_slice(),[0,2]);
                                filtered.run(Action::SelectRowRange(2)).unwrap();
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[0,2]);
                                filtered.run(Action::Next).unwrap();
                                assert_eq!(filtered.index,2);
                                filtered.run(Action::Prev).unwrap();
                                assert_eq!(filtered.index,0);
                                filtered.tools.selected.clear();
                                filtered.run(Action::Tool(Tool::MarkMatches)).unwrap();
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[0,2]);
                                filtered.issues_only=false;
                                filtered.tools.selected.clear();
                                filtered.p.items[0].source_group="A".into();
                                filtered.p.items[1].source_group="C".into();
                                filtered.p.items[2].source_group="B".into();
                                filtered.tools.last_clicked_row=Some(0);
                                filtered.run(Action::SelectRowRange(2)).unwrap();
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[0,2]);
                                filtered.run(Action::ToggleSubfolderCollapse(1)).unwrap();
                                filtered.tools.selected.clear();
                                filtered.run(Action::SelectRowRange(1)).unwrap();
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[1]);
                                filtered.run(Action::SelectRowRange(0)).unwrap();
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[0,1]);
                                filtered.tools.remap_rows(|i| 2-i);
                                assert_eq!(filtered.tools.last_clicked_row,Some(2));
                                filtered.tools.reset_selection();
                                assert_eq!(filtered.tools.last_clicked_row,None);
                                filtered.tools.last_clicked_row=Some(2);
                                filtered.run(Action::Tool(Tool::Clear)).unwrap();
                                assert_eq!(filtered.tools.last_clicked_row,None);
                                filtered.run(Action::ToggleFolderView).unwrap();
                                filtered.tools.last_clicked_row=Some(99);
                                filtered.run(Action::SelectRowRange(0)).unwrap();
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[0]);
                                assert!(filtered.tool(Tool::OptimizeOne(99)).is_err());
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[0]);
                                filtered.tool(Tool::SetGroupOne(2)).unwrap();
                                filtered.tools.tag=Some(ui::TextInput::new("Single"));
                                filtered.index=1;
                                filtered.tool(Tool::SubmitTag).unwrap();
                                assert_eq!(filtered.p.items[2].source_group,"Single");
                                assert_eq!(filtered.p.items[0].source_group,"A");
                                assert_eq!(filtered.p.items[1].source_group,"C");
                                assert_eq!(filtered.tools.selected.iter().copied().collect::<Vec<_>>(),[0]);
                                filtered.tool(Tool::SetGroupOne(2)).unwrap();
                                filtered.tools.cancel_tag();
                                filtered.tool(Tool::SetGroup).unwrap();
                                filtered.tools.tag=Some(ui::TextInput::new("Marked"));
                                filtered.tool(Tool::SubmitTag).unwrap();
                                assert_eq!(filtered.p.items[0].source_group,"Marked");
                                assert_eq!(filtered.p.items[2].source_group,"Single");
                                filtered.tool(Tool::SetGroupOne(2)).unwrap();
                                filtered.tools.tag=Some(ui::TextInput::new("Stale"));
                                filtered.draft_revision+=1;
                                assert!(filtered.tool(Tool::SubmitTag).is_err());
                                assert_eq!(filtered.p.items[2].source_group,"Single");
                                filtered.tools.cancel_tag();
                                filtered.index=0;
                                filtered.issues_only=true;
                                filtered.query=Some(crate::LibraryQuery::from("absent-needle"));
                                filtered.run(Action::Next).unwrap();
                                assert_eq!(filtered.index,0);
                            }
                        }
                        if std::env::var_os("VCLOTH_SKIP_SCALE_FIXTURE").is_none() {
                            let mut large=Studio::new(cx);
                            large.set_project(temp.path().join("scale.vcloth"),true).unwrap();
                            let mut row=items[0].clone();
                            row.textures=vec![row.textures[0].clone();28];
                            large.p.items=vec![row;100_000];
                            large.p.items[99_999].tags.push("scale-end".into());
                            large.p.items[50_000].textures.truncate(26);
                            let start=std::time::Instant::now();
                            let copies=crate::audit::exact_duplicates(&large.p.items).unwrap();
                            assert_eq!(copies.len(),99_997);
                            large.index=88_888;
                            large.review_cleanup(copies, "across the project").unwrap();
                            large.merge_advanced_duplicates().unwrap();
                            assert_eq!(large.index,0);
                            assert_eq!(large.p.items.len(),3);
                            eprintln!("100000 exact copy scan and removal in {:?}",start.elapsed());
                            large.run(Action::Undo).unwrap();
                            assert_eq!(large.p.items.len(),100_000);
                            large.index=0;
                            large.run(Action::Tool(Tool::MatchingModels)).unwrap();
                            assert_eq!(large.tools.marked_rows.as_ref().unwrap().len(),100_000);
                            assert_eq!(large.tools.page,5);
                            large.run(Action::Tool(Tool::Clear)).unwrap();
                            {
                                let original=large.p.items[0].labels.clone();
                                let model=large.p.items[0].model.clone();
                                large.run(Action::Tool(Tool::MarkMatches)).unwrap();
                                large.run(Action::Tool(Tool::MarkedBehavior(Some(true)))).unwrap();
                                let start=std::time::Instant::now();
                                large.run(Action::Tool(Tool::DrawableFlag(512))).unwrap();
                                eprintln!("100000 marked flag edit in {:?}",start.elapsed());
                                assert!(large.p.items.iter().all(|item|item.behavior.flags==512));
                                large.run(Action::Undo).unwrap();
                                assert!(large.p.items.iter().all(|item|item.behavior.flags==0));
                                large.run(Action::Tool(Tool::BehaviorPanel(false))).unwrap();
                                large.run(Action::Tool(Tool::MarkMatches)).unwrap();
                                large.run(Action::Tool(Tool::RenameMarked)).unwrap();
                                let apply=Action::Tool(Tool::ApplyName(false));
                                assert!(large.run(apply).is_err());
                                let draft=large.tools.label.as_mut().unwrap();
                                draft.input(&original,Some("Veste été")).unwrap();
                                draft.focus(true);
                                draft.input(&original,Some("FR")).unwrap();
                                assert_eq!(draft.numbered_name(1),"Veste été 001");
                                large.run(apply).unwrap();
                                assert_eq!(large.p.items[0].labels["fr"],"Veste été 001");
                                assert_eq!(large.p.items[99_999].labels["fr"],"Veste été 100000");
                                assert_eq!(large.p.items[0].model,model);
                                large.run(Action::Undo).unwrap();
                                assert_eq!(large.p.items[0].labels,original);
                                assert_eq!(large.p.items[99_999].labels,original);
                                eprintln!("100000 numbered translations and single undo passed");
                            }
                            large.run(Action::Tool(Tool::MarkOverflow)).unwrap();
                            assert_eq!(large.tools.selected.len(),99_999);
                            assert!(!large.tools.selected.contains(&50_000));
                            assert_eq!(large.tools.marked_rows.as_ref().unwrap().len(),99_999);
                            large.run(Action::Tool(Tool::Clear)).unwrap();
                            assert!(large.tools.marked_rows.is_none());
                            large.run(Action::Search).unwrap();
                            large.query.as_mut().unwrap().change(|q|q.push_str("SCALE-END"));
                            large.run(Action::Next).unwrap();
                            assert_eq!(large.index,99_999);
                            assert!(large.frame.is_some(),"{}",large.diagnostic);
                            large.run(Action::Tool(Tool::MarkMatches)).unwrap();
                            assert_eq!(large.tools.selected.iter().copied().collect::<Vec<_>>(),[99_999]);
                            large.tools.selected.insert(1);
                            large.run(Action::ReviewMarks).unwrap();
                            assert!(large.query.is_none());
                            assert_eq!(large.tools.marked_rows.as_deref().unwrap().as_slice(),[1,99_999]);
                            large.run(Action::Next).unwrap();
                            assert_eq!(large.index,1);
                            large.run(Action::Prev).unwrap();
                            assert_eq!(large.index,99_999);
                            large.run(Action::Tool(Tool::MarkMatches)).unwrap();
                            assert_eq!(large.tools.selected.len(),2);
                            large.run(Action::Next).unwrap();
                            large.run(Action::Tool(Tool::Mark)).unwrap();
                            assert_eq!(large.index,99_999);
                            assert_eq!(large.tools.marked_rows.as_deref().unwrap().as_slice(),[99_999]);
                            large.run(Action::ReviewMarks).unwrap();
                            assert!(large.tools.marked_rows.is_none());
                            let order=large.p.items[99_999].textures.clone();
                            large.run(Action::PreviousTexture).unwrap();
                            assert_eq!(large.texture,27);
                            large.run(Action::Texture).unwrap();
                            assert_eq!(large.texture,0);
                            large.run(Action::PickTexture(16)).unwrap();
                            assert_eq!(large.texture,16);
                            assert_eq!(large.tools.variation(99_999),16);
                            assert!(large.run(Action::PickTexture(28)).is_err());
                            assert_eq!(large.p.items[99_999].textures,order);
                            assert!(large.undo.is_empty());
                            large.run(Action::Tool(Tool::Page(5))).unwrap();
                            assert_eq!(large.tools.page,5);
                            large.run(Action::PickTexture(27)).unwrap();
                            large.run(Action::Select(99_998)).unwrap();
                            large.run(Action::PickTexture(27)).unwrap();
                            large.run(Action::Tool(Tool::SplitTextures)).unwrap();
                            assert_eq!(large.texture,27);
                            assert_eq!(large.tools.variation(99_999),25);
                            assert_eq!(large.p.items.len(),100_001);
                            assert_eq!(large.p.items[99_998].textures.len(),28);
                            assert_eq!(large.p.items[99_999].textures.len(),26);
                            assert_eq!(large.p.items[100_000].textures.len(),2);
                            large.run(Action::Undo).unwrap();
                            assert_eq!(large.p.items.len(),100_000);
                            assert_eq!(large.p.items[99_999].textures.len(),28);
                            large.run(Action::Redo).unwrap();
                            assert_eq!(large.p.items[100_000].textures.len(),2);
                            large.run(Action::Undo).unwrap();
                            large.tools.reset_selection();
                            for (n,row) in large.p.items.iter_mut().enumerate(){
                                row.textures.resize(28,row.textures[0].clone());
                                row.textures[26]=format!("{n}-27.ytd");
                                row.textures[27]=format!("{n}-28.ytd");
                            }
                            large.tools.selected.insert(10);
                            let start=std::time::Instant::now();
                            large.run(Action::Tool(Tool::SplitAll)).unwrap();
                            eprintln!("Whole project 100000 splits in {:?}",start.elapsed());
                            assert_eq!(large.p.items.len(),200_000);
                            assert_eq!(large.tools.selected.len(),1);
                            for n in 0..100_000 {
                                let source=&large.p.items[n].textures;
                                assert_eq!(source.len(),26);
                                assert!(source.iter().all(|path|path==&items[0].textures[0]));
                                assert_eq!(large.p.items[100_000+n].textures,[format!("{n}-27.ytd"),format!("{n}-28.ytd")]);
                            }
                            large.run(Action::Undo).unwrap();
                            assert_eq!(large.p.items.len(),100_000);
                            assert!(large.p.items.iter().enumerate().all(|(n,r)|r.textures.len()==28 && r.textures[27]==format!("{n}-28.ytd")));
                            eprintln!("GPUI 100000 x 28 search, preview, mark, split, undo and redo passed");
                        }
                        let mut imported=Studio::new(cx);
                        let resource=pack::recover::fixture(temp.path()).unwrap();
                        let target=temp.path().join("editable_copy");
                        assert!(project::from_resource(&resource,&resource.join("nested")).is_err());
                        assert!(!resource.join("nested").exists());
                        let manifest=resource.join("fxmanifest.lua");
                        let original=std::fs::read(&manifest).unwrap();
                        imported.open_resource_copy(&resource,&target).unwrap();
                        assert!(imported.p.addon && !imported.dirty);
                        assert_eq!(imported.path.as_deref(),Some(target.join("editable_copy.vcloth").as_path()));
                        assert!(imported.p.items.iter().all(|i|std::path::Path::new(&i.model).starts_with(&target)));
                        assert_eq!(pack::conditional_switches(&imported.p.items).unwrap()[0].alternate,2);
                        assert!(imported.p.items.iter().any(|i|i.heel_height()==Some(1.25)));
                        assert!(imported.p.items.iter().any(|i|i.first_person_mask.is_some()));
                        assert!(project::from_resource(&resource,&target).is_err());
                        assert_eq!(std::fs::read(manifest).unwrap(),original);
                        let saved=temp.path().join("resource.vcloth");
                        imported.set_project(saved.clone(),true).unwrap();
                        imported.dropped=vec![resource];
                        imported.run(Action::DropFiles).unwrap();
                        assert_eq!(pack::conditional_switches(&imported.p.items).unwrap()[0].alternate,2);
                        imported.run(Action::Save).unwrap();
                        let saved=project::open(&saved).unwrap();
                        assert!(saved.items.iter().any(|i|i.heel_height()==Some(1.25)));
                        assert!(saved.items.iter().any(|i|i.first_person_mask.is_some()));
                        drop(imported);
                        {
                            let mut editor = Studio::new(cx);
                            let original = temp.path().join("original.vcloth");
                            let copy = temp.path().join("copy.vcloth");
                            editor.set_project(original.clone(),true).unwrap();
                            editor.run(Action::Gender(!editor.p.female)).unwrap();
                            assert!(editor.save_copy(original.clone(),true).is_err());
                            let draft = project::draft_path(&copy);
                            std::fs::write(&draft,b"keep").unwrap();
                            assert!(editor.save_copy(copy.clone(),true).is_err());
                            assert_eq!(std::fs::read(&draft).unwrap(),b"keep");
                            std::fs::remove_file(draft).unwrap();
                            editor.save_copy(copy.clone(),true).unwrap();
                            assert_eq!(editor.path.as_ref(),Some(&copy));
                            assert!(!editor.dirty && editor.p.female);
                            assert!(project::open(&copy).unwrap().female);
                            assert!(!project::open(&original).unwrap().female);
                            editor.run(Action::Gender(!editor.p.female)).unwrap();
                            editor.run(Action::Save).unwrap();
                            assert!(!project::open(&copy).unwrap().female);
                            editor.switch_tab(0);
                            assert_eq!(editor.path.as_ref(),Some(&original));
                            assert!(editor.dirty && editor.p.female && editor.pending_draft);
                            editor.run(Action::Undo).unwrap();
                            assert!(!editor.p.female);
                        }
                        {
                            let mut editor=Studio::new(cx);
                            let path=temp.path().join("reload.vcloth");
                            let snapshot=temp.path().join("before_reload.vcloth");
                            editor.set_project(path.clone(),true).unwrap();
                            editor.run(Action::Gender(!editor.p.female)).unwrap();
                            assert!(editor.dirty && editor.p.female);
                            std::fs::write(&path,b"broken").unwrap();
                            assert!(editor.reload_project(Some(snapshot.clone())).is_err());
                            assert!(editor.dirty && editor.p.female && !snapshot.exists());
                            std::fs::write(&path,br#"{"female":false,"addon":false}"#).unwrap();
                            assert!(editor.reload_project(None).is_err());
                            assert!(editor.dirty && editor.p.female);
                            editor.reload_project(Some(snapshot.clone())).unwrap();
                            assert!(project::open(&snapshot).unwrap().female);
                            assert!(!editor.p.female && !editor.p.addon && !editor.dirty && !editor.pending_draft);
                            editor.run(Action::Undo).unwrap();
                            assert!(editor.p.female && editor.dirty);
                            editor.run(Action::Save).unwrap();
                            assert!(project::open(&path).unwrap().female);
                            assert!(editor.tabs.is_empty());
                        }
                        let mut s = Studio::new(cx);
                        s.focus.focus(window,cx);
                        let first = temp.path().join("one.vcloth");
                        s.set_project(first.clone(), true).unwrap();
                        let mesh=temp.path().join("male_torso.obj");
                        std::fs::write(&mesh,"v -1 0 -1\nv 1 0 -1\nv 0 0 1\nvt 0 0\nvt 1 0\nvt 0.5 1\nf 1/1 2/2 3/3\n").unwrap();
                        s.p.zone_meshes=crate::placement::read_set(temp.path()).unwrap();
                        s.run(Action::Tool(Tool::TattooPanel)).unwrap();
                        s.run(Action::Tool(Tool::TattooClear)).unwrap();
                        assert!(s.p.zone_meshes.is_empty());
                        s.run(Action::Undo).unwrap();
                        assert!(!s.tools.tattoo_open);
                        assert_eq!(s.p.zone_meshes.len(),1);
                        s.run(Action::Redo).unwrap();
                        assert!(s.p.zone_meshes.is_empty());
                        s.run(Action::Tool(Tool::TattooPanel)).unwrap();
                        assert!(s.tools.tattoo_open);
                        s.run(Action::Tool(Tool::TattooAdjust(0, 0.01))).unwrap();
                        s.run(Action::Tool(Tool::TattooPanel)).unwrap();
                        s.edit();
                        s.p.female = true;
                        s.camera[0] = 1.25;
                        s.set_project(temp.path().join("two.vcloth"), true).unwrap();
                        assert!(!s.dirty && !s.p.female);
                        s.set_project(temp.path().join("three.vcloth"), true)
                            .unwrap();
                        s.set_project(first, false).unwrap();
                        assert_eq!(s.tabs.len(), 2);
                        for from in 0..3 {
                            for to in 0..3 {
                                s.switch_tab(from);
                                s.switch_tab(to);
                                assert_eq!(s.active, to);
                                let order = s
                                    .documents()
                                    .map(|d| {
                                        d.path
                                            .as_ref()
                                            .unwrap()
                                            .file_stem()
                                            .unwrap()
                                            .to_str()
                                            .unwrap()
                                    })
                                    .collect::<Vec<_>>();
                                assert_eq!(order, ["one", "two", "three"]);
                            }
                        }
                        s.switch_tab(0);
                        assert!(s.dirty && s.p.female && s.pending_draft);
                        assert_eq!(s.camera[0], 1.25);
                        let first_job=s.draft_jobs().pop().unwrap();
                        s.switch_tab(1);
                        let (first_job,outcome)=first_job.complete();
                        s.finish_draft(&first_job,outcome);
                        assert!(s.draft_jobs().is_empty());
                        assert!(project::open(&project::draft_path(&first_job.path)).unwrap().female);
                        let revision=s.draft_revision;
                        s.run(Action::ImportOptions).unwrap();
                        assert!(s.import_options);
                        s.run(Action::Gender(s.p.female)).unwrap();
                        assert_eq!(s.draft_revision,revision);
                        assert!(!s.pending_draft);
                        s.run(Action::ImportOptions).unwrap();
                        assert!(!s.import_options);
                        s.run(Action::Gender(!s.p.female)).unwrap();
                        let prior=s.draft_jobs().pop().unwrap();
                        s.run(Action::Gender(!s.p.female)).unwrap();
                        let (prior,outcome)=prior.complete();
                        s.finish_draft(&prior,outcome);
                        assert!(s.pending_draft);
                        let current=s.draft_jobs().pop().unwrap();
                        s.finish_draft(&current.info,Err(anyhow::anyhow!("Simulated file lock")));
                        assert!(s.pending_draft);
                        s.run(Action::Save).unwrap();
                        current.run().unwrap();
                        assert!(!project::draft_path(&current.info.path).exists());
                        s.close_document();
                        assert_eq!(s.active, 1);
                        s.switch_tab(0);
                        assert_eq!(s.undo.len(), 2);
                        assert_eq!(s.undo[0].snapshot().unwrap().metadata.zone_meshes.len(), 1);
                        let previous = &s.undo[1].snapshot().unwrap().metadata;
                        assert!(previous.zone_meshes.is_empty() && !previous.female);
                        s.close_document();
                        s.close_document();
                        assert!(s.path.is_none());
                        s.run(Action::OpenSettings).unwrap();
                        assert!(s.settings_modal && s.settings_section == 0);
                        s.run(Action::CloseModals).unwrap();
                        assert!(!s.settings_modal);
                        s.run(Action::SettingsSection(2)).unwrap();
                        assert!(s.settings_modal && s.server.is_none());
                        s.run(Action::CloseModals).unwrap();
                        assert!(s.commands("close project").is_empty());
                        assert!(s.commands("build").iter().all(|(_, action)| matches!(action, Action::RestoreBuild)));
                        assert!(s.commands("tilt up").is_empty());
                        assert!(s.commands("zoom in").is_empty());
                        assert!(matches!(s.commands("quick look")[0].1, Action::QuickLook));
                        assert!(matches!(s.commands("import fivem resource")[0].1, Action::FromFiveM));
                        assert!(s.commands("choose files").is_empty());
                        assert!(s.commands("export resource").is_empty());
                        assert!(!s.commands("SAVE   as").iter().any(|(_,a)|matches!(a,Action::SaveAs)));
                        assert!(matches!(s.commands("notices")[0].1, Action::ThirdPartyNotices));
                        assert!(matches!(s.commands("save crash")[0].1, Action::CrashReport));
                        s.path = Some(file.clone());
                        assert!(matches!(s.commands("close tab")[0].1, Action::CloseTab));
                        assert!(matches!(s.commands("SAVE   as")[0].1, Action::SaveAs));
                        s.p.addon = true;
                        s.dropped = items
                            .iter()
                            .flat_map(|i| std::iter::once(&i.model).chain(&i.textures))
                            .map(std::path::PathBuf::from)
                            .collect();
                        let same_files=s.dropped.clone();
                        s.run(Action::DropFiles).unwrap();
                        let before=s.undo.len();
                        s.tools.warnings.push("keep previous warning".into());
                        assert!(s.import_clothing(&same_files).unwrap_err().to_string().contains("already"));
                        assert_eq!(s.undo.len(),before);
                        assert_eq!(s.tools.warnings.last().unwrap(),"keep previous warning");
                        s.tools.warnings.pop();
                        assert_eq!(s.p.items.len(), 2);
                        let incoming=temp.path().join("review");
                        std::fs::create_dir(&incoming).unwrap();
                        let first=&s.p.items[0];
                        let sex=if first.gender=="female" {"f"}else{"m"};
                        for n in [21,22]{std::fs::copy(&first.model,incoming.join(format!("mp_{sex}_freemode_01^jbib_{n:03}_{}.ydd",first.suffix))).unwrap();}
                        s.p.review_duplicates=true;
                        s.import_clothing(std::slice::from_ref(&incoming)).unwrap();
                        assert!(s.review.is_some());
                        assert_eq!(s.p.items.len(),2);
                        s.p.review_duplicates=false;
                        s.run(Action::CancelReview).unwrap();
                        assert_eq!(s.undo.len(),before);
                        s.review_import(&[incoming], true).unwrap();
                        s.run(Action::ChooseMatches(true)).unwrap();
                        s.run(Action::ToggleModel(0)).unwrap();
                        s.run(Action::CommitReview).unwrap();
                        assert_eq!(s.undo.len(),before+1);
                        assert_eq!(s.p.items.len(),3);
                        s.run(Action::Undo).unwrap();
                        s.run(Action::Select(0)).unwrap();
                        assert_eq!(s.p.items.len(),2);
                        s.run(Action::Tool(Tool::Mark)).unwrap();
                        s.run(Action::Select(1)).unwrap();
                        let previous=s.p.items[0].textures.clone();
                        let texture=s.p.items[1].textures[0].clone();
                        s.p.items[0].textures.push(texture);
                        s.run(Action::Tool(Tool::LayerTexture(0,-1))).unwrap();
                        assert_eq!(s.index,1);
                        assert_eq!(s.tools.variation(0),previous.len());
                        s.run(Action::Tool(Tool::LayerTexture(0,1))).unwrap();
                        assert_eq!(s.tools.variation(0),0);
                        s.p.items[0].textures=previous;
                        s.run(Action::Tool(Tool::SelectLayer(0))).unwrap();
                        assert_eq!(s.index,0);
                        s.run(Action::Tool(Tool::UnmarkLayer(0))).unwrap();
                        assert!(s.tools.selected.is_empty());
                        assert!(s.run(Action::Tool(Tool::SelectLayer(0))).is_err());
                        let current=s.index;
                        for (page,&(_,_,command)) in crate::tools::INSPECTOR_TABS.iter().enumerate(){
                            let action=s.commands(command)[0].1;
                            s.expanded=true;
                            s.run(action).unwrap();
                            assert!(!s.expanded);
                            assert_eq!(s.tools.page,page as u8);
                        }
                        let old=s.p.items[current].textures.len();
                        s.p.items[current].textures.push("missing-warning.ytd".into());
                        s.tools.run_checks(&s.p).unwrap();
                        let issue=s.tools.findings.iter().position(|f|f.item==current && f.variation==Some(old) && f.fatal).unwrap();
                        s.run(Action::Tool(Tool::ShowFinding(issue))).unwrap();
                        assert_eq!(s.texture,old);
                        s.p.items[current].textures.pop();
                        s.tools.invalidate_checks();
                        s.run(Action::PickTexture(0)).unwrap();
                        s.check_embedded_override();
                        s.run(Action::Tool(Tool::BuildYddLimit(true))).unwrap();
                        assert_eq!(s.p.items[s.index].build_ydd_limit,Some(1024));
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[s.index].build_ydd_limit,None);
                        s.run(Action::Tool(Tool::BuildYtdLimit(true))).unwrap();
                        assert_eq!(s.p.items[s.index].build_ytd_limits.get(&s.texture),Some(&1024));
                        s.run(Action::Undo).unwrap();
                        assert!(s.p.items[s.index].build_ytd_limits.is_empty());
                        s.run(Action::Tool(Tool::ListTextures(false))).unwrap();
                        s.run(Action::Tool(Tool::Entry(0))).unwrap();
                        {
                            let undo=s.undo.len();
                            let start=s.texture;
                            let original=s.p.items[s.index].textures.clone();
                            s.run(Action::Tool(Tool::PinTexture)).unwrap();
                            s.run(Action::Tool(Tool::CompareTextures)).unwrap();
                            assert_eq!(s.tools.comparison.as_ref().unwrap().difference.as_ref().unwrap().0,0);
                            s.run(Action::Tool(Tool::CloseComparison)).unwrap();
                            if original.len()>1 {
                                s.run(Action::Texture).unwrap();
                                s.run(Action::Tool(Tool::CompareTextures)).unwrap();
                                let comparison=s.tools.comparison.as_ref().unwrap();
                                assert_ne!(comparison.images[0].0,comparison.images[1].0);
                                if let Some((count,_))=&comparison.difference {
                                    eprintln!("YTD comparison found {count} changed RGBA pixels");
                                    s.run(Action::Tool(Tool::Difference)).unwrap();
                                    assert!(s.tools.comparison.as_ref().unwrap().show_difference);
                                }
                                s.run(Action::Tool(Tool::CloseComparison)).unwrap();
                                s.run(Action::PreviousTexture).unwrap();
                            }
                            assert_eq!(s.texture,start);
                            assert_eq!(s.undo.len(),undo);
                            assert_eq!(s.p.items[s.index].textures,original);
                        }
                        s.query=Some("hidden by filter".into());
                        s.tools.issue_indices.take();
                        s.tools.findings=vec![crate::audit::Finding{project_level:false,alternate:None,variation:None,item:1,asset:s.p.items[1].model.clone(),fatal:true,detail:"Repair model".into()};25];
                        s.tools.findings[0].item=0;
                        s.tools.findings[0].asset="Conditional clothing".into();
                        s.tools.findings[1].item=0;
                        s.tools.findings[1].asset=s.p.items[0].model.clone();
                        s.tools.findings[1].fatal=false;
                        s.tools.findings[2].item=usize::MAX;
                        s.run(Action::Tool(Tool::MarkBlocking)).unwrap();
                        assert_eq!(s.tools.marked_rows.as_deref().unwrap().as_slice(),[1]);
                        assert_eq!(s.index,1);
                        assert!(s.query.is_none());
                        assert!(s.run(Action::Tool(Tool::MarkOverflow)).is_err());
                        assert_eq!(s.tools.selected.len(),1);
                        s.tools.findings[1].fatal=true;
                        s.run(Action::Tool(Tool::MarkBlocking)).unwrap();
                        assert_eq!(s.tools.marked_rows.as_deref().unwrap().as_slice(),[0,1]);
                        s.run(Action::Tool(Tool::Clear)).unwrap();
                        s.query=Some("hidden by filter".into());
                        s.run(Action::Tool(Tool::CheckPage(99))).unwrap();
                        assert_eq!(s.tools.check_page,2);
                        s.run(Action::Tool(Tool::ShowFinding(24))).unwrap();
                        assert_eq!(s.index,1);
                        assert!(s.query.is_none());
                        assert_eq!(s.tools.page,0);
                        s.tools.error_count=Some(25);
                        // Replacing warnings invalidates the cached issue order, just as on import.
                        s.tools.issue_indices.take();
                        let old_warnings=std::mem::take(&mut s.tools.warnings);
                        s.tools.warnings.push("Import warning".into());
                        s.run(Action::Tool(s.tools.issue_action(false))).unwrap();
                        assert_eq!(s.tools.issue_cursor,Some(25));
                        assert_eq!(s.message,"Import warning");
                        assert_eq!(s.tools.page,2);
                        s.run(Action::Tool(s.tools.issue_action(false))).unwrap();
                        assert_eq!(s.tools.issue_cursor,Some(0));
                        assert_eq!(s.tools.check_page,0);
                        s.run(Action::Tool(s.tools.issue_action(true))).unwrap();
                        s.run(Action::Tool(s.tools.issue_action(true))).unwrap();
                        assert_eq!(s.tools.issue_cursor,Some(24));
                        assert_eq!(s.tools.check_page,2);
                        assert_eq!(s.tools.page,0);
                        s.tools.warnings=old_warnings;
                        s.tools.invalidate_checks();
                        assert!(s.tools.issue_cursor.is_none());
                        assert!(matches!(s.tools.issue_action(false),Tool::Check));
                        s.run(Action::Select(0)).unwrap();

                        assert!(matches!(s.commands("grzy")[0].1,Action::FromClothProject));
                        assert!(matches!(s.commands("tilt up")[0].1,Action::Up));
                        assert!(matches!(s.commands("tilt down")[0].1,Action::Down));
                        assert!(matches!(s.commands("ZOOM   in")[0].1,Action::ZoomIn));
                        assert!(matches!(s.commands("zoom out")[0].1,Action::ZoomOut));
                        let previous_view = s.view.take();
                        assert!(s.commands("tilt up").is_empty());
                        s.view = previous_view;
                        let (camera, dirty, redraw) = (s.camera, s.dirty, s.camera_dirty);
                        s.camera = [0., 0., 1.];
                        for (query, pitch, zoom) in [
                            ("tilt up", 0.2, 1.), ("tilt down", 0., 1.),
                            ("zoom in", 0., 1.2), ("zoom out", 0., 1.),
                        ] {
                            s.camera_dirty = false;
                            s.run_action(s.commands(query)[0].1, true).unwrap();
                            assert_eq!(s.camera, [0., pitch, zoom]);
                            assert!(s.camera_dirty);
                            assert_eq!(s.dirty, dirty);
                        }
                        s.camera = camera;
                        s.camera_dirty = redraw;
                        assert!(matches!(s.commands("choose files")[0].1,Action::Tool(Tool::Files)));
                        assert!(matches!(s.commands("YTD   import YDD")[0].1,Action::Tool(Tool::Files)));
                        assert!(matches!(s.commands("check project")[0].1,Action::Tool(Tool::Check)));
                        assert!(matches!(s.commands("search library")[0].1,Action::Search));
                        assert!(matches!(s.commands("export resource")[0].1,Action::Build));
                        assert!(matches!(s.commands("save visible ped")[0].1,Action::Tool(Tool::SaveVisibleDefaults)));
                        assert!(matches!(s.commands("restore ped")[0].1,Action::Tool(Tool::RestoreBodyDefaults)));
                        assert!(matches!(s.commands("clear ped")[0].1,Action::Tool(Tool::ClearBodyDefaults)));
                        assert!(matches!(s.commands("import five zip")[0].1,Action::ImportArchive));
                        assert!(matches!(
                            s.commands("zip FIVE")[0].1,
                            Action::Tool(Tool::ExportZip)
                        ));
                        {
                            let view = s.view.as_ref().unwrap();
                            assert!(view.has_geometry());
                            let original = s.renderer.accelerated;
                            s.renderer.accelerated=false;
                            let angles=[0.24,0.12,1.];
                            let pan=[0.03,-0.02];
                            let sheet=s.renderer.four_views(view,angles,pan,[384,216],true);
                            s.renderer.accelerated=original;
                            let png=temp.path().join("four-views.png");
                            crate::preview::Preview::write_png(&png,[384,216],sheet,true,Default::default()).unwrap();
                            let decoded=image::open(png).unwrap().into_rgba8();
                            assert_eq!(decoded.dimensions(),(384,216));
                            for k in 0..4 {
                                let tile=image::imageops::crop_imm(&decoded,k%2*192,k/2*108,192,108).to_image();
                                let yaw=angles[0]+k as f32*std::f32::consts::FRAC_PI_2;
                                let expected=view.render_viewport(crate::preview::ViewportCamera::new([yaw,angles[1],angles[2]],pan),[192,108]);
                                assert!(tile.pixels().any(|p|p[3]!=0));
                                assert_eq!(tile.into_raw(),expected,"tile {k}");
                            }
                        }
                        s.pan=[0.25,-0.15];
                        s.run(Action::SaveCamera).unwrap();
                        s.run(Action::Reset).unwrap();
                        assert_eq!(s.pan,[0.,0.]);
                        s.run(Action::RecallCamera).unwrap();
                        assert_eq!(s.pan,[0.25,-0.15]);
                        for action in [Action::Expand,Action::Resolution,Action::Transparency]{s.run(action).unwrap();}
                        assert!(s.expanded && s.uhd && !s.transparent);
                        s.run(Action::Expand).unwrap();
                        for (section,page) in [(ItemSection::Texture,3), (ItemSection::Files,0), (ItemSection::Identifiers,0)] {
                            s.run(Action::ToggleSection(section)).unwrap();
                            assert_eq!(s.tools.page,page);
                            assert!(s.item_section==Some(section) && !s.expanded);
                            s.run(Action::ToggleSection(section)).unwrap();
                            assert!(s.item_section.is_none());
                        }
                        {
                            let mut fitting=Studio::blank(s.focus.clone());
                            fitting.path=Some(temp.path().join("fitting.vcloth"));
                            let mesh=temp.path().join("hair-fit.obj");
                            std::fs::write(&mesh,"v -1 0 -1\nv 1 0 -1\nv 0 0 1\nvt 0.25 0.25\nf -3/1 -2/1 -1/1").unwrap();
                            for slot in ["hair","p_head"] {
                                let mut item=s.p.items[0].clone();
                                item.slot=slot.into();
                                item.model=mesh.to_string_lossy().into();
                                item.textures.clear();
                                item.gender="female".into();
                                fitting.p.items.push(item);
                            }
                            fitting.tools.selected.extend([0,1]);
                            {
                                let mut batch=Studio::blank(s.focus.clone());
                                batch.p.items=fitting.p.items.clone();
                                batch.p.items[0].model=temp.path().join("missing.ydd").to_string_lossy().into();
                                batch.tools.selected.insert(1);
                                let output=temp.path().join("marked-thumbnails");
                                std::thread::scope(|scope| {
                                    scope.spawn(|| {
                                        let handle=crate::progress::Cancellation::default();
                                        handle.cancel();
                                        handle.attach();
                                        assert!(batch.variation_thumbnails(&output).is_err());
                                    }).join().unwrap();
                                });
                                assert!(!output.exists());
                                assert_eq!(batch.variation_thumbnails(&output).unwrap(),1);
                                let index=std::fs::read_to_string(output.join("thumbnails.jsonl")).unwrap();
                                let row:serde_json::Value=serde_json::from_str(&index).unwrap();
                                assert_eq!(row["row"],2);
                                assert!(row["texture"].is_null());
                                assert!(output.join(row["file"].as_str().unwrap()).is_file());
                                assert!(batch.variation_thumbnails(&output).is_err());
                                batch.tools.selected.clear();
                                batch.p.items.swap(0,1);
                                let failed=temp.path().join("failed-thumbnails");
                                assert!(batch.variation_thumbnails(&failed).is_err());
                                assert!(!failed.exists());
                            }
                            fitting.p.items[1].set_hair_scale(Some(0.8)).unwrap();
                            let tops=|studio:&Studio, name:&str| {
                                let view=studio.scene(&studio.p.items[studio.index],None).unwrap();
                                let file=temp.path().join(name);
                                view.export_obj(&file).unwrap();
                                std::fs::read_to_string(file).unwrap().lines()
                                    .filter(|line|line.starts_with("v "))
                                    .map(|line|line.split_whitespace().last().unwrap().parse::<f32>().unwrap())
                                    .collect::<Vec<_>>()
                            };
                            fitting.load();
                            let marks=fitting.tools.selected.clone();
                            let camera=fitting.camera;
                            fitting.run(Action::Tool(Tool::OnlyActive)).unwrap();
                            assert!(fitting.view.as_ref().unwrap().only_active);
                            fitting.load();
                            assert!(fitting.view.as_ref().unwrap().only_active);
                            fitting.run(Action::Tool(Tool::OnlyActive)).unwrap();
                            assert!(!fitting.view.as_ref().unwrap().only_active);
                            assert_eq!(marks,fitting.tools.selected);
                            assert_eq!(camera,fitting.camera);
                            let hair=tops(&fitting,"hair-first.obj");
                        assert!((hair[2]-0.9184).abs()<0.0001 && (hair[5]-0.64167).abs()<0.001 && hair[0]==-1.);
                            fitting.index=1;
                            let hat=tops(&fitting,"hat-first.obj");
                            assert_eq!([hat[2],hat[5]],[hair[5],hair[2]]);
                            fitting.p.items[1].gender="male".into();
                            assert_eq!(tops(&fitting,"different-gender.obj")[5],1.);
                            fitting.run(Action::Tool(Tool::Hair)).unwrap();
                            let manual=tops(&fitting,"manual-hair.obj");
                        assert!(manual[2]==hat[2] && (manual[5]-0.949).abs()<0.0001);
                            if let (Ok(hair),Ok(hat))=(std::env::var("VCLOTH_HAIR_SAMPLE"),std::env::var("VCLOTH_HAT_SAMPLE")) {
                                fitting.run(Action::Tool(Tool::Hair)).unwrap();
                                fitting.p.items[0].model=hair;
                                fitting.p.items[1].model=hat;
                                fitting.p.items[1].gender="female".into();
                                let render=|studio:&Studio|studio.scene(&studio.p.items[1],None).unwrap().render(0.5,0.,1.,512,512);
                                let compressed=render(&fitting);
                                let fitted=tops(&fitting,"real-fit.obj");
                                fitting.p.items[1].set_hair_scale(None).unwrap();
                                let original=tops(&fitting,"real-original.obj");
                                assert!(compressed!=render(&fitting));
                                fitting.tools.selected.clear();
                                let hat=tops(&fitting,"real-hat.obj");
                                assert!(fitted.starts_with(&hat) && original.starts_with(&hat));
                                assert!(fitted[hat.len()..]!=original[hat.len()..]);
                                eprintln!("Hair fitting changed the rendered outfit and preserved all {} hat vertices",hat.len());
                            }
                        }
                        let before_copy=s.p.items.len();
                        s.run(Action::Duplicate).unwrap();
                        assert_eq!(s.index,before_copy);
                        assert_eq!(s.p.items[s.index].textures,s.p.items[0].textures);
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items.len(),before_copy);
                        s.run(Action::Redo).unwrap();
                        assert_eq!(s.p.items.len(),before_copy+1);
                        s.run(Action::Undo).unwrap();
                        s.run(Action::Select(0)).unwrap();
                        let old_labels=s.p.items[0].labels.clone();
                        let model=s.p.items[0].model.clone();
                        for (lang,name) in [("en","Studio Jacket"),("fr","Veste été")] {
                            s.run(Action::Tool(Tool::EditName)).unwrap();
                            for (code,value) in [(true,lang),(false,name)] {
                                s.run(Action::Tool(Tool::NameField(code))).unwrap();
                                s.tools.label.as_mut().unwrap().input(&s.p.items[0].labels,Some(value)).unwrap();
                            }
                            s.run(Action::Tool(Tool::ApplyName(false))).unwrap();
                        }
                        assert_eq!(model,s.p.items[0].model);
                        s.query=Some("ÉTÉ".into());
                        assert!(s.matches_query(&s.p.items[0]));
                        s.query=None;
                        let localized=temp.path().join("localized");
                        crate::catalog::export(&s.p,"demo",&localized).unwrap();
                        let bytes=std::fs::read(localized.join("labels-fr.gxt2")).unwrap();
                        assert!(bytes.windows("Veste été".len()).any(|w|w=="Veste été".as_bytes()));
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[0].labels["en"],"Studio Jacket");
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[0].labels,old_labels);
                        let original = s.p.items[0].slot.clone();
                        s.run(Action::Tool(Tool::Categories)).unwrap();
                        assert!(s.tools.categories);
                        assert!(s.run(Action::Tool(Tool::Slot("invalid"))).is_err());
                        assert_eq!(s.p.items[0].slot,original);
                        s.run(Action::Tool(Tool::Slot("feet"))).unwrap();
                        assert!(!s.tools.categories);
                        assert_eq!(s.p.items[0].slot, "feet");
                        s.run(Action::Tool(Tool::BehaviorPanel(true))).unwrap();
                        s.run(Action::Tool(Tool::Sound("shoe_high_heels"))).unwrap();
                        s.run(Action::Tool(Tool::DrawableFlag(512))).unwrap();
                        assert_eq!(s.p.items[0].behavior.sound(),"shoe_high_heels");
                        assert_eq!(s.p.items[0].behavior.flags,512);
                        assert!(s.run(Action::Tool(Tool::PropRender(2))).is_err());
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[0].behavior.flags,0);
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[0].behavior.sound(),"none");
                        s.run(Action::Tool(Tool::BehaviorPanel(false))).unwrap();
                        s.run(Action::Tool(Tool::Slot("feet"))).unwrap();
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[0].slot, original);
                        assert!(s.frame.is_some(), "{}", s.diagnostic);
                        s.run(Action::Tool(Tool::SurfaceMaps)).unwrap();
                        assert!(!s.view.as_ref().unwrap().material_maps_enabled);
                        s.run(Action::Tool(Tool::SurfaceMaps)).unwrap();
                        for a in [
                            Action::Tool(Tool::Mark),
                            Action::Next,
                            Action::Tool(Tool::Mark),
                            Action::Tool(Tool::Bulk),
                            Action::Tool(Tool::Tag),
                        ] {
                            s.run(a).unwrap();
                        }
                        s.tools.tag = Some(ui::TextInput::new("fit"));
                        s.run(Action::Tool(Tool::SubmitTag)).unwrap();
                        assert!(s.frame.is_some(), "{}", s.diagnostic);
                        s.run(Action::Save).unwrap();
                        let p = project::open(&file).unwrap();
                        assert_eq!(s.p.camera,p.camera);
                        assert_eq!(s.p.items[0].model,p.items[0].model);
                        assert_eq!(s.tools.lod_model.as_ref(),Some(&p.items[s.index].model));
                        assert!(
                            p.items
                                .iter()
                                .all(|i| i.tags == ["fit"] && i.gender == "male")
                        );
                        s.run(Action::Undo).unwrap();
                        assert!(s.p.items[0].tags.is_empty());
                        s.run(Action::Redo).unwrap();
                        s.run(Action::Tool(Tool::TagCatalog)).unwrap();
                        s.run(Action::Tool(Tool::FindTag(0))).unwrap();
                        assert!(s.p.items.iter().all(|i|s.matches_query(i)));
                        s.run(Action::Tool(Tool::RenameTag(0))).unwrap();
                        s.tools.tag=Some(ui::TextInput::new("Weekend"));
                        s.run(Action::Tool(Tool::SubmitTag)).unwrap();
                        assert!(s.p.items.iter().all(|i|i.tags==["Weekend"]));
                        s.run(Action::Undo).unwrap();
                        assert!(s.p.items.iter().all(|i|i.tags==["fit"]));
                        s.query = Some("FIT".into());
                        assert!(s.p.items.iter().all(|i| s.matches_query(i)));
                        s.run(Action::Tool(Tool::MarkMatches)).unwrap();
                        assert_eq!(s.tools.selected.len(),2);
                        s.run(Action::Tool(Tool::RemoveTag)).unwrap();
                        s.tools.tag=Some(ui::TextInput::new("fit"));
                        s.run(Action::Tool(Tool::SubmitTag)).unwrap();
                        assert!(s.p.items.iter().all(|i|i.tags.is_empty()));
                        s.run(Action::Undo).unwrap();
                        assert!(s.p.items.iter().all(|i|i.tags==["fit"]));
                        assert!(s.view.as_ref().unwrap().section_count()>0);
                        s.run(Action::Tool(Tool::MeshVisibility(crate::preview::Visibility::Toggle))).unwrap();
                        assert!(s.view.as_ref().unwrap().section_info().unwrap().1);
                        s.run(Action::Tool(Tool::MeshVisibility(crate::preview::Visibility::All))).unwrap();
                        assert!(!s.view.as_ref().unwrap().section_info().unwrap().1);
                        use crate::preview::RenderMode;
                        for mode in [RenderMode::Checker,RenderMode::Normals,RenderMode::Unlit,RenderMode::Clay,RenderMode::Lit]{
                            s.run(Action::Tool(Tool::RenderMode(mode))).unwrap();
                            s.run(Action::Refresh).unwrap();
                            assert_eq!(s.view.as_ref().unwrap().mode,mode);
                        }
                        use crate::preview::lighting::LightingPreset as LightMode;
                        s.run(Action::Tool(Tool::Light(LightMode::Hour(0)))).unwrap();
                        let night=s.view.as_ref().unwrap().render(0.,0.,1.,160,160);
                        s.run(Action::Tool(Tool::LightHour(-1))).unwrap();
                        assert_eq!(s.view.as_ref().unwrap().lighting.preset,LightMode::Hour(23));
                        s.run(Action::Tool(Tool::LightHour(1))).unwrap();
                        assert_eq!(s.view.as_ref().unwrap().lighting.preset,LightMode::Hour(0));
                        s.run(Action::Tool(Tool::Light(LightMode::Hour(12)))).unwrap();
                        assert!(night!=s.view.as_ref().unwrap().render(0.,0.,1.,160,160));
                        s.run(Action::Tool(Tool::Light(LightMode::Studio))).unwrap();
                        s.run(Action::Tool(Tool::LightNext)).unwrap();
                        assert_eq!(s.view.as_ref().unwrap().lighting.preset.label(),"Soft");
                        s.run(Action::Refresh).unwrap();
                        assert_eq!(s.view.as_ref().unwrap().lighting.preset.label(),"Soft");
                        s.query = Some("absent tag".into());
                        assert!(!s.p.items.iter().any(|i| s.matches_query(i)));
                        s.query = None;
                        s.run(Action::Earlier).unwrap();
                        s.run(Action::Tool(Tool::Group)).unwrap();
                        let original=s.p.items[s.index].clone();
                        let ytd=temp.path().join("new variation.ytd");
                        {
                            let mut batch=Studio::blank(s.focus.clone());
                            let manifest=temp.path().join("images.vcloth");
                            batch.path=Some(manifest.clone());
                            batch.p.addon=true;
                            let mut garment=original.clone();
                            let template=std::path::PathBuf::from(&garment.textures[0]);
                            garment.textures.clear();
                            batch.p.items.push(garment);
                            let png=temp.path().join("sample.png");
                            let jpg=temp.path().join("sample.jpg");
                            let dds=temp.path().join("sample.dds");
                            let pixels=crate::texture::comparison_image(&template,0).unwrap();
                            pixels.save(&png).unwrap();
                            image::DynamicImage::ImageRgba8(pixels.clone()).to_rgb8().save(&jpg).unwrap();
                            crate::texture::TextureEditor::export_entry_dds(&template,0,&dds).unwrap();
                            let bad=temp.path().join("small.png");
                            image::RgbaImage::new(1,1).save(&bad).unwrap();
                            assert!(crate::import_scan::VariationTarget::capture(&batch).unwrap().convert(&[png.clone(),bad],Some(&template),None).is_err());
                            assert!(batch.p.items[0].textures.is_empty() && batch.undo.is_empty());
                            let mut files=vec![png,jpg,dds];
                            for n in 3..28 {
                                let file=temp.path().join(format!("input-{n}.ytd"));
                                std::fs::copy(&template,&file).unwrap();
                                files.push(file);
                            }
                            batch.dropped=files;
                            batch.run(Action::DropFiles).unwrap();
                            assert_eq!(batch.p.items[0].textures.len(),28);
                            let before_move=batch.p.items[0].textures.clone();
                            batch.run(Action::MoveTexture(27,1)).unwrap();
                            assert_eq!(batch.texture,1);
                            assert_eq!(batch.p.items[0].textures[1],before_move[27]);
                            assert_eq!(batch.p.items[0].textures[0],before_move[0]);
                            batch.run(Action::Undo).unwrap();
                            assert_eq!(batch.p.items[0].textures,before_move);
                            project::save(&manifest,&batch.p).unwrap();
                            batch.run(Action::Undo).unwrap();
                            assert!(batch.p.items[0].textures.is_empty());
                            drop(batch);
                            let saved=project::open(&manifest).unwrap();
                            for path in &saved.items[0].textures[..3] {
                                let converted=crate::texture::comparison_image(std::path::Path::new(path),0).unwrap();
                                assert_eq!(converted.dimensions(),pixels.dimensions());
                            }
                            eprintln!("28 mixed YTD, PNG, JPEG and DDS variations saved and reopened");
                        }
                        std::fs::copy(&original.textures[0],&ytd).unwrap();
                        s.change_asset(pack::Asset::Texture(0),&ytd).unwrap();
                        assert_eq!(s.p.items[s.index].index,original.index);
                        assert_eq!(std::path::Path::new(&s.p.items[s.index].textures[0]),ytd);
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[s.index].textures,original.textures);
                        s.change_asset(pack::Asset::AddTexture,&ytd).unwrap();
                        s.run(Action::MoveTexture(s.texture,0)).unwrap();
                        assert_eq!(std::path::Path::new(&s.p.items[s.index].textures[0]),ytd);
                        s.run(Action::Undo).unwrap();
                        s.run(Action::Undo).unwrap();
                        assert_eq!(s.p.items[s.index].textures,original.textures);
                        s.run(Action::Tool(Tool::RenderMode(RenderMode::Checker))).unwrap();
                        s.run(Action::Tool(Tool::Start)).unwrap();
                        assert_eq!(s.view.as_ref().unwrap().mode,RenderMode::Unlit);
                        s.run(Action::Tool(Tool::Color)).unwrap();
                        s.tools.hex=Some("123".into());
                        assert!(s.tools.commit_color().is_err());
                        s.tools.hex=Some("#82dD07".into());
                        s.tools.commit_color().unwrap();
                        assert_eq!(s.tools.brush_color(),[130,221,7,255]);
                        s.run(Action::Tool(Tool::PickColor)).unwrap();
                        assert!(s.tools.sampling && !s.tools.painting);
                        s.run(Action::Tool(Tool::BrushPreset(1))).unwrap();
                        assert_eq!(s.tools.brush_color(),[255;4]);
                        assert!(!s.tools.sampling);
                        use super::tools::LayerAction;
                        s.tools
                            .editor
                            .as_mut()
                            .unwrap()
                            .paint([0.3, 0.4], 8, [255, 0, 0, 255]);
                        s.run(Action::Tool(Tool::Layer(LayerAction::Rename))).unwrap();
                        s.tools.rename.as_mut().unwrap().insert_str("Test brush");
                        assert!(s.run(Action::Tool(Tool::Layer(LayerAction::Remove))).is_err());
                        s.run(Action::Tool(Tool::Layer(LayerAction::Rename))).unwrap();
                        for a in [
                            LayerAction::Opacity(-25),
                            LayerAction::Toggle,
                            LayerAction::Toggle,
                        ] {
                            s.run(Action::Tool(Tool::Layer(a))).unwrap();
                        }
                        let brush = &s.tools.editor.as_ref().unwrap().layers()[0];
                        assert_eq!(brush.name, "Test brush");
                        assert_eq!(brush.opacity, 230);
                        assert!(brush.visible);
                        let stack=temp.path().join("brush.vclayers");
                        let png=temp.path().join("linked.png");
                        let ed=s.tools.editor.as_mut().unwrap();
                        ed.save_stack(&stack).unwrap();
                        let image=ed.image();
                        ed.export_linked_png(&png).unwrap();
                        assert_eq!(ed.linked_count(),1);
                        ed.load_stack(&stack).unwrap();
                        assert_eq!(ed.image(),image);
                        assert_eq!(ed.linked_count(),0);
                        s.run(Action::Tool(Tool::UndoPaint)).unwrap();
                        assert_eq!(s.tools.editor.as_ref().unwrap().linked_count(),1);
                        s.run(Action::Tool(Tool::Layer(LayerAction::Reload))).unwrap();
                        s.run(Action::Tool(Tool::Layer(LayerAction::Redo))).unwrap();
                        assert_eq!(s.tools.editor.as_ref().unwrap().linked_count(),0);
                        for t in [
                            Tool::Optimize,
                            Tool::Compare,
                            Tool::Compare,
                            Tool::UndoPaint,
                            Tool::Layer(LayerAction::Redo),
                            Tool::UndoPaint,
                            Tool::Paint,
                            Tool::Cancel,
                            Tool::Hair,
                            Tool::Heel,
                            Tool::Wire,
                            Tool::Check,
                        ] {
                            s.run(Action::Tool(t)).unwrap();
                        }
                        assert!(s.frame.is_some());
                        assert!(!s.tools.painting && s.tools.editor.is_none() && s.tools.rename.is_none());
                        assert_eq!(s.view.as_ref().unwrap().mode,RenderMode::Checker);
                        s.run(Action::Tool(Tool::RenderMode(RenderMode::Lit))).unwrap();
                        s.run(Action::Save).unwrap();
                        let reloaded = project::open(&file).unwrap();
                        assert_eq!(reloaded.items[0].index, s.p.items[0].index);
                        let rig =
                            std::path::PathBuf::from(std::env::var("VCLOTH_RIG_SAMPLE").unwrap());
                        s.p.items = pack::scan_paths(&[rig], "male").unwrap().0;
                        s.index = 0;
                        s.tools = Default::default();
                        s.load();
                        let mesh = std::path::PathBuf::from(&s.p.items[0].model);
                        s.tools.add_bodies(vec![mesh.clone(),mesh]).unwrap();
                        assert_eq!(s.tools.visible_bodies(),1);
                        s.run(Action::Tool(Tool::ToggleBody(0))).unwrap();
                        assert_eq!(s.tools.visible_bodies(),0);
                        s.run(Action::Tool(Tool::ToggleBody(0))).unwrap();
                        assert!(s.view.is_some(),"{}",s.diagnostic);
                        assert_eq!(s.tools.visible_bodies(),1);
                        s.tools.add_bodies(vec![std::path::PathBuf::from("unavailable.obj")]).unwrap();
                        s.run(Action::Tool(Tool::ToggleBody(1))).unwrap();
                        s.run(Action::Tool(Tool::RemoveBody(0))).unwrap();
                        assert!(s.view.is_some(),"{}",s.diagnostic);
                        assert_eq!(s.tools.visible_bodies(),0);
                        s.run(Action::Tool(Tool::RemoveBody(0))).unwrap();
                        assert_eq!(s.tools.visible_bodies(),0);
                        assert!(s.run(Action::Tool(Tool::ToggleBody(0))).is_err());
                        let a=temp.path().join("mp_m_freemode_01^uppr_000_u.ydd");
                        let b=temp.path().join("mp_m_freemode_01^uppr_001_u.ydd");
                        for file in [&a,&b]{std::fs::copy(&s.p.items[0].model,file).unwrap();}
                        s.tools.add_bodies(vec![a,b]).unwrap();
                        assert_eq!(s.tools.visible_bodies(),1);
                        for step in [1,-1]{
                            s.run(Action::Tool(Tool::CycleBody(0,step))).unwrap();
                            assert!(s.view.is_some(),"{}",s.diagnostic);
                            assert_eq!(s.tools.visible_bodies(),1);
                        }
                        s.run(Action::Tool(Tool::RemoveBody(1))).unwrap();
                        s.run(Action::Tool(Tool::RemoveBody(0))).unwrap();
                        for action in [Tool::Pin, Tool::Skeleton, Tool::Pose, Tool::Playback] {
                            s.run(Action::Tool(action)).unwrap();
                        }
                        let start = s.tools.playing.unwrap();
                        s.run(Action::ViewAngle(0)).unwrap();
                        s.run(Action::Floor).unwrap();
                        assert!(s.floor);
                        s.run(Action::Floor).unwrap();
                        assert!(!s.floor);
                        s.run(Action::Turntable).unwrap();
                        let timer=s.turntable.unwrap().0;
                        s.motion_timer=Some(timer);
                        assert!(s.motion_tick(timer,timer+std::time::Duration::from_secs(3)));
                        assert!((s.camera[0]-std::f32::consts::FRAC_PI_2).abs()<1e-5);
                        assert!(s.tools.playing.is_some());
                        s.run(Action::Turntable).unwrap();
                        assert!(s.playback_tick(start));
                        s.run(Action::Tool(Tool::Playback)).unwrap();
                        assert!(!s.playback_tick(start));
                        assert!(!s.motion_tick(timer,timer));
                        s.run(Action::ViewAngle(2)).unwrap();
                        assert_eq!(s.camera[0],std::f32::consts::PI);
                        s.run(Action::Reset).unwrap();
                        s.run(Action::Tool(Tool::ShowPinned)).unwrap();
                        assert!(s.tools.comparing && s.tools.pinned.is_some());
                        s.run(Action::Tool(Tool::ShowPinned)).unwrap();
                        cx.spawn(async move |this, cx| {
                            for page in 0..13 {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(120))
                                    .await;
                                if page < 6 {
                                    handle.update(cx,|_,window,cx|{
                                        let key=gpui::Keystroke::parse(&format!("ctrl-{}",page+1)).unwrap();
                                        window.dispatch_keystroke(key,cx);
                                    }).unwrap();
                                }
                                this.update(cx, |s, cx| {
                                    if page==0 {
                                        s.tools.record_output(temp.path().join("missing-export.zip"));
                                        s.act(Action::RevealOutput,cx);
                                        assert!(s.message.contains("moved or was removed"));
                                    }
                                    if page < 6 {
                                        assert_eq!(s.tools.page,page,"Ctrl+{}",page+1);
                                    } else if page < 8 {
                                        s.run(Action::Tool(Tool::Page(4))).unwrap();
                                        s.run(Action::Tool(Tool::ProjectSection(page-5))).unwrap();
                                    } else if page < 11 {
                                        s.run(Action::Tool(Tool::OutfitSection(page-7))).unwrap();
                                    } else {
                                        s.run(Action::Tool(Tool::TattooPanel)).unwrap();
                                        if page == 11 {
                                            s.run(Action::Tool(Tool::TattooGrid)).unwrap();
                                            s.run(Action::Tool(Tool::TattooAdjust(4, 15.)))
                                                .unwrap();
                                        }
                                    }
                                    cx.notify();
                                })
                                .unwrap();
                            }
                            // Run a real GPUI polling cycle on a linked garment texture.
                            let linked=temp.path().join("watch source.png");
                            let mut image=this.update(cx,|s,cx|{
                                s.p=reloaded;
                                s.index=0;
                                s.texture=0;
                                s.tools=Default::default();
                                s.load();
                                s.run(Action::Tool(Tool::Start)).unwrap();
                                let ed=s.tools.editor.as_mut().unwrap();
                                ed.export_linked_png(&linked).unwrap();
                                let image=ed.image();
                                s.act(Action::Tool(Tool::WatchLinks),cx);
                                assert!(s.tools.link_watch.is_some());
                                image
                            }).unwrap();
                            this.update(cx,|s,cx|s.act(Action::Tool(Tool::Color),cx)).unwrap();
                            handle.update(cx,|_,window,cx|{
                                for key in ["3","f","a","1","b","9","enter"]{
                                    window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(),cx);
                                }
                            }).unwrap();
                            this.update(cx,|s,cx|{
                                assert_eq!(s.tools.brush_color(),[63,161,185,255]);
                                s.run(Action::Reset).unwrap();
                                let view=s.view.as_ref().unwrap();
                                let camera=s.viewport_camera();
                                let (point,expected)=(0..9).flat_map(|y|(0..9).map(move |x|[(x as f32+1.)/10.,(y as f32+1.)/10.]))
                                    .find_map(|point|view.pick_texture_color(camera,[800,800],point,s.tools.entry,false).map(|color|(point,color)))
                                    .expect("no visible texture");
                                *s.tools.bounds.lock().unwrap()=gpui::Bounds::new(gpui::point(gpui::px(0.),gpui::px(0.)),gpui::size(gpui::px(800.),gpui::px(800.)));
                                let layers=s.tools.editor.as_ref().unwrap().layers().len();
                                s.act(Action::Tool(Tool::PickColor),cx);
                                s.paint(gpui::point(gpui::px(point[0]*800.),gpui::px(point[1]*800.)),false,cx);
                                assert!(!s.tools.sampling);
                                assert_eq!(s.tools.brush_color()[..3],expected[..3]);
                                assert_eq!(layers,s.tools.editor.as_ref().unwrap().layers().len());
                                eprintln!("GPUI hex keyboard entry and real garment eyedropper passed");
                            }).unwrap();
                            let before=image[(0,0)];
                            image[(0,0)].0[0]^=255;
                            image.save(&linked).unwrap();
                            let mut observed=false;
                            for _ in 0..80 {
                                cx.background_executor().timer(std::time::Duration::from_millis(125)).await;
                                if this.update(cx,|s,_|s.message.starts_with("Reloaded 1 linked")).unwrap(){
                                    observed=true;
                                    break;
                                }
                            }
                            this.update(cx, |s, cx| {
                                assert!(observed,"Auto reload failed: {}",s.message);
                                assert_eq!(s.tools.editor.as_ref().unwrap().image(),image);
                                s.act(Action::Tool(Tool::UndoPaint),cx);
                                assert!(s.tools.link_watch.is_none());
                                assert_eq!(s.tools.editor.as_ref().unwrap().image()[(0,0)],before);
                                s.run(Action::Tool(Tool::Cancel)).unwrap();
                                passed.store(true, std::sync::atomic::Ordering::SeqCst);
                                cx.quit();
                            })
                            .unwrap();
                        })
                        .detach();
                        s
                    })
                },
            )
            .unwrap();
        });
        assert!(complete.load(std::sync::atomic::Ordering::SeqCst));
    }
}

#[cfg(test)]
mod outfit_test {
    use crate::{pack, preview::Preview};
    use std::path::{Path, PathBuf};
    #[test]
    #[ignore = "Set VCLOTH_OUTFITS to a stream folder containing [male] and [female] subfolders"]
    fn freemode_outfits() -> anyhow::Result<()> {
        let root = PathBuf::from(std::env::var("VCLOTH_OUTFITS")?);
        let out = tempfile::tempdir()?;
        for gender in ["male", "female"] {
            let mut look: Option<Preview> = None;
            for slot in ["jbib", "uppr", "lowr", "feet", "hair", "p_head"] {
                let (items, _) =
                    pack::scan_paths(&[root.join(format!("[{gender}]")).join(slot)], gender)?;
                let item = items
                    .iter()
                    .find(|i| i.gender == gender && i.slot == slot && !i.textures.is_empty())
                    .unwrap();
                let piece =
                    Preview::load(Path::new(&item.model), Some(Path::new(&item.textures[0])))?;
                if slot == "jbib" {
                    assert!(item.textures.len() > 1);
                    let other =
                        Preview::load(Path::new(&item.model), Some(Path::new(&item.textures[1])))?;
                    assert!(
                        other.render(0., 0., 1., 256, 256) != piece.render(0., 0., 1., 256, 256)
                    );
                }
                if let Some(v) = look.as_mut() {
                    v.append(piece)?;
                } else {
                    look = Some(piece)
                }
            }
            let mut look = look.unwrap();
            let png = out.path().join(format!("{gender}.png"));
            look.save_png(&png, 0.35, 0.1, 1.2, 512)?;
            let frame = image::open(png)?.into_rgba8();
            assert_eq!(frame.as_raw(), &look.render(0.35, 0.1, 1.2, 512, 512));
            look.wireframe = true;
            assert!(frame.as_raw() != &look.render(0.35, 0.1, 1.2, 512, 512));
        }
        Ok(())
    }
}

#[cfg(test)]
mod dictionary_workflow {
    use crate::{preview::Preview, texture::TextureEditor};
    #[test]
    #[ignore = "Requires VCLOTH_TEXTURE_SAMPLE with multiple Legacy texture entries"]
    fn real_dictionary_edit() -> anyhow::Result<()> {
        let source = std::path::PathBuf::from(std::env::var("VCLOTH_TEXTURE_SAMPLE")?);
        let original = std::fs::read(&source)?;
        let entries = TextureEditor::entries(&source)?;
        assert!(entries.len() >= 2);
        let baseline = TextureEditor::open_entry(&source, 0)?.image();
        let mut editor = TextureEditor::open_entry(&source, 1)?;
        let before = editor.image();
        let dest = tempfile::tempdir()?;
        let file = dest.path().join("modified.ytd");
        editor.paint([0.4, 0.4], 24, [255, 0, 255, 255]);
        editor.save(&file)?;
        assert_eq!(entries, TextureEditor::entries(&file)?);
        assert_eq!(baseline, TextureEditor::open_entry(&file, 0)?.image());
        assert!(before != TextureEditor::open_entry(&file, 1)?.image());
        assert!(
            Preview::load_at(&source, None, None, 1)?.render(0., 0., 1., 512, 512)
                != Preview::load_at(&file, None, None, 1)?.render(0., 0., 1., 512, 512)
        );
        assert_eq!(std::fs::read(&source)?, original);
        Ok(())
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
#[ignore = "requires VCLOTH_DCT_PROJECT and VCLOTH_DCT_ASSETS"]
fn real_durty_assets() -> anyhow::Result<()> {
    use std::{fs, path::Path, time::Instant};
    let source = std::env::var("VCLOTH_DCT_PROJECT")?;
    let assets = std::env::var("VCLOTH_DCT_ASSETS")?;
    let timer = Instant::now();
    let scratch = tempfile::tempdir()?;
    let (project, fallbacks, _) =
        dct::read(Path::new(&source), Path::new(&assets), scratch.path(), true)?;
    assert_eq!(fallbacks, 0);
    let models = project.items.len();
    let textures: usize = project.items.iter().map(|i| i.textures.len()).sum();
    eprintln!(
        "Read {models} garments and {textures} textures by asset ID in {:?}",
        timer.elapsed()
    );
    let staging = tempfile::tempdir()?;
    let originals = project.items.clone();
    let timer = Instant::now();
    let manifest = project::save_import(project, &staging.path().join("managed"))?;
    eprintln!("Managed copy in {:?}", timer.elapsed());
    let timer = Instant::now();
    let saved = project::open(&manifest)?;
    eprintln!("Reopen in {:?}", timer.elapsed());
    assert_eq!(saved.items.len(), models);
    let mut bytes = 0u64;
    let mut alternate_count = 0;
    for (before, after) in originals.iter().zip(saved.items.iter()) {
        assert_eq!(
            (&before.gender, &before.slot, before.index, &before.labels),
            (&after.gender, &after.slot, after.index, &after.labels)
        );
        assert_eq!(before.textures.len(), after.textures.len());
        assert_eq!(before.alternates.len(), after.alternates.len());
        alternate_count += before.alternates.len();
        for (src, dst) in std::iter::once((&before.model, &after.model))
            .chain(before.textures.iter().zip(&after.textures))
            .chain(before.alternates.iter().zip(&after.alternates))
        {
            assert!(Path::new(dst).starts_with(staging.path()));
            let data = fs::read(src)?;
            bytes += data.len() as u64;
            anyhow::ensure!(data == fs::read(dst)?, "Changed asset {src}");
        }
    }
    eprintln!("Verified {bytes} bytes including {alternate_count} alternate models");
    for index in [0, models / 2, models - 1] {
        let item = &saved.items[index];
        let preview =
            preview::Preview::load(Path::new(&item.model), item.textures.first().map(Path::new))?;
        let pixels = preview.render(0., 0., 1., 256, 256);
        let (rgba, remainder) = pixels.as_chunks::<4>();
        assert!(remainder.is_empty() && rgba.len() == 256 * 256);
        assert!(rgba.iter().any(|p| p != &rgba[0]));
        eprintln!("Rendered item {index}");
    }
    let timer = Instant::now();
    let built = pack::export(staging.path(), "wardrobe", true, &saved.items)?;
    eprintln!("FiveM build in {:?}", timer.elapsed());
    assert!(built.join("fxmanifest.lua").is_file());
    let imported = pack::scan(&built, "male")?;
    assert_eq!(imported.len(), models);
    assert_eq!(
        imported.iter().map(|i| i.alternates.len()).sum::<usize>(),
        alternate_count
    );
    assert_eq!(
        imported.iter().map(|i| i.textures.len()).sum::<usize>(),
        textures
    );
    eprintln!("Reimported {models} garments and {textures} textures");
    Ok(())
}
