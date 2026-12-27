"""Build or verify the offline Windows dependency review. Use Python 3.11+."""
import argparse
from collections import Counter, deque
from hashlib import sha256
import json
import re
import subprocess

import release_notices as inventory


REPORT = inventory.ROOT / "docs/dependency-licences.md"


def routes(metadata):
    """Prefer a normal path over a shorter path through a macro or build script."""
    graph = metadata["resolve"]
    names = {p["id"]: p["name"] for p in metadata["packages"]}
    macros = {p["id"] for p in metadata["packages"]
              if any("proc-macro" in t["kind"] for t in p["targets"])}
    nodes = {n["id"]: n for n in graph["nodes"]}
    paths = {}
    pending = deque([(graph["root"], False, ())])
    while pending:
        key, build, parents = pending.popleft()
        if (key, build) in paths:
            continue
        path = parents + (names[key],)
        paths[key, build] = path
        for dep in nodes[key]["deps"]:
            for edge in dep["dep_kinds"]:
                if edge["kind"] != "dev":
                    pending.append((dep["pkg"], build or edge["kind"] == "build"
                                    or dep["pkg"] in macros, path))
    return {key: ("Normal" if (key, False) in paths else "Build or macro",
                  paths.get((key, False), path)) for (key, _), path in paths.items()}


# Phrases locate relevant source texts for a human reader. A hit is never
# approval, and an absent alternative remains visible even for OR expressions.
MARKERS = {
    "MIT": ("permission is hereby granted", "the software is provided"),
    "MIT-0": ("permission is hereby granted", "the software is provided"),
    "Apache-2.0": ("apache license", "terms and conditions for use", "end of terms and conditions"),
    "BSD-2-Clause": ("redistribution and use in source and binary forms", "redistributions in binary form"),
    "BSD-3-Clause": ("redistribution and use in source and binary forms", "endorse or promote"),
    "0BSD": ("permission to use, copy, modify", "for any purpose", "warranties"),
    "BSL-1.0": ("boost software license", "permission is hereby granted", "the software is provided"),
    "CC0-1.0": ("cc0 1.0 universal", "waiver", "public license fallback"),
    "LLVM-exception": ("llvm exceptions", "combined software"),
    "GPL-3.0-or-later": ("gnu general public license", "version 3", "end of terms and conditions"),
    "Unicode-3.0": ("unicode license v3", "copyright and permission notice", "permission is hereby granted"),
    "Unlicense": ("free and unencumbered software", "public domain", "the software is provided"),
    "Zlib": ("origin of this software", "altered source versions", "this notice may not be removed"),
}


def evidence(expression, files):
    result = {}
    for term in re.findall(r"[a-zA-Z0-9.-]+", expression or ""):
        if term in {"AND", "OR", "WITH"}:
            continue
        hits = []
        for index, (label, text) in enumerate(files):
            if ("/" in label or label == "VENDOR.md" or
                    label.lower().startswith(("authors", "copyright", "attribution"))):
                continue
            body = " ".join(text.lower().split())
            if term not in MARKERS or not all(phrase in body for phrase in MARKERS[term]):
                continue
            # The AGPL mentions GPL v3 in its clauses. Match the actual
            # standalone heading and version, never a cross-reference.
            if term == "GPL-3.0-or-later" and not re.search(
                    r"(?im)^[ \t]*gnu general public license[ \t]*\r?\n\s*version 3\b", text):
                continue
            if term == "MIT-0" and "shall be included" in body:
                continue
            if term == "BSD-2-Clause" and "endorse or promote" in body:
                continue
            hits.append(index)
        result[term] = hits
    return result


def review(expression, files, unresolved=False):
    """Flag incomplete source evidence. Never infer a licence from a sibling crate."""
    issues = []
    if not expression:
        issues.append("Missing Cargo declaration")
        expression = ""
    if re.search(r"\b(?:A?GPL|LGPL|MPL|EPL)-", expression):
        issues.append("Review declared copyleft terms")
    if re.search(r"\b(?:WITH|AND)\b", expression):
        issues.append("Exception or combined terms")
    if unresolved:
        issues.append("Unresolved file reference")
    # Only licence material in top-level entries counts. Ignore author lists,
    # nested examples and vendor integration notes.
    terms = [" ".join(text.lower().split()) for label, text in files
             if "/" not in label and label != "VENDOR.md" and
             not label.lower().startswith(("authors", "copyright", "attribution"))]
    if not terms:
        issues.append("Missing top-level licence text")
        return issues
    if re.search(r"\bMIT\b(?!-0)", expression) and not any(
            "permission is hereby granted" in t and "the software is provided" in t
            for t in terms):
        issues.append("Check MIT text")
    if "Apache-2.0" in expression and not any(
            "apache license" in t and ("end of terms and conditions" in t or
                                       "accepting warranty or additional liability" in t)
            for t in terms):
        issues.append("Check Apache text")
    return issues


