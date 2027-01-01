//! Who can open KopiaLens, and from where: the access mode, the listening address, reverse proxies, and the
//! address it is served under. Most of it is read when the server starts.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use ipnet::IpNet;

use crate::accounts::{equal, sign};
use crate::settings::Settings;
use crate::{now, random, variable};

/// From the strictest on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    /// The desktop app's own window.
    Window,
    /// Any browser on this computer.
    Computer,
    /// This computer and the listed addresses.
    Addresses,
    Network,
}

impl Access {
    pub const ALL: [Access; 4] = [Access::Window, Access::Computer, Access::Addresses, Access::Network];

    pub fn name(self) -> &'static str {
        match self {
            Access::Window => "window",
            Access::Computer => "computer",
            Access::Addresses => "addresses",
            Access::Network => "network",
        }
    }

    pub fn named(name: &str) -> Option<Access> {
        Access::ALL.into_iter().find(|a| a.name() == name.trim().to_lowercase())
    }
}

pub const HTTPS_MODES: [&str; 3] = ["off", "auto", "files"];

/// Seconds a one-time code for the desktop app's window can be used.
const CODE_TIME: f64 = 120.0;

/// Seconds that window has to set a new password.
const RESET_TIME: f64 = 600.0;

/// Codes that can be used once, and only for a while.
#[derive(Default)]
struct Codes(Mutex<HashMap<String, f64>>);

impl Codes {
    fn add(&self, seconds: f64) -> String {
        let (code, now) = (random::url_text::<24>(), now());
        let mut codes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        codes.retain(|_, until| *until >= now);
        codes.insert(code.clone(), now + seconds);
        code
    }

    fn has(&self, code: &str) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(code).is_some_and(|until| *until >= now())
    }

    fn take(&self, code: &str) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(code).is_some_and(|until| until >= now())
    }
}

pub struct Reach {
    settings: Arc<Settings>,
    /// The desktop app started this server.
    pub is_desktop: bool,
    /// The secret the desktop app gave this server.
    shell: Option<String>,
    codes: Codes,
    resets: Codes,
    windows: Mutex<HashSet<String>>,
}

/// An address or network, also with bits set that the network leaves open.
fn network(text: &str) -> Option<IpNet> {
    let text = text.trim();
    text.parse::<IpNet>().ok().or_else(|| text.parse::<IpAddr>().ok().map(IpNet::from)).map(|n| n.trunc())
}

/// The entries that are addresses or networks, written in full, and those that aren't.
pub fn sort_addresses(entries: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut good, mut bad) = (vec![], vec![]);
    for entry in entries.iter().map(|e| e.trim()).filter(|e| !e.is_empty()) {
        match network(entry) {
            Some(net) => good.push(net.to_string()),
            None => bad.push(entry.to_owned()),
        }
    }
    (good, bad)
}

pub fn address(client: &str) -> Option<IpAddr> {
    client.split('%').next().unwrap_or_default().parse::<IpAddr>().ok().map(|a| a.to_canonical())
}

pub fn is_here(client: &str) -> bool {
    address(client).is_some_and(|a| a.is_loopback())
}

impl Reach {
    pub fn new(settings: Arc<Settings>) -> Self {
        let is_desktop = variable("KOPIALENS_PROFILE").is_some_and(|p| p.eq_ignore_ascii_case("desktop"));
        Reach { settings, is_desktop, shell: variable("KOPIALENS_SHELL_TOKEN"), codes: Codes::default(), resets: Codes::default(), windows: Mutex::default() }
    }

