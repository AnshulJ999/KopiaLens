//! What a request asked, read and checked. Wrong or missing values are refused all at once, each named by
//! where it stands, in the form the API has always used.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::http::request::Parts;
use serde_json::{Value, json};

use crate::gate::Caller;
use crate::refusal::Refusal;

/// A request, with its body read.
pub struct Asked {
    pub parts: Parts,
    pub body: Bytes,
    /// The parts of the address that a route leaves open, such as an id.
    pub open: HashMap<String, String>,
}

impl Asked {
    /// Who sent it, as the gate found out.
    pub fn caller(&self) -> Caller {
        self.parts.extensions.get::<Caller>().cloned().unwrap_or_default()
    }

    /// A part of the address that the route leaves open.
    pub fn part(&self, name: &str) -> String {
        self.open.get(name).cloned().unwrap_or_default()
    }

    pub fn query(&self) -> Query {
        let text = self.parts.uri.query().unwrap_or("");
        Query { values: form_urlencoded::parse(text.as_bytes()).into_owned().collect(), wrong: vec![] }
    }

    pub fn body(&self) -> Result<Body, Refusal> {
        if self.body.is_empty() {
            return Err(Refusal::Wrong(vec![missing(json!(["body"]), Value::Null)]));
        }
        match serde_json::from_slice(&self.body) {
            Ok(value) => Ok(Body { value, at: vec![json!("body")], wrong: vec![] }),
            Err(e) => Err(Refusal::Wrong(vec![
                json!({"type": "json_invalid", "loc": ["body", e.column().saturating_sub(1)], "msg": "JSON decode error", "input": {}, "ctx": {"error": e.to_string()}}),
            ])),
        }
    }
}

fn missing(at: Value, input: Value) -> Value {
    json!({"type": "missing", "loc": at, "msg": "Field required", "input": input})
}

/// The values behind the `?` of an address.
pub struct Query {
    values: HashMap<String, String>,
    wrong: Vec<Value>,
}

impl Query {
    pub fn needed(&mut self, name: &str) -> String {
        self.values.get(name).cloned().unwrap_or_else(|| {
            self.wrong.push(missing(json!(["query", name]), Value::Null));
            String::new()
        })
    }

    /// A text that is there and not empty.
    pub fn text(&self, name: &str) -> Option<String> {
        self.values.get(name).filter(|t| !t.is_empty()).cloned()
    }

    pub fn text_or(&self, name: &str, other: &str) -> String {
        self.values.get(name).cloned().unwrap_or_else(|| other.to_owned())
    }

    fn read<T>(&mut self, name: &str, other: T, kind: &str, message: &str, read: impl Fn(&str) -> Option<T>) -> T {
        let Some(text) = self.values.get(name) else { return other };
        read(text).unwrap_or_else(|| {
            self.wrong.push(json!({"type": kind, "loc": ["query", name], "msg": message, "input": text}));
            other
        })
    }

    pub fn whole(&mut self, name: &str, other: i64) -> i64 {
        self.read(name, other, "int_parsing", "Input should be a valid integer, unable to parse string as an integer", |t| {
            let t = t.trim();
            t.parse().ok().or_else(|| t.split_once('.').filter(|(_, rest)| rest.bytes().all(|b| b == b'0')).and_then(|(n, _)| n.parse().ok()))
        })
    }

    /// A whole number that can't be below zero.
    pub fn count(&mut self, name: &str, other: usize) -> usize {
        usize::try_from(self.whole(name, other as i64)).unwrap_or(0)
    }

    pub fn number(&mut self, name: &str, other: f64) -> f64 {
        self.read(name, other, "float_parsing", "Input should be a valid number, unable to parse string as a number", |t| t.trim().parse().ok())
    }

    pub fn yes(&mut self, name: &str) -> bool {
        self.read(name, false, "bool_parsing", "Input should be a valid boolean, unable to interpret input", |t| match t.to_ascii_lowercase().as_str() {
            "1" | "true" | "t" | "yes" | "y" | "on" => Some(true),
            "0" | "false" | "f" | "no" | "n" | "off" => Some(false),
            _ => None,
        })
    }

    pub fn checked(&mut self) -> Result<(), Refusal> {
        if self.wrong.is_empty() { Ok(()) } else { Err(Refusal::Wrong(std::mem::take(&mut self.wrong))) }
    }
}

/// A JSON object sent with a request.
pub struct Body {
    pub value: Value,
    /// Where it stands in the request.
    at: Vec<Value>,
    wrong: Vec<Value>,
}

impl Body {
    /// One that didn't come with a request.
    pub fn of(value: Value) -> Body {
        Body { value, at: vec![], wrong: vec![] }
    }

    fn place(&self, name: &str) -> Value {
        self.at.iter().cloned().chain([json!(name)]).collect()
    }

