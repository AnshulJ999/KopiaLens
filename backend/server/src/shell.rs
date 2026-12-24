//! What the desktop app and this server tell each other: starting at logon, and what the tray itself can change.

use std::sync::{Mutex, PoisonError};

use axum::http::StatusCode;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent};

/// Settings the tray can change, with their values. The first is the default.
const CHOICES: [(&str, &[&str]); 4] = [
    ("tray_click", &["window", "menu"]),
    ("tray_double_click", &["window", "none"]),
    ("notifications", &["warnings", "all", "off"]),
    ("tray_icon", &["k3g", "k6s", "k3a", "tile", "mono", "q3", "q1", "s3", "r4", "slice", "q"]),
];

/// Starting at logon is the desktop app's to do. It says how it stands, and a wish waits here until it asks.
#[derive(Default)]
pub struct Autostart(Mutex<(Option<bool>, Option<bool>)>);

impl Autostart {
    fn shown(&self) -> Value {
        let (is_on, wish) = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        json!({"available": is_on.is_some(), "on": is_on.unwrap_or(false), "pending": wish.is_some()})
    }
}

/// Whichever server answers the desktop app's own questions keeps this in mind.
fn is_ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

pub async fn autostart(app: Shared, _: Asked) -> Answer {
    is_ours(&app)?;
    sent(app.autostart.shown())
}

pub async fn set_autostart(app: Shared, asked: Asked) -> Answer {
    is_ours(&app)?;
    let mut b = asked.body()?;
    if b.value.get("on").is_none() {
        b.needed("on");
    }
    let on = b.yes("on");
    b.checked()?;
    if !app.own.reach.has_shell() {
        return Err(Refusal::Said(StatusCode::CONFLICT, "Only the desktop app starts at logon.".into()));
    }
    app.autostart.0.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(on);
    sent(app.autostart.shown())
}

/// The desktop app says how it stands, after it did what was wished.
pub async fn report_autostart(app: Shared, asked: Asked) -> Answer {
    is_ours(&app)?;
    let on = kopialens_state::settings::truth(&asked.body()?.value["on"]);
    *app.autostart.0.lock().unwrap_or_else(PoisonError::into_inner) = (Some(on), None);
    sent(json!({"ok": true}))
}

fn preferences(app: &App) -> Value {
    let settings = &app.own.settings;
    let mut out: Map<String, Value> = CHOICES
        .iter()
        .map(|(name, values)| {
            let chosen = settings.text(name);
            ((*name).to_owned(), json!(values.iter().find(|v| **v == chosen).unwrap_or(&values[0])))
        })
        .collect();
    out.insert("quit_indexing".into(), json!(if settings.text("quit_indexing") == "stop" { "stop" } else { "finish" }));
    out.insert("control_api".into(), json!(settings.is_on("control_api")));
    out.into()
}

pub async fn set_preferences(app: Shared, asked: Asked) -> Answer {
    let Value::Object(new) = asked.body()?.value else { return Err(Refusal::bad("Not a tray preference value: ")) };
    let is_known = |name: &str, value: &Value| CHOICES.iter().any(|(n, values)| *n == name && value.as_str().is_some_and(|v| values.contains(&v)));
    let wrong: Vec<&str> = new.iter().filter(|(name, value)| !is_known(name, value)).map(|(name, _)| name.as_str()).collect();
    if !wrong.is_empty() {
        return Err(Refusal::bad(format!("Not a tray preference value: {}", wrong.join(", "))));
    }
    app.own.settings.set_or_default(new)?;
    sent(preferences(&app))
}
