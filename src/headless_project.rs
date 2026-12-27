use super::{Action, SetupChoice, Studio, project};
use anyhow::{Result, ensure};
use gpui::{AppContext, Application, AsyncApp, Entity};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(crate) async fn dispatch(
    cx: &mut AsyncApp,
    editor: &Entity<Studio>,
    action: Action,
    answer: Option<PathBuf>,
) -> Result<()> {
    let busy = cx.update(|cx| {
        editor.update(cx, |s, cx| {
            s.new_project_picker = Some(answer);
            s.act(action, cx);
            s.busy
        })
    });
    ensure!(busy, "New Project did not dispatch to the worker");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
        if !cx.update(|cx| editor.read(cx).busy) {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "New Project worker did not return"
        );
    }
    cx.update(|cx| {
        let s = editor.read(cx);
        ensure!(
            s.new_project_picker.is_none(),
            "Picker response not consumed"
        );
        ensure!(!s.message.contains("Dialog failed"), "{}", s.message);
        Ok(())
    })
}

async fn workflow(cx: &mut AsyncApp, editor: Entity<Studio>) -> Result<()> {
    let folder = tempfile::tempdir()?;
    let first = folder.path().join("first.vcloth");
    let second = folder.path().join("second.vcloth");
    dispatch(cx, &editor, Action::New, None).await?;
    ensure!(cx.update(|cx| editor.read(cx).path.is_none()));
    dispatch(cx, &editor, Action::New, Some(first.clone())).await?;
    cx.update(|cx| {
        editor.update(cx, |s, _| -> Result<()> {
            ensure!(s.path.as_ref() == Some(&first), "{}", s.message);
            ensure!(s.p.items.is_empty() && !s.dirty && s.tabs.is_empty());
            ensure!(project::stamp_matches(&first, &s.stamp)?);
            s.p.details.author = "Unsaved".into();
            s.dirty = true;
            Ok(())
        })
    })?;
    dispatch(cx, &editor, Action::New, Some(first.clone())).await?;
    cx.update(|cx| -> Result<()> {
        let s = editor.read(cx);
        ensure!(
            s.dirty && s.tabs.is_empty() && s.message.contains("already open"),
            "{}",
            s.message
        );
        Ok(())
    })?;
    dispatch(cx, &editor, Action::NewFromSettings, Some(second.clone())).await?;
    cx.update(|cx| -> Result<()> {
        let s = editor.read(cx);
        ensure!(
            s.path.as_ref() == Some(&second) && !s.dirty,
            "{}",
            s.message
        );
        ensure!(s.tabs.len() == 1 && s.tabs[0].dirty && s.tabs[0].path.as_ref() == Some(&first));
        ensure!(s.tabs[0].p.details.author == "Unsaved");
        Ok(())
    })?;
    ensure!(project::open(&second)?.details.author == "Unsaved");
    ensure!(project::open(&first)?.details.author != "Unsaved");

    // Exercise the same guided choices as the start screen, without opening a dialog.
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            s.p.category_folders = true;
            s.p.collection_name = "headless".into();
            for choice in [
                SetupChoice::Stable,
                SetupChoice::Replacement,
                SetupChoice::Addon,
            ] {
                s.act(Action::Setup(choice), cx);
                ensure!(choice.selected(&s.p), "{}", s.message);
                ensure!(s.dirty && s.p.category_folders && s.p.collection_name == "headless");
            }
            s.act(Action::Setup(SetupChoice::Stable), cx);
            ensure!(SetupChoice::Stable.selected(&s.p));
            s.act(Action::Save, cx);
            ensure!(s.busy, "Save did not dispatch to the worker");
            Ok(())
        })
    })?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while cx.update(|cx| editor.read(cx).busy) {
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
        ensure!(Instant::now() < deadline, "Save worker did not return");
    }
    cx.update(|cx| -> Result<()> {
        let s = editor.read(cx);
        ensure!(!s.dirty && s.message == "Project saved.", "{}", s.message);
        Ok(())
    })?;
    let reopened = project::open(&second)?;
    ensure!(SetupChoice::Stable.selected(&reopened));
    ensure!(reopened.category_folders && reopened.collection_name == "headless");
    Ok(())
}

