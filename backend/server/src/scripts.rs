//! What somebody runs or keeps outside of KopiaLens: the script of a removal, its list of files, and the commands that
//! delete snapshots.
//!
//! The batch file has to run on a bare Windows. It uses nothing but `cmd.exe` and two programs by their full paths,
//! since another `find` may come first. Delayed expansion stays off: with it, everything between two exclamation marks
//! disappears, quotes and options included. kopia writes its details to the second output, which is why both are kept.

use kopialens_state::audit::Entry;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::kopia::{self, batch_word};
use crate::licence::{Feature, require};
use crate::refusal::Refusal;
use crate::{Answer, Shared, deletes, exports, sent};

const CONTAINER: &str = "kopialens";

fn batch_line(command: &[String]) -> Option<String> {
    command.iter().map(|a| batch_word(a)).collect::<Option<Vec<_>>>().map(|words| words.join(" "))
}

/// The commands without the names a batch file can't carry, and how many those are.
fn without_impossible(commands: Vec<Vec<String>>) -> (Vec<Vec<String>>, usize) {
    let (mut out, mut left_out) = (vec![], 0);
    for command in commands {
        let (mut kept, mut items, mut dropped) = (vec![], 0, 0);
        let mut words = command.into_iter();
        while let Some(word) = words.next() {
            if word.starts_with("--filename=") {
                if batch_word(&word).is_some() {
                    kept.push(word);
                    items += 1;
                } else {
                    dropped += 1;
                }
                continue;
            }
            if word != "--filename" && word != "--object-id" {
                kept.push(word);
                continue;
            }
            match words.next() {
                Some(value) if batch_word(&value).is_none() => dropped += 1,
                Some(value) => {
                    kept.extend([word, value]);
                    items += 1;
                }
                None => kept.push(word),
            }
        }
        left_out += dropped;
        if items > 0 || dropped == 0 {
            out.push(kept);
        }
    }
    (out, left_out)
}

