// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Lexer and parser of the expression language of base files.

use std::fmt;

/// Longest expression accepted, in bytes.
pub const MAX_EXPRESSION: usize = 4096;
/// Deepest nesting accepted while parsing.
pub const MAX_DEPTH: usize = 64;

/// Why an expression could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub offset: usize,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at {}", self.message, self.offset)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

/// A parsed expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Regex { pattern: String, flags: String },
    List(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Ident(String),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Method(Box<Expr>, String, Vec<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Str(String),
    Regex(String, String),
    Ident(String),
    Punct(&'static str),
    End,
}

const PUNCTS: [&str; 24] = [
    "==", "!=", "<=", ">=", "&&", "||", "+", "-", "*", "/", "%", "<", ">", "!", "(", ")", "[", "]",
    "{", "}", ",", ".", ":", "?",
];

fn error(message: &str, offset: usize) -> ParseError {
    ParseError {
        message: message.to_owned(),
        offset,
    }
}

fn lex(source: &str) -> Result<Vec<(Token, usize)>, ParseError> {
    let bytes = source.as_bytes();
    let mut tokens: Vec<(Token, usize)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let c = source[at..].chars().next().unwrap_or(' ');
        if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        }
        let start = at;
        // A slash starts a regular expression where an operand is expected.
        let operand_expected = match tokens.last() {
            None => true,
            Some((Token::Punct(p), _)) => !matches!(*p, ")" | "]" | "}"),
            _ => false,
        };
        if c == '/' && operand_expected {
            let mut pattern = String::new();
            let mut escaped = false;
            let mut class = false;
            at += 1;
            loop {
                let Some(ch) = source[at..].chars().next() else {
                    return Err(error("unterminated regular expression", start));
                };
                at += ch.len_utf8();
                if ch == '\n' {
                    return Err(error("unterminated regular expression", start));
                }
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '[' {
                    class = true;
                } else if ch == ']' {
                    class = false;
                } else if ch == '/' && !class {
                    break;
                }
                pattern.push(ch);
            }
            let flags_start = at;
            while at < bytes.len() && bytes[at].is_ascii_alphabetic() {
                at += 1;
            }
            let flags = &source[flags_start..at];
            if flags.chars().any(|f| !"gimsuy".contains(f)) {
                return Err(error("unknown regular expression flag", flags_start));
            }
            tokens.push((Token::Regex(pattern, flags.to_owned()), start));
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && bytes.get(at + 1).is_some_and(|b| b.is_ascii_digit()))
        {
            while at < bytes.len() && (bytes[at].is_ascii_digit() || bytes[at] == b'.') {
                // A dot followed by a letter is a method call on the number.
                if bytes[at] == b'.' && !bytes.get(at + 1).is_some_and(|b| b.is_ascii_digit()) {
                    break;
                }
                at += 1;
            }
            if at < bytes.len() && (bytes[at] == b'e' || bytes[at] == b'E') {
                let mut next = at + 1;
                if next < bytes.len() && (bytes[next] == b'+' || bytes[next] == b'-') {
                    next += 1;
                }
                if next < bytes.len() && bytes[next].is_ascii_digit() {
                    at = next;
                    while at < bytes.len() && bytes[at].is_ascii_digit() {
                        at += 1;
                    }
                }
            }
            let number = source[start..at]
                .parse::<f64>()
                .map_err(|_| error("invalid number", start))?;
            tokens.push((Token::Number(number), start));
            continue;
        }
        if c == '"' || c == '\'' {
            at += 1;
            let mut text = String::new();
            loop {
                let Some(ch) = source[at..].chars().next() else {
                    return Err(error("unterminated string", start));
                };
                at += ch.len_utf8();
                if ch == c {
                    break;
                }
                if ch == '\\' {
                    let Some(next) = source[at..].chars().next() else {
                        return Err(error("unterminated string", start));
                    };
                    at += next.len_utf8();
                    text.push(match next {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                } else {
                    text.push(ch);
                }
            }
            tokens.push((Token::Str(text), start));
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            while let Some(ch) = source[at..].chars().next() {
                if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                    at += ch.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push((Token::Ident(source[start..at].to_owned()), start));
            continue;
        }
        let Some(punct) = PUNCTS.iter().find(|p| source[at..].starts_with(**p)) else {
            return Err(error("unexpected character", start));
        };
        at += punct.len();
        tokens.push((Token::Punct(punct), start));
    }
    tokens.push((Token::End, source.len()));
    Ok(tokens)
}

struct Parser {
    tokens: Vec<(Token, usize)>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.at].0
    }

    fn offset(&self) -> usize {
        self.tokens[self.at].1
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.at].0.clone();
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
        token
    }

    fn eat(&mut self, punct: &str) -> bool {
        if matches!(self.peek(), Token::Punct(p) if *p == punct) {
            self.next();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, punct: &str) -> Result<(), ParseError> {
        if self.eat(punct) {
            Ok(())
        } else {
            Err(error(&format!("expected `{punct}`"), self.offset()))
        }
    }

    fn enter(&mut self) -> Result<(), ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(error("expression nested too deeply", self.offset()));
        }
        Ok(())
    }

    fn expression(&mut self) -> Result<Expr, ParseError> {
        self.enter()?;
        let result = self.conditional();
        self.depth -= 1;
        result
    }

    fn conditional(&mut self) -> Result<Expr, ParseError> {
        let condition = self.binary(0)?;
        if self.eat("?") {
            let then = self.expression()?;
            self.expect(":")?;
            let otherwise = self.expression()?;
            return Ok(Expr::Call("if".into(), vec![condition, then, otherwise]));
        }
        Ok(condition)
    }

    fn binary(&mut self, min: u8) -> Result<Expr, ParseError> {
        let mut left = self.unary()?;
        loop {
            let (op, precedence) = match self.peek() {
                Token::Punct("||") => (BinaryOp::Or, 1),
                Token::Punct("&&") => (BinaryOp::And, 2),
                Token::Punct("==") => (BinaryOp::Eq, 3),
                Token::Punct("!=") => (BinaryOp::Ne, 3),
                Token::Punct("<") => (BinaryOp::Lt, 4),
                Token::Punct("<=") => (BinaryOp::Le, 4),
                Token::Punct(">") => (BinaryOp::Gt, 4),
                Token::Punct(">=") => (BinaryOp::Ge, 4),
                Token::Punct("+") => (BinaryOp::Add, 5),
                Token::Punct("-") => (BinaryOp::Sub, 5),
                Token::Punct("*") => (BinaryOp::Mul, 6),
                Token::Punct("/") => (BinaryOp::Div, 6),
                Token::Punct("%") => (BinaryOp::Rem, 6),
                _ => return Ok(left),
            };
            if precedence <= min {
                return Ok(left);
            }
            self.next();
            self.enter()?;
            let right = self.binary(precedence);
            self.depth -= 1;
            left = Expr::Binary(op, Box::new(left), Box::new(right?));
        }
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        let op = if self.eat("!") {
            UnaryOp::Not
        } else if self.eat("-") {
            UnaryOp::Neg
        } else if self.eat("+") {
            return self.unary();
        } else {
            return self.postfix();
        };
        self.enter()?;
        let operand = self.unary();
        self.depth -= 1;
        Ok(Expr::Unary(op, Box::new(operand?)))
    }

    fn arguments(&mut self, close: &str) -> Result<Vec<Expr>, ParseError> {
        let mut items = Vec::new();
        if self.eat(close) {
            return Ok(items);
        }
        loop {
            items.push(self.expression()?);
            if self.eat(close) {
                return Ok(items);
            }
            self.expect(",")?;
            if self.eat(close) {
                return Ok(items);
            }
        }
    }

    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.primary()?;
        loop {
            if self.eat(".") {
                let offset = self.offset();
                let Token::Ident(name) = self.next() else {
                    return Err(error("expected a name after `.`", offset));
                };
                if self.eat("(") {
                    let args = self.arguments(")")?;
                    expr = Expr::Method(Box::new(expr), name, args);
                } else {
                    expr = Expr::Member(Box::new(expr), name);
                }
            } else if self.eat("[") {
                let index = self.expression()?;
                self.expect("]")?;
                expr = Expr::Index(Box::new(expr), Box::new(index));
            } else {
                return Ok(expr);
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let offset = self.offset();
        match self.next() {
            Token::Number(number) => Ok(Expr::Number(number)),
            Token::Str(text) => Ok(Expr::Str(text)),
            Token::Regex(pattern, flags) => Ok(Expr::Regex { pattern, flags }),
            Token::Ident(name) => match name.as_str() {
                "true" => Ok(Expr::Bool(true)),
                "false" => Ok(Expr::Bool(false)),
                "null" => Ok(Expr::Null),
                _ if self.eat("(") => Ok(Expr::Call(name, self.arguments(")")?)),
                _ => Ok(Expr::Ident(name)),
            },
            Token::Punct("(") => {
                let inner = self.expression()?;
                self.expect(")")?;
                Ok(inner)
            }
            Token::Punct("[") => {
                self.enter()?;
                let items = self.arguments("]");
                self.depth -= 1;
                Ok(Expr::List(items?))
            }
            Token::Punct("{") => {
                self.enter()?;
                let mut entries = Vec::new();
                if !self.eat("}") {
                    loop {
                        let offset = self.offset();
                        let key = match self.next() {
                            Token::Str(key) | Token::Ident(key) => key,
                            _ => return Err(error("expected an object key", offset)),
                        };
                        self.expect(":")?;
                        entries.push((key, self.expression()?));
                        if self.eat("}") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                self.depth -= 1;
                Ok(Expr::Object(entries))
            }
            Token::End => Err(error("unexpected end of expression", offset)),
            _ => Err(error("unexpected token", offset)),
        }
    }
}

/// Parse one expression.
pub fn parse(source: &str) -> Result<Expr, ParseError> {
    if source.len() > MAX_EXPRESSION {
        return Err(error("expression too long", MAX_EXPRESSION));
    }
    let mut parser = Parser {
        tokens: lex(source)?,
        at: 0,
        depth: 0,
    };
    let expr = parser.expression()?;
    if *parser.peek() != Token::End {
        return Err(error("unexpected text after expression", parser.offset()));
    }
    Ok(expr)
}
