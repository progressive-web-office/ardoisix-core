// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Running a view of a base over the files of a vault.

use crate::base::{property_expr, property_label, Base, Filter, View};
use crate::date::{duration_text, Date, Duration, Locale};
use crate::eval::{Evaluator, Shared, TOO_COSTLY};
use crate::value::{
    as_number, humanize, is_external, number_text, plain, sort_order, text, Paths, Value,
};
use crate::vault::Vault;
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::HashSet;

/// Default evaluation budget of a query, in expression steps.
pub const DEFAULT_STEPS: u64 = 20_000_000;
/// Most rows returned by a query.
pub const MAX_ROWS: usize = 10_000;
/// Most items of a list shown in a cell.
pub const MAX_CELL_ITEMS: usize = 100;
/// Longest text shown in a cell, in characters.
pub const MAX_CELL_TEXT: usize = 2000;

/// Columns naming the file of a row, shown as links to it.
const NAMES_OF_FILE: [&str; 3] = ["file.name", "file.basename", "file.path"];

/// What a cell shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Cell {
    Empty,
    Text {
        text: String,
    },
    Number {
        value: f64,
        text: String,
    },
    Bool {
        value: bool,
    },
    Date {
        text: String,
    },
    /// A note of the vault (`path`) or a web address (`url`).
    Link {
        text: String,
        path: Option<String>,
        url: Option<String>,
    },
    List {
        items: Vec<Cell>,
    },
    Image {
        src: String,
    },
    Icon {
        name: String,
    },
    Error {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Column {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub path: String,
    pub cells: Vec<Cell>,
    /// Image of a card, when the view names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<Cell>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    /// The grouped value; absent for files without one or when not grouped.
    pub key: Option<Cell>,
    pub rows: Vec<Row>,
}

/// The result of a view.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewResult {
    pub name: String,
    /// Type of the view: `table`, `cards`, `list`...
    #[serde(rename = "type")]
    pub kind: String,
    /// Names of every view of the base, for switching.
    pub views: Vec<String>,
    pub columns: Vec<Column>,
    pub groups: Vec<Group>,
    /// Matching files before the limit.
    pub total: usize,
    /// One summary per column, when asked.
    pub summaries: Vec<Option<Cell>>,
    /// Problems of the base: invalid filters or formulas, exhausted budget.
    pub problems: Vec<String>,
}

/// Options of a query.
#[derive(Debug, Clone)]
pub struct Query {
    pub now: Date,
    /// The file `this` refers to: the base, or the note embedding it.
    pub this: Option<usize>,
    /// Name of the view; the first view when absent or unknown.
    pub view: Option<String>,
    pub steps: u64,
    /// Language of the month and day names that formats write.
    pub locale: Locale,
}

impl Query {
    pub fn new(now: Date) -> Self {
        Self {
            now,
            this: None,
            view: None,
            steps: DEFAULT_STEPS,
            locale: Locale::default(),
        }
    }
}

fn clip(text: String) -> String {
    if text.chars().count() > MAX_CELL_TEXT {
        let mut clipped: String = text.chars().take(MAX_CELL_TEXT).collect();
        clipped.push('…');
        clipped
    } else {
        text
    }
}

/// What a value shows in a cell.
pub fn cell(value: &Value, vault: &Vault) -> Cell {
    cell_at(value, vault, 0)
}

fn note_link(vault: &Vault, file: usize, display: Option<String>) -> Cell {
    let label = display.unwrap_or_else(|| {
        vault
            .file(file)
            .map_or(String::new(), |f| f.basename().to_owned())
    });
    Cell::Link {
        text: clip(label),
        path: Some(vault.path(file).to_owned()),
        url: None,
    }
}

