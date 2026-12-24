//! The server's own log: `logs/app/kopialens.log` for what matters, and a second file for everything while that is
//! switched on.

use std::fmt::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use kopialens_state::logs::LogFile;
use kopialens_state::variable;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

use crate::own::Own;

const LARGEST: u64 = 1_000_000;
const OLDER: usize = 15;
const LARGEST_DETAILED: u64 = 5_000_000;
const OLDER_DETAILED: usize = 5;

struct Files {
    usual: LogFile,
    detailed: LogFile,
}

static FILES: OnceLock<Files> = OnceLock::new();
/// What was said before it was known where to write.
static EARLY: Mutex<Vec<(Level, String)>> = Mutex::new(vec![]);
static IS_DETAILED: AtomicBool = AtomicBool::new(false);

struct ToFiles;

#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = if field.name() == "message" { write!(self.0, "{value:?}") } else { write!(self.0, " {}={value:?}", field.name()) };
    }
}

fn name(level: Level) -> &'static str {
    match level {
        Level::ERROR => "ERROR",
        Level::WARN => "WARNING",
        Level::INFO => "INFO",
        _ => "DEBUG",
    }
}

impl<S: Subscriber> Layer<S> for ToFiles {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = *event.metadata().level();
        // Only our own, and nothing below what somebody would read
        let Some(place) = event.metadata().target().strip_prefix("kopialens_").filter(|_| level <= Level::DEBUG) else { return };
        let mut message = Message::default();
        event.record(&mut message);
        let time = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
        let place = place.rsplit("::").next().unwrap_or(place);
        let line = format!("{},{:03} {:<5} kopialens.{place} | {}", time.strftime("%Y-%m-%d %H:%M:%S"), time.millisecond(), name(level), message.0);
        match FILES.get() {
            Some(files) => files.write(level, &line),
            None => EARLY.lock().unwrap_or_else(PoisonError::into_inner).push((level, line)),
        }
    }
}

impl Files {
    fn write(&self, level: Level, line: &str) {
        if level <= Level::INFO {
            self.usual.write(line);
        }
        if IS_DETAILED.load(Ordering::Relaxed) {
            self.detailed.write(line);
        }
    }
}

/// From now on, everything said goes to the screen as far as `KOPIALENS_LOG` asks, and is kept for the files.
pub fn begin() {
    let screen = fmt::layer().with_ansi(false).with_filter(EnvFilter::try_from_env("KOPIALENS_LOG").unwrap_or_else(|_| "info".into()));
    tracing_subscriber::registry().with(screen).with(ToFiles).init();
}

/// Starts writing the files. Not while another server writes them.
pub fn write_files(own: &Own) {
    crate::run::keep_kopia_logs_in(own.data.join("logs").join("kopia"));
    let folder = own.data.join("logs").join("app");
    let files = Files {
        usual: LogFile::new(folder.join("kopialens.log"), own.vault.clone(), LARGEST, OLDER),
        detailed: LogFile::new(folder.join("kopialens-debug.log"), own.vault.clone(), LARGEST_DETAILED, OLDER_DETAILED),
    };
    follow_settings(own);
    for (level, line) in EARLY.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
        files.write(level, &line);
    }
    let _ = FILES.set(files);
}

/// Forgets what was kept for files that aren't written here.
pub fn no_files() {
    *EARLY.lock().unwrap_or_else(PoisonError::into_inner) = vec![];
}

/// Whether the detailed log is wanted: the variable goes before the setting.
pub fn follow_settings(own: &Own) {
    let chosen = variable("KOPIALENS_DEBUG_LOG").map(|v| ["1", "true", "yes", "on"].contains(&v.to_lowercase().as_str()));
    IS_DETAILED.store(chosen.unwrap_or_else(|| own.settings.is_on("debug_log")), Ordering::Relaxed);
}
