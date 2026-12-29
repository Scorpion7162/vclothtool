"""Build a standalone Windows Sandbox test kit for the current Windows release."""
import hashlib
from pathlib import Path
import re
import tempfile
import zipfile

import release_assets
import release_manifest

SCRIPTS = Path(__file__).resolve().parent
RELEASE = SCRIPTS.parent / "dist/studio"


def check_notices(portable, notices):
    if not notices.strip() or portable.count(notices) != 1:
        raise ValueError("Sandbox notices differ from the embedded inventory")


def write_payload(out, path, notices):
    # Only the portable executable needs random access for embedded asset checks.
    # Bound the compressor's output buffer even for already compressed installers.
    chunk = 1024 * 1024
    with out.open(path.name, "w") as entry:
        if notices is not None:
            data = path.read_bytes()
            check_notices(data, notices)
            release_assets.check_payload(data)
            view = memoryview(data)
            for offset in range(0, len(data), chunk):
                entry.write(view[offset:offset + chunk])
            return hashlib.sha256(data).hexdigest()
        digest = hashlib.sha256()
        with path.open("rb") as source:
            while block := source.read(chunk):
                digest.update(block)
                entry.write(block)
        return digest.hexdigest()


def build():
    host = SCRIPTS / "test-sandbox.ps1"
    version = re.search(r"\$Version = '(\d+\.\d+\.\d+)'", host.read_text()).group(1)
    base = f"vclothtool-v{version}-windows-x64"
    manifest = (RELEASE / "SHA256SUMS.txt").read_text().splitlines()
    destination = RELEASE / f"{base}-sandbox.zip"
    if destination.exists():
        raise FileExistsError(destination)
    with tempfile.TemporaryDirectory(dir=RELEASE) as work:
        archive = Path(work) / destination.name
        checksums = []
        notices = (RELEASE / "THIRD-PARTY-NOTICES.txt").read_bytes()
        with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED, compresslevel=2) as out:
            for suffix in (".exe", "-setup.exe"):
                name = base + suffix
                digest = write_payload(out, RELEASE / name, notices if suffix == ".exe" else None)
                line = f"{digest}  {name}"
                if [s for s in manifest if s.endswith("  " + name)] != [line]:
                    raise ValueError(f"Missing, ambiguous or incorrect checksum for {name}")
                checksums.append(line)
            out.writestr("SHA256SUMS.txt", "\n".join(checksums) + "\n")
            out.writestr("THIRD-PARTY-NOTICES.txt", notices)
            for path in (host, SCRIPTS / "sandbox-guest.ps1"):
                out.write(path, path.name)
            out.write(SCRIPTS / "sandbox.md", "README.md")
        with zipfile.ZipFile(archive) as kit:
            if bad := kit.testzip():
                raise ValueError(f"Archive verification failed for {bad}")
        release_manifest.publish(RELEASE, archive)
    print(release_manifest.digest(destination), destination.name)


if __name__ == "__main__":
    build()
