"""Generate the Windows release inventory from the locked, offline Cargo cache.

Run py scripts/release_notices.py after fetching dependencies. Use --check to
compare the existing notice file without modifying it.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib

from release_manifest import digest as file_digest


ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "dist/studio/THIRD-PARTY-NOTICES.txt"
LICENCES = ROOT / "compat/licences"
TARGET = "x86_64-pc-windows-msvc"
NOTICE = re.compile(
    r"^(?:licen[cs]e|notices?|copying|copyright|unlicense|authors|attributions?|third[ _-]party)(?:$|[ ._-])",
    re.IGNORECASE,
)


def dependencies(metadata):
    # Omit development-only dependencies but retain build and macro crates.
    graph = metadata["resolve"]
    nodes = {n["id"]: n for n in graph["nodes"]}
    pending = [graph["root"]]
    seen = set()
    while pending:
        key = pending.pop()
        if key in seen:
            continue
        seen.add(key)
        for dep in nodes[key]["deps"]:
            if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                pending.append(dep["pkg"])
    seen.remove(graph["root"])
    return sorted((p for p in metadata["packages"] if p["id"] in seen),
                  key=lambda p: (p["name"], p["version"], p["source"] or ""))


def notices(package):
    folder = Path(package["manifest_path"]).parent
    boundary = folder
    if (package["source"] or "").startswith("git+"):
        # Windows Git can materialise relative symlinks as plain text.
        boundary = next(d for d in (folder, *folder.parents) if (d / ".git").exists())
    files = {f.relative_to(folder).as_posix(): f for f in folder.rglob("*")
             if NOTICE.match(f.name) and f.is_file()}
    if package["license_file"]:
        files["Declared licence file"] = folder / package["license_file"]
    if not files and boundary != folder:
        files = {"Repository " + f.name: f for f in boundary.iterdir()
                 if NOTICE.match(f.name) and f.is_file()}
    if package["name"] == "gpui" and package["source"] is None:
        files["VENDOR.md"] = folder / "VENDOR.md"
    for label, file in sorted(files.items()):
        if not file.resolve().is_relative_to(boundary.resolve()):
            yield label, None
            continue
        body = file.read_text(encoding="utf-8-sig")
        if re.fullmatch(r"(?:\.\./)+[\w.-]+", body.strip()):
            actual = (file.parent / body.strip()).resolve()
            if not actual.is_relative_to(boundary.resolve()) or not actual.is_file():
                yield label, None
                continue
            body = actual.read_text(encoding="utf-8-sig")
        yield label, body.rstrip("\n") or None


def source_notices(folder, groups):
    """Load reviewed line ranges after comparing each source file to its locked archive."""
    seen = set()
    for span, names in groups.items():
        start, end = map(int, span.split("-"))
        for name in names:
            path = folder / name
            rust = name.startswith(("src/", "tests/")) and name.endswith(".rs")
            if (name in seen or not (rust or name == ".reuse/dep5")
                    or "\\" in name or any(part in ("", ".", "..") for part in name.split("/"))
                    or not path.resolve().is_relative_to(folder.resolve())):
                raise ValueError(f"Invalid source notice: {name}")
            seen.add(name)
            lines = path.read_text(encoding="utf-8").splitlines()
            if not 1 <= start <= end <= len(lines):
                raise ValueError(f"Invalid source range: {name}:{span}")
            yield f"{name}:{span}", "\n".join(lines[start - 1:end])


def check_archive(folder, archive, checksum, declared=None, sources=()):
    """Check both presence and bytes of every notice before trusting Cargo's extracted tree."""
    if file_digest(archive) != checksum:
        raise ValueError(f"Wrong Cargo archive hash: {archive.name}")
    targets = {"Cargo.toml", *sources}
    if declared:
        targets.add(Path(declared).resolve().relative_to(folder.resolve()).as_posix())
    extracted = {f.relative_to(folder).as_posix() for f in folder.rglob("*")
                 if NOTICE.match(f.name) and f.is_file()}
    archived = set()
    with tarfile.open(archive, "r|gz") as crate:
        for member in crate:
            if member.isdir() and member.name == folder.name:
                continue
            prefix = folder.name + "/"
            if not member.name.startswith(prefix):
                raise ValueError(f"Unexpected crate root: {member.name}")
            name = member.name[len(prefix):]
            if member.isdir() or (name not in targets and not NOTICE.match(Path(name).name)):
                continue
            file = folder / name
            if (not member.isfile() or name in archived or
                    not file.resolve().is_relative_to(folder.resolve()) or not file.is_file()
                    or file.read_bytes() != crate.extractfile(member).read()):
                raise ValueError(f"Unverified manifest or notice: {member.name}")
            archived.add(name)
    if archived != targets | extracted:
        raise ValueError(f"Notice inventory mismatch for {folder.name}: "
                         f"{sorted(archived ^ (targets | extracted))}")
    return len(archived - {"Cargo.toml"})


