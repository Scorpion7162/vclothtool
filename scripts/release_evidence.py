"""Match the default Windows release, its linker records and the offline notice inventory."""
import argparse
from collections import Counter, defaultdict
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import tempfile
import struct
import subprocess
import tarfile
import tomllib

import licence_review as audit
import release_notices as inventory
import release_assets
from release_manifest import digest


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def pdb_libraries(data, exe):
    """Read MSF 7 stream 1 (identity) and DBI module records in stream 3."""
    require(data.startswith(b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0"), "Expected an MSF 7 PDB")
    block, _, count, size, _, root = struct.unpack_from("<6I", data, 32)
    require(block in (512, 1024, 2048, 4096) and count * block == len(data),
            "Invalid PDB page table")

    def pages(n):
        return (n + block - 1) // block

    def read(table, offset, length):
        require(length <= len(data) and offset + 4 * pages(length) <= len(table),
                "Invalid PDB stream size")
        indices = struct.unpack_from(f"<{pages(length)}I", table, offset)
        require(all(i < count for i in indices), "Invalid PDB block")
        return b"".join(data[i*block:(i+1)*block] for i in indices)[:length]

    directory = read(data, root * block, size)
    streams, = struct.unpack_from("<I", directory)
    require(4 <= streams <= len(directory) // 4 - 1, "Missing PDB streams")
    sizes = struct.unpack_from("<4I", directory, 4)
    pos = 4 + 4 * streams
    sections = {}
    for index, length in enumerate(sizes):
        if length == 0xffffffff:
            continue
        if index in (1, 3):
            sections[index] = read(directory, pos, length)
        pos += pages(length) * 4
    info, dbi = sections.get(1, b""), sections.get(3, b"")
    require(len(info) >= 28 and len(dbi) >= 64 and info[8:12] == dbi[8:12],
            "Inconsistent PDB identity")
    require(exe.count(b"RSDS" + info[12:28] + info[8:12]) == 1, "Executable and PDB differ")
    size, = struct.unpack_from("<I", dbi, 24)
    require(0 < size <= len(dbi) - 64, "Invalid DBI module list")
    modules = dbi[64:64+size]
    pos = 0
    libraries = set()
    while pos < size:
        # A module header is followed by module and object names, then alignment.
        start = modules.index(b"\0", pos + 64) + 1
        end = modules.index(b"\0", start)
        library = modules[start:end].replace(b"\\", b"/").split(b"/")[-1]
        if library.endswith(b".rlib"):
            libraries.add(library.decode("ascii"))
        pos = (end + 4) & ~3
    require(pos == size and libraries, "Missing or malformed Rust library records")
    return libraries


def gpui_features(messages):
    """Read actual compilation flags, since metadata can unify other target features."""
    groups = {tuple(sorted(msg["features"])) for msg in messages
              if msg["reason"] == "compiler-artifact" and msg["target"]["name"] == "gpui"
              and msg["target"]["kind"] == ["lib"]}
    require(len(groups) == 1, "Missing or conflicting GPUI compilation records")
    return next(iter(groups))


def classify(metadata, messages, libraries):
    require(messages and messages[-1] == {"reason": "build-finished", "success": True}, "Incomplete build")
    root = metadata["resolve"]["root"]
    known = {p["id"] for p in inventory.dependencies(metadata)}
    built = set()
    owners = {}
    binary = None
    for msg in messages:
        if msg["reason"] != "compiler-artifact":
            continue
        key = msg["package_id"]
        if key == root:
            if msg["target"]["kind"] == ["bin"] and msg["target"]["name"] == "vclothtool":
                binary = msg["executable"]
            continue
        require(key in known, f"Built dependency missing from Windows inventory: {key}")
        built.add(key)
        for file in msg["filenames"]:
            name = Path(file).name
            if name.endswith(".rlib"):
                require(owners.setdefault(name, key) == key, f"Ambiguous library: {name}")
    require(binary and Path(binary).name.lower() == "vclothtool.exe", "Missing release executable")
    records = defaultdict(list)
    for name in sorted(libraries & owners.keys()):
        records[owners[name]].append(name)
    require(records, "No matching Cargo libraries")
    # Standard library archives are outside Cargo. A partial or stale log
    # must not silently classify application archives as toolchain libraries.
    missing = sorted(libraries - owners.keys())
    unknown = [name for name in missing if not re.fullmatch(
        r"lib(?:std|std_detect|core|alloc|panic_unwind|panic_abort|compiler_builtins|hashbrown|rustc_demangle|unwind)-[0-9a-f]{16}\.rlib", name)]
    require(not unknown, f"Unmatched linker archives: {unknown}")
    return built, records, missing


def source_gap(pkg, locked):
    """Use archive contents rather than the mutable extracted directory."""
    if not pkg["source"]:
        return "Local source", "—"
    folder = Path(pkg["manifest_path"]).parent
    key = (pkg["name"], pkg["version"], pkg["source"])
    if key not in locked:
        return "No registry archive", "—"
    archive = folder.parents[2] / "cache" / folder.parent.name / (folder.name + ".crate")
    checksum = digest(archive)
    require(checksum == locked[key], f"Archive differs from Cargo.lock: {archive.name}")
    with tarfile.open(archive) as source:
        names = set(source.getnames())
        vcs = folder.name + "/.cargo_vcs_info.json"
        revision = (json.load(source.extractfile(vcs))["git"]["sha1"]
                    if vcs in names else "Not recorded")
        manifest = tomllib.loads(source.extractfile(folder.name + "/Cargo.toml").read().decode())
        require(manifest["package"].get("license") == pkg["license"],
                f"Archive licence declaration mismatch: {folder.name}")
    return revision, checksum


def render(metadata, messages, exe, pdb, notices, *, exe_digest=None):
    release_assets.check_payload(exe)
    libraries = pdb_libraries(pdb, exe)
    built, records, other = classify(metadata, messages, libraries)
    packages = inventory.dependencies(metadata)
    routes = audit.routes(metadata)
    rows, flagged, gaps = [], [], []
    authors = linked_gaps = 0
    lock = tomllib.loads((inventory.ROOT / "Cargo.lock").read_text("utf-8"))
    locked = {(p["name"], p["version"], p["source"]): p["checksum"]
              for p in lock["package"] if "checksum" in p}
    counts = Counter()
    for pkg, name, entry, issues, _ in audit.entries_with_evidence(packages, notices):
        key = pkg["id"]
        kind = routes[key][0]
        evidence = ("PDB module" if key in records else "Cargo only" if key in built
                    else "Metadata only")
        counts[evidence, kind] += 1
        refs = ", ".join(dict.fromkeys(re.findall(r"\[(T\d+)\]", entry))) or "—"
        authors += bool(inventory.author_names(pkg))
        if "Missing top-level licence text" in issues:
            linked_gaps += int(key in records)
            revision, checksum = source_gap(pkg, locked)
            gaps.append(f"| {name} | {pkg['license'] or 'Undeclared'} | {revision} | {checksum} |")
        if issues:
            flagged.append(f"| {name} | {kind} | {evidence} | {refs} | {', '.join(issues)} |")
        names = ", ".join(f"`{f}`" for f in records.get(key, [])) or "—"
        rows.append(f"| {name} | {kind} | {evidence} | {refs} | {names} |")
    lines = [
        "# Windows release dependency evidence", "",
        f"Executable SHA-256 `{exe_digest or sha256(exe).hexdigest()}`", "",
        f"Notice SHA-256 `{sha256(notices).hexdigest()}`", "",
        f"Cargo emitted artefacts for {len(built)} of {len(packages)} dependencies. "
        f"The matching Windows PDB names Rust archives from {len(records)} packages.", "",
        f"The packaged inventory includes Cargo author names for {authors} packages. "
        f"Of {len(gaps)} packages missing top-level licence texts, {linked_gaps} have PDB module records. "
        "Manifest authorship alone does not identify copyright holders.", "",
        "GPUI library features recorded by Cargo are "
        + ", ".join(f"`{flag}`" for flag in gpui_features(messages)) + ".", "",
        "PDB module means a linker module references the exact Cargo archive filename. "
        "Cargo only includes builds with no such record. Metadata only covers other resolved packages. "
        "Inlining, generated code, native libraries and embedded assets can be missing from these records. "
        "Keep the entire [review queue](dependency-licences.md) and all [notices](../assets/THIRD-PARTY-NOTICES.txt).", "",
        "| Evidence | Normal path | Build or macro only |", "|---|---:|---:|",
        *[f"| {e} | {counts[e, 'Normal']} | {counts[e, 'Build or macro']} |"
          for e in ("PDB module", "Cargo only", "Metadata only")], "",
        "## Embedded character and motion files", "",
        "Each file matches the private reference and occurs once in the executable. "
        "The YCD files match the supplied dictionaries. Redistribution permission is unverified.", "",
        "| File | SHA-256 |", "|---|---|",
        *[f"| {name} | {digest} |" for name, digest in release_assets.EXPECTED.items()], "",
        "## Open reviews", "",
        "| Package | Route | Evidence | Notices | Review |", "|---|---|---|---|---|",
        *flagged, "", "## Missing top-level source texts", "",
        "Registry checksums match Cargo.lock. Revisions come from the original crate archives. "
        "See the [source gaps](../compat/licences/README.md#unresolved-sources) before adding supplements.", "",
        "| Package | Declaration | Revision | Registry archive SHA-256 |", "|---|---|---|---|",
        *gaps, "", "## Rust archives outside the Cargo package list", "",
        *[f"- `{name}`" for name in other], "", "## All dependencies", "",
        "| Package | Route | Evidence | Notices | Archive |", "|---|---|---|---|---|",
        *rows, ""]
    return "\n".join(lines)


def sync_downloads(studio, name, checks, *, check):
    """Expose the verified portable and installer together. Preserve older local copies."""
    dist = studio.parent
    setup = name.removesuffix(".exe") + "-setup.exe"
    pending = []
    for filename, alias in ((name, "vClothTool-latest.exe"), (setup, "vClothTool-setup.exe")):
        source = studio / filename
        expected = digest(source)
        rows = [line for line in checks if line[66:].casefold() == filename.casefold()]
        require(rows == [f"{expected}  {filename}"], f"Invalid release checksum for {filename}")
        target = dist / alias
        require(not target.is_symlink(), f"Unexpected download link {alias}")
        old = digest(target) if target.exists() else None
        if old != expected:
            require(not check, f"Missing or stale download {alias}")
            pending.append((target, source, expected, old))
    if not pending:
        return

    with tempfile.TemporaryDirectory(dir=dist) as folder:
        staged = Path(folder)
        prior = {}
        for target, source, expected, old in pending:
            candidate = staged / target.name
            shutil.copyfile(source, candidate)
            require(digest(candidate) == expected, f"Changed release {source.name}")
            if old:
                archive = dist / "previous-downloads" / old / target.name
                archive.parent.mkdir(parents=True, exist_ok=True)
                if not archive.exists():
                    backup = staged / (target.name + ".old")
                    shutil.copyfile(target, backup)
                    require(digest(backup) == old, f"Changed download {target.name}")
                    backup.rename(archive)
                require(digest(archive) == old, f"Invalid prior copy of {target.name}")
                prior[target] = archive
        published = []
        try:
            for target, _, expected, old in pending:
                require((digest(target) if target.exists() else None) == old,
                        f"Changed download {target.name}")
                (staged / target.name).replace(target)
                published.append((target, expected))
        except BaseException:
            for target, expected in reversed(published):
                if target.exists() and digest(target) == expected:
                    if target in prior:
                        restore = staged / target.name
                        shutil.copyfile(prior[target], restore)
                        restore.replace(target)
                    else:
                        target.unlink()
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--messages", type=Path, required=True,
                        help="JSON Lines captured from cargo build --release --message-format=json")
    parser.add_argument("--pdb", type=Path, required=True, help="PDB saved alongside that build")
    args = parser.parse_args()
    root = inventory.ROOT
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--format-version", "1",
         "--filter-platform", inventory.TARGET], cwd=Path.cwd()))
    notices = inventory.generate(metadata)
    for file in (inventory.OUTPUT, root / "assets" / inventory.OUTPUT.name):
        require(file.read_bytes() == notices, f"Stale notices in {file}")
    with args.messages.open("rb") as stream:
        messages = [json.loads(line) for line in stream]
    exe = (root / "dist/vClothTool.exe").read_bytes()
    require(notices in exe, "Packaged inventory differs from source")
    version = next(p["version"] for p in metadata["packages"] if p["id"] == metadata["resolve"]["root"])
    name = f"vclothtool-v{version}-windows-x64.exe"
    # Keep byte-for-byte verification without holding a second full executable.
    with (inventory.OUTPUT.parent / name).open("rb") as stream:
        chunk = 1024 * 1024
        for offset in range(0, len(exe), chunk):
            require(stream.read(chunk) == exe[offset:offset + chunk], "Wrong release version")
        require(not stream.read(1), "Wrong release version")
    checks = (inventory.OUTPUT.parent / "SHA256SUMS.txt").read_text().splitlines()
    exe_digest = sha256(exe).hexdigest()
    require(f"{exe_digest}  {name}" in checks, "Release checksum mismatch")
    body = render(metadata, messages, exe, args.pdb.read_bytes(), notices, exe_digest=exe_digest)
    sync_downloads(inventory.OUTPUT.parent, name, checks, check=args.check)
    output = root / "docs/release-dependencies.md"
    if args.check:
        require(output.read_text("utf-8") == body, "Stale release evidence")
    else:
        output.write_text(body, encoding="utf-8", newline="\n")
    print("\n".join(body.splitlines()[:7]))


if __name__ == "__main__":
    main()
