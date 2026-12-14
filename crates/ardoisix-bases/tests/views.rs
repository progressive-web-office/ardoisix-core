// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

use ardoisix_bases::{parse_base, run, BaseError, Cell, Date, Locale, NoteFile, Query, Vault};

fn vault() -> Vault {
    let note = |path: &str, front: &str| {
        NoteFile::markdown(path, &format!("---\n{front}\n---\n\nTexte.\n"))
    };
    Vault::new(vec![
        note(
            "Livres/Dune.md",
            "tags: [livre]\nstatus: lu\npages: 600\nauteur: \"[[Frank Herbert]]\"\nnote: 5",
        ),
        note(
            "Livres/Fondation.md",
            "tags: [livre]\nstatus: à lire\npages: 250\nnote: 4",
        ),
        note(
            "Livres/Hyperion.md",
            "tags: [livre]\nstatus: lu\npages: 480\nnote: 3",
        ),
        note(
            "Articles/Rust.md",
            "tags: [article]\nstatus: lu\nsource: https://example.org/rust",
        ),
        note("Frank Herbert.md", "type: auteur"),
        NoteFile::bare("Bibliothèque.base"),
    ])
}

fn query() -> Query {
    Query::new(Date::parse("2026-12-10T09:30:00").unwrap())
}

fn texts(result: &ardoisix_bases::ViewResult, column: usize) -> Vec<String> {
    result
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .map(|row| match &row.cells[column] {
            Cell::Text { text }
            | Cell::Number { text, .. }
            | Cell::Date { text }
            | Cell::Link { text, .. } => text.clone(),
            Cell::Empty => String::new(),
            other => format!("{other:?}"),
        })
        .collect()
}

const LIBRARY: &str = r#"
filters:
  and:
    - file.hasTag("livre")
    - 'file.ext == "md"'
formulas:
  minutes: 'pages * 2'
  label: 'if(status == "lu", "✅ " + file.basename, "📚 " + file.basename)'
properties:
  formula.minutes:
    displayName: Temps de lecture
  note.status:
    displayName: État
views:
  - type: table
    name: Par pages
    order:
      - file.name
      - status
      - formula.minutes
      - auteur
    sort:
      - property: pages
        direction: DESC
    summaries:
      formula.minutes: Sum
  - type: cards
    name: Par état
    groupBy:
      property: status
      direction: ASC
    order:
      - formula.label
    limit: 2
  - type: list
    name: Pas lus
    filters:
      not:
        - 'status == "lu"'
    order:
      - file.basename
"#;

#[test]
fn a_table_view_filters_sorts_and_names_its_columns() {
    let base = parse_base(LIBRARY).unwrap();
    let result = run(&base, &vault(), &query());
    assert_eq!(result.name, "Par pages");
    assert_eq!(result.kind, "table");
    assert_eq!(result.views, ["Par pages", "Par état", "Pas lus"]);
    let labels: Vec<_> = result.columns.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["file name", "État", "Temps de lecture", "auteur"]);
    assert_eq!(
        texts(&result, 0),
        ["Dune.md", "Hyperion.md", "Fondation.md"]
    );
    assert_eq!(texts(&result, 2), ["1200", "960", "500"]);
    assert_eq!(result.total, 3);
    assert!(result.problems.is_empty(), "{:?}", result.problems);
    assert_eq!(
        result.summaries[2],
        Some(Cell::Number {
            value: 2660.0,
            text: "2660".into()
        })
    );
    match &result.groups[0].rows[0].cells[3] {
        Cell::Link { text, path, .. } => {
            assert_eq!(text, "Frank Herbert");
            assert_eq!(path.as_deref(), Some("Frank Herbert.md"));
        }
        other => panic!("a wikilink property is a link to its note: {other:?}"),
    }
}

#[test]
fn a_view_groups_and_limits_its_rows() {
    let base = parse_base(LIBRARY).unwrap();
    let mut q = query();
    q.view = Some("Par état".into());
    let result = run(&base, &vault(), &q);
    assert_eq!(result.kind, "cards");
    assert_eq!(result.total, 3);
    let groups: Vec<_> = result
        .groups
        .iter()
        .map(|g| (g.key.clone(), g.rows.len()))
        .collect();
    assert_eq!(
        groups,
        [(Some(Cell::Text { text: "lu".into() }), 2)],
        "the limit keeps the first rows"
    );
    assert_eq!(texts(&result, 0), ["✅ Dune", "✅ Hyperion"]);
}

#[test]
fn a_not_filter_excludes_the_matching_files() {
    let base = parse_base(LIBRARY).unwrap();
    let mut q = query();
    q.view = Some("Pas lus".into());
    let result = run(&base, &vault(), &q);
    assert_eq!(texts(&result, 0), ["Fondation"]);
}

#[test]
fn a_base_without_views_lists_every_file() {
    let base = parse_base("").unwrap();
    let result = run(&base, &vault(), &query());
    assert_eq!(result.total, 6);
    assert_eq!(result.columns[0].id, "file.name");
    let base = parse_base("filters: 'file.inFolder(\"Articles\")'\nviews:\n  - type: table\n    order: [file.basename, source]\n").unwrap();
    let result = run(&base, &vault(), &query());
    assert_eq!(result.name, "View 1");
    match &result.groups[0].rows[0].cells[1] {
        Cell::Link { url, .. } => assert_eq!(url.as_deref(), Some("https://example.org/rust")),
        other => panic!("a web address is a link: {other:?}"),
    }
}

