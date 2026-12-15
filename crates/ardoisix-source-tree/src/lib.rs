// SPDX-FileCopyrightText: 2026 Progressive Web Office contributors
// SPDX-License-Identifier: AGPL-3.0-or-later

//! In-memory source-tree validation and local Markdown target resolution.
//! The caller owns all filesystem, network, authorization and source contents.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;

const MAX_ENTRIES: usize = 100_000;
const MAX_PATH: usize = 4096;
const MAX_PATH_BYTES: usize = 16 * 1024 * 1024;
const MAX_NODES: usize = 200_000;
const MAX_DEPTH: usize = 64;
const MAX_JSON: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeError {
    InvalidPath,
    Collision,
    TooLarge,
    MissingNote,
    MissingTarget,
    InvalidReference,
    MissingIndex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Resolution {
    pub path: String,
    pub fragment: Option<String>,
}

#[derive(Clone)]
struct Node {
    path: String,
    kind: Kind,
    declared: bool,
}

/// A checked tree. Original spelling is retained; implicit parents are indexed.
pub struct SourceTree {
    nodes: BTreeMap<String, Node>,
    entries: Vec<Entry>,
}

fn key(path: &str) -> String {
    let nfc: String = path.nfc().collect();
    caseless::default_case_fold_str(&nfc).nfc().collect()
}

fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PATH
        && !path.chars().any(|c| c.is_control() || c == '\\')
        && path
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
        && path.split('/').count() <= MAX_DEPTH
}

impl SourceTree {
    /// Validate paths together before allowing any host-side import or write.
    pub fn new(entries: &[Entry]) -> Result<Self, TreeError> {
        Self::with_node_limit(entries, MAX_NODES)
    }

    fn with_node_limit(entries: &[Entry], limit: usize) -> Result<Self, TreeError> {
        if entries.len() > MAX_ENTRIES {
            return Err(TreeError::TooLarge);
        }
        if entries
            .iter()
            .try_fold(0usize, |n, e| n.checked_add(e.path.len()))
            .is_none_or(|n| n > MAX_PATH_BYTES)
        {
            return Err(TreeError::TooLarge);
        }
        let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
        for entry in entries {
            if !valid_path(&entry.path) {
                return Err(TreeError::InvalidPath);
            }
            let segments: Vec<_> = entry.path.split('/').collect();
            let mut original = String::new();
            for (index, segment) in segments.iter().enumerate() {
                if index > 0 {
                    original.push('/');
                }
                original.push_str(segment);
                let last = index + 1 == segments.len();
                let kind = if last { entry.kind } else { Kind::Directory };
                let folded = key(&original);
                if let Some(node) = nodes.get_mut(&folded) {
                    if node.path != original || node.kind != kind || (last && node.declared) {
                        return Err(TreeError::Collision);
                    }
                    if last {
                        node.declared = true;
                    }
                } else {
                    if nodes.len() >= limit {
                        return Err(TreeError::TooLarge);
                    }
                    nodes.insert(
                        folded,
                        Node {
                            path: original.clone(),
                            kind,
                            declared: last,
                        },
                    );
                }
            }
        }
        Ok(Self {
            nodes,
            entries: entries.to_vec(),
        })
    }

    /// Entries exactly as supplied, including spelling and order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Resolve a local Markdown target relative to a note's actual parent.
    pub fn resolve(&self, note: &str, reference: &str) -> Result<Resolution, TreeError> {
        if !valid_path(note) {
            return Err(TreeError::MissingNote);
        }
        let source = self
            .nodes
            .get(&key(note))
            .filter(|n| n.kind == Kind::File)
            .ok_or(TreeError::MissingNote)?;
        if reference.len() > MAX_PATH * 3 || reference.chars().any(char::is_control) {
            return Err(TreeError::InvalidReference);
        }
        let (before_fragment, fragment) = reference
            .split_once('#')
            .map_or((reference, None), |(p, f)| (p, Some(f.to_owned())));
        let path = before_fragment.split('?').next().unwrap_or("");
        if path.is_empty() {
            return if reference.starts_with('#') || reference.starts_with('?') {
                Ok(Resolution {
                    path: source.path.clone(),
                    fragment,
                })
            } else {
                Err(TreeError::InvalidReference)
            };
        }
        let decoded = decode(path)?;
        self.resolve_from(source, &decoded, fragment)
    }

    /// Resolve a target already decoded by a Markdown parser, without decoding it again.
    pub fn resolve_decoded(&self, note: &str, target: &str) -> Result<Resolution, TreeError> {
        if !valid_path(note) {
            return Err(TreeError::MissingNote);
        }
        let source = self
            .nodes
            .get(&key(note))
            .filter(|n| n.kind == Kind::File)
            .ok_or(TreeError::MissingNote)?;
        self.resolve_from(source, target, None)
    }

