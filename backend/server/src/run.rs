//! Starting other programs: without a window, without anything to read from, and never without somebody who can
//! end them.

use std::io::{self, BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// Seconds a program that was asked to stop gets to save what it has.
const GRACE: Duration = Duration::from_secs(300);

/// What to look at when looking for programs. On Linux the library otherwise lists every thread as a program of its own.
pub fn whole_programs() -> sysinfo::ProcessRefreshKind {
    sysinfo::ProcessRefreshKind::nothing().without_tasks()
}

/// For looking at programs; it knows none until it is told which. `None` where the system doesn't say what runs.
pub fn programs() -> Option<sysinfo::System> {
    sysinfo::System::new().inspect_err(|e| tracing::warn!("this system doesn't say which programs run: {e}")).ok()
}

/// Where every kopia this server starts writes its own log files.
static KOPIA_LOGS: OnceLock<PathBuf> = OnceLock::new();

/// Said once at the start.
pub fn keep_kopia_logs_in(folder: PathBuf) {
    let _ = KOPIA_LOGS.set(folder);
}

pub fn kopia_logs() -> Option<&'static std::path::Path> {
    KOPIA_LOGS.get().map(PathBuf::as_path)
}

pub fn command(program: &str, args: &[String]) -> Command {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    if let Some(folder) = KOPIA_LOGS.get() {
        command.env("KOPIA_LOG_DIR", folder);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    command
}

/// The same for work that may take long and that nobody waits for: everything else goes first. What it starts itself
/// inherits that.
pub fn command_behind(program: &str, args: &[String]) -> Command {
    #[cfg(unix)]
    if PathBuf::from("/usr/bin/nice").is_file() {
        let args: Vec<String> = ["-n", "5", program].into_iter().map(str::to_owned).chain(args.iter().cloned()).collect();
        return command("/usr/bin/nice", &args);
    }
    #[allow(unused_mut)]
    let mut command = command(program, args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL: u32 = 0x4000;
        command.creation_flags(NO_WINDOW | BELOW_NORMAL);
    }
    command
}

/// What a finished program said.
#[derive(Default)]
pub struct Said {
    /// `None`: it ran longer than it may, or was ended from outside.
    pub code: Option<i32>,
    pub is_late: bool,
    pub out: String,
    pub err: String,
}

/// A program that runs, for whoever wants to end it.
#[derive(Clone)]
pub struct Running(Arc<Mutex<Child>>);

impl Running {
    pub fn of(child: Child) -> Running {
        Running(Arc::new(Mutex::new(child)))
    }

    /// Starts a program that goes on by itself.
    pub fn started(command: &mut Command) -> io::Result<Running> {
        Ok(Running(Arc::new(Mutex::new(command.spawn()?))))
    }

    pub fn is_over(&self) -> bool {
        !matches!(self.0.lock().unwrap_or_else(PoisonError::into_inner).try_wait(), Ok(None))
    }

    pub fn id(&self) -> u32 {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).id()
    }

    pub fn kill(&self) {
        let _ = self.0.lock().unwrap_or_else(PoisonError::into_inner).kill();
    }

    /// Asks it to stop where the system has a way to ask, and ends it if it goes on regardless. Whether it was
    /// asked: `false` means it was ended at once.
    pub fn stop(&self) -> bool {
        use sysinfo::{Pid, ProcessesToUpdate, Signal};
        let id = Pid::from_u32(self.id());
        let was_asked = programs().and_then(|mut system| {
            system.refresh_processes(ProcessesToUpdate::Some(&[id]), false);
            // Windows has no such signal, so there it is `None`
            system.process(id)?.kill_with(Signal::Term)
        });
        if was_asked != Some(true) {
            self.kill();
            return false;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let asked = Instant::now();
            while !me.is_over() {
                if asked.elapsed() > GRACE {
                    return me.kill();
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        true
    }

    /// Waits for the end, which is near once both of its outputs are closed.
    fn end(&self) -> io::Result<ExitStatus> {
        let mut pause = Duration::from_millis(1);
        loop {
            if let Some(status) = self.0.lock().unwrap_or_else(PoisonError::into_inner).try_wait()? {
                return Ok(status);
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(100));
        }
    }
}

/// Runs a program to its end and returns all it said. `limit`: how long it may take.
pub fn finish(command: Command, limit: Option<Duration>) -> io::Result<Said> {
    finish_with(command, None, limit)
}

/// The same with something for the program to read.
pub fn finish_with(command: Command, input: Option<String>, limit: Option<Duration>) -> io::Result<Said> {
    let said = finish_bytes(command, input, limit)?;
    Ok(Said { code: said.code, is_late: said.is_late, out: as_text(said.out), err: said.err })
}

/// What a program said when its output needn't be text.
pub struct Bytes {
    pub code: Option<i32>,
    pub is_late: bool,
    pub out: Vec<u8>,
    pub err: String,
}

pub fn finish_bytes(mut command: Command, input: Option<String>, limit: Option<Duration>) -> io::Result<Bytes> {
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    if let (Some(input), Some(mut to)) = (input, child.stdin.take()) {
        // A program that doesn't want it closes its side, which is no reason to give up
        std::thread::spawn(move || io::Write::write_all(&mut to, input.as_bytes()));
    }
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let running = Running(Arc::new(Mutex::new(child)));
    let (over, is_over) = mpsc::channel::<()>();
    std::thread::scope(|threads| {
        let watched = running.clone();
        // Reading blocks for as long as the program is silent, so the time is watched from beside it
        let watch = limit.map(|limit| {
            threads.spawn(move || {
                let is_late = is_over.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout);
                if is_late {
                    watched.kill();
                }
                is_late
            })
        });
        let complaints = threads.spawn(move || all(err));
        let out = all(out);
        let err = as_text(complaints.join().unwrap_or_default());
        let status = running.end()?;
        drop(over);
        let is_late = watch.is_some_and(|w| w.join().unwrap_or_default());
        Ok(Bytes { code: status.code().filter(|_| !is_late), is_late, out, err })
    })
}

fn all(from: Option<impl Read>) -> Vec<u8> {
    let mut content = vec![];
    if let Some(mut from) = from {
        let _ = from.read_to_end(&mut content);
    }
    content
}

fn as_text(content: Vec<u8>) -> String {
    String::from_utf8(content).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum From {
    Output,
    Errors,
}

/// Runs a program and hands over its lines as they come, from both of its outputs. There is no time limit: some
/// of these run for hours, and whoever started one can end it through `started`.
pub fn stream(mut command: Command, started: impl FnOnce(Running), mut each: impl FnMut(From, &str)) -> io::Result<Option<i32>> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        const GROUP_OF_ITS_OWN: u32 = 0x0000_0200;
        command.creation_flags(NO_WINDOW | GROUP_OF_ITS_OWN);
    }
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let running = Running(Arc::new(Mutex::new(child)));
    started(running.clone());
    let (give, take) = mpsc::sync_channel::<(From, String)>(1024);
    std::thread::scope(|threads| {
        let other = give.clone();
        threads.spawn(move || lines(err, |l| other.send((From::Errors, l)).is_ok()));
        threads.spawn(move || lines(out, |l| give.send((From::Output, l)).is_ok()));
        for (from, line) in take {
            each(from, &line);
        }
    });
    Ok(running.end()?.code())
}

/// Hands over each line as soon as it ends. A progress line that is written over itself ends with `\r` and counts too.
fn lines(from: Option<impl Read>, mut each: impl FnMut(String) -> bool) {
    let Some(from) = from else { return };
    let (mut from, mut line) = (BufReader::new(from), vec![]);
    loop {
        let (used, is_whole) = match from.fill_buf() {
            Ok([]) => break,
            Ok(some) => {
                let end = some.iter().position(|b| matches!(b, b'\r' | b'\n'));
                line.extend_from_slice(&some[..end.unwrap_or(some.len())]);
                (end.map_or(some.len(), |e| e + 1), end.is_some())
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        from.consume(used);
        if is_whole && !line.is_empty() {
            if !each(String::from_utf8_lossy(&line).into_owned()) {
                return;
            }
            line.clear();
        }
    }
    if !line.is_empty() {
        each(String::from_utf8_lossy(&line).into_owned());
    }
}
