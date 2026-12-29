use super::*;
use std::sync::{OnceLock, Weak};

type Count = Result<usize, String>;

pub(super) struct PoseCheck {
    scene: Weak<preview::Preview>,
    result: Arc<OnceLock<Count>>,
}

impl PoseCheck {
    fn matches(&self, view: &Arc<preview::Preview>) -> bool {
        self.scene.as_ptr() == Arc::as_ptr(view)
    }
}

impl Studio {
    pub(crate) fn update_auto_clipping(&mut self, cx: &mut Context<Self>) {
        let eligible = self.tools.auto_clipping
            && !self.tools.detect_clipping
            && self.tools.playing.is_none()
            && !self.tools.comparing
            && self.tools.comparison.is_none()
            && self.wardrobe.mode != wardrobe::Mode::Compare
            && self.current_scan().is_none()
            && !self.awaiting_selection_frame
            && self.pending_selection.is_none()
            && self.frame.is_some()
            && self.quick.is_none()
            && !self.busy;
        let Some(view) = self
            .view
            .as_ref()
            .filter(|v| eligible && self.frame_scene.as_ptr() == Arc::as_ptr(&v.0))
        else {
            self.tools.pose_check = None;
            return;
        };
        if self
            .tools
            .pose_check
            .as_ref()
            .is_some_and(|job| job.matches(&view.0))
        {
            return;
        }
        // Keep only weak references during fast selection and scrubbing. A replaced
        // pose cannot publish into a newer check, even when reusing a cached scene.
        let scene = Arc::downgrade(&view.0);
        let result = Arc::new(OnceLock::new());
        let ticket = Arc::downgrade(&result);
        self.tools.pose_check = Some(PoseCheck {
            scene: scene.clone(),
            result,
        });
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(300));
        let job = cx.background_spawn(async move {
            timer.await;
            let cancelled = || ticket.strong_count() == 0;
            if cancelled() {
                return false;
            }
            let Some(scene) = scene.upgrade() else {
                return false;
            };
            let count = scene
                .scan_phases(vec![scene.pose_phase], None, cancelled)
                .map(|tracks| tracks[0].frames[0].1)
                .map_err(|e| e.to_string());
            drop(scene);
            let Some(result) = ticket.upgrade() else {
                return false;
            };
            if let Ok(n) = &count
                && std::env::var_os("VCLOTH_PROFILE").is_some()
            {
                eprintln!("auto clipping faces={n}");
            }
            result.set(count).is_ok()
        });
        cx.spawn(async move |this, cx| {
            if job.await {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    pub(crate) fn auto_clipping_badge(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let job = self.tools.pose_check.as_ref()?;
        if !job.matches(&self.view.as_ref()?.0) {
            return None;
        }
        let (label, tone, hint) = match job.result.get()? {
            Err(reason) => (
                "Clipping unavailable".into(),
                ui::Tone::Neutral,
                reason.clone(),
            ),
            Ok(0) => (
                "No crossings".into(),
                ui::Tone::Success,
                "No crossing faces detected in this pose".into(),
            ),
            Ok(n) => (
                if *n == 1 {
                    "1 crossing face".into()
                } else {
                    format!("{n} crossing faces")
                },
                ui::Tone::Warning,
                "Highlight intersections in the current pose".into(),
            ),
        };
        let name = format!("{label}. {hint}");
        Some(
            ui::badge(label, tone)
                .id("auto-clipping")
                .accessible_name(name)
                .absolute()
                .top_2()
                .right_2()
                .tooltip(move |_, cx| cx.new(|_| ButtonHint(hint.clone().into())).into())
                .when(matches!(job.result.get(), Some(Ok(n)) if *n > 0), |d| {
                    d.cursor_pointer().on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.act(Action::Tool(Tool::DetectClipping), cx);
                    }))
                }),
        )
    }
}