#[test]
fn this_is_the_file_showing_the_base() {
    let vault = vault();
    let base = parse_base("filters: 'file.hasLink(this.file)'\n").unwrap();
    let mut q = query();
    q.this = vault.find("Frank Herbert.md");
    let result = run(&base, &vault, &q);
    assert_eq!(texts(&result, 0), ["Dune.md"]);
}

#[test]
fn invalid_bases_and_expressions_are_reported() {
    assert_eq!(parse_base("views: [").unwrap_err(), BaseError::InvalidYaml);
    assert_eq!(
        parse_base("- a\n- b\n").unwrap_err(),
        BaseError::NotAMapping
    );
    assert_eq!(
        parse_base(&"#".repeat(300 * 1024)).unwrap_err(),
        BaseError::TooLarge
    );
    let base = parse_base("filters:\n  and:\n    - 'status =='\nformulas:\n  bad: 'nope('\n  loop: 'formula.loop + 1'\nviews:\n  - type: table\n    order: [formula.loop]\n").unwrap();
    let result = run(&base, &vault(), &query());
    assert_eq!(result.total, 0, "an invalid filter matches nothing");
    assert_eq!(result.problems.len(), 2, "{:?}", result.problems);
    let base = parse_base("formulas:\n  loop: 'formula.loop + 1'\nviews:\n  - type: table\n    order: [formula.loop]\n").unwrap();
    let result = run(&base, &vault(), &query());
    match &result.groups[0].rows[0].cells[0] {
        Cell::Error { text } => assert!(text.contains("Circular"), "{text}"),
        other => panic!("a circular formula is an error cell: {other:?}"),
    }
}

#[test]
fn a_costly_base_stops_within_its_budget() {
    let ten = "[1,2,3,4,5,6,7,8,9,10]";
    let costly = format!("{}value{}", format!("{ten}.map(").repeat(6), ")".repeat(6));
    let base = parse_base(&format!("formulas:\n  heavy: '{costly}.length'\nviews:\n  - type: table\n    order: [formula.heavy]\n")).unwrap();
    let mut q = query();
    q.steps = 1_000_000;
    let result = run(&base, &vault(), &q);
    assert!(
        result.problems.iter().any(|p| p.contains("too costly")),
        "{:?}",
        result.problems
    );
}

#[test]
fn formulas_over_file_times_follow_the_language_and_sort() {
    let file = |path: &str, mtime: i64| NoteFile {
        ctime: Some(mtime - 1000),
        mtime: Some(mtime),
        ..NoteFile::markdown(path, "Texte.\n")
    };
    let day = Date::parse("2026-12-01T14:05:00").unwrap().ms;
    let vault = Vault::new(vec![
        file("Ancienne.md", day - 86_400_000),
        file("Récente.md", day),
        NoteFile::markdown("Sans date.md", "Texte.\n"),
    ]);
    let base = parse_base("formulas:\n  Date: file.mtime.format(\"dddd DD MMMM YYYY\")\n  Time: file.mtime.format(\"HH:mm:ss\")\nviews:\n  - type: table\n    order: [formula.Date, formula.Time, file.name]\n    sort:\n      - property: file.mtime\n        direction: DESC\n").unwrap();
    let mut q = query();
    q.locale = Locale::French;
    let result = run(&base, &vault, &q);
    assert!(result.problems.is_empty(), "{:?}", result.problems);
    assert_eq!(
        texts(&result, 2),
        ["Récente.md", "Ancienne.md", "Sans date.md"]
    );
    assert_eq!(
        texts(&result, 0)[..2],
        ["mardi 01 décembre 2026", "lundi 30 novembre 2026"]
    );
    assert_eq!(texts(&result, 1)[0], "14:05:00");
}

#[test]
fn unquoted_wikilinks_of_front_matter_are_links() {
    // YAML reads `[[Note]]` as a list holding a list; it is written as a link.
    let file = NoteFile::markdown(
        "Note.md",
        "---\nMOC: [[Réunion]]\nsee:\n  - [[A]]\n  - \"[[B]]\"\nmatrix: [[1, 2]]\n---\n",
    );
    assert!(
        matches!(&file.properties["MOC"], ardoisix_bases::Value::Str(text) if text == "[[Réunion]]")
    );
    assert_eq!(file.links, ["Réunion", "A", "B"]);
    assert!(matches!(
        &file.properties["matrix"],
        ardoisix_bases::Value::List(_)
    ));
}

#[test]
fn the_name_and_path_of_a_file_lead_to_it() {
    let base = parse_base("filters: 'file.inFolder(\"Articles\")'\nviews:\n  - type: table\n    order: [file.name, file.basename, file.path, file.folder]\n").unwrap();
    let result = run(&base, &vault(), &query());
    let row = &result.groups[0].rows[0];
    for (column, text) in [(0, "Rust.md"), (1, "Rust"), (2, "Articles/Rust.md")] {
        assert_eq!(
            row.cells[column],
            Cell::Link {
                text: text.into(),
                path: Some("Articles/Rust.md".into()),
                url: None
            },
            "column {column}"
        );
    }
    assert_eq!(
        row.cells[3],
        Cell::Text {
            text: "Articles".into()
        },
        "a folder is not the note"
    );
}
