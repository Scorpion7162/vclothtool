use crate::{Action, Studio, pack};
use gpui::{Application, RenderImage};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[test]
fn quick_shortcuts_require_exact_modifiers() {
    let action = |s| super::shortcut(&gpui::Keystroke::parse(s).unwrap());
    assert!(matches!(action("ctrl-o"), Some(Action::QuickLook)));
    assert!(matches!(action("left"), Some(Action::QuickStep(-1))));
    assert!(matches!(action("right"), Some(Action::QuickStep(1))));
    for key in [
        "ctrl-shift-o",
        "ctrl-s",
        "ctrl-a",
        "ctrl-w",
        "alt-left",
        "alt-right",
        "shift-h",
    ] {
        assert!(action(key).is_none(), "{key}");
    }
}

fn triangle_viewer() -> super::Viewer {
    use crate::preview::{ViewportCamera, viewport_triangle};
    let camera = [0., 0., 1.];
    let initial = ViewportCamera::new(camera, [0.; 2]);
    let size = [128; 2];
    let scene = viewport_triangle();
    let image = |pixels| super::frame(image::RgbaImage::from_raw(128, 128, pixels).unwrap());
    super::Viewer {
        files: Default::default(),
        model_slot: None,
        index: 0,
        entries: Default::default(),
        label: String::new(),
        frame: image(scene.render_viewport(initial, size)),
        frame_camera: initial,
        view: scene.into(),
        camera,
        pan: [0.35, 0.],
        drag: None,
        bounds: Default::default(),
        inspected: false,
        target: size,
    }
}

#[cfg(all(feature = "ui-tests", debug_assertions))]
#[gpui::test]
fn quick_shortcuts(cx: &mut gpui::TestAppContext) {
    let (editor, window) = cx.add_window_view(|window, cx| {
        let mut studio = Studio::blank(cx.focus_handle());
        studio.focus.focus(window, cx);
        studio.quick = Some(triangle_viewer());
        studio
    });
    window.simulate_keystrokes("m left home enter");
    editor.update(window, |s, _| {
        assert!(s.quick.as_ref().unwrap().inspected);
        assert!(s.message.contains("triangle 1"), "{}", s.message);
    });
    window.simulate_keystrokes("right =");
    editor.update(window, |s, _| {
        assert!(!s.message.contains("triangle"));
        assert_eq!(s.quick.as_ref().unwrap().camera[2], 1.2);
        assert!(s.tools.mesh_cursor.is_some());
    });
    window.simulate_keystrokes("- escape");
    editor.update(window, |s, _| assert!(s.quick.is_some() && s.tools.mesh_cursor.is_none()));
    for key in ["ctrl-w", "ctrl-r", "alt-left", "shift-f", "ctrl-escape"] {
        window.simulate_keystrokes(key);
        editor.update(window, |s, _| {
            let q = s.quick.as_ref().expect(key);
            assert!(!q.view.wireframe, "{key}");
            assert_eq!(q.pan, [0.35, 0.], "{key}");
        });
    }
    window.simulate_keystrokes("w");
    editor.update(window, |s, _| {
        assert!(s.quick.as_ref().unwrap().view.wireframe);
    });
    window.simulate_keystrokes("ctrl-up ctrl-shift-right =");
    editor.update(window, |s, _| {
        let q = s.quick.as_ref().unwrap();
        assert_eq!(q.pan, [0.35, -0.02]);
        assert_eq!(q.camera, [0.02, 0., 1.2]);
    });
    window.simulate_keystrokes("escape");
    editor.update(window, |s, _| assert!(s.quick.is_none()));
}

