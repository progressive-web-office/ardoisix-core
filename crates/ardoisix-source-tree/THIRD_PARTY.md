<!-- SPDX-FileCopyrightText: 2026 Progressive Web Office contributors -->
<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Source-tree third-party notices

The source-tree crate is AGPL-3.0-or-later. Its exact dependency versions and
checksums are in the workspace `Cargo.lock`. The WebAssembly distribution must
include the license texts and copyright notices from these packages; the
license expression is not a substitute for those texts.

| Package | Version | License expression |
| --- | --- | --- |
| caseless | 0.2.2 | MIT |
| unicode-normalization | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| serde | 1.0.229 | MIT OR Apache-2.0 |
| serde_core | 1.0.229 | MIT OR Apache-2.0 |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 |
| serde_json | 1.0.154 | MIT OR Apache-2.0 |
| itoa | 1.0.19 | MIT OR Apache-2.0 |
| memchr | 2.8.4 | Unlicense OR MIT |
| zmij | 1.0.23 | MIT |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |

The procedural-macro packages execute during compilation and do not run in the
WebAssembly module. Unicode normalization and case folding use different pinned
Unicode table versions; see the [API documentation](README.md).