#[test]
#[cfg_attr(not(windows), ignore = "Windows GPUI message dispatcher")]
fn new_project_worker_round_trip() -> Result<()> {
    run_headless(workflow)
}

#[cfg(all(feature = "ui-tests", debug_assertions))]
#[gpui::test]
fn artwork_setup_keyboard(cx: &mut gpui::TestAppContext) {
    let (editor, view) = cx.add_window_view(|window, cx| {
        let mut studio = Studio::blank(cx.focus_handle());
        studio.focus.focus(window, cx);
        studio.path = Some("art.vcloth".into());
        for i in 0..2 {
            studio.p.makeup.insert(
                format!("mp_fm_faov_eyebrowm_{i:03}.ytd"),
                "sample.ytd".into(),
            );
        }
        studio
    });
    view.run_until_parked();
    view.simulate_keystrokes("shift-tab");
    editor.update(view, |s, _| assert_eq!(s.start_focus, Some(16)));
    view.simulate_keystrokes("tab tab tab tab tab tab tab enter");
    editor.update(view, |s, _| {
        assert_eq!(s.tools.makeup_index, 1);
        let actions = s.start_actions();
        assert!(matches!(
            actions[7],
            super::Action::Tool(super::tools::Tool::ReplaceMakeup(1))
        ));
        assert!(matches!(actions[10], super::Action::Build));
    });
}

#[cfg(all(feature = "ui-tests", debug_assertions))]
#[gpui::test]
fn new_project_buttons(cx: &mut gpui::TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let first = folder.path().join("first.vcloth");
    let second = folder.path().join("second.vcloth");
    let (editor, view) = cx.add_window_view(|window, cx| {
        let studio = Studio::blank(cx.focus_handle());
        studio.focus.focus(window, cx);
        studio
    });
    let welcome = super::start::START[0].0;
    // The project toolbar exposes New at widths of 1280 px and above.
    view.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(900.)));
    for (label, answer, expected) in [
        (welcome, None, None),
        (welcome, Some(first.clone()), Some(&first)),
        ("New", None, Some(&first)),
        ("New", Some(second.clone()), Some(&second)),
    ] {
        editor.update(view, |s, _| {
            if s.path.as_ref() == Some(&first) && answer.is_none() {
                s.p.details.author = "Draft".into();
                s.dirty = true;
            }
            s.new_project_picker = Some(answer);
        });
        view.run_until_parked();
        let bounds = view.debug_bounds(label).expect(label);
        view.simulate_click(bounds.center(), gpui::Modifiers::default());
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert!(
                !s.busy && s.new_project_picker.is_none(),
                "{label}: {}",
                s.message
            );
            assert_eq!(s.path.as_ref(), expected, "{}", s.message);
            if label == "New" && expected == Some(&first) {
                assert!(s.dirty);
                assert_eq!(s.p.details.author, "Draft");
            }
            if let Some(path) = expected {
                assert!(project::stamp_matches(path, &s.stamp).unwrap());
            }
        });
    }
    let third = folder.path().join("third.vcloth");
    editor.update(view, |s, _| {
        s.new_project_picker = Some(Some(third.clone()))
    });
    for (key, path) in [
        ("ctrl-n", &third),
        ("ctrl-tab", &first),
        ("ctrl-shift-tab", &third),
        ("ctrl-shift-tab", &second),
        ("ctrl-shift-tab", &first),
    ] {
        view.simulate_keystrokes(key);
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert_eq!(s.path.as_ref(), Some(path), "{key}: {}", s.message);
            assert_eq!(s.dirty, path == &first);
            if s.dirty {
                assert_eq!(s.p.details.author, "Draft");
            }
        });
    }
    assert_ne!(project::open(&first).unwrap().details.author, "Draft");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(project::open(&first).unwrap().details.author, "Draft");
}

