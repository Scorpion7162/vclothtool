# Desktop stability checks

Use Windows with the Legacy female jbib sample folder in VCLOTH_SAMPLE and Pillow installed. The desktop fixture uses a temporary profile, project and asset copies. The wrapper creates a private Windows desktop and refuses to switch to it. The test needs a working Direct3D 11 adapter.

## Short regression test

Run from the repository root.

```powershell
py -B scripts/isolated_desktop.py scripts/test_windows_dialog.py dist/vClothTool.exe --project-frame --first-visits --require-gpu --desktop-soak --trial
```

The fixture records 13 reference images, walks to the last garment and back 20 times and checks the centre of the viewport at each of 480 stops. Every fourth cycle begins with Validate project and waits for a ready pack. After each round trip it verifies GPU use and measures private committed memory and Windows handles for the same two processes. It checks that the project and source assets retain their original SHA-256 digests. Inspect the JSON lines in target/desktop-soak-*.jsonl for the executable digest, process IDs and measurements. Resource values are editor MiB, editor handles, worker MiB and worker handles, in that order. These are process measurements. They do not measure physical VRAM or display refresh.

## Extended run

Remove --trial for the three-hour desktop run. It schedules a round trip every 30 seconds. A separate test exercises the background API using both supplied Rencloth projects.

```powershell
py -B scripts/test_soak.py dist/vClothTool.exe
```

The desktop run compares the median of minutes 10 to 20 with the last ten minutes. The short test uses the first and last five cycles. Both check each process independently. Growth over 32 MiB or 16 handles, or a peak exceeding the baseline by more than 128 MiB or 128 handles, requires investigation. A process exceeding 3 GiB on this fixture stops the run. The extended test also rejects incomplete sampling. Check the command exit code as well as the log because shutdown runs after the last measurement.
