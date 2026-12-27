"""Offline private channel and packaging checks. Optionally pass the built app for CLI coverage."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

SCRIPTS = Path(__file__).resolve().parent


def run(*args, success=True):
    result = subprocess.run(args, capture_output=True, text=True, timeout=60)
    assert (result.returncode == 0) == success, (args, result.stdout, result.stderr)
    return result.stdout.strip()


def script(name, *args, success=True):
    return run("pwsh", "-NoProfile", "-File", SCRIPTS / name, *args, success=success)


def test_private_channel(tmp_path, app=None):
    root = tmp_path
    payload = root / "sample.exe"
    payload.write_bytes(b"private fixture")
    channel = root / "private channel"
    args = ("update-channel.ps1", "-Payload", payload, "-Directory", channel, "-Version", "99.0.0")
    pin = script(*args)
    manifest = (channel / "update.json").read_bytes()
    assert pin == sha256(manifest).hexdigest()
    expected = json.loads(manifest)
    assert expected == dict(channel="vclothtool-private-windows-x64-v1", version="99.0.0",
                            sha256=sha256(payload.read_bytes()).hexdigest())
    script(*args, success=False)
    script(*args[:-1], "01.2.3", success=False)
    if app:
        stage = root / "stage"
        run(app, "--check-update", channel, "0" * 64, stage, success=False)
        assert not stage.exists()
        run(app, "--check-update", channel, pin)
        run(app, "--check-update", channel, pin, stage)
        assert (stage / "vClothTool.exe").read_bytes() == payload.read_bytes()
        old = sha256(app.read_bytes()).hexdigest()
        restored = root / "restored.exe"
        run(app, "--rollback-update", stage, old, restored)
        assert sha256(restored.read_bytes()).hexdigest() == old
        run(app, "--rollback-update", stage, old, restored, success=False)
        (channel / "vClothTool.exe").write_bytes(b"tampered")
        rejected = root / "rejected"
        run(app, "--check-update", channel, pin, rejected, success=False)
        assert not rejected.exists()


def test_packaging(tmp_path):
    root = tmp_path
    payload = root / "sample.exe"
    payload.write_bytes(b"unsigned")
    out = root / "artifacts"
    compiler = root / "compiler.ps1"
    compiler.write_text("""
$dest = ($args | Where-Object { $_ -like '/O*' }).Substring(2)
Set-Content -LiteralPath (Join-Path $dest 'vclothtool-v1.0.0-windows-x64-setup.exe') -Value 'mock'
exit 0
""")
    signer = root / "signer.ps1"
    signer.write_text("""
