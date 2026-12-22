//! The only place where ClaudeDo presses a key.
//!
//! Keys are pressed by SendKeys of Windows' own
//! .NET Framework (System.Windows.Forms), reached through Windows PowerShell
//! and the small script engine/keys.ps1. Since 0.5.0 ClaudeDo starts that
//! script once for a task and keeps it until the task ends (`Typist`); it
//! hands it a job for each of these, and for nothing else:
//!   - text Claude wants typed (`type_text`)
//!   - one key or key combination Claude wants pressed (`press`)
//!   - a user name or a password out of the vault or out of 1Password
//!     (vault.rs, through `type_guarded`: with one more look at where the
//!     keyboard is, at the last moment before the first key)
//!   - Ctrl+Alt+Break, which nobody asks for: ClaudeDo presses it by itself
//!     to take a Remote Desktop session out of full screen, where the Esc
//!     key cannot be heard, and to put it back when the task ends
//!     (`toggle_full_screen`, decided in engine.rs)
//! The engine (Windows-MCP) is not asked for its keyboard tools at all
//! (policy.rs), so this is the one road a key press for Claude can take.
//!
//! What to press goes to the script through its standard input, a pipe only
//! ClaudeDo holds: not on its command line, not in its environment and not in
//! a file. The script presses nothing of a job until ClaudeDo sends it the
//! line GO, so a last look before a login is answered before the first key,
//! however busy this PC is. The script that typed a login is ended right
//! after it, so the login does not stay behind in a process that lives on.
//!
//! Since 0.5.1 nothing a program of this user can set decides what that
//! process loads (trust.rs, `for_typing`): Windows PowerShell is started
//! from the place Windows itself says its system folder is, it looks for its
//! modules in the module folder of Windows and no longer in the user's
//! Documents first, and a variable that loads code into the .NET Framework is
//! only there when the PC itself sets it for every user. Up to 0.5.0 a module
//! in the user's Documents with the right name was loaded into the process
//! that is handed the logins.
//!
//! One thing this program still does by itself, with SendInput: right after
//! the emergency stop it lets go of Ctrl, Shift, Alt, the Windows key and the
//! mouse buttons, when a process that was ended held one of them down
//! (`let_go`). Those are releases only, and only for what Windows reports as
//! down. Before it has text typed it asks Windows one more thing: whether
//! Caps Lock is on. No key press is read here and none is held back.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_CAPITAL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MBUTTON, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};

use crate::log;
use crate::trust;

// ---------------------------------------------------------------- the script

/// The script as this program was built with it. The copy on disk is only
/// run while it still reads the same.
const SCRIPT: &str = include_str!("../../engine/keys.ps1");
const SCRIPT_NAME: &str = "keys.ps1";
/// The pause after each character, in milliseconds, on top of the 30 or so
/// that SendKeys takes for a character by itself. A remote desktop loses
/// characters that come faster than its own keyboard would send them.
const PAUSE_MS: u32 = 10;
/// The line the script prints once it has a whole job. It then waits for
/// the line GO before its first key.
const READY: &str = "READY";
/// What lets the script go on to its first key.
const GO_LINE: &str = "GO\n";
/// The line the script prints when what it was given was not a job.
const BROKEN: &str = "BROKEN";
/// How long the script waits between GO and its first key when the key is
/// Esc, in milliseconds: the moment ClaudeDo needs to let go of the Esc key,
/// so that the press is not taken for the user's stop.
const HOLD_MS: u32 = 200;
/// Ctrl+Alt+Break in the spelling of SendKeys: the key combination the Remote
/// Desktop program of Windows has for going into and out of full screen.
/// Claude cannot ask for it: `spell` knows no key named break.
const FULL_SCREEN: &str = "^%{BREAK}";
/// The longest text one call types.
pub const MOST_TEXT: usize = 2000;
/// How often one call presses a key at the most.
pub const MOST_TIMES: u64 = 50;
/// Start a console program without a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Windows PowerShell, at the place where Windows itself keeps it. Not looked
/// up by name: a program of that name somewhere else is not run. Windows is
/// asked where its system folder is (trust.rs). Up to 0.5.0 the variable
/// SystemRoot said so, and any program of this user can set that one.
fn powershell() -> Option<PathBuf> {
    let path = trust::powershell_in(&trust::system_dir());
    path.is_file().then_some(path)
}

/// Does this text read as the script this program was built with? Only the
/// way a line ends may differ.
fn same_script(on_disk: &str) -> bool {
    let lines = |text: &str| text.replace("\r\n", "\n");
    lines(on_disk.trim_start_matches('\u{feff}')) == lines(SCRIPT)
}

/// Is the script for pressing keys in this folder, unchanged?
pub fn script_in(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join(SCRIPT_NAME)).is_ok_and(|on_disk| same_script(&on_disk))
}

