//! What the server keeps about itself: settings, accounts, tokens, and how it was started.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use kopialens_state::accounts::{Accounts, digest, equal, hash_password};
use kopialens_state::approvals::Approvals;
use kopialens_state::audit::Audit;
use kopialens_state::backups::Backups;
use kopialens_state::document::Document;
use kopialens_state::reach::{Access, Reach};
use kopialens_state::settings::{Build, Settings};
use kopialens_state::tokens::Tokens;
use kopialens_state::vault::Vault;
use kopialens_state::{now, random, variable};
use serde_json::{Value, json};

/// Seconds after the start in which a new server can be set up without its code.
pub const SETUP_TIME: f64 = 1800.0;

/// What the server began with. Changes to these take a restart.
pub struct Started {
    pub at: f64,
    pub access: Access,
    pub bind: String,
    pub proxies: Vec<String>,
    /// The file with the certificate HTTPS is served with.
    pub certificate: Option<String>,
}

pub struct Own {
    pub data: PathBuf,
    /// The folder with everything KopiaLens keeps on this computer. The helper has only a part of it for itself.
    pub all_data: PathBuf,
    pub config: PathBuf,
    pub settings: Arc<Settings>,
    pub backups: Arc<Backups>,
    pub accounts: Accounts,
    pub tokens: Tokens,
    pub approvals: Approvals,
    pub reach: Reach,
    pub vault: Arc<Vault>,
    pub audit: Audit,
    /// Columns, widths, and sorting of every table.
    pub layouts: Document,
    /// What somebody chose for the lists of the drives.
    pub drives: Document,
    /// Files that somebody said are fine without a backup.
    pub aside: Document,
    pub recoveries: Plans,
    /// What the recovery key opens. Not among the copies of the configuration, or a key that was replaced would go on
    /// opening those.
    pub recovery: Document,
    pub started: Started,
    /// Asked for once a new server's time for setting it up is over. It stands in the log.
    setup_code: String,
    tag: OnceLock<String>,
    /// Held while `checkin.json` is changed.
    noting: Mutex<()>,
}

/// Plans for getting drives back, with how far each is. They name folders and files, so they are encrypted with
/// everything else that does.
pub struct Plans {
    file: PathBuf,
    vault: Arc<Vault>,
    changing: Mutex<()>,
}

impl Plans {
    pub fn read(&self) -> Value {
        self.vault.read_json(&self.file).filter(Value::is_object).unwrap_or_else(|| json!({}))
    }

    /// Nothing is written while the file can't be read, or what is in it would be lost.
    pub fn change<T>(&self, change: impl FnOnce(&mut Value) -> T) -> Result<T, String> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        if self.file.exists() && self.vault.read(&self.file).is_none() {
            return Err("The recovery plans can't be read right now.".into());
        }
        let mut value = self.read();
        let out = change(&mut value);
        if self.vault.write_json(&self.file, &value) { Ok(out) } else { Err("The recovery plan couldn't be saved.".into()) }
    }
}

/// Whether setting up is still to be done, and what it takes.
pub struct FirstRun {
    pub is_needed: bool,
    pub is_open: bool,
    pub closes_at: Option<f64>,
}

impl FirstRun {
    pub fn needs_code(&self) -> bool {
        self.is_needed && !self.is_open
    }

    pub fn shown(&self) -> Value {
        json!({"required": self.is_needed, "open": self.is_open, "closes_at": self.closes_at, "needs_code": self.needs_code()})
    }
}

impl Own {
    pub fn new(data: &Path) -> Self {
        Self::in_folders(data, variable("KOPIALENS_CONFIG_DIR").map_or_else(|| data.to_owned(), PathBuf::from), data)
    }

    /// For the helper, whose folder lies in the data folder of this computer's KopiaLens.
    pub fn of_helper(folder: &Path) -> Self {
        Self::in_folders(folder, folder.to_owned(), folder.parent().unwrap_or(folder))
    }

