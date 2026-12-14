// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Files of a vault as seen by base views: properties, tags and links of notes.

use crate::date::Date;
use crate::value::{Link, Paths, Value};
use serde_yaml_ng::Value as Yaml;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Largest note read for properties, tags and links, in bytes.
pub const MAX_NOTE: usize = 8 * 1024 * 1024;
/// Most links, embeds or tags kept per note.
pub const MAX_REFERENCES: usize = 10_000;

/// One file of the vault.
#[derive(Debug, Clone, Default)]
pub struct NoteFile {
    pub path: String,
    pub size: u64,
    /// Local creation and modification times, in milliseconds since 1970.
    pub ctime: Option<i64>,
    pub mtime: Option<i64>,
    pub properties: BTreeMap<String, Value>,
    /// Tags without `#`.
    pub tags: Vec<String>,
    /// Targets of outgoing links, as written.
    pub links: Vec<String>,
    pub embeds: Vec<String>,
}

impl NoteFile {
    /// A file known only by its path, such as an image or a base file.
    pub fn bare(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            ..Self::default()
        }
    }

    /// A Markdown note: front matter properties, tags and links of its source.
    /// The other names of the note, from its `aliases` (or `alias`) property: a list or
    /// a single text.
    pub fn aliases(&self) -> Vec<String> {
        let mut found = Vec::new();
        for key in ["aliases", "alias"] {
            let values: Vec<&Value> = match self.properties.get(key) {
                Some(Value::List(items)) => items.iter().collect(),
                Some(value) => vec![value],
                None => continue,
            };
            for value in values {
                if let Value::Str(text) = value {
                    let alias = text.trim();
                    if !alias.is_empty() && !found.iter().any(|known: &String| known == alias) {
                        found.push(alias.to_owned());
                    }
                }
            }
        }
        found
    }

    pub fn markdown(path: &str, source: &str) -> Self {
        let mut file = Self::bare(path);
        file.size = source.len() as u64;
        if source.len() > MAX_NOTE {
            return file;
        }
        let (front, body) = split_front_matter(source);
        if let Some(front) = front {
            file.properties = properties(front);
        }
        for key in ["tags", "tag"] {
            match file.properties.get(key) {
                Some(Value::List(items)) => {
                    for item in items.iter() {
                        if let Value::Str(tag) = item {
                            push_tag(&mut file.tags, tag);
                        }
                    }
                }
                Some(Value::Str(text)) => {
                    for tag in text.split([',', ' ']).filter(|t| !t.is_empty()) {
                        push_tag(&mut file.tags, tag);
                    }
                }
                _ => {}
            }
        }
        for value in file.properties.values() {
            property_links(value, &mut file.links);
        }
        scan_body(body, &mut file);
        file
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn basename(&self) -> &str {
        let name = self.name();
        match name.rfind('.') {
            Some(dot) if dot > 0 => &name[..dot],
            _ => name,
        }
    }

    pub fn folder(&self) -> &str {
        self.path.rfind('/').map_or("", |slash| &self.path[..slash])
    }

    pub fn ext(&self) -> &str {
        let name = self.name();
        match name.rfind('.') {
            Some(dot) if dot > 0 => &name[dot + 1..],
            _ => "",
        }
    }
}

fn push_tag(tags: &mut Vec<String>, tag: &str) {
    let tag = tag.trim().trim_start_matches('#');
    if !tag.is_empty() && tags.len() < MAX_REFERENCES && !tags.iter().any(|t| t == tag) {
        tags.push(tag.to_owned());
    }
}

fn split_front_matter(source: &str) -> (Option<&str>, &str) {
    let text = source.strip_prefix('\u{feff}').unwrap_or(source);
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (Some(&rest[..at]), &rest[at + line.len()..]);
        }
        at += line.len();
    }
    (None, text)
}

/// Properties of front matter; an invalid block gives none.
pub fn properties(yaml: &str) -> BTreeMap<String, Value> {
    let Ok(Yaml::Mapping(mapping)) = serde_yaml_ng::from_str::<Yaml>(yaml) else {
        return BTreeMap::new();
    };
    mapping
        .into_iter()
        .filter_map(|(key, value)| match key {
            Yaml::String(key) => Some((key, from_yaml(value, 0))),
            _ => None,
        })
        .collect()
}

