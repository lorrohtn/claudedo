//! The only place where ClaudeDo presses a key.
//!
//! Keys are pressed by SendKeys of Windows' own
//! .NET Framework (System.Windows.Forms), reached through Windows PowerShell
//! and the small script engine/keys.ps1. ClaudeDo starts that script once for
//! each of these, and for nothing else:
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
//! What to press goes to the script in the environment of that one process:
//! not on its command line and not in a file.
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
use std::io::{BufRead, BufReader, Read};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;
use std::process::Child;
#[cfg(windows)]
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::sync::mpsc;
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_CAPITAL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MBUTTON, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};

#[cfg(windows)]
use crate::log;

// ---------------------------------------------------------------- the script

/// The script as this program was built with it. The copy on disk is only
/// run while it still reads the same.
#[cfg(windows)]
const SCRIPT: &str = include_str!("../../engine/keys.ps1");
#[cfg(windows)]
const SCRIPT_NAME: &str = "keys.ps1";
/// The variable the script reads what to press from.
#[cfg(windows)]
const WHAT: &str = "CLAUDEDO_KEYS";
/// The pause after each character, in milliseconds, on top of the 30 or so
/// that SendKeys takes for a character by itself. A remote desktop loses
/// characters that come faster than its own keyboard would send them.
#[cfg(windows)]
const PAUSE_MS: u32 = 10;
/// The line the script prints when its first key is about to go out.
#[cfg(any(windows, test))]
const READY: &str = "READY";
/// How long the script waits between that line and its first key when the
/// key is Esc, in milliseconds: the moment ClaudeDo needs to let go of the
/// Esc key, so that the press is not taken for the user's stop.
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
/// up by name: a program of that name somewhere else is not run.
#[cfg(windows)]
fn powershell() -> Option<PathBuf> {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let path = windows.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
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
    /// Not one key went out: ClaudeDo itself was held up while the script
    /// started, so a last look could not have come in time, and the script
    /// was ended without one.
    #[cfg_attr(not(windows), allow(dead_code))]
    HeldUp,
}

/// One more look, at the last moment before the first key.
///
/// The script says a word when its first key is about to go out and then
/// holds on for `hold_ms`. At that word `pass` is asked, once. When it says
/// no, the script is ended before its first key and nothing was pressed.
/// A login out of the vault or out of 1Password uses this to look once more
/// at where the keyboard is (vault.rs); Claude's own press of Esc uses it to
/// let go of the Esc key ClaudeDo listens for.
pub struct Gate<'a> {
    /// How long the script holds on between its word and its first key, in
    /// milliseconds. `pass` has to answer well within that time. (On a Mac
    /// the keys are pressed right after `pass` says yes, in this process,
    /// so there is no script to hold.)
    #[cfg_attr(not(windows), allow(dead_code))]
    pub hold_ms: u32,
    pub pass: &'a dyn Fn() -> bool,
}

/// When ClaudeDo itself stood still for longer than this while the script
/// was starting, it cannot be sure it hears the script's word in time, and
/// a key that waits for a last look is then not pressed at all.
#[cfg_attr(not(windows), allow(dead_code))]
const STALLED: Duration = Duration::from_millis(100);
/// One turn of the loop that waits for the script, with room: it sleeps five
/// milliseconds, and Windows may make that fifteen.
#[cfg_attr(not(windows), allow(dead_code))]
const TURN: Duration = Duration::from_millis(20);

/// How long a last look may take at the most, for a gate that holds the
/// script this long: the rest of the hold is what ClaudeDo itself may lose
/// before it hears the script's word.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn room(hold_ms: u32) -> Duration {
    Duration::from_millis(u64::from(hold_ms)).saturating_sub(STALLED + TURN)
}

/// The script was ended before ClaudeDo let it go on. Was that before its
/// first key? `since_word`: how long before its end the script may have said
/// its word, at the most. None: it never said it, and it says it before its
/// first key. Only a yes here lets ClaudeDo say that nothing was pressed.
#[cfg(any(windows, test))]
fn ended_in_time(since_word: Option<Duration>, hold_ms: u32) -> bool {
    since_word.map_or(true, |since| since < room(hold_ms))
}

/// Did the script say its word, in all it printed?
#[cfg(any(windows, test))]
fn said_ready(printed: &str) -> bool {
    printed.lines().any(|line| line.trim().trim_start_matches('\u{feff}') == READY)
}

/// Read a pipe to its end, as text whatever bytes it holds. Each line is
/// passed on the moment it is there.
#[cfg(windows)]
fn read_lines(pipe: impl Read, mut each: impl FnMut(&str)) -> String {
    let mut pipe = BufReader::new(pipe);
    let mut all = Vec::new();
    loop {
        let from = all.len();
        match pipe.read_until(b'\n', &mut all) {
            Ok(0) | Err(_) => break,
            Ok(_) => each(String::from_utf8_lossy(&all[from..]).trim().trim_start_matches('\u{feff}')),
        }
    }
    String::from_utf8_lossy(&all).into_owned()
}

