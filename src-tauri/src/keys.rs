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

use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_CAPITAL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MBUTTON, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};

use crate::log;

// ---------------------------------------------------------------- the script

/// The script as this program was built with it. The copy on disk is only
/// run while it still reads the same.
const SCRIPT: &str = include_str!("../../engine/keys.ps1");
const SCRIPT_NAME: &str = "keys.ps1";
/// The variable the script reads what to press from.
const WHAT: &str = "CLAUDEDO_KEYS";
/// The pause after each character, in milliseconds, on top of the 30 or so
/// that SendKeys takes for a character by itself. A remote desktop loses
/// characters that come faster than its own keyboard would send them.
const PAUSE_MS: u32 = 10;
/// The line the script prints when its first key is about to go out.
const READY: &str = "READY";
/// How long the script waits between that line and its first key when the
/// key is Esc, in milliseconds: the moment ClaudeDo needs to let go of the
/// Esc key, so that the press is not taken for the user's stop.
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
/// up by name: a program of that name somewhere else is not run.
fn powershell() -> Option<PathBuf> {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let path = windows.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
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
    /// milliseconds. `pass` has to answer well within that time.
    pub hold_ms: u32,
    pub pass: &'a dyn Fn() -> bool,
}

/// When ClaudeDo itself stood still for longer than this while the script
/// was starting, it cannot be sure it hears the script's word in time, and
/// a key that waits for a last look is then not pressed at all.
const STALLED: Duration = Duration::from_millis(100);
/// One turn of the loop that waits for the script, with room: it sleeps five
/// milliseconds, and Windows may make that fifteen.
const TURN: Duration = Duration::from_millis(20);

/// How long a last look may take at the most, for a gate that holds the
/// script this long: the rest of the hold is what ClaudeDo itself may lose
/// before it hears the script's word.
pub fn room(hold_ms: u32) -> Duration {
    Duration::from_millis(u64::from(hold_ms)).saturating_sub(STALLED + TURN)
}

/// The script was ended before ClaudeDo let it go on. Was that before its
/// first key? `since_word`: how long before its end the script may have said
/// its word, at the most. None: it never said it, and it says it before its
/// first key. Only a yes here lets ClaudeDo say that nothing was pressed.
fn ended_in_time(since_word: Option<Duration>, hold_ms: u32) -> bool {
    since_word.map_or(true, |since| since < room(hold_ms))
}

/// Did the script say its word, in all it printed?
fn said_ready(printed: &str) -> bool {
    printed.lines().any(|line| line.trim().trim_start_matches('\u{feff}') == READY)
}

/// Read a pipe to its end, as text whatever bytes it holds. Each line is
/// passed on the moment it is there.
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
fn count(said: &str) -> usize {
    said.lines().rev().find_map(|line| line.trim().strip_prefix("DONE:").or_else(|| line.trim().strip_prefix("FAILED:")).and_then(|number| number.parse().ok())).unwrap_or(0)
}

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
}