    /// Resolve a Windows-style local image target, without accepting traversal or encoded separators.
    /// The caller retains the original Markdown reference; this method never rewrites it.
    pub fn resolve_windows_image(
        &self,
        note: &str,
        reference: &str,
    ) -> Result<Resolution, TreeError> {
        if !valid_path(note) {
            return Err(TreeError::MissingNote);
        }
        let source = self
            .nodes
            .get(&key(note))
            .filter(|n| n.kind == Kind::File)
            .ok_or(TreeError::MissingNote)?;
        if reference.len() > MAX_PATH * 3 || reference.chars().any(char::is_control) {
            return Err(TreeError::InvalidReference);
        }
        let (before_fragment, fragment) = reference
            .split_once('#')
            .map_or((reference, None), |(p, f)| (p, Some(f.to_owned())));
        let path = before_fragment.split('?').next().unwrap_or("");
        if path.is_empty() || path.starts_with(['/', '\\']) || encoded_separator(path) {
            return Err(TreeError::InvalidReference);
        }
        let decoded = decode(path)?;
        if decoded.starts_with(['/', '\\'])
            || has_scheme(&decoded)
            || decoded.chars().any(char::is_control)
        {
            return Err(TreeError::InvalidReference);
        }
        let mut segments = Vec::new();
        for segment in decoded.split(['/', '\\']) {
            if segment.is_empty() || segment == "." || segment == ".." {
                return Err(TreeError::InvalidReference);
            }
            segments.push(segment);
        }
        self.resolve_from(source, &segments.join("/"), fragment)
    }

    fn resolve_from(
        &self,
        source: &Node,
        decoded: &str,
        fragment: Option<String>,
    ) -> Result<Resolution, TreeError> {
        if decoded.starts_with('/')
            || decoded.contains('\\')
            || decoded.chars().any(char::is_control)
            || has_scheme(decoded)
        {
            return Err(TreeError::InvalidReference);
        }
        let mut segments: Vec<&str> = source.path.split('/').collect();
        segments.pop();
        for segment in decoded.split('/') {
            match segment {
                "" => return Err(TreeError::InvalidReference),
                "." => {}
                ".." => {
                    if segments.pop().is_none() {
                        return Err(TreeError::InvalidReference);
                    }
                }
                _ => segments.push(segment),
            }
        }
        let joined = segments.join("/");
        if !valid_path(&joined) {
            return Err(TreeError::InvalidReference);
        }
        let target = self
            .nodes
            .get(&key(&joined))
            .filter(|n| n.kind == Kind::File)
            .ok_or(TreeError::MissingTarget)?;
        Ok(Resolution {
            path: target.path.clone(),
            fragment,
        })
    }
}

fn has_scheme(path: &str) -> bool {
    let Some((prefix, _)) = path.split_once(':') else {
        return false;
    };
    !prefix.is_empty()
        && prefix
            .bytes()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        && prefix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
}

fn decode(path: &str) -> Result<String, TreeError> {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            let high = bytes
                .get(i + 1)
                .and_then(|b| hex(*b))
                .ok_or(TreeError::InvalidReference)?;
            let low = bytes
                .get(i + 2)
                .and_then(|b| hex(*b))
                .ok_or(TreeError::InvalidReference)?;
            out.push(high * 16 + low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| TreeError::InvalidReference)
}

fn encoded_separator(path: &str) -> bool {
    path.as_bytes().windows(3).any(|p| {
        p[0] == b'%' && p[1].eq_ignore_ascii_case(&b'2') && p[2].eq_ignore_ascii_case(&b'f')
            || p[0] == b'%' && p[1].eq_ignore_ascii_case(&b'5') && p[2].eq_ignore_ascii_case(&b'c')
    })
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Validate {
        entries: Vec<Entry>,
    },
    Resolve {
        entries: Vec<Entry>,
        note: String,
        reference: String,
    },
    ResolveWindowsImage {
        entries: Vec<Entry>,
        note: String,
        reference: String,
    },
    Prepare {
        entries: Vec<Entry>,
    },
    ResolvePrepared {
        index: u32,
        note: String,
        reference: String,
    },
    ResolvePreparedWindowsImage {
        index: u32,
        note: String,
        reference: String,
    },
    Dispose {
        index: u32,
    },
}

/// A bounded collection of prepared indexes. The host must dispose them on revocation.
#[derive(Default)]
pub struct TreeEngine {
    indexes: BTreeMap<u32, SourceTree>,
    next: u32,
}