/// The number in the last "DONE:n" or "FAILED:n" the script printed.
#[cfg(any(windows, test))]
fn count(said: &str) -> usize {
    said.lines().rev().find_map(|line| line.trim().strip_prefix("DONE:").or_else(|| line.trim().strip_prefix("FAILED:")).and_then(|number| number.parse().ok())).unwrap_or(0)
}

#[cfg(windows)]
fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Start the script and wait for it. `what` goes to it in its environment and
/// nowhere else. `secret`: it is a login, so nothing the script or PowerShell
/// says about it is written to the log. `gate`: asked once, the moment the
/// script says its first key is about to go out; the script then holds on
/// for as long as the gate says before it presses, and is ended before that
/// when the gate says no.
#[cfg(windows)]
fn run(hands: &Hands, mode: &str, what: &str, enter: bool, secret: bool, gate: Option<&Gate>) -> Typed {
    let alive = || hands.alive.load(Ordering::SeqCst);
    if !alive() {
        return Typed::Stopped;
    }
    if !script_in(hands.folder) {
        return Typed::Failed("ClaudeDo's script for pressing keys (keys.ps1 in its engine folder) is missing or was changed, so nothing was pressed. Installing ClaudeDo again puts it back.".into());
    }
    let Some(powershell) = powershell() else {
        return Typed::Failed("Windows PowerShell is not where Windows keeps it on this PC, so ClaudeDo cannot press keys.".into());
    };
    let pause = PAUSE_MS.to_string();
    let hold = gate.map_or(0, |gate| gate.hold_ms).to_string();
    let started = Command::new(powershell)
        .args(["-NonInteractive", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(hands.folder.join(SCRIPT_NAME))
        .args(["-mode", mode, "-enter", if enter { "1" } else { "0" }, "-pause", pause.as_str(), "-hold", hold.as_str()])
        .env(WHAT, what)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(error) => return Typed::Failed(format!("Windows PowerShell could not be started, so nothing was pressed: {error}")),
    };
    // From this moment the script runs, so a moment ClaudeDo stands still
    // counts from here: also one while the process is put inside the fence.
    let since = Instant::now();
    // PowerShell needs a moment to start; long before its first key it is
    // inside the fence, where the emergency stop ends it with the rest.
    if !(hands.fence)(&child) {
        end(&mut child);
        return if alive() { Typed::Failed("ClaudeDo could not put the process that presses keys under the Esc stop, so nothing was pressed.".into()) } else { Typed::Stopped };
    }
    // Both pipes are read to their end on the side, so the script never waits
    // for a reader. Its word that it is ready comes across as it is printed.
    let (tell, told) = mpsc::channel::<()>();
    let said = child.stdout.take().map(|pipe| {
        std::thread::spawn(move || {
            read_lines(pipe, |line| {
                if line == READY {
                    let _ = tell.send(());
                }
            })
        })
    });
    let complained = child.stderr.take().map(|pipe| std::thread::spawn(move || read_lines(pipe, |_| {})));
    let limit = Duration::from_secs(20) + Duration::from_millis(300) * what.chars().count() as u32;
    // the gate is still to be asked: from here until the script's word
    let mut gate = gate;
    let mut before = since;
    let status = loop {
        if let Some(asked) = gate {
            // The script holds on for a fixed time after its word, whether
            // ClaudeDo heard that word or not. So where ClaudeDo itself was
            // held up, the word may have been said a while ago already, and
            // the last look would come too late to count: the script is ended
            // without that look.
            let gap = before.elapsed();
            let stalled = gap > STALLED;
            if stalled || told.try_recv().is_ok() {
                gate = None;
                let asked_at = Instant::now();
                if stalled || !(asked.pass)() {
                    end(&mut child);
                    if !alive() {
                        return Typed::Stopped;
                    }
                    // The script is ended. Was that before its first key? Only
                    // then does ClaudeDo say that nothing was pressed.
                    let since_word = if stalled {
                        // What the script printed tells whether it had said its
                        // word at all. If it had, that was at some moment while
                        // ClaudeDo stood still: at most that long ago.
                        let printed = said.and_then(|reader| reader.join().ok()).unwrap_or_default();
                        said_ready(&printed).then_some(gap)
                    } else {
                        // Its word was heard at most a stall and one turn of
                        // this loop after it was said (`room` counts those), and
                        // the no came this long after that.
                        Some(asked_at.elapsed())
                    };
                    let in_time = ended_in_time(since_word, asked.hold_ms);
                    return match (stalled, in_time) {
                        (true, true) => {
                            log::line("keys: claudedo was held up while the script started, so not one key was pressed");
                            Typed::HeldUp
                        }
                        (true, false) => {
                            log::line("keys: claudedo was held up for so long that a first key may have gone out before the script was ended");
                            Typed::Refused(0)
                        }
                        (false, true) => Typed::Withheld,
                        (false, false) => {
                            log::line("keys: the last look took too long, a first key may have gone out before the script was ended");
                            Typed::Refused(0)
                        }
                    };
                }
            }
            before = Instant::now();
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if !alive() => {
                end(&mut child);
                return Typed::Stopped;
            }
            Ok(None) if since.elapsed() < limit => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                end(&mut child);
                break None;
            }
        }
    };
    let said = said.and_then(|reader| reader.join().ok()).unwrap_or_default();
    let complained = complained.and_then(|reader| reader.join().ok()).unwrap_or_default();
    if !alive() {
        return Typed::Stopped;
    }
    if gate.is_some() && said_ready(&said) {
        // it said its word and went on without ClaudeDo ever hearing it
        log::line("keys: the script said its word and claudedo never heard it, so the last look was not taken");
    }
    match status.map(|status| status.code()) {
        Some(Some(0)) => Typed::All,
        Some(Some(3)) => Typed::Refused(count(&said)),
        Some(Some(2)) => Typed::Failed("There was nothing to press.".into()),
        None => {
            log::line("keys: the script took too long and was ended");
            Typed::Failed("Pressing the keys took far too long, so ClaudeDo ended it. Look at the screen to see what arrived.".into())
        }
        Some(code) => {
            let why = if secret { String::new() } else { complained.lines().map(str::trim).find(|line| !line.is_empty()).map(|line| format!(": {}", line.chars().take(200).collect::<String>())).unwrap_or_default() };
            log::line(&format!("keys: the script ended with {code:?}{why}"));
            Typed::Failed("Windows PowerShell did not run ClaudeDo's script for pressing keys, so nothing was pressed. The log in ClaudeDo's folder says more.".into())
        }
    }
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

    #[cfg(windows)]
    #[test]
    fn the_script_is_plain_and_reads_nothing_but_its_variable() {
        // Windows PowerShell reads a script without a mark as the old code page: plain characters only
        assert!(SCRIPT.is_ascii());
        assert!(!SCRIPT.contains('`'));
        assert!(SCRIPT.contains("[Environment]::GetEnvironmentVariable('CLAUDEDO_KEYS')"));
        assert!(SCRIPT.contains("[System.Windows.Forms.SendKeys]::SendWait("));
        // it says when its first key is about to go out, in the word this program listens for
        assert!(SCRIPT.contains(&format!("[Console]::Out.WriteLine('{READY}')")));
        // nothing is compiled, nothing is read from a file or from standard input
        for word in ["DllImport", "TypeDefinition", "$input", "Get-Content", "ReadAllText", "Invoke-Expression"] {
            assert!(!SCRIPT.contains(word), "{word} does not belong in the script");
        }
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
    fn the_last_look_has_room_before_the_first_key() {
        // the script waits for its hold between its word and its first key: it has that switch
        assert!(SCRIPT.contains("$hold"));
        // ClaudeDo's own Esc: the Esc key is let go of well within the hold
        assert!(room(HOLD_MS) >= Duration::from_millis(50));
        // what is left of a hold for the look itself
        assert_eq!(room(400), Duration::from_millis(280));
        assert_eq!(room(100), Duration::ZERO);
    }

    #[test]
    fn nothing_was_pressed_is_only_said_when_it_is_sure() {
        // the script never said its word: it never came to its first key
        assert!(ended_in_time(None, 400));
        assert!(ended_in_time(None, 0));
        // it said its word and was ended well within its hold
        assert!(ended_in_time(Some(Duration::ZERO), 200));
        assert!(ended_in_time(Some(Duration::from_millis(150)), 400));
        assert!(ended_in_time(Some(Duration::from_millis(279)), 400));
        // it was ended so late that its hold may have been over
        assert!(!ended_in_time(Some(Duration::from_millis(280)), 400));
        assert!(!ended_in_time(Some(Duration::from_secs(2)), 400));
        assert!(!ended_in_time(Some(Duration::from_millis(101)), 200));
        // a gate without a hold leaves no time at all
        assert!(!ended_in_time(Some(Duration::ZERO), 0));
        // the word is found in what the script printed, and nothing else passes for it
        assert!(said_ready("READY\r\n"));
        assert!(said_ready("\u{feff}READY\r\nDONE:3\r\n"));
        assert!(said_ready("noise\n  READY  \nFAILED:0\n"));
        assert!(!said_ready(""));
        assert!(!said_ready("FAILED:0\r\n"));
        assert!(!said_ready("NOT READY\r\n"));
        assert!(!said_ready("READY?\r\n"));
    }

    #[test]
    fn the_script_says_how_far_it_came() {
        assert_eq!(count("READY\r\nDONE:12\r\n"), 12);
        assert_eq!(count("noise\nFAILED:3\n"), 3);
        assert_eq!(count(""), 0);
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
