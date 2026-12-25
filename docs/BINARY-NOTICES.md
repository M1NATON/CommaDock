# Reproducing Windows binary notices

The generated notice payload lives in docs/binary-release and is intentionally not tracked.
A binary installer must contain it, or an equivalent complete dependency attribution packet.

1. Prepare assets with the repository asset setup script. Retain the pinned model manifest
   and the ONNX Runtime release ZIP, or retain its verified LICENSE and ThirdPartyNotices.txt.
2. On the exact source revision to be shipped, generate Cargo metadata without building:
   `cargo metadata --manifest-path app/Cargo.toml --locked --offline --filter-platform x86_64-pc-windows-msvc --format-version 1`.
   Cache the result locally; do not publish it raw because it contains machine paths.
3. Starting from resolve.root, traverse resolve.nodes.dep_kinds. Record package name,
   version, SPDX expression, source URL, Cargo.lock registry checksum, enabled features,
   and runtime/build/dev roles. Use a conservative superset of resolved packages.
   Do not include manifest_path or local repository file URLs in the published inventory.
4. Copy license, copyright, notice, COPYING, AUTHORS, UNLICENSE and PATENTS documents
   from the exact unpacked Cargo registry packages, retaining nested paths. Where absent,
   retrieve the license from the revision in .cargo_vcs_info.json, not just upstream main.
   Where a crate's own archive declares a license but supplies no standalone text,
   preserve its author metadata and source archive and include the applicable standard
   permission text, explicitly distinguishing supplied facts from any inferred attribution.
5. For MPL-2.0 dependencies, preserve the unmodified corresponding source archive.
   Include spellbook 0.4.2, fxtranslate 0.5.0 and option-ext 0.2.0. Verify archive bytes against
   Cargo.lock SHA-256. Include the applicable MPL license. Changes to these sources must
   also be made available under MPL as applicable.
6. Copy the application LICENSE, docs/licenses/Lucide.txt and ONNX Runtime upstream
   LICENSE and ThirdPartyNotices.txt. Copy verified, pinned model-card metadata and
   the model lockfile/provenance. Do not copy model weights into the notices archive.
7. Include an index of all packages and the audited application revision plus Cargo.lock
   SHA-256. Include the exact project source archive corresponding to the distributed binary,
   or an immutable public source URL. Accompany the notices with the installer runtime
   redistribution document (Microsoft Visual C++ app-local CRT and Inno Setup).
8. Verify the legal directory contains all recorded notice files, both MPL sources, and
   no machine paths or personal files. Review any new license expression or missing notice
   before packaging. The original audit had 502 reachable packages, including 478 reachable
   along normal dependency paths. A changed Cargo.lock requires a new audit.

This recipe describes the audit, not a legal opinion. The exact generated files from the
audited release should be kept with its installer. Do not reuse the bundle after updating
dependencies without checking that the dependency inventory and notices still match.
