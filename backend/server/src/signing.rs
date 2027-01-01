//! Signing in and out, the account, and a forgotten password.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use kopialens_state::accounts::{Account, Accounts, SESSION_CHOICES, SHORTEST_PASSWORD, hash_password, name_problem, password_fits};
use kopialens_state::audit::Entry;
use kopialens_state::reach::own_path;
use kopialens_state::recovery::{RecoveryKey, Typed};
use kopialens_state::vault::KeyError;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::gate::{Caller, own_cookies, setup_cookie};
use crate::pages::{self, too_short};
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent};

/// Slow work, such as hashing a password, kept away from the threads that serve requests.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(work).await.map_err(Refusal::crashed)
}

/// A cookie for this browser. `days`: how long it is kept; without, until the browser is closed.
fn kept(name: &str, value: &str, seconds: Option<i64>, strict: bool, caller: &Caller) -> Option<HeaderValue> {
    let mut out = format!("{name}={value}; HttpOnly; Path=/; SameSite={}", if strict { "strict" } else { "lax" });
    if let Some(seconds) = seconds {
        out += &format!("; Max-Age={seconds}");
    }
    // Over plain HTTP, a cookie marked as secure would never come back
    if caller.is_secure {
        out += "; Secure";
    }
    HeaderValue::from_str(&out).ok()
}

