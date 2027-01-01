// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Base views of notes: the `.base` YAML format (filters, formulas, properties,
//! summaries and views) and its expression language, evaluated over the files of a
//! vault without any input or output.
//!
//! Expressions follow the documented behaviour of the base format; regular expressions
//! use the syntax of the `regex` crate, without look-around or back-references. Every evaluation runs
//! within a step budget and size limits, as bases arrive with synced, untrusted notes.
#![forbid(unsafe_code)]

pub mod adjust;
pub mod base;
pub mod date;
pub mod eval;
pub mod expr;
pub mod query;
pub mod summary;
pub mod value;
pub mod vault;

pub use base::{parse_base, Base, BaseError};
pub use date::{Date, Locale};
pub use expr::{parse, Expr, ParseError};
pub use query::{run, Cell, Query, ViewResult};
pub use value::Value;
pub use vault::{NoteFile, Vault};

/// Evaluate one expression for a file of a vault, without formulas.
pub fn evaluate(source: &str, vault: &Vault, file: Option<usize>, now: Date) -> Value {
    let expr = match parse(source) {
        Ok(expr) => expr,
        Err(error) => return Value::error(error.to_string()),
    };
    let formulas = eval::Formulas::new();
    let mut shared = eval::Shared::new(query::DEFAULT_STEPS);
    eval::Evaluator::new(vault, &formulas, now, None, file, &mut shared).eval(&expr)
}