/// A value of front matter; text in the form of a date becomes a date.
pub fn from_yaml(value: Yaml, depth: usize) -> Value {
    if depth > 16 {
        return Value::Null;
    }
    match value {
        Yaml::Null => Value::Null,
        Yaml::Bool(b) => Value::Bool(b),
        Yaml::Number(n) => n.as_f64().map_or(Value::Null, Value::Number),
        Yaml::String(text) => match Date::parse(&text) {
            Some(date) if text.len() >= 10 && text.as_bytes()[4] == b'-' => Value::Date(date),
            _ => Value::Str(text),
        },
        // `key: [[Note]]` without quotes is read as a list holding a list of one text:
        // it is the link that was written.
        Yaml::Sequence(items) => match wikilink(&items) {
            Some(target) => Value::Str(format!("[[{target}]]")),
            None => Value::list(
                items
                    .into_iter()
                    .map(|item| from_yaml(item, depth + 1))
                    .collect(),
            ),
        },
        Yaml::Mapping(entries) => Value::Object(Arc::new(
            entries
                .into_iter()
                .filter_map(|(key, value)| match key {
                    Yaml::String(key) => Some((key, from_yaml(value, depth + 1))),
                    _ => None,
                })
                .collect(),
        )),
        Yaml::Tagged(tagged) => from_yaml(tagged.value, depth + 1),
    }
}

/// The target of `[[target]]` read by YAML as a list holding a list of one text.
fn wikilink(items: &[Yaml]) -> Option<&str> {
    match items {
        [Yaml::Sequence(inner)] => match inner.as_slice() {
            [Yaml::String(target)] if !target.is_empty() => Some(target),
            _ => None,
        },
        _ => None,
    }
}

fn property_links(value: &Value, links: &mut Vec<String>) {
    match value {
        Value::Str(text) => {
            let mut rest = text.as_str();
            while let Some(start) = rest.find("[[") {
                let after = &rest[start + 2..];
                let Some(end) = after.find("]]") else { break };
                if links.len() < MAX_REFERENCES {
                    links.push(link_target(&after[..end]).0);
                }
                rest = &after[end + 2..];
            }
        }
        Value::List(items) => items.iter().for_each(|item| property_links(item, links)),
        _ => {}
    }
}

/// Target and alias of the inside of a wikilink, `Note#Heading|alias`.
pub fn link_target(inner: &str) -> (String, Option<String>) {
    let inner = inner.trim().trim_start_matches('!');
    let inner = inner.strip_prefix("[[").unwrap_or(inner);
    let inner = inner.strip_suffix("]]").unwrap_or(inner);
    match inner.split_once('|') {
        Some((target, alias)) => (target.trim().to_owned(), Some(alias.trim().to_owned())),
        None => (inner.trim().to_owned(), None),
    }
}

/// Tags, wikilinks, Markdown links to notes and embeds of a body, outside code.
fn scan_body(body: &str, file: &mut NoteFile) {
    let mut fence: Option<String> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(open) = &fence {
            if trimmed.starts_with(open.as_str()) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker: String = trimmed
                .chars()
                .take_while(|c| *c == '`' || *c == '~')
                .collect();
            fence = Some(marker);
            continue;
        }
        scan_line(line, file);
    }
}

fn scan_line(line: &str, file: &mut NoteFile) {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let rest = &line[at..];
        if c == '`' {
            let ticks = rest.chars().take_while(|c| *c == '`').count();
            let marker = &rest[..ticks];
            match rest[ticks..].find(marker) {
                Some(end) => {
                    let skip_to = at + ticks + end + ticks;
                    while i < chars.len() && chars[i].0 < skip_to {
                        i += 1;
                    }
                    continue;
                }
                None => return,
            }
        }
        if rest.starts_with("[[") || rest.starts_with("![[") {
            let embed = c == '!';
            let open = if embed { 3 } else { 2 };
            if let Some(end) = rest[open..].find("]]") {
                let (target, _) = link_target(&rest[open..open + end]);
                let list = if embed {
                    &mut file.embeds
                } else {
                    &mut file.links
                };
                if !target.is_empty() && list.len() < MAX_REFERENCES {
                    list.push(target);
                }
                let skip_to = at + open + end + 2;
                while i < chars.len() && chars[i].0 < skip_to {
                    i += 1;
                }
                continue;
            }
        }
        if c == ']' && rest.starts_with("](") {
            if let Some(end) = rest[2..].find(')') {
                let target = rest[2..2 + end].trim().split(' ').next().unwrap_or("");
                let target = target.trim_matches(['<', '>']);
                if !target.is_empty()
                    && !crate::value::is_external(target)
                    && !target.starts_with('#')
                    && file.links.len() < MAX_REFERENCES
                {
                    let decoded = target.replace("%20", " ");
                    let embed = line[..at]
                        .rfind("![")
                        .is_some_and(|open| !line[open..at].contains(']'));
                    if embed {
                        file.embeds.push(decoded);
                    } else {
                        file.links.push(decoded);
                    }
                }
            }
        }
        if c == '#' {
            let before = if i == 0 { ' ' } else { chars[i - 1].1 };
            if before.is_whitespace() || "([,".contains(before) {
                let tag: String = rest[1..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || "_-/".contains(*c))
                    .collect();
                if tag.chars().any(|c| !c.is_ascii_digit()) {
                    push_tag(&mut file.tags, &tag);
                }
            }
        }
        i += 1;
    }
}