impl TreeEngine {
    /// Execute a JSON request without filesystem or network access.
    pub fn execute_json(&mut self, input: &str) -> String {
        let result = if input.len() > MAX_JSON {
            Err(TreeError::TooLarge)
        } else {
            match serde_json::from_str::<Request>(input) {
                Ok(Request::Validate { entries }) => SourceTree::new(&entries)
                    .map(|tree| serde_json::json!({"entries":tree.entries()})),
                Ok(Request::Resolve {
                    entries,
                    note,
                    reference,
                }) => SourceTree::new(&entries)
                    .and_then(|tree| tree.resolve(&note, &reference))
                    .map(|r| serde_json::json!(r)),
                Ok(Request::ResolveWindowsImage {
                    entries,
                    note,
                    reference,
                }) => SourceTree::new(&entries)
                    .and_then(|tree| tree.resolve_windows_image(&note, &reference))
                    .map(|r| serde_json::json!(r)),
                Ok(Request::Prepare { entries }) => {
                    let count = self
                        .indexes
                        .values()
                        .map(|tree| tree.entries.len())
                        .sum::<usize>();
                    let bytes = self
                        .indexes
                        .values()
                        .flat_map(|tree| &tree.entries)
                        .map(|entry| entry.path.len())
                        .sum::<usize>();
                    let added = entries
                        .iter()
                        .try_fold(0usize, |n, entry| n.checked_add(entry.path.len()));
                    let node_count = self
                        .indexes
                        .values()
                        .map(|tree| tree.nodes.len())
                        .sum::<usize>();
                    if self.indexes.len() >= 8
                        || count.saturating_add(entries.len()) > MAX_ENTRIES
                        || added.is_none_or(|n| bytes.saturating_add(n) > MAX_PATH_BYTES)
                    {
                        Err(TreeError::TooLarge)
                    } else {
                        SourceTree::with_node_limit(&entries, MAX_NODES.saturating_sub(node_count))
                            .and_then(|tree| {
                                let index = self.next.checked_add(1).ok_or(TreeError::TooLarge)?;
                                self.next = index;
                                self.indexes.insert(index, tree);
                                Ok(serde_json::json!({"index":index}))
                            })
                    }
                }
                Ok(Request::ResolvePrepared {
                    index,
                    note,
                    reference,
                }) => self
                    .indexes
                    .get(&index)
                    .ok_or(TreeError::MissingIndex)
                    .and_then(|tree| tree.resolve(&note, &reference))
                    .map(|r| serde_json::json!(r)),
                Ok(Request::ResolvePreparedWindowsImage {
                    index,
                    note,
                    reference,
                }) => self
                    .indexes
                    .get(&index)
                    .ok_or(TreeError::MissingIndex)
                    .and_then(|tree| tree.resolve_windows_image(&note, &reference))
                    .map(|r| serde_json::json!(r)),
                Ok(Request::Dispose { index }) => self
                    .indexes
                    .remove(&index)
                    .map(|_| serde_json::json!({}))
                    .ok_or(TreeError::MissingIndex),
                Err(_) => Err(TreeError::InvalidPath),
            }
        };
        match result {
            Ok(value) => serde_json::json!({"ok":true,"value":value}).to_string(),
            Err(error) => serde_json::json!({"ok":false,"error":error}).to_string(),
        }
    }
}

/// Stateless JSON boundary; use `TreeEngine` for prepared indexes.
pub fn execute_json(input: &str) -> String {
    TreeEngine::default().execute_json(input)
}

// The JS adapter calls these synchronously. No pointer is dereferenced in Rust:
// the caller copies into the reserved input buffer through WebAssembly memory.
#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::RefCell;
    thread_local! { static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) }; static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) }; static ENGINE: RefCell<super::TreeEngine> = RefCell::new(super::TreeEngine::default()); }
    #[no_mangle]
    pub extern "C" fn st_input(size: u32) -> u32 {
        if size as usize > super::MAX_JSON {
            return 0;
        }
        INPUT.with(|slot| {
            let mut buf = slot.borrow_mut();
            buf.resize(size as usize, 0);
            buf.as_mut_ptr() as u32
        })
    }
    #[no_mangle]
    pub extern "C" fn st_run() -> u32 {
        let output = INPUT.with(|slot| match std::str::from_utf8(&slot.borrow()) {
            Ok(input) => ENGINE.with(|engine| engine.borrow_mut().execute_json(input)),
            Err(_) => String::from("{\"ok\":false,\"error\":\"invalid_path\"}"),
        });
        OUTPUT.with(|slot| {
            let mut buf = slot.borrow_mut();
            *buf = output.into_bytes();
            buf.len() as u32
        })
    }
    #[no_mangle]
    pub extern "C" fn st_output() -> u32 {
        OUTPUT.with(|slot| slot.borrow().as_ptr() as u32)
    }
    #[no_mangle]
    pub extern "C" fn st_clear() {
        INPUT.with(|slot| {
            let mut buf = slot.borrow_mut();
            buf.fill(0);
            buf.clear();
        });
        OUTPUT.with(|slot| {
            let mut buf = slot.borrow_mut();
            buf.fill(0);
            buf.clear();
        });
    }
}
