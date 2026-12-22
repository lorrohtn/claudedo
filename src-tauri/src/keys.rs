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
//!
//! On macOS there is no script: keys are pressed right here, in this
//! process, with Quartz events (CGEvent). Text goes out one character at a
//! time as the character itself (CGEventKeyboardSetUnicodeString), so the
//! keyboard layout, dead keys and Caps Lock change nothing; a line break is
//! the Return key and a tab the Tab key. A key combination is its modifier
//! keys pressed, the key, and the modifier keys let go again. The run's name
//! tag is looked at before every character and every combination. macOS
//! only lets a program press keys once the user has allowed it under
//! Privacy & Security, Accessibility; until then nothing is pressed and
//! Claude is told so.

#[cfg(windows)]
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;
use std::process::Child;
#[cfg(windows)]
use std::process::{ChildStdin, Command, Stdio};
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
#[cfg(windows)]
use std::sync::{mpsc, Arc};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_CAPITAL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MBUTTON, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};

#[cfg(windows)]
use crate::log;
#[cfg(windows)]
use crate::trust;

// ---------------------------------------------------------------- the script

/// The script as this program was built with it. The copy on disk is only
/// run while it still reads the same.
#[cfg(windows)]
const SCRIPT: &str = include_str!("../../engine/keys.ps1");
#[cfg(windows)]
const SCRIPT_NAME: &str = "keys.ps1";
/// The pause after each character, in milliseconds, on top of the 30 or so
/// that SendKeys takes for a character by itself. A remote desktop loses
/// characters that come faster than its own keyboard would send them.
#[cfg(windows)]
const PAUSE_MS: u32 = 10;
/// The line the script prints once it has a whole job. It then waits for
/// the line GO before its first key.
#[cfg(windows)]
const READY: &str = "READY";
/// What lets the script go on to its first key.
#[cfg(windows)]
const GO_LINE: &str = "GO\n";
/// The line the script prints when what it was given was not a job.
#[cfg(windows)]
const BROKEN: &str = "BROKEN";
/// How long the script waits between GO and its first key when the key is
/// Esc, in milliseconds: the moment ClaudeDo needs to let go of the Esc key,
/// so that the press is not taken for the user's stop.
#[cfg(windows)]
const HOLD_MS: u32 = 200;
/// Ctrl+Alt+Break in the spelling of SendKeys: the key combination the Remote
/// Desktop program of Windows has for going into and out of full screen.
/// Claude cannot ask for it: `spell` knows no key named break.
#[cfg(windows)]
const FULL_SCREEN: &str = "^%{BREAK}";
/// The longest text one call types.
pub const MOST_TEXT: usize = 2000;
/// How often one call presses a key at the most.
pub const MOST_TIMES: u64 = 50;
/// Start a console program without a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Windows PowerShell, at the place where Windows itself keeps it. Not looked
/// up by name: a program of that name somewhere else is not run. Windows is
/// asked where its system folder is (trust.rs). Up to 0.5.0 the variable
/// SystemRoot said so, and any program of this user can set that one.
#[cfg(windows)]
fn powershell() -> Option<PathBuf> {
    let path = trust::powershell_in(&trust::system_dir());
    path.is_file().then_some(path)
}

/// Does this text read as the script this program was built with? Only the
/// way a line ends may differ.
#[cfg(windows)]
fn same_script(on_disk: &str) -> bool {
    let lines = |text: &str| text.replace("\r\n", "\n");
    lines(on_disk.trim_start_matches('\u{feff}')) == lines(SCRIPT)
}

/// Is the script for pressing keys in this folder, unchanged?
#[cfg(windows)]
pub fn script_in(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join(SCRIPT_NAME)).is_ok_and(|on_disk| same_script(&on_disk))
}

/// Can keys be pressed on this PC: the script in this folder, and Windows PowerShell?
#[cfg(windows)]
pub fn ready(folder: &Path) -> bool {
    script_in(folder) && powershell().is_some()
}

/// On a Mac keys are pressed by this program itself: there is no script to
/// look for, so there is always one.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
pub fn script_in(_folder: &Path) -> bool {
    true
}

