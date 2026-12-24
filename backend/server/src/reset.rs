//! `--reset-password`: a new sign-in password for somebody who forgot theirs. It takes access to this computer, which
//! proves whose KopiaLens it is. The server may keep running, as it reads the accounts again when they change.

use std::io::{IsTerminal, stdin};
use std::process::ExitCode;

use kopialens_state::accounts::{SHORTEST_PASSWORD, hash_password};

use crate::home;
use crate::own::Own;

/// Reads a password without showing it, or a line of what another program sends. `None`: there is nothing more.
fn asked(what: &str) -> Option<String> {
    if stdin().is_terminal() {
        return rpassword::prompt_password(what).ok();
    }
    let mut line = String::new();
    let count = stdin().read_line(&mut line).ok()?;
    (count > 0).then(|| line.trim_end_matches(['\r', '\n']).to_owned())
}

fn new_password() -> Option<String> {
    loop {
        let new = asked("New password: ")?;
        if new.chars().count() < SHORTEST_PASSWORD {
            println!("Use a password of at least {SHORTEST_PASSWORD} characters.");
        } else if asked("Confirm new password: ")? != new {
            println!("The passwords don't match. Try again.");
        } else {
            return Some(new);
        }
    }
}

fn reset() -> Result<(), String> {
    let data = home::data()?;
    let own = Own::new(&data);
    home::check(&own.data, &own.config)?;
    let account = own.accounts.primary().ok_or("KopiaLens has no account yet. Open KopiaLens in a browser to create one.")?;
    println!("Set a new sign-in password for {}.", account.username);
    let new = new_password().ok_or("\nCancelled. Nothing was changed.")?;
    let failed = |e: kopialens_state::Error| format!("The password couldn't be saved: {e}");
    own.accounts.set_password(&account.username, hash_password(&new)).map_err(failed)?;
    println!("Password changed. Every browser is signed out.");
    if account.unlocks_encryption {
        // The encryption password can't change without the old one or the recovery key
        own.accounts.set_unlocks_encryption(&account.username, false).map_err(failed)?;
        println!("Your encryption password is unchanged. It is now separate from your sign-in password.");
    }
    Ok(())
}

pub fn main() -> ExitCode {
    match reset() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            println!("{why}");
            ExitCode::FAILURE
        }
    }
}
