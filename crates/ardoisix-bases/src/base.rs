// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The YAML model of a base: filters, formulas, properties, summaries and views.

use crate::eval::Formulas;
use crate::expr::{parse, Expr};
use serde_yaml_ng::Value as Yaml;
use std::collections::BTreeMap;
use std::fmt;

/// Largest base accepted, in bytes.
pub const MAX_BASE: usize = 256 * 1024;
/// Most views, formulas, columns or filter entries of a base.
pub const MAX_ENTRIES: usize = 256;
/// Deepest nesting of `and`, `or` and `not` filters.
pub const MAX_FILTER_DEPTH: usize = 16;

/// Why a base could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseError {
    TooLarge,
    InvalidYaml,
    NotAMapping,
}

impl fmt::Display for BaseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TooLarge => "The base is too large",
            Self::InvalidYaml => "The base is not valid YAML",
            Self::NotAMapping => "The base must be a YAML mapping",
        })
    }
}

impl std::error::Error for BaseError {}

/// A filter tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    /// Every file.
    All,
    Expr(Result<Expr, String>),
    And(Vec<Filter>),
    Or(Vec<Filter>),
    /// None of the files matching all of these.
    Not(Vec<Filter>),
    Invalid(String),
}

/// Sort or group order of a property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub property: String,
    pub descending: bool,
}

/// One view of a base.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// `table`, `cards`, `list` or another kind, shown as a table when unknown.
    pub kind: String,
    pub name: String,
    pub limit: Option<usize>,
    pub filters: Filter,
    /// Properties shown, in order.
    pub order: Vec<String>,
    pub sort: Vec<Order>,
    pub group_by: Option<Order>,
    /// Summary name per property.
    pub summaries: BTreeMap<String, String>,
    /// Property holding the image of a card.
    pub image: Option<String>,
}

/// A parsed base.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Base {
    pub filters: Option<Filter>,
    pub formulas: Formulas,
    /// Display name per property.
    pub display_names: BTreeMap<String, String>,
    pub summaries: BTreeMap<String, Result<Expr, String>>,
    pub views: Vec<View>,
}