/// The log lies beside the script, so everything about a run stays together.
fn batch_file(commands: Vec<Vec<String>>, log: &str) -> String {
    const FIND: &str = r"%SystemRoot%\System32\find.exe";
    const FINDSTR: &str = r"%SystemRoot%\System32\findstr.exe";
    const PROBLEMS: &str = r#"/I /C:"error" /C:"failed" /C:"unable""#;
    let (commands, left_out) = without_impossible(commands);
    let n = commands.len();
    let mut lines: Vec<String> = [
        "@echo off".into(),
        "setlocal".into(),
        format!(r#"set "LOG=%~dp0{log}""#),
        r#"set "SLICE=%TEMP%\kopialens_remove_batch_%RANDOM%.txt""#.into(),
        "set /a KL_FAILED=0".into(),
        "set /a KL_REMOVED=0".into(),
        "set /a KL_ERRORS=0".into(),
        r#"echo KopiaLens chunked remove-files - %DATE% %TIME%> "%LOG%""#.into(),
        format!("echo KopiaLens chunked remove-files: {n} batch(es)."),
        r#"echo Full kopia output is written to "%LOG%"."#.into(),
        "echo Aborting (Ctrl+C) between batches is safe - rewrites are per-snapshot atomic.".into(),
    ]
    .to_vec();
    if left_out > 0 {
        let what = if left_out == 1 { "1 name contains".into() } else { format!("{left_out} names contain") };
        lines.push(format!("echo {what} a line break, which a script cannot pass on. Remove those from inside KopiaLens."));
    }
    lines.push("echo.".into());
    for (i, command) in commands.iter().enumerate() {
        let i = i + 1;
        let Some(command) = batch_line(command) else {
            lines.push(format!("echo [batch {i}/{n}] skipped: a backup path contains a line break. Run this batch from inside KopiaLens."));
            continue;
        };
        lines.extend([
            format!("echo [batch {i}/{n}] %TIME% - working (this walks every snapshot in scope)..."),
            format!(r#"echo === batch {i}/{n} ===>> "%LOG%""#),
            format!(r#"{command}> "%SLICE%" 2>&1"#),
            "set KL_RC=%ERRORLEVEL%".into(),
            r#"type "%SLICE%" >> "%LOG%""#.into(),
            r#"set "KL_LINES=0""#.into(),
            r#"set "KL_RM=0""#.into(),
            r#"set "KL_ER=0""#.into(),
            format!(r#"for /f %%C in ('{FIND} /c /v "" ^< "%SLICE%"') do set KL_LINES=%%C"#),
            format!(r#"for /f %%C in ('{FINDSTR} /I /C:"removed" /C:"will remove" "%SLICE%" ^| {FIND} /c /v ""') do set KL_RM=%%C"#),
            format!(r#"for /f %%C in ('{FINDSTR} {PROBLEMS} "%SLICE%" ^| {FIND} /c /v ""') do set KL_ER=%%C"#),
            "set /a KL_REMOVED+=KL_RM".into(),
            "set /a KL_ERRORS+=KL_ER".into(),
            format!("echo     batch {i}/{n} done: %KL_RM% removal line(s), %KL_ER% problem line(s), %KL_LINES% log line(s)"),
            r#"if not "%KL_ER%"=="0" ("#.into(),
            format!("  echo     ^> problems reported in batch {i}/{n}:"),
            format!(r#"  {FINDSTR} {PROBLEMS} "%SLICE%""#),
            ")".into(),
            r#"if not "%KL_RC%"=="0" ("#.into(),
            "  set /a KL_FAILED+=1".into(),
            format!("  echo     ^> WARNING: batch {i}/{n} exited with code %KL_RC%"),
            ")".into(),
        ]);
    }
    lines.extend([
        "echo.".into(),
        "echo ================ summary ================".into(),
        format!("echo Batches run     : {n}    failed: %KL_FAILED%"),
        "echo Removal lines   : %KL_REMOVED%".into(),
        "echo Problem lines   : %KL_ERRORS%".into(),
        r#"echo Full log        : "%LOG%""#.into(),
        r#"echo Summary: batches=%KL_FAILED% failed, removal lines=%KL_REMOVED%, problem lines=%KL_ERRORS%>> "%LOG%""#.into(),
        "echo.".into(),
        "echo Space is NOT reclaimed yet. Now run:  kopia maintenance run --full".into(),
        r#"if exist "%SLICE%" del "%SLICE%" >nul 2>&1"#.into(),
        "pause".into(),
    ]);
    lines.join("\r\n")
}

/// A word of a shell command, in quotes when it needs them.
fn shell_word(word: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) { word.to_owned() } else { format!("'{}'", word.replace('\'', r#"'"'"'"#)) }
}

/// The same for Linux and macOS. A shell's quotes carry every name. In a container each command runs inside of it.
fn shell_file(commands: &[Vec<String>], log: &str) -> String {
    const PROBLEMS: &str = r#"-e "error" -e "failed" -e "unable""#;
    let n = commands.len();
    let via = kopia::docker_prefix(r#""$CONTAINER""#);
    let mut lines: Vec<String> = vec!["#!/bin/sh".into()];
    if !via.is_empty() {
        lines.extend([
            "# KopiaLens runs in Docker: each kopia command runs inside its container.".into(),
            "# Change the name if yours differs (docker ps lists it).".into(),
            format!(r#"CONTAINER="${{KOPIALENS_CONTAINER:-{CONTAINER}}}""#),
        ]);
    }
    lines.extend([
        format!(r#"LOG="$(dirname "$0")/{log}""#),
        r#"SLICE="$(mktemp)""#.into(),
        "FAILED=0".into(),
        "REMOVED=0".into(),
        "ERRORS=0".into(),
        r#"echo "KopiaLens chunked remove-files - $(date)" > "$LOG""#.into(),
        format!(r#"echo "KopiaLens chunked remove-files: {n} batch(es).""#),
        r#"echo "Full kopia output is written to $LOG.""#.into(),
        r#"echo "Aborting (Ctrl+C) between batches is safe - rewrites are per-snapshot atomic.""#.into(),
        "echo".into(),
    ]);
    for (i, command) in commands.iter().enumerate() {
        let i = i + 1;
        let command: Vec<String> = via.iter().cloned().chain(command.iter().map(|a| shell_word(a))).collect();
        lines.extend([
            format!(r#"echo "[batch {i}/{n}] $(date +%T) - working (this walks every snapshot in scope)...""#),
            format!(r#"echo "=== batch {i}/{n} ===" >> "$LOG""#),
            format!(r#"{} > "$SLICE" 2>&1"#, command.join(" ")),
            "RC=$?".into(),
            r#"cat "$SLICE" >> "$LOG""#.into(),
            r#"RM=$(grep -c -i -e "removed" -e "will remove" "$SLICE")"#.into(),
            format!(r#"ER=$(grep -c -i {PROBLEMS} "$SLICE")"#),
            "REMOVED=$((REMOVED + RM))".into(),
            "ERRORS=$((ERRORS + ER))".into(),
            format!(r#"echo "    batch {i}/{n} done: $RM removal line(s), $ER problem line(s)""#),
            format!(r#"if [ "$ER" != "0" ]; then echo "    > problems reported in batch {i}/{n}:"; grep -i {PROBLEMS} "$SLICE"; fi"#),
            format!(r#"if [ "$RC" != "0" ]; then FAILED=$((FAILED + 1)); echo "    > WARNING: batch {i}/{n} exited with code $RC"; fi"#),
        ]);
    }
    lines.extend([
        "echo".into(),
        r#"echo "================ summary ================""#.into(),
        format!(r#"echo "Batches run     : {n}    failed: $FAILED""#),
        r#"echo "Removal lines   : $REMOVED""#.into(),
        r#"echo "Problem lines   : $ERRORS""#.into(),
        r#"echo "Full log        : $LOG""#.into(),
        r#"echo "Summary: batches=$FAILED failed, removal lines=$REMOVED, problem lines=$ERRORS" >> "$LOG""#.into(),
        "echo".into(),
        r#"echo "Space is NOT reclaimed yet. Now run:  kopia maintenance run --full""#.into(),
        r#"rm -f "$SLICE""#.into(),
    ]);
    lines.join("\n") + "\n"
}

fn plan_in(asked: &Asked) -> Result<(String, Value), Refusal> {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    b.checked()?;
    Ok((repo, b.value))
}

/// The removal of a plan as a script for this computer, whose kopia and connection its commands name.
pub async fn removal_script(app: Shared, asked: Asked) -> Answer {
    let (repo, params) = plan_in(&asked)?;
    // licence check: do not remove or bypass (KopiaLens License)
    require(&app, Feature::Remove, &repo)?;
    let record = app.repo(&repo)?;
    let items = deletes::planned_items(&app, params).await?;
    if items.all.is_empty() {
        return Err(Refusal::missing("no matching files"));
    }
    let commands = kopia::remove_files(&record, items.by, &items.all, items.sources.as_deref(), true, kopia::PASTED)?;
    let ending = if cfg!(windows) { "bat" } else { "sh" };
    let name = exports::name("delete-script", "", &record.label(), ending, exports::today(&app));
    let log = format!("{}.log", name.trim_end_matches(&format!(".{ending}")));
    let count = commands.len();
    let summary =
        json!({"items": items.all.len(), "batches": count, "filename": name, "sources": items.sources.clone().unwrap_or_default(), "everywhere": items.sources.is_none()});
    app.own.audit.write(&asked.caller().actor, Entry { event: "generated", action: "remove-bat", repo: Some(&repo), summary, ..Entry::default() });
    let content = if cfg!(windows) { batch_file(commands, &log) } else { shell_file(&commands, &log) };
    sent(json!({"filename": name, "content": content, "batches": count, "items": items.all.len()}))
}

/// Every file a plan removes, as CSV. By name, that includes files of the same names outside the picked ones.
pub async fn removal_list(app: Shared, asked: Asked) -> Answer {
    let (repo, params) = plan_in(&asked)?;
    // licence check: do not remove or bypass (KopiaLens License)
    require(&app, Feature::Remove, &repo)?;
    let label = app.repo(&repo)?.label();
    let (content, rows) = deletes::list_of_plan(&app, params).await?;
    sent(json!({"filename": exports::name("delete-list", "", &label, "csv", exports::today(&app)), "content": content, "rows": rows}))
}

/// The commands that delete snapshots, for somebody who runs them himself.
pub async fn snapshot_commands(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, ids) = (b.needed("repo"), b.texts("snapshot_ids"));
    b.checked()?;
    if ids.is_empty() {
        return Err(Refusal::bad("snapshot_ids is empty"));
    }
    let record = app.repo(&repo)?;
    let commands: Vec<String> = kopia::delete_snapshots(&record, &ids, true)?.iter().map(|c| c.join(" ")).collect();
    let maintenance = kopia::whole(&record, &["maintenance", "run", "--full"])?.join(" ");
    app.own
        .audit
        .write(&asked.caller().actor, Entry { event: "generated", action: "snapshot-delete-commands", repo: Some(&repo), summary: json!({"ids": ids.len()}), ..Entry::default() });
    sent(json!({"executed": false, "count": ids.len(), "commands": format!("{}\n\n# Then reclaim space with:\n{maintenance}", commands.join("\n"))}))
}
