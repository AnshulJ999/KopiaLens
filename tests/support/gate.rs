//! Stands in front of kopia, so that a test can hold a command at its beginning until it lets it go. It passes everything
//! on to the real program (GATE_KOPIA), and keeps passwords out of this computer's keychain. In the folder GATE, `<word>.hold` holds every command with that word among its
//! arguments and `<word>.held` tells the test that one waits; `<word>.fail` lets it fail. `calls.txt` gets a line for
//! every start.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, exit};
use std::time::Duration;

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let folder = PathBuf::from(std::env::var_os("GATE").expect("GATE"));
    let line = args.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ") + "\n";
    let calls = std::fs::OpenOptions::new().append(true).create(true).open(folder.join("calls.txt"));
    let _ = calls.and_then(|mut f| f.write_all(line.as_bytes()));
    for word in &args {
        let word = word.to_string_lossy();
        if word.contains(['/', '\\', ':']) {
            continue;
        }
        let of = |end: &str| folder.join(format!("{word}.{end}"));
        if of("hold").exists() {
            let _ = std::fs::write(of("held"), "");
            while of("hold").exists() {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = std::fs::remove_file(of("held"));
        }
        if of("fail").exists() {
            eprintln!("made to fail");
            exit(1);
        }
    }
    let no_keychain = if cfg!(windows) { "--no-use-credential-manager" } else if cfg!(target_os = "macos") { "--no-use-keychain" } else { "--no-use-keyring" };
    let done = Command::new(std::env::var_os("GATE_KOPIA").expect("GATE_KOPIA")).arg(no_keychain).args(args).status().expect("kopia");
    exit(done.code().unwrap_or(1));
}