def verify_registry(packages, ranges=None):
    pending = dict(ranges or {})
    registry = "registry+https://github.com/rust-lang/crates.io-index"
    locked = {(p["name"], p["version"]): p["checksum"]
              for p in tomllib.loads((ROOT / "Cargo.lock").read_text("utf-8"))["package"]
              if p.get("source") == registry}
    checked = files = 0
    for pkg in packages:
        if not (pkg["source"] or "").startswith("registry+"):
            continue
        if pkg["source"] != registry:
            raise ValueError(f"Unrecognised registry for {pkg['name']}")
        folder = Path(pkg["manifest_path"]).parent
        key = pkg["name"], pkg["version"]
        if folder.name != "-".join(key):
            raise ValueError(f"Unexpected registry folder for {key}")
        archive = folder.parents[2] / "cache" / folder.parent.name / (folder.name + ".crate")
        groups = pending.pop(folder.name, {})
        sources = [name for names in groups.values() for name in names]
        files += check_archive(folder, archive, locked[key], pkg.get("license_file"), sources)
        checked += 1
    if pending:
        raise ValueError(f"Source notices need review after dependency change: {sorted(pending)}")
    return checked, files


def verify_git(packages):
    """Compare checkout notices, their link destinations and manifests to pinned Git blobs."""
    groups = {}
    for pkg in packages:
        if not (pkg["source"] or "").startswith("git+"):
            continue
        folder = Path(pkg["manifest_path"]).parent
        root = next(d for d in (folder, *folder.parents) if (d / ".git").exists())
        revision = pkg["source"].split("#")[-1]
        if not re.fullmatch("[0-9a-f]{40}", revision):
            raise ValueError(f"Missing Git revision for {pkg['name']}")
        groups.setdefault((root, revision), []).append(pkg)
    for (root, revision), group in groups.items():
        folders = {Path(pkg["manifest_path"]).parent for pkg in group}
        git = ["git", "-C", str(root)]
        if subprocess.check_output(git + ["rev-parse", "HEAD"]).decode().strip() != revision:
            raise ValueError(f"Wrong Git revision: {root.name}")
        tracked = subprocess.check_output(git + ["ls-tree", "-r", "-z", "--name-only",
                                                revision, "--", *sorted(str(f.relative_to(root)) for f in folders)])
        wanted = {str((f / "Cargo.toml").relative_to(root).as_posix()) for f in folders}
        wanted.update(path for path in tracked.decode().split("\0") if NOTICE.match(Path(path).name))
        wanted.update(file.relative_to(root).as_posix() for folder in folders for file in folder.rglob("*")
                      if NOTICE.match(file.name) and file.is_file())
        # notices() also reads explicitly declared files and, for crates
        # without their own notices, files from the repository root.
        for pkg in group:
            folder = Path(pkg["manifest_path"]).parent
            if pkg.get("license_file"):
                declared = (folder / pkg["license_file"]).resolve()
                wanted.add(declared.relative_to(root.resolve()).as_posix())
            elif not any(NOTICE.match(file.name) and file.is_file() for file in folder.rglob("*")):
                top = subprocess.check_output(git + ["ls-tree", "-z", revision])
                for record in top.decode().split("\0"):
                    meta, _, name = record.partition("\t")
                    if " blob " in meta and NOTICE.match(name):
                        wanted.add(name)
                wanted.update(file.name for file in root.iterdir() if NOTICE.match(file.name) and file.is_file())
        checked = set()
        while wanted:
            name = wanted.pop()
            if name in checked:
                continue
            checked.add(name)
            path = root / name
            if not path.resolve().is_relative_to(root.resolve()) or not path.is_file():
                raise ValueError(f"Missing or external Git source: {name}")
            blob = subprocess.check_output(git + ["cat-file", "blob", f"{revision}:{name}"])
            actual = path.readlink().as_posix().encode() if path.is_symlink() else path.read_bytes()
            if actual.replace(b"\r\n", b"\n") != blob.replace(b"\r\n", b"\n"):
                raise ValueError(f"Changed Git source: {name}")
            if re.fullmatch(rb"(?:\.\./)+[\w.-]+", blob.strip()):
                target = (path.parent / blob.strip().decode()).resolve()
                wanted.add(target.relative_to(root.resolve()).as_posix())


