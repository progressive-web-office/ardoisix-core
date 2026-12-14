// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

use ardoisix_bases::value::{text, Value};
use ardoisix_bases::{evaluate, parse, Date, Locale, NoteFile, Vault};

fn now() -> Date {
    Date::parse("2026-12-10T09:30:00").unwrap()
}

fn vault() -> Vault {
    Vault::new(vec![
        NoteFile::markdown(
            "Projets/Ardoisix.md",
            "---\nstatus: active\npriority: 2\ndue: 2026-12-24\ntags:\n  - projet/logiciel\nvoir: \"[[Idées]]\"\nprix: 12.5\nquantite: 4\ndone: false\n---\n\n# Ardoisix\n\nVoir [[Idées|les idées]] et ![[schema.png]] #note `#pas-un-tag`\n\n```\n[[Code]] #code\n```\n",
        ),
        NoteFile::markdown("Idées.md", "Une idée. [[Projets/Ardoisix]]\n"),
        NoteFile::bare("schema.png"),
    ])
}

fn eval(source: &str) -> Value {
    let vault = vault();
    evaluate(source, &vault, Some(0), now())
}

fn shown(source: &str) -> String {
    let vault = vault();
    let value = evaluate(source, &vault, Some(0), now());
    match value {
        Value::Error(message) => format!("error: {message}"),
        other => text(&other, &vault),
    }
}

#[test]
fn operators_follow_their_precedence() {
    assert_eq!(shown("1 + 2 * 3"), "7");
    assert_eq!(shown("(1 + 2) * 3"), "9");
    assert_eq!(shown("-2 * 3"), "-6");
    assert_eq!(shown("10 % 4"), "2");
    assert_eq!(shown("!false && 1 < 2"), "true");
    assert_eq!(shown("1 == 1 || 1 / 0"), "true");
    assert_eq!(shown("7 / 2"), "3.5");
    assert_eq!(shown("\"a\" + 1"), "a1");
    assert_eq!(shown("1 == \"1\""), "false", "no conversion between types");
    assert_eq!(shown("\"b\" > \"a\""), "true");
    assert_eq!(shown("\"10\" > 9"), "true");
}

#[test]
fn note_properties_are_reached_bare_or_with_their_prefix() {
    assert_eq!(shown("status"), "active");
    assert_eq!(shown("note.status"), "active");
    assert_eq!(shown("note[\"status\"]"), "active");
    assert_eq!(shown("prix * quantite"), "50");
    assert_eq!(shown("missing"), "");
    assert_eq!(shown("missing.deeper"), "");
    assert_eq!(shown("if(done, \"✅\", \"⏳\")"), "⏳");
    assert_eq!(shown("if(missing, 1)"), "");
    assert!(
        matches!(eval("due"), Value::Date(_)),
        "a front matter date is a date"
    );
}

#[test]
fn file_properties_and_functions() {
    assert_eq!(shown("file.name"), "Ardoisix.md");
    assert_eq!(shown("file.basename"), "Ardoisix");
    assert_eq!(shown("file.folder"), "Projets");
    assert_eq!(shown("file.ext"), "md");
    assert_eq!(
        shown("file.hasTag(\"projet\")"),
        "true",
        "a parent tag matches"
    );
    assert_eq!(shown("file.hasTag(\"#note\")"), "true");
    assert_eq!(
        shown("file.hasTag(\"code\", \"pas-un-tag\")"),
        "false",
        "tags in code are not tags"
    );
    assert_eq!(shown("file.inFolder(\"Projets\")"), "true");
    assert_eq!(shown("file.inFolder(\"Proj\")"), "false");
    assert_eq!(shown("file.hasLink(\"Idées\")"), "true");
    assert_eq!(
        shown("file.hasLink(\"Code\")"),
        "false",
        "links in code are not links"
    );
    assert_eq!(shown("file.hasProperty(\"status\")"), "true");
    assert_eq!(
        shown("file.links.length"),
        "2",
        "the property link and the body link"
    );
    assert_eq!(shown("file.embeds[0].asFile().name"), "schema.png");
    assert_eq!(shown("file.backlinks.length"), "1");
    assert_eq!(shown("link(\"Idées\") == file(\"Idées\")"), "true");
    assert_eq!(shown("voir.contains(\"Idées\")"), "true");
}