fn string(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(s) => Some(s.clone()),
        Yaml::Number(n) => Some(n.to_string()),
        Yaml::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn expression(source: &str) -> Result<Expr, String> {
    parse(source).map_err(|e| format!("{e}: {source}"))
}

/// A filter tree of YAML.
pub fn filter(value: &Yaml, depth: usize) -> Filter {
    if depth > MAX_FILTER_DEPTH {
        return Filter::Invalid("Filters nested too deeply".to_owned());
    }
    match value {
        Yaml::Null => Filter::All,
        Yaml::Mapping(map) => {
            if map.len() != 1 {
                return Filter::Invalid(
                    "A filter group needs exactly one of and, or, not".to_owned(),
                );
            }
            let (key, children) = map.iter().next().expect("one entry");
            let children: Vec<Filter> = match children {
                Yaml::Sequence(items) => items
                    .iter()
                    .take(MAX_ENTRIES)
                    .map(|item| filter(item, depth + 1))
                    .collect(),
                single => vec![filter(single, depth + 1)],
            };
            match key.as_str() {
                Some("and") => Filter::And(children),
                Some("or") => Filter::Or(children),
                Some("not") => Filter::Not(children),
                _ => Filter::Invalid("A filter group needs exactly one of and, or, not".to_owned()),
            }
        }
        other => match string(other) {
            Some(source) => Filter::Expr(expression(&source)),
            None => Filter::Invalid("Unsupported filter".to_owned()),
        },
    }
}

fn order(value: &Yaml) -> Option<Order> {
    match value {
        Yaml::String(property) => Some(Order {
            property: property.clone(),
            descending: false,
        }),
        Yaml::Mapping(map) => {
            let property = map.get("property").and_then(string)?;
            let descending = map
                .get("direction")
                .and_then(Yaml::as_str)
                .is_some_and(|d| d.eq_ignore_ascii_case("desc"));
            Some(Order {
                property,
                descending,
            })
        }
        _ => None,
    }
}

fn view(value: &Yaml, index: usize) -> View {
    let get = |key: &str| value.get(key);
    let list = |key: &str| -> Vec<String> {
        match get(key) {
            Some(Yaml::Sequence(items)) => {
                items.iter().take(MAX_ENTRIES).filter_map(string).collect()
            }
            _ => Vec::new(),
        }
    };
    View {
        kind: get("type")
            .and_then(string)
            .unwrap_or_else(|| "table".to_owned()),
        name: get("name")
            .and_then(string)
            .unwrap_or_else(|| format!("View {}", index + 1)),
        limit: get("limit")
            .and_then(Yaml::as_u64)
            .map(|n| n.min(usize::MAX as u64) as usize),
        filters: get("filters").map_or(Filter::All, |f| filter(f, 0)),
        order: list("order"),
        sort: match get("sort") {
            Some(Yaml::Sequence(items)) => {
                items.iter().take(MAX_ENTRIES).filter_map(order).collect()
            }
            _ => Vec::new(),
        },
        group_by: get("groupBy").and_then(order),
        summaries: match get("summaries") {
            Some(Yaml::Mapping(map)) => map
                .iter()
                .take(MAX_ENTRIES)
                .filter_map(|(k, v)| Some((string(k)?, string(v)?)))
                .collect(),
            _ => BTreeMap::new(),
        },
        image: get("image").and_then(string),
    }
}

/// Read a base from its YAML source.
pub fn parse_base(source: &str) -> Result<Base, BaseError> {
    if source.len() > MAX_BASE {
        return Err(BaseError::TooLarge);
    }
    if source.trim().is_empty() {
        return Ok(Base::default());
    }
    let document: Yaml = serde_yaml_ng::from_str(source).map_err(|_| BaseError::InvalidYaml)?;
    let root = match document {
        Yaml::Mapping(map) => map,
        Yaml::Null => return Ok(Base::default()),
        _ => return Err(BaseError::NotAMapping),
    };
    let section = |key: &str| root.get(key).and_then(Yaml::as_mapping);
    let mut base = Base {
        filters: root.get("filters").map(|f| filter(f, 0)),
        ..Base::default()
    };
    if let Some(formulas) = section("formulas") {
        for (name, source) in formulas.iter().take(MAX_ENTRIES) {
            if let (Some(name), Some(source)) = (string(name), string(source)) {
                base.formulas.insert(name, expression(&source));
            }
        }
    }
    if let Some(properties) = section("properties") {
        for (name, settings) in properties.iter().take(MAX_ENTRIES * 4) {
            let label = settings
                .get("displayName")
                .and_then(string)
                .filter(|l| !l.is_empty());
            if let (Some(name), Some(label)) = (string(name), label) {
                base.display_names.insert(name, label);
            }
        }
    }
    if let Some(summaries) = section("summaries") {
        for (name, source) in summaries.iter().take(MAX_ENTRIES) {
            if let (Some(name), Some(source)) = (string(name), string(source)) {
                base.summaries.insert(name, expression(&source));
            }
        }
    }
    if let Some(Yaml::Sequence(views)) = root.get("views") {
        base.views = views
            .iter()
            .take(MAX_ENTRIES)
            .enumerate()
            .map(|(i, v)| view(v, i))
            .collect();
    }
    Ok(base)
}

/// The expression reading a property of a view: `note.x` or `x`, `file.x`, `formula.x`.
pub fn property_expr(property: &str) -> Expr {
    let (root, name) = match property.split_once('.') {
        Some((root @ ("note" | "file" | "formula"), name)) => (root, name),
        _ => ("note", property),
    };
    Expr::Member(Box::new(Expr::Ident(root.to_owned())), name.to_owned())
}

/// Default label of a property: its name, `file name` for `file.name`.
pub fn property_label(base: &Base, property: &str) -> String {
    let keyed = if property.contains('.') {
        property.to_owned()
    } else {
        format!("note.{property}")
    };
    if let Some(label) = base
        .display_names
        .get(&keyed)
        .or_else(|| base.display_names.get(property))
    {
        return label.clone();
    }
    match property.split_once('.') {
        Some(("note" | "formula", name)) => name.to_owned(),
        Some(("file", name)) => format!("file {name}"),
        _ => property.to_owned(),
    }
}
