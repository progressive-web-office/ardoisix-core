<!-- SPDX-FileCopyrightText: 2026 Progressive Web Office contributors -->
<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Source tree

This crate validates paths and resolves local Markdown targets against a supplied
list. It performs no filesystem, network or permission operations. Every result
keeps the original path spelling; the host controls which entries it supplies.
Relative `.` and `..` segments are resolved from the actual note directory;
escaping the tree, external schemes, malformed percent escapes, invalid UTF-8,
absolute paths and backslashes are refused. Fragments are returned separately;
queries do not affect the target path. `resolve_decoded` is for native parsers
that already decoded the path and must not decode it twice.

For Markdown image references written with literal Windows separators, the
opt-in `resolve_windows_image` method accepts ordinary relative components
separated by backslashes or slashes without changing the written reference.
It rejects dot segments, traversal, UNC and drive paths, URLs, controls and
percent-encoded separators. The caller must restrict its use to image targets;
the ordinary resolver remains strict.

Comparison uses NFC and Unicode default full case folding. The pinned folding
table is Unicode 16.0 (`caseless` 0.2.2); normalization is Unicode 18.0
(`unicode-normalization` 0.1.26). Case mappings introduced after Unicode 16
are not covered by the pinned folding table. This policy is stricter than the
native notebook's earlier NFC-plus-lowercase comparison; ambiguous trees are
refused rather than choosing an entry. It does not emulate every filesystem's
additional filename rules. Symlinks and filesystem containment must be checked
by the host before reads or writes.

Inputs are limited to 100,000 entries, 16 MiB of path bytes, 200,000 indexed
nodes, 64 path components and 4,096 UTF-8 bytes per path. The JSON boundary is
limited to 32 MiB; at most eight prepared indexes may coexist, with a combined
100,000 entries, 200,000 indexed nodes and 16 MiB of path bytes. These limits are not an upper bound on
the WebAssembly engine's total memory use. Call `dispose()` when a vault is
closed or access is revoked. This invalidates the index; it is not a guarantee
that every previous copy of a path is erased from JavaScript or engine memory.

## Browser API

The host provides trusted module bytes; the adapter performs no fetch:

```js
import {createSourceTree} from './source-tree.mjs'
const api = await createSourceTree(wasmBytes)
const made = api.prepare([{path:'Ciel/Lune.md',kind:'file'},
                          {path:'Images/ciel.png',kind:'file'}])
if (made.ok) {
  const found = made.index.resolve('Ciel/Lune.md','../Images/ciel.png')
  // found: {ok:true,value:{path:'Images/ciel.png',fragment:null}}
  made.index.dispose()
}
```

`api.validate(entries)` and `api.resolve(entries,note,reference)` are
stateless alternatives; the latter rebuilds the index on each call. Failures
are `{ok:false,error}`. A prepared index used after disposal returns
`missing_index`. These methods are synchronous once `createSourceTree` has
instantiated the supplied bytes. The ABI is internal to this adapter; do not
call exported memory functions directly or share the underlying instance with
untrusted code. Authorization, revisions, sessions and synchronization remain
the caller's responsibility.

Use `api.resolveWindowsImage(entries, note, reference)` or
`made.index.resolveWindowsImage(note, reference)` only for the Windows image
case described above.

## Build and verification

Use the checked-in `Cargo.lock` and a pinned Rust toolchain. With
`wasm32-unknown-unknown` installed:

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
SOURCE_DATE_EPOCH=0 RUSTFLAGS="--remap-path-prefix=$PWD=/source" \
  cargo build --locked --release --target wasm32-unknown-unknown -p ardoisix-source-tree
node crates/ardoisix-source-tree/tests/web.mjs \
  target/wasm32-unknown-unknown/release/ardoisix_source_tree.wasm
```

Pin the resulting SHA-256, toolchain and dependency notices in each distribution.
The crate is AGPL-3.0-or-later; its pinned dependencies and license expressions
are listed in [third-party notices](THIRD_PARTY.md).
