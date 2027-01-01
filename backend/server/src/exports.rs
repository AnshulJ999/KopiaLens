//! Files KopiaLens hands to a person: their names, and lists as CSV.

use std::io::{Cursor, Read, Write};
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes, HttpBody};
use http_body::Frame;
use jiff::civil::DateTime;
use tokio::sync::mpsc;
use zip::ZipWriter;
use zip::result::ZipResult;
use zip::write::SimpleFileOptions;

use crate::App;

const LONGEST_NAME: usize = 100;
const LONGEST_SUBJECT: usize = 24;

/// A text as a safe part of a name: small letters, digits, dots, and single dashes. With a `limit` it is cut
/// at a dash near it.
fn safe(text: &str, limit: Option<usize>) -> String {
    let is_kept = |c: &char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-');
    let joint = |c: char| matches!(c, '-' | '.' | '_');
    let plain: String = text.to_lowercase().chars().map(|c| if is_kept(&c) { c } else { '-' }).collect();
    let mut out = String::new();
    // A run of joints becomes one dash when there is a dash in it
    for run in plain.chars().collect::<Vec<_>>().chunk_by(|a, b| joint(*a) == joint(*b)) {
        if run.contains(&'-') && joint(run[0]) { out.push('-') } else { out.extend(run) }
    }
    let out = out.trim_matches(joint);
    let Some(limit) = limit.filter(|l| out.len() > *l) else { return out.to_owned() };
    let cut = out[..=limit].rfind('-').filter(|at| *at >= limit / 2).unwrap_or(limit);
    out[..cut].trim_matches(joint).to_owned()
}

/// The last part of a path or label. `...-and-3-more` stays whole.
fn subject(about: &str) -> String {
    let tail = about.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default();
    let more = tail.rfind("-and-").filter(|at| tail[at + 5..].strip_suffix("-more").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())));
    let head = safe(&tail[..more.unwrap_or(tail.len())], Some(LONGEST_SUBJECT));
    match more {
        Some(at) if !head.is_empty() => head + &tail[at..],
        _ => head,
    }
}

/// The day and time that go into names.
pub fn today(app: &App) -> DateTime {
    crate::policies::local_time(app, None).unwrap_or_default()
}

/// Files as one ZIP file.
pub fn packed<'a>(files: impl Iterator<Item = (&'a str, &'a [u8])>) -> ZipResult<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    for (name, content) in files {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(content)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// `kopialens-<what>-<about>-<repository>-<day and time>.<ending>`
pub fn name(what: &str, about: &str, repo: &str, ending: &str, now: DateTime) -> String {
    let stamp = format!("{:04}-{:02}-{:02}-{:02}{:02}", now.year(), now.month(), now.day(), now.hour(), now.minute());
    let parts = ["kopialens".to_owned(), safe(what, None), subject(about), safe(repo, Some(16))];
    let mut stem = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    stem.truncate(LONGEST_NAME - stamp.len() - ending.len() - 2);
    format!("{}-{stamp}.{ending}", stem.trim_end_matches(['-', '.', '_']))
}

/// A name the page made for its own list, cleaned again. `None`: it isn't one.
pub fn name_from_page(name: &str, ending: &str) -> Option<String> {
    let mut name = safe(name, None);
    let is_ours = name.starts_with("kopialens-") && name.ends_with(&format!(".{ending}"));
    name.truncate(120);
    is_ours.then_some(name)
}

/// One line of a CSV file. A field with a comma, a quote, or a line break in it stands in quotes.
pub fn csv_line<'a>(out: &mut String, fields: impl IntoIterator<Item = &'a str>) {
    for (i, field) in fields.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if field.contains([',', '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&field.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out.push_str("\r\n");
}

/// An answer that is sent while it is being written.
struct Written(mpsc::Receiver<Bytes>);

impl HttpBody for Written {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        self.0.poll_recv(cx).map(|b| b.map(|b| Ok(Frame::data(b))))
    }
}

/// Where a thread puts the parts of an answer. It waits while the reader is behind.
pub struct Pen(mpsc::Sender<Bytes>);

impl Pen {
    /// `false`: nobody reads any more.
    pub fn write(&self, text: String) -> bool {
        self.0.blocking_send(text.into()).is_ok()
    }

    /// Everything there is to read, until nobody wants any more.
    pub fn copy(&self, mut from: impl Read) {
        let mut block = vec![0; 1 << 20];
        while let Ok(n) = from.read(&mut block)
            && n > 0
            && self.0.blocking_send(Bytes::copy_from_slice(&block[..n])).is_ok()
        {}
    }
}

pub fn written() -> (Pen, Body) {
    let (pen, reader) = mpsc::channel(4);
    (Pen(pen), Body::new(Written(reader)))
}
