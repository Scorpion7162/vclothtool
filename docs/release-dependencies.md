# Windows release dependency evidence

Executable SHA-256 `28a52914dd69e9baa5c760637d6990b97fa654122c25b6372ee267e9ba9bf14e`

Notice SHA-256 `ddfb0a00480813326df1c683cf355c73d6d552e9fa65b1f2b5edcb7126f7bbc0`

Cargo emitted artefacts for 402 of 432 dependencies. The matching Windows PDB names Rust archives from 178 packages.

The packaged inventory includes Cargo author names for 349 packages. Of 3 packages missing top-level licence texts, 0 have PDB module records. Manifest authorship alone does not identify copyright holders.

GPUI library features recorded by Cargo are `windows-manifest`.

PDB module means a linker module references the exact Cargo archive filename. Cargo only includes builds with no such record. Metadata only covers other resolved packages. Inlining, generated code, native libraries and embedded assets can be missing from these records. Keep the entire [review queue](dependency-licences.md) and all [notices](../assets/THIRD-PARTY-NOTICES.txt).

| Evidence | Normal path | Build or macro only |
|---|---:|---:|
| PDB module | 178 | 0 |
| Cargo only | 159 | 65 |
| Metadata only | 23 | 7 |

## Embedded character and motion files

Each file matches the private reference and occurs once in the executable. The YCD files match the supplied dictionaries. Redistribution permission is unverified.

| File | SHA-256 |
|---|---|
| freemode.zip | fb1de500f7b4b4cdee524cdf724eb70801782f747060fc591a3aa7dfc28eb6cb |
| motion/move_f@generic.ycd | a12f37ac8ed1072c7752272c05048bb61f42a5da8490bc0532fb2564d67d8e6e |
| motion/move_m@generic.ycd | 34c983fda30dd22b31aa590a5c1bc97cd693ef277a49771b8db51e195f8fd518 |

## Open reviews

| Package | Route | Evidence | Notices | Review |
|---|---|---|---|---|
| adler2 2.0.1 | Normal | Cargo only | T001, T002, T003 | Check MIT attribution in T003 |
| anyhow 1.0.105 | Normal | PDB module | T010, T003 | Check MIT attribution in T003 |
| ar_archive_writer 0.5.5 | Build or macro | Cargo only | T011, T314 | Exception or combined terms |
| async-channel 1.9.0 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| async-channel 2.5.0 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| async-executor 1.14.1 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| async-fs 2.2.0 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| async-global-executor 2.4.1 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| async-io 2.6.0 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| async-lock 3.5.0 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| async-net 2.0.0 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| async-process 2.5.0 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| async-std 1.13.2 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| async-task 4.7.1 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| atomic-waker 1.1.2 | Normal | PDB module | T007, T003, T022 | Check MIT attribution in T003 |
| blocking 1.7.0 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| concurrent-queue 2.5.0 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| convert_case 0.4.0 | Build or macro | Cargo only | — | Missing top-level licence text |
| ctor 0.4.3 | Normal | Cargo only | T057, T058 | Check MIT attribution in T058 |
| ctor-proc-macro 0.0.6 | Build or macro | Cargo only | T057, T058 | Check MIT attribution in T058 |
| dirs 4.0.0 | Normal | PDB module | T064, T065 | Apache text ends without closing marker |
| dirs-sys 0.3.7 | Normal | PDB module | T064, T065 | Apache text ends without closing marker |
| displaydoc 0.2.7 | Build or macro | Cargo only | T007, T003 | Check MIT attribution in T003 |
| dtor 0.0.6 | Normal | Cargo only | T057, T058 | Check MIT attribution in T058 |
| dtor-proc-macro 0.0.5 | Build or macro | Cargo only | T057, T058 | Check MIT attribution in T058 |
| dunce 1.0.5 | Normal | PDB module | T066 | Check Apache text, Check MIT-0 text |
| dyn-clone 1.0.20 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| either 1.19.0 | Normal | Cargo only | T007, T067 | Check MIT attribution in T067 |
| equivalent 1.0.3 | Normal | Cargo only | T007, T070 | Check MIT attribution in T070 |
| erased-serde 0.4.11 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| etagere 0.2.15 | Normal | PDB module | T072, T073 | Check Apache text |
| event-listener 2.5.3 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| event-listener 5.4.2 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| event-listener-strategy 0.5.4 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| fastrand 1.9.0 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| fastrand 2.5.0 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| fdeflate 0.3.7 | Normal | PDB module | T078, T079 | Check MIT attribution in T079 |
| flume 0.11.1 | Normal | PDB module | T085, T003, T311, T312 | Check MIT attribution in T003 |
| futures-lite 1.13.0 | Normal | Cargo only | T007, T003, T022 | Check MIT attribution in T003 |
| futures-lite 2.6.1 | Normal | PDB module | T007, T003, T022 | Check MIT attribution in T003 |
| glam 0.30.10 | Normal | PDB module | T303, T100, T003 | Check MIT attribution in T003 |
| home 0.5.12 | Normal | PDB module | T002, T003 | Check MIT attribution in T003 |
| image 0.25.10 | Normal | PDB module | T078, T079, T304, T305 | Check MIT attribution in T079 |
| image-webp 0.2.4 | Normal | PDB module | T078, T079 | Check MIT attribution in T079 |
| indexmap 2.14.2 | Normal | Cargo only | T007, T116 | Check MIT attribution in T116 |
| inventory 0.3.25 | Normal | PDB module | T010, T003 | Check MIT attribution in T003 |
| itertools 0.14.0 | Normal | Cargo only | T007, T067, T313 | Check MIT attribution in T067 |
| itoa 1.0.19 | Normal | PDB module | T010, T003 | Check MIT attribution in T003 |
| lazy_static 1.5.1 | Normal | Cargo only | T007, T003, T306 | Check MIT attribution in T003 |
| libm 0.2.16 | Normal | PDB module | T123, T124, T125, T126, T127, T128, T129, T130, T131, T132, T133, T134, T135 | Check MIT attribution in T123 |
| lyon 1.0.19 | Normal | Cargo only | T137, T138 | Check Apache text |
| lyon_algorithms 1.0.22 | Normal | PDB module | T137, T138 | Check Apache text |
| lyon_geom 1.0.20 | Normal | Cargo only | T137, T138 | Check Apache text |
| lyon_path 1.0.19 | Normal | PDB module | T137, T138 | Check Apache text |
| lyon_tessellation 1.0.23 | Normal | PDB module | T137, T138, T139 | Check Apache text |
| mac 0.1.1 | Normal | Cargo only | — | Missing top-level licence text |
| ntapi 0.4.3 | Normal | Metadata only | T166, T167 | Check MIT attribution in T167 |
| once_cell 1.21.4 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| parking 2.2.1 | Normal | PDB module | T007, T003, T171 | Check MIT attribution in T003 |
| paste 1.0.15 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| pastey 0.1.1 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| pin-project 1.2.0 | Normal | Cargo only | T078, T003 | Check MIT attribution in T003 |
| pin-project-internal 1.2.0 | Build or macro | Cargo only | T078, T003 | Check MIT attribution in T003 |
| pin-project-lite 0.2.18 | Normal | Cargo only | T078, T003 | Check MIT attribution in T003 |
| piper 0.2.5 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| polling 3.11.0 | Normal | PDB module | T007, T003 | Check MIT attribution in T003 |
| proc-macro2 1.0.107 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| quote 1.0.47 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| ref-cast 1.0.27 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| ref-cast-impl 1.0.27 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| rustc-hash 2.1.3 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| rustix 1.1.6 | Normal | PDB module | T207, T007, T208, T003 | Exception or combined terms, Check MIT attribution in T003 |
| rustversion 1.0.23 | Build or macro | Metadata only | T010, T003 | Check MIT attribution in T003 |
| semver 1.0.28 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| serde 1.0.229 | Normal | PDB module | T010, T003 | Check MIT attribution in T003 |
| serde_core 1.0.229 | Normal | PDB module | T010, T003 | Check MIT attribution in T003 |
| serde_derive 1.0.229 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| serde_derive_internals 0.30.0 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| serde_json 1.0.154 | Normal | PDB module | T010, T003, T308 | Check MIT attribution in T003 |
| serde_json_lenient 0.2.4 | Normal | PDB module | T010, T003, T308 | Check MIT attribution in T003 |
| shlex 1.3.0 | Normal | PDB module | T225, T226 | Check Apache text |
| shlex 2.0.1 | Build or macro | Cargo only | T225, T226 | Check Apache text |
| siphasher 1.0.4 | Normal | Cargo only | T232, T117, T233, T309, T310 | Check MIT attribution in T233 |
| smol 2.0.2 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| stacksafe-macro 0.1.4 | Normal | Cargo only | — | Missing Cargo declaration, Missing top-level licence text |
| svg_fmt 0.4.5 | Normal | PDB module | T244 | Check Apache text |
| syn 2.0.119 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| syn 3.0.10 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| thiserror 1.0.69 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| thiserror 2.0.21 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| thiserror-impl 1.0.69 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| thiserror-impl 2.0.21 | Build or macro | Cargo only | T010, T003 | Check MIT attribution in T003 |
| tinyvec 1.13.3 | Normal | Cargo only | T117, T058, T042 | Check MIT attribution in T058 |
| typeid 1.0.3 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| unicode-ident 1.0.27 | Normal | Cargo only | T010, T003, T268 | Exception or combined terms, Check MIT attribution in T003 |
| unicode-properties 0.1.5 | Normal | PDB module | T269, T007, T105, T270, T309 | Exception or combined terms |
| utf-8 0.7.6 | Normal | Cargo only | T010, T003 | Check MIT attribution in T003 |
| waker-fn 1.2.0 | Normal | Cargo only | T007, T003 | Check MIT attribution in T003 |
| winnow 1.0.5 | Build or macro | Cargo only | T286 | Check MIT attribution in T286 |
| zlog 0.1.0 | Normal | Cargo only | T297 | Review declared copyleft terms |
| zmij 1.0.23 | Normal | PDB module | T003 | Check MIT attribution in T003 |
| ztracing 0.1.0 | Normal | Cargo only | T298, T047, T297 | Review declared copyleft terms |
| ztracing_macro 0.1.0 | Build or macro | Cargo only | T298, T047, T297 | Review declared copyleft terms |
| zune-inflate 0.2.54 | Normal | PDB module | T301, T302, T315, T316 | Check MIT text, Check Apache text |