/// Can keys be pressed on this PC: the script in this folder, and Windows PowerShell?
pub fn ready(folder: &Path) -> bool {
    script_in(folder) && powershell().is_some()
}

// ---------------------------------------------------------------- what may be pressed

/// Can this text be typed as it stands? Characters, line breaks and tabs can.
/// Anything else that is a key instead of a character (Esc and its kind) cannot.
pub fn typable(text: &str) -> Result<(), String> {
    let length = text.chars().count();
    if length == 0 {
        return Err("There is no text to type. To press a key such as Enter, use press_keys.".into());
    }
    if length > MOST_TEXT {
        return Err(format!("That is more than {MOST_TEXT} characters in one go. Type it in parts."));
    }
    if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err("The text holds something that is a key and not a character. Type text with type_text and press keys with press_keys.".into());
    }
    Ok(())
}

/// One key by its name, in the spelling of SendKeys.
fn key_name(name: &str) -> Option<String> {
    let fixed = match name {
        "enter" | "return" => "{ENTER}",
        "tab" => "{TAB}",
        "esc" | "escape" => "{ESC}",
        "space" | "spacebar" => " ",
        "backspace" => "{BACKSPACE}",
        "delete" | "del" => "{DELETE}",
        "insert" | "ins" => "{INSERT}",
        "home" => "{HOME}",
        "end" => "{END}",
        "pageup" | "pgup" => "{PGUP}",
        "pagedown" | "pgdn" => "{PGDN}",
        "up" => "{UP}",
        "down" => "{DOWN}",
        "left" => "{LEFT}",
        "right" => "{RIGHT}",
        "plus" => "{+}",
        "minus" => "-",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed.to_string());
    }
    if let Some(number) = name.strip_prefix('f').and_then(|number| number.parse::<u8>().ok()) {
        return (1..=16).contains(&number).then(|| format!("{{F{number}}}"));
    }
    let mut characters = name.chars();
    match (characters.next(), characters.next()) {
        (Some(one), None) if !one.is_control() && !one.is_whitespace() => Some(match one {
            // these mean something to SendKeys and go between braces
            '+' | '^' | '%' | '~' | '(' | ')' | '{' | '}' | '[' | ']' => format!("{{{one}}}"),
            _ => one.to_string(),
        }),
        _ => None,
    }
}

fn hold(held: &mut String, mark: char) {
    if !held.contains(mark) {
        held.push(mark);
    }
}

/// A key combination as Claude writes it ("ctrl+c", "enter", "alt+f4") in the
/// spelling of SendKeys ("^c", "{ENTER}", "%{F4}"), pressed `times` times.
/// An error is a sentence for Claude.
pub fn spell(keys: &str, times: u64) -> Result<String, String> {
    const HOW: &str = "Write one key, or keys to hold and then one key, joined by +: enter, ctrl+c, alt+f4, shift+tab. The plus key is written plus.";
    if !(1..=MOST_TIMES).contains(&times) {
        return Err(format!("times must be between 1 and {MOST_TIMES}."));
    }
    let mut held = String::new();
    let mut key: Option<String> = None;
    let mut windows = false;
    for part in keys.split('+').map(|part| part.trim().to_lowercase()) {
        match part.as_str() {
            "" => return Err(HOW.into()),
            "ctrl" | "control" => hold(&mut held, '^'),
            "alt" => hold(&mut held, '%'),
            "shift" => hold(&mut held, '+'),
            "win" | "windows" | "super" | "meta" | "cmd" => windows = true,
            name => {
                if key.is_some() {
                    return Err(format!("A combination ends in one key, and this one names two. {HOW}"));
                }
                let shown: String = name.chars().take(20).collect();
                key = Some(key_name(name).ok_or_else(|| format!("ClaudeDo knows no key named \"{shown}\". {HOW}"))?);
            }
        }
    }
    let one = if windows {
        if key.is_some() || !held.is_empty() {
            return Err("The Windows key cannot be held together with another key here. Press win on its own to open the Start menu and type what you look for.".into());
        }
        // SendKeys has no Windows key. Ctrl+Esc opens the Start menu just the same.
        "^{ESC}".to_string()
    } else {
        let key = key.ok_or_else(|| format!("That names keys to hold and no key to press. {HOW}"))?;
        format!("{held}{key}")
    };
    Ok(one.repeat(times as usize))
}

// ---------------------------------------------------------------- pressing

/// What pressing keys needs from the run it is done for.
pub struct Hands<'a> {
    /// ClaudeDo's engine folder: where keys.ps1 is.
    pub folder: &'a Path,
    /// The name tag of the run. Once it says no, not one more key goes out.
    pub alive: &'a AtomicBool,
    /// Puts a process inside the fence of the run, so that the emergency stop
    /// ends it together with everything else. False: it is not in there.
    pub fence: &'a dyn Fn(&Child) -> bool,
    /// The script of this run, once it has been started: it is kept for the
    /// whole run and ended with it (`Typist`).
    pub typist: &'a Mutex<Option<Typist>>,
}