#[cfg(all(feature = "ui-tests", debug_assertions))]
#[gpui::test]
fn saved_build_tag_button(cx: &mut gpui::TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("tags.vcloth");
    project::save(
        &path,
        &project::Project {
            addon: true,
            catalog_tags: vec!["Draft".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let (editor, view) = cx.add_window_view(|window, cx| {
        let studio = Studio::blank(cx.focus_handle());
        studio.focus.focus(window, cx);
        studio
    });
    editor.update(view, |s, cx| {
        s.set_project(path.clone(), false).unwrap();
        s.act(Action::Tool(super::tools::Tool::TagCatalog), cx);
    });
    view.run_until_parked();
    let button = view.debug_bounds("Skip build").unwrap();
    view.simulate_click(button.center(), gpui::Modifiers::default());
    view.run_until_parked();
    editor.update(view, |s, _| assert!(s.p.removes_tag_from_build("draft")));
    let button = view.debug_bounds("Keep slot").unwrap();
    view.simulate_click(button.center(), gpui::Modifiers::default());
    view.run_until_parked();
    editor.update(view, |s, _| assert!(s.p.keeps_tag_as_empty_slot("draft")));
    let button = view.debug_bounds("Metadata").unwrap();
    view.simulate_click(button.center(), gpui::Modifiers::default());
    view.run_until_parked();
    for rule in project::MetadataRule::ALL {
        let label = rule.label();
        let button = view.debug_bounds(label).expect(label);
        view.simulate_click(button.center(), gpui::Modifiers::default());
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert!(s.p.omits_metadata_for_tag(rule, "draft"))
        });
    }
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    let saved = project::open(&path).unwrap();
    assert!(saved.removes_tag_from_build("draft"));
    assert!(saved.keeps_tag_as_empty_slot("draft"));
    for rule in project::MetadataRule::ALL {
        assert!(saved.omits_metadata_for_tag(rule, "draft"));
    }
}

pub(crate) fn run_headless(
    workflow: impl AsyncFnOnce(&mut AsyncApp, Entity<Studio>) -> Result<()> + Send + 'static,
) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("gpui".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            Application::headless().run(move |cx| {
                let editor = cx.new(|cx| Studio::blank(cx.focus_handle()));
                cx.spawn(async move |cx| {
                    let result = workflow(cx, editor).await;
                    let _ = tx.send(result);
                    cx.update(|app| app.quit());
                })
                .detach();
            });
        })?;
    let result = rx.recv_timeout(Duration::from_secs(50))?;
    thread
        .join()
        .map_err(|_| anyhow::anyhow!("GPUI thread panicked"))?;
    result
}

#[cfg(windows)]
#[test]
#[ignore = "Requires VCLOTH_SAMPLE, VCLOTH_WORKER_EXE and a hardware D3D11 adapter"]
fn gpu_selection_after_orbit() -> Result<()> {
    run_headless(selection_bursts)
}