def supplements(packages):
    """Check pinned registry archives and supplemental files without fetching anything."""
    registry = "registry+https://github.com/rust-lang/crates.io-index"
    locked = {(p["name"], p["version"]): p["checksum"]
              for p in tomllib.loads((ROOT / "Cargo.lock").read_text("utf-8"))["package"]
              if p.get("source") == registry}
    graph = {(p["name"], p["version"]): p for p in packages if p["source"] == registry}
    verified = {}

    def archive(key, digest):
        if key not in graph or locked.get(key) != digest:
            raise ValueError(f"Supplement no longer matches Cargo.lock or Windows graph: {key}")
        if key not in verified:
            folder = Path(graph[key]["manifest_path"]).parent
            # Cargo unpacks registry/src/<index>/<crate>-<version> from registry/cache.
            path = folder.parents[2] / "cache" / folder.parent.name / (folder.name + ".crate")
            if file_digest(path) != digest:
                raise ValueError(f"Wrong Cargo archive hash: {path.name}")
            with tarfile.open(path) as crate:
                vcs = json.load(crate.extractfile(folder.name + "/.cargo_vcs_info.json"))
            verified[key] = path, vcs
        return verified[key]

    result = {}
    for row in json.loads((LICENCES / "manifest.json").read_text("utf-8")):
        key = (row["crate"], row["version"])
        file = (LICENCES / row["path"]).resolve()
        if not file.is_relative_to(LICENCES.resolve()):
            raise ValueError(f"Invalid supplemental path: {key}")
        raw = file.read_bytes()
        if not raw.strip() or sha256(raw).hexdigest() != row["sha256"]:
            raise ValueError(f"Wrong notice hash: {file.name} for {key}")
        # Keep pinned sources for optional targets. If the backend returns
        # to Windows the full archive and provenance checks apply again.
        if row.get("optional_backend") == "blade" and key not in graph:
            if locked.get(key) != row["crate_sha256"]:
                raise ValueError(f"Optional supplement no longer matches Cargo.lock: {key}")
            continue
        _, vcs = archive(key, row["crate_sha256"])
        revision = vcs["git"]["sha1"]
        if revision != row["revision"]:
            raise ValueError(f"Invalid supplemental revision: {key}")
        if key[0] == "sval_nested":
            root = ("sval", key[1])
            path, origin = archive(root, row["root_crate_sha256"])
            member = f"sval-{key[1]}/{file.name}"
            if (origin["git"]["sha1"] != revision or origin["path_in_vcs"] != ""
                    or vcs["path_in_vcs"] != "nested" or row["member"] != member
                    or row["url"] != f"https://static.crates.io/crates/sval/{path.name}"):
                raise ValueError(f"Wrong repository root for {key}")
            with tarfile.open(path) as crate:
                if crate.extractfile(member).read() != raw:
                    raise ValueError(f"Wrong archived notice: {member}")
        else:
            repo = graph[key]["repository"] or graph[key]["homepage"]
            slug = "/".join(repo.split("/")[3:5])
            upstream_path = row["path"].split("/", 1)[1]
            if row["url"] != f"https://raw.githubusercontent.com/{slug}/{revision}/{upstream_path}":
                raise ValueError(f"Wrong upstream source for {key}")
        result.setdefault(key, []).append((row, raw.decode("utf-8-sig").rstrip("\n")))
    return result


def author_names(package):
    """Manifest authors are evidence of authorship only. Omit contact addresses."""
    names = []
    for author in package.get("authors", []):
        name = " ".join(re.sub(r"<[^<>]*>", "", author).split())
        if name and "@" not in name and name not in names:
            names.append(name)
    return names