/// How a job of pressing keys ended.
#[derive(Debug, PartialEq)]
pub enum Typed {
    /// Everything went out.
    All,
    /// The emergency stop came in the middle.
    Stopped,
    /// Windows did not take a key, after this many characters had gone out.
    Refused(usize),
    /// Nothing could be pressed at all. The sentence says why.
    Failed(String),
    /// Not one key went out: the last look before the first key said no
    /// (`Gate`).
    Withheld,
}

/// One more look, at the last moment before the first key.
///
/// The script says READY when it has the whole job, and then waits for the
/// line GO. With a gate, `pass` is asked at that word, once, and GO is only
/// sent when it says yes; when it says no, the script is ended and not one
/// key of the job went out. Since 0.5.0 that holds however long the look
/// takes and however busy this PC is: before, the script went on by itself
/// after a fixed hold, and a look that came late could come too late.
/// A login out of the vault or out of 1Password uses this to look once more
/// at where the keyboard is (vault.rs); Claude's own press of Esc uses it to
/// let go of the Esc key ClaudeDo listens for.
pub struct Gate<'a> {
    /// How long the script waits between GO and its first key, in
    /// milliseconds.
    pub hold_ms: u32,
    pub pass: &'a dyn Fn() -> bool,
}

/// How long Windows PowerShell gets to start the script, at the most.
const STARTING: Duration = Duration::from_secs(20);
/// The line the script prints once it is ready for its first job.
const WARM: &str = "WARM";
/// How much of what PowerShell complains about is kept for the log.
const MOST_COMPLAINED: usize = 4000;

/// Read a pipe to its end, as text whatever bytes it holds. Each line is
/// passed on the moment it is there, and nothing is kept.
fn pass_lines(pipe: impl Read, mut each: impl FnMut(&str)) {
    let mut pipe = BufReader::new(pipe);
    let mut line = Vec::new();
    loop {
        line.clear();
        match pipe.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => each(String::from_utf8_lossy(&line).trim().trim_start_matches('\u{feff}')),
        }
    }
}

/// How a job ended, by the last line the script printed for it, and whether
/// the script can be trusted with a next job. None: that line is not one of
/// them.
fn ending(line: &str) -> Option<(Typed, bool)> {
    if line == "EMPTY" {
        return Some((Typed::Failed("There was nothing to press.".into()), true));
    }
    if line == BROKEN {
        return Some((Typed::Failed("ClaudeDo and its script for pressing keys did not understand each other, so nothing was pressed. Try once more.".into()), false));
    }
    if line.strip_prefix("DONE:").is_some_and(|number| number.parse::<usize>().is_ok()) {
        return Some((Typed::All, true));
    }
    line.strip_prefix("FAILED:").and_then(|number| number.parse().ok()).map(|typed| (Typed::Refused(typed), true))
}

/// The job line for the script: what follows it is `what`, counted the way
/// the script counts characters (UTF-16, as .NET keeps text).
fn job_line(mode: &str, enter: bool, pause: u32, hold: u32, what: &str) -> String {
    format!("JOB {mode} {} {pause} {hold} {}\n", u8::from(enter), what.encode_utf16().count())
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// What Claude reads when the script took far too long with a job and was
/// ended. `went`: it had GO, so keys may have gone out; before GO the
/// script presses nothing.
fn too_long(went: bool) -> &'static str {
    if went {
        "Pressing the keys took far too long, so ClaudeDo ended it. Look at the screen to see what arrived."
    } else {
        "Pressing the keys took far too long to start, so ClaudeDo ended it and nothing was pressed. Try once more."
    }
}

/// The script for pressing keys, started once for a run and kept until the
/// run is over. Before 0.5.0 Windows PowerShell was started again for every
/// text and every key combination, and that start took longer than most of
/// the typing. The jobs reach it through its standard input, a pipe only
/// ClaudeDo holds; it is inside the fence of the run, so the emergency stop
/// ends it with everything else, and it is ended when the run ends.
pub struct Typist {
    child: Child,
    input: ChildStdin,
    /// What the script prints, line by line, as it prints it.
    said: mpsc::Receiver<String>,
    /// What Windows PowerShell complains about, for the log. Only the part
    /// of a job that typed no login ever goes there, and the script that
    /// typed a login is not used again.
    complained: Arc<Mutex<String>>,
    /// The script has said it is ready for its first job.
    warm: bool,
}