def has_mit_attribution(text):
    """Look for attribution before the grant, excluding the generic disclaimer."""
    prefix, grant, _ = " ".join(text.casefold().split()).partition("permission is hereby granted")
    if not grant:
        return False
    # A year alone or the unfilled template is not a holder name.
    for match in re.finditer(r"(?:\bcopyright\b|©)\s*(?:\(c\)|©)?\s*(.*)", prefix):
        tail = re.sub(r"^[\s\d.,\[\]–—-]+", "", match[1])
        if (tail and not re.search(r"(?:yyyy|<year>|\[year\]|name of copyright owner|<copyright holders?>)", tail)
                and not tail.startswith(("notice ", "holders be liable", "mit license"))):
            return True
    return False


def entries_with_evidence(packages, data):
    # Read exactly the same T references users receive in the packaged inventory.
    header, sources = data.decode("utf-8").split("\nSource texts\n", 1)
    entries = header.split("\nDependency inventory\n", 1)[1].strip().split("\n\n")
    parts = re.split(r"\n=== (T\d+) ===\n\n", sources)
    texts = dict(zip(parts[1::2], parts[2::2], strict=True))
    for pkg, entry in zip(packages, entries, strict=True):
        name = f"{pkg['name']} {pkg['version']}"
        if entry.splitlines()[0] != name:
            raise ValueError(f"Unexpected notice entry for {name}")
        sources = re.findall(r"^  (.+?) \[(T\d+)\]", entry, re.M)
        files = [(label, texts[ref]) for label, ref in sources]
        issues = review(pkg["license"], files, "[unresolved file reference]" in entry)
        matches = {}
        for term, hits in evidence(pkg["license"], files).items():
            matches[term] = list(dict.fromkeys(sources[i][1] for i in hits))
            if term == "MIT":
                unmatched = sorted({sources[i][1] for i in hits if not has_mit_attribution(files[i][1])})
                # This exact, archive-verified REUSE stanza supplies the holder
                # separately from half's generic grant. File credits, manifest
                # authors and notices from other versions cannot substitute.
                package_credit = name == "half 2.7.1" and pkg["license"] == "MIT OR Apache-2.0" and any(
                    label == ".reuse/dep5:1-7" and
                    re.search(r"(?m)^Files: \*\nCopyright: 2021 Kathryn Long <[^>\n]+>\nLicense: MIT OR Apache-2\.0$", body)
                    for label, body in files)
                if unmatched and not package_credit:
                    issues.append("Check MIT attribution in " + ", ".join(unmatched))
            if (not hits and "Missing top-level licence text" not in issues
                    and f"Check {term.split('-')[0]} text" not in issues):
                if term == "Apache-2.0" and any(
                        "accepting warranty or additional liability" in " ".join(t.lower().split())
                        for _, t in files):
                    issues.append("Apache text ends without closing marker")
                else:
                    issues.append(f"Check {term} text")
        yield pkg, name, entry, issues, matches


def attribution_index(data, pending):
    """Group identical grants without merging the package-specific reviews."""
    if not pending:
        return []
    locations = {}
    for line, text in enumerate(data.decode("utf-8").splitlines(), 1):
        if match := re.fullmatch(r"=== (T[0-9]+) ===", text):
            ref = match[1]
            if ref in locations:
                raise ValueError(f"Duplicate source heading {ref}")
            locations[ref] = line
    groups = {}
    for name, declaration, refs in pending:
        for ref in refs:
            groups.setdefault(ref, set()).add((name, declaration))
    lines = ["## MIT attribution by source text", "",
             f"{len(pending)} package reviews reference {len(groups)} distinct texts. "
             "The first column links to the exact grant in the notice inventory. "
             "Check each package separately, including packages that share a grant.", "",
             "| Text | Packages | Packages declaring MIT alone | Other declarations |",
             "|---|---:|---|---:|"]
    for ref, entries in sorted(groups.items(), key=lambda pair: (-len(pair[1]), pair[0])):
        if ref not in locations:
            raise ValueError(f"Missing source heading {ref}")
        only = sorted(name for name, declaration in entries if declaration == "MIT")
        other = len(entries) - len(only)
        link = f"[{ref}](../assets/THIRD-PARTY-NOTICES.txt#L{locations[ref]})"
        lines.append(f"| {link} | {len(entries)} | {', '.join(only) or '—'} | {other} |")
    return [*lines, ""]