fn cell_at(value: &Value, vault: &Vault, depth: usize) -> Cell {
    match value {
        Value::Null => Cell::Empty,
        Value::Str(s) if s.is_empty() => Cell::Empty,
        Value::Str(s) => {
            let trimmed = s.trim();
            if trimmed.starts_with("[[")
                && trimmed.ends_with("]]")
                && trimmed.matches("[[").count() == 1
            {
                let link = vault.link(trimmed, None);
                return match link.file {
                    Some(file) => note_link(vault, file, link.display),
                    None => Cell::Link {
                        text: clip(link.display.unwrap_or(link.target)),
                        path: None,
                        url: None,
                    },
                };
            }
            if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
                && !trimmed.contains(char::is_whitespace)
            {
                return Cell::Link {
                    text: clip(trimmed.to_owned()),
                    path: None,
                    url: Some(trimmed.to_owned()),
                };
            }
            Cell::Text {
                text: clip(s.clone()),
            }
        }
        Value::Bool(b) => Cell::Bool { value: *b },
        Value::Number(n) => Cell::Number {
            value: if n.is_finite() { *n } else { 0.0 },
            text: number_text(*n),
        },
        Value::Date(date) => Cell::Date {
            text: date.to_text(),
        },
        Value::Duration(d) => Cell::Text { text: humanize(*d) },
        Value::List(items) if depth < 2 => Cell::List {
            items: items
                .iter()
                .take(MAX_CELL_ITEMS)
                .map(|item| cell_at(item, vault, depth + 1))
                .collect(),
        },
        Value::File(file) => note_link(vault, *file, None),
        Value::Link(link) => match link.file {
            Some(file) => note_link(vault, file, link.display.clone()),
            None if is_external(&link.target) => Cell::Link {
                text: clip(link.display.clone().unwrap_or_else(|| link.target.clone())),
                path: None,
                url: (link.target.starts_with("https://") || link.target.starts_with("http://"))
                    .then(|| link.target.clone()),
            },
            None => Cell::Link {
                text: clip(link.display.clone().unwrap_or_else(|| link.target.clone())),
                path: None,
                url: None,
            },
        },
        Value::Image(src) => Cell::Image { src: src.clone() },
        Value::Icon(name) => Cell::Icon { name: name.clone() },
        Value::Error(message) => Cell::Error {
            text: clip(message.clone()),
        },
        Value::Html(html) => Cell::Text {
            text: clip(html.clone()),
        },
        other => Cell::Text {
            text: clip(text(other, vault)),
        },
    }
}

fn matches(filter: &Filter, evaluator: &mut Evaluator<'_>) -> bool {
    match filter {
        Filter::All => true,
        Filter::Expr(Ok(expr)) => {
            let value = evaluator.eval(expr);
            !matches!(value, Value::Error(_)) && value.truthy()
        }
        Filter::Expr(Err(_)) | Filter::Invalid(_) => false,
        Filter::And(children) => children.iter().all(|c| matches(c, evaluator)),
        Filter::Or(children) => children.iter().any(|c| matches(c, evaluator)),
        Filter::Not(children) => !children.iter().all(|c| matches(c, evaluator)),
    }
}

fn filter_problems(filter: &Filter, problems: &mut Vec<String>) {
    match filter {
        Filter::Expr(Err(message)) | Filter::Invalid(message) => problems.push(message.clone()),
        Filter::And(children) | Filter::Or(children) | Filter::Not(children) => {
            children.iter().for_each(|c| filter_problems(c, problems));
        }
        _ => {}
    }
}