/// On a Mac keys can be pressed whenever macOS lets ClaudeDo (Accessibility).
/// Whether it does is asked at each press, so that the answer Claude gets
/// says what the user has to do; here it is always yes.
#[cfg(target_os = "macos")]
pub fn ready(_folder: &Path) -> bool {
    true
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
#[cfg(windows)]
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

#[cfg(windows)]
fn hold(held: &mut String, mark: char) {
    if !held.contains(mark) {
        held.push(mark);
    }
}

/// A key combination as Claude writes it ("ctrl+c", "enter", "alt+f4") in the
/// spelling of SendKeys ("^c", "{ENTER}", "%{F4}"), pressed `times` times.
/// An error is a sentence for Claude.
#[cfg(windows)]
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

/// A key combination as Claude writes it ("ctrl+c", "enter", "cmd+shift+4")
/// in the spelling `press` reads on a Mac: the keys to hold in a fixed order
/// and the key itself, joined by + ("ctrl+c", "enter", "shift+cmd+4"), once
/// for each of the `times` presses, with a space between. An error is a
/// sentence for Claude.
///
/// Cmd is written cmd, command, meta, super, win or windows. On its own it
/// opens Spotlight (Cmd+Space), the way the Windows key on its own opens the
/// Start menu.
#[cfg(target_os = "macos")]
pub fn spell(keys: &str, times: u64) -> Result<String, String> {
    const HOW: &str = "Write one key, or keys to hold and then one key, joined by +: enter, cmd+c, cmd+shift+4, alt+f4, shift+tab. The plus key is written plus.";
    if !(1..=MOST_TIMES).contains(&times) {
        return Err(format!("times must be between 1 and {MOST_TIMES}."));
    }
    let mut held = 0u8;
    let mut key: Option<String> = None;
    for part in keys.split('+').map(|part| part.trim().to_lowercase()) {
        match part.as_str() {
            "" => return Err(HOW.into()),
            "ctrl" | "control" => held |= mac::CTRL,
            "alt" | "option" | "opt" => held |= mac::ALT,
            "shift" => held |= mac::SHIFT,
            "win" | "windows" | "super" | "meta" | "cmd" | "command" => held |= mac::CMD,
            name => {
                if key.is_some() {
                    return Err(format!("A combination ends in one key, and this one names two. {HOW}"));
                }
                let shown: String = name.chars().take(20).collect();
                let Some(found) = mac::key(name) else {
                    return Err(format!("ClaudeDo knows no key named \"{shown}\". {HOW}"));
                };
                key = Some(found.name);
            }
        }
    }
    let one = match key {
        Some(key) => {
            // a character with Ctrl, Option or Cmd needs a key of its own on the keyboard
            if held & !mac::SHIFT != 0 && mac::key(&key).is_some_and(|found| found.code.is_none()) {
                return Err(format!("On a Mac \"{key}\" cannot be held together with Ctrl, Option or Cmd. {HOW}"));
            }
            mac::spelled(held, &key)
        }
        // Cmd on its own: Spotlight, as the Windows key on its own opens Start
        None if held == mac::CMD => mac::spelled(mac::CMD, "space"),
        None => return Err(format!("That names keys to hold and no key to press. {HOW}")),
    };
    Ok(vec![one; times as usize].join(" "))
}

// ---------------------------------------------------------------- pressing

/// What pressing keys needs from the run it is done for.
pub struct Hands<'a> {
    /// ClaudeDo's engine folder: where keys.ps1 is. (Not needed on a Mac.)
    #[cfg_attr(not(windows), allow(dead_code))]
    pub folder: &'a Path,
    /// The name tag of the run. Once it says no, not one more key goes out.
    pub alive: &'a AtomicBool,
    /// Puts a process inside the fence of the run, so that the emergency stop
    /// ends it together with everything else. False: it is not in there.
    /// (A Mac presses keys in this process and starts none.)
    #[cfg_attr(not(windows), allow(dead_code))]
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
    /// milliseconds. (On a Mac the keys are pressed right after `pass` says
    /// yes, in this process, so there is no script to hold.)
    #[cfg_attr(not(windows), allow(dead_code))]
    pub hold_ms: u32,
    pub pass: &'a dyn Fn() -> bool,
}

/// How long Windows PowerShell gets to start the script, at the most.
#[cfg(windows)]
const STARTING: Duration = Duration::from_secs(20);
/// The line the script prints once it is ready for its first job.
#[cfg(windows)]
const WARM: &str = "WARM";
/// How much of what PowerShell complains about is kept for the log.
#[cfg(windows)]
const MOST_COMPLAINED: usize = 4000;
/// Read a pipe to its end, as text whatever bytes it holds. Each line is
/// passed on the moment it is there, and nothing is kept.
#[cfg(windows)]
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
#[cfg(windows)]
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
#[cfg(windows)]
fn job_line(mode: &str, enter: bool, pause: u32, hold: u32, what: &str) -> String {
    format!("JOB {mode} {} {pause} {hold} {}\n", u8::from(enter), what.encode_utf16().count())
}