fn with_cookie(mut response: Response, cookie: Option<HeaderValue>) -> Response {
    if let Some(cookie) = cookie {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

fn signed_in(app: &App, response: Response, account: &Account, stay: bool, caller: &Caller) -> Response {
    let accounts = &app.own.accounts;
    let seconds = stay.then(|| accounts.session_days() * 86400);
    with_cookie(response, kept(&app.own.cookies("session", caller.is_secure)[0], &accounts.session(account, stay), seconds, false, caller))
}

fn signed_out(app: &App, response: Response, caller: &Caller) -> Response {
    app.own.cookies("session", caller.is_secure).iter().fold(response, |r, name| with_cookie(r, kept(name, "", Some(0), false, caller)))
}

/// Writes a change of the account into the audit log. Never a password.
fn note(app: &App, actor: &str, action: &str, summary: Value) {
    app.own.audit.write(actor, Entry { event: "executed", action, summary, ..Entry::default() });
}

/// Unlocks the encryption when the account's password is the same.
fn unlock(app: &Shared, account: &Account, password: &str) {
    let vault = &app.own.vault;
    if !account.unlocks_encryption || !vault.is_set_up() || vault.is_open() {
        return;
    }
    match vault.unlock(password) {
        Ok(()) => crate::encrypting::look_again(app),
        Err(e) => tracing::warn!("the sign-in password didn't unlock the index: {e}"),
    }
}

fn form(asked: &Asked) -> impl Fn(&str) -> String {
    let values: Vec<(String, String)> = form_urlencoded::parse(&asked.body).into_owned().collect();
    move |name: &str| values.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default()
}

pub async fn sign_in_page(app: Shared, asked: Asked) -> Answer {
    let back = asked.query().text_or("next", "/");
    Ok(pages::sign_in(&app, &asked.caller().base, "", "", &back).into_response())
}

pub async fn sign_in(app: Shared, asked: Asked) -> Answer {
    let (caller, value) = (asked.caller(), form(&asked));
    let (name, password, back) = (value("username").trim().to_owned(), value("password"), own_path(&value("next")).to_owned());
    let stay = !value("remember").is_empty();
    let again = |status: StatusCode, error: &str| (status, pages::sign_in(&app, &caller.base, error, &name, &back)).into_response();
    let wait = app.own.accounts.wait(&caller.address) as i64;
    if wait > 0 {
        let mut response = again(StatusCode::TOO_MANY_REQUESTS, &format!("Too many attempts. Try again in {wait} s."));
        response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(wait + 1));
        return Ok(response);
    }
    let (own, given) = (app.clone(), (name.clone(), password.clone()));
    let Some(account) = apart(move || own.own.accounts.sign_in(&given.0, &given.1).inspect(|a| unlock(&own, a, &given.1))).await? else {
        app.own.accounts.failed(&caller.address);
        tracing::warn!("a failed attempt to sign in from {}", caller.address);
        return Ok(again(StatusCode::UNAUTHORIZED, "Wrong username or password."));
    };
    app.own.accounts.succeeded(&caller.address);
    tracing::info!("{} signed in from {}", account.username, caller.address);
    let response = Redirect::to(&format!("{}{back}", caller.base)).into_response();
    Ok(signed_in(&app, response, &account, stay, &caller))
}

pub async fn sign_out(app: Shared, asked: Asked) -> Answer {
    Ok(signed_out(&app, sent(json!({"ok": true}))?, &asked.caller()))
}

/// Whether the desktop app's own window asks, with a code the app got for it. Neither is enough alone.
fn may_reset(app: &App, asked: &Asked, code: &str) -> bool {
    let is_window = || own_cookies(&asked.parts.headers, app, "window", asked.caller().is_secure).into_iter().any(|c| app.own.reach.is_window(Some(c)));
    app.own.reach.is_reset_code(code) && is_window()
}

pub async fn recover_page(app: Shared, asked: Asked) -> Answer {
    let query = asked.query();
    let code = query.text("code").filter(|code| may_reset(&app, &asked, code)).unwrap_or_default();
    Ok(pages::recover(&app, &asked.caller(), "", &code, query.text("without-key").is_some()).into_response())
}

/// A code with which the desktop app's window may set a new password. Only the app itself gets one, never somebody who is
/// signed in, or anybody while nobody has to sign in.
pub async fn reset_code(app: Shared, asked: Asked) -> Answer {
    let secret = asked.parts.headers.get("x-kopialens-shell").and_then(|v| v.to_str().ok());
    if !app.own.reach.is_shell(secret, &asked.caller().address) {
        return Err(Refusal::Said(StatusCode::FORBIDDEN, "Only the KopiaLens app can ask for this.".into()));
    }
    sent(json!({"code": app.own.reach.reset_code()}))
}

/// Sets a new password in the desktop app's window, for somebody who has no recovery key.
pub async fn reset(app: Shared, asked: Asked) -> Answer {
    let (caller, value) = (asked.caller(), form(&asked));
    let (code, new) = (value("code"), value("new"));
    let over = || Ok((StatusCode::FORBIDDEN, pages::reset_is_over(&caller)).into_response());
    let Some(account) = app.own.accounts.primary().filter(|_| may_reset(&app, &asked, &code)) else { return over() };
    let again = |error: &str| Ok((StatusCode::BAD_REQUEST, pages::recover(&app, &caller, error, &code, true)).into_response());
    if new.chars().count() < SHORTEST_PASSWORD {
        return again(&too_short());
    }
    if new != value("confirm") {
        return again("The new passwords don't match.");
    }
    if !app.own.reach.use_reset_code(&code) {
        return over();
    }
    let own = app.clone();
    let account = apart(move || crate::reset::set_anew(&own.own, &account, &new)).await??;
    app.own.accounts.succeeded(&caller.address);
    tracing::warn!("the password was reset in the desktop app's window");
    note(&app, &account.username, "password-reset", json!({"by": "window"}));
    crate::engine::alert(&app, None, "warn", "Your KopiaLens password was reset", "Somebody set a new KopiaLens password in the app's window on this computer.");
    Ok(signed_in(&app, Redirect::to(&format!("{}/", caller.base)).into_response(), &account, true, &caller))
}

/// Whether a recovery key may set a new password for the account. It opens the encryption on the way, and gives it the same
/// password where one password does both.
fn reset_with(app: &App, account: &Account, given: &str, new: &str) -> bool {
    let vault = &app.own.vault;
    let shares = account.unlocks_encryption && vault.is_set_up();
    match RecoveryKey::read(given) {
        Typed::Old(old) => shares && vault.reset_password(&old, new).is_ok(),
        Typed::Key(key) if crate::recovery::is_main(app, &key) => match crate::recovery::data_key(&app.own.recovery.read(), &key) {
            Some(data) if shares => vault.reset_with(&data, new).is_ok(),
            Some(data) => {
                vault.give(data);
                true
            }
            // Encryption that the key doesn't open would be shut out by a new password
            None => !shares,
        },
        _ => false,
    }
}

/// Sets a new password with the recovery key.
pub async fn recover(app: Shared, asked: Asked) -> Answer {
    app.keystore_is_ours()?;
    let (caller, value) = (asked.caller(), form(&asked));
    let (key, new) = (value("recovery_key").trim().to_owned(), value("new"));
    let code = Some(value("code")).filter(|code| may_reset(&app, &asked, code)).unwrap_or_default();
    let again = |status: StatusCode, error: &str| Ok((status, pages::recover(&app, &caller, error, &code, false)).into_response());
    let wait = app.own.accounts.wait(&caller.address) as i64;
    if wait > 0 {
        return again(StatusCode::TOO_MANY_REQUESTS, &format!("Too many attempts. Try again in {wait} s."));
    }
    let Some(account) = app.own.accounts.primary().filter(|_| pages::by_recovery_key(&app)) else { return again(StatusCode::CONFLICT, "") };
    if new.chars().count() < SHORTEST_PASSWORD {
        return again(StatusCode::BAD_REQUEST, &too_short());
    }
    if new != value("confirm") {
        return again(StatusCode::BAD_REQUEST, "The new passwords don't match.");
    }
    let (own, given, whose) = (app.clone(), new.clone(), account.clone());
    if !apart(move || reset_with(&own, &whose, &key, &given)).await? {
        app.own.accounts.failed(&caller.address);
        tracing::warn!("a failed attempt to recover the password from {}", caller.address);
        return again(StatusCode::UNAUTHORIZED, "That recovery key didn't work. Check it and try again.");
    }
    app.own.accounts.succeeded(&caller.address);
    tracing::warn!("the password was reset with the recovery key from {}", caller.address);
    let own = app.clone();
    let account = apart(move || -> Result<Account, Refusal> {
        let account = own.own.accounts.set_password(&account.username, hash_password(&new))?;
        unlock(&own, &account, &new);
        // The recovery key may have opened it already
        crate::encrypting::look_again(&own);
        Ok(account)
    })
    .await??;
    note(&app, &account.username, "password-reset", json!({}));
    crate::recovery::tell_of_reset(&app, &caller.address);
    Ok(signed_in(&app, Redirect::to(&format!("{}/", caller.base)).into_response(), &account, true, &caller))
}

/// The desktop app's window opens here with its one-time code.
pub async fn open_window(app: Shared, asked: Asked) -> Answer {
    let (caller, query) = (asked.caller(), asked.query());
    let (code, next) = (query.text_or("code", ""), query.text_or("next", "/"));
    let mut response = Redirect::to(&format!("{}{}", caller.base, own_path(&next))).into_response();
    if let Some(window) = app.own.reach.open_window(&code) {
        response = with_cookie(response, kept(&app.own.cookies("window", caller.is_secure)[0], &window, None, true, &caller));
        // Only the desktop app can get a code, so its window can be signed in as well if that is wanted
        if app.own.accounts.needed()
            && app.own.settings.get("desktop_signin") == json!(true)
            && let Some(account) = app.own.accounts.primary()
        {
            response = signed_in(&app, response, &account, true, &caller);
        }
    }
    Ok(response)
}

pub async fn window_code(app: Shared, _: Asked) -> Answer {
    sent(json!({"code": app.own.reach.window_code()}))
}

// ---- the account

fn state(app: &App) -> Value {
    let (own, account) = (&app.own, app.own.accounts.primary());
    json!({
        "has_account": account.is_some(),
        "username": account.as_ref().map(|a| &a.username),
        "sign_in_on": own.accounts.switched_on(),
        "protected": own.accounts.needed(),
        "unlocks_encryption": account.is_some_and(|a| a.unlocks_encryption),
        "session_days": own.accounts.session_days(),
        "session_choices": SESSION_CHOICES,
        "encryption": {"configured": own.vault.is_set_up(), "enabled": own.vault.covers_index(), "unlocked": own.vault.is_open()},
        "first_run": own.first_run().shown(),
    })
}

fn changed(app: &App) -> Answer {
    sent(json!({"ok": true, "state": state(app)}))
}

fn the_account(app: &App) -> Result<Account, Refusal> {
    app.own.accounts.primary().ok_or_else(|| Refusal::Said(StatusCode::CONFLICT, "No account yet. Create one first.".into()))
}

fn long_enough(password: &str) -> Result<(), Refusal> {
    if password.chars().count() < SHORTEST_PASSWORD { Err(Refusal::bad(too_short())) } else { Ok(()) }
}

fn may_set_up(app: &App, asked: &Asked, code: &str) -> Result<(), Refusal> {
    let cookie = setup_cookie(&asked.parts.headers, app, asked.caller().is_secure);
    if app.own.may_set_up(code, cookie) { Ok(()) } else { Err(Refusal::Said(StatusCode::FORBIDDEN, "Setup is closed. Enter the setup code from the KopiaLens log.".into())) }
}

fn conflict<T>(text: &str) -> Result<T, Refusal> {
    Err(Refusal::Said(StatusCode::CONFLICT, text.into()))
}

fn wrong<T>(text: &str) -> Result<T, Refusal> {
    Err(Refusal::Said(StatusCode::UNAUTHORIZED, text.into()))
}

/// The same refusal as 409 where the file says that something is taken.
fn as_conflict(e: kopialens_state::Error) -> Refusal {
    match e {
        kopialens_state::Error::Refused(text) => Refusal::Said(StatusCode::CONFLICT, text),
        other => other.into(),
    }
}

pub async fn account(app: Shared, _: Asked) -> Answer {
    sent(state(&app))
}

/// The first account.
pub async fn create(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let name = if b.value.get("username").is_some() { b.needed("username") } else { "admin".into() };
    let (password, code) = (b.needed("password"), b.text("code").unwrap_or_default());
    b.checked()?;
    if app.own.accounts.any() {
        return conflict("An account already exists.");
    }
    may_set_up(&app, &asked, &code)?;
    if let Some(problem) = name_problem(name.trim()) {
        return Err(Refusal::bad(problem));
    }
    long_enough(&password)?;
    let own = app.clone();
    let account = apart(move || -> Result<Account, Refusal> {
        // An encryption password that is the same serves both from now on
        let linked = own.own.vault.is_set_up() && own.own.vault.unlock(&password).is_ok();
        if linked {
            crate::encrypting::look_again(&own);
        }
        let account = own.own.accounts.create(&name, hash_password(&password), linked).map_err(as_conflict)?;
        own.own.accounts.switch(true)?;
        Ok(account)
    })
    .await??;
    note(&app, &account.username, "account-create", json!({"name": account.username}));
    Ok(signed_in(&app, changed(&app)?, &account, true, &asked.caller()))
}

/// A new password, for encryption too while it is the same. Every other browser is signed out by it.
pub async fn password(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (current, new) = (b.needed("current"), b.needed("new"));
    b.checked()?;
    let account = the_account(&app)?;
    let shared = account.unlocks_encryption && app.own.vault.is_set_up();
    if shared {
        app.keystore_is_ours()?;
    }
    let own = app.clone();
    let account = apart(move || -> Result<Account, Refusal> {
        if !password_fits(&current, &account.password_hash) {
            return wrong("Your current password is wrong.");
        }
        long_enough(&new)?;
        if shared {
            match own.own.vault.change_password(&current, &new) {
                Ok(()) => {}
                Err(KeyError::Wrong) => return conflict("Your sign-in password no longer unlocks encryption. Use separate passwords instead."),
                Err(_) => return conflict("Couldn't change the encryption password, so nothing was changed."),
            }
        }
        own.own.accounts.set_password(&account.username, hash_password(&new)).map_err(|e| {
            // The two have to stay the same
            if shared && let Err(e) = own.own.vault.change_password(&new, &current) {
                tracing::error!("the encryption password couldn't be put back: {e}");
            }
            e.into()
        })
    })
    .await??;
    note(&app, &asked.caller().actor, "account-password", json!({"both": shared}));
    let response = sent(json!({"ok": true, "both": shared, "state": state(&app)}))?;
    Ok(signed_in(&app, response, &account, true, &asked.caller()))
}

pub async fn rename(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let name = b.needed("username").trim().to_owned();
    b.checked()?;
    let account = the_account(&app)?;
    if let Some(problem) = name_problem(&name) {
        return Err(Refusal::bad(problem));
    }
    let before = account.username.clone();
    let account = app.own.accounts.rename(&before, &name).map_err(as_conflict)?;
    // The cookie holds the name, so this browser gets a new one that lasts as long
    let caller = asked.caller();
    note(&app, &caller.actor, "account-rename", json!({"from": before, "to": account.username}));
    let stay = own_cookies(&asked.parts.headers, &app, "session", caller.is_secure).first().is_none_or(|c| Accounts::stays(c));
    Ok(signed_in(&app, changed(&app)?, &account, stay, &caller))
}

pub async fn sign_out_everywhere(app: Shared, asked: Asked) -> Answer {
    app.own.accounts.sign_out_everywhere(&the_account(&app)?.username)?;
    note(&app, &asked.caller().actor, "sign-out-all", json!({}));
    Ok(signed_out(&app, changed(&app)?, &asked.caller()))
}

/// Switches signing in on or off. Off keeps the account.
pub async fn switch(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    if b.value.get("on").is_none() {
        b.needed("on");
    }
    let (on, code, password) = (b.yes("on"), b.text("code").unwrap_or_default(), b.text("password").unwrap_or_default());
    b.checked()?;
    if on {
        let account = the_account(&app)?;
        app.own.accounts.switch(true)?;
        note(&app, &asked.caller().actor, "sign-in", json!({"on": true}));
        return Ok(signed_in(&app, changed(&app)?, &account, true, &asked.caller()));
    }
    if !app.own.accounts.decided() {
        may_set_up(&app, &asked, &code)?;
    } else if app.own.accounts.needed() {
        let (account, given) = (the_account(&app)?, password.clone());
        if !apart(move || password_fits(&given, &account.password_hash)).await? {
            return wrong(if password.is_empty() { "Enter your password to turn off sign-in." } else { "Your password is wrong." });
        }
    }
    app.own.accounts.switch(false)?;
    note(&app, &asked.caller().actor, "sign-in", json!({"on": false}));
    changed(&app)
}

/// Gives encryption a password of its own.
pub async fn split(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (current, new) = (b.needed("current"), b.needed("encryption_password"));
    b.checked()?;
    let account = the_account(&app)?;
    if !account.unlocks_encryption {
        return conflict("The passwords are already separate.");
    }
    app.keystore_is_ours()?;
    let own = app.clone();
    apart(move || -> Result<(), Refusal> {
        if !password_fits(&current, &account.password_hash) {
            return wrong("Your current password is wrong.");
        }
        long_enough(&new)?;
        if own.own.vault.change_password(&current, &new).is_err() {
            return conflict("Couldn't change the encryption password.");
        }
        own.own.accounts.set_unlocks_encryption(&account.username, false)?;
        Ok(())
    })
    .await??;
    note(&app, &asked.caller().actor, "account-split", json!({}));
    changed(&app)
}

/// Uses the sign-in password for encryption as well.
pub async fn join(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (password, old) = (b.needed("password"), b.needed("encryption_password"));
    b.checked()?;
    let account = the_account(&app)?;
    if account.unlocks_encryption {
        return conflict("One password already does both.");
    }
    if !app.own.vault.is_set_up() {
        return conflict("Encryption is not set up.");
    }
    app.keystore_is_ours()?;
    let own = app.clone();
    apart(move || -> Result<(), Refusal> {
        if !password_fits(&password, &account.password_hash) {
            return wrong("Your sign-in password is wrong.");
        }
        match own.own.vault.change_password(&old, &password) {
            Ok(()) => {}
            Err(KeyError::Wrong) => return wrong("The encryption password is wrong."),
            Err(_) => return conflict("Couldn't change the encryption password."),
        }
        own.own.accounts.set_unlocks_encryption(&account.username, true)?;
        Ok(())
    })
    .await??;
    note(&app, &asked.caller().actor, "account-join", json!({}));
    changed(&app)
}

/// Remembers in this browser that the setup code was right.
pub async fn setup_code(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let code = b.text("code").unwrap_or_default();
    b.checked()?;
    let response = sent(json!({"ok": true}))?;
    if !app.own.first_run().needs_code() {
        return Ok(response);
    }
    if !app.own.may_set_up(&code, None) {
        return Err(Refusal::Said(StatusCode::FORBIDDEN, "That setup code is wrong. It's in the KopiaLens log.".into()));
    }
    let (caller, seconds) = (asked.caller(), crate::own::SETUP_TIME as i64 * 4);
    Ok(with_cookie(response, kept(&app.own.cookies("setup", caller.is_secure)[0], &app.own.setup_cookie(), Some(seconds), true, &caller)))
}

impl App {
    /// Whether a password somebody gives is right for what needs one: the account's that is signed in, or any
    /// account's while nobody has to sign in. Right as well when nobody has an account.
    pub fn is_password_right(&self, caller: &Caller, password: &str) -> bool {
        let all = self.own.accounts.all();
        if caller.password_given || all.is_empty() {
            return true;
        }
        let one = self.own.accounts.find(&caller.actor);
        let pool = one.map_or(all, |a| vec![a]);
        !password.is_empty() && pool.iter().any(|a| password_fits(password, &a.password_hash))
    }

    /// While another server answers for this one, it keeps the keystore in its own form and changes it itself.
    pub fn keystore_is_ours(&self) -> Result<(), Refusal> {
        if self.stand_in.is_some() && self.own.vault.is_set_up() { Err(Refusal::NotOurs) } else { Ok(()) }
    }
}