    fn in_folders(data: &Path, config: PathBuf, all_data: &Path) -> Self {
        let version = crate::version::VERSION;
        let backups = Arc::new(Backups::new(&config, version));
        let build = Build { testing: false, packaged: !cfg!(debug_assertions), prerelease: version.contains('-') };
        let settings = Arc::new(Settings::new(&config, backups.clone(), build));
        let vault = Arc::new(Vault::new(&config, settings.clone()));
        let reach = Reach::new(settings.clone());
        let started = Started { at: now(), access: reach.access(), bind: reach.bind(), proxies: reach.proxies(), certificate: None };
        let code = random::letters(b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789", 8);
        Own {
            accounts: Accounts::new(&config, backups.clone(), settings.clone()),
            tokens: Tokens::new(&config),
            approvals: Approvals::default(),
            audit: Audit::new(data, vault.clone()),
            layouts: Document::new(config.join("ui_state.json"), None, Value::is_object),
            drives: Document::new(config.join("drives.json"), Some(backups.clone()), Value::is_object),
            aside: Document::new(config.join("set-aside.json"), Some(backups.clone()), Value::is_object),
            recoveries: Plans { file: data.join("drive-recovery.json"), vault: vault.clone(), changing: Mutex::default() },
            recovery: Document::new(config.join("recovery-key.json"), None, Value::is_object),
            setup_code: format!("{}-{}", &code[..4], &code[4..]),
            tag: OnceLock::new(),
            noting: Mutex::default(),
            data: data.to_owned(),
            all_data: all_data.to_owned(),
            config,
            settings,
            backups,
            reach,
            vault,
            started,
        }
    }

    /// `server.json`: this server's process and port, by which the desktop app tells it from another program.
    pub fn record_server(&self, port: u16) {
        let text = serde_json::json!({"pid": std::process::id(), "port": port}).to_string();
        if let Err(e) = std::fs::create_dir_all(&self.data).and_then(|()| kopialens_state::files::save(&self.data.join("server.json"), text.as_bytes())) {
            tracing::warn!("server.json couldn't be written: {e}");
        }
    }

    /// Takes the first account from the environment, once, and tells the owner of a new server its setup code.
    pub fn begin(&self) {
        // Reading them first sets damaged files aside, so that none of them ends up in a copy
        let _ = (self.settings.all(), self.accounts.any());
        self.backups.at_start();
        if let Some(password) = variable("KOPIALENS_PASSWORD").filter(|_| !self.accounts.any()) {
            let name = variable("KOPIALENS_USERNAME").unwrap_or_else(|| "admin".into());
            match self.accounts.create(&name, hash_password(&password), false) {
                Ok(_) => tracing::info!("the account {name:?} was made from KOPIALENS_PASSWORD; one that exists is never overwritten"),
                Err(e) => tracing::error!("the first account couldn't be made: {e}"),
            }
        }
        if self.first_run().is_needed {
            tracing::info!(
                "Setup is open for {} minutes. After that, enter this setup code: {} (restarting KopiaLens also reopens setup).",
                (SETUP_TIME / 60.0) as u32,
                self.setup_code
            );
        }
    }

    pub fn first_run(&self) -> FirstRun {
        let is_needed = !self.reach.is_desktop && !self.accounts.decided();
        let closes = self.started.at + SETUP_TIME;
        FirstRun { is_needed, is_open: !is_needed || now() < closes, closes_at: is_needed.then_some(closes) }
    }

    /// Whether setting up may go on: it is open, or this is the code or the cookie one gets for it.
    pub fn may_set_up(&self, code: &str, cookie: Option<&str>) -> bool {
        !self.first_run().needs_code() || equal(&code.trim().to_uppercase(), &self.setup_code) || self.is_setup_cookie(cookie)
    }

    pub fn setup_cookie(&self) -> String {
        self.accounts.sign(&format!("setup:{}", self.setup_code))
    }

    pub fn is_setup_cookie(&self, cookie: Option<&str>) -> bool {
        cookie.is_some_and(|c| !c.is_empty() && equal(c, &self.setup_cookie()))
    }

    /// The names of one of KopiaLens's cookies, first the one to write. Browsers keep cookies per computer, not per port,
    /// so every copy names its own. Over plain HTTP the name differs as well: browsers don't let a page that came over
    /// HTTP replace a cookie from HTTPS, and with one name nobody could sign in after HTTPS was switched off.
    pub fn cookies(&self, kind: &str, is_secure: bool) -> [String; 2] {
        let tag = self.tag.get_or_init(|| {
            let id = self.install_id().unwrap_or_else(|| self.accounts.sign("cookie"));
            digest(&format!("cookie:{id}"))[..8].to_owned()
        });
        let (name, over_http) = (format!("kopialens_{kind}_{tag}"), format!("kopialens_{kind}_{tag}_http"));
        if is_secure { [name, over_http] } else { [over_http, name] }
    }

    /// A random name for this copy, made when it is first needed. `None` while its file is locked.
    pub fn install_id(&self) -> Option<String> {
        let _one = self.noting.lock().unwrap_or_else(PoisonError::into_inner);
        let file = self.data.join("checkin.json");
        let mut state = self.vault.read_json(&file);
        if state.is_none() && file.exists() {
            return None;
        }
        let state = state.get_or_insert_with(|| json!({}));
        let is_ours = |id: &str| id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if let Some(id) = state["install_id"].as_str().filter(|id| is_ours(id)) {
            return Some(id.to_owned());
        }
        let id = random::hex(16);
        state["install_id"] = json!(id);
        state["install_created_at"] = json!(now());
        self.vault.write_json(&file, state).then_some(id)
    }

    /// What is known from the last check-in for updates.
    pub fn checkin(&self) -> Value {
        self.vault.read_json(&self.data.join("checkin.json")).filter(Value::is_object).unwrap_or_else(|| json!({}))
    }

    pub fn remember_checkin(&self, changes: Vec<(&str, Value)>) {
        let _one = self.noting.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.checkin();
        for (name, value) in changes {
            state[name] = value;
        }
        if !self.vault.write_json(&self.data.join("checkin.json"), &state) {
            tracing::warn!("what the check-in found out couldn't be saved");
        }
    }
}