def generate(metadata):
    packages = dependencies(metadata)
    ranges = json.loads((LICENCES / "source-ranges.json").read_text("utf-8"))
    credits = json.loads((LICENCES / "credit-ranges.json").read_text("utf-8"))
    if ranges.keys() & credits.keys():
        raise ValueError("Keep each package's source ranges in a single manifest")
    verify_registry(packages, ranges | credits)
    verify_git(packages)
    supplemental = supplements(packages)
    texts, inventory, gaps = {}, [], []
    deferred = []
    # Append reviewed credits in manifest order. A new entry for a package
    # early in the alphabet must not renumber existing source references.
    by_package = {name: [] for name in credits}
    for pkg in packages:
        name = f"{pkg['name']} {pkg['version']}"
        source = pkg["source"] or "local compatibility code"
        if source.startswith("registry+"):
            source = f"https://crates.io/crates/{pkg['name']}/{pkg['version']}"
        inventory.extend(["", name, "  " + source, "  Cargo licence: " + (pkg["license"] or "unrecorded")])
        authors = author_names(pkg)
        if authors:
            inventory.append("  Cargo authors: " + ", ".join(authors))
        extra = supplemental.get((pkg["name"], pkg["version"]), [])
        available = bool(extra)
        for label, body in notices(pkg):
            if body is None:
                if any(row.get("member", "").endswith("/" + label) for row, _ in extra):
                    continue
                inventory.append(f"  {label} [unresolved file reference]")
                continue
            if Path(label).name.lower().startswith("attribution"):
                deferred.append((len(inventory), label, body))
                inventory.append("")
                continue
            number = texts.setdefault(body, len(texts) + 1)
            inventory.append(f"  {label} [T{number:03}]")
            if "/" not in label and label != "VENDOR.md":
                available = True
        for row, body in extra:
            number = texts.setdefault(body, len(texts) + 1)
            member = " · " + row["member"] if "member" in row else ""
            inventory.append(f"  Upstream [T{number:03}] {row['url']}{member}")
            inventory.append(f"  SHA-256 of source file {row['sha256']}")
        folder = Path(pkg["manifest_path"]).parent
        if (pkg["source"] or "").startswith("registry+"):
            for label, body in source_notices(folder, ranges.get(folder.name, {})):
                number = texts.setdefault(body, len(texts) + 1)
                inventory.append(f"  {label} [T{number:03}]")
            for label, body in source_notices(folder, credits.get(folder.name, {})):
                by_package[folder.name].append((len(inventory), label, body))
                inventory.append("")
        if not available or not pkg["license"]:
            gaps.append(f"- {name} ({pkg['license'] or 'no Cargo licence declared'})")

    # Keep existing text references stable when adding component credits.
    for entries in by_package.values():
        deferred.extend(entries)
    for index, label, body in deferred:
        number = texts.setdefault(body, len(texts) + 1)
        inventory[index] = f"  {label} [T{number:03}]"

    lines = [
        "vClothTool | Third-party notices", "",
        f"Windows {TARGET} | {len(packages)} dependencies | {len(texts)} distinct texts",
        "The default Cargo graph includes build tools and procedural macros.",
        "This inventory does not determine which code was linked or grant redistribution rights.",
        "Cargo authors are manifest credits. Copyright holders may differ.",
        "The listed terms come from Cargo metadata. Source packages can include additional",
        "texts for other targets or nested components. Identical texts share a reference.",
        f"Supplemental notices cover {len(supplemental)} packages at locked revisions.",
        "Some upstream files are short notices. See compat/licences/README.md for source gaps.",
        "",
        "Vendored components and other material", "",
        "GPUI 0.2.2 is locally modified, including Windows viewport and compositor timing changes.",
        "See the GPUI VENDOR.md entry for the pinned Zed revision and integration details.",
        "GPUI src/platform.rs includes work adapted from Microsoft Terminal",
        "https://github.com/microsoft/terminal/blob/1283c0f5b99a2961673249fa77c6b986efb5086c/src/renderer/atlas/dwrite.cpp",
        "Copyright (c) Microsoft Corporation. Licensed under the MIT license.",
        "The local stacksafe-macro 0.1.4 bridge re-exports upstream stacksafe-macro 1.0.3.",
        "src/preview.rs identifies legacy page and vertex declarations adapted from vweapons-core.",
        "The bundled freemode archive and motion dictionaries are outside the Cargo inventory.",
        "Their provenance and distribution permissions need separate review.",
        "",
        f"Manual review | {len(gaps)} dependencies missing top-level text or a licence declaration",
        "", *gaps, "", "Dependency inventory", *inventory, "", "Source texts",
    ]
    for body, number in texts.items():
        lines.extend(["", f"=== T{number:03} ===", "", body])
    return ("\n".join(lines) + "\n").encode("utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--offline",
         "--filter-platform", TARGET], cwd=ROOT))
    data = generate(metadata)
    for output in (OUTPUT, ROOT / "assets" / OUTPUT.name):
        if args.check:
            if not output.is_file() or output.read_bytes() != data:
                raise SystemExit("Release notices missing or stale. Run py scripts/release_notices.py")
        else:
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_bytes(data)
    print(OUTPUT.name, len(data), "bytes", "verified" if args.check else "written")


if __name__ == "__main__":
    main()
