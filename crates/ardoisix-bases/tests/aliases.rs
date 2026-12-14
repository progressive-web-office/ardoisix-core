// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

use ardoisix_bases::{NoteFile, Vault};

fn vault() -> Vault {
    Vault::new(vec![
        NoteFile::markdown(
            "Personnes/Ada Lovelace.md",
            "---\naliases:\n  - Ada\n  - Comtesse de Lovelace\n---\n",
        ),
        NoteFile::markdown("Projets/Moteur.md", "---\nalias: Machine analytique\n---\n"),
        NoteFile::markdown("Ada.md", "Une autre Ada.\n"),
        NoteFile::markdown(
            "Journal.md",
            "Vu [[comtesse de lovelace]] et [[Machine analytique#Plan]].\n",
        ),
    ])
}

#[test]
fn a_note_is_reached_by_its_aliases_after_the_names_of_notes() {
    let vault = vault();
    assert_eq!(vault.resolve("Comtesse de Lovelace"), Some(0));
    assert_eq!(vault.resolve("comtesse de lovelace"), Some(0));
    assert_eq!(vault.resolve("Machine analytique#Plan"), Some(1));
    assert_eq!(
        vault.resolve("Ada"),
        Some(2),
        "a note of that name comes first"
    );
    assert_eq!(
        vault.resolve("Personnes/Comtesse de Lovelace"),
        None,
        "an alias has no folder"
    );
    assert_eq!(vault.backlinks(0), &[3]);
    assert_eq!(vault.backlinks(1), &[3]);
}

#[test]
fn the_aliases_of_the_vault_are_listed_with_their_notes() {
    assert_eq!(
        vault().aliases(),
        vec![
            ("Ada".to_owned(), 0),
            ("Comtesse de Lovelace".to_owned(), 0),
            ("Machine analytique".to_owned(), 1),
        ]
    );
}