#[cfg(windows)]
fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// What Claude reads when the script took far too long with a job and was
/// ended. `went`: it had GO, so keys may have gone out; before GO the
/// script presses nothing.
#[cfg(any(windows, test))]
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
#[cfg(windows)]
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

/// On a Mac the keys are pressed in this process: there is no script to keep
/// for a run. This stands in its place, so the engine is the same on both.
#[cfg(not(windows))]
pub struct Typist;

#[cfg(windows)]
impl Drop for Typist {
    fn drop(&mut self) {
        end(&mut self.child);
    }
}

#[cfg(windows)]
fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(windows)]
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
#[cfg(windows)]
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

/// Nothing has to be started ahead on a Mac.
#[cfg(not(windows))]
pub fn warm(hands: &Hands) {
    let _ = hands.typist;
}

/// Hand one job to the script of this run, starting it first when it is
/// not there yet, and wait for its end. `what` goes to it through its
/// standard input and nowhere else. `secret`: it is a login, so nothing the
/// script or PowerShell says about it is written to the log, and the script
/// is ended after it. `gate`: asked once, when the script has the job and
/// waits; it presses only after a yes, and is ended without a key on a no.
#[cfg(windows)]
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

#[cfg(windows)]
const CAPS_LOCK: &str = "Caps Lock is on, so every letter would arrive in the other case. Nothing was typed. ClaudeDo cannot switch Caps Lock off: say in your report that the user has to.";

/// Is Caps Lock on? Asked on a thread of its own: Windows gives a new thread
/// the state the keyboard has at that moment.
#[cfg(windows)]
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
#[cfg(windows)]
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
#[cfg(windows)]
pub fn type_guarded(hands: &Hands, text: &str, enter: bool, gate: &Gate) -> Typed {
    if caps_lock_is_on() {
        return Typed::Failed(CAPS_LOCK.into());
    }
    run(hands, "text", text, enter, true, Some(gate))
}

/// Press one key or key combination, in the spelling `spell` gives. `ready`
/// is given when the key is Esc itself: it is called just before the press,
/// and lets go of the Esc key ClaudeDo listens for.
#[cfg(windows)]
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
#[cfg(windows)]
pub fn toggle_full_screen(hands: &Hands) -> Typed {
    run(hands, "keys", FULL_SCREEN, false, false, None)
}

// ---------------------------------------------------------------- letting go after a stop

/// The keys that change what every other key means, and whether a keyboard
/// reports them with its "extended" mark.
#[cfg(windows)]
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

#[cfg(windows)]
const BUTTONS: [(VIRTUAL_KEY, MOUSE_EVENT_FLAGS); 3] = [(VK_LBUTTON, MOUSEEVENTF_LEFTUP), (VK_RBUTTON, MOUSEEVENTF_RIGHTUP), (VK_MBUTTON, MOUSEEVENTF_MIDDLEUP)];

