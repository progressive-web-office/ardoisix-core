// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

use ardoisix_bases::adjust::{adjust_view, AdjustError, Adjustment};
use ardoisix_bases::base::{Filter, Order};
use ardoisix_bases::parse_base;

const BOOKS: &str = "filters: 'file.hasTag(\"livre\")'
formulas:
  pages_par_jour: pages / 30
views:
  - type: table
    name: Livres
    order: [file.name, pages]
  - type: cards
    name: Couvertures
";

fn desc(property: &str) -> Order {
    Order {
        property: property.to_owned(),
        descending: true,
    }
}

#[test]
fn a_view_is_sorted_grouped_and_shows_the_chosen_properties() {
    let adjusted = adjust_view(
        BOOKS,
        Some("Livres"),
        &Adjustment {
            sort: Some(vec![desc("pages")]),
            group_by: Some(Some(desc("auteur"))),
            order: Some(vec!["file.name".into(), "auteur".into(), "pages".into()]),
            ..Adjustment::default()
        },
    )
    .expect("adjusted");
    let base = parse_base(&adjusted).expect("parsed");
    let view = &base.views[0];
    assert_eq!(view.name, "Livres");
    assert_eq!(view.sort, [desc("pages")]);
    assert_eq!(view.group_by, Some(desc("auteur")));
    assert_eq!(view.order, ["file.name", "auteur", "pages"]);
    // The rest of the base is kept.
    assert!(base.formulas.contains_key("pages_par_jour"));
    assert!(base.filters.is_some());
    assert_eq!(base.views[1].name, "Couvertures");

    // Without a group, the grouping goes away; an empty sort too.
    let plain = adjust_view(
        &adjusted,
        Some("Livres"),
        &Adjustment {
            sort: Some(Vec::new()),
            group_by: Some(None),
            ..Adjustment::default()
        },
    )
    .expect("adjusted");
    let view = &parse_base(&plain).expect("parsed").views[0];
    assert!(view.sort.is_empty() && view.group_by.is_none());
}

#[test]
fn filters_add_to_those_of_the_view() {
    let once = adjust_view(
        BOOKS,
        Some("Couvertures"),
        &Adjustment {
            filters: vec!["pages > 300".into()],
            ..Adjustment::default()
        },
    )
    .expect("adjusted");
    let twice = adjust_view(
        &once,
        Some("Couvertures"),
        &Adjustment {
            filters: vec!["auteur == \"Herbert\"".into()],
            ..Adjustment::default()
        },
    )
    .expect("adjusted");
    let view = &parse_base(&twice).expect("parsed").views[1];
    let Filter::And(parts) = &view.filters else {
        panic!("not an and: {:?}", view.filters);
    };
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts.iter().all(|part| !matches!(part, Filter::Invalid(_))));
}

#[test]
fn a_view_can_be_renamed_and_the_first_one_is_taken_by_default() {
    let renamed = adjust_view(
        BOOKS,
        None,
        &Adjustment {
            name: Some("Gros livres".into()),
            filters: vec!["pages > 300".into()],
            ..Adjustment::default()
        },
    )
    .expect("adjusted");
    assert_eq!(
        parse_base(&renamed).expect("parsed").views[0].name,
        "Gros livres"
    );
    // A base without views gets a table.
    let empty = adjust_view(
        "",
        None,
        &Adjustment {
            sort: Some(vec![desc("file.mtime")]),
            ..Adjustment::default()
        },
    )
    .expect("adjusted");
    let base = parse_base(&empty).expect("parsed");
    assert_eq!(base.views[0].kind, "table");
    assert_eq!(base.views[0].sort, [desc("file.mtime")]);
}

#[test]
fn invalid_input_is_refused() {
    let bad = |source: &str, view: Option<&str>, adjustment: Adjustment| {
        adjust_view(source, view, &adjustment).expect_err("refused")
    };
    assert_eq!(
        bad("views: [", None, Adjustment::default()),
        AdjustError::Base(ardoisix_bases::BaseError::InvalidYaml)
    );
    assert_eq!(
        bad(BOOKS, Some("Absente"), Adjustment::default()),
        AdjustError::UnknownView
    );
    assert!(matches!(
        bad(
            BOOKS,
            None,
            Adjustment {
                filters: vec!["pages >".into()],
                ..Adjustment::default()
            }
        ),
        AdjustError::Filter(_)
    ));
    assert_eq!(
        bad(
            BOOKS,
            None,
            Adjustment {
                order: Some(vec![String::new()]),
                ..Adjustment::default()
            }
        ),
        AdjustError::Property
    );
}
