# Ardoisix Core

Shared Rust libraries for native and browser applications. The crates can be built for `wasm32-unknown-unknown`.

- **ardoisix-bases** parses a Markdown note's properties and evaluates filters, expressions and views from a YAML `.base` definition. Supply the note sources in memory using `NoteFile::markdown`, construct a `Vault`, then call `parse_base` and `run` with a `Query`. The host supplies the clock. See [the view tests](crates/ardoisix-bases/tests/views.rs).
- **ardoisix-domain** evaluates access and proposal decisions from facts supplied by the host. An access decision requires a trusted host to enforce it.
- **ardoisix-source-tree** validates a complete list of file and directory paths in memory, rejects ambiguous NFC/case-folded names and file/directory conflicts, and resolves local Markdown references against the original spelling of a note's parent. It has no filesystem or network access. See [the source-tree API](crates/ardoisix-source-tree/README.md).

The libraries do not provide a filesystem, vault format, encryption service, network transport or user interface. Consumers select the package they need and pin the Git dependency to a commit. The source-tree package includes a JavaScript adapter for its WebAssembly build; the other crates require their own adapters.

## Property summaries

`ardoisix_bases::summary::property_summary(&vault)` ranks Markdown property
names by note count and selects the most frequent non-null type.
`property_values(&vault, name)` ranks display values and returns the matching
note paths. A list contributes each distinct display value once per note.
The host chooses the readable notes and their order. The library keeps up to
10,000 properties, 500 values per requested property and 100 paths per value,
with 200 characters per display value. Both functions operate on the same
parsed vault as base views and are available on native and WebAssembly targets.

## Checks

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
rustup target add wasm32-unknown-unknown
cargo build --locked --workspace --target wasm32-unknown-unknown
```

## Source and licence

The initial distribution preserves the two crate source trees and their tests from Ardoisix revision `fe485d4d9b2bc868052ec49673e2bbf5b62c2378`. The original files carry Sébastien Celles's copyright and AGPL-3.0-or-later notices. The workspace manifest and documentation were prepared for this distribution. Cargo.lock records the third-party source packages and checksums. See [the licence](LICENSE.md).