#[cfg(windows)]
async fn selection_bursts(cx: &mut AsyncApp, editor: Entity<Studio>) -> Result<()> {
    use anyhow::Context as _;
    let root = PathBuf::from(std::env::var("VCLOTH_SAMPLE")?);
    let files = std::fs::read_dir(&root)?
        .map(|e| e.map(|f| f.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    let asset = |suffix: &str| -> Result<String> {
        files
            .iter()
            .find(|p| p.to_string_lossy().ends_with(suffix))
            .map(|p| p.to_string_lossy().into_owned())
            .with_context(|| format!("Missing {suffix}"))
    };
    let dir = tempfile::tempdir()?;
    dispatch(
        cx,
        &editor,
        Action::New,
        Some(dir.path().join("switch.vcloth")),
    )
    .await?;
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            ensure!(s.path.is_some(), "{}", s.message);
            s.renderer.accelerated = true;
            s.panel_render_size = [480, 320];
            s.floor = false;
            for index in [0, 40] {
                let textures = if index == 0 {
                    vec![
                        asset("jbib_diff_000_a_uni.ytd")?,
                        asset("jbib_diff_000_b_uni.ytd")?,
                    ]
                } else {
                    vec![]
                };
                s.p.items.push(super::pack::Item {
                    model: asset(&format!("jbib_{index:03}_u.ydd"))?,
                    textures,
                    gender: "female".into(),
                    slot: "jbib".into(),
                    suffix: "u".into(),
                    index,
                    ..Default::default()
                });
            }
            s.act(Action::Select(0), cx);
            Ok(())
        })
    })?;

    async fn frame(
        cx: &mut AsyncApp,
        editor: &Entity<Studio>,
        expected: (usize, usize),
    ) -> Result<Vec<u8>> {
        let start = Instant::now();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(2))
                .await;
            let result = cx.update(|cx| -> Result<Option<Vec<u8>>> {
                let s = editor.read(cx);
                ensure!(
                    (s.index, s.texture) == expected,
                    "Unexpected row or texture after burst"
                );
                if s.awaiting_selection_frame
                    || s.pending_render.active()
                    || s.pending_selection.is_some()
                    || s.preview_dirty
                    || s.camera_dirty
                {
                    ensure!(
                        start.elapsed() < Duration::from_secs(10),
                        "Render stalled on {expected:?} {}",
                        s.diagnostic
                    );
                    return Ok(None);
                }
                ensure!(
                    s.frame_camera == s.viewport_camera(),
                    "Stale orbit camera on {expected:?}"
                );
                ensure!(
                    s.renderer.status.starts_with("GPU"),
                    "{} {}",
                    s.renderer.status,
                    s.diagnostic
                );
                let pixels = s
                    .frame
                    .as_ref()
                    .and_then(|f| f.as_bytes(0))
                    .context("No presented frame")?;
                ensure!(
                    pixels.len() == 480 * 320 * 4
                        && pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0)
                );
                Ok(Some(pixels.to_vec()))
            })?;
            if let Some(pixels) = result {
                return Ok(pixels);
            }
        }
    }
    let first = frame(cx, &editor, (0, 0)).await?;
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            let previous = s.frame.clone().context("Missing reference frame")?;
            s.act(Action::Select(1), cx);
            s.act(Action::Select(0), cx);
            let old_cache = s.tools.layer_cache.clone();
            s.act(Action::Refresh, cx);
            ensure!(!std::sync::Arc::ptr_eq(&old_cache, &s.tools.layer_cache));
            ensure!(s.pending_selection.is_some() && s.awaiting_selection_frame);
            ensure!(
                s.frame
                    .as_ref()
                    .is_some_and(|current| std::sync::Arc::ptr_eq(&previous, current))
            );
            Ok(())
        })
    })?;
    ensure!(
        frame(cx, &editor, (0, 0)).await? == first,
        "Refresh lost the selected garment"
    );
    let select =
        |cx: &mut AsyncApp, action| cx.update(|cx| editor.update(cx, |s, cx| s.act(action, cx)));
    select(cx, Action::Select(1));
    let second = frame(cx, &editor, (1, 0)).await?;
    ensure!(first != second, "Distinct models returned identical frames");
    select(cx, Action::Select(0));
    ensure!(frame(cx, &editor, (0, 0)).await? == first);
    for burst in 0..10 {
        cx.update(|cx| {
            editor.update(cx, |s, cx| {
                s.act(Action::Right, cx);
                if let Some(job) = s.submit_camera(cx) {
                    job.detach();
                }
                s.act(Action::Reset, cx);
                for _ in 0..7 {
                    s.act(Action::Next, cx);
                }
            })
        });
        let row = 1 - burst % 2;
        let actual = frame(cx, &editor, (row, 0)).await?;
        ensure!(
            &actual == if row == 0 { &first } else { &second },
            "Stale garment at burst {burst}"
        );
    }
    select(cx, Action::PickTexture(1));
    let alternate = frame(cx, &editor, (0, 1)).await?;
    ensure!(first != alternate, "Texture variation did not change");
    for burst in 0..6 {
        for _ in 0..7 {
            select(cx, Action::Texture);
        }
        let variation = burst % 2;
        let actual = frame(cx, &editor, (0, variation)).await?;
        ensure!(
            &actual == if variation == 0 { &first } else { &alternate },
            "Stale texture at burst {burst}"
        );
    }
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    ensure!(
        frame(cx, &editor, (0, 1)).await? == alternate,
        "Delayed stale frame"
    );
    let initial_yaw = cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<f32> {
            let yaw = s.camera[0];
            s.camera[0] += 0.35;
            s.preview_dirty = true;
            s.submit_camera(cx)
                .context("Missing reference render")?
                .detach();
            Ok(yaw)
        })
    })?;
    ensure!(
        frame(cx, &editor, (0, 1)).await? != alternate,
        "Orbit did not change pixels"
    );
    // Switch before the GPUI executor can acknowledge either the moving
    // frame or its quality timer. Neither callback belongs to the other tab.
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            let mut other = Studio::blank(s.focus.clone());
            other.path = Some(dir.path().join("other.vcloth"));
            s.tabs.push(other);
            s.camera[0] = initial_yaw;
            s.camera_dirty = true;
            let job = s.submit_camera(cx).context("Missing orbit render")?;
            ensure!(s.pending_render.active() && s.settle.active());
            s.switch_tab(1);
            job.detach();
            Ok(())
        })
    })?;
    let start = Instant::now();
    while cx.update(|cx| {
        let inactive = &editor.read(cx).tabs[0];
        inactive.pending_render.active() || inactive.settle.active()
    }) {
        ensure!(
            start.elapsed() < Duration::from_secs(10),
            "Inactive orbit stalled"
        );
        cx.background_executor()
            .timer(Duration::from_millis(2))
            .await;
    }
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            ensure!(s.frame.is_none(), "Late frame leaked to the other tab");
            s.switch_tab(0);
            let job = s.submit_camera(cx).context("Lost inactive orbit redraw")?;
            ensure!(!s.settle.active(), "Return requested another moving frame");
            job.detach();
            Ok(())
        })
    })?;
    ensure!(
        frame(cx, &editor, (0, 1)).await? == alternate,
        "Returning tab did not recover the reference view"
    );
    // The outfit job already captured its geometry when the user toggles
    // wireframe. Apply the latest display choice before presenting it.
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            s.edit();
            s.p.items[0].keep_preview = Some(1);
            s.act(Action::Select(1), cx);
            s.submit_selection(cx);
            ensure!(s.pending_selection.is_some() && s.view.is_none());
            s.act(Action::Tool(super::tools::Tool::Wire), cx);
            ensure!(s.tools.wire, "Wireframe toggle was ignored");
            Ok(())
        })
    })?;
    let wire = frame(cx, &editor, (1, 0)).await?;
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            let scene = s.view.as_ref().context("Missing pinned scene")?;
            ensure!(scene.has_outfit_layers(), "Expected a pinned layer");
            ensure!(scene.wireframe, "Late selection lost wireframe");
            s.act(Action::Tool(super::tools::Tool::Wire), cx);
            if let Some(job) = s.submit_camera(cx) {
                job.detach();
            }
            Ok(())
        })
    })?;
    ensure!(
        frame(cx, &editor, (1, 0)).await? != wire,
        "Wireframe did not affect presentation"
    );
    eprintln!(
        "GPUI retained the expected GPU frame after 70 garment changes and 42 texture changes"
    );
    Ok(())
}

