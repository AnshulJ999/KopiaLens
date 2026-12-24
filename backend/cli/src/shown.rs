//! What is printed: JSON for scripts, or a table for people.

use std::io::{self, Write};

use serde_json::{Map, Value};

/// Where a list is found in an answer, the likeliest first.
const LISTS: [&str; 13] = ["rows", "results", "repos", "sources", "snapshots", "jobs", "approvals", "files", "items", "records", "entries", "children", "lines"];
const COLUMNS: usize = 8;
const WIDEST: usize = 48;

/// A reader that has seen enough, as in `klens jobs | head`, is no error.
pub fn say(text: &str) {
    let _ = writeln!(io::stdout().lock(), "{text}");
}

/// Progress and problems, apart from the answer.
pub fn note(text: &str) {
    let _ = writeln!(io::stderr().lock(), "{text}");
}

/// Only plain characters, so that no console or pipe can spoil a name.
pub fn json(value: &Value) -> String {
    let mut out = String::new();
    for c in serde_json::to_string_pretty(value).unwrap_or_default().chars() {
        if c == '\n' || (' '..='~').contains(&c) {
            out.push(c);
        } else {
            out.extend(c.encode_utf16(&mut [0; 2]).iter().map(|unit| format!("\\u{unit:04x}")));
        }
    }
    out
}

fn rows(answer: &Value) -> Option<Vec<&Map<String, Value>>> {
    let list = match answer {
        Value::Array(list) => list,
        Value::Object(fields) => {
            let named = LISTS.iter().find_map(|name| fields.get(*name)?.as_array());
            named.or_else(|| fields.values().filter_map(Value::as_array).find(|l| l.first().is_some_and(Value::is_object)))?
        }
        _ => return None,
    };
    let rows: Vec<_> = list.iter().filter_map(Value::as_object).collect();
    (!rows.is_empty() && list.first().is_some_and(Value::is_object)).then_some(rows)
}

fn cell(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(yes)) => if *yes { "True" } else { "False" }.into(),
        Some(other) => other.to_string(),
    }
}

fn table(rows: &[&Map<String, Value>]) -> String {
    let first = rows.first().copied().into_iter().flatten();
    let columns: Vec<&String> = first.filter(|(_, v)| !v.is_array() && !v.is_object()).map(|(name, _)| name).take(COLUMNS).collect();
    let mut lines: Vec<Vec<String>> = vec![columns.iter().map(|c| (*c).clone()).collect()];
    lines.extend(rows.iter().map(|row| columns.iter().map(|c| cell(row.get(*c))).collect()));
    let width = |i: usize| lines.iter().map(|l| l[i].chars().count()).max().unwrap_or(0).min(WIDEST);
    let widths: Vec<usize> = (0..columns.len()).map(width).collect();
    let line = |cells: &Vec<String>| cells.iter().zip(&widths).map(|(text, w)| format!("{text:<w$.w$}", w = *w)).collect::<Vec<_>>().join("  ");
    lines.iter().map(line).collect::<Vec<_>>().join("\n")
}

pub fn answer(value: &Value, as_table: bool) {
    match value {
        Value::String(text) => say(text),
        _ => match rows(value).filter(|_| as_table) {
            Some(rows) => say(&table(&rows)),
            None => say(&json(value)),
        },
    }
}