#[cfg(windows)]
fn key(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

#[cfg(windows)]
fn button(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// Let go of what is still held down. The emergency stop ends what works for
/// Claude at once, also when that is halfway a key combination or a drag;
/// without this a Ctrl that was down would stay down and turn the user's next
/// key into a command. Only keys that Windows reports as down get a release,
/// and a release of a key the user really holds does no harm.
#[cfg(windows)]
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

// ---------------------------------------------------------------- the Mac

/// What Claude is told when macOS does not let ClaudeDo press keys.
#[cfg(target_os = "macos")]
const NOT_ALLOWED: &str = "macOS does not let ClaudeDo press keys yet, so nothing was pressed. The user has to allow ClaudeDo in System Settings → Privacy & Security → Accessibility (switch ClaudeDo on there, or add it with +), and then try again. Say so in your report.";

/// Type text into whatever has the keyboard, one character at a time, and
/// press Enter after it when asked. `secret`: it comes out of the vault; on
/// a Mac nothing about the text is written anywhere in any case. The
/// emergency stop ends the typing in the middle of the text.
///
/// Caps Lock changes nothing here: each character goes out as itself.
#[cfg(target_os = "macos")]
pub fn type_text(hands: &Hands, text: &str, enter: bool, secret: bool) -> Typed {
    let _ = secret;
    mac::type_out(hands, text, enter, None)
}

/// Type a user name or a password out of the vault or out of 1Password, and
/// press Enter after it when asked. Like `type_text`, with one difference:
/// right before the first key the gate is asked whether the keyboard is
/// still where this login may be typed, and when it is not, not one key
/// goes out.
#[cfg(target_os = "macos")]
pub fn type_guarded(hands: &Hands, text: &str, enter: bool, gate: &Gate) -> Typed {
    mac::type_out(hands, text, enter, Some(gate))
}

/// Press one key or key combination, in the spelling `spell` gives. `ready`
/// is given when the key is Esc itself: it is called just before each of the
/// `times` presses, and lets go of the Esc key ClaudeDo listens for.
#[cfg(target_os = "macos")]
pub fn press(hands: &Hands, spelled: &str, ready: Option<&dyn Fn()>) -> Typed {
    mac::press(hands, spelled, ready)
}

/// Ctrl+Alt+Break is the key combination of the Remote Desktop program of
/// Windows. A Mac has none like it that ClaudeDo can count on, so here
/// nothing is pressed, and engine.rs hears that the press did not go out.
#[cfg(target_os = "macos")]
pub fn toggle_full_screen(hands: &Hands) -> Typed {
    let _ = hands;
    Typed::Failed("On a Mac ClaudeDo does not take Remote Desktop out of full screen, so nothing was pressed.".into())
}

/// Let go of what is still held down after the emergency stop: Shift,
/// Control, Option and Cmd (left and right), and the mouse buttons. Only what
/// macOS reports as down gets a release, and a release of a key the user
/// really holds does no harm. Says how many releases went out.
#[cfg(target_os = "macos")]
pub fn let_go() -> usize {
    mac::let_go()
}

/// Pressing keys on a Mac, with Quartz events.
#[cfg(target_os = "macos")]
mod mac {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGKeyCode, CGMouseButton};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    use super::{Gate, Hands, Typed, NOT_ALLOWED};
    use crate::log;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        /// Has the user allowed this program under Privacy & Security, Accessibility?
        fn AXIsProcessTrusted() -> bool;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(state: CGEventSourceStateID, key: CGKeyCode) -> bool;
        fn CGEventSourceButtonState(state: CGEventSourceStateID, button: CGMouseButton) -> bool;
    }

    /// The keys that can be held, as bits.
    pub const CTRL: u8 = 1;
    pub const ALT: u8 = 2;
    pub const SHIFT: u8 = 4;
    pub const CMD: u8 = 8;

    /// The keys to hold: their bit, their name in the spelling of `spell`,
    /// their key code (the left one) and the flag they set. In the order in
    /// which they go down; they come up the other way round.
    const MODIFIERS: [(u8, &str, CGKeyCode, CGEventFlags); 4] = [
        (CTRL, "ctrl", 0x3B, CGEventFlags::CGEventFlagControl),
        (ALT, "alt", 0x3A, CGEventFlags::CGEventFlagAlternate),
        (SHIFT, "shift", 0x38, CGEventFlags::CGEventFlagShift),
        (CMD, "cmd", 0x37, CGEventFlags::CGEventFlagCommand),
    ];

    /// The pause after each character and after each key combination. A
    /// remote desktop loses characters that come faster than its own
    /// keyboard would send them.
    const PAUSE: Duration = Duration::from_millis(15);
    /// The pause between the parts of one key combination: some programs
    /// (Spotlight among them) want to see the held key down before the key.
    const STEP: Duration = Duration::from_millis(4);

    const RETURN: CGKeyCode = 0x24;
    const TAB: CGKeyCode = 0x30;

    /// One key as `press` knows it.
    pub struct Found {
        /// Its name in the spelling of `spell`, which reads as this key again.
        pub name: String,
        /// Its key code, and whether Shift goes with it (on a US keyboard).
        /// None: a character without a key of its own, typed as itself.
        pub code: Option<(CGKeyCode, bool)>,
        /// The character it is, when it is one.
        pub character: Option<char>,
        /// The flags macOS gives this key by itself (arrows, Home, F-keys).
        pub extra: CGEventFlags,
    }

    /// The key a character is on, on a US keyboard, and whether that takes Shift.
    pub fn ansi(c: char) -> Option<(CGKeyCode, bool)> {
        let lower = c.to_ascii_lowercase();
        let letter = match lower {
            'a' => Some(0x00),
            's' => Some(0x01),
            'd' => Some(0x02),
            'f' => Some(0x03),
            'h' => Some(0x04),
            'g' => Some(0x05),
            'z' => Some(0x06),
            'x' => Some(0x07),
            'c' => Some(0x08),
            'v' => Some(0x09),
            'b' => Some(0x0B),
            'q' => Some(0x0C),
            'w' => Some(0x0D),
            'e' => Some(0x0E),
            'r' => Some(0x0F),
            'y' => Some(0x10),
            't' => Some(0x11),
            'o' => Some(0x1F),
            'u' => Some(0x20),
            'i' => Some(0x22),
            'p' => Some(0x23),
            'l' => Some(0x25),
            'j' => Some(0x26),
            'k' => Some(0x28),
            'n' => Some(0x2D),
            'm' => Some(0x2E),
            _ => None,
        };
        if let Some(code) = letter {
            return Some((code, c.is_ascii_uppercase()));
        }
        Some(match c {
            '1' => (0x12, false),
            '2' => (0x13, false),
            '3' => (0x14, false),
            '4' => (0x15, false),
            '5' => (0x17, false),
            '6' => (0x16, false),
            '7' => (0x1A, false),
            '8' => (0x1C, false),
            '9' => (0x19, false),
            '0' => (0x1D, false),
            '!' => (0x12, true),
            '@' => (0x13, true),
            '#' => (0x14, true),
            '$' => (0x15, true),
            '%' => (0x17, true),
            '^' => (0x16, true),
            '&' => (0x1A, true),
            '*' => (0x1C, true),
            '(' => (0x19, true),
            ')' => (0x1D, true),
            '-' => (0x1B, false),
            '_' => (0x1B, true),
            '=' => (0x18, false),
            '+' => (0x18, true),
            '[' => (0x21, false),
            '{' => (0x21, true),
            ']' => (0x1E, false),
            '}' => (0x1E, true),
            '\\' => (0x2A, false),
            '|' => (0x2A, true),
            ';' => (0x29, false),
            ':' => (0x29, true),
            '\'' => (0x27, false),
            '"' => (0x27, true),
            ',' => (0x2B, false),
            '<' => (0x2B, true),
            '.' => (0x2F, false),
            '>' => (0x2F, true),
            '/' => (0x2C, false),
            '?' => (0x2C, true),
            '`' => (0x32, false),
            '~' => (0x32, true),
            ' ' => (0x31, false),
            _ => return None,
        })
    }

    /// One key by its name, as Claude writes it.
    pub fn key(name: &str) -> Option<Found> {
        let fnkey = CGEventFlags::CGEventFlagSecondaryFn;
        let arrow = CGEventFlags::CGEventFlagSecondaryFn | CGEventFlags::CGEventFlagNumericPad;
        let none = CGEventFlags::CGEventFlagNull;
        let named = |name: &str, code: CGKeyCode, extra: CGEventFlags| Found { name: name.to_string(), code: Some((code, false)), character: None, extra };
        let typed = |name: &str, c: char| Found { name: name.to_string(), code: ansi(c), character: Some(c), extra: none };
        let found = match name {
            "enter" | "return" => named("enter", RETURN, none),
            "tab" => named("tab", TAB, none),
            "esc" | "escape" => named("esc", 0x35, none),
            "space" | "spacebar" => named("space", 0x31, none),
            "backspace" => named("backspace", 0x33, none),
            "delete" | "del" => named("delete", 0x75, fnkey),
            // a Mac keyboard has Help where a PC keyboard has Insert
            "insert" | "ins" => named("insert", 0x72, fnkey),
            "home" => named("home", 0x73, fnkey),
            "end" => named("end", 0x77, fnkey),
            "pageup" | "pgup" => named("pageup", 0x74, fnkey),
            "pagedown" | "pgdn" => named("pagedown", 0x79, fnkey),
            "up" => named("up", 0x7E, arrow),
            "down" => named("down", 0x7D, arrow),
            "left" => named("left", 0x7B, arrow),
            "right" => named("right", 0x7C, arrow),
            "plus" => typed("plus", '+'),
            "minus" => typed("minus", '-'),
            _ => {
                if let Some(number) = name.strip_prefix('f').and_then(|number| number.parse::<usize>().ok()) {
                    const F: [CGKeyCode; 16] = [0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A];
                    return (1..=16).contains(&number).then(|| named(&format!("f{number}"), F[number - 1], fnkey));
                }
                let mut characters = name.chars();
                match (characters.next(), characters.next()) {
                    (Some(one), None) if !one.is_control() && !one.is_whitespace() => typed(name, one),
                    _ => return None,
                }
            }
        };
        Some(found)
    }

    /// One press in the spelling of `spell`: the keys to hold, then the key.
    pub fn spelled(held: u8, key: &str) -> String {
        let mut parts: Vec<&str> = MODIFIERS.iter().filter(|(bit, ..)| held & bit != 0).map(|(_, name, ..)| *name).collect();
        parts.push(key);
        parts.join("+")
    }

    /// Read one press back from the spelling of `spell`.
    fn decode(token: &str) -> Option<(u8, Found)> {
        let mut parts: Vec<&str> = token.split('+').collect();
        let found = key(parts.pop()?)?;
        let mut held = 0u8;
        for part in parts {
            held |= MODIFIERS.iter().find(|(_, name, ..)| *name == part)?.0;
        }
        Some((held, found))
    }

    fn source() -> Option<CGEventSource> {
        CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok()
    }

    /// One key event out. False: macOS did not make the event.
    fn post_key(source: &CGEventSource, code: CGKeyCode, down: bool, flags: CGEventFlags, character: Option<char>) -> bool {
        let Ok(event) = CGEvent::new_keyboard_event(source.clone(), code, down) else { return false };
        event.set_flags(flags);
        if let Some(c) = character {
            let mut buf = [0u16; 2];
            event.set_string_from_utf16_unchecked(c.encode_utf16(&mut buf));
        }
        event.post(CGEventTapLocation::HID);
        true
    }

    /// One key down and up.
    fn tap(source: &CGEventSource, code: CGKeyCode, flags: CGEventFlags, character: Option<char>) -> bool {
        post_key(source, code, true, flags, character) && post_key(source, code, false, flags, character)
    }

    /// Press one combination: the keys to hold go down, the key goes down
    /// and up, and the held keys come up again, also when something on the
    /// way did not go out. The run's name tag is looked at once more right
    /// before the key: after the stop the key itself does not go out, only
    /// the held keys come up again. Says All, Stopped or Refused(0).
    fn combination(source: &CGEventSource, held: u8, found: &Found, alive: &dyn Fn() -> bool) -> Typed {
        let (code, shift) = found.code.unwrap_or((0, false));
        // A key pressed on its own goes out as the character it is, whatever
        // the keyboard layout. Held together with other keys it is the key
        // that counts (Shift+1, Cmd+C); only a character without a key of its
        // own still goes out as itself, with nothing but Shift.
        let asked = held;
        let character = if asked == 0 || (found.code.is_none() && asked & !SHIFT == 0) { found.character } else { None };
        let held = if shift { held | SHIFT } else { held };
        let mut flags = CGEventFlags::CGEventFlagNull;
        let mut down: Vec<(CGKeyCode, CGEventFlags)> = Vec::new();
        let mut ok = true;
        for (bit, _, modifier, flag) in MODIFIERS {
            if held & bit != 0 {
                flags |= flag;
                if !post_key(source, modifier, true, flags, None) {
                    ok = false;
                    break;
                }
                down.push((modifier, flag));
                std::thread::sleep(STEP);
            }
        }
        // the stop may have come while the held keys went down
        let stopped = ok && !alive();
        if ok && !stopped {
            ok = tap(source, code, flags | found.extra, character);
        }
        for (modifier, flag) in down.into_iter().rev() {
            std::thread::sleep(STEP);
            flags.remove(flag);
            ok &= post_key(source, modifier, false, flags, None);
        }
        if stopped {
            Typed::Stopped
        } else if ok {
            Typed::All
        } else {
            Typed::Refused(0)
        }
    }

    /// Does macOS let ClaudeDo press keys? When not, the log says so and Claude gets why.
    fn allowed() -> Result<(), Typed> {
        if unsafe { AXIsProcessTrusted() } {
            Ok(())
        } else {
            log::line("keys: macos does not let claudedo press keys, it is not allowed under privacy & security, accessibility");
            Err(Typed::Failed(NOT_ALLOWED.into()))
        }
    }

    pub fn type_out(hands: &Hands, text: &str, enter: bool, gate: Option<&Gate>) -> Typed {
        let alive = || hands.alive.load(Ordering::SeqCst);
        if !alive() {
            return Typed::Stopped;
        }
        // CR is dropped, so a line break is one Return however it was written
        let characters: Vec<char> = text.chars().filter(|&c| c != '\r').collect();
        if characters.is_empty() && !enter {
            return Typed::Failed("There was nothing to press.".into());
        }
        if let Err(failed) = allowed() {
            return failed;
        }
        let Some(source) = source() else {
            return Typed::Failed("macOS did not let ClaudeDo make key presses, so nothing was pressed.".into());
        };
        if let Some(gate) = gate {
            // the last look, right before the first key
            if !(gate.pass)() {
                return if alive() { Typed::Withheld } else { Typed::Stopped };
            }
        }
        let mut typed = 0usize;
        for c in characters {
            if !alive() {
                return Typed::Stopped;
            }
            let ok = match c {
                '\n' => tap(&source, RETURN, CGEventFlags::CGEventFlagNull, None),
                '\t' => tap(&source, TAB, CGEventFlags::CGEventFlagNull, None),
                c => {
                    let (code, shift) = ansi(c).unwrap_or((0, false));
                    let flags = if shift { CGEventFlags::CGEventFlagShift } else { CGEventFlags::CGEventFlagNull };
                    tap(&source, code, flags, Some(c))
                }
            };
            if !ok {
                return Typed::Refused(typed);
            }
            typed += 1;
            std::thread::sleep(PAUSE);
        }
        if enter {
            if !alive() {
                return Typed::Stopped;
            }
            if !tap(&source, RETURN, CGEventFlags::CGEventFlagNull, None) {
                return Typed::Refused(typed);
            }
        }
        Typed::All
    }

    pub fn press(hands: &Hands, spelled: &str, ready: Option<&dyn Fn()>) -> Typed {
        let alive = || hands.alive.load(Ordering::SeqCst);
        if !alive() {
            return Typed::Stopped;
        }
        let Some(presses) = spelled.split(' ').map(decode).collect::<Option<Vec<_>>>().filter(|presses| !presses.is_empty()) else {
            return Typed::Failed("There was nothing to press.".into());
        };
        if let Err(failed) = allowed() {
            return failed;
        }
        let Some(source) = source() else {
            return Typed::Failed("macOS did not let ClaudeDo make key presses, so nothing was pressed.".into());
        };
        for (done, (held, found)) in presses.iter().enumerate() {
            if !alive() {
                return Typed::Stopped;
            }
            if let Some(ready) = ready {
                // Claude's own Esc: ClaudeDo lets go of the Esc key it listens
                // for first. Before each press: the stop takes the key back by
                // itself after a while (hotkeys.rs), and many presses with
                // held keys, or sleeps a busy Mac makes longer, can outlast
                // that; a press after it would be heard as the user's stop.
                ready();
            }
            match combination(&source, *held, found, &alive) {
                Typed::All => {}
                Typed::Stopped => return Typed::Stopped,
                _ => return Typed::Refused(done),
            }
            std::thread::sleep(PAUSE);
        }
        Typed::All
    }

    pub fn let_go() -> usize {
        let Some(source) = source() else { return 0 };
        let down = |code: CGKeyCode| unsafe { CGEventSourceKeyState(CGEventSourceStateID::CombinedSessionState, code) || CGEventSourceKeyState(CGEventSourceStateID::HIDSystemState, code) };
        let mut releases = 0;
        // Shift, Control, Option and Cmd, left and right
        for code in [0x38, 0x3C, 0x3B, 0x3E, 0x3A, 0x3D, 0x37, 0x36] {
            if down(code) && post_key(&source, code, false, CGEventFlags::CGEventFlagNull, None) {
                releases += 1;
            }
        }
        let buttons = [(CGMouseButton::Left, CGEventType::LeftMouseUp), (CGMouseButton::Right, CGEventType::RightMouseUp), (CGMouseButton::Center, CGEventType::OtherMouseUp)];
        let mut at = None;
        for (button, up) in buttons {
            if unsafe { CGEventSourceButtonState(CGEventSourceStateID::CombinedSessionState, button) } {
                let place = *at.get_or_insert_with(|| CGEvent::new(source.clone()).map(|event| event.location()).unwrap_or(core_graphics::geometry::CGPoint::new(0.0, 0.0)));
                if let Ok(event) = CGEvent::new_mouse_event(source.clone(), up, place, button) {
                    event.post(CGEventTapLocation::HID);
                    releases += 1;
                }
            }
        }
        releases
    }

    #[cfg(test)]
    pub fn decoded(token: &str) -> Option<(u8, String)> {
        decode(token).map(|(held, found)| (held, found.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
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

    #[cfg(windows)]
    #[test]
    fn a_letter_is_pressed_without_shift() {
        // to SendKeys a capital letter means Shift and that letter
        assert_eq!(spell("ctrl+C", 1), Ok("^c".to_string()));
        assert_eq!(spell("shift+a", 1), Ok("+a".to_string()));
    }

    #[cfg(windows)]
    #[test]
    fn characters_sendkeys_reads_as_commands_go_between_braces() {
        for one in ['^', '%', '~', '(', ')', '{', '}', '[', ']'] {
            assert_eq!(spell(&one.to_string(), 1), Ok(format!("{{{one}}}")));
        }
        assert_eq!(spell("ctrl+/", 1), Ok("^/".to_string()));
    }

    #[cfg(windows)]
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

    #[cfg(windows)]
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

    #[cfg(windows)]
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

    #[cfg(windows)]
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

    #[cfg(windows)]
    #[test]
    fn only_the_script_it_was_built_with_is_run() {
        let unix = SCRIPT.replace("\r\n", "\n");
        assert!(same_script(&unix));
        assert!(same_script(&unix.replace('\n', "\r\n")));
        assert!(same_script(&format!("\u{feff}{unix}")));
        assert!(!same_script(&format!("{unix}exit 9\n")));
        assert!(!same_script(""));
    }

    #[cfg(windows)]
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

    #[cfg(windows)]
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

    #[cfg(target_os = "macos")]
    #[test]
    fn keys_are_spelled_for_the_mac() {
        assert_eq!(spell("enter", 1), Ok("enter".to_string()));
        assert_eq!(spell("ctrl+c", 1), Ok("ctrl+c".to_string()));
        assert_eq!(spell("ctrl+C", 1), Ok("ctrl+c".to_string()));
        assert_eq!(spell(" Ctrl + Shift + Esc ", 1), Ok("ctrl+shift+esc".to_string()));
        assert_eq!(spell("cmd+shift+4", 1), Ok("shift+cmd+4".to_string()));
        assert_eq!(spell("Command+Option+Escape", 1), Ok("alt+cmd+esc".to_string()));
        assert_eq!(spell("alt+f4", 1), Ok("alt+f4".to_string()));
        assert_eq!(spell("shift+tab", 2), Ok("shift+tab shift+tab".to_string()));
        assert_eq!(spell("down", 3), Ok("down down down".to_string()));
        assert_eq!(spell("ctrl+space", 1), Ok("ctrl+space".to_string()));
        assert_eq!(spell("cmd+plus", 1), Ok("cmd+plus".to_string()));
        assert_eq!(spell("cmd+minus", 1), Ok("cmd+minus".to_string()));
        assert_eq!(spell("F16", 1), Ok("f16".to_string()));
        assert_eq!(spell("ctrl+ctrl+a", 1), Ok("ctrl+a".to_string()));
        assert_eq!(spell("é", 1), Ok("é".to_string()));
        assert_eq!(spell("ctrl+/", 1), Ok("ctrl+/".to_string()));
        assert_eq!(spell("pgdn", 1), Ok("pagedown".to_string()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_windows_key_is_cmd_on_a_mac() {
        // on its own: Spotlight, the way it opens the Start menu on Windows
        for keys in ["win", "Windows", "cmd", "command", "meta", "super"] {
            assert_eq!(spell(keys, 1), Ok("cmd+space".to_string()), "{keys}");
        }
        assert_eq!(spell("win+r", 1), Ok("cmd+r".to_string()));
        assert_eq!(spell("ctrl+win+f", 1), Ok("ctrl+cmd+f".to_string()));
        assert!(spell("ctrl+win", 1).is_err());
        // a character that has no key of its own cannot be held with Cmd
        assert!(spell("cmd+é", 1).is_err());
        assert_eq!(spell("shift+é", 1), Ok("shift+é".to_string()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_spell_writes_press_reads_back() {
        for keys in ["enter", "ctrl+c", "cmd+shift+4", "alt+f4", "win", "plus", "minus", "ctrl+/", "f12", "pgup", "insert", "é", "?", "shift+tab"] {
            let spelled = spell(keys, 2).unwrap();
            for token in spelled.split(' ') {
                assert!(mac::decoded(token).is_some(), "{keys}: {token}");
            }
            assert_eq!(spelled.split(' ').count(), 2);
        }
        assert_eq!(mac::decoded("shift+cmd+4"), Some((mac::SHIFT | mac::CMD, "4".to_string())));
        assert_eq!(mac::decoded("cmd+space"), Some((mac::CMD, "space".to_string())));
        assert_eq!(mac::decoded("hyper+a"), None);
        assert_eq!(mac::decoded(""), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn characters_are_found_on_a_us_keyboard() {
        assert_eq!(mac::ansi('a'), Some((0x00, false)));
        assert_eq!(mac::ansi('A'), Some((0x00, true)));
        assert_eq!(mac::ansi('?'), Some((0x2C, true)));
        assert_eq!(mac::ansi('0'), Some((0x1D, false)));
        assert_eq!(mac::ansi('é'), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn claude_cannot_ask_for_the_full_screen_key() {
        for keys in ["ctrl+alt+break", "ctrl+alt+pause", "break", "ctrl+break", "ctrl+alt+cancel"] {
            assert!(spell(keys, 1).is_err(), "{keys:?} must be refused");
        }
    }
}
