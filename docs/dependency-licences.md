# Windows dependency review

Run `py -B scripts/licence_review.py --check` from the project root with a populated offline Cargo cache. Omit `--check` to refresh this document after reviewing notice changes. Use `--strict` to fail while the review queue contains entries.

Target `x86_64-pc-windows-msvc` covers 432 dependencies. 104 require targeted review. The [notice inventory](../assets/THIRD-PARTY-NOTICES.txt) contains the source texts. Its SHA-256 is `ddfb0a00480813326df1c683cf355c73d6d552e9fa65b1f2b5edcb7126f7bbc0`.

## MIT attribution by source text

83 package reviews reference 10 distinct texts. The first column links to the exact grant in the notice inventory. Check each package separately, including packages that share a grant.

| Text | Packages | Packages declaring MIT alone | Other declarations |
|---|---:|---|---:|
| [T003](../assets/THIRD-PARTY-NOTICES.txt#L3610) | 67 | zmij 1.0.23 | 66 |
| [T058](../assets/THIRD-PARTY-NOTICES.txt#L6744) | 5 | — | 5 |
| [T079](../assets/THIRD-PARTY-NOTICES.txt#L7644) | 3 | — | 3 |
| [T067](../assets/THIRD-PARTY-NOTICES.txt#L7211) | 2 | — | 2 |
| [T070](../assets/THIRD-PARTY-NOTICES.txt#L7287) | 1 | — | 1 |
| [T116](../assets/THIRD-PARTY-NOTICES.txt#L10016) | 1 | — | 1 |
| [T123](../assets/THIRD-PARTY-NOTICES.txt#L10548) | 1 | libm 0.2.16 | 0 |
| [T167](../assets/THIRD-PARTY-NOTICES.txt#L12265) | 1 | — | 1 |
| [T233](../assets/THIRD-PARTY-NOTICES.txt#L15536) | 1 | — | 1 |
| [T286](../assets/THIRD-PARTY-NOTICES.txt#L17516) | 1 | winnow 1.0.5 | 0 |

## Review queue

Of these packages, 83 need a check of the MIT credit and 3 lack a top-level licence text. These checks flag documents for inspection.

Normal means at least one path without a build dependency or procedural macro. The last column ends at the parent crate. The graph cannot establish which code was linked. Check the exact Cargo declaration alongside each referenced source. For example, the presence of several repository licences in a Zed crate does not select an alternative to its declared terms.

| Package | Cargo declaration | Review | Text references | Path to parent |
|---|---|---|---|---|
| adler2 2.0.1 | 0BSD OR MIT OR Apache-2.0 | Check MIT attribution in T003 | T001, T002, T003 | Normal · vclothtool → flate2 → miniz_oxide |
| anyhow 1.0.105 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool |
| ar_archive_writer 0.5.5 | Apache-2.0 WITH LLVM-exception | Exception or combined terms | T011, T314 | Build or macro · vclothtool → gpui → stacksafe → stacker → psm |
| async-channel 1.9.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → http_client → async-tar → async-std |
| async-channel 2.5.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol |
| async-executor 1.14.1 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol |
| async-fs 2.2.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → http_client |
| async-global-executor 2.4.1 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → http_client → async-tar → async-std |
| async-io 2.6.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol |
| async-lock 3.5.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol |
| async-net 2.0.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol |
| async-process 2.5.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol |
| async-std 1.13.2 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → http_client → async-tar |
| async-task 4.7.1 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui |
| atomic-waker 1.1.2 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003, T022 | Normal · vclothtool → gpui → smol → blocking → piper |
| blocking 1.7.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol |
| concurrent-queue 2.5.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol → async-channel |
| convert_case 0.4.0 | MIT | Missing top-level licence text | — | Build or macro · vclothtool → gpui → derive_more |
| ctor 0.4.3 | Apache-2.0 OR MIT | Check MIT attribution in T058 | T057, T058 | Normal · vclothtool → gpui |
| ctor-proc-macro 0.0.6 | Apache-2.0 OR MIT | Check MIT attribution in T058 | T057, T058 | Build or macro · vclothtool → gpui → ctor |
| dirs 4.0.0 | MIT OR Apache-2.0 | Apache text ends without closing marker | T064, T065 | Normal · vclothtool → gpui → util |
| dirs-sys 0.3.7 | MIT OR Apache-2.0 | Apache text ends without closing marker | T064, T065 | Normal · vclothtool → gpui → util → dirs |
| displaydoc 0.2.7 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T007, T003 | Build or macro · vclothtool → gpui → http_client → url → idna → idna_adapter → icu_properties |
| dtor 0.0.6 | Apache-2.0 OR MIT | Check MIT attribution in T058 | T057, T058 | Normal · vclothtool → gpui → ctor |
| dtor-proc-macro 0.0.5 | Apache-2.0 OR MIT | Check MIT attribution in T058 | T057, T058 | Build or macro · vclothtool → gpui → ctor → dtor |
| dunce 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | Check Apache text, Check MIT-0 text | T066 | Normal · vclothtool → gpui → util |
| dyn-clone 1.0.20 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui → schemars |
| either 1.19.0 | MIT OR Apache-2.0 | Check MIT attribution in T067 | T007, T067 | Normal · vclothtool → rayon |
| equivalent 1.0.3 | Apache-2.0 OR MIT | Check MIT attribution in T070 | T007, T070 | Normal · vclothtool → serde_json → indexmap |
| erased-serde 0.4.11 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui → log → value-bag → value-bag-serde1 |
| etagere 0.2.15 | MIT/Apache-2.0 | Check Apache text | T072, T073 | Normal · vclothtool → gpui |
| event-listener 2.5.3 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → http_client → async-tar → async-std → async-channel |
| event-listener 5.4.2 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol → async-lock |
| event-listener-strategy 0.5.4 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol → async-channel |
| fastrand 1.9.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → util → futures-lite |
| fastrand 2.5.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → tempfile |
| fdeflate 0.3.7 | MIT OR Apache-2.0 | Check MIT attribution in T079 | T078, T079 | Normal · vclothtool → image → png |
| flume 0.11.1 | Apache-2.0/MIT | Check MIT attribution in T003 | T085, T003, T311, T312 | Normal · vclothtool → gpui → scheduler |
| futures-lite 1.13.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003, T022 | Normal · vclothtool → gpui → util |
| futures-lite 2.6.1 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003, T022 | Normal · vclothtool → gpui → smol |
| glam 0.30.10 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T303, T100, T003 | Normal · vclothtool |
| home 0.5.12 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T002, T003 | Normal · vclothtool → gpui → util → which |
| image 0.25.10 | MIT OR Apache-2.0 | Check MIT attribution in T079 | T078, T079, T304, T305 | Normal · vclothtool |
| image-webp 0.2.4 | MIT OR Apache-2.0 | Check MIT attribution in T079 | T078, T079 | Normal · vclothtool → image |
| indexmap 2.14.2 | Apache-2.0 OR MIT | Check MIT attribution in T116 | T007, T116 | Normal · vclothtool → serde_json |
| inventory 0.3.25 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui |
| itertools 0.14.0 | MIT OR Apache-2.0 | Check MIT attribution in T067 | T007, T067, T313 | Normal · vclothtool → gpui |
| itoa 1.0.19 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → serde_json |
| lazy_static 1.5.1 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T007, T003, T306 | Normal · vclothtool → gpui → sum_tree → ztracing → tracing-subscriber → sharded-slab |
| libm 0.2.16 | MIT | Check MIT attribution in T123 | T123, T124, T125, T126, T127, T128, T129, T130, T131, T132, T133, T134, T135 | Normal · vclothtool → pnblock |
| lyon 1.0.19 | MIT OR Apache-2.0 | Check Apache text | T137, T138 | Normal · vclothtool → gpui |
| lyon_algorithms 1.0.22 | MIT OR Apache-2.0 | Check Apache text | T137, T138 | Normal · vclothtool → gpui → lyon |
| lyon_geom 1.0.20 | MIT OR Apache-2.0 | Check Apache text | T137, T138 | Normal · vclothtool → gpui → lyon → lyon_algorithms → lyon_path |
| lyon_path 1.0.19 | MIT OR Apache-2.0 | Check Apache text | T137, T138 | Normal · vclothtool → gpui → lyon → lyon_algorithms |
| lyon_tessellation 1.0.23 | MIT OR Apache-2.0 | Check Apache text | T137, T138, T139 | Normal · vclothtool → gpui → lyon |
| mac 0.1.1 | MIT/Apache-2.0 | Missing top-level licence text | — | Normal · vclothtool → gpui → util → tendril |
| ntapi 0.4.3 | Apache-2.0 OR MIT | Check MIT attribution in T167 | T166, T167 | Normal · vclothtool → gpui → zed-scap → sysinfo |
| once_cell 1.21.4 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → tempfile |
| parking 2.2.1 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003, T171 | Normal · vclothtool → gpui |
| paste 1.0.15 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → image → ravif → rav1e |
| pastey 0.1.1 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → image → ravif → rav1e → av-scenechange |
| pin-project 1.2.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T078, T003 | Normal · vclothtool → gpui |
| pin-project-internal 1.2.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T078, T003 | Build or macro · vclothtool → gpui → pin-project |
| pin-project-lite 0.2.18 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T078, T003 | Normal · vclothtool → gpui → futures → futures-util |
| piper 0.2.5 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol → blocking |
| polling 3.11.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui → smol → async-io |
| proc-macro2 1.0.107 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → bytemuck → bytemuck_derive |
| quote 1.0.47 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → bytemuck → bytemuck_derive |
| ref-cast 1.0.27 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui → schemars |
| ref-cast-impl 1.0.27 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → gpui → schemars → ref-cast |
| rustc-hash 2.1.3 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui → collections |
| rustix 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Exception or combined terms, Check MIT attribution in T003 | T207, T007, T208, T003 | Normal · vclothtool → gpui → smol → async-io |
| rustversion 1.0.23 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → image → ravif → rav1e → wasm-bindgen |
| semver 1.0.28 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui |
| serde 1.0.229 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool |
| serde_core 1.0.229 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → serde |
| serde_derive 1.0.229 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → serde |
| serde_derive_internals 0.30.0 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → gpui → schemars → schemars_derive |
| serde_json 1.0.154 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003, T308 | Normal · vclothtool |
| serde_json_lenient 0.2.4 | MIT/Apache-2.0 | Check MIT attribution in T003 | T010, T003, T308 | Normal · vclothtool → gpui → util |
| shlex 1.3.0 | MIT OR Apache-2.0 | Check Apache text | T225, T226 | Normal · vclothtool → gpui → util |
| shlex 2.0.1 | MIT OR Apache-2.0 | Check Apache text | T225, T226 | Build or macro · vclothtool → gpui → embed-resource → cc |
| siphasher 1.0.4 | MIT OR Apache-2.0 | Check MIT attribution in T233 | T232, T117, T233, T309, T310 | Normal · vclothtool → gpui → usvg |
| smol 2.0.2 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui |
| stacksafe-macro 0.1.4 | — | Missing Cargo declaration, Missing top-level licence text | — | Normal · vclothtool → gpui → stacksafe |
| svg_fmt 0.4.5 | MIT/Apache-2.0 | Check Apache text | T244 | Normal · vclothtool → gpui → etagere |
| syn 2.0.119 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → gpui → derive_more |
| syn 3.0.10 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → bytemuck → bytemuck_derive |
| thiserror 1.0.69 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui → postage |
| thiserror 2.0.21 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui |
| thiserror-impl 1.0.69 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → gpui → postage → thiserror |
| thiserror-impl 2.0.21 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Build or macro · vclothtool → gpui → thiserror |
| tinyvec 1.13.3 | Zlib OR Apache-2.0 OR MIT | Check MIT attribution in T058 | T117, T058, T042 | Normal · vclothtool → gpui → usvg → fontdb |
| typeid 1.0.3 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui → log → value-bag → value-bag-serde1 → erased-serde |
| unicode-ident 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | Exception or combined terms, Check MIT attribution in T003 | T010, T003, T268 | Normal · vclothtool → image → ravif → rav1e → wasm-bindgen → wasm-bindgen-shared |
| unicode-properties 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 | Exception or combined terms | T269, T007, T105, T270, T309 | Normal · vclothtool → gpui → usvg → rustybuzz |
| utf-8 0.7.6 | MIT OR Apache-2.0 | Check MIT attribution in T003 | T010, T003 | Normal · vclothtool → gpui → util → tendril |
| waker-fn 1.2.0 | Apache-2.0 OR MIT | Check MIT attribution in T003 | T007, T003 | Normal · vclothtool → gpui |
| winnow 1.0.5 | MIT | Check MIT attribution in T286 | T286 | Build or macro · vclothtool → gpui → embed-resource → toml |
| zlog 0.1.0 | GPL-3.0-or-later | Review declared copyleft terms | T297 | Normal · vclothtool → gpui → sum_tree → ztracing |
| zmij 1.0.23 | MIT | Check MIT attribution in T003 | T003 | Normal · vclothtool → serde_json |
| ztracing 0.1.0 | GPL-3.0-or-later | Review declared copyleft terms | T298, T047, T297 | Normal · vclothtool → gpui → sum_tree |
| ztracing_macro 0.1.0 | GPL-3.0-or-later | Review declared copyleft terms | T298, T047, T297 | Build or macro · vclothtool → gpui → sum_tree → ztracing |
| zune-inflate 0.2.54 | MIT OR Apache-2.0 OR Zlib | Check MIT text, Check Apache text | T301, T302, T315, T316 | Normal · vclothtool → image → exr |

## Declaration counts

| Declaration | Normal | Build or macro only |
|---|---:|---:|
| (MIT OR Apache-2.0) AND Unicode-3.0 | 2 | 0 |
| 0BSD OR MIT OR Apache-2.0 | 1 | 0 |
| Apache-2.0 | 10 | 5 |
| Apache-2.0 OR BSL-1.0 | 1 | 0 |
| Apache-2.0 OR MIT | 58 | 5 |
| Apache-2.0 WITH LLVM-exception | 0 | 1 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 1 | 0 |
| Apache-2.0/MIT | 3 | 0 |
| BSD-2-Clause | 4 | 0 |
| BSD-2-Clause OR Apache-2.0 OR MIT | 1 | 1 |
| BSD-3-Clause | 9 | 0 |
| BSD-3-Clause OR Apache-2.0 | 2 | 0 |
| CC0-1.0 OR Apache-2.0 | 1 | 0 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | 1 | 0 |
| GPL-3.0-or-later | 2 | 1 |
| MIT | 58 | 18 |
| MIT / Apache-2.0 | 1 | 0 |
| MIT OR Apache-2.0 | 153 | 36 |
| MIT OR Apache-2.0 OR Zlib | 4 | 0 |
| MIT OR Zlib OR Apache-2.0 | 2 | 0 |
| MIT/Apache-2.0 | 17 | 1 |
| Undeclared | 1 | 0 |
| Unicode-3.0 | 15 | 3 |
| Unlicense OR MIT | 5 | 0 |
| Unlicense/MIT | 2 | 0 |
| Zlib | 4 | 0 |
| Zlib OR Apache-2.0 OR MIT | 2 | 1 |

## Scope

The queue flags missing declarations, unresolved references, missing top-level texts, GPL-family, MPL and EPL declarations, combined terms and exceptions. It looks for common grant and disclaimer wording in MIT texts and the heading and closing sections in Apache texts. A short notice or an alternative licence can trigger a text check. GPL matches require a separate title and version line. The attribution check flags MIT texts without a copyright credit before the grant. The separate package-wide credit for half 2.7.1 comes from its locked REUSE file. Credits may exist elsewhere. Cargo author fields are not used as copyright credits. Review the actual wording and attribution for each applicable alternative. These checks do not validate full SPDX syntax, establish text completeness or grant redistribution rights.

See [supplemental sources](../compat/licences/README.md) for provenance gaps. Review vendored edits, adapted code, character assets and animation dictionaries separately before distribution.

## Component credits and source notices

These notices include attribution files and excerpts from locked registry packages. The [original ranges](../compat/licences/source-ranges.json) and [additional credits](../compat/licences/credit-ranges.json) identify each excerpt. A file notice does not replace a missing package declaration or top-level licence.

| Package | Files | Notice references |
|---|---:|---|
| ar_archive_writer 0.5.5 | 8 | T314 |
| built 0.8.1 | 1 | T038 |
| color_quant 1.1.0 | 1 | T049 |
| flume 0.11.1 | 2 | T311, T312 |
| futures-channel 0.3.34 | 1 | T093 |
| glam 0.30.10 | 1 | T303 |
| half 2.7.1 | 1 | T307 |
| image 0.25.10 | 2 | T304, T305 |
| itertools 0.14.0 | 1 | T313 |
| lazy_static 1.5.1 | 3 | T306 |
| libm 0.2.16 | 53 | T124, T125, T126, T127, T128, T129, T130, T131, T132, T133, T134, T135 |
| lyon_tessellation 1.0.23 | 1 | T139 |
| moxcms 0.8.1 | 110 | T152, T153, T154, T155, T156, T157, T158, T159 |
| pxfm 0.1.30 | 259 | T157, T153, T185, T156, T158 |
| schemars 1.2.3 | 1 | T214 |
| serde_json 1.0.154 | 1 | T308 |
| serde_json_lenient 0.2.4 | 1 | T308 |
| sha1_smol 1.0.1 | 1 | T222 |
| siphasher 1.0.4 | 4 | T309, T310 |
| texpresso 2.0.2 | 12 | T254 |
| tracing-subscriber 0.3.23 | 1 | T260 |
| unicode-properties 0.1.5 | 2 | T309 |
| uuid 1.29.3 | 1 | T277 |
| zune-inflate 0.2.54 | 3 | T315, T316 |

## Source text matches

The offline check compares registry manifests and notice files byte for byte with archives verified against Cargo.lock. Git manifests, notices and relative link targets are compared with the pinned commits after normalising line endings. Local dependencies use the checkout. Supplemental texts have separate provenance checks. Each reference below points to a top-level text with matching phrases in the inventory. A dash means no match. The table preserves alternatives, combined terms and exceptions for manual review. It does not select a licence or verify attribution.

| Package | Cargo declaration | Matching inventory texts |
|---|---|---|
| adler2 2.0.1 | 0BSD OR MIT OR Apache-2.0 | 0BSD T001 · MIT T003 · Apache-2.0 T002 |
| aho-corasick 1.1.5 | Unlicense OR MIT | Unlicense T006 · MIT T005 |
| aligned 0.4.3 | MIT OR Apache-2.0 | MIT T008 · Apache-2.0 T007 |
| aligned-vec 0.6.4 | MIT | MIT T009 |
| anyhow 1.0.105 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| ar_archive_writer 0.5.5 | Apache-2.0 WITH LLVM-exception | Apache-2.0 T011 · LLVM-exception T011 |
| arg_enum_proc_macro 0.3.4 | MIT | MIT T012 |
| arrayref 0.3.9 | BSD-2-Clause | BSD-2-Clause T013 |
| arrayvec 0.7.9 | MIT OR Apache-2.0 | MIT T014 · Apache-2.0 T007 |
| as-slice 0.2.1 | MIT OR Apache-2.0 | MIT T015 · Apache-2.0 T007 |
| ascii 1.1.0 | Apache-2.0 OR MIT | Apache-2.0 T016 · MIT T017 |
| async-channel 1.9.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-channel 2.5.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-compression 0.4.54 | MIT OR Apache-2.0 | MIT T018 · Apache-2.0 T007 |
| async-executor 1.14.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-fs 2.2.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-global-executor 2.4.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-io 2.6.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-lock 3.5.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-net 2.0.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-process 2.5.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-std 1.13.2 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async-tar 0.5.1 | MIT/Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| async-task 4.7.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| async_zip 0.0.18 | MIT | MIT T020 |
| atomic 0.5.3 | Apache-2.0/MIT | Apache-2.0 T007 · MIT T021 |
| atomic-waker 1.1.2 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003, T022 |
| autocfg 1.5.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T023 |
| av-scenechange 0.14.1 | MIT | MIT T024 |
| av1-grain 0.2.5 | BSD-2-Clause | BSD-2-Clause T025 |
| avif-serialize 0.8.9 | BSD-3-Clause | BSD-3-Clause T026 |
| backtrace 0.3.77 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| base64 0.22.1 | MIT OR Apache-2.0 | MIT T027 · Apache-2.0 T007 |
| bit_field 0.10.4 | MIT OR Apache-2.0 | MIT T029 · Apache-2.0 T028 |
| bitflags 1.3.2 | MIT/Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| bitflags 2.13.2 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| bitstream-io 4.10.0 | MIT/Apache-2.0 | MIT T031 · Apache-2.0 T007 |
| block-buffer 0.10.4 | MIT OR Apache-2.0 | MIT T033 · Apache-2.0 T032 |
| block-buffer 0.12.1 | MIT OR Apache-2.0 | MIT T034 · Apache-2.0 T032 |
| blocking 1.7.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| bstr 1.14.0 | MIT OR Apache-2.0 | MIT T036 · Apache-2.0 T007 |
| built 0.8.1 | MIT | MIT T037 |
| bumpalo 3.20.4 | MIT OR Apache-2.0 | MIT T039 · Apache-2.0 T007 |
| bytemuck 1.25.2 | Zlib OR Apache-2.0 OR MIT | Zlib T042 · Apache-2.0 T040 · MIT T041 |
| bytemuck_derive 1.12.1 | Zlib OR Apache-2.0 OR MIT | Zlib T042 · Apache-2.0 T040 · MIT T041 |
| byteorder-lite 0.1.0 | Unlicense OR MIT | Unlicense T006 · MIT T005 |
| bytes 1.12.2 | MIT | MIT T043 |
| cc 1.12.0 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| cfg-if 1.0.5 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| chrono 0.4.45 | MIT OR Apache-2.0 | MIT T044 · Apache-2.0 T044 |
| chunked_transfer 1.5.0 | MIT OR Apache-2.0 | MIT T045 · Apache-2.0 T007 |
| circular-buffer 1.2.1 | BSD-3-Clause | BSD-3-Clause T046 |
| collections 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| color_quant 1.1.0 | MIT | MIT T048 |
| compression-codecs 0.4.49 | MIT OR Apache-2.0 | MIT T018 · Apache-2.0 T007 |
| compression-core 0.4.34 | MIT OR Apache-2.0 | MIT T018 · Apache-2.0 T007 |
| concurrent-queue 2.5.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| const-oid 0.10.3 | Apache-2.0 OR MIT | Apache-2.0 T032 · MIT T050 |
| convert_case 0.4.0 | MIT | MIT — |
| core_maths 0.1.1 | MIT | MIT T051 |
| cpufeatures 0.2.17 | MIT OR Apache-2.0 | MIT T052 · Apache-2.0 T032 |
| cpufeatures 0.3.1 | MIT OR Apache-2.0 | MIT T050 · Apache-2.0 T032 |
| crc32fast 1.5.6 | MIT OR Apache-2.0 | MIT T053 · Apache-2.0 T028 |
| crossbeam-deque 0.8.8 | MIT OR Apache-2.0 | MIT T054 · Apache-2.0 T007 |
| crossbeam-epoch 0.9.21 | MIT OR Apache-2.0 | MIT T054 · Apache-2.0 T007 |
| crossbeam-queue 0.3.14 | MIT OR Apache-2.0 | MIT T054 · Apache-2.0 T007 |
| crossbeam-utils 0.8.23 | MIT OR Apache-2.0 | MIT T054 · Apache-2.0 T007 |
| crypto-common 0.1.7 | MIT OR Apache-2.0 | MIT T055 · Apache-2.0 T032 |
| crypto-common 0.2.2 | MIT OR Apache-2.0 | MIT T056 · Apache-2.0 T032 |
| ctor 0.4.3 | Apache-2.0 OR MIT | Apache-2.0 T057 · MIT T058 |
| ctor-proc-macro 0.0.6 | Apache-2.0 OR MIT | Apache-2.0 T057 · MIT T058 |
| data-url 0.3.2 | MIT OR Apache-2.0 | MIT T059 · Apache-2.0 T007 |
| deflate64 0.1.12 | MIT | MIT T060 |
| derive_more 0.99.20 | MIT | MIT T061 |
| derive_refineable 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| digest 0.10.7 | MIT OR Apache-2.0 | MIT T062 · Apache-2.0 T032 |
| digest 0.11.3 | MIT OR Apache-2.0 | MIT T063 · Apache-2.0 T032 |
| dirs 4.0.0 | MIT OR Apache-2.0 | MIT T065 · Apache-2.0 — |
| dirs-sys 0.3.7 | MIT OR Apache-2.0 | MIT T065 · Apache-2.0 — |
| displaydoc 0.2.7 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T007 |
| dtor 0.0.6 | Apache-2.0 OR MIT | Apache-2.0 T057 · MIT T058 |
| dtor-proc-macro 0.0.5 | Apache-2.0 OR MIT | Apache-2.0 T057 · MIT T058 |
| dunce 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | CC0-1.0 T066 · MIT-0 — · Apache-2.0 — |
| dyn-clone 1.0.20 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| either 1.19.0 | MIT OR Apache-2.0 | MIT T067 · Apache-2.0 T007 |
| embed-resource 3.0.12 | MIT | MIT T068 |
| equator 0.4.2 | MIT | MIT T069 |
| equator-macro 0.4.2 | MIT | MIT T069 |
| equivalent 1.0.3 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T070 |
| erased-serde 0.4.11 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| errno 0.3.15 | MIT OR Apache-2.0 | MIT T071 · Apache-2.0 T007 |
| etagere 0.2.15 | MIT/Apache-2.0 | MIT T073 · Apache-2.0 — |
| euclid 0.22.14 | MIT OR Apache-2.0 | MIT T075 · Apache-2.0 T007 |
| event-listener 2.5.3 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| event-listener 5.4.2 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| event-listener-strategy 0.5.4 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| exr 1.74.3 | BSD-3-Clause | BSD-3-Clause T076 |
| fastrand 1.9.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| fastrand 2.5.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| fax 0.2.7 | MIT | MIT T077 |
| fdeflate 0.3.7 | MIT OR Apache-2.0 | MIT T079 · Apache-2.0 T078 |
| fearless_simd 1.4.0 | Apache-2.0 OR MIT | Apache-2.0 T080 · MIT T081 |
| filetime 0.2.30 | MIT/Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| find-msvc-tools 0.1.16 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| flate2 1.1.11 | MIT OR Apache-2.0 | MIT T082 · Apache-2.0 T007 |
| float-cmp 0.9.0 | MIT | MIT T083 |
| float_next_after 1.0.0 | MIT | MIT T084 |
| flume 0.11.1 | Apache-2.0/MIT | Apache-2.0 T085 · MIT T003 |
| foldhash 0.2.0 | Zlib | Zlib T086 |
| fontdb 0.23.0 | MIT | MIT T087 |
| form_urlencoded 1.2.3 | MIT OR Apache-2.0 | MIT T089 · Apache-2.0 T007 |
| futf 0.1.5 | MIT / Apache-2.0 | MIT T090 · Apache-2.0 T007 |
| futures 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-channel 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-core 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-executor 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-io 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-lite 1.13.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003, T022 |
| futures-lite 2.6.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003, T022 |
| futures-macro 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-sink 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-task 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| futures-util 0.3.34 | MIT OR Apache-2.0 | MIT T092 · Apache-2.0 T091 |
| generic-array 0.14.7 | MIT | MIT T094 |
| getrandom 0.2.17 | MIT OR Apache-2.0 | MIT T096 · Apache-2.0 T095 |
| getrandom 0.3.4 | MIT OR Apache-2.0 | MIT T097 · Apache-2.0 T095 |
| getrandom 0.4.3 | MIT OR Apache-2.0 | MIT T098 · Apache-2.0 T095 |
| gif 0.14.2 | MIT OR Apache-2.0 | MIT T099 · Apache-2.0 T007 |
| glam 0.30.10 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T100 |
| glob 0.3.4 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| globset 0.4.22 | Unlicense OR MIT | Unlicense T006 · MIT T005 |
| gpui 0.2.2 | Apache-2.0 | Apache-2.0 T047 |
| gpui_macros 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| grid 0.18.0 | MIT | MIT T102 |
| half 2.7.1 | MIT OR Apache-2.0 | MIT T103 · Apache-2.0 T080 |
| hashbrown 0.17.2 | MIT OR Apache-2.0 | MIT T104 · Apache-2.0 T007 |
| heck 0.5.0 | MIT OR Apache-2.0 | MIT T105 · Apache-2.0 T007 |
| home 0.5.12 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T002 |
| http 1.5.0 | MIT OR Apache-2.0 | MIT T107 · Apache-2.0 T106 |
| http-body 1.1.0 | MIT | MIT T108 |
| http_client 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| httpdate 1.0.3 | MIT OR Apache-2.0 | MIT T110 · Apache-2.0 T109 |
| hybrid-array 0.4.15 | MIT OR Apache-2.0 | MIT T111 · Apache-2.0 T032 |
| icu_collections 2.4.0 | Unicode-3.0 | Unicode-3.0 T112 |
| icu_locale_core 2.4.0 | Unicode-3.0 | Unicode-3.0 T112 |
| icu_normalizer 2.4.0 | Unicode-3.0 | Unicode-3.0 T112 |
| icu_normalizer_data 2.4.0 | Unicode-3.0 | Unicode-3.0 T112 |
| icu_properties 2.4.0 | Unicode-3.0 | Unicode-3.0 T112 |
| icu_properties_data 2.4.0 | Unicode-3.0 | Unicode-3.0 T112 |
| icu_provider 2.4.0 | Unicode-3.0 | Unicode-3.0 T112 |
| idna 1.1.0 | MIT OR Apache-2.0 | MIT T059 · Apache-2.0 T007 |
| idna_adapter 1.2.2 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T113 |
| image 0.25.10 | MIT OR Apache-2.0 | MIT T079 · Apache-2.0 T078 |
| image-webp 0.2.4 | MIT OR Apache-2.0 | MIT T079 · Apache-2.0 T078 |
| imagesize 0.13.0 | MIT | MIT T114 |
| imgref 1.12.3 | CC0-1.0 OR Apache-2.0 | CC0-1.0 T066 · Apache-2.0 T115 |
| indexmap 2.14.2 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T116 |
| inventory 0.3.25 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| itertools 0.14.0 | MIT OR Apache-2.0 | MIT T067 · Apache-2.0 T007 |
| itoa 1.0.19 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| jobserver 0.1.35 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| kurbo 0.11.3 | Apache-2.0 OR MIT | Apache-2.0 T117 · MIT T081 |
| kv-log-macro 1.0.7 | MIT OR Apache-2.0 | MIT T119 · Apache-2.0 T118 |
| lazy_static 1.5.1 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T007 |
| lebe 0.5.3 | BSD-3-Clause | BSD-3-Clause T120 |
| libc 0.2.191 | MIT OR Apache-2.0 | MIT T121 · Apache-2.0 T010 |
| libdeflate-sys 1.27.1 | Apache-2.0 | Apache-2.0 T007 |
| libdeflater 1.27.1 | Apache-2.0 | Apache-2.0 T007 |
| libm 0.2.16 | MIT | MIT T123 |
| litemap 0.8.3 | Unicode-3.0 | Unicode-3.0 T112 |
| lock_api 0.4.14 | MIT OR Apache-2.0 | MIT T021 · Apache-2.0 T007 |
| log 0.4.35 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| loop9 0.1.5 | MIT | MIT T136 |
| lyon 1.0.19 | MIT OR Apache-2.0 | MIT T138 · Apache-2.0 — |
| lyon_algorithms 1.0.22 | MIT OR Apache-2.0 | MIT T138 · Apache-2.0 — |
| lyon_geom 1.0.20 | MIT OR Apache-2.0 | MIT T138 · Apache-2.0 — |
| lyon_path 1.0.19 | MIT OR Apache-2.0 | MIT T138 · Apache-2.0 — |
| lyon_tessellation 1.0.23 | MIT OR Apache-2.0 | MIT T138 · Apache-2.0 — |
| lz4_flex 0.13.2 | MIT | MIT T140 |
| mac 0.1.1 | MIT/Apache-2.0 | MIT — · Apache-2.0 — |
| maybe-rayon 0.1.1 | MIT | MIT T141 |
| md-5 0.10.6 | MIT OR Apache-2.0 | MIT T142 · Apache-2.0 T032 |
| memchr 2.8.3 | Unlicense OR MIT | Unlicense T006 · MIT T005 |
| memmap2 0.9.12 | MIT OR Apache-2.0 | MIT T144 · Apache-2.0 T143 |
| mime 0.3.18 | MIT OR Apache-2.0 | MIT T145 · Apache-2.0 T007 |
| mime_guess 2.0.5 | MIT | MIT T146 |
| miniz_oxide 0.8.9 | MIT OR Zlib OR Apache-2.0 | MIT T147, T148 · Zlib T149 · Apache-2.0 T078 |
| miniz_oxide 0.9.1 | MIT OR Zlib OR Apache-2.0 | MIT T147, T148 · Zlib T149 · Apache-2.0 T078 |
| moxcms 0.8.1 | BSD-3-Clause OR Apache-2.0 | BSD-3-Clause T151 · Apache-2.0 T150 |
| multiversion 0.8.1 | MIT OR Apache-2.0 | MIT T160 · Apache-2.0 T117 |
| multiversion-macros 0.8.1 | MIT OR Apache-2.0 | MIT T160 · Apache-2.0 T117 |
| nanorand 0.7.0 | Zlib | Zlib T161 |
| new_debug_unreachable 1.0.6 | MIT | MIT T162 |
| no_std_io2 0.9.4 | Apache-2.0 OR MIT | Apache-2.0 T028 · MIT T163 |
| nom 8.0.0 | MIT | MIT T164 |
| noop_proc_macro 0.3.0 | MIT | MIT T165 |
| ntapi 0.4.3 | Apache-2.0 OR MIT | Apache-2.0 T166 · MIT T167 |
| nu-ansi-term 0.50.3 | MIT | MIT T168 |
| num-bigint 0.4.8 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| num-derive 0.4.2 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| num-integer 0.1.47 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| num-rational 0.4.2 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| num-traits 0.2.19 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| num_cpus 1.17.0 | MIT OR Apache-2.0 | MIT T169 · Apache-2.0 T007 |
| object 0.39.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T170 |
| once_cell 1.21.4 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T007 |
| parking 2.2.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| parking_lot 0.12.5 | MIT OR Apache-2.0 | MIT T021 · Apache-2.0 T007 |
| parking_lot_core 0.9.12 | MIT OR Apache-2.0 | MIT T021 · Apache-2.0 T007 |
| paste 1.0.15 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| pastey 0.1.1 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| percent-encoding 2.3.2 | MIT OR Apache-2.0 | MIT T059 · Apache-2.0 T007 |
| perf 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| pico-args 0.5.0 | MIT | MIT T172 |
| pin-project 1.2.0 | Apache-2.0 OR MIT | Apache-2.0 T078 · MIT T003 |
| pin-project-internal 1.2.0 | Apache-2.0 OR MIT | Apache-2.0 T078 · MIT T003 |
| pin-project-lite 0.2.18 | Apache-2.0 OR MIT | Apache-2.0 T078 · MIT T003 |
| pin-utils 0.1.1 | MIT OR Apache-2.0 | MIT T174 · Apache-2.0 T173 |
| piper 0.2.5 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T007 |
| pnblock 0.1.0 | MIT OR Apache-2.0 | MIT T175 · Apache-2.0 T117 |
| png 0.17.16 | MIT OR Apache-2.0 | MIT T176 · Apache-2.0 T007 |
| png 0.18.1 | MIT OR Apache-2.0 | MIT T176 · Apache-2.0 T007 |
| polling 3.11.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| pollster 0.2.5 | Apache-2.0/MIT | Apache-2.0 T007 · MIT T177 |
| postage 0.5.0 | MIT | MIT T178 |
| potential_utf 0.1.6 | Unicode-3.0 | Unicode-3.0 T112 |
| ppv-lite86 0.2.21 | MIT OR Apache-2.0 | MIT T180 · Apache-2.0 T179 |
| proc-macro2 1.0.107 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| profiling 1.0.18 | MIT OR Apache-2.0 | MIT T182 · Apache-2.0 T181 |
| profiling-procmacros 1.0.18 | MIT OR Apache-2.0 | MIT T182 · Apache-2.0 T181 |
| psm 0.1.32 | MIT OR Apache-2.0 | MIT T184 · Apache-2.0 T183 |
| pxfm 0.1.30 | BSD-3-Clause OR Apache-2.0 | BSD-3-Clause T151 · Apache-2.0 T150 |
| qoi 0.4.1 | MIT/Apache-2.0 | MIT T187 · Apache-2.0 T186 |
| quick-error 2.0.1 | MIT/Apache-2.0 | MIT T188 · Apache-2.0 T028 |
| quick-xml 0.41.0 | MIT | MIT T189 |
| quote 1.0.47 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| rand 0.9.5 | MIT OR Apache-2.0 | MIT T192 · Apache-2.0 T191 |
| rand_chacha 0.9.0 | MIT OR Apache-2.0 | MIT T192 · Apache-2.0 T191 |
| rand_core 0.6.4 | MIT OR Apache-2.0 | MIT T192 · Apache-2.0 T193 |
| rand_core 0.9.5 | MIT OR Apache-2.0 | MIT T192 · Apache-2.0 T193 |
| rav1e 0.8.1 | BSD-2-Clause | BSD-2-Clause T194 |
| ravif 0.13.0 | BSD-3-Clause | BSD-3-Clause T195 |
| raw-window-handle 0.6.2 | MIT OR Apache-2.0 OR Zlib | MIT T196 · Apache-2.0 T078 · Zlib T197 |
| rayon 1.12.0 | MIT OR Apache-2.0 | MIT T198 · Apache-2.0 T007 |
| rayon-core 1.13.0 | MIT OR Apache-2.0 | MIT T198 · Apache-2.0 T007 |
| ref-cast 1.0.27 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| ref-cast-impl 1.0.27 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| refineable 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| regex 1.13.2 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| regex-automata 0.4.19 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| regex-syntax 0.8.12 | MIT OR Apache-2.0 | MIT T030 · Apache-2.0 T007 |
| resvg 0.45.1 | Apache-2.0 OR MIT | Apache-2.0 T080 · MIT T200 |
| rfd 0.17.2 | MIT | MIT T201 |
| rgb 0.8.53 | MIT | MIT T203 |
| rmp 0.8.15 | MIT | MIT T204 |
| roxmltree 0.20.0 | MIT OR Apache-2.0 | MIT T205 · Apache-2.0 T007 |
| rust-embed 8.14.0 | MIT | MIT T206 |
| rust-embed-impl 8.14.0 | MIT | MIT T206 |
| rust-embed-utils 8.14.0 | MIT | MIT T206 |
| rustc-demangle 0.1.28 | MIT/Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| rustc-hash 2.1.3 | Apache-2.0 OR MIT | Apache-2.0 T010 · MIT T003 |
| rustc_version 0.4.1 | MIT OR Apache-2.0 | MIT T021 · Apache-2.0 T007 |
| rustix 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Apache-2.0 T007, T208 · LLVM-exception T208 · MIT T003 |
| rustversion 1.0.23 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| rustybuzz 0.20.1 | MIT | MIT T209 |
| ryu 1.0.23 | Apache-2.0 OR BSL-1.0 | Apache-2.0 T010 · BSL-1.0 T211 |
| same-file 1.0.6 | Unlicense/MIT | Unlicense T006 · MIT T212 |
| scheduler 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| schemars 1.2.3 | MIT | MIT T213 |
| schemars_derive 1.2.3 | MIT | MIT T213 |
| scopeguard 1.2.0 | MIT OR Apache-2.0 | MIT T215 · Apache-2.0 T007 |
| semver 1.0.28 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| serde 1.0.229 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| serde_core 1.0.229 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| serde_derive 1.0.229 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| serde_derive_internals 0.30.0 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| serde_fmt 1.1.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T216 |
| serde_json 1.0.154 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| serde_json_lenient 0.2.4 | MIT/Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| serde_spanned 1.1.3 | MIT OR Apache-2.0 | MIT T218 · Apache-2.0 T217 |
| serde_urlencoded 0.7.1 | MIT/Apache-2.0 | MIT T219 · Apache-2.0 T010 |
| sha1_smol 1.0.1 | BSD-3-Clause | BSD-3-Clause T221 |
| sha2 0.10.9 | MIT OR Apache-2.0 | MIT T142 · Apache-2.0 T032 |
| sha2 0.11.2 | MIT OR Apache-2.0 | MIT T223 · Apache-2.0 T032 |
| sharded-slab 0.1.7 | MIT | MIT T224 |
| shlex 1.3.0 | MIT OR Apache-2.0 | MIT T226 · Apache-2.0 — |
| shlex 2.0.1 | MIT OR Apache-2.0 | MIT T226 · Apache-2.0 — |
| simd-adler32 0.3.10 | MIT | MIT T227 |
| simd_helpers 0.1.1 | MIT | MIT T228 |
| simplecss 0.2.2 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T231 |
| siphasher 1.0.4 | MIT OR Apache-2.0 | MIT T233 · Apache-2.0 T117 |
| slab 0.4.12 | MIT | MIT T234 |
| slotmap 1.1.1 | Zlib | Zlib T235 |
| smallvec 1.16.6 | MIT OR Apache-2.0 | MIT T236 · Apache-2.0 T007 |
| smol 2.0.2 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| spin 0.10.1 | MIT | MIT T237 |
| spin 0.9.9 | MIT | MIT T237 |
| stable_deref_trait 1.2.1 | MIT OR Apache-2.0 | MIT T238 · Apache-2.0 T007 |
| stacker 0.1.25 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| stacksafe 0.1.4 | Apache-2.0 | Apache-2.0 T115 |
| stacksafe-macro 0.1.4 | Undeclared | — |
| stacksafe-macro 1.0.3 | Apache-2.0 | Apache-2.0 T115 |
| static_assertions 1.1.0 | MIT OR Apache-2.0 | MIT T239 · Apache-2.0 T117 |
| strict-num 0.1.1 | MIT | MIT T240 |
| strum 0.27.2 | MIT | MIT T241 |
| strum_macros 0.27.2 | MIT | MIT T241 |
| subtle 2.6.1 | BSD-3-Clause | BSD-3-Clause T242 |
| sum_tree 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| sval 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| sval_buffer 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| sval_dynamic 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| sval_fmt 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| sval_json 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| sval_nested 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| sval_ref 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| sval_serde 2.22.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| svg_fmt 0.4.5 | MIT/Apache-2.0 | MIT T244 · Apache-2.0 — |
| svgtypes 0.15.3 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T246 |
| syn 2.0.119 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| syn 3.0.10 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| synstructure 0.14.0 | MIT | MIT T247 |
| sysinfo 0.31.4 | MIT | MIT T248 |
| taffy 0.9.0 | MIT | MIT T249 |
| take-until 0.2.0 | MIT | MIT T250 |
| target-features 0.1.6 | MIT OR Apache-2.0 | MIT T251 · Apache-2.0 T117 |
| tempfile 3.27.0 | MIT OR Apache-2.0 | MIT T252 · Apache-2.0 T007 |
| tendril 0.4.3 | MIT/Apache-2.0 | MIT T090 · Apache-2.0 T007 |
| texpresso 2.0.2 | MIT | MIT T253 |
| thiserror 1.0.69 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| thiserror 2.0.21 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| thiserror-impl 1.0.69 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| thiserror-impl 2.0.21 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| thread_local 1.1.10 | MIT OR Apache-2.0 | MIT T021 · Apache-2.0 T007 |
| tiff 0.11.3 | MIT | MIT T255 |
| tiny-skia 0.11.4 | BSD-3-Clause | BSD-3-Clause T257 |
| tiny-skia-path 0.11.4 | BSD-3-Clause | BSD-3-Clause T257 |
| tiny_http 0.12.0 | MIT OR Apache-2.0 | MIT T258 · Apache-2.0 T007 |
| tinystr 0.8.5 | Unicode-3.0 | Unicode-3.0 T112 |
| tinyvec 1.13.3 | Zlib OR Apache-2.0 OR MIT | Zlib T042 · Apache-2.0 T117 · MIT T058 |
| toml 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | MIT T218 · Apache-2.0 T217 |
| toml_datetime 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 | MIT T218 · Apache-2.0 T217 |
| toml_parser 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | MIT T218 · Apache-2.0 T217 |
| toml_writer 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | MIT T218 · Apache-2.0 T217 |
| tracing 0.1.44 | MIT | MIT T259 |
| tracing-attributes 0.1.31 | MIT | MIT T259 |
| tracing-core 0.1.36 | MIT | MIT T259 |
| tracing-log 0.2.0 | MIT | MIT T259 |
| tracing-subscriber 0.3.23 | MIT | MIT T259 |
| ttf-parser 0.25.1 | MIT OR Apache-2.0 | MIT T246 · Apache-2.0 T007 |
| twox-hash 2.1.5 | MIT | MIT T261 |
| typeid 1.0.3 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| typenum 1.20.1 | MIT OR Apache-2.0 | MIT T264 · Apache-2.0 T263 |
| unicase 2.10.0 | MIT OR Apache-2.0 | MIT T265 · Apache-2.0 T007 |
| unicode-bidi 0.3.18 | MIT OR Apache-2.0 | MIT T105 · Apache-2.0 T007 |
| unicode-bidi-mirroring 0.4.0 | MIT/Apache-2.0 | MIT T087 · Apache-2.0 T007 |
| unicode-ccc 0.4.0 | MIT/Apache-2.0 | MIT T087 · Apache-2.0 T007 |
| unicode-ident 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | MIT T003 · Apache-2.0 T010 · Unicode-3.0 T268 |
| unicode-properties 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 | MIT T105 · Apache-2.0 T007 · Unicode-3.0 T270 |
| unicode-script 0.5.9 | MIT OR Apache-2.0 | MIT T272 · Apache-2.0 T271 |
| unicode-vo 0.1.0 | MIT/Apache-2.0 | MIT T231 · Apache-2.0 T007 |
| url 2.5.9 | MIT OR Apache-2.0 | MIT T059 · Apache-2.0 T007 |
| usvg 0.45.1 | Apache-2.0 OR MIT | Apache-2.0 T080 · MIT T200 |
| utf-8 0.7.6 | MIT OR Apache-2.0 | MIT T003 · Apache-2.0 T010 |
| utf8_iter 1.1.0 | Apache-2.0 OR MIT | Apache-2.0 T117 · MIT T274 |
| utf_types 1.0.0 | Apache-2.0 OR MIT | Apache-2.0 T117 · MIT T274 |
| util 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| util_macros 0.1.0 | Apache-2.0 | Apache-2.0 T047 |
| uuid 1.29.3 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T276 |
| v_frame 0.3.9 | BSD-2-Clause | BSD-2-Clause T278 |
| value-bag 1.14.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| value-bag-serde1 1.14.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| value-bag-sval2 1.14.1 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T243 |
| version_check 0.9.5 | MIT/Apache-2.0 | MIT T279 · Apache-2.0 T007 |
| vswhom 0.1.0 | MIT | MIT T280 |
| vswhom-sys 0.1.3 | MIT | MIT T280 |
| waker-fn 1.2.0 | Apache-2.0 OR MIT | Apache-2.0 T007 · MIT T003 |
| walkdir 2.5.1 | Unlicense/MIT | Unlicense T006 · MIT T005 |
| wasm-bindgen 0.2.130 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| wasm-bindgen-macro 0.2.130 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| wasm-bindgen-macro-support 0.2.130 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| wasm-bindgen-shared 0.2.130 | MIT OR Apache-2.0 | MIT T019 · Apache-2.0 T007 |
| weezl 0.1.12 | MIT OR Apache-2.0 | MIT T281 · Apache-2.0 T007 |
| which 6.0.3 | MIT | MIT T282 |
| winapi 0.3.9 | MIT/Apache-2.0 | MIT T283 · Apache-2.0 T028 |
| winapi-util 0.1.11 | Unlicense OR MIT | Unlicense T006 · MIT T212 |
| windows 0.57.0 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows 0.61.3 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-capture 1.5.0 | MIT | MIT T285 |
| windows-collections 0.2.0 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-core 0.57.0 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-core 0.61.2 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-future 0.2.1 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-implement 0.57.0 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-implement 0.60.2 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-interface 0.57.0 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-interface 0.59.3 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-link 0.1.3 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-link 0.2.1 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-numerics 0.2.0 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-registry 0.5.3 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-result 0.1.2 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-result 0.3.4 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-strings 0.4.2 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-sys 0.61.2 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-targets 0.52.6 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows-threading 0.1.0 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| windows_x86_64_msvc 0.52.6 | MIT OR Apache-2.0 | MIT T210 · Apache-2.0 T284 |
| winnow 1.0.5 | MIT | MIT T286 |
| winreg 0.56.0 | MIT | MIT T287 |
| winsafe 0.0.19 | MIT | MIT T288 |
| writeable 0.6.4 | Unicode-3.0 | Unicode-3.0 T112 |
| xmlwriter 0.1.0 | MIT | MIT T289 |
| y4m 0.8.0 | MIT | MIT T290 |
| yoke 0.8.4 | Unicode-3.0 | Unicode-3.0 T112 |
| yoke-derive 0.8.4 | Unicode-3.0 | Unicode-3.0 T112 |
| zed-scap 0.0.8-zed | MIT | MIT T291 |
| zerocopy 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | BSD-2-Clause T293 · Apache-2.0 T292 · MIT T294 |
| zerocopy-derive 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | BSD-2-Clause T293 · Apache-2.0 T292 · MIT T294 |
| zerofrom 0.1.8 | Unicode-3.0 | Unicode-3.0 T112 |
| zerofrom-derive 0.1.8 | Unicode-3.0 | Unicode-3.0 T112 |
| zerotrie 0.2.5 | Unicode-3.0 | Unicode-3.0 T112 |
| zerovec 0.11.9 | Unicode-3.0 | Unicode-3.0 T112 |
| zerovec-derive 0.11.7 | Unicode-3.0 | Unicode-3.0 T112 |
| zip 4.6.1 | MIT | MIT T295 |
| zlib-rs 0.6.9 | Zlib | Zlib T296 |
| zlog 0.1.0 | GPL-3.0-or-later | GPL-3.0-or-later T297 |
| zmij 1.0.23 | MIT | MIT T003 |
| ztracing 0.1.0 | GPL-3.0-or-later | GPL-3.0-or-later T297 |
| ztracing_macro 0.1.0 | GPL-3.0-or-later | GPL-3.0-or-later T297 |
| zune-core 0.5.3 | MIT OR Apache-2.0 OR Zlib | MIT T299 · Apache-2.0 T115 · Zlib T300 |
| zune-inflate 0.2.54 | MIT OR Apache-2.0 OR Zlib | MIT — · Apache-2.0 — · Zlib T301 |
| zune-jpeg 0.5.15 | MIT OR Apache-2.0 OR Zlib | MIT T299 · Apache-2.0 T115 · Zlib T300 |