#[test]
#[cfg_attr(not(windows), ignore = "Windows GPUI message dispatcher")]
fn mixed_project_and_look_history() -> Result<()> {
    run_headless(mixed_history)
}

async fn mixed_history(cx: &mut AsyncApp, editor: Entity<Studio>) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().join("history.vcloth");
    let model = dir.path().join("piece.obj");
    std::fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n")?;
    dispatch(cx, &editor, Action::New, Some(project.clone())).await?;
    let initial = cx.update(|cx| editor.read(cx).p.fill_reserved_ids);
    let look = super::outfit::library::path(&project, "Look")?;
    cx.update(|cx| {
        editor.update(cx, |s, cx| -> Result<()> {
            s.p.items.push(super::pack::Item {
                model: model.to_string_lossy().into_owned(),
                gender: "female".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            });
            s.act(Action::ToggleFillIds, cx);
            let change =
                super::outfit::library::save(&project, "Look", &s.p.items, &s.outfit_scene())?;
            s.record_look(change);
            s.act(Action::ToggleFillIds, cx);
            Ok(())
        })
    })?;
    async fn history(cx: &mut AsyncApp, editor: &Entity<Studio>, action: Action) -> Result<()> {
        cx.update(|cx| editor.update(cx, |s, cx| s.act(action, cx)));
        let deadline = Instant::now() + Duration::from_secs(10);
        while cx.update(|cx| editor.read(cx).busy) {
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
            ensure!(Instant::now() < deadline, "History worker did not return");
        }
        Ok(())
    }
    history(cx, &editor, Action::Undo).await?;
    ensure!(cx.update(|cx| editor.read(cx).p.fill_reserved_ids != initial));
    let original = std::fs::read(&look)?;
    std::fs::write(&look, b"external modification")?;
    let dirty = cx.update(|cx| editor.read(cx).dirty);
    history(cx, &editor, Action::Undo).await?;
    ensure!(std::fs::read(&look)? == b"external modification");
    ensure!(cx.update(|cx| editor.read(cx).dirty) == dirty);
    std::fs::write(&look, &original)?;
    history(cx, &editor, Action::Undo).await?;
    ensure!(!look.exists());
    ensure!(cx.update(|cx| editor.read(cx).dirty) == dirty);
    history(cx, &editor, Action::Undo).await?;
    ensure!(!cx.update(|cx| editor.read(cx).p.fill_reserved_ids != initial));
    history(cx, &editor, Action::Redo).await?;
    ensure!(cx.update(|cx| editor.read(cx).p.fill_reserved_ids != initial));
    let dirty = cx.update(|cx| editor.read(cx).dirty);
    history(cx, &editor, Action::Redo).await?;
    ensure!(std::fs::read(&look)? == original);
    ensure!(cx.update(|cx| editor.read(cx).dirty) == dirty);
    history(cx, &editor, Action::Redo).await?;
    ensure!(cx.update(|cx| editor.read(cx).p.fill_reserved_ids == initial));
    Ok(())
}

