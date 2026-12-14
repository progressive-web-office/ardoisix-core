// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Runtime values of expressions and their conversions.

use crate::date::{Date, Duration, MS_PER_DAY, MS_PER_HOUR, MS_PER_MINUTE, MS_PER_SECOND};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A compiled regular expression with its source.
#[derive(Debug)]
pub struct Pattern {
    pub regex: regex::Regex,
    pub source: String,
    pub flags: String,
}

/// A link to a note, resolved against the files of the vault when possible.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// Target as written, without brackets, alias or a leading `!`.
    pub target: String,
    pub display: Option<String>,
    /// Index of the file the link points to.
    pub file: Option<usize>,
}

/// A value of an expression.
#[derive(Debug, Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Date(Date),
    Duration(Duration),
    List(Arc<Vec<Value>>),
    Object(Arc<BTreeMap<String, Value>>),
    /// Index of a file of the vault.
    File(usize),
    Link(Link),
    Regex(Arc<Pattern>),
    Html(String),
    Image(String),
    Icon(String),
    Error(String),
}

impl Value {
    pub fn list(items: Vec<Value>) -> Self {
        Self::List(Arc::new(items))
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::Error(message.into())
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::Str(_) => "string",
            Self::Date(_) => "date",
            Self::Duration(_) => "duration",
            Self::List(_) => "list",
            Self::Object(_) => "object",
            Self::File(_) => "file",
            Self::Link(_) => "link",
            Self::Regex(_) => "regexp",
            Self::Html(_) => "html",
            Self::Image(_) => "image",
            Self::Icon(_) => "icon",
            Self::Error(_) => "error",
        }
    }

    /// Truthiness: null, false, 0, NaN, the empty string and errors are false.
    pub fn truthy(&self) -> bool {
        match self {
            Self::Null | Self::Error(_) => false,
            Self::Bool(value) => *value,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::Str(text) => !text.is_empty(),
            _ => true,
        }
    }

    /// Emptiness: null, the empty string, NaN, the empty list and the empty object.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Null => true,
            Self::Str(text) => text.is_empty(),
            Self::Number(n) => n.is_nan(),
            Self::List(items) => items.is_empty(),
            Self::Object(entries) => entries.is_empty(),
            _ => false,
        }
    }
}

/// Text of a number as JavaScript writes it.
pub fn number_text(n: f64) -> String {
    if n.is_nan() {
        "NaN".to_owned()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else if n == n.trunc() && n.abs() < 1e21 {
        format!("{}", n as i128)
    } else {
        format!("{n}")
    }
}

/// Words of a duration, as `a day`, `3 hours` or `2 months`.
pub fn humanize(duration: Duration) -> String {
    let ms = duration.total_ms().abs();
    let seconds = ms / MS_PER_SECOND as f64;
    let minutes = ms / MS_PER_MINUTE as f64;
    let hours = ms / MS_PER_HOUR as f64;
    let days = ms / MS_PER_DAY as f64;
    let months = days / 30.436_875;
    let years = days / 365.2425;
    let count = |n: f64, unit: &str| format!("{} {unit}", n.round() as i64);
    if seconds < 45.0 {
        "a few seconds".to_owned()
    } else if seconds < 90.0 {
        "a minute".to_owned()
    } else if minutes < 45.0 {
        count(minutes, "minutes")
    } else if minutes < 90.0 {
        "an hour".to_owned()
    } else if hours < 22.0 {
        count(hours, "hours")
    } else if hours < 36.0 {
        "a day".to_owned()
    } else if days < 26.0 {
        count(days, "days")
    } else if days < 46.0 {
        "a month".to_owned()
    } else if months < 10.5 {
        count(months, "months")
    } else if months < 18.0 {
        "a year".to_owned()
    } else {
        count(years, "years")
    }
}

/// Mapping of values to text, given the paths of the vault's files.
pub trait Paths {
    fn path(&self, file: usize) -> &str;
}

/// Text of a value: what `toString()` and string concatenation produce.
pub fn text(value: &Value, paths: &dyn Paths) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number_text(*n),
        Value::Str(s) | Value::Html(s) | Value::Icon(s) | Value::Error(s) => s.clone(),
        Value::Date(date) => {
            if date.timed {
                date.format("YYYY-MM-DDTHH:mm:ss")
            } else {
                date.format("YYYY-MM-DD")
            }
        }
        Value::Duration(duration) => humanize(*duration),
        Value::List(items) => items
            .iter()
            .map(|item| text(item, paths))
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => plain(value, paths).to_string(),
        Value::File(index) => paths.path(*index).to_owned(),
        Value::Link(link) => {
            if is_external(&link.target) {
                link.target.clone()
            } else {
                match &link.display {
                    Some(display) => format!("[[{}|{display}]]", link.target),
                    None => format!("[[{}]]", link.target),
                }
            }
        }
        Value::Regex(pattern) => format!("/{}/{}", pattern.source, pattern.flags),
        Value::Image(src) => format!("![]({src})"),
    }
}

