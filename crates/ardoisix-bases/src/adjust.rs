// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Changes made to a view from its toolbar (sort, grouping, shown properties, added
//! filters, name) written back into the YAML of the base, the rest of the base kept.
//! The result is shown without touching the base, or saved in it or in a new base.

use crate::base::{Order, MAX_BASE, MAX_ENTRIES};
use crate::expr::parse;
use crate::BaseError;
use serde_yaml_ng::{Mapping, Value as Yaml};
use std::fmt;

/// Longest property name or filter accepted.
const MAX_TEXT: usize = 1024;

/// What changes in a view; `None` keeps what the view says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Adjustment {
    /// Sort keys, the first one first; empty for none.
    pub sort: Option<Vec<Order>>,
    /// The grouping; `Some(None)` removes it.
    pub group_by: Option<Option<Order>>,
    /// Properties shown, in order.
    pub order: Option<Vec<String>>,
    /// Expressions every note shown must also satisfy.
    pub filters: Vec<String>,
    /// New name of the view.
    pub name: Option<String>,
}

/// Why a view could not be changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdjustError {
    Base(BaseError),
    UnknownView,
    Filter(String),
    Property,
}

impl fmt::Display for AdjustError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Base(error) => error.fmt(formatter),
            Self::UnknownView => formatter.write_str("The base has no such view"),
            Self::Filter(message) => write!(formatter, "Invalid filter: {message}"),
            Self::Property => formatter.write_str("Invalid property name"),
        }
    }
}

impl std::error::Error for AdjustError {}

fn order_yaml(order: &Order) -> Result<Yaml, AdjustError> {
    let property = valid_property(&order.property)?;
    let mut map = Mapping::new();
    map.insert("property".into(), property.into());
    map.insert(
        "direction".into(),
        if order.descending { "DESC" } else { "ASC" }.into(),
    );
    Ok(Yaml::Mapping(map))
}

fn valid_property(property: &str) -> Result<String, AdjustError> {
    let property = property.trim();
    if property.is_empty() || property.len() > MAX_TEXT || property.chars().any(char::is_control) {
        return Err(AdjustError::Property);
    }
    Ok(property.to_owned())
}

/// The YAML of the base `source` with the view `view` (the first one when `None`)
/// changed as `adjustment` says.
pub fn adjust_view(
    source: &str,
    view: Option<&str>,
    adjustment: &Adjustment,
) -> Result<String, AdjustError> {
    if source.len() > MAX_BASE {
        return Err(AdjustError::Base(BaseError::TooLarge));
    }
    let document: Yaml = if source.trim().is_empty() {
        Yaml::Null
    } else {
        serde_yaml_ng::from_str(source).map_err(|_| AdjustError::Base(BaseError::InvalidYaml))?
    };
    let mut root = match document {
        Yaml::Mapping(map) => map,
        Yaml::Null => Mapping::new(),
        _ => return Err(AdjustError::Base(BaseError::NotAMapping)),
    };
    if !matches!(root.get("views"), Some(Yaml::Sequence(_))) {
        if view.is_some() {
            return Err(AdjustError::UnknownView);
        }
        let mut table = Mapping::new();
        table.insert("type".into(), "table".into());
        table.insert("name".into(), "Tableau".into());
        root.insert("views".into(), Yaml::Sequence(vec![Yaml::Mapping(table)]));
    }
    let Some(Yaml::Sequence(views)) = root.get_mut("views") else {
        return Err(AdjustError::UnknownView);
    };
    // Views are named as the parser names them, `View n` when they have no name.
    let index = match view {
        None => 0,
        Some(wanted) => views
            .iter()
            .take(MAX_ENTRIES)
            .position(|item| {
                item.get("name")
                    .and_then(Yaml::as_str)
                    .is_some_and(|name| name == wanted)
            })
            .or_else(|| {
                let n = wanted.strip_prefix("View ")?.parse::<usize>().ok()?;
                (n >= 1 && n <= views.len() && views[n - 1].get("name").is_none()).then(|| n - 1)
            })
            .ok_or(AdjustError::UnknownView)?,
    };
    if views.is_empty() {
        views.push(Yaml::Mapping(Mapping::new()));
    }
    let Some(Yaml::Mapping(target)) = views.get_mut(index) else {
        return Err(AdjustError::UnknownView);
    };

    if let Some(sort) = &adjustment.sort {
        if sort.is_empty() {
            target.remove("sort");
        } else {
            let items = sort
                .iter()
                .take(MAX_ENTRIES)
                .map(order_yaml)
                .collect::<Result<Vec<_>, _>>()?;
            target.insert("sort".into(), Yaml::Sequence(items));
        }
    }
    match &adjustment.group_by {
        Some(Some(group)) => {
            target.insert("groupBy".into(), order_yaml(group)?);
        }
        Some(None) => {
            target.remove("groupBy");
        }
        None => {}
    }
    if let Some(order) = &adjustment.order {
        let items = order
            .iter()
            .take(MAX_ENTRIES)
            .map(|property| valid_property(property).map(Yaml::from))
            .collect::<Result<Vec<_>, _>>()?;
        target.insert("order".into(), Yaml::Sequence(items));
    }
    if !adjustment.filters.is_empty() {
        let mut parts = Vec::new();
        if let Some(existing) = target.remove("filters") {
            parts.push(existing);
        }
        for filter in adjustment.filters.iter().take(MAX_ENTRIES) {
            let filter = filter.trim();
            if filter.is_empty() || filter.len() > MAX_TEXT {
                return Err(AdjustError::Filter(filter.chars().take(80).collect()));
            }
            parse(filter).map_err(|error| AdjustError::Filter(error.to_string()))?;
            parts.push(filter.into());
        }
        let mut and = Mapping::new();
        and.insert("and".into(), Yaml::Sequence(parts));
        target.insert("filters".into(), Yaml::Mapping(and));
    }
    if let Some(name) = &adjustment.name {
        let name = name.trim();
        if name.is_empty() || name.len() > MAX_TEXT || name.chars().any(char::is_control) {
            return Err(AdjustError::Property);
        }
        target.insert("name".into(), name.into());
    }
    let text = serde_yaml_ng::to_string(&Yaml::Mapping(root))
        .map_err(|_| AdjustError::Base(BaseError::InvalidYaml))?;
    if text.len() > MAX_BASE {
        return Err(AdjustError::Base(BaseError::TooLarge));
    }
    Ok(text)
}
