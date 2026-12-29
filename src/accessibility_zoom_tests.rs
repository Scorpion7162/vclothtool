use gpui::{Application, TitlebarOptions, Window, WindowOptions, div, prelude::*, px};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use windows::Win32::{
    Foundation::{LPARAM, POINT, RECT, WPARAM},
    Graphics::Gdi::ClientToScreen,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Accessibility::{CUIAutomation, IUIAutomation},
        WindowsAndMessaging::*,
    },
};

struct Target(Arc<AtomicUsize>);

impl Render for Target {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_accessible_status("Zoom test".into(), "");
        div().relative().size_full().child(
            div()
                .id("target")
                .absolute()
                .left(px(160.))
                .top(px(80.))
                .w(px(64.))
                .h(px(32.))
                .accessible_name("Zoom target")
                .on_click(cx.listener(|s, _, _, _| {
                    s.0.fetch_add(1, Ordering::SeqCst);
                }))
                .child("Target"),
        )
    }
}

// Keep the UI thread free to service the native client while it queries this window.
fn target_at(point: POINT) -> windows::core::Result<(String, RECT)> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = (|| {
            let client: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let hit = client.ElementFromPoint(point)?;
            Ok((
                hit.CurrentName()?.to_string(),
                hit.CurrentBoundingRectangle()?,
            ))
        })();
        CoUninitialize();
        result
    }
}

#[test]
#[ignore = "Requires Windows GPUI on an isolated desktop"]
fn native_content_zoom() {
    assert!(std::env::var("VCLOTH_TEST_DESKTOP").is_ok_and(|s| s.starts_with("vcloth-test-")));
    let clicks = Arc::new(AtomicUsize::new(0));
    let target = clicks.clone();
    let cases = [
        (96usize, 1., 900),
        (120, 1.5, 1000),
        (96, 1.5, 900),
        (144, 2., 1080),
        (96, 1., 900),
    ];
    Application::new().run(move |cx| {
        let title = format!("vClothTool zoom test {}", std::process::id());
        let handle = cx
            .open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some(title.clone().into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Target(target)),
            )
            .unwrap();
        cx.spawn(async move |cx| {
            let hwnd = unsafe { FindWindowW(None, &windows::core::HSTRING::from(title)) }.unwrap();
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            assert_eq!(pid, std::process::id());
            let mut previous_zoom = 1.;
            for (dpi, zoom, width) in cases {
                let outer = RECT {
                    left: 16,
                    top: 16,
                    right: 16 + width,
                    bottom: 660,
                };
                let mut client = RECT::default();
                let mut origin = POINT::default();
                unsafe {
                    SendMessageW(
                        hwnd,
                        WM_DPICHANGED,
                        Some(WPARAM(dpi | (dpi << 16))),
                        Some(LPARAM(&outer as *const RECT as isize)),
                    );
                    GetClientRect(hwnd, &mut client).unwrap();
                    ClientToScreen(hwnd, &mut origin).ok().unwrap();
                }
                let scale = dpi as f32 / 96. * zoom;
                cx.update_window(handle.into(), |_, window, cx| {
                    assert_eq!(window.content_zoom(), previous_zoom);
                    window.set_content_zoom(zoom);
                    window.draw(cx).clear();
                    assert_eq!(window.scale_factor(), scale);
                    let size = window.viewport_size();
                    assert_eq!((f32::from(size.width) * scale).round() as i32, client.right);
                    assert_eq!(
                        (f32::from(size.height) * scale).round() as i32,
                        client.bottom
                    );
                })
                .unwrap();
                previous_zoom = zoom;
                let center = POINT {
                    x: origin.x + (192. * scale) as i32,
                    y: origin.y + (96. * scale) as i32,
                };
                let (name, bounds) = cx
                    .background_spawn(async move { target_at(center) })
                    .await
                    .unwrap();
                assert_eq!(name, "Zoom target", "{dpi} DPI, zoom {zoom}");
                assert_eq!(bounds.right - bounds.left, (64. * scale) as i32);
                assert_eq!(bounds.bottom - bounds.top, (32. * scale) as i32);
                assert_eq!((bounds.left + bounds.right) / 2, center.x);
                assert_eq!((bounds.top + bounds.bottom) / 2, center.y);
                let pos = LPARAM(((center.x - origin.x) | ((center.y - origin.y) << 16)) as isize);
                unsafe {
                    SendMessageW(hwnd, WM_MOUSEMOVE, None, Some(pos));
                    SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(pos));
                    SendMessageW(hwnd, WM_LBUTTONUP, None, Some(pos));
                }
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert_eq!(clicks.load(Ordering::SeqCst), cases.len());
}
