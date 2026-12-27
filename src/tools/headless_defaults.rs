use super::Tool;
use crate::{Action, headless_project::run_headless, pack, session_file};
use anyhow::{Context, Result, ensure};
use std::{env, fs, os::windows::process::CommandExt, path::PathBuf, process::Command};

#[test]
fn ped_defaults_actions() -> Result<()> {
    const CHILD_ROOT: &str = "VCLOTH_HEADLESS_DEFAULTS_TEST_ROOT";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Some(root) = env::var_os(CHILD_ROOT).map(PathBuf::from) else {
        let folder = tempfile::tempdir()?;
        let output = Command::new(env::current_exe()?)
            .args([
                "--exact",
                "tools::headless_defaults::ped_defaults_actions",
                "--nocapture",
            ])
            .env(CHILD_ROOT, folder.path())
            .env("LOCALAPPDATA", folder.path())
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        ensure!(
            output.status.success(),
            "Defaults test child failed ({}):\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        ensure!(folder.path().join("vClothTool/ped-defaults.json").is_file());
        return Ok(());
    };

    let settings = root.join("vClothTool").join("ped-defaults.json");
    ensure!(
        session_file()
            .context("Missing LOCALAPPDATA")?
            .with_file_name("ped-defaults.json")
            == settings
    );
    // Require a fresh preference directory before constructing the Studio.
    ensure!(!root.join("vClothTool").try_exists()?);
    let assets = tempfile::tempdir_in(&root)?;
    let models =
        ["hair_001_u.ydd", "hair_002_u.ydd", "jbib_004_u.ydd"].map(|name| assets.path().join(name));
    let textures = ["black.ytd", "brown.ytd"].map(|name| assets.path().join(name));
    for path in models.iter().chain(&textures) {
        fs::write(path, path.file_name().unwrap().as_encoded_bytes())?;
    }

    run_headless(async move |cx, editor| {
        crate::headless_project::dispatch(
            cx,
            &editor,
            Action::New,
            Some(root.join("sample.vcloth")),
        )
        .await?;
        cx.update(|cx| {
            editor.update(cx, |s, _| -> Result<()> {
                s.p.items = ["lowr", "jbib"]
                    .map(|slot| pack::Item {
                        slot: slot.into(),
                        gender: "female".into(),
                        textures: vec!["red".into(), "blue".into()],
                        ..Default::default()
                    })
                    .to_vec();
                s.index = 0;
                s.tools.add_bodies(models.to_vec())?;
                s.tools.body_textures.insert(0, textures.to_vec());
                s.tools.body_choices.insert(0, 1);
                Ok(())
            })
        })?;
        for index in [0, 2] {
            let message = act(cx, &editor, Tool::SaveBodyDefault(index)).await?;
            ensure!(message.starts_with("Saved"), "{message}");
        }
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&settings)?)?;
        ensure!(saved["female:hair"]["texture"] == serde_json::to_value(&textures[1])?);
        ensure!(saved["female:jbib"]["model"] == serde_json::to_value(&models[2])?);
        cx.update(|cx| {
            editor.update(cx, |s, _| {
                s.tools.hidden_bodies = [0].into();
                s.tools.body_choices.insert(0, 0);
                s.tools.selected.insert(1);
                s.tools.variations.insert(1, 1);
            })
        });
        let message = act(cx, &editor, Tool::RestoreBodyDefaults).await?;
        cx.update(|cx| {
            editor.update(cx, |s, _| -> Result<()> {
                ensure!(s.tools.hidden_bodies == [1, 2].into(), "{message}");
                ensure!(s.tools.body_choices.get(&0) == Some(&1), "{message}");
                ensure!(s.tools.selected.contains(&1));
                ensure!(s.tools.preview_variation(&s.p.items, 1) == 1);
                s.tools.hidden_bodies = [0, 2].into();
                s.tools.body_choices.insert(0, 0);
                Ok(())
            })
        })?;
        fs::remove_file(&textures[1])?;
        let message = act(cx, &editor, Tool::RestoreBodyDefaults).await?;
        ensure!(message.contains("1 missing · Hair texture"), "{message}");
        let message = act(cx, &editor, Tool::ClearSlotDefault(0)).await?;
        ensure!(message.starts_with("Cleared"), "{message}");
        let remaining: serde_json::Value = serde_json::from_slice(&fs::read(&settings)?)?;
        ensure!(remaining.get("female:hair").is_none());
        ensure!(remaining["female:jbib"] == saved["female:jbib"]);
        let message = act(cx, &editor, Tool::RestoreBodyDefaults).await?;
        ensure!(message.contains("0 missing"), "{message}");
        cx.update(|cx| {
            let s = editor.read(cx);
            ensure!(s.tools.hidden_bodies == [0, 2].into());
            ensure!(s.tools.body_choices.get(&0) == Some(&0));
            ensure!(s.tools.selected.contains(&1));
            ensure!(s.tools.preview_variation(&s.p.items, 1) == 1);
            Ok(())
        })
    })
}
async fn act(
    cx: &mut gpui::AsyncApp,
    editor: &gpui::Entity<crate::Studio>,
    tool: Tool,
) -> Result<String> {
    use std::time::{Duration, Instant};
    cx.update(|cx| editor.update(cx, |s, cx| s.act(Action::Tool(tool), cx)));
    let deadline = Instant::now() + Duration::from_secs(6);
    while cx.update(|cx| editor.read(cx).busy) {
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
        ensure!(Instant::now() < deadline, "Defaults worker timed out");
    }
    Ok(cx.update(|cx| editor.read(cx).message.clone()))
}