    pub fn profile(&self) -> &'static str {
        if self.is_desktop { "desktop" } else { "server" }
    }

    /// Whether snapshot scripts can be turned on here. On a server they give everybody who may change policies the run of
    /// it, so only whoever starts it can allow that.
    pub fn allows_scripts(&self) -> bool {
        self.is_desktop || variable("KOPIALENS_ALLOW_SCRIPTS").is_some_and(|v| ["1", "true", "yes", "on"].contains(&v.to_lowercase().as_str()))
    }

    fn chosen(&self, name: &str) -> Option<String> {
        self.settings.chosen(name).and_then(|v| v.as_str().map(|t| t.trim().to_owned())).filter(|t| !t.is_empty())
    }

    /// The mode the settings ask for: a variable, then what was chosen, then what fits the way it was installed.
    pub fn access(&self) -> Access {
        let named = [variable("KOPIALENS_ACCESS"), self.chosen("access")].into_iter().flatten().find_map(|m| Access::named(&m));
        match named {
            Some(Access::Window) if !self.is_desktop => Access::Computer,
            Some(mode) => mode,
            None if self.bind_override().is_some_and(|b| !["127.0.0.1", "localhost", "::1"].contains(&b.as_str())) => Access::Network,
            None if self.is_desktop => Access::Computer,
            None => Access::Network,
        }
    }

    /// A listening address set by hand, which goes before the access mode's own.
    pub fn bind_override(&self) -> Option<String> {
        variable("KOPIALENS_BIND_HOST").or_else(|| self.chosen("bind_host"))
    }

    pub fn bind(&self) -> String {
        let of_mode = if self.access() <= Access::Computer { "127.0.0.1" } else { "0.0.0.0" };
        self.bind_override().unwrap_or_else(|| of_mode.to_owned())
    }

    fn entries(&self, variable_name: &str, setting: &str) -> Vec<String> {
        variable(variable_name).map(|v| v.split(',').map(str::to_owned).collect()).unwrap_or_else(|| self.settings.list(setting))
    }

    /// The addresses that may come in while the mode asks for a list.
    pub fn addresses(&self) -> Vec<String> {
        sort_addresses(&self.entries("KOPIALENS_ACCESS_ADDRESSES", "access_addresses")).0
    }

    /// Proxies whose word about the real address and HTTPS is believed.
    pub fn proxies(&self) -> Vec<String> {
        sort_addresses(&self.entries("KOPIALENS_TRUSTED_PROXIES", "trusted_proxies")).0
    }

    pub fn hosts(&self) -> Vec<String> {
        self.entries("KOPIALENS_ALLOWED_HOSTS", "allowed_hosts").into_iter().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty()).collect()
    }

    pub fn https(&self) -> &'static str {
        let named = [variable("KOPIALENS_HTTPS"), self.chosen("https")].into_iter().flatten().find_map(|m| HTTPS_MODES.into_iter().find(|h| h.eq_ignore_ascii_case(&m)));
        match named {
            // The desktop app talks to its server over plain HTTP
            _ if self.is_desktop => "off",
            Some(mode) => mode,
            None => "auto",
        }
    }

    pub fn may_connect(&self, client: &str, mode: Access) -> bool {
        if mode != Access::Addresses {
            return true;
        }
        let Some(client) = address(client) else { return false };
        client.is_loopback() || self.addresses().iter().filter_map(|n| network(n)).any(|n| n.contains(&client))
    }

    /// Whether KopiaLens answers under the name a request used. A website can point a name of its own at a
    /// private address, but not an address, so any address is fine and a name has to be listed.
    pub fn answers_as(&self, host: &str) -> bool {
        let name = host_name(host);
        let bare = name.trim_start_matches('[').trim_end_matches(']');
        name.is_empty() || name == "localhost" || bare.parse::<IpAddr>().is_ok() || self.hosts().iter().any(|h| h.to_lowercase() == name)
    }

    /// Whether a call with this secret comes from the desktop app that started this server.
    pub fn is_shell(&self, secret: Option<&str>, client: &str) -> bool {
        matches!((&self.shell, secret), (Some(own), Some(given)) if is_here(client) && equal(own, given))
    }

    pub fn has_shell(&self) -> bool {
        self.shell.is_some()
    }

    /// A code the desktop app's window can use once.
    pub fn window_code(&self) -> String {
        self.codes.add(CODE_TIME)
    }

    /// A code with which the desktop app's window may set a new password, once.
    pub fn reset_code(&self) -> String {
        self.resets.add(RESET_TIME)
    }

    pub fn is_reset_code(&self, code: &str) -> bool {
        self.resets.has(code)
    }

    pub fn use_reset_code(&self, code: &str) -> bool {
        self.resets.take(code)
    }

    /// Turns a code into what the window keeps. Signed with the desktop app's secret, it holds until that app is
    /// started anew, also when only the server was.
    pub fn open_window(&self, code: &str) -> Option<String> {
        if !self.codes.take(code) {
            return None;
        }
        let window = random::url_text::<16>();
        if let Some(secret) = &self.shell {
            return Some(format!("{window}.{}", window_signature(secret, &window)));
        }
        self.windows.lock().unwrap_or_else(PoisonError::into_inner).insert(window.clone());
        Some(window)
    }

    pub fn is_window(&self, cookie: Option<&str>) -> bool {
        let Some(cookie) = cookie.filter(|c| !c.is_empty()) else { return false };
        match &self.shell {
            Some(secret) => cookie.rsplit_once('.').is_some_and(|(window, signature)| !window.is_empty() && equal(signature, &window_signature(secret, window))),
            None => self.windows.lock().unwrap_or_else(PoisonError::into_inner).contains(cookie),
        }
    }

    /// The path KopiaLens is served under behind a proxy, such as `/kopialens`, or nothing.
    pub fn base(&self) -> String {
        variable("KOPIALENS_BASE_PATH").or_else(|| self.chosen("base_path")).map(|p| clean_base(&p)).unwrap_or_default()
    }
}

fn window_signature(secret: &str, window: &str) -> String {
    sign(secret.as_bytes(), format!("window:{window}").as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// A `Host` header without its port, in small letters.
fn host_name(host: &str) -> String {
    let host = host.trim().to_lowercase();
    match host.find(']') {
        Some(end) if host.starts_with('[') => host[..=end].to_owned(),
        _ => host.rsplit_once(':').map_or(host.as_str(), |(name, _)| name).to_owned(),
    }
}

/// `/a/b` without a slash at its end. Anything but plain letters is dropped whole, because it goes into pages.
pub fn clean_base(path: &str) -> String {
    let path = path.trim().trim_end_matches('/');
    let plain = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b));
    if path.strip_prefix('/').is_some_and(|rest| rest.split('/').all(plain)) {
        return path.to_owned();
    }
    if !path.is_empty() {
        tracing::warn!("the base path {path:?} is ignored: use a plain path such as /kopialens");
    }
    String::new()
}

/// An address inside KopiaLens to go back to, or its start. Browsers read `//name` and `/\name` as another site.
pub fn own_path(path: &str) -> &str {
    let fine = path.starts_with('/') && !path.starts_with("//") && !path.contains('\\') && !path.chars().any(|c| u32::from(c) < 32);
    if fine { path } else { "/" }
}

#[cfg(test)]
mod tests {
    use super::Codes;

    #[test]
    fn a_code_works_once_and_only_in_time() {
        let codes = Codes::default();
        let (good, late) = (codes.add(60.0), codes.add(-1.0));
        assert!(codes.has(&good) && !codes.has(&late) && !codes.has(""));
        assert!(!codes.take(&late));
        assert!(codes.take(&good) && !codes.take(&good));
    }
}
