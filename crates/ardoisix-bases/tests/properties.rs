// SPDX-FileCopyrightText: 2027 Progressive Web Office contributors
// SPDX-License-Identifier: AGPL-3.0-or-later

//! WEB-021: counts, display strings and bounds shared with the notebook.
use ardoisix_bases::{
    summary::{property_summary, property_values},
    NoteFile, Vault,
};

fn note(path: &str, yaml: &str) -> NoteFile {
    NoteFile::markdown(path, &format!("---\n{yaml}\n---\n"))
}

#[test]
fn majority_and_ties_ignore_null_but_count_the_note() {
    let vault = Vault::new(vec![
        note("A.md", "kind: 3\nempty: ~\nDate: 2026-03-01"),
        note("B.MD", "kind: text\nempty: ~\nactive: false"),
        note("C.md", "kind: ~"),
        note("D.canvas", "kind: text\nother: 3"),
    ]);
    let counts = property_summary(&vault);
    let rows: Vec<_> = counts
        .iter()
        .map(|p| (p.name.as_str(), p.kind, p.count))
        .collect();
    assert_eq!(
        rows,
        [
            ("kind", "number", 3),
            ("empty", "text", 2),
            ("active", "checkbox", 1),
            ("Date", "date", 1)
        ]
    );
    assert!(property_values(&vault, "empty").is_empty());
    assert!(property_values(&vault, "date").is_empty());
}

#[test]
fn complex_values_are_displayed_once_per_note_in_rank_order() {
    let vault = Vault::new(vec![
        note("b.md", "v: [one, one, &a two, *a, null, '', 2.0]"),
        note("a.md", "v: [two, 2, {z: 0, a: true}]"),
        note("d.base", "v: one"),
    ]);
    let values = property_values(&vault, "v");
    let pairs: Vec<_> = values.iter().map(|v| (v.value.as_str(), v.count)).collect();
    assert_eq!(
        pairs,
        [
            ("2", 2),
            ("two", 2),
            ("one", 1),
            (r#"{"a":true,"z":0.0}"#, 1)
        ]
    );
    assert_eq!(values[0].notes, ["a.md", "b.md"]);
}

#[test]
fn limits_apply_after_ranking_and_preserve_counts() {
    let long = "é".repeat(200);
    let vault = Vault::new(
        (0..600)
            .map(|i| {
                note(
                    &format!("{i:03}.md"),
                    &format!("v: [{long}a, {long}b, n{i}]"),
                )
            })
            .collect(),
    );
    let values = property_values(&vault, "v");
    assert_eq!(values.len(), 500);
    assert_eq!(values[0].value, long);
    assert_eq!(values[0].count, 600);
    assert_eq!(values[0].notes.len(), 100);
    assert_eq!(values[0].notes[99], "099.md");
}
