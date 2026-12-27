# Measuring visible viewport motion on Windows

For background testing while a workstation is in use, run the following from the repository root. It creates a temporary, invisible Windows desktop, verifies its identity and runs the application there. It does not change the active desktop. The helper refuses physical display capture.

```powershell
py -B scripts/isolated_desktop.py scripts/test_native_viewport.py dist/vClothTool.exe --standalone --stress --direct --direct-playback --fitting-cycles
```

For an explicit throughput check, add `--full-hd --stress-seconds 20 --turntable-seconds 20 --min-accepted 120 --min-drawn 120`. This times mouse orbit, automatic rotation and running with a 1920 × 1080 application window. Use `--female --trousers PATH --texture PATH` or `--shirt PATH --texture PATH` to exercise a specific garment. Run one test at a time with no concurrent compilation.

The test counts frames accepted by the editor and distinct image sets whose GPUI draw call returned during each sample. Keep the rest of the interface stationary during the measurement. Duplicate redraws are excluded. Neither counter measures monitor scanout. The test also verifies that rotation changes the captured image and stops on command, with a full-quality still after motion.

This checks frame delivery and playback using the application window. Only run the physical monitor test below when the primary display is available for testing.

For a longer switching test, set `VCLOTH_SAMPLE` to a local female jbib directory containing indices 000 through 012 and the matching diffuse variations. The script copies assets into a temporary directory, captures reference frames and checks each revisit after cycling through more garments than the still cache holds.

```powershell
py -B scripts/isolated_desktop.py scripts/test_windows_dialog.py dist/vClothTool.exe --project-frame --first-visits --cache-cycles 12 --require-gpu
```

The reported private memory belongs to the editor process. It excludes the separate render worker and GPU allocations. For a separate headless stress check using the local Rencloth fixtures, run `py -B scripts/test_soak.py dist/vClothTool.exe --burst`. Omit `--burst` for a three-hour run.

Use Windows 10 or 11 with a landscape primary display, 100% scaling, Python 3.10+
and Pillow. Set the primary refresh rate above 120 Hz for a 120 fps test with
headroom. The display must support DXGI Desktop Duplication. The probe runs
locally without administrator privileges.

From the repository root in an x64 Native Tools Command Prompt for Visual Studio
2022 with the Windows SDK installed, build the helper once.

```bat
if not exist target mkdir target
cl /nologo /W4 /O2 /EHsc scripts\display_probe.cpp /Fo:target\display_probe.obj /Fe:target\display_probe.exe user32.lib d3d11.lib dxgi.lib
```

In PowerShell, use an owned matching garment and texture. Leave the test window
uncovered and keep the pointer away from its centre until it closes.

```powershell
py scripts/test_native_viewport.py dist/vClothTool.exe --display-probe --stress --standalone --full-hd --female --trousers 'C:\samples\lowr_079_r.ydd' --texture 'C:\samples\lowr_diff_079_b_whi.ytd' --output target/visible-female
```

For a male top, omit `--female` and use `--shirt` instead of `--trousers`.
The optional probe extends orbit to 1,440 mouse moves and tests six seconds
of bundled playback. The normal smoke checks still run. Probe mode saves
timing logs only. The helper reads a 256 × 384 pixel area centred on the
model into memory, checks nine points for obstruction, and ignores mouse-only
events. A visible change requires at least 300 pixels whose green channel
changed by 12 levels or more. Avoid overlays and other motion in the sample.

The first line of `display-probe.log` gives the primary width, height and refresh
rate numerator and denominator. Each remaining line gives the DXGI presentation
time in performance counter seconds, accumulated desktop updates, changed
pixels and visibility flag. Console output gives the matching orbit and run
intervals. Each sample counts at most once, even if several updates accumulated
between reads. Capture overhead can lower the observed rate. This measures
changes in the composed desktop, not the physical panel's scan-out.

The test fails if either interval averages below 120 visible fps on a primary
display reporting at least 120 Hz. Slower displays report measurements and
an explicit skip for that threshold. An obscured sample, missing telemetry or
probe error invalidates the test.
