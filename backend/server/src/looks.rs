//! Themes picked in KopiaLens 1.x, brought into this version once.

use kopialens_state::settings::Settings;
use serde_json::{Map, Value, json};

/// Written at the first start, in a new data folder too: a theme picked after it stays.
const DONE: &str = "themes_moved";

/// The page's own paint of Kopia Blue with another main colour.
fn kopia_in(accent: &str) -> Value {
    json!({
        "theme": "kopia",
        "paint": {
            "header": "plain", "button": "full", "strip": "plain", "tab": "line", "cols": "full", "page": "white", "rows": "plain", "mark": "plain", "cards": "plain", "edge": "plain",
            "accent": accent, "colours": {}, "corners": 100, "contrast": "normal",
        },
    })
}

/// Daylight becomes Teal, since 1.x saved it also when somebody only went to the dark side and back. Two themes that are gone
/// become Kopia Blue in their own colour.
pub fn bring_over(settings: &Settings) {
    if settings.chosen(DONE).is_some() {
        return;
    }
    let mut new = Map::from_iter([(DONE.to_owned(), json!(true))]);
    let mut accent = None;
    for name in ["light_theme", "theme"] {
        let other = match settings.chosen(name).as_ref().and_then(Value::as_str) {
            Some("daylight") => "teal",
            Some("slate") => {
                accent = Some("#3757c9");
                "kopia"
            }
            Some("sky") => {
                accent = Some("#0ea5e9");
                "kopia"
            }
            _ => continue,
        };
        new.insert(name.into(), json!(other));
    }
    if let Some(accent) = accent {
        let mut changes = settings.get("theme_changes").as_array().cloned().unwrap_or_default();
        if !changes.iter().any(|c| c["theme"] == "kopia") {
            changes.push(kopia_in(accent));
        }
        new.insert("theme_changes".into(), json!(changes));
    }
    if let Err(e) = settings.set(new) {
        tracing::warn!("the themes couldn't be brought over: {e}");
    }
}