/// Summary of the values of a column: a built-in name or a formula of the base.
fn summary(name: &str, values: &[Value], base: &Base, evaluator: &mut Evaluator<'_>) -> Value {
    let numbers: Vec<f64> = values
        .iter()
        .filter_map(|v| {
            matches!(v, Value::Number(_))
                .then(|| as_number(v).ok())
                .flatten()
        })
        .collect();
    let dates: Vec<Date> = values
        .iter()
        .filter_map(|v| {
            if let Value::Date(d) = v {
                Some(*d)
            } else {
                None
            }
        })
        .collect();
    let number_or_null = |n: Option<f64>| n.map_or(Value::Null, Value::Number);
    let sum: f64 = numbers.iter().sum();
    let mean = (!numbers.is_empty()).then(|| sum / numbers.len() as f64);
    let min = numbers.iter().copied().reduce(f64::min);
    let max = numbers.iter().copied().reduce(f64::max);
    match name.to_lowercase().as_str() {
        "average" | "mean" => number_or_null(mean),
        "min" => number_or_null(min),
        "max" => number_or_null(max),
        "sum" => Value::Number(sum),
        "range" if !dates.is_empty() && numbers.is_empty() => {
            let (first, last) = (
                dates.iter().min().expect("dates"),
                dates.iter().max().expect("dates"),
            );
            Value::Str(duration_text(Duration {
                months: 0,
                ms: last.ms - first.ms,
            }))
        }
        "range" => number_or_null(max.zip(min).map(|(a, b)| a - b)),
        "median" => {
            let mut sorted = numbers.clone();
            sorted.sort_by(f64::total_cmp);
            let n = sorted.len();
            number_or_null((n > 0).then(|| {
                if n % 2 == 1 {
                    sorted[n / 2]
                } else {
                    (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
                }
            }))
        }
        "stddev" => number_or_null(mean.map(|m| {
            (numbers.iter().map(|x| (x - m).powi(2)).sum::<f64>() / numbers.len() as f64).sqrt()
        })),
        "earliest" => dates.iter().min().map_or(Value::Null, |d| Value::Date(*d)),
        "latest" => dates.iter().max().map_or(Value::Null, |d| Value::Date(*d)),
        "checked" => Value::Number(
            values
                .iter()
                .filter(|v| matches!(v, Value::Bool(true)))
                .count() as f64,
        ),
        "unchecked" => Value::Number(
            values
                .iter()
                .filter(|v| matches!(v, Value::Bool(false)))
                .count() as f64,
        ),
        "empty" => Value::Number(values.iter().filter(|v| v.is_empty()).count() as f64),
        "filled" => Value::Number(values.iter().filter(|v| !v.is_empty()).count() as f64),
        "unique" => {
            let keys: HashSet<String> = values
                .iter()
                .filter(|v| !v.is_empty())
                .map(|v| plain(v, evaluator.vault).to_string())
                .collect();
            Value::Number(keys.len() as f64)
        }
        _ => match base.summaries.get(name) {
            Some(Ok(expr)) => evaluator.eval_with(expr, "values", Value::list(values.to_vec())),
            Some(Err(message)) => Value::error(message.clone()),
            None => Value::error(format!("Unknown summary {name}")),
        },
    }
}

/// A view to show when a base has none: every file by name.
fn default_view() -> View {
    View {
        kind: "table".to_owned(),
        name: "Table".to_owned(),
        limit: None,
        filters: Filter::All,
        order: vec!["file.name".to_owned()],
        sort: Vec::new(),
        group_by: None,
        summaries: Default::default(),
        image: None,
    }
}

/// Run a view of a base over the files of a vault.
pub fn run(base: &Base, vault: &Vault, query: &Query) -> ViewResult {
    let fallback = default_view();
    let view = query
        .view
        .as_deref()
        .and_then(|name| base.views.iter().find(|v| v.name == name))
        .or_else(|| base.views.first())
        .unwrap_or(&fallback);
    let mut problems = Vec::new();
    if let Some(filter) = &base.filters {
        filter_problems(filter, &mut problems);
    }
    filter_problems(&view.filters, &mut problems);
    for (name, formula) in &base.formulas {
        if let Err(message) = formula {
            problems.push(format!("formula.{name}: {message}"));
        }
    }
    let order = if view.order.is_empty() {
        fallback.order.clone()
    } else {
        view.order.clone()
    };
    let columns: Vec<Column> = order
        .iter()
        .map(|id| Column {
            id: id.clone(),
            label: property_label(base, id),
        })
        .collect();
    let column_exprs: Vec<_> = order.iter().map(|id| property_expr(id)).collect();
    let sort_exprs: Vec<_> = view
        .sort
        .iter()
        .map(|o| (property_expr(&o.property), o.descending))
        .collect();
    let group_expr = view.group_by.as_ref().map(|o| property_expr(&o.property));
    let image_expr = view.image.as_deref().map(property_expr);

    struct Matched {
        file: usize,
        values: Vec<Value>,
        keys: Vec<Value>,
        group: Option<Value>,
        image: Option<Value>,
    }
    let mut shared = Shared::new(query.steps);
    shared.locale = query.locale;
    let mut matched = Vec::new();
    for file in 0..vault.files().len() {
        if shared.exhausted() {
            break;
        }
        let mut evaluator = Evaluator::new(
            vault,
            &base.formulas,
            query.now,
            query.this,
            Some(file),
            &mut shared,
        );
        let selected = base
            .filters
            .as_ref()
            .is_none_or(|f| matches(f, &mut evaluator))
            && matches(&view.filters, &mut evaluator);
        if !selected {
            continue;
        }
        let values = column_exprs.iter().map(|e| evaluator.eval(e)).collect();
        let keys = sort_exprs.iter().map(|(e, _)| evaluator.eval(e)).collect();
        let group = group_expr.as_ref().map(|e| evaluator.eval(e));
        let image = image_expr.as_ref().map(|e| evaluator.eval(e));
        matched.push(Matched {
            file,
            values,
            keys,
            group,
            image,
        });
    }
    if shared.exhausted() {
        problems.push(TOO_COSTLY.to_owned());
    }

    let compare_keys = |a: &Matched, b: &Matched| -> Ordering {
        for (i, (_, descending)) in sort_exprs.iter().enumerate() {
            let order = sort_order(&a.keys[i], &b.keys[i], vault);
            let order = if *descending && !a.keys[i].is_empty() && !b.keys[i].is_empty() {
                order.reverse()
            } else {
                order
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        crate::value::natural(vault.path(a.file), vault.path(b.file))
    };
    matched.sort_by(compare_keys);
    if let Some(group) = &view.group_by {
        let descending = group.descending;
        matched.sort_by(|a, b| {
            let (x, y) = (
                a.group.as_ref().unwrap_or(&Value::Null),
                b.group.as_ref().unwrap_or(&Value::Null),
            );
            let order = sort_order(x, y, vault);
            if descending && !x.is_empty() && !y.is_empty() {
                order.reverse()
            } else {
                order
            }
        });
    }
    let total = matched.len();
    matched.truncate(view.limit.unwrap_or(MAX_ROWS).min(MAX_ROWS));

    let mut summaries = vec![None; columns.len()];
    if !view.summaries.is_empty() {
        let mut evaluator = Evaluator::new(
            vault,
            &base.formulas,
            query.now,
            query.this,
            None,
            &mut shared,
        );
        for (i, id) in order.iter().enumerate() {
            let name = view.summaries.get(id).or_else(|| {
                let bare = id.strip_prefix("note.").unwrap_or(id);
                view.summaries
                    .get(bare)
                    .or_else(|| view.summaries.get(&format!("note.{bare}")))
            });
            if let Some(name) = name {
                let values: Vec<Value> = matched.iter().map(|m| m.values[i].clone()).collect();
                summaries[i] = Some(cell(&summary(name, &values, base, &mut evaluator), vault));
            }
        }
    }

    let mut groups: Vec<Group> = Vec::new();
    let mut last_key: Option<Value> = None;
    for m in matched {
        let path = vault.path(m.file).to_owned();
        let row = Row {
            cells: m
                .values
                .iter()
                .zip(&order)
                .map(|(v, id)| match cell(v, vault) {
                    // The name or path of the file of a row leads to it.
                    Cell::Text { text } if NAMES_OF_FILE.contains(&id.as_str()) => Cell::Link {
                        text,
                        path: Some(path.clone()),
                        url: None,
                    },
                    other => other,
                })
                .collect(),
            path,
            image: m.image.as_ref().map(|v| cell(v, vault)),
        };
        let starts = match (&view.group_by, groups.last()) {
            (None, None) => true,
            (None, Some(_)) => false,
            (Some(_), None) => true,
            (Some(_), Some(_)) => {
                let key = m.group.as_ref().unwrap_or(&Value::Null);
                !last_key.as_ref().is_some_and(|last| {
                    crate::value::equals(last, key, vault) || (last.is_empty() && key.is_empty())
                })
            }
        };
        if starts {
            let key = m.group.clone().filter(|k| !k.is_empty());
            groups.push(Group {
                key: key.as_ref().map(|k| cell(k, vault)),
                rows: Vec::new(),
            });
            last_key = Some(m.group.clone().unwrap_or(Value::Null));
        }
        groups.last_mut().expect("a group").rows.push(row);
    }

    ViewResult {
        name: view.name.clone(),
        kind: view.kind.clone(),
        views: base.views.iter().map(|v| v.name.clone()).collect(),
        columns,
        groups,
        total,
        summaries,
        problems,
    }
}