## Missing top-level source texts

Registry checksums match Cargo.lock. Revisions come from the original crate archives. See the [source gaps](../compat/licences/README.md#unresolved-sources) before adding supplements.

| Package | Declaration | Revision | Registry archive SHA-256 |
|---|---|---|---|
| convert_case 0.4.0 | MIT | 300d9eef9e8c970e15f324afbc3df8b6a4ebbf71 | 6245d59a3e82a7fc217c5828a6692dbc6dfb63a0c8c90495621f7b9d79704a0e |
| mac 0.1.1 | MIT/Apache-2.0 | Not recorded | c41e0c4fef86961ac6d6f8a82609f55f31b05e4fce149ac5710e439df7619ba4 |
| stacksafe-macro 0.1.4 | Undeclared | Local source | — |

## Rust archives outside the Cargo package list

- `liballoc-7ab2e46ca103edec.rlib`
- `libcompiler_builtins-381506dbab81a555.rlib`
- `libcore-3136d82448fb29c6.rlib`
- `libhashbrown-b8406130c2160f67.rlib`
- `libpanic_unwind-0bf9f79c90e7780a.rlib`
- `librustc_demangle-48c184db9c71a57d.rlib`
- `libstd-1f187c4060916d30.rlib`
- `libstd_detect-30a60d79c3b7c2a8.rlib`

## All dependencies

| Package | Route | Evidence | Notices | Archive |
|---|---|---|---|---|
| adler2 2.0.1 | Normal | Cargo only | T001, T002, T003 | — |
| aho-corasick 1.1.5 | Normal | PDB module | T004, T005, T006 | `libaho_corasick-fc7fc78f1f81b156.rlib` |
| aligned 0.4.3 | Normal | Cargo only | T007, T008 | — |
| aligned-vec 0.6.4 | Normal | PDB module | T009 | `libaligned_vec-ea0606dcd1b35d08.rlib` |
| anyhow 1.0.105 | Normal | PDB module | T010, T003 | `libanyhow-968c133033ede2eb.rlib` |
| ar_archive_writer 0.5.5 | Build or macro | Cargo only | T011, T314 | — |
| arg_enum_proc_macro 0.3.4 | Build or macro | Cargo only | T012 | — |
| arrayref 0.3.9 | Normal | Cargo only | T013 | — |
| arrayvec 0.7.9 | Normal | PDB module | T007, T014 | `libarrayvec-41ed51a88153f85d.rlib` |
| as-slice 0.2.1 | Normal | Cargo only | T007, T015 | — |
| ascii 1.1.0 | Normal | PDB module | T016, T017 | `libascii-3bb4837cfc194628.rlib` |
| async-channel 1.9.0 | Normal | Cargo only | T007, T003 | — |
| async-channel 2.5.0 | Normal | Cargo only | T007, T003 | — |
| async-compression 0.4.54 | Normal | Cargo only | T007, T018 | — |
| async-executor 1.14.1 | Normal | Cargo only | T007, T003 | — |
| async-fs 2.2.0 | Normal | Cargo only | T007, T003 | — |
| async-global-executor 2.4.1 | Normal | Cargo only | T007, T003 | — |
| async-io 2.6.0 | Normal | PDB module | T007, T003 | `libasync_io-832ffd1895939734.rlib` |
| async-lock 3.5.0 | Normal | Cargo only | T007, T003 | — |
| async-net 2.0.0 | Normal | PDB module | T007, T003 | `libasync_net-3b1f5e03b18dbeeb.rlib` |
| async-process 2.5.0 | Normal | PDB module | T007, T003 | `libasync_process-c32039fef86d9eae.rlib` |
| async-std 1.13.2 | Normal | Cargo only | T007, T003 | — |
| async-tar 0.5.1 | Normal | Cargo only | T007, T019 | — |
| async-task 4.7.1 | Normal | PDB module | T007, T003 | `libasync_task-587706e9cdf847e9.rlib` |
| async_zip 0.0.18 | Normal | Cargo only | T020 | — |
| atomic 0.5.3 | Normal | Cargo only | T007, T021 | — |
| atomic-waker 1.1.2 | Normal | PDB module | T007, T003, T022 | `libatomic_waker-96b359eebec69ebb.rlib` |
| autocfg 1.5.1 | Build or macro | Cargo only | T007, T023 | — |
| av-scenechange 0.14.1 | Normal | PDB module | T024 | `libav_scenechange-901123e1a6576d27.rlib` |
| av1-grain 0.2.5 | Normal | PDB module | T025 | `libav1_grain-7556935d49622b23.rlib` |
| avif-serialize 0.8.9 | Normal | PDB module | T026 | `libavif_serialize-c81e9e52a3232fef.rlib` |
| backtrace 0.3.77 | Normal | PDB module | T007, T019 | `libbacktrace-681d684335387765.rlib` |
| base64 0.22.1 | Normal | PDB module | T007, T027 | `libbase64-2e7b6f4b9b9aef76.rlib` |
| bit_field 0.10.4 | Normal | Cargo only | T028, T029 | — |
| bitflags 1.3.2 | Normal | Cargo only | T007, T030 | — |
| bitflags 2.13.2 | Normal | PDB module | T007, T030 | `libbitflags-70bfdb5d64cb7548.rlib` |
| bitstream-io 4.10.0 | Normal | Cargo only | T007, T031 | — |
| block-buffer 0.10.4 | Normal | Cargo only | T032, T033 | — |
| block-buffer 0.12.1 | Normal | Cargo only | T032, T034 | — |
| blocking 1.7.0 | Normal | PDB module | T007, T003 | `libblocking-e943f7f2f2b860df.rlib` |
| bstr 1.14.0 | Normal | Cargo only | T035, T007, T036 | — |
| built 0.8.1 | Build or macro | Cargo only | T037, T038 | — |
| bumpalo 3.20.4 | Build or macro | Metadata only | T007, T039 | — |
| bytemuck 1.25.2 | Normal | PDB module | T040, T041, T042 | `libbytemuck-94e76cafd442ca58.rlib` |
| bytemuck_derive 1.12.1 | Build or macro | Cargo only | T040, T041, T042 | — |
| byteorder-lite 0.1.0 | Normal | Cargo only | T005, T006 | — |
| bytes 1.12.2 | Normal | PDB module | T043 | `libbytes-d2510184f081bffb.rlib` |
| cc 1.12.0 | Build or macro | Cargo only | T007, T019 | — |
| cfg-if 1.0.5 | Normal | Cargo only | T007, T019 | — |
| chrono 0.4.45 | Normal | PDB module | T044 | `libchrono-e1aa4263f45bbde5.rlib` |
| chunked_transfer 1.5.0 | Normal | PDB module | T007, T045 | `libchunked_transfer-52c4f60e45b94efc.rlib` |
| circular-buffer 1.2.1 | Normal | Cargo only | T046 | — |
| collections 0.1.0 | Normal | Cargo only | T047 | — |
| color_quant 1.1.0 | Normal | PDB module | T048, T049 | `libcolor_quant-3e15e1d1d518d283.rlib` |
| compression-codecs 0.4.49 | Normal | Cargo only | T007, T018 | — |
| compression-core 0.4.34 | Normal | Cargo only | T007, T018 | — |
| concurrent-queue 2.5.0 | Normal | Cargo only | T007, T003 | — |
| const-oid 0.10.3 | Normal | Cargo only | T032, T050 | — |
| convert_case 0.4.0 | Build or macro | Cargo only | — | — |
| core_maths 0.1.1 | Normal | Cargo only | T051 | — |
| cpufeatures 0.2.17 | Normal | Cargo only | T032, T052 | — |
| cpufeatures 0.3.1 | Normal | Cargo only | T032, T050 | — |
| crc32fast 1.5.6 | Normal | PDB module | T028, T053 | `libcrc32fast-9deccee3a8b33f9d.rlib` |
| crossbeam-deque 0.8.8 | Normal | Cargo only | T007, T054 | — |
| crossbeam-epoch 0.9.21 | Normal | PDB module | T007, T054 | `libcrossbeam_epoch-ed864f0a36b91a2b.rlib` |
| crossbeam-queue 0.3.14 | Normal | Cargo only | T007, T054 | — |
| crossbeam-utils 0.8.23 | Normal | Cargo only | T007, T054 | — |
| crypto-common 0.1.7 | Normal | Cargo only | T032, T055 | — |
| crypto-common 0.2.2 | Normal | Cargo only | T032, T056 | — |
| ctor 0.4.3 | Normal | Cargo only | T057, T058 | — |
| ctor-proc-macro 0.0.6 | Build or macro | Cargo only | T057, T058 | — |
| data-url 0.3.2 | Normal | PDB module | T007, T059 | `libdata_url-1f7625921e0c12a2.rlib` |
| deflate64 0.1.12 | Normal | Cargo only | T060 | — |
| derive_more 0.99.20 | Build or macro | Cargo only | T061 | — |
| derive_refineable 0.1.0 | Build or macro | Cargo only | T047 | — |
| digest 0.10.7 | Normal | Cargo only | T032, T062 | — |
| digest 0.11.3 | Normal | Cargo only | T032, T063 | — |
| dirs 4.0.0 | Normal | PDB module | T064, T065 | `libdirs-ca4e07aa1c3f4b62.rlib` |
| dirs-sys 0.3.7 | Normal | PDB module | T064, T065 | `libdirs_sys-7156f4d3c3c53fbb.rlib` |
| displaydoc 0.2.7 | Build or macro | Cargo only | T007, T003 | — |
| dtor 0.0.6 | Normal | Cargo only | T057, T058 | — |
| dtor-proc-macro 0.0.5 | Build or macro | Cargo only | T057, T058 | — |
| dunce 1.0.5 | Normal | PDB module | T066 | `libdunce-0c24e1bcb886e7e2.rlib` |
| dyn-clone 1.0.20 | Normal | Cargo only | T010, T003 | — |
| either 1.19.0 | Normal | Cargo only | T007, T067 | — |
| embed-resource 3.0.12 | Build or macro | Cargo only | T068 | — |
| equator 0.4.2 | Normal | PDB module | T069 | `libequator-b479f691619737a5.rlib` |
| equator-macro 0.4.2 | Build or macro | Cargo only | T069 | — |
| equivalent 1.0.3 | Normal | Cargo only | T007, T070 | — |
| erased-serde 0.4.11 | Normal | Cargo only | T010, T003 | — |
| errno 0.3.15 | Normal | PDB module | T007, T071 | `liberrno-6e464374783557ed.rlib` |
| etagere 0.2.15 | Normal | PDB module | T072, T073 | `libetagere-9337b0d456a3b407.rlib` |
| euclid 0.22.14 | Normal | Cargo only | T074, T007, T075 | — |
| event-listener 2.5.3 | Normal | Cargo only | T007, T003 | — |
| event-listener 5.4.2 | Normal | PDB module | T007, T003 | `libevent_listener-ae7cda5710d5d2fa.rlib` |
| event-listener-strategy 0.5.4 | Normal | Cargo only | T007, T003 | — |
| exr 1.74.3 | Normal | PDB module | T076 | `libexr-a37eacd5138879ab.rlib` |
| fastrand 1.9.0 | Normal | Cargo only | T007, T003 | — |
| fastrand 2.5.0 | Normal | PDB module | T007, T003 | `libfastrand-d6ded900cb02dc51.rlib` |
| fax 0.2.7 | Normal | PDB module | T077 | `libfax-4dfcfb6d1862311e.rlib` |
| fdeflate 0.3.7 | Normal | PDB module | T078, T079 | `libfdeflate-581b6fb08cad1d81.rlib` |
| fearless_simd 1.4.0 | Normal | PDB module | T080, T081 | `libfearless_simd-e1471083eb6fc8f0.rlib` |
| filetime 0.2.30 | Normal | Cargo only | T007, T019 | — |
| find-msvc-tools 0.1.16 | Build or macro | Cargo only | T007, T019 | — |
| flate2 1.1.11 | Normal | PDB module | T007, T082 | `libflate2-2d57d18d4fab326a.rlib` |
| float-cmp 0.9.0 | Normal | Cargo only | T083 | — |
| float_next_after 1.0.0 | Normal | PDB module | T084 | `libfloat_next_after-752de0f5f6e2f1dd.rlib` |
| flume 0.11.1 | Normal | PDB module | T085, T003, T311, T312 | `libflume-38c766cb33f8e3d4.rlib` |
| foldhash 0.2.0 | Normal | Cargo only | T086 | — |
| fontdb 0.23.0 | Normal | PDB module | T087, T088 | `libfontdb-3751bbc80ba4003d.rlib` |
| form_urlencoded 1.2.3 | Normal | PDB module | T007, T089 | `libform_urlencoded-3ed6f2f458f1e488.rlib` |
| futf 0.1.5 | Normal | Cargo only | T007, T090 | — |
| futures 0.3.34 | Normal | Cargo only | T091, T092 | — |
| futures-channel 0.3.34 | Normal | PDB module | T091, T092, T093 | `libfutures_channel-f7dc5254099f38ae.rlib` |
| futures-core 0.3.34 | Normal | PDB module | T091, T092 | `libfutures_core-e01a346dce37cb3a.rlib` |
| futures-executor 0.3.34 | Normal | Cargo only | T091, T092 | — |
| futures-io 0.3.34 | Normal | Cargo only | T091, T092 | — |
| futures-lite 1.13.0 | Normal | Cargo only | T007, T003, T022 | — |
| futures-lite 2.6.1 | Normal | PDB module | T007, T003, T022 | `libfutures_lite-9916eaaa36e13d42.rlib` |
| futures-macro 0.3.34 | Build or macro | Cargo only | T091, T092 | — |
| futures-sink 0.3.34 | Normal | Cargo only | T091, T092 | — |
| futures-task 0.3.34 | Normal | Cargo only | T091, T092 | — |
| futures-util 0.3.34 | Normal | PDB module | T091, T092 | `libfutures_util-28e79aebfc1cae7d.rlib` |
| generic-array 0.14.7 | Normal | PDB module | T094 | `libgeneric_array-9cb519db9c1ae017.rlib` |
| getrandom 0.2.17 | Normal | Cargo only | T095, T096 | — |
| getrandom 0.3.4 | Normal | PDB module | T095, T097 | `libgetrandom-19a1e0266e8f3012.rlib` |
| getrandom 0.4.3 | Normal | PDB module | T095, T098 | `libgetrandom-189df8f49600e0c4.rlib` |
| gif 0.14.2 | Normal | PDB module | T007, T099 | `libgif-a289361c634fa8f6.rlib` |
| glam 0.30.10 | Normal | PDB module | T303, T100, T003 | `libglam-182a1a19038bda68.rlib` |
| glob 0.3.4 | Normal | PDB module | T007, T030 | `libglob-60d2bd39fe4c81e0.rlib` |
| globset 0.4.22 | Normal | PDB module | T004, T005, T006 | `libglobset-d07c726012639136.rlib` |
| gpui 0.2.2 | Normal | PDB module | T047, T101 | `libgpui-2dbe437aa55c83a0.rlib` |
| gpui_macros 0.1.0 | Build or macro | Cargo only | T047 | — |
| grid 0.18.0 | Normal | Cargo only | T102 | — |
| half 2.7.1 | Normal | PDB module | T080, T103, T307 | `libhalf-7155e2352d0feb2b.rlib` |
| hashbrown 0.17.2 | Normal | PDB module | T007, T104 | `libhashbrown-a869e01402ea92e7.rlib` |
| heck 0.5.0 | Build or macro | Cargo only | T007, T105 | — |
| home 0.5.12 | Normal | PDB module | T002, T003 | `libhome-bc50307d77a17bf1.rlib` |
| http 1.5.0 | Normal | PDB module | T106, T107 | `libhttp-a7cfffa728800f6b.rlib` |
| http-body 1.1.0 | Normal | Cargo only | T108 | — |
| http_client 0.1.0 | Normal | PDB module | T047 | `libhttp_client-f9e6fa07cbdf4acb.rlib` |
| httpdate 1.0.3 | Normal | PDB module | T109, T110 | `libhttpdate-b5a6811b58c8035b.rlib` |
| hybrid-array 0.4.15 | Normal | Cargo only | T032, T111 | — |
| icu_collections 2.4.0 | Normal | PDB module | T112 | `libicu_collections-c4ad98ea26c410a3.rlib` |
| icu_locale_core 2.4.0 | Normal | PDB module | T112 | `libicu_locale_core-c90542ec496eee20.rlib` |
| icu_normalizer 2.4.0 | Normal | PDB module | T112 | `libicu_normalizer-ee7427c1b4850900.rlib` |
| icu_normalizer_data 2.4.0 | Normal | Cargo only | T112 | — |
| icu_properties 2.4.0 | Normal | Cargo only | T112 | — |
| icu_properties_data 2.4.0 | Normal | Cargo only | T112 | — |
| icu_provider 2.4.0 | Normal | PDB module | T112 | `libicu_provider-5688ac2cb9e15705.rlib` |
| idna 1.1.0 | Normal | PDB module | T007, T059 | `libidna-45d9d4a1c7959660.rlib` |
| idna_adapter 1.2.2 | Normal | Cargo only | T007, T113 | — |
| image 0.25.10 | Normal | PDB module | T078, T079, T304, T305 | `libimage-b76ea6df1114df9a.rlib` |
| image-webp 0.2.4 | Normal | PDB module | T078, T079 | `libimage_webp-681b21d0ff7ed53d.rlib` |
| imagesize 0.13.0 | Normal | PDB module | T114 | `libimagesize-383bb2a8c992ded0.rlib` |
| imgref 1.12.3 | Normal | PDB module | T115, T066 | `libimgref-79359b6169863ab0.rlib` |
| indexmap 2.14.2 | Normal | Cargo only | T007, T116 | — |
| inventory 0.3.25 | Normal | PDB module | T010, T003 | `libinventory-db0c67380cc270f5.rlib` |
| itertools 0.14.0 | Normal | Cargo only | T007, T067, T313 | — |
| itoa 1.0.19 | Normal | PDB module | T010, T003 | `libitoa-5395289a61ac783f.rlib` |
| jobserver 0.1.35 | Build or macro | Metadata only | T007, T019 | — |
| kurbo 0.11.3 | Normal | PDB module | T117, T081 | `libkurbo-1f64f6b7dc0be38a.rlib` |
| kv-log-macro 1.0.7 | Normal | Cargo only | T118, T119 | — |
| lazy_static 1.5.1 | Normal | Cargo only | T007, T003, T306 | — |
| lebe 0.5.3 | Normal | Cargo only | T120 | — |
| libc 0.2.191 | Normal | Cargo only | T010, T121 | — |
| libdeflate-sys 1.27.1 | Normal | PDB module | T007, T122 | `liblibdeflate_sys-483857b1ce9dfade.rlib` |
| libdeflater 1.27.1 | Normal | PDB module | T007 | `liblibdeflater-dfdf5f2e948bf4d6.rlib` |
| libm 0.2.16 | Normal | PDB module | T123, T124, T125, T126, T127, T128, T129, T130, T131, T132, T133, T134, T135 | `liblibm-04bc6009b3d7215e.rlib` |
| litemap 0.8.3 | Normal | Cargo only | T112 | — |
| lock_api 0.4.14 | Normal | Cargo only | T007, T021 | — |
| log 0.4.35 | Normal | PDB module | T007, T030 | `liblog-8172a0456beea7c5.rlib` |
| loop9 0.1.5 | Normal | Cargo only | T136 | — |
| lyon 1.0.19 | Normal | Cargo only | T137, T138 | — |
| lyon_algorithms 1.0.22 | Normal | PDB module | T137, T138 | `liblyon_algorithms-310499b9d6db2a8f.rlib` |
| lyon_geom 1.0.20 | Normal | Cargo only | T137, T138 | — |
| lyon_path 1.0.19 | Normal | PDB module | T137, T138 | `liblyon_path-a1ed5f3fc621a489.rlib` |
| lyon_tessellation 1.0.23 | Normal | PDB module | T137, T138, T139 | `liblyon_tessellation-b9df25522b78faec.rlib` |
| lz4_flex 0.13.2 | Normal | PDB module | T140 | `liblz4_flex-e9eda075ecb4a810.rlib` |
| mac 0.1.1 | Normal | Cargo only | — | — |
| maybe-rayon 0.1.1 | Normal | Cargo only | T141 | — |
| md-5 0.10.6 | Normal | Cargo only | T032, T142 | — |
| memchr 2.8.3 | Normal | PDB module | T004, T005, T006 | `libmemchr-929aa6fbf2e03823.rlib` |
| memmap2 0.9.12 | Normal | PDB module | T143, T144 | `libmemmap2-539fd78bbb21a664.rlib` |
| mime 0.3.18 | Build or macro | Cargo only | T007, T145 | — |
| mime_guess 2.0.5 | Build or macro | Cargo only | T146 | — |
| miniz_oxide 0.8.9 | Normal | PDB module | T147, T078, T148, T149 | `libminiz_oxide-e0031503294728ff.rlib` |
| miniz_oxide 0.9.1 | Normal | PDB module | T147, T078, T148, T149 | `libminiz_oxide-a947bd23fb5d5f1e.rlib` |
| moxcms 0.8.1 | Normal | PDB module | T150, T151, T152, T153, T154, T155, T156, T157, T158, T159 | `libmoxcms-c776130d6ac07559.rlib` |
| multiversion 0.8.1 | Normal | Cargo only | T117, T160 | — |
| multiversion-macros 0.8.1 | Build or macro | Cargo only | T117, T160 | — |
| nanorand 0.7.0 | Normal | Cargo only | T161 | — |
| new_debug_unreachable 1.0.6 | Normal | Cargo only | T162 | — |
| no_std_io2 0.9.4 | Normal | Cargo only | T028, T163 | — |
| nom 8.0.0 | Normal | Cargo only | T164 | — |
| noop_proc_macro 0.3.0 | Build or macro | Cargo only | T165 | — |
| ntapi 0.4.3 | Normal | Metadata only | T166, T167 | — |
| nu-ansi-term 0.50.3 | Normal | Cargo only | T168 | — |
| num-bigint 0.4.8 | Normal | PDB module | T007, T030 | `libnum_bigint-5955be4ba9978e42.rlib` |
| num-derive 0.4.2 | Build or macro | Cargo only | T007, T030 | — |
| num-integer 0.1.47 | Normal | PDB module | T007, T030 | `libnum_integer-163441bd9e726e0d.rlib` |
| num-rational 0.4.2 | Normal | Cargo only | T007, T030 | — |
| num-traits 0.2.19 | Normal | Cargo only | T007, T030 | — |
| num_cpus 1.17.0 | Normal | PDB module | T007, T169 | `libnum_cpus-082d7e67e7e8e9ab.rlib` |
| object 0.39.1 | Build or macro | Cargo only | T007, T170 | — |
| once_cell 1.21.4 | Normal | PDB module | T007, T003 | `libonce_cell-6b762243b9aeb648.rlib` |
| parking 2.2.1 | Normal | PDB module | T007, T003, T171 | `libparking-1f1999cdfef50cd9.rlib` |
| parking_lot 0.12.5 | Normal | PDB module | T007, T021 | `libparking_lot-ae15e03f89b3d841.rlib` |
| parking_lot_core 0.9.12 | Normal | PDB module | T007, T021 | `libparking_lot_core-799232bbbcbd6574.rlib` |
| paste 1.0.15 | Build or macro | Cargo only | T010, T003 | — |
| pastey 0.1.1 | Build or macro | Cargo only | T010, T003 | — |
| percent-encoding 2.3.2 | Normal | PDB module | T007, T059 | `libpercent_encoding-30a96611a34fa555.rlib` |
| perf 0.1.0 | Build or macro | Cargo only | T047 | — |
| pico-args 0.5.0 | Normal | Cargo only | T172 | — |
| pin-project 1.2.0 | Normal | Cargo only | T078, T003 | — |
| pin-project-internal 1.2.0 | Build or macro | Cargo only | T078, T003 | — |
| pin-project-lite 0.2.18 | Normal | Cargo only | T078, T003 | — |
| pin-utils 0.1.1 | Normal | Cargo only | T173, T174 | — |
| piper 0.2.5 | Normal | PDB module | T007, T003 | `libpiper-31973acae3727e78.rlib` |
| pnblock 0.1.0 | Normal | PDB module | T117, T175 | `libpnblock-817a6f2e33b2d039.rlib` |
| png 0.17.16 | Normal | PDB module | T007, T176 | `libpng-3c90fcce89d7e711.rlib` |
| png 0.18.1 | Normal | PDB module | T007, T176 | `libpng-62e1a43c562de86d.rlib` |
| polling 3.11.0 | Normal | PDB module | T007, T003 | `libpolling-b0ff18b0da7799e2.rlib` |
| pollster 0.2.5 | Normal | Cargo only | T007, T177 | — |
| postage 0.5.0 | Normal | Cargo only | T178 | — |
| potential_utf 0.1.6 | Normal | PDB module | T112 | `libpotential_utf-a45d55e4bfdb5932.rlib` |
| ppv-lite86 0.2.21 | Normal | Cargo only | T179, T180 | — |
| proc-macro2 1.0.107 | Build or macro | Cargo only | T010, T003 | — |
| profiling 1.0.18 | Normal | Cargo only | T181, T182 | — |
| profiling-procmacros 1.0.18 | Build or macro | Cargo only | T181, T182 | — |
| psm 0.1.32 | Normal | PDB module | T183, T184 | `libpsm-08548e0dc92cf291.rlib` |
| pxfm 0.1.30 | Normal | PDB module | T150, T151, T157, T153, T185, T156, T158 | `libpxfm-7408b4fc8e5df9a1.rlib` |
| qoi 0.4.1 | Normal | PDB module | T186, T187 | `libqoi-8f3c8af01dbcd191.rlib` |
| quick-error 2.0.1 | Normal | Cargo only | T028, T188 | — |
| quick-xml 0.41.0 | Normal | PDB module | T189 | `libquick_xml-0727059d53cf02d4.rlib` |
| quote 1.0.47 | Build or macro | Cargo only | T010, T003 | — |
| rand 0.9.5 | Normal | PDB module | T190, T191, T192 | `librand-4dfefb5e0b7c675c.rlib` |
| rand_chacha 0.9.0 | Normal | PDB module | T190, T191, T192 | `librand_chacha-0b7f74693e2a7f88.rlib` |
| rand_core 0.6.4 | Normal | Metadata only | T190, T193, T192 | — |
| rand_core 0.9.5 | Normal | Cargo only | T190, T193, T192 | — |
| rav1e 0.8.1 | Normal | PDB module | T194 | `librav1e-94d810f5cad5c747.rlib` |
| ravif 0.13.0 | Normal | PDB module | T195 | `libravif-e6acf798c7ac967d.rlib` |
| raw-window-handle 0.6.2 | Normal | Cargo only | T078, T196, T197 | — |
| rayon 1.12.0 | Normal | Cargo only | T007, T198 | — |
| rayon-core 1.13.0 | Normal | PDB module | T007, T198 | `librayon_core-19f50bbb0605f225.rlib` |
| ref-cast 1.0.27 | Normal | Cargo only | T010, T003 | — |
| ref-cast-impl 1.0.27 | Build or macro | Cargo only | T010, T003 | — |
| refineable 0.1.0 | Normal | Cargo only | T047 | — |
| regex 1.13.2 | Normal | PDB module | T007, T030 | `libregex-6d95f09b485e62a8.rlib` |
| regex-automata 0.4.19 | Normal | PDB module | T007, T030 | `libregex_automata-051667f16b08da99.rlib` |
| regex-syntax 0.8.12 | Normal | PDB module | T007, T030, T199 | `libregex_syntax-dbbc0e085c1654fe.rlib` |
| resvg 0.45.1 | Normal | PDB module | T080, T200 | `libresvg-0c1122f7dec7fcee.rlib` |
| rfd 0.17.2 | Normal | PDB module | T201, T202 | `librfd-23606841f49d39ea.rlib` |
| rgb 0.8.53 | Normal | Cargo only | T203 | — |
| rmp 0.8.15 | Normal | PDB module | T204 | `librmp-8275806bfa0eac9b.rlib` |
| roxmltree 0.20.0 | Normal | PDB module | T007, T205 | `libroxmltree-5a477b254cea70fa.rlib` |
| rust-embed 8.14.0 | Normal | Cargo only | T206 | — |
| rust-embed-impl 8.14.0 | Build or macro | Cargo only | T206 | — |
| rust-embed-utils 8.14.0 | Normal | Cargo only | T206 | — |
| rustc-demangle 0.1.28 | Normal | PDB module | T007, T019 | `librustc_demangle-9a45bb742ccbe8a8.rlib` |
| rustc-hash 2.1.3 | Normal | Cargo only | T010, T003 | — |
| rustc_version 0.4.1 | Build or macro | Cargo only | T007, T021 | — |
| rustix 1.1.6 | Normal | PDB module | T207, T007, T208, T003 | `librustix-274e316e41ce2670.rlib` |
| rustversion 1.0.23 | Build or macro | Metadata only | T010, T003 | — |
| rustybuzz 0.20.1 | Normal | PDB module | T209, T210 | `librustybuzz-742a31752fd3d6d5.rlib` |
| ryu 1.0.23 | Normal | PDB module | T010, T211 | `libryu-e11ef43fb1da01e5.rlib` |
| same-file 1.0.6 | Normal | PDB module | T004, T212, T006 | `libsame_file-269821a4d14b82ab.rlib` |
| scheduler 0.1.0 | Normal | PDB module | T047 | `libscheduler-86d636a2dd6dcd72.rlib` |
| schemars 1.2.3 | Normal | PDB module | T213, T214 | `libschemars-042c12b3a29a463c.rlib` |
| schemars_derive 1.2.3 | Build or macro | Cargo only | T213 | — |
| scopeguard 1.2.0 | Normal | Cargo only | T007, T215 | — |
| semver 1.0.28 | Normal | Cargo only | T010, T003 | — |
| serde 1.0.229 | Normal | PDB module | T010, T003 | `libserde-0591b38f66e5cabe.rlib` |
| serde_core 1.0.229 | Normal | PDB module | T010, T003 | `libserde_core-ade2493e08d4cc02.rlib` |
| serde_derive 1.0.229 | Build or macro | Cargo only | T010, T003 | — |
| serde_derive_internals 0.30.0 | Build or macro | Cargo only | T010, T003 | — |
| serde_fmt 1.1.0 | Normal | PDB module | T007, T216 | `libserde_fmt-6def8195b109063b.rlib` |
| serde_json 1.0.154 | Normal | PDB module | T010, T003, T308 | `libserde_json-a78501cb991d3e6d.rlib` |
| serde_json_lenient 0.2.4 | Normal | PDB module | T010, T003, T308 | `libserde_json_lenient-cef761c080d03af2.rlib` |
| serde_spanned 1.1.3 | Build or macro | Cargo only | T217, T218 | — |
| serde_urlencoded 0.7.1 | Normal | Cargo only | T010, T219 | — |
| sha1_smol 1.0.1 | Normal | PDB module | T220, T221, T222 | `libsha1_smol-274c4f632f99134f.rlib` |
| sha2 0.10.9 | Normal | PDB module | T032, T142 | `libsha2-19e71279eeb46d82.rlib` |
| sha2 0.11.2 | Normal | Cargo only | T032, T223 | — |
| sharded-slab 0.1.7 | Normal | Cargo only | T224 | — |
| shlex 1.3.0 | Normal | PDB module | T225, T226 | `libshlex-7d5ec234a01bacc4.rlib` |
| shlex 2.0.1 | Build or macro | Cargo only | T225, T226 | — |
| simd-adler32 0.3.10 | Normal | PDB module | T227 | `libsimd_adler32-f00363dce14327f4.rlib` |
| simd_helpers 0.1.1 | Build or macro | Cargo only | T228, T229 | — |
| simplecss 0.2.2 | Normal | PDB module | T230, T007, T231 | `libsimplecss-52b016f377d15a94.rlib` |
| siphasher 1.0.4 | Normal | Cargo only | T232, T117, T233, T309, T310 | — |
| slab 0.4.12 | Normal | Cargo only | T234 | — |
| slotmap 1.1.1 | Normal | PDB module | T235 | `libslotmap-620fc568da5deb2f.rlib` |
| smallvec 1.16.6 | Normal | Cargo only | T007, T236 | — |
| smol 2.0.2 | Normal | Cargo only | T007, T003 | — |
| spin 0.10.1 | Normal | Cargo only | T237 | — |
| spin 0.9.9 | Normal | Cargo only | T237 | — |
| stable_deref_trait 1.2.1 | Normal | Cargo only | T007, T238 | — |
| stacker 0.1.25 | Normal | PDB module | T007, T019 | `libstacker-71a3e604d3c5db3b.rlib` |
| stacksafe 0.1.4 | Normal | PDB module | T115 | `libstacksafe-d11c7f4bc9a1fdb0.rlib` |
| stacksafe-macro 0.1.4 | Normal | Cargo only | — | — |
| stacksafe-macro 1.0.3 | Build or macro | Cargo only | T115 | — |
| static_assertions 1.1.0 | Normal | Cargo only | T117, T239 | — |
| strict-num 0.1.1 | Normal | Cargo only | T240 | — |
| strum 0.27.2 | Normal | Cargo only | T241 | — |
| strum_macros 0.27.2 | Build or macro | Cargo only | T241 | — |
| subtle 2.6.1 | Normal | Metadata only | T242 | — |
| sum_tree 0.1.0 | Normal | Cargo only | T047 | — |
| sval 2.22.0 | Normal | Metadata only | T007, T243 | — |
| sval_buffer 2.22.0 | Normal | Metadata only | T007, T243 | — |
| sval_dynamic 2.22.0 | Normal | Metadata only | T007, T243 | — |
| sval_fmt 2.22.0 | Normal | Metadata only | T007, T243 | — |
| sval_json 2.22.0 | Normal | Metadata only | T007, T243 | — |
| sval_nested 2.22.0 | Normal | Metadata only | T007, T243 | — |
| sval_ref 2.22.0 | Normal | Metadata only | T007, T243 | — |
| sval_serde 2.22.0 | Normal | Metadata only | T007, T243 | — |
| svg_fmt 0.4.5 | Normal | PDB module | T244 | `libsvg_fmt-3e5976cb97dca11e.rlib` |
| svgtypes 0.15.3 | Normal | PDB module | T245, T007, T246 | `libsvgtypes-1223b9b356144846.rlib` |
| syn 2.0.119 | Build or macro | Cargo only | T010, T003 | — |
| syn 3.0.10 | Build or macro | Cargo only | T010, T003 | — |
| synstructure 0.14.0 | Build or macro | Cargo only | T247 | — |
| sysinfo 0.31.4 | Normal | Metadata only | T248 | — |
| taffy 0.9.0 | Normal | PDB module | T249 | `libtaffy-d143596b62e36f6d.rlib` |
| take-until 0.2.0 | Normal | Cargo only | T250 | — |
| target-features 0.1.6 | Normal | Cargo only | T117, T251 | — |
| tempfile 3.27.0 | Normal | PDB module | T007, T252 | `libtempfile-e2b2c4929d4fd80f.rlib` |
| tendril 0.4.3 | Normal | Cargo only | T007, T090 | — |
| texpresso 2.0.2 | Normal | PDB module | T253, T254 | `libtexpresso-c04894669ed20f8b.rlib` |
| thiserror 1.0.69 | Normal | Cargo only | T010, T003 | — |
| thiserror 2.0.21 | Normal | Cargo only | T010, T003 | — |
| thiserror-impl 1.0.69 | Build or macro | Cargo only | T010, T003 | — |
| thiserror-impl 2.0.21 | Build or macro | Cargo only | T010, T003 | — |
| thread_local 1.1.10 | Normal | Cargo only | T007, T021 | — |
| tiff 0.11.3 | Normal | PDB module | T255, T256 | `libtiff-36d900fa89b38994.rlib` |
| tiny-skia 0.11.4 | Normal | PDB module | T257 | `libtiny_skia-16d91171118d3590.rlib` |
| tiny-skia-path 0.11.4 | Normal | PDB module | T257 | `libtiny_skia_path-d7c35988be7cb54b.rlib` |
| tiny_http 0.12.0 | Normal | PDB module | T007, T258 | `libtiny_http-e0a6b70b8a8805f7.rlib` |
| tinystr 0.8.5 | Normal | Cargo only | T112 | — |
| tinyvec 1.13.3 | Normal | Cargo only | T117, T058, T042 | — |
| toml 1.2.3+spec-1.1.0 | Build or macro | Cargo only | T217, T218 | — |
| toml_datetime 1.1.3+spec-1.1.0 | Build or macro | Cargo only | T217, T218 | — |
| toml_parser 1.1.7+spec-1.1.0 | Build or macro | Cargo only | T217, T218 | — |
| toml_writer 1.2.0+spec-1.1.0 | Build or macro | Cargo only | T217, T218 | — |
| tracing 0.1.44 | Normal | Cargo only | T259 | — |
| tracing-attributes 0.1.31 | Build or macro | Cargo only | T259 | — |
| tracing-core 0.1.36 | Normal | Cargo only | T259, T237 | — |
| tracing-log 0.2.0 | Normal | Cargo only | T259 | — |
| tracing-subscriber 0.3.23 | Normal | Cargo only | T259, T260 | — |
| ttf-parser 0.25.1 | Normal | PDB module | T007, T246 | `libttf_parser-61074b9556b298e4.rlib` |
| twox-hash 2.1.5 | Normal | Cargo only | T261 | — |
| typeid 1.0.3 | Normal | Cargo only | T010, T003 | — |
| typenum 1.20.1 | Normal | Cargo only | T262, T263, T264 | — |
| unicase 2.10.0 | Normal | PDB module | T007, T265 | `libunicase-0d3393aefb958760.rlib` |
| unicode-bidi 0.3.18 | Normal | PDB module | T266, T267, T007, T105 | `libunicode_bidi-b233622c2275f480.rlib` |
| unicode-bidi-mirroring 0.4.0 | Normal | PDB module | T007, T087 | `libunicode_bidi_mirroring-f226b4448ccd428f.rlib` |
| unicode-ccc 0.4.0 | Normal | PDB module | T007, T087 | `libunicode_ccc-c7fab519f76dd355.rlib` |
| unicode-ident 1.0.27 | Normal | Cargo only | T010, T003, T268 | — |
| unicode-properties 0.1.5 | Normal | PDB module | T269, T007, T105, T270, T309 | `libunicode_properties-02ac0e2a4c8b196b.rlib` |
| unicode-script 0.5.9 | Normal | PDB module | T271, T272 | `libunicode_script-9258e2a45585cd70.rlib` |
| unicode-vo 0.1.0 | Normal | PDB module | T007, T231 | `libunicode_vo-2ee0bfa252fd096d.rlib` |
| url 2.5.9 | Normal | PDB module | T007, T059 | `liburl-09b874ac39468814.rlib` |
| usvg 0.45.1 | Normal | PDB module | T080, T200 | `libusvg-b84fe51716597495.rlib` |
| utf-8 0.7.6 | Normal | Cargo only | T010, T003 | — |
| utf8_iter 1.1.0 | Normal | Cargo only | T273, T117, T274 | — |
| utf_types 1.0.0 | Normal | PDB module | T275, T117, T274 | `libutf_types-78a7229cd62c9155.rlib` |
| util 0.1.0 | Normal | PDB module | T047 | `libutil-c53db4199408ed46.rlib` |
| util_macros 0.1.0 | Build or macro | Cargo only | T047 | — |
| uuid 1.29.3 | Normal | PDB module | T007, T276, T277 | `libuuid-d7ce28cb2a9c7031.rlib` |
| v_frame 0.3.9 | Normal | Cargo only | T278 | — |
| value-bag 1.14.1 | Normal | PDB module | T007, T243 | `libvalue_bag-7670660dd79831a0.rlib` |
| value-bag-serde1 1.14.1 | Normal | Cargo only | T007, T243 | — |
| value-bag-sval2 1.14.1 | Normal | Metadata only | T007, T243 | — |
| version_check 0.9.5 | Build or macro | Cargo only | T007, T279 | — |
| vswhom 0.1.0 | Build or macro | Cargo only | T280 | — |
| vswhom-sys 0.1.3 | Build or macro | Cargo only | T280 | — |
| waker-fn 1.2.0 | Normal | Cargo only | T007, T003 | — |
| walkdir 2.5.1 | Normal | PDB module | T004, T005, T006 | `libwalkdir-beecc91f914152ca.rlib` |
| wasm-bindgen 0.2.130 | Normal | Metadata only | T007, T019 | — |
| wasm-bindgen-macro 0.2.130 | Build or macro | Metadata only | T007, T019 | — |
| wasm-bindgen-macro-support 0.2.130 | Build or macro | Metadata only | T007, T019 | — |
| wasm-bindgen-shared 0.2.130 | Normal | Metadata only | T007, T019 | — |
| weezl 0.1.12 | Normal | PDB module | T007, T281 | `libweezl-d39fdd6b6bbcfc95.rlib` |
| which 6.0.3 | Normal | PDB module | T282 | `libwhich-35c8549df217a757.rlib` |
| winapi 0.3.9 | Normal | Cargo only | T028, T283 | — |
| winapi-util 0.1.11 | Normal | PDB module | T004, T212, T006 | `libwinapi_util-728ec913755467f4.rlib` |
| windows 0.57.0 | Normal | Metadata only | T284, T210 | — |
| windows 0.61.3 | Normal | PDB module | T284, T210 | `libwindows-65397e51ce6ac24f.rlib` |
| windows-capture 1.5.0 | Normal | Metadata only | T285 | — |
| windows-collections 0.2.0 | Normal | Cargo only | T284, T210 | — |
| windows-core 0.57.0 | Normal | Metadata only | T284, T210 | — |
| windows-core 0.61.2 | Normal | PDB module | T284, T210 | `libwindows_core-7580960052585d3b.rlib` |
| windows-future 0.2.1 | Normal | Cargo only | T284, T210 | — |
| windows-implement 0.57.0 | Build or macro | Metadata only | T284, T210 | — |
| windows-implement 0.60.2 | Build or macro | Cargo only | T284, T210 | — |
| windows-interface 0.57.0 | Build or macro | Metadata only | T284, T210 | — |
| windows-interface 0.59.3 | Build or macro | Cargo only | T284, T210 | — |
| windows-link 0.1.3 | Normal | Cargo only | T284, T210 | — |
| windows-link 0.2.1 | Normal | Cargo only | T284, T210 | — |
| windows-numerics 0.2.0 | Normal | Cargo only | T284, T210 | — |
| windows-registry 0.5.3 | Normal | PDB module | T284, T210 | `libwindows_registry-eaa97d86263e573e.rlib` |
| windows-result 0.1.2 | Normal | Metadata only | T284, T210 | — |
| windows-result 0.3.4 | Normal | PDB module | T284, T210 | `libwindows_result-b88127e6d19233dd.rlib` |
| windows-strings 0.4.2 | Normal | PDB module | T284, T210 | `libwindows_strings-d5dc3934b23d0519.rlib` |
| windows-sys 0.61.2 | Normal | PDB module | T284, T210 | `libwindows_sys-68924e47ef5ca075.rlib` |
| windows-targets 0.52.6 | Normal | Metadata only | T284, T210 | — |
| windows-threading 0.1.0 | Normal | Cargo only | T284, T210 | — |
| windows_x86_64_msvc 0.52.6 | Normal | Metadata only | T284, T210 | — |
| winnow 1.0.5 | Build or macro | Cargo only | T286 | — |
| winreg 0.56.0 | Build or macro | Cargo only | T287 | — |
| winsafe 0.0.19 | Normal | PDB module | T288 | `libwinsafe-d4fdd8a691e3ea97.rlib` |
| writeable 0.6.4 | Normal | Cargo only | T112 | — |
| xmlwriter 0.1.0 | Normal | PDB module | T289 | `libxmlwriter-809a0c7548450308.rlib` |
| y4m 0.8.0 | Normal | PDB module | T290 | `liby4m-fead3a5e17c5dc9e.rlib` |
| yoke 0.8.4 | Normal | PDB module | T112 | `libyoke-392a469444c7a8e1.rlib` |
| yoke-derive 0.8.4 | Build or macro | Cargo only | T112 | — |
| zed-scap 0.0.8-zed | Normal | Metadata only | T291 | — |
| zerocopy 0.8.66 | Normal | Cargo only | T292, T293, T294 | — |
| zerocopy-derive 0.8.66 | Build or macro | Cargo only | T292, T293, T294 | — |
| zerofrom 0.1.8 | Normal | Cargo only | T112 | — |
| zerofrom-derive 0.1.8 | Build or macro | Cargo only | T112 | — |
| zerotrie 0.2.5 | Normal | PDB module | T112 | `libzerotrie-34f0d35d93a04499.rlib` |
| zerovec 0.11.9 | Normal | Cargo only | T112 | — |
| zerovec-derive 0.11.7 | Build or macro | Cargo only | T112 | — |
| zip 4.6.1 | Normal | PDB module | T295 | `libzip-a34dcc66cab6e2fb.rlib` |
| zlib-rs 0.6.9 | Normal | Metadata only | T296 | — |
| zlog 0.1.0 | Normal | Cargo only | T297 | — |
| zmij 1.0.23 | Normal | PDB module | T003 | `libzmij-808d80d07cbea11c.rlib` |
| ztracing 0.1.0 | Normal | Cargo only | T298, T047, T297 | — |
| ztracing_macro 0.1.0 | Build or macro | Cargo only | T298, T047, T297 | — |
| zune-core 0.5.3 | Normal | PDB module | T115, T299, T300 | `libzune_core-f8b73e9ab1cf55aa.rlib` |
| zune-inflate 0.2.54 | Normal | PDB module | T301, T302, T315, T316 | `libzune_inflate-aef665fa56ba2c59.rlib` |
| zune-jpeg 0.5.15 | Normal | PDB module | T115, T299, T300 | `libzune_jpeg-b0789e33c22b099f.rlib` |