#[test]
#[cfg_attr(not(windows), ignore = "Windows GPUI message dispatcher")]
fn shop_recovery_review() -> Result<()> {
    run_headless(review_shop_recovery)
}

async fn review_shop_recovery(cx: &mut AsyncApp, editor: Entity<Studio>) -> Result<()> {
    use crate::{audit::shop_recovery::compare, dct::Origin, pack::Item, shop_review::Review};

    let dir = tempfile::tempdir()?;
    dispatch(
        cx,
        &editor,
        Action::New,
        Some(dir.path().join("shop-review.vcloth")),
    )
    .await?;

    let garment = |name: &str| -> Result<Item> {
        let model = dir.path().join(format!("{name}.ydd"));
        let texture = dir.path().join(format!("{name}.ytd"));
        std::fs::write(&model, b"drawable")?;
        std::fs::write(&texture, b"texture")?;
        Ok(Item {
            model: model.to_string_lossy().into_owned(),
            textures: vec![texture.to_string_lossy().into_owned()],
            gender: "female".into(),
            slot: "jbib".into(),
            durty_origin: Some(Box::new(Origin {
                creator: None,
                model: name.into(),
                drawable: 0,
                slot: "jbib".into(),
                gender: "female".into(),
                textures: Vec::new(),
                changed_at_import: Vec::new(),
            })),
            ..Default::default()
        })
    };
    let before = vec![garment("first")?, garment("second")?];
    let mut source = garment("reference")?;
    source.set_shop_price(0, 100)?;
    source.set_store(0, "CLO_SHOP_HIGH")?;
    let reference = [source];
    let act =
        |cx: &mut AsyncApp, action| cx.update(|cx| editor.update(cx, |s, cx| s.act(action, cx)));
    let open_review = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            editor.update(cx, |s, _| -> Result<()> {
                s.shop_review = Some(Review::new(compare(&s.p.items, &reference)?));
                Ok(())
            })
        })
    };
    let snapshot = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            let s = editor.read(cx);
            (
                s.p.items.clone(),
                s.undo.len(),
                s.redo.len(),
                s.dirty,
                s.shop_review.is_some(),
            )
        })
    };
    async fn wait_for_shop_worker(cx: &mut AsyncApp, editor: &Entity<Studio>) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while cx.update(|cx| editor.read(cx).busy) {
            ensure!(
                Instant::now() < deadline,
                "Shop recovery worker did not return"
            );
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
        }
        Ok(())
    }

    cx.update(|cx| editor.update(cx, |s, _| s.p.items = before.clone()));
    act(cx, Action::ToggleFillIds);
    act(cx, Action::Undo);
    wait_for_shop_worker(cx, &editor).await?;
    let baseline = snapshot(cx);
    assert_eq!(baseline.0, before);
    assert!(baseline.2 > 0, "Expected existing redo history");

    open_review(cx)?;
    act(cx, Action::ShopCancel);
    assert_eq!(snapshot(cx), baseline);

    open_review(cx)?;
    act(cx, Action::ShopAll(false));
    act(cx, Action::ShopToggle(1));
    act(cx, Action::ShopApply);
    assert!(cx.update(|cx| editor.read(cx).busy));
    wait_for_shop_worker(cx, &editor).await?;
    let applied = snapshot(cx);
    assert_eq!(applied.0[0], before[0]);
    assert_eq!(applied.0[1].shop_price(0), Some(100));
    assert_eq!(applied.0[1].store_key(0).as_deref(), Some("CLO_SHOP_HIGH"));
    assert_eq!(
        (applied.1, applied.2, applied.4),
        (baseline.1 + 1, 0, false)
    );

    act(cx, Action::Undo);
    wait_for_shop_worker(cx, &editor).await?;
    let undone = snapshot(cx);
    assert_eq!(undone.0, before);
    assert_eq!((undone.1, undone.2), (baseline.1, 1));
    act(cx, Action::Redo);
    wait_for_shop_worker(cx, &editor).await?;
    assert_eq!(snapshot(cx), applied);

    act(cx, Action::Undo);
    wait_for_shop_worker(cx, &editor).await?;
    open_review(cx)?;
    act(cx, Action::ShopAll(true));
    let pending = snapshot(cx);
    std::fs::write(&before[1].model, b"externally modified drawable")?;
    act(cx, Action::ShopApply);
    assert!(cx.update(|cx| editor.read(cx).busy));
    wait_for_shop_worker(cx, &editor).await?;
    assert_eq!(snapshot(cx), pending);
    assert!(
        pending.4,
        "Expected the review to stay open after stale apply"
    );
    Ok(())
}

