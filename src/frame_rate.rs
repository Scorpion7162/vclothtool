//! Per-tab viewport draws. Read only during ordinary UI updates, never request a repaint.
use gpui::{ImageDrawCounter, SharedString};
use std::{sync::Arc, time::{Duration, Instant}};

#[derive(Default)]
pub(super) struct Meter {
    pub(super) draws: Arc<ImageDrawCounter>,
    start: Option<(Instant, usize)>,
    live: Option<u32>,
    pub(super) last: Option<u32>,
}

impl Meter {
    pub(super) fn sample(&mut self, active: bool, now: Instant) {
        self.observe(active, now, self.draws.count());
    }

    fn observe(&mut self, active: bool, now: Instant, count: usize) {
        if !active {
            self.start = None;
            self.live = None;
            return;
        }
        let (start, first) = *self.start.get_or_insert((now, count));
        let elapsed = now.saturating_duration_since(start);
        if elapsed < Duration::from_millis(750) {
            return;
        }
        self.start = Some((now, count));
        let draws = count.wrapping_sub(first);
        // A held mouse button, a hidden tab or a suspended window is not a benchmark.
        if draws < 2 || elapsed > Duration::from_secs(2) {
            self.live = None;
            return;
        }
        let fps = (draws as f64 / elapsed.as_secs_f64()).round() as u32;
        self.live = Some(fps);
        self.last = self.live;
        if std::env::var_os("VCLOTH_PROFILE").is_some() {
            eprintln!("viewport rate draws={draws} elapsed_us={} fps={fps}", elapsed.as_micros());
        }
    }

    pub(super) fn label(&self, status: &str) -> String {
        match self.live {
            Some(fps) => format!("{fps} fps  {status}"),
            None => status.to_owned(),
        }
    }

    pub(super) fn detail(&self, status: &SharedString) -> SharedString {
        match self.last {
            Some(fps) => format!("{status}\nLast motion sample · {fps} fps · Distinct viewport draws per second").into(),
            None => status.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_distinct_draws_over_elapsed_time_and_resets_after_pause() {
        let mut meter = Meter::default();
        let t = Instant::now();
        meter.observe(true, t, 50);
        meter.observe(true, t + Duration::from_millis(800), 146);
        assert_eq!(meter.label("GPU  3 ms"), "120 fps  GPU  3 ms");
        meter.observe(false, t + Duration::from_secs(1), 146);
        assert_eq!(meter.label("GPU  30 ms"), "GPU  30 ms");
        assert!(meter.detail(&"GPU".into()).contains("120 fps"));
        meter.observe(true, t + Duration::from_secs(10), 150);
        meter.observe(true, t + Duration::from_secs(11), 150);
        assert_eq!(meter.live, None);
        meter.observe(true, t + Duration::from_secs(12), 294);
        assert_eq!(meter.live, Some(144));
        meter.observe(true, t + Duration::from_secs(20), 310);
        assert_eq!(meter.live, None);
    }
}
