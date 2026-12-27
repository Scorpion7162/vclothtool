# Supplemental dependency notices

These files preserve the upstream bytes for packages whose registry archives
lack a complete top-level notice or refer to files outside their directory.
Each manifest entry identifies its package and version, Cargo archive checksum,
source revision, exact URL, saved path and SHA-256 digest.

Run `py scripts/release_notices.py --check` with Python 3.11 or later and a
populated Cargo cache. Generation works offline. To refresh a package, verify
the archive against Cargo.lock, read its repository and .cargo_vcs_info.json,
then save the notice at that exact revision without changing line endings.
Review all manifest and generated changes before distributing a new build.

The two sval_nested entries point into the locked sval archive. Both packages
record the same commit and their respective subdirectory and repository root.
The member field identifies the original file inside the archive.

The Windows build uses Direct3D. Entries marked `optional_backend` for Blade
are retained for other targets. When absent from the Windows graph, the
generator checks their locked crate checksums and saved notice digests.
If present, they also undergo archive and source verification and are included
in the inventory.

Some upstream files contain short notices. The gpu-alloc and lyon Apache files
and the zune-image LICENSE.md are examples. This collection records available
material and does not establish redistribution permission.

The credit ranges include the package-wide REUSE notice for half 2.7.1
and individual source notices from serde_json, serde_json_lenient, siphasher
and flume. The flume test files are listed separately from production code.
Only the matching REUSE package, version, licence and all-files stanza
supply the separate attribution for the half entry.

The inventory lists Cargo author names where available, omitting email addresses.
These names describe manifest authorship only. Review copyright credits independently.
SeaHash 4.1.0 was removed from the GPUI clipboard implementation in 0.1.81.
The source gap in older releases remains unresolved.

## Source file notices

The [original ranges](source-ranges.json) and [additional credits](credit-ranges.json) use one-based inclusive line numbers
in the exact package version shown. The generator compares the source files
with the locked registry archive before including the selected lines. Recheck
the ranges when upgrading the dependency. Repeated text shares a reference.

The initial selection covers Rust files under src with binary redistribution
conditions, common MIT grants or explicit permission to copy and modify,
plus the CORE-MATH credit in libm. This includes optional and test modules.
Other wording, native code and files outside src still need separate review.

The generator appends component attribution files and the additional credits
after the original texts to preserve existing references. Put all ranges for
a package in one manifest. The additional ranges cover the JPEG transform and
documentation macro in image and the three Rust module headers in lazy_static.
The glam attribution file identifies third-party maths code. These component
credits leave the package-level MIT attribution checks open.

## Unresolved sources

- convert_case 0.4.0 has a pinned revision but no
  verified upstream licence file in this collection.
- mac 0.1.1 has no revision metadata in its registry archive.
- The local stacksafe-macro 0.1.4 bridge has no declared licence. The
  upstream 1.0.3 package has a separate entry.

## Build evidence

The [Windows release report](../../docs/release-dependencies.md) separates
the dependency graph from the libraries recorded in a particular binary.
For the release build, run these commands at the project root in PowerShell 7.
Use the same workspace path throughout. Save the build messages and the matching
PDB privately before rebuilding. They can contain local paths.

```powershell
cargo build --release --locked --offline --message-format=json > target/release-messages.jsonl
Copy-Item -LiteralPath target/release/vclothtool.pdb -Destination target/release-symbols.pdb
```

After packaging and updating the local checksums, generate the evidence.
This refreshes the local downloads `dist/vClothTool-latest.exe` and
`dist/vClothTool-setup.exe` from the checksummed portable and installer pair.
Older copies are retained under `dist/previous-downloads` by SHA-256.
Verification with `--check` rejects a missing or stale download and leaves files alone.
Add `--check` to verify it again without writing the report.

```powershell
py -B scripts/release_evidence.py --messages target/release-messages.jsonl --pdb target/release-symbols.pdb
```

The verifier reads the release records and runs offline Cargo metadata.
It checks the embedded inventory, executable checksum, symbol identity and
Rust archive names. Keep the logs from the exact build. A truncated log
can omit crates that have no module records. Do not infer licence exemptions
from missing symbols or use this report to prune the packaged notices.