#[test]
#[cfg_attr(not(windows), ignore = "Windows GPUI message dispatcher")]
fn resource_size_cap_round_trip() -> Result<()> {
    run_headless(async |cx, editor| {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("cap.vcloth");
        project::save(&path, &project::Project::default())?;
        let mut editor = editor;
        for (previous, input, expected) in
            [("", "12.345678", Some(12_345_678)), ("12.345678", "", None)]
        {
            cx.update(|cx| {
                editor.update(cx, |s, cx| -> Result<()> {
                    s.set_project(path.clone(), false)?;
                    s.act(Action::ResourceSizeCap, cx);
                    ensure!(
                        s.details.as_ref().unwrap().text(super::details::CAP_FIELD) == previous
                    );
                    for key in ["backspace"]
                        .into_iter()
                        .map(str::to_owned)
                        .chain(input.chars().map(|c| c.to_string()))
                        .chain(["ctrl-enter".into()])
                    {
                        s.details_key(
                            &gpui::KeyDownEvent {
                                keystroke: gpui::Keystroke::parse(&key)?,
                                is_held: false,
                                prefer_character_input: false,
                            },
                            cx,
                        );
                    }
                    ensure!(s.details.is_none() && s.dirty, "{}", s.message);
                    ensure!(s.p.resource_size_cap_bytes == expected);
                    s.act(Action::Save, cx);
                    ensure!(s.busy, "{}", s.message);
                    Ok(())
                })
            })?;
            let deadline = Instant::now() + Duration::from_secs(10);
            while cx.update(|cx| editor.read(cx).busy) {
                ensure!(Instant::now() < deadline, "Save worker did not return");
                cx.background_executor()
                    .timer(Duration::from_millis(5))
                    .await;
            }
            ensure!(project::open(&path)?.resource_size_cap_bytes == expected);
            editor = cx.update(|cx| cx.new(|cx| Studio::blank(cx.focus_handle())));
        }
        cx.update(|cx| {
            editor.update(cx, |s, cx| -> Result<()> {
                s.set_project(path, false)?;
                s.act(Action::ResourceSizeCap, cx);
                ensure!(
                    s.details
                        .as_ref()
                        .unwrap()
                        .text(super::details::CAP_FIELD)
                        .is_empty()
                );
                Ok(())
            })
        })
    })
}