#[test]
fn strings_numbers_and_lists() {
    assert_eq!(shown("\"Bonjour le monde\".title()"), "Bonjour Le Monde");
    assert_eq!(shown("\"  x \".trim().length"), "1");
    assert_eq!(shown("\"a-b-c\".split(\"-\").join(\"+\")"), "a+b+c");
    assert_eq!(shown("\"a-b-c\".replace(\"-\", \"\")"), "abc");
    assert_eq!(shown("\"a1b2\".replace(/\\d/g, \"#\")"), "a#b#");
    assert_eq!(shown("\"a1b2\".replace(/\\d/, \"#\")"), "a#b2");
    assert_eq!(shown("\"héllo\".slice(1, -1)"), "éll");
    assert_eq!(shown("\"abc\".reverse()"), "cba");
    assert_eq!(shown("\"ab\".repeat(3)"), "ababab");
    assert_eq!(shown("/^\\d{4}$/.matches(\"2026\")"), "true");
    assert_eq!(shown("3.14159.round(2)"), "3.14");
    assert_eq!(shown("2.5.round()"), "3");
    assert_eq!(shown("(1/3).toFixed(3)"), "0.333");
    assert_eq!(shown("[3, 1, 2].sort()"), "1,2,3");
    assert_eq!(shown("[\"b10\", \"b9\", \"a\"].sort()"), "a,b9,b10");
    assert_eq!(
        shown("[1, 2, 3, 4].filter(value % 2 == 0).map(value * 10)"),
        "20,40"
    );
    assert_eq!(shown("[1, 2, 3].reduce(acc + value, 0)"), "6");
    assert_eq!(shown("[1, 2, 3].map(index)"), "0,1,2");
    assert_eq!(shown("[[1, 2], 3].flat().length"), "3");
    assert_eq!(shown("[1, 1, 2].unique()"), "1,2");
    assert_eq!(shown("[1, 2].contains(2)"), "true");
    assert_eq!(shown("[1, 2, 3].mean()"), "2");
    assert_eq!(shown("[1, 2][5]"), "");
    assert_eq!(shown("list(\"x\").length"), "1");
    assert_eq!(shown("max(1, 5, 3) - min(4, 2)"), "3");
    assert_eq!(shown("number(\"4.5\") * 2"), "9");
    assert_eq!(
        shown("[].isEmpty() && \"\".isEmpty() && !\"x\".isEmpty()"),
        "true"
    );
    assert_eq!(shown("[].isTruthy()"), "true", "an empty list is truthy");
    assert_eq!(shown("tags.isType(\"list\")"), "true");
    assert_eq!(shown("escapeHTML(\"<b>\")"), "&lt;b&gt;");
}

#[test]
fn dates_and_durations() {
    assert_eq!(shown("today()"), "2026-12-10");
    assert_eq!(
        shown("now().format(\"DD/MM/YYYY HH:mm\")"),
        "10/12/2026 09:30"
    );
    assert_eq!(shown("(due - today()).days"), "14");
    assert_eq!(shown("(date(\"2026-12-24\") - today()).days"), "14");
    assert_eq!(shown("date(\"2026-01-31\") + \"1M\""), "2026-02-28");
    assert_eq!(shown("today() + \"1 week\""), "2026-12-17");
    assert_eq!(shown("today() - \"1d\""), "2026-12-09");
    assert_eq!(shown("now() + duration(\"1h\") * 2"), "2026-12-10T11:30:00");
    assert_eq!(shown("due.year * 100 + due.month"), "202612");
    assert_eq!(
        shown("date(\"2026-12-10\").format(\"dddd D MMMM\")"),
        "Thursday 10 December"
    );
    assert_eq!(shown("date(\"2026-12-07\").relative()"), "3 days ago");
    assert_eq!(shown("due > today()"), "true");
    assert_eq!(shown("due == date(\"2026-12-24\")"), "true");
    assert_eq!(shown("now().time()"), "09:30:00");
    assert_eq!(shown("(now() - date(\"2026-12-09\")).hours"), "33.5");
    assert!(shown("date(\"demain\")").starts_with("error"));
}

#[test]
fn dates_are_written_in_the_language_asked() {
    let day = Date::parse("2026-12-01T14:05:00").unwrap();
    assert_eq!(
        day.format_in("dddd Do MMMM YYYY, HH:mm", Locale::French),
        "mardi 1er décembre 2026, 14:05"
    );
    assert_eq!(day.format_in("ddd D MMM", Locale::French), "mar. 1 déc.");
    assert_eq!(day.format_in("dd", Locale::French), "ma");
    assert_eq!(day.format_in("ddd Do MMM", Locale::English), "Tue 1st Dec");
    assert_eq!(Locale::from_tag("fr-FR"), Locale::French);
    assert_eq!(Locale::from_tag("en"), Locale::English);
    assert_eq!(Locale::from_tag(""), Locale::English);
}

#[test]
fn mistakes_are_error_values_not_failures() {
    assert!(shown("nope()").starts_with("error: Cannot find function"));
    assert!(shown("\"x\".nope()").starts_with("error"));
    assert!(shown("number(\"abc\")").starts_with("error"));
    assert!(shown("\"x\".repeat(-1)").starts_with("error"));
    assert!(shown("/(/.matches(\"x\")").starts_with("error"));
    assert!(parse("1 +").is_err());
    assert!(parse("(1").is_err());
    assert!(parse("1 2").is_err());
    assert!(parse("\"open").is_err());
}

#[test]
fn hostile_expressions_stay_within_limits() {
    let deep = format!("{}1{}", "(".repeat(200), ")".repeat(200));
    assert!(parse(&deep).is_err(), "nesting is bounded");
    assert!(parse(&"1+".repeat(3000)).is_err(), "length is bounded");
    assert!(shown("\"x\".repeat(100000000)").starts_with("error: Text too long"));
    assert!(shown("\"ab\".repeat(400000).split(\"\").length").starts_with("error: List too long"));
    let vault = vault();
    let ten = "[1,2,3,4,5,6,7,8,9,10]";
    let costly = format!("{}value{}", format!("{ten}.map(").repeat(8), ")".repeat(8));
    let started = std::time::Instant::now();
    let value = evaluate(&costly, &vault, Some(0), now());
    assert!(
        matches!(value, Value::Error(ref m) if m.contains("too costly")),
        "{value:?}"
    );
    assert!(started.elapsed().as_secs() < 20);
}
