# Windows viewport integration

This directory contains GPUI 0.2.2 from zed-industries/zed at revision 8e04d034a0633e2f588d813d52f8823b93cd331e, under LICENSE-APACHE. The manifest expands workspace dependencies and retains the pinned upstream Git revision for sibling crates. The project uses a path dependency so builds never mutate the Cargo checkout.

The Windows UI Automation provider lives in `src/platform/windows/accessibility.rs`. Preserve the control semantics in `src/gpui.rs` and `src/elements/div.rs`, frame replay, modal scoping and F7 dispatch in `src/window.rs`, and the platform input and status bridges. COM callbacks read a per-window snapshot. Only the UI thread may resolve a queued request against the active frame and call a listener. Never retain a view or callback in the provider.

The TextPattern and TextPattern2 implementations use UTF-8 byte ranges internally. The renderer supplies the visible boundaries of shaped runs, excluding ellipses, and the visual rows of wrapped fields. Keep grapheme boundaries consistent with the application editors. Keep range selection on the UI thread and reject stale selection requests. Content zoom scales client input and device output once each. Keep the final DPI and content scale together when reporting UIA rectangles and positioning the input method.

Keep the Windows accessibility feature, WM_GETOBJECT, destruction and settings hooks, monitor scaling, and composition routing for active custom editors. After upgrading, run the UI-enabled navigation tests and the opt-in `simulated_monitor_dpi_changes` check. Run `scripts/test_windows_accessibility.py`, `scripts/test_windows_text.py`, `scripts/test_windows_notes.py`, `scripts/test_windows_reader.py`, `scripts/test_windows_ime.py` and the opt-in `native_content_zoom` test on an isolated desktop.

The Windows rendering additions are in src/assets.rs, src/platform.rs, src/window.rs and src/platform/windows/directx_atlas.rs. NativeFrame owns a BGRA Direct3D 11 texture. Its legacy DXGI handle is borrowed for the lifetime of the texture. RenderImage::from_native retains the frame and supplies dimensions without CPU bytes. The atlas copies the texture into its allocated tile under a keyed mutex. The worker releases the same key before signalling completion over its existing response pipe.

When updating upstream, preserve the Windows native tile branch and the normal CPU image path. Check native images for size, single-frame delay, eviction and handling of absent CPU bytes. Run the hardware_direct_surface test with the matching worker binary. Set VCLOTH_DISABLE_NATIVE=1 to compare with shared-memory delivery.

The Windows application enables the GPUI Windows manifest and uses Direct3D 11. The optional Blade dependencies are scoped to macOS, Linux and FreeBSD so Windows builds and their notice inventory exclude that renderer. Preserve those target sections when refreshing the vendored manifest.

The vendored clipboard code uses Rust's DefaultHasher to associate optional GPUI metadata with clipboard text. vClothTool uses standard plain text. Metadata written by a build with a different hash can be ignored on paste. Keep the plain text fallback on both Windows and macOS.

Two local performance fixes should be checked on upstream refresh. In `src/elements/uniform_list.rs`, auto-sized lists measure a sample row only during prepaint. Inferred lists still need a measurement during layout. In `src/platform/mac/metal_atlas.rs`, removing a tile erases its key immediately and indexes the texture slot directly, as in Blade. Check that removing the same key twice leaves other tiles on its page valid.