impl Drop for Typist {
    fn drop(&mut self) {
        end(&mut self.child);
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Typist {
    /// Start the script, and put it inside the fence of the run before it
    /// is given anything.
    fn start(hands: &Hands) -> Result<Typist, Typed> {
        let alive = || hands.alive.load(Ordering::SeqCst);
        let Some(powershell) = powershell() else {
            return Err(Typed::Failed("Windows PowerShell is not where Windows keeps it on this PC, so ClaudeDo cannot press keys.".into()));
        };
        let mut command = Command::new(powershell);
        command
            .args(["-NonInteractive", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(hands.folder.join(SCRIPT_NAME))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        // This process is handed the logins. What it loads is not left to a
        // variable any program of this user can set (since 0.5.1, trust.rs):
        // it looks for its commands in the module folder of Windows itself
        // and not in the user's Documents, and a profiler of the .NET
        // Framework that only this user's settings name is left out.
        for (name, change) in trust::typing_changes() {
            match change {
                trust::Change::Set(value) => command.env(name, value),
                trust::Change::Remove => command.env_remove(name),
            };
        }
        let started = command.spawn();
        let mut child = match started {
            Ok(child) => child,
            Err(error) => return Err(Typed::Failed(format!("Windows PowerShell could not be started, so nothing was pressed: {error}"))),
        };
        // It needs a moment to start; long before its first key it is
        // inside the fence, where the emergency stop ends it with the rest.
        if !(hands.fence)(&child) {
            end(&mut child);
            return Err(if alive() { Typed::Failed("ClaudeDo could not put the process that presses keys under the Esc stop, so nothing was pressed.".into()) } else { Typed::Stopped });
        }
        let Some(input) = child.stdin.take() else {
            end(&mut child);
            return Err(Typed::Failed("Windows PowerShell started without a line to give it the keys, so nothing was pressed.".into()));
        };
        // Both pipes are read on the side, so the script never waits for a reader.
        let (tell, said) = mpsc::channel::<String>();
        if let Some(pipe) = child.stdout.take() {
            std::thread::spawn(move || {
                pass_lines(pipe, |line| {
                    let _ = tell.send(line.to_string());
                })
            });
        }
        let complained = Arc::new(Mutex::new(String::new()));
        if let Some(pipe) = child.stderr.take() {
            let into = complained.clone();
            std::thread::spawn(move || {
                pass_lines(pipe, |line| {
                    let mut all = locked(&into);
                    if all.len() < MOST_COMPLAINED && !line.is_empty() {
                        all.push_str(line);
                        all.push('\n');
                    }
                })
            });
        }
        Ok(Typist { child, input, said, complained, warm: false })
    }

    /// Wait until the script says it is ready for its first job.
    fn warm_up(&mut self, alive: &dyn Fn() -> bool) -> Result<(), Typed> {
        let since = Instant::now();
        while !self.warm {
            match self.said.recv_timeout(Duration::from_millis(20)) {
                Ok(line) => self.warm = line == WARM,
                Err(mpsc::RecvTimeoutError::Timeout) if !alive() => return Err(Typed::Stopped),
                Err(mpsc::RecvTimeoutError::Timeout) if since.elapsed() < STARTING => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    log::line("keys: the script took too long to start and was ended");
                    return Err(Typed::Failed("Windows PowerShell took far too long to start ClaudeDo's script for pressing keys, so nothing was pressed.".into()));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if !alive() {
                        return Err(Typed::Stopped);
                    }
                    let why = locked(&self.complained).lines().map(str::trim).find(|line| !line.is_empty()).map(|line| format!(": {}", line.chars().take(200).collect::<String>())).unwrap_or_default();
                    log::line(&format!("keys: the script ended before its first job{why}"));
                    return Err(Typed::Failed("Windows PowerShell did not run ClaudeDo's script for pressing keys, so nothing was pressed. The log in ClaudeDo's folder says more.".into()));
                }
            }
        }
        Ok(())
    }

    /// Is the script still running? It can have ended by itself between two
    /// jobs; then a new one is started before the next.
    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Send the script the line that lets it press.
    fn go(&mut self) -> bool {
        self.input.write_all(GO_LINE.as_bytes()).and_then(|()| self.input.flush()).is_ok()
    }

    /// One job: hand it to the script and wait for its end. The second half
    /// of the answer: the script can stay for the next job.
    fn job(&mut self, alive: &dyn Fn() -> bool, mode: &str, what: &str, enter: bool, secret: bool, gate: Option<&Gate>) -> (Typed, bool) {
        // nothing of an earlier job is still to be read
        while self.said.try_recv().is_ok() {}
        let complained_from = locked(&self.complained).len();
        let hold = gate.map_or(0, |gate| gate.hold_ms);
        let line = job_line(mode, enter, PAUSE_MS, hold, what);
        // Without a last look GO goes along with the job. With one, it waits
        // until the script has the job and the look has said yes.
        let sent = self
            .input
            .write_all(line.as_bytes())
            .and_then(|()| self.input.write_all(what.as_bytes()))
            .and_then(|()| if gate.is_none() { self.input.write_all(GO_LINE.as_bytes()) } else { Ok(()) })
            .and_then(|()| self.input.flush());
        if let Err(error) = sent {
            if !alive() {
                return (Typed::Stopped, false);
            }
            log::line(&format!("keys: the job did not reach the script: {}", error.kind()));
            return (Typed::Failed("ClaudeDo's script for pressing keys did not take the job, so nothing was pressed. Try once more.".into()), false);
        }
        let since = Instant::now();
        let limit = Duration::from_secs(20) + Duration::from_millis(300) * what.chars().count() as u32;
        // the look that is still to be taken, and whether GO has gone out
        let mut gate = gate;
        let mut went = gate.is_none();
        let mut heard: Vec<String> = Vec::new();
        loop {
            // a moment for what the script prints, and then all of it
            let mut gone = false;
            match self.said.recv_timeout(Duration::from_millis(5)) {
                Ok(line) => heard.push(line),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => gone = true,
            }
            while !gone {
                match self.said.try_recv() {
                    Ok(line) => heard.push(line),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => gone = true,
                }
            }
            if !went && heard.iter().any(|line| line == READY) {
                // The script has the job and waits for GO: not one key has
                // gone out, and none goes out until the look says yes.
                if let Some(asked) = gate.take() {
                    if !alive() {
                        end(&mut self.child);
                        return (Typed::Stopped, false);
                    }
                    if !(asked.pass)() {
                        end(&mut self.child);
                        return (if alive() { Typed::Withheld } else { Typed::Stopped }, false);
                    }
                }
                if !alive() {
                    end(&mut self.child);
                    return (Typed::Stopped, false);
                }
                if !self.go() {
                    // it never had GO, so it pressed nothing
                    end(&mut self.child);
                    if !alive() {
                        return (Typed::Stopped, false);
                    }
                    return (self.lost(complained_from, secret, false), false);
                }
                went = true;
            }
            if let Some((typed, keep)) = heard.iter().find_map(|line| ending(line)) {
                if !alive() {
                    return (Typed::Stopped, false);
                }
                return (typed, keep);
            }
            if gone {
                end(&mut self.child);
                if !alive() {
                    return (Typed::Stopped, false);
                }
                return (self.lost(complained_from, secret, went), false);
            }
            if !alive() {
                end(&mut self.child);
                return (Typed::Stopped, false);
            }
            if since.elapsed() >= limit {
                end(&mut self.child);
                log::line(if went { "keys: the script took too long and was ended" } else { "keys: the script took too long before the first key and was ended" });
                return (Typed::Failed(too_long(went).into()), false);
            }
        }
    }

    /// The script ended by itself in the middle of a job. `went`: it had
    /// GO, so keys may have gone out.
    fn lost(&self, complained_from: usize, secret: bool, went: bool) -> Typed {
        let complained = locked(&self.complained);
        let why = if secret { String::new() } else { complained.get(complained_from..).unwrap_or("").lines().map(str::trim).find(|line| !line.is_empty()).map(|line| format!(": {}", line.chars().take(200).collect::<String>())).unwrap_or_default() };
        if went {
            log::line(&format!("keys: the script ended in the middle of a job{why}"));
            Typed::Failed("Windows PowerShell stopped running ClaudeDo's script for pressing keys. Look at the screen to see what arrived. The log in ClaudeDo's folder says more.".into())
        } else {
            log::line(&format!("keys: the script ended before the first key of a job{why}"));
            Typed::Failed("Windows PowerShell stopped running ClaudeDo's script for pressing keys before its first key, so nothing was pressed. Try once more.".into())
        }
    }
}

/// Start the script for this run when it is not there yet, without waiting
/// for it: the first text then needs no wait for Windows PowerShell. Nothing
/// is pressed here.
pub fn warm(hands: &Hands) {
    if !hands.alive.load(Ordering::SeqCst) || !script_in(hands.folder) {
        return;
    }
    let mut slot = locked(hands.typist);
    if slot.is_none() {
        match Typist::start(hands) {
            Ok(typist) => *slot = Some(typist),
            Err(Typed::Stopped) => {}
            Err(_) => log::line("keys: the script could not be started ahead"),
        }
    }
}

/// Hand one job to the script of this run, starting it first when it is
/// not there yet, and wait for its end. `what` goes to it through its
/// standard input and nowhere else. `secret`: it is a login, so nothing the
/// script or PowerShell says about it is written to the log, and the script
/// is ended after it. `gate`: asked once, when the script has the job and
/// waits; it presses only after a yes, and is ended without a key on a no.
fn run(hands: &Hands, mode: &str, what: &str, enter: bool, secret: bool, gate: Option<&Gate>) -> Typed {
    let alive = || hands.alive.load(Ordering::SeqCst);
    if !alive() {
        return Typed::Stopped;
    }
    if !script_in(hands.folder) {
        return Typed::Failed("ClaudeDo's script for pressing keys (keys.ps1 in its engine folder) is missing or was changed, so nothing was pressed. Installing ClaudeDo again puts it back.".into());
    }
    let mut slot = locked(hands.typist);
    if slot.as_mut().is_some_and(|typist| !typist.running()) {
        // it ended by itself since its last job: nothing was handed to it yet
        log::line("keys: the script of this run had ended by itself, a new one is started");
        *slot = None;
    }
    if slot.is_none() {
        match Typist::start(hands) {
            Ok(typist) => *slot = Some(typist),
            Err(typed) => return typed,
        }
    }
    let Some(typist) = slot.as_mut() else { return Typed::Stopped };
    if let Err(typed) = typist.warm_up(&alive) {
        *slot = None;
        return typed;
    }
    let (typed, keep) = typist.job(&alive, mode, what, enter, secret, gate);
    if !keep || secret {
        // Ended, no longer to be trusted with a next job, or it typed a login:
        // a login does not stay behind in a script that lives on, so that
        // script is ended here.
        *slot = None;
        // A fresh one is started for what comes next, without waiting for it.
        if secret && keep && alive() {
            if let Ok(fresh) = Typist::start(hands) {
                *slot = Some(fresh);
            }
        }
    }
    typed
}

const CAPS_LOCK: &str = "Caps Lock is on, so every letter would arrive in the other case. Nothing was typed. ClaudeDo cannot switch Caps Lock off: say in your report that the user has to.";

/// Is Caps Lock on? Asked on a thread of its own: Windows gives a new thread
/// the state the keyboard has at that moment.
fn caps_lock_is_on() -> bool {
    std::thread::spawn(|| (unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1) == 1).join().unwrap_or(false)
}

/// Type text into whatever has the keyboard, one character at a time, and
/// press Enter after it when asked. `secret`: it comes out of the vault.
/// The emergency stop ends the typing in the middle of the text.
///
/// With Caps Lock on nothing is typed: SendKeys presses the key a letter is
/// on, so every letter would arrive in the other case and a password would
/// be wrong.
pub fn type_text(hands: &Hands, text: &str, enter: bool, secret: bool) -> Typed {
    if caps_lock_is_on() {
        return Typed::Failed(CAPS_LOCK.into());
    }
    run(hands, "text", text, enter, secret, None)
}

/// Type a user name or a password out of the vault or out of 1Password, and
/// press Enter after it when asked. Like `type_text`, with one difference: at the last moment
/// before the first key the gate is asked whether the keyboard is still where
/// this login may be typed, and when it is not, not one key goes out.
pub fn type_guarded(hands: &Hands, text: &str, enter: bool, gate: &Gate) -> Typed {
    if caps_lock_is_on() {
        return Typed::Failed(CAPS_LOCK.into());
    }
    run(hands, "text", text, enter, true, Some(gate))
}

/// Press one key or key combination, in the spelling `spell` gives. `ready`
/// is given when the key is Esc itself: it is called just before the press,
/// and lets go of the Esc key ClaudeDo listens for.
pub fn press(hands: &Hands, spelled: &str, ready: Option<&dyn Fn()>) -> Typed {
    match ready {
        Some(ready) => {
            let pass = || {
                ready();
                true
            };
            run(hands, "keys", spelled, false, false, Some(&Gate { hold_ms: HOLD_MS, pass: &pass }))
        }
        None => run(hands, "keys", spelled, false, false, None),
    }
}

/// Press Ctrl+Alt+Break: a Remote Desktop session that has the keyboard goes
/// out of full screen, or back into it. This is ClaudeDo's own press, never
/// Claude's; engine.rs decides when, and looks afterwards whether it helped.
pub fn toggle_full_screen(hands: &Hands) -> Typed {
    run(hands, "keys", FULL_SCREEN, false, false, None)
}

// ---------------------------------------------------------------- letting go after a stop

/// The keys that change what every other key means, and whether a keyboard
/// reports them with its "extended" mark.
const HOLDERS: [(VIRTUAL_KEY, bool); 8] = [
    (VK_LSHIFT, false),
    (VK_RSHIFT, false),
    (VK_LCONTROL, false),
    (VK_RCONTROL, true),
    (VK_LMENU, false),
    (VK_RMENU, true),
    (VK_LWIN, true),
    (VK_RWIN, true),
];

const BUTTONS: [(VIRTUAL_KEY, MOUSE_EVENT_FLAGS); 3] = [(VK_LBUTTON, MOUSEEVENTF_LEFTUP), (VK_RBUTTON, MOUSEEVENTF_RIGHTUP), (VK_MBUTTON, MOUSEEVENTF_MIDDLEUP)];

fn key(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn button(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// Let go of what is still held down. The emergency stop ends what works for
/// Claude at once, also when that is halfway a key combination or a drag;
/// without this a Ctrl that was down would stay down and turn the user's next
/// key into a command. Only keys that Windows reports as down get a release,
/// and a release of a key the user really holds does no harm.
pub fn let_go() -> usize {
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
    let mut releases: Vec<INPUT> = Vec::new();
    for (holder, extended) in HOLDERS {
        if down(holder) {
            let flags = if extended { KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY } else { KEYEVENTF_KEYUP };
            releases.push(key(holder, flags));
        }
    }
    for (pressed, release) in BUTTONS {
        if down(pressed) {
            releases.push(button(release));
        }
    }
    if !releases.is_empty() {
        unsafe {
            SendInput(&releases, std::mem::size_of::<INPUT>() as i32);
        }
    }
    releases.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_spelled_for_sendkeys() {
        assert_eq!(spell("enter", 1), Ok("{ENTER}".to_string()));
        assert_eq!(spell("ctrl+c", 1), Ok("^c".to_string()));
        assert_eq!(spell(" Ctrl + Shift + Esc ", 1), Ok("^+{ESC}".to_string()));
        assert_eq!(spell("alt+f4", 1), Ok("%{F4}".to_string()));
        assert_eq!(spell("shift+tab", 2), Ok("+{TAB}+{TAB}".to_string()));
        assert_eq!(spell("down", 3), Ok("{DOWN}{DOWN}{DOWN}".to_string()));
        assert_eq!(spell("ctrl+space", 1), Ok("^ ".to_string()));
        assert_eq!(spell("ctrl+plus", 1), Ok("^{+}".to_string()));
        assert_eq!(spell("ctrl+minus", 1), Ok("^-".to_string()));
        assert_eq!(spell("f", 1), Ok("f".to_string()));
        assert_eq!(spell("F12", 1), Ok("{F12}".to_string()));
        assert_eq!(spell("ctrl+ctrl+a", 1), Ok("^a".to_string()));
    }

    #[test]
    fn a_letter_is_pressed_without_shift() {
        // to SendKeys a capital letter means Shift and that letter
        assert_eq!(spell("ctrl+C", 1), Ok("^c".to_string()));
        assert_eq!(spell("shift+a", 1), Ok("+a".to_string()));
    }

    #[test]
    fn characters_sendkeys_reads_as_commands_go_between_braces() {
        for one in ['^', '%', '~', '(', ')', '{', '}', '[', ']'] {
            assert_eq!(spell(&one.to_string(), 1), Ok(format!("{{{one}}}")));
        }
        assert_eq!(spell("ctrl+/", 1), Ok("^/".to_string()));
    }

    #[test]
    fn the_windows_key_opens_the_start_menu_and_nothing_more() {
        assert_eq!(spell("win", 1), Ok("^{ESC}".to_string()));
        assert_eq!(spell("Windows", 1), Ok("^{ESC}".to_string()));
        assert!(spell("win+r", 1).is_err());
        assert!(spell("ctrl+win", 1).is_err());
    }

    #[test]
    fn what_is_no_key_is_refused() {
        for keys in ["", "ctrl", "ctrl+", "ctrl++", "a+b", "f17", "f0", "hello", "ctrl+enter+tab", "ctrl+\u{1b}", "+"] {
            assert!(spell(keys, 1).is_err(), "{keys:?} must be refused");
        }
        assert!(spell("enter", 0).is_err());
        assert!(spell("enter", MOST_TIMES + 1).is_err());
        assert!(spell("enter", MOST_TIMES).is_ok());
    }

    #[test]
    fn the_full_screen_key_is_claudedos_own() {
        // Ctrl (^) and Alt (%) held, then the Break key, once
        assert_eq!(FULL_SCREEN, "^%{BREAK}");
        // Claude cannot ask for it, under any name
        for keys in ["ctrl+alt+break", "ctrl+alt+pause", "break", "ctrl+break", "ctrl+alt+cancel"] {
            assert!(spell(keys, 1).is_err(), "{keys:?} must be refused");
        }
    }

    #[test]
    fn text_is_characters_line_breaks_and_tabs() {
        assert_eq!(typable("sudo systemctl status nginx | grep 'active'"), Ok(()));
        assert_eq!(typable("one\r\ntwo\tthree é€ ^~\"'"), Ok(()));
        assert!(typable("").is_err());
        assert!(typable("esc\u{1b}").is_err());
        assert!(typable("nul\u{0}").is_err());
        assert!(typable(&"a".repeat(MOST_TEXT)).is_ok());
        assert!(typable(&"a".repeat(MOST_TEXT + 1)).is_err());
    }

    #[test]
    fn a_job_that_takes_far_too_long_says_whether_keys_can_have_gone_out() {
        assert!(too_long(true).contains("Look at the screen"));
        assert!(too_long(false).contains("nothing was pressed"));
        assert!(!too_long(false).contains("arrived"));
    }

    #[test]
    fn the_script_is_plain_and_reads_nothing_but_its_input() {
        // Windows PowerShell reads a script without a mark as the old code page: plain characters only
        assert!(SCRIPT.is_ascii());
        assert!(!SCRIPT.contains('`'));
        // what to press comes through its standard input, as UTF-8, and nowhere else
        assert!(SCRIPT.contains("[Console]::OpenStandardInput()"));
        assert!(SCRIPT.contains("System.Text.UTF8Encoding"));
        assert!(!SCRIPT.contains("GetEnvironmentVariable"));
        assert!(SCRIPT.contains("Add-Type -AssemblyName System.Windows.Forms"));
        assert!(SCRIPT.contains("[System.Windows.Forms.SendKeys]::SendWait("));
        // it says when it is ready and when its first key is about to go out, in the words this program listens for
        assert!(SCRIPT.contains(&format!("Say '{WARM}'")));
        assert!(SCRIPT.contains(&format!("Say '{READY}'")));
        assert!(SCRIPT.contains("Say 'EMPTY'"));
        // nothing is compiled, nothing is run from what it reads, nothing is read from a file
        for word in ["DllImport", "TypeDefinition", "$input", "Get-Content", "ReadAllText", "Invoke-Expression", "iex ", "FromBase64String", "EncodedCommand", "ScriptBlock", "Invoke-Command", "Start-Process"] {
            assert!(!SCRIPT.contains(word), "{word} does not belong in the script");
        }
    }

    #[test]
    fn a_job_is_one_line_and_its_characters() {
        assert_eq!(job_line("text", true, 10, 0, "abc"), "JOB text 1 10 0 3\n");
        assert_eq!(job_line("keys", false, 10, 200, "{ESC}"), "JOB keys 0 10 200 5\n");
        // counted the way .NET counts: a character outside the first plane is two
        assert_eq!(job_line("text", false, 10, 0, "é€"), "JOB text 0 10 0 2\n");
        assert_eq!(job_line("text", false, 10, 0, "a\u{1F600}"), "JOB text 0 10 0 3\n");
        // line breaks are part of the characters, not the end of the job
        assert_eq!(job_line("text", false, 10, 0, "one\r\ntwo"), "JOB text 0 10 0 8\n");
        // the script reads the same six parts
        assert!(SCRIPT.contains("$parts.Length -ne 6 -or $parts[0] -ne 'JOB'"));
    }

    #[test]
    fn only_the_script_it_was_built_with_is_run() {
        let unix = SCRIPT.replace("\r\n", "\n");
        assert!(same_script(&unix));
        assert!(same_script(&unix.replace('\n', "\r\n")));
        assert!(same_script(&format!("\u{feff}{unix}")));
        assert!(!same_script(&format!("{unix}exit 9\n")));
        assert!(!same_script(""));
    }

    #[test]
    fn not_one_key_goes_out_before_go() {
        // the script waits for GO after READY, and for nothing else
        let ready = SCRIPT.find("Say 'READY'").unwrap();
        let wait = SCRIPT.find("$go = $reader.ReadLine()").unwrap();
        let first_key = SCRIPT.find("[System.Windows.Forms.SendKeys]::SendWait($keys)").unwrap();
        let loop_start = SCRIPT.find("while ($true)").unwrap();
        assert!(loop_start < ready && ready < wait && wait < first_key);
        assert!(SCRIPT.contains("if ($go -ne 'GO')"));
        // the hold comes after GO, and the empty job is only said after GO too
        let hold = SCRIPT.find("if ($hold -gt 0)").unwrap();
        let empty = SCRIPT.rfind("Say 'EMPTY'").unwrap();
        assert!(wait < hold && hold < first_key && wait < empty);
        assert_eq!(GO_LINE, "GO\n");
    }

    #[test]
    fn the_script_says_how_a_job_ended() {
        assert_eq!(ending("DONE:12"), Some((Typed::All, true)));
        assert_eq!(ending("DONE:0"), Some((Typed::All, true)));
        assert_eq!(ending("FAILED:3"), Some((Typed::Refused(3), true)));
        assert_eq!(ending("EMPTY"), Some((Typed::Failed("There was nothing to press.".into()), true)));
        // a script that did not understand its job is not given another
        assert!(matches!(ending("BROKEN"), Some((Typed::Failed(_), false))));
        for line in ["READY", "WARM", "GO", "", "DONE:", "DONE:x", "FAILED:", "noise", "done:3", "broken"] {
            assert_eq!(ending(line), None, "{line:?}");
        }
        // what the script prints for those
        for word in ["DONE:$typed", "FAILED:$typed", "'DONE:1'", "'FAILED:0'", "Say 'BROKEN'"] {
            assert!(SCRIPT.contains(word), "{word}");
        }
    }
}