/// Whether a link target is a URL with a scheme.
pub fn is_external(target: &str) -> bool {
    let Some((scheme, _)) = target.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        && scheme.len() > 1
}

/// A plain structure of a value, for equality and output.
pub fn plain(value: &Value, paths: &dyn Paths) -> serde_json::Value {
    use serde_json::Value as J;
    match value {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Number(n) => serde_json::Number::from_f64(*n).map_or(J::Null, J::Number),
        Value::List(items) => J::Array(items.iter().map(|item| plain(item, paths)).collect()),
        Value::Object(entries) => J::Object(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), plain(v, paths)))
                .collect(),
        ),
        Value::File(index) => J::String(paths.path(*index).to_owned()),
        Value::Link(link) => J::String(
            link.file
                .map_or(link.target.clone(), |f| paths.path(f).to_owned()),
        ),
        Value::Error(message) => serde_json::json!({ "error": message }),
        other => J::String(text(other, paths)),
    }
}

/// Number of a value, or an error message.
pub fn as_number(value: &Value) -> Result<f64, String> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Null => Ok(0.0),
        Value::Str(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(0.0);
            }
            let unsigned = trimmed.trim_start_matches(['+', '-']);
            let numeric = unsigned == "Infinity"
                || unsigned
                    .chars()
                    .all(|c| c.is_ascii_digit() || "eE+-.".contains(c));
            numeric
                .then(|| trimmed.parse::<f64>().ok())
                .flatten()
                .ok_or_else(|| format!("Unable to parse \"{text}\" as a number."))
        }
        Value::Date(date) => Ok(date.ms as f64),
        Value::Duration(duration) => Ok(duration.total_ms()),
        Value::Error(message) => Err(message.clone()),
        other => Err(format!("Cannot convert {} to number", other.type_name())),
    }
}

/// Equality of two values, without conversion between types.
pub fn equals(left: &Value, right: &Value, paths: &dyn Paths) -> bool {
    match (left, right) {
        (Value::Link(a), Value::Link(b)) => match (a.file, b.file) {
            (Some(x), Some(y)) => x == y,
            _ => strip_md(&a.target).eq_ignore_ascii_case(strip_md(&b.target)),
        },
        (Value::Link(link), Value::File(file)) | (Value::File(file), Value::Link(link)) => {
            link.file == Some(*file)
        }
        (Value::Date(a), Value::Date(b)) => a.ms == b.ms,
        (Value::Number(a), Value::Number(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Null, Value::Null) => true,
        _ => left.type_name() == right.type_name() && plain(left, paths) == plain(right, paths),
    }
}

fn strip_md(target: &str) -> &str {
    let target = target.split('#').next().unwrap_or(target);
    target.strip_suffix(".md").unwrap_or(target)
}

/// Natural order of two texts: digits compare as numbers, letters ignoring case.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let order = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                let order = c.to_lowercase().cmp(d.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Order of values for sorting rows: empty values last, then by type.
pub fn sort_order(left: &Value, right: &Value, paths: &dyn Paths) -> Ordering {
    let rank = |v: &Value| match v {
        Value::Null | Value::Error(_) => 9,
        Value::Str(s) if s.is_empty() => 9,
        Value::Number(_) => 0,
        Value::Date(_) => 1,
        Value::Duration(_) => 2,
        Value::Bool(_) => 3,
        _ => 4,
    };
    let (a, b) = (rank(left), rank(right));
    if a != b {
        return a.cmp(&b);
    }
    match (left, right) {
        (Value::Number(x), Value::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Value::Date(x), Value::Date(y)) => x.ms.cmp(&y.ms),
        (Value::Duration(x), Value::Duration(y)) => x
            .total_ms()
            .partial_cmp(&y.total_ms())
            .unwrap_or(Ordering::Equal),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => natural(&text(left, paths), &text(right, paths)),
    }
}
