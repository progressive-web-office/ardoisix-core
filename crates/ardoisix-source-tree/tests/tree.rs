// SPDX-FileCopyrightText: 2026 Progressive Web Office contributors
// SPDX-License-Identifier: AGPL-3.0-or-later
use ardoisix_source_tree::{Entry, Kind, SourceTree, TreeError};

fn file(path: &str) -> Entry {
    Entry {
        path: path.into(),
        kind: Kind::File,
    }
}
fn dir(path: &str) -> Entry {
    Entry {
        path: path.into(),
        kind: Kind::Directory,
    }
}

#[test]
fn preserves_original_unicode_spelling_and_resolves_percent_encoded_relative_references() {
    let tree = SourceTree::new(&[
        file("Cafe\u{301}/Note.md"),
        file("Cafe\u{301}/Images/Lune claire.png"),
    ])
    .unwrap();
    let found = tree
        .resolve("Café/Note.md", "./Images/Lune%20claire.png#detail")
        .unwrap();
    assert_eq!(found.path, "Cafe\u{301}/Images/Lune claire.png");
    assert_eq!(found.fragment.as_deref(), Some("detail"));
    assert_eq!(
        tree.resolve("Café/Note.md", "#top").unwrap().path,
        "Cafe\u{301}/Note.md"
    );
}

#[test]
fn rejects_nfc_case_and_file_directory_collisions_including_implicit_directories() {
    for entries in [
        vec![file("Café.md"), file("Cafe\u{301}.md")],
        vec![file("A.md"), file("a.MD")],
        vec![file("Straße.md"), file("STRASSE.md")],
        vec![file("A"), file("a/x.md")],
        vec![file("Folder/a.md"), file("folder/b.md")],
        vec![dir("dir"), file("dir")],
    ] {
        assert!(matches!(
            SourceTree::new(&entries),
            Err(TreeError::Collision)
        ));
    }
    assert!(SourceTree::new(&[file("dir/a.md"), dir("dir")]).is_ok());
}

#[test]
fn resolves_against_the_actual_note_folder_and_never_escapes_the_tree() {
    let tree = SourceTree::new(&[file("Été/Notes/a.md"), file("Été/Images/b.png")]).unwrap();
    assert_eq!(
        tree.resolve("E\u{301}te\u{301}/Notes/a.md", "../Images/b.png")
            .unwrap()
            .path,
        "Été/Images/b.png"
    );
    for target in [
        "../../../outside",
        "%2e%2e/%2e%2e/%2e%2e/x",
        "/etc/passwd",
        "https://example.test/x",
        "a%zz",
        "a%FF",
        "a\\b",
    ] {
        assert!(tree.resolve("Été/Notes/a.md", target).is_err(), "{target}");
    }
    assert_eq!(
        tree.resolve("missing.md", "../Images/b.png"),
        Err(TreeError::MissingNote)
    );
}

#[test]
fn rejects_unsafe_or_duplicate_paths_and_keeps_encoded_hash_names() {
    for invalid in ["", "/a", "../a", "x//a", "x/./a", "x\\a", "x/../a", "a\0b"] {
        assert_eq!(
            SourceTree::new(&[file(invalid)]).err(),
            Some(TreeError::InvalidPath)
        );
    }
    assert_eq!(
        SourceTree::new(&[file("a"), file("a")]).err(),
        Some(TreeError::Collision)
    );
    let tree = SourceTree::new(&[file("note.md"), file("a#b.png")]).unwrap();
    assert_eq!(
        tree.resolve("note.md", "a%23b.png").unwrap().path,
        "a#b.png"
    );
}

#[test]
fn an_already_decoded_target_is_not_decoded_twice() {
    let tree = SourceTree::new(&[file("note.md"), file("100%20.png")]).unwrap();
    assert_eq!(
        tree.resolve("note.md", "100%2520.png").unwrap().path,
        "100%20.png"
    );
    assert_eq!(
        tree.resolve_decoded("note.md", "100%20.png").unwrap().path,
        "100%20.png"
    );
}

#[test]
fn bounds_depth_and_prepared_index_lifetime() {
    let path = vec!["x"; 65].join("/");
    assert!(matches!(
        SourceTree::new(&[file(&path)]),
        Err(TreeError::InvalidPath)
    ));
    let mut engine = ardoisix_source_tree::TreeEngine::default();
    for _ in 0..8 {
        let response: serde_json::Value =
            serde_json::from_str(&engine.execute_json(r#"{"operation":"prepare","entries":[]}"#))
                .unwrap();
        assert_eq!(response["ok"], true);
    }
    let response: serde_json::Value =
        serde_json::from_str(&engine.execute_json(r#"{"operation":"prepare","entries":[]}"#))
            .unwrap();
    assert_eq!(response["error"], "too_large");
    let response: serde_json::Value =
        serde_json::from_str(&engine.execute_json(r#"{"operation":"dispose","index":1}"#)).unwrap();
    assert_eq!(response["ok"], true);
    let response: serde_json::Value = serde_json::from_str(&engine.execute_json(
        r#"{"operation":"resolve_prepared","index":1,"note":"a.md","reference":"a.md"}"#,
    ))
    .unwrap();
    assert_eq!(response["error"], "missing_index");
}

#[test]
fn bounds_the_total_nodes_of_all_live_indexes() {
    let mut engine = ardoisix_source_tree::TreeEngine::default();
    let request = |prefix: &str| {
        let entries: Vec<_> = (0..34_000)
            .map(|i| file(&format!("{prefix}{i}/nested/file.md")))
            .collect();
        serde_json::json!({"operation":"prepare","entries":entries}).to_string()
    };
    let first: serde_json::Value =
        serde_json::from_str(&engine.execute_json(&request("a"))).unwrap();
    assert_eq!(first["ok"], true);
    let second: serde_json::Value =
        serde_json::from_str(&engine.execute_json(&request("b"))).unwrap();
    assert_eq!(second["error"], "too_large");
}

#[test]
fn windows_image_references_are_explicit_and_never_allow_encoded_separators_or_traversal() {
    let tree = SourceTree::new(&[
        file("Cafe\u{301}/Note.md"),
        file("Cafe\u{301}/image/Dossier/Lune claire.png"),
    ])
    .unwrap();
    let reference = "image\\Dossier\\Lune%20claire.png";
    assert_eq!(
        tree.resolve_windows_image("Café/Note.md", reference)
            .unwrap()
            .path,
        "Cafe\u{301}/image/Dossier/Lune claire.png"
    );
    assert!(tree.resolve("Café/Note.md", reference).is_err());
    for bad in [
        "\\\\server\\file.png",
        "\\root\\file.png",
        "/root/file.png",
        "C:\\file.png",
        "C%3Afile.png",
        "https://example.test/x.png",
        "image%2fDossier/file.png",
        "image%5CDossier\\file.png",
        "..\\file.png",
        "image\\..\\file.png",
        "image/%2e%2e/file.png",
        ".\\file.png",
        "image\\\0file.png",
    ] {
        assert_eq!(
            tree.resolve_windows_image("Café/Note.md", bad),
            Err(TreeError::InvalidReference),
            "{bad:?}"
        );
    }
}
