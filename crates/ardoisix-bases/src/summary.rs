// SPDX-FileCopyrightText: 2027 Progressive Web Office contributors
// SPDX-License-Identifier: AGPL-3.0-or-later

//! WEB-021. Summaries over the saved Markdown files supplied by the host.
//! The host selects the readable files and their order. A value keeps the
//! first 100 paths in that order, then displays them in lexical order.

use crate::{value::text, NoteFile, Value, Vault};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SUMMARY_ITEMS: usize = 10_000;
pub const MAX_PROPERTY_VALUES: usize = 500;
pub const MAX_VALUE_NOTES: usize = 100;
pub const MAX_VALUE_TEXT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PropertyCount {
    pub name: String,
    pub kind: &'static str,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PropertyValue {
    pub value: String,
    pub count: usize,
    pub notes: Vec<String>,
}

fn markdown(vault: &Vault) -> impl Iterator<Item = &NoteFile> {
    vault
        .files()
        .iter()
        .filter(|file| file.ext().eq_ignore_ascii_case("md"))
}

fn kind(value: &Value) -> Option<&'static str> {
    match value {
        Value::Null => None,
        Value::Bool(_) => Some("checkbox"),
        Value::Number(_) => Some("number"),
        Value::Date(date) if date.timed => Some("datetime"),
        Value::Date(_) => Some("date"),
        Value::List(_) => Some("list"),
        Value::Object(_) => Some("object"),
        _ => Some("text"),
    }
}

// Both callers collect from a BTreeMap in original spelling order. Stable
// sorting retains that order when the count and folded spelling coincide.
fn rank<T>(
    rows: &mut Vec<T>,
    count: impl Fn(&T) -> usize,
    label: impl Fn(&T) -> &str,
    limit: usize,
) {
    rows.sort_by_cached_key(|row| (std::cmp::Reverse(count(row)), label(row).to_lowercase()));
    rows.truncate(limit);
}

/// Count a key even if its value is null. For ties use the first kind in
/// alphabetical order, or text when the key only has null values.
pub fn property_summary(vault: &Vault) -> Vec<PropertyCount> {
    #[derive(Default)]
    struct Tally {
        count: usize,
        kinds: BTreeMap<&'static str, usize>,
    }
    let mut keys = BTreeMap::<&str, Tally>::new();
    for file in markdown(vault) {
        for (name, value) in &file.properties {
            let tally = keys.entry(name).or_default();
            tally.count += 1;
            if let Some(label) = kind(value) {
                *tally.kinds.entry(label).or_default() += 1;
            }
        }
    }
    let mut rows = keys
        .into_iter()
        .map(|(name, tally)| PropertyCount {
            name: name.to_owned(),
            count: tally.count,
            kind: tally
                .kinds
                .into_iter()
                .rev()
                .max_by_key(|(_, n)| *n)
                .map_or("text", |(kind, _)| kind),
        })
        .collect();
    rank(&mut rows, |r| r.count, |r| &r.name, MAX_SUMMARY_ITEMS);
    rows
}

/// Count distinct display strings once per note, expanding one list level.
pub fn property_values(vault: &Vault, name: &str) -> Vec<PropertyValue> {
    let mut counts = BTreeMap::<String, (usize, Vec<String>)>::new();
    for file in markdown(vault) {
        let Some(value) = file.properties.get(name) else {
            continue;
        };
        let values: &[Value] = match value {
            Value::List(items) => items,
            item => std::slice::from_ref(item),
        };
        let mut seen = BTreeSet::new();
        for item in values {
            let label: String = text(item, vault).chars().take(MAX_VALUE_TEXT).collect();
            if !label.is_empty() {
                seen.insert(label);
            }
        }
        for label in seen {
            let (count, paths) = counts.entry(label).or_default();
            *count += 1;
            if paths.len() < MAX_VALUE_NOTES {
                paths.push(file.path.clone());
            }
        }
    }
    let mut rows = counts
        .into_iter()
        .map(|(value, (count, mut notes))| {
            notes.sort_unstable();
            PropertyValue {
                value,
                count,
                notes,
            }
        })
        .collect();
    rank(&mut rows, |r| r.count, |r| &r.value, MAX_PROPERTY_VALUES);
    rows
}
