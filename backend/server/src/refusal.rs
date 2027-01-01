//! Every way a request can end without its answer, and what is sent then.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use kopialens_index::Error;
use serde_json::{Value, json};

use crate::licence::Feature;

#[derive(Debug)]
pub enum Refusal {
    /// The request can't be answered as it was asked: a status and a sentence for the person.
    Said(StatusCode, String),
    /// Missing or unreadable values, each described.
    Wrong(Vec<Value>),
    Index(Error),
    /// kopia couldn't list the snapshots, and no list was read before.
    NoListing(String),
    /// A Free install asked for something of Pro.
    NeedsPro(Feature),
    /// Nothing here answers this; the stand-in may.
    NotOurs,
}

impl Refusal {
    pub fn bad(text: impl Into<String>) -> Self {
        Refusal::Said(StatusCode::BAD_REQUEST, text.into())
    }

    pub fn missing(text: impl Into<String>) -> Self {
        Refusal::Said(StatusCode::NOT_FOUND, text.into())
    }

    /// What it says to a person.
    pub fn sentence(&self) -> String {
        match self {
            Refusal::Said(_, text) => text.clone(),
            Refusal::Wrong(all) => all.iter().filter_map(|w| w["msg"].as_str()).collect::<Vec<_>>().join("; "),
            Refusal::Index(e) => e.to_string(),
            Refusal::NoListing(text) => text.clone(),
            Refusal::NeedsPro(feature) => feature.sentence().into(),
            Refusal::NotOurs => "This isn't available here.".into(),
        }
    }

    /// Work that ended in a fault of KopiaLens's own. Its words are for the log.
    pub fn crashed(e: tokio::task::JoinError) -> Self {
        tracing::error!("{e}");
        Refusal::failed("Something went wrong inside KopiaLens. The log has the details.")
    }

    pub fn failed(text: impl Into<String>) -> Self {
        Refusal::Said(StatusCode::INTERNAL_SERVER_ERROR, text.into())
    }
}

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        match e {
            Error::NotHeld => Refusal::failed(e.to_string()),
            other => Refusal::Index(other),
        }
    }
}

impl From<kopialens_state::Error> for Refusal {
    fn from(e: kopialens_state::Error) -> Self {
        match e {
            kopialens_state::Error::Refused(text) => Refusal::bad(text),
            other => {
                tracing::error!("{other}");
                Refusal::failed(other.to_string())
            }
        }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Refusal::Said(status, text) => (status, json!({"detail": text})),
            Refusal::Wrong(all) => (StatusCode::UNPROCESSABLE_ENTITY, json!({"detail": all})),
            Refusal::Index(Error::NoIndex) => {
                (StatusCode::SERVICE_UNAVAILABLE, json!({"detail": "This repo has not been indexed yet. Run an index to populate it.", "offline": true, "reason": "not indexed"}))
            }
            Refusal::Index(Error::Locked) => {
                (StatusCode::LOCKED, json!({"locked": true, "detail": "the index is encrypted and locked - unlock it to read this repo", "unlock": "/api/encryption/status"}))
            }
            Refusal::Index(Error::Cancelled) => (StatusCode::from_u16(499).unwrap_or(StatusCode::REQUEST_TIMEOUT), json!({"detail": "Cancelled."})),
            Refusal::Index(e) => {
                tracing::error!("a question failed: {e}");
                (StatusCode::INTERNAL_SERVER_ERROR, json!({"detail": e.to_string()}))
            }
            Refusal::NoListing(text) => (StatusCode::SERVICE_UNAVAILABLE, json!({"detail": text, "offline": true, "reason": "listing failed"})),
            Refusal::NeedsPro(feature) => {
                // The page offers Pro when it sees this header
                let name = [("x-kopialens-pro", feature.name())];
                return (StatusCode::FORBIDDEN, name, Json(json!({"detail": feature.sentence()}))).into_response();
            }
            Refusal::NotOurs => (StatusCode::NOT_FOUND, json!({"detail": "Not Found"})),
        };
        (status, Json(body)).into_response()
    }
}
