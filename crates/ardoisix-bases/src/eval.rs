// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Evaluation of expressions against a file of the vault.

use crate::date::{parse_duration, Date, Duration};
use crate::expr::{BinaryOp, Expr, UnaryOp};
use crate::value::{as_number, equals, natural, text, Link, Paths, Pattern, Value};
use crate::vault::Vault;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Longest text an expression may build, in bytes.
pub const MAX_TEXT: usize = 1024 * 1024;
/// Longest list an expression may build.
pub const MAX_LIST: usize = 100_000;
/// Longest regular expression accepted, in bytes.
pub const MAX_PATTERN: usize = 1024;
/// Deepest chain of formulas using other formulas.
pub const MAX_FORMULA_DEPTH: usize = 16;
/// Message of an evaluation stopped by its budget.
pub const TOO_COSTLY: &str = "Expression too costly to evaluate";

/// State shared by every evaluation of one query: a step budget and compiled patterns.
#[derive(Debug)]
pub struct Shared {
    /// Language of the month and day names that formats write.
    pub locale: crate::date::Locale,
    steps: u64,
    exhausted: bool,
    patterns: HashMap<(String, String), Option<Arc<Pattern>>>,
}

impl Shared {
    pub fn new(steps: u64) -> Self {
        Self {
            locale: crate::date::Locale::default(),
            steps,
            exhausted: false,
            patterns: HashMap::new(),
        }
    }

    /// Whether the budget ran out.
    pub fn exhausted(&self) -> bool {
        self.exhausted
    }
}

/// Formulas of a base, parsed once.
pub type Formulas = BTreeMap<String, Result<Expr, String>>;

/// Evaluates expressions for one file (a row), caching its formulas.
pub struct Evaluator<'a> {
    pub vault: &'a Vault,
    pub formulas: &'a Formulas,
    pub now: Date,
    pub this: Option<usize>,
    pub file: Option<usize>,
    shared: &'a mut Shared,
    cache: HashMap<String, Value>,
    active: Vec<String>,
    locals: Vec<(&'static str, Value)>,
}

fn error_of(value: &Value) -> Option<Value> {
    matches!(value, Value::Error(_)).then(|| value.clone())
}

fn bounded_text(text: String) -> Value {
    if text.len() > MAX_TEXT {
        Value::error("Text too long")
    } else {
        Value::Str(text)
    }
}

fn bounded_list(items: Vec<Value>) -> Value {
    if items.len() > MAX_LIST {
        Value::error("List too long")
    } else {
        Value::list(items)
    }
}

/// Character range of a JavaScript `slice(start, end)` over `len` characters.
fn slice_range(len: usize, start: Option<f64>, end: Option<f64>) -> (usize, usize) {
    let clamp = |n: f64| -> usize {
        let n = n.trunc();
        if n < 0.0 {
            (len as f64 + n).max(0.0) as usize
        } else {
            (n as usize).min(len)
        }
    };
    let s = start.map_or(0, clamp);
    let e = end.map_or(len, clamp);
    (s, e.max(s))
}

fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    for c in text.chars() {
        if c.is_alphabetic() {
            if in_word {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            in_word = true;
        } else {
            out.push(c);
            in_word = false;
        }
    }
    out
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

impl<'a> Evaluator<'a> {
    pub fn new(
        vault: &'a Vault,
        formulas: &'a Formulas,
        now: Date,
        this: Option<usize>,
        file: Option<usize>,
        shared: &'a mut Shared,
    ) -> Self {
        Self {
            vault,
            formulas,
            now,
            this,
            file,
            shared,
            cache: HashMap::new(),
            active: Vec::new(),
            locals: Vec::new(),
        }
    }

    /// Evaluate with extra named values, such as `values` of a summary.
    pub fn eval_with(&mut self, expr: &Expr, name: &'static str, value: Value) -> Value {
        self.locals.push((name, value));
        let result = self.eval(expr);
        self.locals.pop();
        result
    }

    fn text(&self, value: &Value) -> String {
        text(value, self.vault)
    }

    fn tick(&mut self) -> bool {
        if self.shared.steps == 0 {
            self.shared.exhausted = true;
            return false;
        }
        self.shared.steps -= 1;
        true
    }

    fn local(&self, name: &str) -> Option<Value> {
        self.locals
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
    }

    fn property(&self, file: Option<usize>, name: &str) -> Value {
        file.and_then(|f| self.vault.file(f))
            .and_then(|f| f.properties.get(name))
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn properties(&self, file: Option<usize>) -> Value {
        file.and_then(|f| self.vault.file(f))
            .map_or(Value::Null, |f| {
                Value::Object(Arc::new(f.properties.clone()))
            })
    }

    /// The value of a formula of the base for the current file.
    pub fn formula(&mut self, name: &str) -> Value {
        if let Some(value) = self.cache.get(name) {
            return value.clone();
        }
        if self.active.iter().any(|n| n == name) {
            return Value::error(format!("Circular formula reference {name}"));
        }
        if self.active.len() >= MAX_FORMULA_DEPTH {
            return Value::error("Formulas nested too deeply");
        }
        let formulas = self.formulas;
        let value = match formulas.get(name) {
            None => Value::Null,
            Some(Err(message)) => Value::error(message.clone()),
            Some(Ok(expr)) => {
                self.active.push(name.to_owned());
                let saved = std::mem::take(&mut self.locals);
                let value = self.eval(expr);
                self.locals = saved;
                self.active.pop();
                value
            }
        };
        self.cache.insert(name.to_owned(), value.clone());
        value
    }

    /// Evaluate an expression; failures are error values.
    pub fn eval(&mut self, expr: &Expr) -> Value {
        if !self.tick() {
            return Value::error(TOO_COSTLY);
        }
        match expr {
            Expr::Null => Value::Null,
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Number(n) => Value::Number(*n),
            Expr::Str(s) => Value::Str(s.clone()),
            Expr::Regex { pattern, flags } => self.pattern(pattern, flags),
            Expr::List(items) => {
                let values = items.iter().map(|item| self.eval(item)).collect();
                Value::list(values)
            }
            Expr::Object(entries) => {
                let mut map = BTreeMap::new();
                for (key, item) in entries {
                    let value = self.eval(item);
                    map.insert(key.clone(), value);
                }
                Value::Object(Arc::new(map))
            }
            Expr::Ident(name) => self.ident(name),
            Expr::Member(object, name) => self.member(object, name),
            Expr::Index(object, index) => {
                if let Expr::Ident(root) = object.as_ref() {
                    if self.local(root).is_none()
                        && matches!(root.as_str(), "note" | "formula" | "this")
                    {
                        let key = self.eval(index);
                        if let Some(err) = error_of(&key) {
                            return err;
                        }
                        let key = self.text(&key);
                        return self.member(object, &key);
                    }
                }
                let target = self.eval(object);
                let key = self.eval(index);
                self.index(target, key)
            }
            Expr::Call(name, args) => self.call(name, args),
            Expr::Method(target, name, args) => self.method(target, name, args),
            Expr::Unary(op, operand) => {
                let value = self.eval(operand);
                if let Some(err) = error_of(&value) {
                    return err;
                }
                match op {
                    UnaryOp::Not => Value::Bool(!value.truthy()),
                    UnaryOp::Neg => match as_number(&value) {
                        Ok(n) => Value::Number(-n),
                        Err(message) => Value::error(message),
                    },
                }
            }
            Expr::Binary(BinaryOp::And, left, right) => {
                let ok = self.eval(left).truthy() && self.eval(right).truthy();
                Value::Bool(ok)
            }
            Expr::Binary(BinaryOp::Or, left, right) => {
                let ok = self.eval(left).truthy() || self.eval(right).truthy();
                Value::Bool(ok)
            }
            Expr::Binary(op, left, right) => {
                let l = self.eval(left);
                if let Some(err) = error_of(&l) {
                    return err;
                }
                let r = self.eval(right);
                if let Some(err) = error_of(&r) {
                    return err;
                }
                self.binary(*op, l, r)
            }
        }
    }

    fn pattern(&mut self, source: &str, flags: &str) -> Value {
        let key = (source.to_owned(), flags.to_owned());
        if let Some(cached) = self.shared.patterns.get(&key) {
            return cached
                .clone()
                .map_or_else(|| Value::error("Invalid regular expression"), Value::Regex);
        }
        let built = (source.len() <= MAX_PATTERN)
            .then(|| {
                regex::RegexBuilder::new(source)
                    .case_insensitive(flags.contains('i'))
                    .multi_line(flags.contains('m'))
                    .dot_matches_new_line(flags.contains('s'))
                    .size_limit(1 << 20)
                    .dfa_size_limit(1 << 20)
                    .nest_limit(64)
                    .build()
                    .ok()
            })
            .flatten()
            .map(|regex| {
                Arc::new(Pattern {
                    regex,
                    source: source.to_owned(),
                    flags: flags.to_owned(),
                })
            });
        if self.shared.patterns.len() < 1024 {
            self.shared.patterns.insert(key, built.clone());
        }
        built.map_or_else(|| Value::error("Invalid regular expression"), Value::Regex)
    }

    fn ident(&mut self, name: &str) -> Value {
        if let Some(value) = self.local(name) {
            return value;
        }
        match name {
            "note" => self.properties(self.file),
            "file" => self.file.map_or(Value::Null, Value::File),
            "this" => {
                let mut object = match self.properties(self.this) {
                    Value::Object(map) => (*map).clone(),
                    _ => BTreeMap::new(),
                };
                if let Some(this) = self.this {
                    object.insert("file".to_owned(), Value::File(this));
                }
                Value::Object(Arc::new(object))
            }
            "formula" => Value::Object(Arc::new(BTreeMap::new())),
            _ => self.property(self.file, name),
        }
    }

    fn member(&mut self, object: &Expr, name: &str) -> Value {
        if let Expr::Ident(root) = object {
            if self.local(root).is_none() {
                match root.as_str() {
                    "note" => return self.property(self.file, name),
                    "formula" => return self.formula(name),
                    "this" if name == "file" => return self.this.map_or(Value::Null, Value::File),
                    "this" => return self.property(self.this, name),
                    _ => {}
                }
            }
        }
        let target = self.eval(object);
        self.field(target, name)
    }

    fn index(&mut self, target: Value, key: Value) -> Value {
        if let Some(err) = error_of(&target).or_else(|| error_of(&key)) {
            return err;
        }
        match (&target, &key) {
            (Value::List(items), Value::Number(n)) => {
                if *n >= 0.0 && n.fract() == 0.0 {
                    items.get(*n as usize).cloned().unwrap_or(Value::Null)
                } else {
                    Value::Null
                }
            }
            (Value::Str(s), Value::Number(n)) => {
                if *n >= 0.0 && n.fract() == 0.0 {
                    s.chars()
                        .nth(*n as usize)
                        .map_or(Value::Null, |c| Value::Str(c.to_string()))
                } else {
                    Value::Null
                }
            }
            _ => {
                let key = self.text(&key);
                self.field(target, &key)
            }
        }
    }

    fn file_field(&self, index: usize, name: &str) -> Value {
        let Some(file) = self.vault.file(index) else {
            return Value::Null;
        };
        let links = |targets: &[String]| {
            Value::list(
                targets
                    .iter()
                    .map(|t| Value::Link(self.vault.link(t, None)))
                    .collect(),
            )
        };
        let date = |ms: Option<i64>| {
            ms.and_then(|ms| Date::new(ms, true))
                .map_or(Value::Null, Value::Date)
        };
        match name {
            "name" => Value::Str(file.name().to_owned()),
            "basename" => Value::Str(file.basename().to_owned()),
            "path" => Value::Str(file.path.clone()),
            "folder" => Value::Str(file.folder().to_owned()),
            "ext" => Value::Str(file.ext().to_owned()),
            "size" => Value::Number(file.size as f64),
            "ctime" => date(file.ctime),
            "mtime" => date(file.mtime),
            "properties" => Value::Object(Arc::new(file.properties.clone())),
            "tags" => Value::list(
                file.tags
                    .iter()
                    .map(|t| Value::Str(format!("#{t}")))
                    .collect(),
            ),
            "links" => links(&file.links),
            "embeds" => links(&file.embeds),
            "backlinks" => Value::list(
                self.vault
                    .backlinks(index)
                    .iter()
                    .map(|from| {
                        Value::Link(Link {
                            target: self.vault.path(*from).to_owned(),
                            display: None,
                            file: Some(*from),
                        })
                    })
                    .collect(),
            ),
            "file" => Value::File(index),
            _ => Value::error(format!("Cannot access property {name} on type file")),
        }
    }

    fn field(&self, target: Value, name: &str) -> Value {
        match &target {
            Value::Null => Value::Null,
            Value::Error(_) => target,
            Value::Object(map) => map.get(name).cloned().unwrap_or(Value::Null),
            Value::File(index) => self.file_field(*index, name),
            Value::Str(s) if name == "length" => Value::Number(s.chars().count() as f64),
            Value::List(items) if name == "length" => Value::Number(items.len() as f64),
            Value::Date(date) => {
                let f = date.fields();
                let n = match name {
                    "year" => f.year,
                    "month" => f.month,
                    "day" => f.day,
                    "hour" => f.hour,
                    "minute" => f.minute,
                    "second" => f.second,
                    "millisecond" => f.millisecond,
                    _ => {
                        return Value::error(format!("Cannot access property {name} on type date"))
                    }
                };
                Value::Number(n as f64)
            }
            Value::Duration(duration) => {
                let unit = match name {
                    "days" => crate::date::MS_PER_DAY,
                    "hours" => crate::date::MS_PER_HOUR,
                    "minutes" => crate::date::MS_PER_MINUTE,
                    "seconds" => crate::date::MS_PER_SECOND,
                    "milliseconds" => 1,
                    _ => {
                        return Value::error(format!(
                            "Cannot access property {name} on type duration"
                        ))
                    }
                };
                Value::Number(duration.total_ms() / unit as f64)
            }
            Value::Link(link) => match name {
                "path" => Value::Str(
                    link.file
                        .map_or(link.target.clone(), |f| self.vault.path(f).to_owned()),
                ),
                "display" => link.display.clone().map_or(Value::Null, Value::Str),
                _ => Value::error(format!("Cannot access property {name} on type link")),
            },
            other => Value::error(format!(
                "Cannot access property {name} on type {}",
                other.type_name()
            )),
        }
    }

    fn binary(&mut self, op: BinaryOp, l: Value, r: Value) -> Value {
        let number = |v: &Value| as_number(v);
        let numeric = |f: fn(f64, f64) -> f64| match (number(&l), number(&r)) {
            (Ok(a), Ok(b)) => Value::Number(f(a, b)),
            (Err(m), _) | (_, Err(m)) => Value::error(m),
        };
        match op {
            BinaryOp::Add => {
                let duration = match &r {
                    Value::Duration(d) => Some(*d),
                    Value::Str(s) => parse_duration(s),
                    _ => None,
                };
                match (&l, &r, duration) {
                    (Value::Date(date), _, Some(d)) => date
                        .plus(d)
                        .map_or_else(|| Value::error("Date out of range"), Value::Date),
                    (Value::Str(_), _, _) | (_, Value::Str(_), _) => {
                        bounded_text(self.text(&l) + &self.text(&r))
                    }
                    (Value::Duration(a), Value::Duration(b), _) => Value::Duration(Duration {
                        months: a.months.saturating_add(b.months),
                        ms: a.ms.saturating_add(b.ms),
                    }),
                    _ => numeric(|a, b| a + b),
                }
            }
            BinaryOp::Sub => {
                let duration = match &r {
                    Value::Duration(d) => Some(*d),
                    Value::Str(s) => parse_duration(s),
                    _ => None,
                };
                match (&l, &r, duration) {
                    (Value::Date(a), Value::Date(b), _) => Value::Duration(Duration {
                        months: 0,
                        ms: a.ms - b.ms,
                    }),
                    (Value::Date(date), _, Some(d)) => date
                        .plus(Duration {
                            months: -d.months,
                            ms: -d.ms,
                        })
                        .map_or_else(|| Value::error("Date out of range"), Value::Date),
                    _ => numeric(|a, b| a - b),
                }
            }
            BinaryOp::Mul => match (&l, &r) {
                (Value::Duration(d), _) => match number(&r) {
                    Ok(n)
                        if (d.months as f64 * n).abs() < 1e6 && (d.ms as f64 * n).abs() < 1e15 =>
                    {
                        Value::Duration(Duration {
                            months: (d.months as f64 * n).round() as i64,
                            ms: (d.ms as f64 * n).round() as i64,
                        })
                    }
                    Ok(_) => Value::error("Duration out of range"),
                    Err(m) => Value::error(m),
                },
                (_, Value::Duration(_)) => Value::error(format!(
                    "Invalid operator between {} and duration",
                    l.type_name()
                )),
                _ => numeric(|a, b| a * b),
            },
            BinaryOp::Div => numeric(|a, b| a / b),
            BinaryOp::Rem => numeric(|a, b| a % b),
            BinaryOp::Eq => Value::Bool(equals(&l, &r, self.vault)),
            BinaryOp::Ne => Value::Bool(!equals(&l, &r, self.vault)),
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                let order = match (&l, &r) {
                    (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
                    _ => match (number(&l), number(&r)) {
                        (Ok(a), Ok(b)) => a.partial_cmp(&b),
                        (Err(m), _) | (_, Err(m)) => return Value::error(m),
                    },
                };
                let Some(order) = order else {
                    return Value::Bool(false);
                };
                Value::Bool(match op {
                    BinaryOp::Lt => order.is_lt(),
                    BinaryOp::Le => order.is_le(),
                    BinaryOp::Gt => order.is_gt(),
                    _ => order.is_ge(),
                })
            }
            BinaryOp::And | BinaryOp::Or => unreachable!("handled lazily"),
        }
    }

    fn args(&mut self, args: &[Expr]) -> Result<Vec<Value>, Value> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            let value = self.eval(arg);
            if let Some(err) = error_of(&value) {
                return Err(err);
            }
            values.push(value);
        }
        Ok(values)
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> Value {
        if name == "if" {
            let Some(condition) = args.first() else {
                return Value::error("if() needs a condition");
            };
            let branch = if self.eval(condition).truthy() {
                args.get(1)
            } else {
                args.get(2)
            };
            return branch.map_or(Value::Null, |expr| self.eval(expr));
        }
        let values = match self.args(args) {
            Ok(values) => values,
            Err(err) => return err,
        };
        let first = values.first().cloned().unwrap_or(Value::Null);
        match name {
            "now" => Value::Date(self.now),
            "today" => Value::Date(self.now.day()),
            "date" => match &first {
                Value::Date(_) => first,
                other => Date::parse(&self.text(other))
                    .map_or_else(|| Value::error("Invalid date"), Value::Date),
            },
            "duration" => match &first {
                Value::Duration(_) => first,
                other => parse_duration(&self.text(other))
                    .map_or_else(|| Value::error("Invalid duration"), Value::Duration),
            },
            "number" => as_number(&first).map_or_else(Value::error, Value::Number),
            "max" | "min" => {
                let mut result = if name == "max" {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                };
                for value in &values {
                    match as_number(value) {
                        Ok(n) if n.is_nan() => result = f64::NAN,
                        Ok(n) => {
                            result = if name == "max" {
                                result.max(n)
                            } else {
                                result.min(n)
                            }
                        }
                        Err(m) => return Value::error(m),
                    }
                }
                Value::Number(result)
            }
            "link" => {
                let display = values.get(1).map(|d| self.text(d));
                match &first {
                    Value::File(index) => Value::Link(Link {
                        target: self.vault.path(*index).to_owned(),
                        display,
                        file: Some(*index),
                    }),
                    Value::Link(link) => Value::Link(Link {
                        display: display.or_else(|| link.display.clone()),
                        ..link.clone()
                    }),
                    other => Value::Link(self.vault.link(&self.text(other), display)),
                }
            }
            "file" => match &first {
                Value::File(_) => first,
                Value::Link(link) => link.file.map_or(Value::Null, Value::File),
                other => self
                    .vault
                    .resolve(&crate::vault::link_target(&self.text(other)).0)
                    .map_or(Value::Null, Value::File),
            },
            "list" => match first {
                Value::List(_) => first,
                other => Value::list(vec![other]),
            },
            "html" => Value::Html(self.text(&first)),
            "image" => match &first {
                Value::File(index) => Value::Image(self.vault.path(*index).to_owned()),
                Value::Link(link) => Value::Image(
                    link.file
                        .map_or(link.target.clone(), |f| self.vault.path(f).to_owned()),
                ),
                other => Value::Image(self.text(other)),
            },
            "icon" => Value::Icon(self.text(&first)),
            "escapeHTML" => Value::Str(escape_html(&self.text(&first))),
            _ => Value::error(format!("Cannot find function \"{name}\"")),
        }
    }

    fn method(&mut self, target: &Expr, name: &str, args: &[Expr]) -> Value {
        let receiver = self.eval(target);
        if let Some(err) = error_of(&receiver) {
            return err;
        }
        if let Value::List(items) = &receiver {
            match name {
                "filter" | "map" | "reduce" => return self.higher_order(items, name, args),
                _ => {}
            }
        }
        let values = match self.args(args) {
            Ok(values) => values,
            Err(err) => return err,
        };
        let arg = |i: usize| values.get(i).cloned().unwrap_or(Value::Null);
        match name {
            "isTruthy" => return Value::Bool(receiver.truthy()),
            "isType" => {
                return Value::Bool(
                    receiver
                        .type_name()
                        .eq_ignore_ascii_case(&self.text(&arg(0))),
                )
            }
            "toString" => return Value::Str(self.text(&receiver)),
            "isEmpty" => return Value::Bool(receiver.is_empty()),
            _ => {}
        }
        let unknown = || {
            Value::error(format!(
                "Cannot find function \"{name}\" on type {}",
                receiver.type_name()
            ))
        };
        match &receiver {
            Value::Str(s) => self.string_method(s, name, &values).unwrap_or_else(unknown),
            Value::Number(n) => {
                let n = *n;
                match name {
                    "abs" => Value::Number(n.abs()),
                    "ceil" => Value::Number(n.ceil()),
                    "floor" => Value::Number(n.floor()),
                    "round" => {
                        let digits = as_number(&arg(0)).unwrap_or(0.0).clamp(0.0, 15.0) as i32;
                        let scale = 10f64.powi(digits);
                        Value::Number((n * scale + 0.5).floor() / scale)
                    }
                    "toFixed" => {
                        let digits = as_number(&arg(0)).unwrap_or(0.0);
                        if !(0.0..=100.0).contains(&digits) {
                            return Value::error("toFixed() digits out of range");
                        }
                        if !n.is_finite() {
                            return Value::Str(crate::value::number_text(n));
                        }
                        Value::Str(format!("{n:.*}", digits as usize))
                    }
                    _ => unknown(),
                }
            }
            Value::Date(date) => match name {
                "date" => Value::Date(date.day()),
                "format" => {
                    let pattern = self.text(&arg(0));
                    if pattern.len() > 256 {
                        return Value::error("Format too long");
                    }
                    Value::Str(date.format_in(&pattern, self.shared.locale))
                }
                "time" => Value::Str(date.format("HH:mm:ss")),
                "relative" => Value::Str(date.relative(self.now)),
                _ => unknown(),
            },
            Value::List(items) => self
                .list_method(items, name, &values)
                .unwrap_or_else(unknown),
            Value::Object(map) => match name {
                "keys" => Value::list(map.keys().map(|k| Value::Str(k.clone())).collect()),
                "values" => Value::list(map.values().cloned().collect()),
                _ => unknown(),
            },
            Value::Regex(pattern) if name == "matches" => {
                Value::Bool(pattern.regex.is_match(&self.text(&arg(0))))
            }
            Value::File(index) => self
                .file_method(*index, name, &values)
                .unwrap_or_else(unknown),
            Value::Link(link) => match name {
                "asFile" => link.file.map_or(Value::Null, Value::File),
                "linksTo" => match link.file {
                    Some(index) => self
                        .file_method(index, "hasLink", &values)
                        .unwrap_or_else(unknown),
                    None => Value::error("Link does not point to a file"),
                },
                _ => unknown(),
            },
            _ => unknown(),
        }
    }

    fn string_method(&mut self, s: &str, name: &str, values: &[Value]) -> Option<Value> {
        let texts: Vec<String> = values.iter().map(|v| self.text(v)).collect();
        let first = texts.first().cloned().unwrap_or_default();
        let number = |i: usize| values.get(i).and_then(|v| as_number(v).ok());
        Some(match name {
            "contains" => Value::Bool(s.contains(first.as_str())),
            "containsAll" => Value::Bool(texts.iter().all(|t| s.contains(t.as_str()))),
            "containsAny" => Value::Bool(texts.iter().any(|t| s.contains(t.as_str()))),
            "startsWith" => Value::Bool(s.starts_with(first.as_str())),
            "endsWith" => Value::Bool(s.ends_with(first.as_str())),
            "lower" => Value::Str(s.to_lowercase()),
            "upper" => Value::Str(s.to_uppercase()),
            "title" => Value::Str(title_case(s)),
            "trim" => Value::Str(s.trim().to_owned()),
            "reverse" => Value::Str(s.chars().rev().collect()),
            "repeat" => {
                let count = number(0).unwrap_or(0.0);
                if count < 0.0 || !count.is_finite() {
                    return Some(Value::error("Invalid count value"));
                }
                let count = count as usize;
                if s.len().saturating_mul(count) > MAX_TEXT {
                    return Some(Value::error("Text too long"));
                }
                Value::Str(s.repeat(count))
            }
            "slice" => {
                let chars: Vec<char> = s.chars().collect();
                let (start, end) = slice_range(chars.len(), number(0), number(1));
                Value::Str(chars[start..end].iter().collect())
            }
            "replace" => {
                let replacement = texts.get(1).cloned().unwrap_or_default();
                match values.first() {
                    Some(Value::Regex(pattern)) => {
                        let replaced = if pattern.flags.contains('g') {
                            pattern.regex.replace_all(s, replacement.as_str())
                        } else {
                            pattern.regex.replace(s, replacement.as_str())
                        };
                        bounded_text(replaced.into_owned())
                    }
                    _ if first.is_empty() => Value::Str(s.to_owned()),
                    _ => bounded_text(s.replace(first.as_str(), &replacement)),
                }
            }
            "split" => {
                let limit = number(1).map_or(usize::MAX, |n| n.max(0.0) as usize);
                let parts: Vec<Value> = match values.first() {
                    Some(Value::Regex(pattern)) => pattern
                        .regex
                        .split(s)
                        .take(limit.min(MAX_LIST + 1))
                        .map(|p| Value::Str(p.to_owned()))
                        .collect(),
                    _ if first.is_empty() => s
                        .chars()
                        .take(limit.min(MAX_LIST + 1))
                        .map(|c| Value::Str(c.to_string()))
                        .collect(),
                    _ => s
                        .split(first.as_str())
                        .take(limit.min(MAX_LIST + 1))
                        .map(|p| Value::Str(p.to_owned()))
                        .collect(),
                };
                bounded_list(parts)
            }
            _ => return None,
        })
    }

    fn list_method(
        &mut self,
        items: &Arc<Vec<Value>>,
        name: &str,
        values: &[Value],
    ) -> Option<Value> {
        let contains = |needle: &Value| items.iter().any(|item| equals(item, needle, self.vault));
        let number = |i: usize| values.get(i).and_then(|v| as_number(v).ok());
        Some(match name {
            "contains" => Value::Bool(contains(values.first().unwrap_or(&Value::Null))),
            "containsAll" => Value::Bool(values.iter().all(contains)),
            "containsAny" => Value::Bool(values.iter().any(contains)),
            "flat" => {
                let mut flat = Vec::new();
                for item in items.iter() {
                    match item {
                        Value::List(inner) => flat.extend(inner.iter().cloned()),
                        other => flat.push(other.clone()),
                    }
                    if flat.len() > MAX_LIST {
                        return Some(Value::error("List too long"));
                    }
                }
                Value::list(flat)
            }
            "join" => {
                let separator = values
                    .first()
                    .map_or_else(|| ",".to_owned(), |v| self.text(v));
                let mut out = String::new();
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(&separator);
                    }
                    out.push_str(&self.text(item));
                    if out.len() > MAX_TEXT {
                        return Some(Value::error("Text too long"));
                    }
                }
                Value::Str(out)
            }
            "reverse" => Value::list(items.iter().rev().cloned().collect()),
            "slice" => {
                let (start, end) = slice_range(items.len(), number(0), number(1));
                Value::list(items[start..end].to_vec())
            }
            "sort" => {
                let mut sorted = items.to_vec();
                if sorted.iter().all(|v| matches!(v, Value::Number(_))) {
                    sorted.sort_by(|a, b| {
                        as_number(a)
                            .unwrap_or(0.0)
                            .total_cmp(&as_number(b).unwrap_or(0.0))
                    });
                } else {
                    let vault = self.vault;
                    sorted.sort_by(|a, b| natural(&text(a, vault), &text(b, vault)));
                }
                Value::list(sorted)
            }
            "unique" => {
                let mut seen = HashSet::new();
                let mut unique = Vec::new();
                for item in items.iter() {
                    let key = match item {
                        Value::Link(_) => format!("link:{}", self.text(item)),
                        other => format!(
                            "{}:{}",
                            other.type_name(),
                            crate::value::plain(other, self.vault)
                        ),
                    };
                    if seen.insert(key) {
                        unique.push(item.clone());
                    }
                }
                Value::list(unique)
            }
            "sum" | "mean" => {
                let mut total = 0.0;
                for item in items.iter() {
                    match as_number(item) {
                        Ok(n) => total += n,
                        Err(m) => return Some(Value::error(m)),
                    }
                }
                if name == "sum" {
                    Value::Number(total)
                } else if items.is_empty() {
                    Value::Null
                } else {
                    Value::Number(total / items.len() as f64)
                }
            }
            _ => return None,
        })
    }

    fn higher_order(&mut self, items: &Arc<Vec<Value>>, name: &str, args: &[Expr]) -> Value {
        let Some(body) = args.first() else {
            return Value::error(format!("{name}() needs an expression"));
        };
        let mut acc = match (name, args.get(1)) {
            ("reduce", Some(initial)) => {
                let value = self.eval(initial);
                if let Some(err) = error_of(&value) {
                    return err;
                }
                value
            }
            _ => Value::Null,
        };
        let mut out = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if self.shared.exhausted {
                return Value::error(TOO_COSTLY);
            }
            let depth = self.locals.len();
            self.locals.push(("value", item.clone()));
            self.locals.push(("index", Value::Number(index as f64)));
            if name == "reduce" {
                self.locals.push(("acc", acc.clone()));
            }
            let result = self.eval(body);
            self.locals.truncate(depth);
            match name {
                "filter" => {
                    if result.truthy() {
                        out.push(item.clone());
                    }
                }
                "map" => {
                    if let Some(err) = error_of(&result) {
                        return err;
                    }
                    out.push(result);
                }
                _ => {
                    if let Some(err) = error_of(&result) {
                        return err;
                    }
                    acc = result;
                }
            }
        }
        if name == "reduce" {
            acc
        } else {
            Value::list(out)
        }
    }

    fn target_file(&self, value: &Value) -> (Option<usize>, String) {
        match value {
            Value::File(index) => (Some(*index), self.vault.path(*index).to_owned()),
            Value::Link(link) => (link.file, link.target.clone()),
            other => {
                let (target, _) = crate::vault::link_target(&self.text(other));
                (self.vault.resolve(&target), target)
            }
        }
    }

    fn file_method(&mut self, index: usize, name: &str, values: &[Value]) -> Option<Value> {
        let file = self.vault.file(index)?;
        Some(match name {
            "asLink" => Value::Link(Link {
                target: file.path.clone(),
                display: values.first().map(|d| self.text(d)),
                file: Some(index),
            }),
            "hasLink" => {
                let (wanted, raw) = self.target_file(values.first().unwrap_or(&Value::Null));
                let raw = raw.trim_end_matches(".md").to_lowercase();
                Value::Bool(file.links.iter().chain(&file.embeds).any(|target| {
                    match wanted {
                        Some(wanted) => self.vault.resolve(target) == Some(wanted),
                        None => {
                            target
                                .split('#')
                                .next()
                                .unwrap_or("")
                                .trim_end_matches(".md")
                                .to_lowercase()
                                == raw
                        }
                    }
                }))
            }
            "hasProperty" => Value::Bool(
                file.properties
                    .contains_key(&self.text(values.first().unwrap_or(&Value::Null))),
            ),
            "hasTag" => Value::Bool(values.iter().any(|wanted| {
                let wanted = self.text(wanted);
                let wanted = wanted.trim_start_matches('#').to_lowercase();
                !wanted.is_empty()
                    && file.tags.iter().any(|tag| {
                        let tag = tag.to_lowercase();
                        tag == wanted || tag.starts_with(&format!("{wanted}/"))
                    })
            })),
            "inFolder" => {
                let wanted = self.text(values.first().unwrap_or(&Value::Null));
                let wanted = wanted.trim_matches('/');
                let folder = file.folder();
                Value::Bool(
                    wanted.is_empty()
                        || folder == wanted
                        || folder.starts_with(&format!("{wanted}/")),
                )
            }
            _ => return None,
        })
    }
}
