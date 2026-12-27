# Windows viewport integration

This directory contains GPUI 0.2.2 from zed-industries/zed at revision 8e04d034a0633e2f588d813d52f8823b93cd331e, under LICENSE-APACHE. The manifest expands workspace dependencies and retains the pinned upstream Git revision for sibling crates. The project uses a path dependency so builds never mutate the Cargo checkout.

The Windows additions are in src/assets.rs, src/platform.rs, src/window.rs and src/platform/windows/directx_atlas.rs. NativeFrame owns a BGRA Direct3D 11 texture. Its legacy DXGI handle is borrowed for the lifetime of the texture. RenderImage::from_native retains the frame and supplies dimensions without CPU bytes. The atlas copies the texture into its allocated tile under a keyed mutex. The worker releases the same key before signalling completion over its existing response pipe.

When updating upstream, preserve the Windows native tile branch and the normal CPU image path. Check native images for size, single-frame delay, eviction and handling of absent CPU bytes. Run the hardware_direct_surface test with the matching worker binary. Set VCLOTH_DISABLE_NATIVE=1 to compare with shared-memory delivery.

The Windows application enables the GPUI Windows manifest and uses Direct3D 11. The optional Blade dependencies are scoped to macOS, Linux and FreeBSD so Windows builds and their notice inventory exclude that renderer. Preserve those target sections when refreshing the vendored manifest.

The vendored clipboard code uses Rust's DefaultHasher to associate optional GPUI metadata with clipboard text. vClothTool uses standard plain text. Metadata written by a build with a different hash can be ignored on paste. Keep the plain text fallback on both Windows and macOS.
