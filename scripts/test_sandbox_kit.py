"""Check a locally built kit from an unrelated directory. Never launch a guest."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile


def check(archive):
    if not __debug__:
        raise SystemExit("Enable Python assertions")
    scripts = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory(prefix="vcloth [QA] & ") as temp:
        root = Path(temp)
        kit = root / "extracted [kit]"
        staging = root / "temp"
        staging.mkdir()
        with zipfile.ZipFile(archive) as package:
            # Only run the two reviewed scripts from this checkout.
            for name in ("test-sandbox.ps1", "sandbox-guest.ps1"):
                assert package.read(name) == (scripts / name).read_bytes()
            names = package.namelist()
            assert len(set(names)) == len(names) == 7
            assert all(Path(n).name == n and ":" not in n for n in names)
            package.extractall(kit)
        env = dict(os.environ, TEMP=str(staging), TMP=str(staging))
        # Windows PowerShell cannot import modules from an inherited PowerShell 7 path.
        env.pop("PSMODULEPATH", None)

        def invoke(shell, expected=None):
            result = subprocess.run(
                [shell, "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned",
                 "-File", kit / "test-sandbox.ps1", "-GenerateOnly"],
                cwd=root, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60,
            )
            if expected:
                assert result.returncode and expected in result.stdout, result.stdout
            else:
                assert result.returncode == 0, result.stdout
            print(shell, expected or "generated offline configuration")

        shells = ["powershell.exe"]
        if shutil.which("pwsh.exe"):
            shells.append("pwsh.exe")
        for shell in shells:
            invoke(shell)
        configs = list(staging.glob("*/test.wsb"))
        assert len(configs) == len(shells)
        lines = (kit / "SHA256SUMS.txt").read_text().splitlines()
        assert len(lines) == 2
        for config in configs:
            xml = ET.parse(config).getroot()
            assert xml.findtext("Networking") == xml.findtext("ClipboardRedirection") == "Disable"
            src, dst = xml.findall("MappedFolders/MappedFolder")
            assert src.findtext("ReadOnly") == "true" and dst.findtext("ReadOnly") == "false"
            source = Path(src.findtext("HostFolder"))
            assert source == config.parent / "input"
            assert Path(dst.findtext("HostFolder")) == config.parent / "result"
            assert (source / "sandbox-guest.ps1").read_bytes() == (kit / "sandbox-guest.ps1").read_bytes()
            for line in lines:
                digest, name = line.split("  ")
                file = source / ("setup.exe" if name.endswith("-setup.exe") else "portable.exe")
                assert hashlib.sha256(file.read_bytes()).hexdigest() == digest
                assert digest.upper() in xml.findtext("LogonCommand/Command")
                assert line in (archive.parent / "SHA256SUMS.txt").read_text().splitlines()
        with next(kit.glob("*-setup.exe")).open("ab") as setup:
            setup.write(b"negative control")
        invoke(shells[0], b"Checksum mismatch")
        assert len(list(staging.glob("*/test.wsb"))) == len(shells)
        print("Verified offline mappings, both payload hashes and rejection of altered setup")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
