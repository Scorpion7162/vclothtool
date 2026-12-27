use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use util::ResultExt;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::QueryPerformanceFrequency,
};

static QPC_TICKS_PER_SECOND: LazyLock<u64> = LazyLock::new(|| {
    let mut frequency = 0;
    // On systems that run Windows XP or later, the function will always succeed and
    // will thus never return zero.
    unsafe { QueryPerformanceFrequency(&mut frequency).unwrap() };
    frequency as u64
});

const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

pub(crate) struct VSyncProvider {
    interval: Duration,
    f: Box<dyn Fn() -> bool>,
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let interval = get_dwm_interval()
            .context("Failed to get DWM interval")
            .log_err()
            .unwrap_or(DEFAULT_VSYNC_INTERVAL);
        // DwmFlush waits for queued presents and can skip the next redraw on
        // fast displays. Wait for the compositor tick independently when available.
        type WaitClock =
            unsafe extern "system" fn(u32, *const windows::Win32::Foundation::HANDLE, u32) -> u32;
        // dcomp.dll is already linked for DCompositionCreateDevice. Resolve this
        // newer entry point at runtime so the binary still loads on Windows 10.
        let clock = unsafe {
            use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
            let module = GetModuleHandleW(windows::core::w!("dcomp.dll")).ok();
            module
                .and_then(|dll| {
                    GetProcAddress(dll, windows::core::s!("DCompositionWaitForCompositorClock"))
                })
                .map(|address| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, WaitClock>(address)
                })
        };
        let f = Box::new(move || unsafe {
            match clock {
                Some(wait) => wait(0, std::ptr::null(), 100) == 0,
                None => DwmFlush().is_ok(),
            }
        });
        Self { interval, f }
    }

    pub(crate) fn wait_for_vsync(&self) {
        let vsync_start = Instant::now();
        let wait_succeeded = (self.f)();
        let elapsed = vsync_start.elapsed();
        // DwmFlush and DCompositionWaitForCompositorClock returns very early
        // instead of waiting until vblank when the monitor goes to sleep or is
        // unplugged (nothing to present due to desktop occlusion). We use 1ms as
        // a threshold for the duration of the wait functions and fallback to
        // Sleep() if it returns before that. This could happen during normal
        // operation for the first call after the vsync thread becomes non-idle,
        // but it shouldn't happen often.
        if !wait_succeeded || elapsed < VSYNC_INTERVAL_THRESHOLD {
            log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
            std::thread::sleep(self.interval);
        }
    }
}

fn get_dwm_interval() -> Result<Duration> {
    let mut timing_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing_info) }?;
    // DWM sometimes returns a refresh rate (e.g. 60) in the QPC period field.
    Ok(
        retrieve_duration(timing_info.qpcRefreshPeriod, *QPC_TICKS_PER_SECOND)
            .or_else(|| {
                retrieve_duration(
                    timing_info.rateRefresh.uiDenominator as u64,
                    timing_info.rateRefresh.uiNumerator as u64,
                )
            })
            .unwrap_or(DEFAULT_VSYNC_INTERVAL),
    )
}

#[inline]
fn retrieve_duration(counts: u64, ticks_per_second: u64) -> Option<Duration> {
    // Scale before division so fractional rates such as 60000/1001 Hz survive.
    let nanos = (u128::from(counts) * 1_000_000_000).checked_div(u128::from(ticks_per_second))?;
    let interval = Duration::from_nanos(nanos.try_into().ok()?);
    (VSYNC_INTERVAL_THRESHOLD..=Duration::from_secs(1))
        .contains(&interval)
        .then_some(interval)
}