    /// Reads an object inside this one. One that isn't there counts as empty, or is missed when `needed`.
    pub fn part<T>(&mut self, name: &'static str, needed: bool, read: impl FnOnce(&mut Body) -> T) -> T {
        let value = match self.field(name) {
            Some(v) if v.is_object() => v.clone(),
            Some(_) => {
                self.refuse(name, "model_attributes_type", "Input should be a valid dictionary or object to extract fields from");
                json!({})
            }
            None => {
                if needed {
                    self.wrong.push(missing(self.place(name), self.value.clone()));
                }
                json!({})
            }
        };
        let mut inner = Body { value, at: self.at.iter().cloned().chain([json!(name)]).collect(), wrong: vec![] };
        let out = read(&mut inner);
        self.wrong.append(&mut inner.wrong);
        out
    }

    /// A list of objects.
    pub fn objects<T>(&mut self, name: &str, mut read: impl FnMut(&mut Body) -> T) -> Vec<T> {
        let list = match self.field(name) {
            Some(Value::Array(list)) => list.clone(),
            Some(_) => {
                self.refuse(name, "list_type", "Input should be a valid list");
                return vec![];
            }
            None => {
                self.wrong.push(missing(self.place(name), self.value.clone()));
                return vec![];
            }
        };
        let mut out = vec![];
        for (i, value) in list.into_iter().enumerate() {
            let mut inner = Body { value, at: self.at.iter().cloned().chain([json!(name), json!(i)]).collect(), wrong: vec![] };
            out.push(read(&mut inner));
            self.wrong.append(&mut inner.wrong);
        }
        out
    }

    /// An object whose fields aren't known beforehand.
    pub fn map(&mut self, name: &str) -> serde_json::Map<String, Value> {
        match self.field(name) {
            None => Default::default(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                self.refuse(name, "dict_type", "Input should be a valid dictionary");
                Default::default()
            }
        }
    }

    /// A list of texts that may be left out.
    pub fn texts_or_none(&mut self, name: &str) -> Vec<String> {
        if self.field(name).is_none() { vec![] } else { self.texts(name) }
    }

    fn field(&self, name: &str) -> Option<&Value> {
        self.value.get(name)
    }

    fn refuse(&mut self, name: &str, kind: &str, message: &str) {
        let input = self.field(name).cloned().unwrap_or(Value::Null);
        self.wrong.push(json!({"type": kind, "loc": self.place(name), "msg": message, "input": input}));
    }

    fn text_field(&mut self, name: &str) -> Option<String> {
        match self.field(name) {
            None => None,
            Some(Value::String(t)) => Some(t.clone()),
            Some(_) => {
                self.refuse(name, "string_type", "Input should be a valid string");
                None
            }
        }
    }

    pub fn needed(&mut self, name: &str) -> String {
        if self.field(name).is_none() {
            self.wrong.push(missing(self.place(name), self.value.clone()));
        }
        self.text_field(name).unwrap_or_default()
    }

    /// A text that is there and not empty; `null` counts as not there.
    pub fn text(&mut self, name: &str) -> Option<String> {
        if self.field(name).is_some_and(Value::is_null) {
            return None;
        }
        self.text_field(name).filter(|t| !t.is_empty())
    }

    pub fn yes(&mut self, name: &str) -> bool {
        match self.field(name) {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                self.refuse(name, "bool_type", "Input should be a valid boolean");
                false
            }
        }
    }

    /// A whole number that is there.
    pub fn whole(&mut self, name: &str) -> i64 {
        self.field(name).and_then(Value::as_i64).unwrap_or_else(|| {
            self.refuse(name, "int_type", "Input should be a valid integer");
            0
        })
    }

    pub fn count(&mut self, name: &str, other: usize) -> usize {
        match self.field(name).map(|v| v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))) {
            None => other,
            Some(Some(n)) => usize::try_from(n).unwrap_or(0),
            Some(None) => {
                self.refuse(name, "int_type", "Input should be a valid integer");
                other
            }
        }
    }

    pub fn texts(&mut self, name: &str) -> Vec<String> {
        match self.field(name).map(Value::as_array) {
            None => {
                self.wrong.push(missing(self.place(name), self.value.clone()));
                vec![]
            }
            Some(None) => {
                self.refuse(name, "list_type", "Input should be a valid list");
                vec![]
            }
            Some(Some(list)) => list.iter().filter_map(|t| t.as_str().map(str::to_owned)).collect(),
        }
    }

    /// Files named by source and path.
    pub fn files(&mut self, name: &str) -> Vec<(String, String)> {
        match self.field(name).map(Value::as_array) {
            None => {
                self.wrong.push(missing(self.place(name), self.value.clone()));
                vec![]
            }
            Some(None) => {
                self.refuse(name, "list_type", "Input should be a valid list");
                vec![]
            }
            Some(Some(list)) => {
                let part = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_owned();
                list.iter().map(|v| (part(v, "source"), part(v, "full_path"))).collect()
            }
        }
    }

    pub fn checked(&mut self) -> Result<(), Refusal> {
        if self.wrong.is_empty() { Ok(()) } else { Err(Refusal::Wrong(std::mem::take(&mut self.wrong))) }
    }
}
