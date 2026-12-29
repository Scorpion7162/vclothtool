use crate::{FrameStatus, Studio};
use anyhow::{Context, Result, ensure};
use gpui::AppContext;
use serde_json::{Value, json};
use std::path::Path;

pub(crate) fn report(project: Option<Value>, viewport: Option<Value>) -> Value {
    json!({
        "format_version": 1, "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS, "architecture": std::env::consts::ARCH,
        "project": project, "viewport": viewport,
    })
}

impl Studio {
    // Only include known counters and enum values. Status and error text can contain paths.
    pub(crate) fn diagnostics(&self) -> Value {
        let r = &self.renderer;
        let t = &self.tools;
        let ready = self.frame.is_some() && !self.awaiting_selection_frame && !t.comparing;
        let render_ms = r
            .status
            .rsplit(" · ")
            .find_map(|part| part.strip_suffix(" ms")?.parse::<f64>().ok())
            .filter(|ms| ms.is_finite() && *ms >= 0.);
        let project = self.path.as_ref().map(|_| {
            json!({
                "garments": self.p.items.len(),
                "texture_slots": self.p.items.iter().map(|i| i.textures.len()).sum::<usize>(),
                "unsaved": self.dirty,
                "pending_draft": self.pending_draft,
                "undo": self.undo.len(),
                "redo": self.redo.len(),
                "history_warnings": self.history_warnings.len(),
                "checking": t.check_job.is_some(),
                "last_check": t.check_counts().map(|(blockers,warnings)| json!({
                    "blockers": blockers, "warnings": warnings, "stale": t.stale_check,
                    "elapsed_ms": t.check_time.as_millis(),
                })),
            })
        });
        report(
            project,
            Some(json!({
                "backend": ready.then(|| FrameStatus::backend(r).0),
                "render_ms": render_ms.filter(|_| ready),
                "loading": self.awaiting_selection_frame, "comparing": t.comparing,
                "last_motion_draws_per_second": self.frame_rate.last,
                "render_size": self.panel_render_size,
                "samples": r.samples, "quality": r.quality, "auto_budget": r.auto_budget,
                "budget_mib": r.budget_mib, "acceleration_requested": r.accelerated,
                "cpu_only": r.cpu_only, "renderer_failure": r.failure.is_some(),
                "lod": t.lod, "failed_pins": t.failed_pins.len(),
                "playing": t.playing.is_some(),
                "scene": self.view.as_ref().map(|v| json!({
                    "sections": v.section_count(), "material_maps": v.material_maps_enabled,
                    "missing_maps": v.missing_maps().len(), "animation": v.animation.is_some(),
                    "map_counts_diffuse_normal_specular": v.material_map_counts(),
                })),
            })),
        )
    }

    pub(super) fn export_diagnostics(&self, cx: &mut gpui::Context<Self>) {
        let report = self.diagnostics();
        let task = cx.background_spawn(async move {
            // Windows shell dialogs need their own STA thread, independent of GPUI workers.
            rfd::AsyncFileDialog::new()
                .set_title("Export diagnostics")
                .add_filter("JSON", &["json"])
                .set_file_name("vClothTool-diagnostics.json")
                .save_file()
                .await
                .map(|file| write_report(file.path(), &report))
        });
        cx.spawn(async move |this, cx| {
            if let Some(result) = task.await {
                let _ = this.update(cx, |s, cx| {
                    s.message = match result {
                        Ok(()) => "Saved local diagnostics without project names or paths.".into(),
                        Err(e) => format!("Could not save diagnostics. {e:#}"),
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

pub(crate) fn write_report(output: &Path, report: &Value) -> Result<()> {
    ensure!(
        output
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json")),
        "Use a .json filename."
    );
    let mut temp = tempfile::NamedTempFile::new_in(output.parent().context("Choose a folder.")?)?;
    {
        use std::io::{BufWriter, Write};
        let mut writer = BufWriter::new(&mut temp);
        serde_json::to_writer_pretty(&mut writer, report)?;
        writer.flush()?;
    }
    temp.as_file().sync_all()?;
    temp.persist_noclobber(output)
        .map_err(|e| e.error)
        .context("Choose a new filename.")?;
    Ok(())
}

#[cfg(all(test, feature = "ui-tests", debug_assertions))]
#[gpui::test]
fn diagnostics_exclude_private_context(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut s = Studio::blank(cx.focus_handle());
        assert!(s.diagnostics()["project"].is_null());
        s.path = Some("private.vcloth".into());
        s.p.items.push(crate::pack::Item {
            model: "private.ydd".into(),
            textures: vec!["private.ytd".into()],
            ..Default::default()
        });
        s.diagnostic = "private".into();
        s.renderer.failure = Some(("private".into(), std::time::Instant::now()));
        s.renderer.status = "GPU · private · 1.23 ms".into();
        let value = s.diagnostics();
        assert_eq!(value["project"]["texture_slots"], 1);
        assert!(value["viewport"]["render_ms"].is_null());
        assert!(!value.to_string().contains("private"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.json");
        write_report(&path, &value).unwrap();
        assert!(write_report(&path, &Value::Null).is_err());
        assert!(write_report(&path.with_extension("ydd"), &value).is_err());
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap(),
            value
        );
    });
}
