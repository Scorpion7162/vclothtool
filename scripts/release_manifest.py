"""Publish versioned Windows files from a private staging folder."""
import hashlib
import os
from pathlib import Path
import re
import sys
import tempfile


def digest(path):
    sha = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(chunk)
    return sha.hexdigest()


def publish(output, *files):
    # All three producers (unsigned, signed and Sandbox) serialise updates
    # to the same ledger. Windows removes the lock even on process exit.
    lock = output / ".release-manifest.lock"
    flags = os.O_CREAT | os.O_EXCL | os.O_WRONLY | getattr(os, "O_TEMPORARY", 0)
    fd = os.open(lock, flags, 0o600)
    try:
        _publish(output, files)
    finally:
        os.close(fd)
        if os.name != "nt":
            lock.unlink()


def _publish(output, files):
    ledger = output / "SHA256SUMS.txt"
    previous = ledger.read_bytes() if ledger.exists() else b""
    recorded = {}
    for line in previous.decode("utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        match = re.fullmatch(r"([a-fA-F0-9]{64})  (.+)", line)
        if not match or match[2].casefold() in recorded:
            raise ValueError(f"Invalid or duplicate release checksum: {line}")
        recorded[match[2].casefold()] = (match[2], match[1].lower())

    additions = []
    pending = {}
    for source in files:
        target = output / source.name
        key = source.name.casefold()
        sha = digest(source)
        if key in recorded:
            if recorded[key] != (source.name, sha):
                raise ValueError(f"Conflicting checksum for {source.name}")
        else:
            additions.append(f"{sha}  {source.name}\n")
            recorded[key] = (source.name, sha)
        if target.exists():
            if digest(target) != sha:
                raise ValueError(f"Refusing to replace {source.name}")
        else:
            pending[target] = source

    with tempfile.TemporaryDirectory(dir=output) as tmp:
        updated = Path(tmp) / ledger.name
        if additions:
            with updated.open("xb") as stream:
                stream.write(previous)
                if previous and not previous.endswith(b"\n"):
                    stream.write(b"\n")
                stream.write("".join(additions).encode("utf-8"))
                stream.flush()
                os.fsync(stream.fileno())
        published = []
        try:
            for target, source in pending.items():
                # All sources are staged on the output volume. Windows rename
                # refuses a file placed at the destination after preflight.
                if os.name == "nt":
                    source.rename(target)
                else:
                    os.link(source, target)
                published.append(target)
            if additions:
                if (ledger.read_bytes() if ledger.exists() else b"") != previous:
                    raise RuntimeError("Release checksums changed during publication")
                os.replace(updated, ledger)
        except BaseException:
            for target in published:
                if target.exists() and digest(target) == recorded[target.name.casefold()][1]:
                    target.unlink()
            raise


if __name__ == "__main__":
    publish(*map(Path, sys.argv[1:]))