Add-Content -LiteralPath (Join-Path $PSScriptRoot 'calls') -Value $args[0]
if ($args[0] -eq 'sign') {
    Add-Content -LiteralPath $args[-1] -Value 'mock'
    exit 0
}
exit 1
""")
    args = ("package.ps1", "-Compiler", compiler, "-Payload", payload,
            "-Version", "1.0.0", "-OutputDirectory", out)
    script(*args, success=False)
    assert not out.exists(), "Installer accepted missing character and animation files"
    if __package__:
        from . import release_assets
    else:
        import release_assets
    with payload.open("ab") as output:
        for name in release_assets.EXPECTED:
            output.write((release_assets.ASSETS / name).read_bytes())
    original = sha256(payload.read_bytes()).digest()
    script(*args, "-SignTool", signer, success=False)
    script(*args, "-SigningThumbprint", "A" * 40, "-SignTool", signer, success=False)
    assert (root / "calls").read_text().splitlines() == ["sign", "verify"]
    assert sha256(payload.read_bytes()).digest() == original and not list(out.iterdir())
    script(*args)
    lines = (out / "SHA256SUMS.txt").read_text().splitlines()
    assert len(lines) == 2
    for line in lines:
        digest, name = line.split("  ")
        assert digest == sha256((out / name).read_bytes()).hexdigest()
    ledger = out / "SHA256SUMS.txt"
    older = b"a" * 64 + b"  vclothtool-v0.1.0-windows-x64.exe\r\n"
    ledger.write_bytes(older + ledger.read_bytes())
    before = {p.name: p.read_bytes() for p in out.iterdir()}
    script(*args)
    assert {p.name: p.read_bytes() for p in out.iterdir()} == before
    compiler.write_text(compiler.read_text().replace("'mock'", "'different'"))
    script(*args, success=False)
    assert {p.name: p.read_bytes() for p in out.iterdir()} == before


def test_release_manifest(tmp_path):
    from unittest.mock import patch
    if __package__:
        from . import release_manifest as manifest
    else:
        import release_manifest as manifest
    output = tmp_path / "release ledger"
    work = tmp_path / "private staging"
    output.mkdir()
    work.mkdir()
    ledger = output / "SHA256SUMS.txt"
    older = b"a" * 64 + b"  vclothtool-v0.1.0-windows-x64.exe\r\n"
    ledger.write_bytes(older)
    base = "vclothtool-v1.2.3-windows-x64"
    files = [work / (base + suffix) for suffix in (".exe", "-setup.exe")]
    def stage():
        for f in files:
            f.write_bytes(b"signed fixture " + f.name.encode())
    stage()
    with patch.object(manifest.os, "replace", side_effect=PermissionError("in use")):
        try:
            manifest.publish(output, *files)
        except PermissionError:
            pass
        else:
            raise AssertionError("Locked ledger was replaced")
    assert ledger.read_bytes() == older and list(output.iterdir()) == [ledger]
    stage()
    manifest.publish(output, *files)
    kit = work / (base + "-sandbox.zip")
    kit.write_bytes(b"sandbox kit")
    manifest.publish(output, kit)
    assert ledger.read_bytes().startswith(older)
    entries = ledger.read_text().splitlines()
    assert len(entries) == 4
    for source in [*files, kit]:
        assert f"{manifest.digest(output / source.name)}  {source.name}" in entries
    # Reject a conflicting pin even if the old file is no longer present.
    (output / kit.name).unlink()
    kit.write_bytes(b"different kit")
    try:
        manifest.publish(output, kit)
    except ValueError as error:
        assert "Conflicting checksum" in str(error)
    else:
        raise AssertionError("Conflicting release accepted")
    assert not (output / kit.name).exists() and ledger.read_text().splitlines() == entries


def check_release_pair(root, previous, current):
    import re

    def verified(build):
        build = build.resolve(strict=True)
        release = re.fullmatch(r"vclothtool-v(\d+\.\d+\.\d+)-windows-x64.exe", build.name)
        assert release, build
        digest = sha256(build.read_bytes()).hexdigest()
        assert f"{digest}  {build.name}" in (build.parent / "SHA256SUMS.txt").read_text().splitlines()
        return build, release[1], digest

    old, old_version, old_hash = verified(previous)
    new, new_version, new_hash = verified(current)
    channel = root / "release channel"
    pin = script("update-channel.ps1", "-Payload", new, "-Directory", channel,
                 "-Version", new_version)
    stage = root / "release pair"
    run(old, "--check-update", channel, pin, stage)
    assert sha256((stage / "vClothTool.exe").read_bytes()).hexdigest() == new_hash
    backup = stage / "rollback.exe"
    assert sha256(backup.read_bytes()).hexdigest() == old_hash
    restored = root / "verified recovery.exe"
    run(new, "--rollback-update", stage, old_hash, restored)
    assert sha256(restored.read_bytes()).hexdigest() == old_hash
    backup.write_bytes(b"damaged")
    rejected = root / "invalid recovery.exe"
    run(new, "--rollback-update", stage, old_hash, rejected, success=False)
    assert not rejected.exists()
    assert sha256(old.read_bytes()).hexdigest() == old_hash
    assert sha256(new.read_bytes()).hexdigest() == new_hash
    print(f"Verified {old_version} to {new_version}, rollback and rejection of damaged backup")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        test_private_channel(Path(directory), Path(sys.argv[1]) if len(sys.argv) > 1 else None)
        test_packaging(Path(directory))
        test_release_manifest(Path(directory))
        if len(sys.argv) == 3:
            check_release_pair(Path(directory), Path(sys.argv[2]), Path(sys.argv[1]))
    print("Offline channel and packaging checks passed")