def report(metadata, data):
    packages = inventory.dependencies(metadata)
    paths = routes(metadata)
    rows = []
    counts = Counter()
    pending = []
    missing = 0
    coverage = []
    inline = []
    for pkg, name, entry, issues, matches in entries_with_evidence(packages, data):
        credits = re.findall(r"^  (?:(?:src/|tests/|\.reuse/).+?:\d+-\d+|attributions?[^/\n]*) \[(T\d+)\]$", entry, re.M | re.I)
        if credits:
            inline.append(f"| {name} | {len(credits)} | {', '.join(dict.fromkeys(credits))} |")
        expression = pkg["license"]
        kind, path = paths[pkg["id"]]
        details = " · ".join(f"{term} {', '.join(refs) or '—'}" for term, refs in matches.items())
        coverage.append(f"| {name} | {expression or 'Undeclared'} | {details or '—'} |")
        counts[expression or "Undeclared", kind] += 1
        if issues:
            for issue in issues:
                if issue.startswith("Check MIT attribution in "):
                    pending.append((name, expression, issue.removeprefix("Check MIT attribution in ").split(", ")))
            missing += "Missing top-level licence text" in issues
            refs = ", ".join(dict.fromkeys(re.findall(r"\[(T\d+)\]", entry))) or "—"
            rows.append(f"| {name} | {expression or '—'} | {', '.join(issues)} | "
                        f"{refs} | {kind} · {' → '.join(path[:-1])} |")
    lines = [
        "# Windows dependency review", "",
        "Run `py -B scripts/licence_review.py --check` from the project root with a populated "
        "offline Cargo cache. Omit `--check` to refresh this document after reviewing notice changes. "
        "Use `--strict` to fail while the review queue contains entries.", "",
        f"Target `{inventory.TARGET}` covers {len(packages)} dependencies. "
        f"{len(rows)} require targeted review. "
        "The [notice inventory](../assets/THIRD-PARTY-NOTICES.txt) contains the source texts. "
        f"Its SHA-256 is `{sha256(data).hexdigest()}`.", "",
        *attribution_index(data, pending),
        "## Review queue", "",
        f"Of these packages, {len(pending)} need a check of the MIT credit and {missing} lack "
        "a top-level licence text. These checks flag documents for inspection.", "",
        "Normal means at least one path without a build dependency or procedural macro. "
        "The last column ends at the parent crate. The graph cannot establish which code "
        "was linked. Check the exact Cargo declaration alongside each referenced source. "
        "For example, the presence of several repository licences in a Zed crate does "
        "not select an alternative to its declared terms.", "",
        "| Package | Cargo declaration | Review | Text references | Path to parent |",
        "|---|---|---|---|---|", *rows, "",
        "## Declaration counts", "",
        "| Declaration | Normal | Build or macro only |", "|---|---:|---:|",
    ]
    for term in sorted({term for term, _ in counts}):
        lines.append(f"| {term} | {counts[term, 'Normal']} | {counts[term, 'Build or macro']} |")
    lines.extend(["", "## Scope", "",
        "The queue flags missing declarations, unresolved references, missing top-level texts, "
        "GPL-family, MPL and EPL declarations, combined terms and exceptions. It looks for "
        "common grant and disclaimer wording in MIT texts and the heading and closing sections "
        "in Apache texts. A short notice or an alternative licence can trigger a text check. "
        "GPL matches require a separate title and version line. The attribution check flags MIT "
        "texts without a copyright credit before the grant. The separate package-wide credit for half 2.7.1 comes from its locked REUSE file. Credits may exist elsewhere. "
        "Cargo author fields are not used as copyright credits. "
        "Review the actual wording and attribution for each applicable alternative. "
        "These checks do not validate full SPDX syntax, establish text completeness or "
        "grant redistribution rights.", "",
        "See [supplemental sources](../compat/licences/README.md) for provenance gaps. "
        "Review vendored edits, adapted code, character assets and animation dictionaries "
        "separately before distribution.", ""])
    lines.extend(["## Component credits and source notices", "",
        "These notices include attribution files and excerpts from locked registry packages. "
        "The [original ranges](../compat/licences/source-ranges.json) and "
        "[additional credits](../compat/licences/credit-ranges.json) identify each excerpt. "
        "A file notice does not replace a missing package declaration or top-level licence.", "",
        "| Package | Files | Notice references |", "|---|---:|---|", *inline, "",
        "## Source text matches", "",
        "The offline check compares registry manifests and notice files byte for byte with "
        "archives verified against Cargo.lock. Git manifests, notices and relative link targets "
        "are compared with the pinned commits after normalising line endings. Local dependencies use the checkout. "
        "Supplemental texts have separate provenance checks. Each reference below points to "
        "a top-level text with matching phrases in the inventory. A dash means no match. "
        "The table preserves alternatives, combined terms and exceptions for manual review. "
        "It does not select a licence or verify attribution.", "",
        "| Package | Cargo declaration | Matching inventory texts |", "|---|---|---|",
        *coverage, ""])
    return "\n".join(lines), len(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--offline",
         "--filter-platform", inventory.TARGET], cwd=inventory.ROOT))
    data = inventory.generate(metadata)
    for file in (inventory.OUTPUT, inventory.ROOT / "assets" / inventory.OUTPUT.name):
        if not file.is_file() or file.read_bytes() != data:
            raise SystemExit("Stale notices. Run py scripts/release_notices.py first.")
    body, count = report(metadata, data)
    if args.check:
        if not REPORT.is_file() or REPORT.read_text("utf-8") != body:
            raise SystemExit("Stale report. Run py scripts/licence_review.py.")
    else:
        REPORT.write_text(body, encoding="utf-8", newline="\n")
    print(f"{REPORT.name} - {count} dependencies queued for review")
    if args.strict and count:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
