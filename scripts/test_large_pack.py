"""Exercise managed storage through fresh MCP processes. Explicit scratch roots are retained."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from itertools import chain, islice
import json
from pathlib import Path
from string import ascii_lowercase
import subprocess
import tempfile
import time


PER_FOLDER = 20
LABELS = [*ascii_lowercase, *("a" + letter for letter in ascii_lowercase)]


def call(exe, tool, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=arguments))
    print(f"Starting {tool}", flush=True)
    start = time.perf_counter()
    run = subprocess.run([exe, "--mcp"], input=(json.dumps(request) + "\n").encode(),
                         capture_output=True, timeout=21600, check=True,
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)
                         | getattr(subprocess, "BELOW_NORMAL_PRIORITY_CLASS", 0))
    elapsed = time.perf_counter() - start
    print(f"{tool} took {elapsed:.2f}s", flush=True)
    reply = json.loads(run.stdout)
    assert reply.get("id") == 1 and "result" in reply, str(reply)[:500]
    result = reply["result"]
    text = result["content"][0]["text"]
    assert not result.get("isError"), text[:500]
    return json.loads(text)


def assets(i, textures):
    group, index = divmod(i, PER_FOLDER)
    return (f"group_{group:04d}", f"jbib_{index:03d}_u.ydd",
            [f"jbib_diff_{index:03d}_{label}_uni.ytd" for label in LABELS[:textures]])


def payload(i, filename):
    return f"fixture {i:06d} {filename}".encode()


def import_order(count, folder_first=False):
    # Loose files share gender, category and prefix. The scanner sorts by
    # drawable number before parent folder. Older fixtures used folder first.
    if folder_first:
        return range(count)
    return sorted(range(count), key=lambda i: (i % PER_FOLDER, f"group_{i // PER_FOLDER:04d}"))


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").digest()


def manifest_items(path):
    # Managed manifests are pretty-printed by serde_json. Decode one array element
    # at a time so millions of texture paths never accumulate in the Python heap.
    decoder = json.JSONDecoder()
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            if line.strip() == '"items": [':
                break
        else:
            raise ValueError(f"Missing managed items array in {path}")
        data = ""
        pos = 0
        while True:
            if len(data) - pos < 65536:
                data = data[pos:] + stream.read(262144)
                pos = 0
            while pos < len(data) and data[pos] in " ,\r\n\t":
                pos += 1
            if data.startswith("]", pos):
                return
            while True:
                try:
                    item, pos = decoder.raw_decode(data, pos)
                    break
                except json.JSONDecodeError:
                    extra = stream.read(262144)
                    if not extra or len(data) - pos > 1048576:
                        raise
                    data += extra
            yield item


def process(args, label, iterator, action):
    start = time.perf_counter()
    done = 0
    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        # Executor.map eagerly consumes its input before Python 3.14.
        while batch := list(islice(iterator, args.workers * 32)):
            for _ in pool.map(action, batch):
                done += 1
                if done % 1000 == 0 or done == args.models:
                    elapsed = time.perf_counter() - start
                    print(f"{label} {done}/{args.models} garments in {elapsed:.2f}s", flush=True)
    assert done == args.models


def check(args, folder, order, edited=False):
    # Reopen the whole project in a new process but only transfer one page over RPC.
    limit = min(args.models, 20)
    offset = 0 if edited else args.models - limit
    page = call(args.exe, "inspect_project", project=str(folder), offset=offset, limit=limit)["items"]
    assert len(page) == limit, len(page)
    items = manifest_items(folder / "pack.vcloth")
    managed = (folder / "pack.vcloth.assets").resolve(strict=True)

    def verify(entry):
        n, (i, item) = entry
        if offset <= n < offset + limit:
            reopened = page[n - offset]
            assert item["tags"] == reopened["tags"]
            assert folder / item["model"] == Path(reopened["model"])
            assert [folder / p for p in item["textures"]] == list(map(Path, reopened["textures"]))
        group, model, textures = assets(i, args.textures)
        assert (item["source_group"], item["index"]) == (group, i % PER_FOLDER), i
        assert item["tags"] == (["moved"] if edited and n == 0 else []), i
        if args.textures > 28:
            textures.sort(key=lambda name: (name.split("_")[3] in ("aa", "ab"), name))
        for key, name in zip([item["model"], *item["textures"]], [model, *textures], strict=True):
            relative = Path(key)
            path = folder / relative
            assert not relative.anchor and ".." not in relative.parts and path.is_relative_to(managed), (i, path)
            assert path.name == name, (i, path, name)
            assert path.read_bytes() == payload(i, name), (i, path)

    process(args, f"Checked {folder.name}", enumerate(zip(order, items, strict=True)), verify)


def exercise(args, root):
    source = args.source_root.resolve(strict=True) if args.source_root else root / "source"
    first = root / "first"
    second = root / "second"
    count = args.models
    print(f"Testing {count} garments and {count * args.textures} textures", flush=True)
    order = import_order(count, args.folder_first)
    revised = chain([order[-1]], order[:-1])
    if args.verify_only:
        check(args, root / "previous", order)
        check(args, second, revised, edited=True)
        print("Both retained revisions reopened and all asset bytes passed.", flush=True)
        return
    if args.resume_first:
        if not (first / "pack.vcloth").is_file():
            raise FileNotFoundError(first / "pack.vcloth")
        for output in (second, root / "previous"):
            if output.exists():
                raise FileExistsError(output)
        print("Resuming at first revision verification. Import skipped.", flush=True)
    else:
        for output in (first, second, root / "previous", root / "offline"):
            if output.exists():
                raise FileExistsError(output)
        if args.reuse_source:
            if not source.is_dir():
                raise FileNotFoundError(source)
        else:
            source.mkdir()
            def generate(i):
                group, model, textures = assets(i, args.textures)
                folder = source / group
                folder.mkdir(exist_ok=True)
                for name in (model, *textures):
                    (folder / name).write_bytes(payload(i, name))
            process(args, "Generated", reversed(range(count)), generate)
        imported = call(args.exe, "import_project", source=str(source), destination=str(first),
                        gender="male", addon=True)
        assert imported["count"] == count and not imported["warnings"], str(imported)[:500]
        if not args.reuse_source:
            source.rename(root / "offline")
    check(args, first, order)
    manifest = first / "pack.vcloth"
    original = digest(manifest)
    call(args.exe, "edit_project", project=str(manifest), destination=str(second),
         item=count - 1, tags=["moved"], move_to=0)
    assert digest(manifest) == original
    first.rename(root / "previous")
    check(args, second, revised, edited=True)
    print("Managed save, reopen, revision order and all asset bytes passed.", flush=True)


def main():
    if not __debug__:
        raise RuntimeError("Run verification with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--models", type=int, default=2000)
    parser.add_argument("--textures", type=int, default=1)
    parser.add_argument("--workers", type=int, choices=range(1, 33), default=1, metavar="1..32",
                        help="Parallel file generation and verification threads")
    parser.add_argument("--root", type=Path, help="Retain generated projects under this directory")
    parser.add_argument("--reuse-source", action="store_true", help="Leave existing ROOT/source untouched")
    parser.add_argument("--source-root", type=Path, help="Existing source directory to reuse")
    parser.add_argument("--resume-first", action="store_true",
                        help="Start with an existing ROOT/first project, checking every byte before editing")
    parser.add_argument("--verify-only", action="store_true",
                        help="Reopen and byte-check retained ROOT/previous and ROOT/second without writing revisions")
    parser.add_argument("--folder-first", action="store_true",
                        help="Expect the older folder-first layout when checking retained projects")
    args = parser.parse_args()
    if args.source_root and (not args.reuse_source or not args.root):
        parser.error("--source-root requires --reuse-source and --root")
    if args.source_root and args.root.resolve().is_relative_to(args.source_root.resolve()):
        parser.error("--root must not be inside --source-root")
    if args.folder_first and not (args.verify_only or args.resume_first):
        parser.error("--folder-first only applies to retained projects")
    if args.verify_only and (not args.root or args.resume_first or args.reuse_source):
        parser.error("--verify-only requires --root and cannot combine with resume or source reuse")
    if args.resume_first and (not args.root or args.reuse_source):
        parser.error("--resume-first requires --root and cannot combine with --reuse-source")
    if args.models < 1 or not 1 <= args.textures <= 52:
        parser.error("Expected a positive model count and 1 to 52 textures per model")
    args.exe = args.exe.resolve(strict=True)
    build = digest(args.exe)
    print(f"Executable {args.exe} SHA256 {build.hex()}", flush=True)
    print(f"Harness SHA256 {digest(Path(__file__)).hex()} · verification workers {args.workers}", flush=True)
    if args.root:
        if not args.verify_only:
            args.root.mkdir(parents=True, exist_ok=True)
        exercise(args, args.root.resolve(strict=True))
    elif args.reuse_source:
        parser.error("--reuse-source requires --root")
    else:
        with tempfile.TemporaryDirectory(prefix="vcloth pack ") as temp:
            exercise(args, Path(temp).resolve())
    assert digest(args.exe) == build, "Executable changed during the run"
    print(f"Verified executable SHA256 {build.hex()}", flush=True)


if __name__ == "__main__":
    main()