/// The files of a vault, indexed for link resolution.
#[derive(Debug, Default)]
pub struct Vault {
    files: Vec<NoteFile>,
    by_path: HashMap<String, usize>,
    by_name: HashMap<String, Vec<usize>>,
    /// Files by the lowercase aliases of their `aliases` (or `alias`) property.
    by_alias: HashMap<String, Vec<usize>>,
    backlinks: std::cell::OnceCell<Vec<Vec<usize>>>,
}

impl Paths for Vault {
    fn path(&self, file: usize) -> &str {
        self.files.get(file).map_or("", |f| f.path.as_str())
    }
}

impl Vault {
    pub fn new(files: Vec<NoteFile>) -> Self {
        let mut vault = Self::default();
        for file in files {
            vault.add(file);
        }
        vault
    }

    /// Add a file, or return the index of the file with that path.
    pub fn add(&mut self, file: NoteFile) -> usize {
        let key = file.path.to_lowercase();
        if let Some(index) = self.by_path.get(&key) {
            return *index;
        }
        let index = self.files.len();
        self.by_name
            .entry(file.basename().to_lowercase())
            .or_default()
            .push(index);
        self.by_name
            .entry(file.name().to_lowercase())
            .or_default()
            .push(index);
        for alias in file.aliases() {
            self.by_alias
                .entry(alias.to_lowercase())
                .or_default()
                .push(index);
        }
        self.by_path.insert(key, index);
        self.files.push(file);
        self.backlinks = std::cell::OnceCell::new();
        index
    }

    pub fn files(&self) -> &[NoteFile] {
        &self.files
    }

    pub fn file(&self, index: usize) -> Option<&NoteFile> {
        self.files.get(index)
    }

    pub fn find(&self, path: &str) -> Option<usize> {
        self.by_path.get(&path.to_lowercase()).copied()
    }

    /// Aliases of the files, as written, with the file each names, in alphabetical order.
    pub fn aliases(&self) -> Vec<(String, usize)> {
        let mut all: Vec<(String, usize)> = self
            .files
            .iter()
            .enumerate()
            .flat_map(|(index, file)| file.aliases().into_iter().map(move |alias| (alias, index)))
            .collect();
        all.sort_by_key(|(alias, index)| (alias.to_lowercase(), *index));
        all
    }

    /// The file a link target points to: exact path, path with `.md`, then the
    /// shortest path among files of that name, then among files with that alias.
    pub fn resolve(&self, target: &str) -> Option<usize> {
        let target = target
            .split('#')
            .next()
            .unwrap_or(target)
            .trim()
            .trim_start_matches('/');
        if target.is_empty() || crate::value::is_external(target) {
            return None;
        }
        let lower = target.to_lowercase();
        if let Some(index) = self
            .by_path
            .get(&lower)
            .or_else(|| self.by_path.get(&format!("{lower}.md")))
        {
            return Some(*index);
        }
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        let shortest = |i: &usize| (self.files[*i].path.len(), self.files[*i].path.clone());
        let named = self.by_name.get(name).and_then(|candidates| {
            candidates
                .iter()
                .copied()
                .filter(|i| {
                    let path = self.files[*i].path.to_lowercase();
                    !lower.contains('/')
                        || path.ends_with(&format!("/{lower}.md"))
                        || path.ends_with(&format!("/{lower}"))
                        || path == lower
                })
                .min_by_key(shortest)
        });
        // An alias names a note, never a path.
        if named.is_some() || lower.contains('/') {
            return named;
        }
        self.by_alias
            .get(&lower)?
            .iter()
            .copied()
            .min_by_key(shortest)
    }

    /// A link value for a target.
    pub fn link(&self, target: &str, display: Option<String>) -> Link {
        let (target, alias) = link_target(target);
        Link {
            file: self.resolve(&target),
            display: display.or(alias),
            target,
        }
    }

    /// Files linking to a file.
    pub fn backlinks(&self, file: usize) -> &[usize] {
        let all = self.backlinks.get_or_init(|| {
            let mut all = vec![Vec::new(); self.files.len()];
            for (from, f) in self.files.iter().enumerate() {
                let mut seen = Vec::new();
                for target in f.links.iter().chain(&f.embeds) {
                    if let Some(to) = self.resolve(target) {
                        if to != from && !seen.contains(&to) {
                            seen.push(to);
                            all[to].push(from);
                        }
                    }
                }
            }
            all
        });
        all.get(file).map_or(&[], Vec::as_slice)
    }
}