#[test]
fn quick_pick_follows_presented_frame_during_pan() {
    use crate::preview::ViewportCamera;
    let mut viewer = triangle_viewer();
    let camera = viewer.camera;
    let size = [128; 2];
    let image = |pixels| super::frame(image::RgbaImage::from_raw(128, 128, pixels).unwrap());
    let original = viewer.inspect([0.5, 0.5], size).unwrap();
    assert!(viewer.inspect([0.85, 0.5], size).is_none());
    let moved = ViewportCamera::new(camera, viewer.pan);
    let next = viewer.view.render_viewport(moved, size);
    viewer.present(image(next), moved);
    assert!(viewer.inspect([0.5, 0.5], size).is_none());
    assert_eq!(
        viewer.inspect([0.85, 0.5], size).unwrap().triangle,
        original.triangle
    );
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Requires a Windows desktop, VCLOTH_SAMPLE and VCLOTH_REPLACE_SAMPLE"]
fn quick_look_workflow() {
    let root = PathBuf::from(std::env::var("VCLOTH_SAMPLE").unwrap());
    let replacement = PathBuf::from(std::env::var("VCLOTH_REPLACE_SAMPLE").unwrap());
    let model = if replacement.is_dir() {
        replacement.join("jbib_000_u.ydd")
    } else {
        replacement
    };

    let (items, _) = pack::scan_paths(&[root], "male").unwrap();
    let ytd = items
        .iter()
        .flat_map(|item| &item.textures)
        .map(PathBuf::from)
        .find(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
        })
        .expect("VCLOTH_SAMPLE must contain a YTD");
    let model_bytes = std::fs::read(&model).unwrap();
    let ytd_bytes = std::fs::read(&ytd).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let invalid = temp.path().join("invalid.ydd");
    std::fs::write(&invalid, b"invalid drawable dictionary").unwrap();
    let complete = Arc::new(AtomicBool::new(false));
    let passed = complete.clone();
    Application::new().run(move |cx| {
        let mut s = Studio::blank(cx.focus_handle());
        s.open_paths(vec![model.clone()]).unwrap();
        assert!(s.quick.is_some());
        assert!(s.path.is_none() && s.p.items.is_empty());
        assert!(s.undo.is_empty() && s.redo.is_empty());
        let first: Arc<RenderImage> = s.quick.as_ref().unwrap().frame.clone();
        s.quick.as_mut().unwrap().rotate(0.5, 0.1, &mut s.renderer);

        assert!(!Arc::ptr_eq(&first, &s.quick.as_ref().unwrap().frame));
        s.open_paths(vec![model.clone(), ytd.clone(), ytd.clone()])
            .unwrap();
        let paths = s.quick.as_ref().unwrap().files.clone();
        let previous = s.pending_render.begin();
        s.camera_dirty = true;
        s.run(Action::QuickStep(1)).unwrap();
        assert!(Arc::ptr_eq(&paths, &s.quick.as_ref().unwrap().files));
        assert!(!s.pending_render.active());
        assert!(!s.camera_dirty);
        let current = s.pending_render.begin();
        assert!(!s.pending_render.finish(&previous));
        assert!(s.pending_render.finish(&current));
        assert_eq!(s.quick.as_ref().unwrap().index, 1);
        s.run(Action::QuickWire).unwrap();
        assert!(s.quick.as_ref().unwrap().view.wireframe);
        s.open_paths(vec![ytd.clone()]).unwrap();
        let texture_frame: Arc<RenderImage> = s.quick.as_ref().unwrap().frame.clone();
        assert!(!Arc::ptr_eq(&first, &texture_frame));
        let current = s.pending_render.begin();
        s.camera_dirty = true;
        assert!(s.open_paths(vec![invalid]).is_err());
        assert!(s.pending_render.active());
        assert!(s.camera_dirty);
        assert!(Arc::ptr_eq(
            &texture_frame,
            &s.quick.as_ref().unwrap().frame
        ));
        assert!(s.path.is_none() && s.p.items.is_empty());
        assert!(s.undo.is_empty() && s.redo.is_empty());
        s.run(Action::CloseQuick).unwrap();
        assert!(s.quick.is_none());
        assert!(!s.pending_render.finish(&current));
        assert!(!s.camera_dirty);
        assert_eq!(std::fs::read(model).unwrap(), model_bytes);
        assert_eq!(std::fs::read(ytd).unwrap(), ytd_bytes);
        passed.store(true, Ordering::SeqCst);
        cx.quit();
    });
    assert!(complete.load(Ordering::SeqCst));
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Requires a Windows desktop and VCLOTH_LOD_SAMPLE (male accs_002) with sibling accs_diff_002_a YTD"]
fn quick_sibling_maps() {
    let source = PathBuf::from(std::env::var("VCLOTH_LOD_SAMPLE").unwrap());
    let texture = std::fs::read_dir(source.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            let name = path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase();
            name.contains("accs_diff_002_a") && name.ends_with(".ytd")
        })
        .expect("VCLOTH_LOD_SAMPLE must have a sibling *accs_diff_002_a*.ytd");
    let temp = tempfile::tempdir().unwrap();
    let model = temp.path().join("shirt.ydd");
    let shared = temp.path().join("shared.ytd");
    let duplicate = temp.path().join("duplicate.ytd");
    std::fs::copy(source, &model).unwrap();
    let complete = Arc::new(AtomicBool::new(false));
    let passed = complete.clone();
    Application::new().run(move |cx| {
        let mut s = Studio::blank(cx.focus_handle());
        let missing = |s: &Studio| {
            s.quick
                .as_ref()
                .unwrap()
                .view
                .missing_maps()
                .into_iter()
                .map(str::to_owned)
                .collect::<std::collections::BTreeSet<_>>()
        };
        s.open_paths(vec![model.clone()]).unwrap();
        let unresolved = missing(&s);
        assert!(!unresolved.is_empty());
        std::fs::write(temp.path().join("broken.ytd"), b"not a dictionary").unwrap();
        std::fs::copy(&texture, &shared).unwrap();
        s.open_paths(vec![model.clone()]).unwrap();
        let resolved = missing(&s);
        assert!(resolved.is_subset(&unresolved));
        assert!(resolved.len() < unresolved.len());
        std::fs::copy(&shared, &duplicate).unwrap();
        s.open_paths(vec![model.clone()]).unwrap();
        assert_eq!(missing(&s), unresolved);
        std::fs::remove_file(&duplicate).unwrap();
        for n in 0..255 {
            std::fs::write(temp.path().join(format!("extra_{n}.ytd")), []).unwrap();
        }
        s.open_paths(vec![model.clone()]).unwrap();
        assert_eq!(missing(&s), unresolved);
        std::fs::copy(&shared, temp.path().join("shirt.ytd")).unwrap();
        s.open_paths(vec![model.clone()]).unwrap();
        assert_eq!(missing(&s), resolved);
        std::fs::rename(
            temp.path().join("shirt.ytd"),
            temp.path().join("shirt+hi.ytd"),
        )
        .unwrap();
        s.open_paths(vec![model]).unwrap();
        assert_eq!(missing(&s), resolved);
        passed.store(true, Ordering::SeqCst);
        cx.quit();
    });
    assert!(complete.load(Ordering::SeqCst));
}
