//! What Claude may do with which tool, and how a tool call reads in a chat.
//!
//! Three layers keep Claude to this list, and this file feeds all three:
//!   - the engine is started with only the tools of `engine_tools`, and the
//!     one tool it loads without being asked is taken out of Claude's sight
//!     (`hidden`)
//!   - Claude's side is told that only the names of `allowed` may run, and
//!     that anything else is refused without asking; of Claude Code's own
//!     tools it loads none but the web search, and that one only with the
//!     user's switch on (`claude_code_tools`)
//!   - every single call passes `judge` before it runs
//! Nothing in here touches Windows, so all of it can be tested.

use std::time::Duration;

use serde_json::Value;

use crate::keys;
use crate::store::Tools;

/// The engine's tools carry this in front of their name on Claude's side.
pub const ENGINE: &str = "mcp__windows__";
/// ClaudeDo's own tools: the vault, the keyboard and the wait.
pub const OWN: &str = "mcp__claudedo__";
/// Claude Code's own web search, since 0.4.2: Claude looks something up the
/// way it does in the Claude app. It is the one tool of Claude Code itself
/// that Claude gets here, and only with the user's switch on. The search is
/// run on Anthropic's side: on this PC it starts nothing, opens nothing and
/// touches neither the screen nor a file.
pub const WEB: &str = "WebSearch";

/// Eyes, mouse, windows and the clipboard: what Claude always has from the
/// engine. The clipboard only to put text on it, since 0.4.7 (`judge`). The
/// engine's own Wait is not among them since 0.4.2: a wait is ClaudeDo's own
/// tool, which ends as soon as the screen is ready (watch.rs).
const BASE: [&str; 9] = ["Screenshot", "Snapshot", "DisplayInventory", "WaitFor", "Click", "Scroll", "Move", "Clipboard", "App"];

/// The shortest and the longest wait Claude may ask for, in seconds.
pub const SHORTEST_WAIT: f64 = 0.5;
/// Four minutes since 0.5.3 (sixty seconds before): a long job then takes
/// Claude one look where it took four. Not longer: what Claude read before is
/// kept for it for five minutes, and reading it all again costs more than a look.
pub const LONGEST_WAIT: f64 = 240.0;

/// The engine's tools that use the mouse. They only run while the Esc key can
/// be heard.
const HANDS: [&str; 3] = ["Click", "Scroll", "Move"];

/// The engine's tools that press keys. ClaudeDo never asks the engine for
/// them: every key goes through ClaudeDo's own two tools, type_text and
/// press_keys (keys.rs).
const KEYBOARD: [&str; 4] = ["Type", "Shortcut", "MultiSelect", "MultiEdit"];

/// The tools the engine is asked to load. What is not named here it does not
/// load, with one exception (see `hidden`). Left out for good are the four of
/// `KEYBOARD`, Wait (ClaudeDo waits itself), Scrape (the engine fetching web
/// pages) and Notification (it is sent through PowerShell).
pub fn engine_tools(switches: Tools) -> Vec<&'static str> {
    let mut tools = BASE.to_vec();
    if switches.powershell {
        tools.push("PowerShell");
    }
    if switches.files {
        tools.push("FileSystem");
    }
    if switches.system {
        tools.push("Registry");
        tools.push("Process");
    }
    tools
}

/// Tool names that are taken out of what Claude gets to see. The engine loads
/// ControlStatus whatever it is asked for: the door to its own take-over
/// layer. ClaudeDo starts the engine with that layer off (here the stop is
/// the Esc key), so the tool has nothing to say or do. `judge` refuses it as
/// well, should it ever be called.
pub fn hidden() -> Vec<String> {
    vec![format!("{ENGINE}ControlStatus")]
}

/// The tools of Claude Code itself that Claude's side is asked to load. None
/// of them reaches this PC: no shell, no files, no fetching of pages. Only
/// the web search, and only with the user's switch on.
pub fn claude_code_tools(switches: Tools) -> Vec<&'static str> {
    if switches.web {
        vec![WEB]
    } else {
        Vec::new()
    }
}

/// Every tool name that may run, as Claude's side spells them.
pub fn allowed(switches: Tools) -> Vec<String> {
    let mut names: Vec<String> = engine_tools(switches).iter().map(|tool| format!("{ENGINE}{tool}")).collect();
    for own in ["list_logins", "type_login", "type_text", "press_keys", "wait", "read_text"] {
        names.push(format!("{OWN}{own}"));
    }
    names.extend(claude_code_tools(switches).iter().map(|tool| tool.to_string()));
    names
}

/// How many times press_keys is asked to press: 1 when it does not say.
pub fn times(input: &Value) -> u64 {
    match input.get("times") {
        None | Some(Value::Null) => 1,
        Some(times) => times.as_u64().unwrap_or(0),
    }
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// Go ahead. `hands`: the call uses the mouse or the keyboard, or moves a
    /// window; it does not run where the Esc key cannot be heard. `own_esc`:
    /// the call presses Esc itself, which must not count as the user's stop.
    Allow { hands: bool, own_esc: bool },
    /// No, and the sentence Claude gets to read.
    Deny(String),
}

fn look() -> Verdict {
    Verdict::Allow { hands: false, own_esc: false }
}

/// What Claude reads when it asks the 1Password CLI for something itself.
const NO_OP: &str = "ClaudeDo does not let you use the 1Password command line (op) or a 1Password secret reference (op://). The user's 1Password logins go only through type_login, and you are never shown one. Nothing was done. Do not look for another way: when a task needs this, say so in your report.";
/// What Claude reads when it wants to start or switch to 1Password itself.
const NO_1PASSWORD: &str = "1Password is the user's own: ClaudeDo does not let you start it or bring it to the front. Nothing was done. The user's 1Password logins go only through list_logins and type_login.";

/// What Claude reads when it asks what is on the clipboard. Since 0.4.7
/// Claude does not read it: what the user copies can be a password. Putting
/// text on it stays, and so does pasting: a paste is a key press, and the
/// program in front takes the clipboard itself, without Claude.
#[cfg(windows)]
const NO_CLIPBOARD: &str = "ClaudeDo does not let you read the clipboard: what the user copies can be a password. Nothing was read. You can still put text on it (Clipboard with mode set) and paste with press_keys ctrl+v: the program in front takes it from the clipboard itself. To read text exactly, use Snapshot, or a Screenshot of that region.";
/// On a Mac a paste is cmd+v: ctrl stays ctrl there (keys.rs).
#[cfg(not(windows))]
const NO_CLIPBOARD: &str = "ClaudeDo does not let you read the clipboard: what the user copies can be a password. Nothing was read. You can still put text on it (Clipboard with mode set) and paste with press_keys cmd+v: the program in front takes it from the clipboard itself. To read text exactly, use Snapshot, or a Screenshot of that region.";
/// What Claude reads when a command or a script would reach the clipboard.
#[cfg(windows)]
const NO_CLIPBOARD_COMMAND: &str = "ClaudeDo does not let a command, a script or a program you start reach the clipboard. Nothing was done. Put text on it with Clipboard in mode set, and paste with press_keys ctrl+v.";
#[cfg(not(windows))]
const NO_CLIPBOARD_COMMAND: &str = "ClaudeDo does not let a command, a script or a program you start reach the clipboard. Nothing was done. Put text on it with Clipboard in mode set, and paste with press_keys cmd+v.";

/// Does this command or script reach the clipboard? Every mention of it
/// counts (Get-Clipboard, Set-Clipboard, the clipboard of .NET, of Windows
/// and of Win32), and so does gcb, PowerShell's short name for reading it.
/// Like `asks_1password` this reads text: a command that spells it in some
/// other way is not seen.
fn reaches_clipboard(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("clipboard") {
        return true;
    }
    // macOS's own way to it: pbpaste and pbcopy in a shell, the pasteboard of AppKit in a script
    if cfg!(not(windows)) && ["pbpaste", "pbcopy", "pasteboard"].iter().any(|word| lower.contains(word)) {
        return true;
    }
    let chars: Vec<char> = lower.chars().collect();
    (0..chars.len()).any(|at| chars.get(at..at + 3) == Some(&['g', 'c', 'b'][..]) && edge(at.checked_sub(1).and_then(|before| chars.get(before)).copied()) && edge(chars.get(at + 3).copied()))
}

/// The words of the 1Password CLI that ask it for something: "op" followed by one of these.
const OP_WORDS: [&str; 21] = [
    "read", "item", "items", "account", "signin", "signout", "inject", "run", "vault", "whoami", "document", "user", "group", "plugin", "connect", "service-account", "events-api", "environment", "update", "completion", "--help",
];

/// Does this end a word: nothing, or a character that is no part of a name?
fn edge(c: Option<char>) -> bool {
    c.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '.'))
}

/// Does this text ask the 1Password CLI for something, or name a secret in
/// 1Password? "op" counts at the start of a command only (the start of the
/// text or of a line, or after ; | & ( { = or a quote, with a path in front
/// of it or not), followed by one of its own words, so "klik op account" in
/// a sentence does not count. Since 0.5.1 a flag right after it counts like
/// one of its words ("op --format json item list"). "op.exe" and "op://"
/// count anywhere. This reads text: a command that puts the name together
/// out of parts is not seen here (engine.rs, `watch_family`, is for that).
pub fn asks_1password(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("op://") {
        return true;
    }
    const OP: [char; 2] = ['o', 'p'];
    const OP_EXE: [char; 6] = ['o', 'p', '.', 'e', 'x', 'e'];
    let chars: Vec<char> = lower.chars().collect();
    let word_at = |at: usize, wanted: &[char]| {
        chars.get(at..at + wanted.len()) == Some(wanted) && edge(at.checked_sub(1).and_then(|before| chars.get(before)).copied()) && edge(chars.get(at + wanted.len()).copied())
    };
    for at in 0..chars.len() {
        if word_at(at, &OP_EXE) {
            return true;
        }
        if !word_at(at, &OP) {
            continue;
        }
        // what stands before it, past a path and spaces, starts a command
        let mut before = at;
        while before > 0 && !matches!(chars[before - 1], ' ' | '\t' | '\n' | '\r' | ';' | '|' | '&' | '(' | '{' | '=' | '"' | '\'') {
            before -= 1;
        }
        let path = &chars[before..at];
        if !path.is_empty() && !matches!(path.last(), Some('\\' | '/')) {
            continue;
        }
        let mut start = before;
        while start > 0 && matches!(chars[start - 1], ' ' | '\t' | '"' | '\'') {
            start -= 1;
        }
        // or a word that runs what follows it as a command: the last word
        // before it, read back from there and not from the start of the text
        let mut end = start;
        while end > 0 && chars[end - 1].is_whitespace() {
            end -= 1;
        }
        let mut from = end;
        while from > 0 && !(chars[from - 1].is_whitespace() || matches!(chars[from - 1], '"' | '\'')) {
            from -= 1;
        }
        let word_before: String = chars[from..end].iter().collect();
        let runs = ["/c", "/k", "-c", "-command", "-encodedcommand", "start", "start-process", "iex", "invoke-expression", "call", "runas"].contains(&word_before.as_str());
        let starts = start == 0 || matches!(chars[start - 1], '\n' | '\r' | ';' | '|' | '&' | '(' | '{' | '=') || runs;
        if !starts {
            continue;
        }
        // and what comes after it is one of the CLI's own words, or nothing
        let next: String = chars[at + 2..].iter().skip_while(|c| c.is_whitespace()).take_while(|c| !c.is_whitespace()).collect();
        let next = next.trim_matches(|c| c == '"' || c == '\'' || c == ';' || c == '|' || c == ')');
        if next.is_empty() || OP_WORDS.contains(&next) || is_flag(next) {
            return true;
        }
    }
    false
}

/// Is this a flag of a command: one or two dashes and then a letter?
/// "--format" and "-h" are, "-5" and "-" are not.
fn is_flag(word: &str) -> bool {
    let rest = word.strip_prefix("--").or_else(|| word.strip_prefix('-'));
    rest.is_some_and(|rest| rest.chars().next().is_some_and(|first| first.is_ascii_alphabetic()))
}

/// Every text a value holds, however it is given (since 0.5.1): a text, a
/// list of texts, a list written out as text the way the engine takes it
/// too ("[\"a\", \"b\"]"), or any of those further in. A list also counts as
/// one text, its parts with a space between them: that is how a program
/// gets its arguments. Up to 0.5.0 only a plain text was read, so a command
/// given as a list went past every filter in `judge`.
fn texts_in(value: &Value, into: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    match value {
        Value::String(text) => {
            let written = text.trim_start();
            if written.starts_with('[') || written.starts_with('{') {
                if let Ok(inner @ (Value::Array(_) | Value::Object(_))) = serde_json::from_str::<Value>(text) {
                    texts_in(&inner, into, depth + 1);
                }
            }
            into.push(text.clone());
        }
        Value::Array(list) => {
            for part in list {
                texts_in(part, into, depth + 1);
            }
            // and the parts as one line: what the list itself holds, in its order
            let parts: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
            if parts.len() > 1 {
                into.push(parts.join(" "));
            }
        }
        Value::Object(map) => {
            for part in map.values() {
                texts_in(part, into, depth + 1);
            }
        }
        _ => {}
    }
}

/// Every text in what a call gives.
pub fn texts(input: &Value) -> Vec<String> {
    let mut all = Vec::new();
    texts_in(input, &mut all, 0);
    all
}

/// Every text a call gives under one of these names.
fn texts_under(input: &Value, keys: &[&str]) -> Vec<String> {
    let mut all = Vec::new();
    for key in keys {
        if let Some(value) = input.get(key) {
            texts_in(value, &mut all, 0);
        }
    }
    all
}

/// Does this name 1Password itself, as a program to start or a window to switch to?
fn names_1password(name: &str) -> bool {
    let lower = name.to_lowercase();
    let file = lower.rsplit(['\\', '/']).next().unwrap_or(&lower).trim();
    lower.replace(' ', "").contains("1password") || file == "op" || file == "op.exe" || file == "credentialuibroker.exe"
}

/// May this call run? Anything unknown is refused.
pub fn judge(tool: &str, input: &Value, switches: Tools) -> Verdict {
    if let Some(name) = tool.strip_prefix(OWN) {
        return match name {
            "list_logins" => look(),
            "type_login" => Verdict::Allow { hands: true, own_esc: false },
            "type_text" => {
                let text = input.get("text").and_then(Value::as_str).unwrap_or("");
                match keys::typable(text) {
                    Ok(()) if asks_1password(text) => Verdict::Deny(NO_OP.into()),
                    Ok(()) => Verdict::Allow { hands: true, own_esc: false },
                    Err(why) => Verdict::Deny(why),
                }
            }
            "press_keys" => {
                let wanted = input.get("keys").and_then(Value::as_str).unwrap_or("");
                match keys::spell(wanted, times(input)) {
                    Ok(_) => Verdict::Allow { hands: true, own_esc: presses_stop_key(wanted) },
                    Err(why) => Verdict::Deny(why),
                }
            }
            "wait" => match (wait_of(tool, input), input.get("until_text")) {
                (None, _) => Verdict::Deny("A wait takes from half a second to four minutes. Give seconds as a number from 0.5 to 240.".into()),
                // a text of nothing but spaces is no text: a wait like any other
                (Some(_), None | Some(Value::Null)) => look(),
                (Some(_), Some(Value::String(text))) if text.trim().is_empty() && text.encode_utf16().count() <= MOST_UNTIL => look(),
                (Some(_), Some(_)) if until_of(input).is_some() => look(),
                (Some(_), Some(_)) => Verdict::Deny(format!("until_text is a short text to wait for, such as Done, at most {MOST_UNTIL} characters. Nothing was waited for.")),
            },
            // it reads the screen, and touches nothing on it
            "read_text" => look(),
            _ => Verdict::Deny("ClaudeDo has no such tool.".into()),
        };
    }
    if tool == WEB {
        // it keeps its hands off this PC, so it is no more than a look
        return if switches.web {
            look()
        } else {
            Verdict::Deny("Searching the web is switched off in ClaudeDo's settings. Only the user can switch it on.".into())
        };
    }
    let Some(name) = tool.strip_prefix(ENGINE) else {
        return Verdict::Deny("ClaudeDo does not let this tool run.".into());
    };
    if !engine_tools(switches).contains(&name) {
        return Verdict::Deny(match name {
            // the four with a switch in the settings
            "PowerShell" | "FileSystem" | "Registry" | "Process" => format!("{name} is switched off in ClaudeDo's settings. Only the user can switch it on."),
            "ControlStatus" => "ClaudeDo has switched off the engine's take-over layer: there is no control to check, take or release. Carry on with the task. The user's stop is the Esc key.".into(),
            _ if KEYBOARD.contains(&name) => "Keys are pressed by ClaudeDo itself, not by the engine. Use type_text to type text and press_keys to press a key or a key combination.".into(),
            "Wait" => "Waiting is done by ClaudeDo itself, not by the engine. Use ClaudeDo's own wait and give it the longest the thing may take: it ends as soon as the screen is ready.".into(),
            _ => "ClaudeDo does not let this tool run.".into(),
        });
    }
    // on a Mac the engine scrolls sideways itself, without a key (mac-mcp.mjs)
    if cfg!(windows) && name == "Scroll" && input.get("type").and_then(Value::as_str) == Some("horizontal") {
        // the engine holds Shift for it, and the engine does not press keys here
        return Verdict::Deny(
            "To scroll sideways the engine holds the Shift key, and keys are pressed only by ClaudeDo itself. Scroll up or down, drag the scroll bar with Move, or use press_keys with left and right.".into(),
        );
    }
    if matches!(name, "Screenshot" | "Snapshot") && saves_a_file(input) && !switches.files {
        // Looking at the screen is always allowed; keeping the picture is the
        // user's switch for files.
        return Verdict::Deny("Saving a picture of the screen to a file is switched off in ClaudeDo's settings. Look at the screen without save_path.".into());
    }
    // 1Password itself is not started or brought to the front by Claude.
    // Without a mode the engine starts a program, so that is what counts.
    let app_mode = (name == "App").then(|| input.get("mode").and_then(Value::as_str).unwrap_or("launch"));
    if app_mode.is_some_and(|mode| mode != "resize") && texts_under(input, &["name", "executable", "path", "arguments", "args", "cwd"]).iter().any(|text| names_1password(text)) {
        return Verdict::Deny(NO_1PASSWORD.into());
    }
    // The 1Password CLI is ClaudeDo's alone, and only for type_login: Claude
    // does not reach it with a command, a script or the clipboard. Since
    // 0.5.1 every text of the call is read, whatever it is called and also
    // when it is given as a list.
    if texts(input).iter().any(|text| asks_1password(text)) {
        return Verdict::Deny(NO_OP.into());
    }
    // Claude puts text on the clipboard, and does not read it (0.4.7). A call
    // that does not say it puts text on it counts as reading.
    if name == "Clipboard" {
        return match input.get("mode").and_then(Value::as_str) {
            Some("set") => look(),
            _ => Verdict::Deny(NO_CLIPBOARD.into()),
        };
    }
    // Nor does a command, a script or a program Claude starts read it for
    // Claude. What Claude types is not looked at for this: in a window it
    // shows no more than a paste does.
    if texts_under(input, &["command", "script", "content", "arguments", "args", "executable"]).iter().any(|text| reaches_clipboard(text)) {
        return Verdict::Deny(NO_CLIPBOARD_COMMAND.into());
    }
    if lists_programs(name, input) {
        return look();
    }
    if let Some(mode) = app_mode {
        return match mode {
            "switch" => look(),
            // A Remote Desktop session counts as deaf to Esc for as long as
            // it fills its screen. Made smaller from the outside it would
            // stay deaf and no longer look it, so a window is not moved or
            // resized where the mouse and the keyboard are not let through.
            "resize" => Verdict::Allow { hands: true, own_esc: false },
            // Starting by name runs PowerShell behind the scenes and starting
            // by path runs any program with any arguments: both are the
            // user's PowerShell switch.
            _ if switches.powershell => look(),
            _ => Verdict::Deny(if cfg!(windows) {
                "Starting a program through this tool is switched off in ClaudeDo's settings. Open it the way a person would: press_keys win for the Start menu, type its name with type_text, then press_keys enter."
            } else {
                "Starting a program through this tool is switched off in ClaudeDo's settings. Open it the way a person would: press_keys cmd+space for Spotlight, type its name with type_text, then press_keys enter."
            }
            .into()),
        };
    }
    if !HANDS.contains(&name) {
        return look();
    }
    Verdict::Allow { hands: true, own_esc: false }
}

/// Does this call leave the screen alone? It neither looks at the screen nor
/// does anything on this PC a user could see or would have to stop: the names
/// in the vault, a wait, which screens there are, and a search on the web.
/// Reading the clipboard was one until 0.4.7; now it is refused (`judge`).
/// Such a call runs while ClaudeDo's window stays where the user has it. For
/// every other call, and for one this file does not know, the window goes
/// away first and the screens are marked (engine.rs, `gate`).
pub fn quiet(tool: &str, _input: &Value) -> bool {
    if let Some(name) = tool.strip_prefix(OWN) {
        return matches!(name, "list_logins" | "wait");
    }
    if tool == WEB {
        return true;
    }
    match tool.strip_prefix(ENGINE) {
        Some("DisplayInventory") => true,
        // putting text on the clipboard changes this PC
        _ => false,
    }
}

/// The places on the screen a mouse call of the engine acts on: where it
/// clicks, scrolls or moves to, and where a drag starts. An empty list: the
/// call names no place, so it acts where the pointer is. None: this is no
/// mouse call, or it names an element by its number.
pub fn mouse_places(tool: &str, input: &Value) -> Option<Vec<(i32, i32)>> {
    let name = tool.strip_prefix(ENGINE)?;
    if !HANDS.contains(&name) {
        return None;
    }
    let places: Vec<(i32, i32)> = ["loc", "from_loc"].iter().filter_map(|key| point(input, key)).collect();
    if places.is_empty() && input.get("label").is_some_and(|label| !label.is_null()) {
        return None;
    }
    Some(places)
}

/// Does this call read the text on the screen (ClaudeDo's own read_text,
/// since 0.5.0)? Like a look it waits for the screen to answer what Claude
/// did last. Unlike a look it does not show where the keyboard is, so a
/// login still needs a look first (engine.rs, `LOOK_FIRST`).
pub fn reads(tool: &str) -> bool {
    tool.strip_prefix(OWN) == Some("read_text")
}

/// The longest text a wait may wait for, in characters.
pub const MOST_UNTIL: usize = 80;

/// The text a wait waits for (until_text), when it names one that may be
/// asked for: not empty, and short.
pub fn until_of(input: &Value) -> Option<String> {
    let given = input.get("until_text")?.as_str()?;
    // as long as the tool itself allows (sidecar.mjs), spaces and all, and
    // counted as it counts: a character outside the most common ones, such
    // as an emoji, counts twice there
    if given.encode_utf16().count() > MOST_UNTIL {
        return None;
    }
    let text = given.trim();
    (!text.is_empty() && !text.chars().any(char::is_control)).then(|| text.to_string())
}

/// Does this call only ask which programs are open? On a Mac that is App
/// without a name (mac-mcp.mjs): nothing is started and nothing changes on the
/// screen. Until 0.5.3 it was refused as if it started a program.
fn lists_programs(name: &str, input: &Value) -> bool {
    cfg!(target_os = "macos")
        && name == "App"
        // nothing else may be in the call: no other mode, no program by its path
        && input.as_object().is_some_and(|fields| fields.keys().all(|key| key == "mode" || key == "name"))
        && input.get("mode").is_none_or(|mode| mode.is_null() || matches!(mode.as_str(), Some("launch" | "switch")))
        && input.get("name").is_none_or(|name| name.is_null() || name.as_str().is_some_and(|name| name.trim().is_empty()))
}

/// Does this call start a program or bring another window to the front (App
/// in a mode other than resize)? Where that window lands, and which part of
/// it has the keyboard, is not known before a look: a mouse or keyboard step
/// after it in the same message is not done (engine.rs, `AFTER_APP`).
pub fn unsure_after(tool: &str, input: &Value) -> bool {
    tool.strip_prefix(ENGINE) == Some("App") && !lists_programs("App", input) && input.get("mode").and_then(Value::as_str).unwrap_or("launch") != "resize"
}

/// Does this call bring a window to the front that was there already (App
/// in mode switch)? What it shows was there before Claude's action, so a
/// wait for a text after it does not count that as new (engine.rs, `wait`).
pub fn switches_to(tool: &str, input: &Value) -> bool {
    tool.strip_prefix(ENGINE) == Some("App") && !lists_programs("App", input) && input.get("mode").and_then(Value::as_str) == Some("switch")
}

/// The part of the screen read_text is to read, when it names one:
/// left, top, right and bottom, in the coordinates a click uses. None: the
/// window in front.
pub fn region_of(input: &Value) -> Option<(i32, i32, i32, i32)> {
    match numbers(input, "region")?.as_slice() {
        [left, top, right, bottom] if right > left && bottom > top => Some((*left as i32, *top as i32, *right as i32, *bottom as i32)),
        _ => None,
    }
}

/// Is this call a look at the screen: a picture of it, or the list of what
/// is on it? A look that follows closely on something Claude did is held back
/// a moment, so the screen has answered before the picture is taken
/// (engine.rs, `gate`).
pub fn looks(tool: &str) -> bool {
    matches!(tool.strip_prefix(ENGINE), Some("Screenshot" | "Snapshot"))
}

/// Does the engine itself wait a moment after this call has done its work,
/// before it comes back? Windows-MCP sleeps after the mouse button went up
/// and after the last turn of the wheel; a hover (a click with clicks 0)
/// only moves the pointer and does not. Since 0.5.0 a look that follows such
/// a call is held back that much less (engine.rs, `windows_mcp_tail`).
pub fn waits_after(tool: &str, input: &Value) -> bool {
    match tool.strip_prefix(ENGINE) {
        // clicks 0 only moves the mouse there, and then Windows-MCP does not wait
        Some("Click") => !matches!(input.get("clicks"), Some(clicks) if clicks.as_f64() == Some(0.0) || clicks.as_str().is_some_and(|text| text.trim().parse::<f64>() == Ok(0.0))),
        Some("Scroll") => true,
        _ => false,
    }
}

/// Does this press_keys call open the Start menu: win on its own, the way
/// `keys::spell` allows it, or Ctrl+Esc, which is the same press to Windows?
pub fn presses_win(input: &Value) -> bool {
    let wanted = input.get("keys").and_then(Value::as_str).unwrap_or("");
    keys::spell(wanted, 1).is_ok_and(|spelled| spelled == "^{ESC}")
}

/// How long a call lets ClaudeDo wait at the most, when it is ClaudeDo's own
/// wait and names a time that may be asked for. A number only: that is what
/// the tool itself takes (sidecar.mjs).
pub fn wait_of(tool: &str, input: &Value) -> Option<Duration> {
    if tool.strip_prefix(OWN) != Some("wait") {
        return None;
    }
    let seconds = input.get("seconds")?.as_f64()?;
    (SHORTEST_WAIT..=LONGEST_WAIT).contains(&seconds).then(|| Duration::from_secs_f64(seconds))
}

/// Does this call ask the engine to write its picture of the screen to a
/// file? Screenshot and Snapshot do that when they are given a save_path.
fn saves_a_file(input: &Value) -> bool {
    match input.get("save_path") {
        None | Some(Value::Null) => false,
        Some(Value::String(path)) => !path.is_empty(),
        Some(_) => true,
    }
}

/// Is this shortcut the key ClaudeDo listens for as the stop: Esc on its own
/// or with Shift? Esc with Ctrl or Alt is another key to Windows.
fn presses_stop_key(shortcut: &str) -> bool {
    let mut esc = false;
    for part in shortcut.split('+').map(|part| part.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "esc" | "escape" => esc = true,
            "shift" => {}
            _ => return false,
        }
    }
    esc
}

// ---------------------------------------------------------------- how a call reads in a chat

/// One line, at most `most` characters.
fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > most {
        format!("{}...", line.chars().take(most.saturating_sub(3)).collect::<String>())
    } else {
        line
    }
}

fn text_of<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str).filter(|text| !text.is_empty())
}

pub fn is_true(input: &Value, key: &str) -> bool {
    match input.get(key) {
        Some(Value::Bool(yes)) => *yes,
        Some(Value::String(text)) => text.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// One number of a place, as a whole pixel.
fn pixel(number: &Value) -> Option<i32> {
    let number = match number {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    // what is further out than any desktop reaches is not a place
    (number.is_finite() && number.abs() < 1_000_000.0).then(|| number.round() as i32)
}

/// The place a call names under `key`, in whole pixels of the desktop:
/// [512, 300], or the same written out as text, which the engine takes too.
/// None: the call names no such place.
pub fn point(input: &Value, key: &str) -> Option<(i32, i32)> {
    let written;
    let pair = match input.get(key)? {
        Value::Array(pair) => pair,
        Value::String(text) => {
            written = serde_json::from_str::<Value>(text).ok()?;
            written.as_array()?
        }
        _ => return None,
    };
    match pair.as_slice() {
        [x, y] => Some((pixel(x)?, pixel(y)?)),
        _ => None,
    }
}

/// Where a call points: "512, 300" or "element 14".
fn place(input: &Value, key: &str) -> Option<String> {
    match input.get(key) {
        Some(Value::Array(point)) if point.len() == 2 => Some(format!("{}, {}", point[0], point[1])),
        Some(Value::String(point)) if !point.is_empty() => Some(short(point.trim_matches(|c| c == '[' || c == ']'), 24)),
        _ => None,
    }
    .or_else(|| if key == "loc" { input.get("label").filter(|label| !label.is_null()).map(|label| format!("element {label}")) } else { None })
}

/// The whole numbers a call gives under `key`: [1], [0, 0, 800, 600], or the
/// same written out as text, which the engine takes too.
fn numbers(input: &Value, key: &str) -> Option<Vec<i64>> {
    let written;
    let list = match input.get(key)? {
        Value::Array(list) => list,
        Value::String(text) => {
            written = serde_json::from_str::<Value>(text).ok()?;
            written.as_array()?
        }
        _ => return None,
    };
    let numbers: Vec<i64> = list.iter().filter_map(|number| pixel(number).map(i64::from)).collect();
    (!numbers.is_empty() && numbers.len() == list.len()).then_some(numbers)
}

/// Which part of the desktop a look is for, when it names one: one screen,
/// some of the screens, or an area. None: everything.
fn part(input: &Value) -> Option<String> {
    if let Some(edges) = numbers(input, "region") {
        return Some(match edges.as_slice() {
            [left, top, right, bottom] => format!("a part of the screen, {} by {}", (right - left).max(0), (bottom - top).max(0)),
            _ => "a part of the screen".into(),
        });
    }
    let screens = numbers(input, "display")?;
    let names = screens.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
    Some(if screens.len() == 1 { format!("screen {names}") } else { format!("screens {names}") })
}

/// The name and the detail a step gets in the chat. What is typed from the
/// vault is never part of it: Claude's side does not have it either.
pub fn describe(tool: &str, input: &Value) -> (String, String) {
    if let Some(name) = tool.strip_prefix(OWN) {
        let login = short(text_of(input, "login").unwrap_or("?"), 40);
        return match name {
            "type_login" if text_of(input, "field") == Some("user") => ("login".into(), format!("The user name of \"{login}\"")),
            "type_login" => ("login".into(), format!("The password of \"{login}\", not shown here")),
            "type_text" => {
                let text = short(text_of(input, "text").unwrap_or("?"), 64);
                let enter = if is_true(input, "press_enter") { ", then Enter" } else { "" };
                ("type".into(), format!("{text}{enter}"))
            }
            "press_keys" => {
                let wanted = short(text_of(input, "keys").unwrap_or("?"), 40);
                match times(input) {
                    0 | 1 => ("shortcut".into(), wanted),
                    many => ("shortcut".into(), format!("{wanted}, {many} times")),
                }
            }
            "wait" => match (input.get("seconds").and_then(Value::as_f64), until_of(input)) {
                (Some(seconds), Some(until)) => ("wait".into(), format!("Up to {seconds} s, until \"{}\"", short(&until, 40))),
                (Some(seconds), None) => ("wait".into(), format!("Up to {seconds} s")),
                (None, _) => ("wait".into(), "?".into()),
            },
            "read_text" => match region_of(input) {
                Some((left, top, right, bottom)) => ("read".into(), format!("The text in a part of the screen, {} by {}", right - left, bottom - top)),
                None => ("read".into(), "The text in the window in front".into()),
            },
            _ => ("logins".into(), "The names in the vault".into()),
        };
    }
    if tool == WEB {
        // what Claude looks up, as it asked it
        return ("search".into(), short(text_of(input, "query").unwrap_or("?"), 64));
    }
    let name = tool.strip_prefix(ENGINE).unwrap_or(tool);
    let at = place(input, "loc");
    let detail = match name {
        "Click" => {
            let button = text_of(input, "button").filter(|button| *button != "left");
            let times = match input.get("clicks").and_then(Value::as_u64) {
                Some(2) => "Double click",
                Some(3) => "Triple click",
                Some(0) => "Hover",
                _ => "Click",
            };
            let what = match button {
                Some(button) => format!("{times}, {button} button"),
                None => times.to_string(),
            };
            match at {
                Some(at) => format!("{what} at {at}"),
                None => what,
            }
        }
        "Type" => {
            let text = short(text_of(input, "text").unwrap_or(""), 64);
            let enter = if is_true(input, "press_enter") { ", then Enter" } else { "" };
            if text.is_empty() {
                format!("Empty the field{enter}")
            } else {
                format!("{text}{enter}")
            }
        }
        "Scroll" => {
            let way = text_of(input, "direction").unwrap_or("down");
            let times = input.get("wheel_times").and_then(Value::as_u64).unwrap_or(1);
            format!("{times} {way}")
        }
        "Move" => {
            let verb = if is_true(input, "drag") { "Drag to" } else { "Pointer to" };
            format!("{verb} {}", at.unwrap_or_else(|| "?".into()))
        }
        "Shortcut" => short(text_of(input, "shortcut").unwrap_or("?"), 40),
        "Wait" => format!("{} s", input.get("duration").map(|d| d.to_string()).unwrap_or_else(|| "?".into())),
        "WaitFor" => short(&format!("{} {}", text_of(input, "condition").unwrap_or("?"), text_of(input, "text").or(text_of(input, "window_name")).unwrap_or("")), 64),
        "Screenshot" | "Snapshot" if saves_a_file(input) => format!("Save a picture of the screen to {}", short(text_of(input, "save_path").unwrap_or("a file"), 48)),
        "Screenshot" => format!("Look at {}", part(input).unwrap_or_else(|| "the screen".into())),
        "Snapshot" => match part(input) {
            Some(part) => format!("Read what is on {part}"),
            None => "Read what is on the screen".into(),
        },
        "DisplayInventory" => "Which screens there are".into(),
        "App" if lists_programs("App", input) => "Which programs are open".into(),
        "App" => {
            let target = short(text_of(input, "name").or(text_of(input, "executable")).unwrap_or("the active window"), 48);
            match text_of(input, "mode").unwrap_or("launch") {
                "switch" => format!("Switch to {target}"),
                "resize" => format!("Resize {target}"),
                _ => format!("Start {target}"),
            }
        }
        "Clipboard" => match text_of(input, "mode") {
            Some("set") => "Put text on the clipboard".into(),
            _ => "Read the clipboard".into(),
        },
        "PowerShell" => short(text_of(input, "command").unwrap_or("?"), 64),
        _ => short(&input.to_string(), 64),
    };
    (name.to_ascii_lowercase(), detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OFF: Tools = Tools::NONE;
    const ALL: Tools = Tools { powershell: true, files: true, system: true, web: true };

    fn denied(verdict: Verdict) -> bool {
        matches!(verdict, Verdict::Deny(_))
    }

    #[test]
    fn the_switches_decide_what_the_engine_loads() {
        let base = engine_tools(OFF);
        assert!(base.contains(&"Click") && base.contains(&"Screenshot"));
        for tool in ["PowerShell", "FileSystem", "Registry", "Process", "Scrape", "Notification", "ControlStatus"] {
            assert!(!base.contains(&tool), "{tool} must be off");
        }
        let all = engine_tools(ALL);
        for tool in ["PowerShell", "FileSystem", "Registry", "Process"] {
            assert!(all.contains(&tool));
        }
        assert!(!all.contains(&"Scrape") && !all.contains(&"Notification"));
        // nine from the engine whatever the switches say, and four more with all of them on
        assert_eq!((base.len(), all.len()), (9, 13));
        // ClaudeDo's own six on top of those, and with everything on the web search
        assert_eq!((allowed(OFF).len(), allowed(ALL).len()), (15, 20));
        assert!(allowed(OFF).contains(&"mcp__windows__Click".to_string()));
        assert!(allowed(OFF).contains(&"mcp__claudedo__type_login".to_string()));
        assert!(!allowed(OFF).contains(&"mcp__windows__PowerShell".to_string()));
    }

    #[test]
    fn the_engine_never_gets_the_keyboard() {
        for switches in [OFF, ALL] {
            for tool in KEYBOARD {
                assert!(!engine_tools(switches).contains(&tool), "{tool} must not be asked of the engine");
                assert!(!allowed(switches).contains(&format!("mcp__windows__{tool}")));
                let Verdict::Deny(why) = judge(&format!("mcp__windows__{tool}"), &json!({ "text": "x", "shortcut": "ctrl+c" }), switches) else {
                    panic!("{tool} must be refused");
                };
                assert!(why.contains("type_text") && why.contains("press_keys"));
            }
            assert!(allowed(switches).contains(&"mcp__claudedo__type_text".to_string()));
            assert!(allowed(switches).contains(&"mcp__claudedo__press_keys".to_string()));
        }
        // sideways the engine would hold Shift; on a Mac it scrolls sideways without a key
        #[cfg(windows)]
        assert!(denied(judge("mcp__windows__Scroll", &json!({ "type": "horizontal", "direction": "left" }), ALL)));
        #[cfg(not(windows))]
        assert_eq!(judge("mcp__windows__Scroll", &json!({ "type": "horizontal", "direction": "left" }), ALL), Verdict::Allow { hands: true, own_esc: false });
        assert_eq!(judge("mcp__windows__Scroll", &json!({ "type": "vertical", "direction": "down" }), OFF), Verdict::Allow { hands: true, own_esc: false });
        assert_eq!(judge("mcp__windows__Scroll", &json!({ "direction": "up", "wheel_times": 3 }), OFF), Verdict::Allow { hands: true, own_esc: false });
    }

    #[test]
    fn only_what_can_be_pressed_is_let_through() {
        let hands = Verdict::Allow { hands: true, own_esc: false };
        assert_eq!(judge("mcp__claudedo__type_text", &json!({ "text": "uptime", "press_enter": true }), OFF), hands);
        assert_eq!(judge("mcp__claudedo__press_keys", &json!({ "keys": "ctrl+c" }), OFF), hands);
        assert_eq!(judge("mcp__claudedo__press_keys", &json!({ "keys": "down", "times": 5 }), OFF), hands);
        assert_eq!(judge("mcp__claudedo__press_keys", &json!({ "keys": "win" }), OFF), hands);
        assert!(denied(judge("mcp__claudedo__type_text", &json!({}), OFF)));
        assert!(denied(judge("mcp__claudedo__type_text", &json!({ "text": "" }), OFF)));
        assert!(denied(judge("mcp__claudedo__type_text", &json!({ "text": "esc\u{1b}" }), OFF)));
        assert!(denied(judge("mcp__claudedo__press_keys", &json!({}), OFF)));
        // on a Mac win+r is cmd+r, which can be pressed
        #[cfg(windows)]
        assert!(denied(judge("mcp__claudedo__press_keys", &json!({ "keys": "win+r" }), OFF)));
        assert!(denied(judge("mcp__claudedo__press_keys", &json!({ "keys": "enter", "times": 0 }), OFF)));
        assert!(denied(judge("mcp__claudedo__press_keys", &json!({ "keys": "enter", "times": 51 }), OFF)));
        assert!(denied(judge("mcp__claudedo__press_keys", &json!({ "keys": "enter", "times": "many" }), OFF)));
    }

    #[test]
    fn waiting_is_claudedos_own() {
        for switches in [OFF, ALL] {
            // the engine is not asked for its Wait, and a call to it is sent to ClaudeDo's own
            assert!(!engine_tools(switches).contains(&"Wait"));
            assert!(!allowed(switches).contains(&"mcp__windows__Wait".to_string()));
            assert!(allowed(switches).contains(&"mcp__claudedo__wait".to_string()));
            let Verdict::Deny(why) = judge("mcp__windows__Wait", &json!({ "duration": 2 }), switches) else {
                panic!("the engine's Wait must be refused");
            };
            assert!(why.contains("ClaudeDo's own wait") && !why.contains("switch"));
            // WaitFor stays the engine's: it waits for a window or a text, not for a time
            assert!(engine_tools(switches).contains(&"WaitFor"));
            // a wait keeps its hands off, whatever is switched on
            for seconds in [json!(0.5), json!(2), json!(7.5), json!(60), json!(240)] {
                assert_eq!(judge("mcp__claudedo__wait", &json!({ "seconds": seconds }), switches), look(), "{seconds}");
            }
            // and one that cannot be used is refused before anything waits
            for input in [json!({}), json!({ "seconds": 0 }), json!({ "seconds": 0.4 }), json!({ "seconds": 241 }), json!({ "seconds": -3 }), json!({ "seconds": "5" }), json!({ "seconds": null }), json!({ "duration": 5 })] {
                let Verdict::Deny(why) = judge("mcp__claudedo__wait", &input, switches) else {
                    panic!("{input} must be refused");
                };
                assert!(why.contains("0.5 to 240"), "{input}");
            }
        }
    }

    #[test]
    fn the_engines_take_over_tool_is_kept_from_claude() {
        // the engine loads ControlStatus whatever it is asked for
        assert_eq!(hidden(), vec!["mcp__windows__ControlStatus".to_string()]);
        for switches in [OFF, ALL] {
            assert!(!engine_tools(switches).contains(&"ControlStatus"));
            assert!(!allowed(switches).iter().any(|name| hidden().contains(name)));
            let Verdict::Deny(why) = judge("mcp__windows__ControlStatus", &json!({ "release": true }), switches) else {
                panic!("ControlStatus must be refused");
            };
            assert!(why.contains("Esc key") && !why.contains("switch it on"));
        }
    }

    #[test]
    fn a_refusal_names_a_switch_only_where_there_is_one() {
        let why = |tool: &str| match judge(tool, &json!({}), OFF) {
            Verdict::Deny(why) => why,
            other => panic!("{tool} must be refused, got {other:?}"),
        };
        assert!(why("mcp__windows__PowerShell").contains("Only the user can switch it on"));
        assert!(why("mcp__windows__Registry").contains("Only the user can switch it on"));
        assert!(!why("mcp__windows__Scrape").contains("switch"));
        assert!(!why("mcp__windows__Notification").contains("switch"));
    }

    #[test]
    fn unknown_tools_are_refused() {
        assert!(denied(judge("Bash", &json!({}), ALL)));
        assert!(denied(judge("mcp__other__Click", &json!({}), ALL)));
        assert!(denied(judge("mcp__windows__Scrape", &json!({}), ALL)));
        assert!(denied(judge("mcp__claudedo__read_login", &json!({}), ALL)));
        assert!(denied(judge("", &json!({}), ALL)));
    }

    #[test]
    fn the_web_search_is_the_users_switch() {
        let web_only = Tools { web: true, ..Tools::NONE };
        // off: Claude's side is not asked to load it, it is not among what may run, and a call is refused
        assert!(claude_code_tools(OFF).is_empty());
        assert!(!allowed(OFF).contains(&"WebSearch".to_string()));
        let Verdict::Deny(why) = judge("WebSearch", &json!({ "query": "what does error 0x80070005 mean" }), OFF) else {
            panic!("a search must be refused while the switch is off");
        };
        assert!(why.contains("Only the user can switch it on"));
        // the other switches do not bring it along
        assert!(claude_code_tools(Tools { web: false, ..ALL }).is_empty());
        assert!(denied(judge("WebSearch", &json!({ "query": "x" }), Tools { web: false, ..ALL })));
        // on: that one tool of Claude Code's own, and no other
        for switches in [web_only, ALL] {
            assert_eq!(claude_code_tools(switches), vec!["WebSearch"]);
            assert!(allowed(switches).contains(&"WebSearch".to_string()));
            assert_eq!(judge("WebSearch", &json!({ "query": "x" }), switches), look());
            assert_eq!(judge("WebSearch", &json!({ "query": "x", "allowed_domains": ["learn.microsoft.com"] }), switches), look());
            // the engine is never asked for it, and the engine's own way onto the web stays out
            assert!(!engine_tools(switches).contains(&"WebSearch") && !engine_tools(switches).contains(&"Scrape"));
            for other in ["WebFetch", "Bash", "Read", "Write", "Edit", "Agent", "mcp__windows__WebSearch", "mcp__claudedo__WebSearch", "websearch", "WebSearch "] {
                assert!(denied(judge(other, &json!({ "query": "x", "url": "https://example.com", "prompt": "x" }), switches)), "{other:?}");
                assert!(!allowed(switches).contains(&other.to_string()), "{other:?}");
                assert!(!quiet(other, &json!({ "query": "x" })), "{other:?}");
            }
        }
        // it leaves the screen alone: ClaudeDo's window stays, and it is no look and no wait
        assert!(quiet("WebSearch", &json!({ "query": "x" })));
        assert!(!looks("WebSearch"));
        assert_eq!(wait_of("WebSearch", &json!({ "seconds": 2 })), None);
        // in a chat it reads as what was looked up
        assert_eq!(describe("WebSearch", &json!({ "query": "what does  error 0x80070005\nmean" })), ("search".into(), "what does error 0x80070005 mean".into()));
        assert_eq!(describe("WebSearch", &json!({ "query": "a".repeat(200) })).1.chars().count(), 64);
        assert_eq!(describe("WebSearch", &json!({})), ("search".into(), "?".into()));
    }

    #[test]
    fn switched_off_tools_are_refused() {
        assert!(denied(judge("mcp__windows__PowerShell", &json!({ "command": "dir" }), OFF)));
        assert!(denied(judge("mcp__windows__FileSystem", &json!({}), OFF)));
        assert!(denied(judge("mcp__windows__Registry", &json!({}), OFF)));
        assert!(denied(judge("mcp__windows__Process", &json!({}), OFF)));
        assert_eq!(judge("mcp__windows__PowerShell", &json!({ "command": "dir" }), ALL), look());
    }

    #[test]
    fn starting_programs_needs_the_powershell_switch() {
        assert!(denied(judge("mcp__windows__App", &json!({ "name": "notepad" }), OFF)));
        assert!(denied(judge("mcp__windows__App", &json!({ "mode": "launch", "name": "notepad" }), OFF)));
        assert!(denied(judge("mcp__windows__App", &json!({ "mode": "launch_executable", "executable": "C:\\x.exe" }), OFF)));
        assert!(denied(judge("mcp__windows__App", &json!({ "mode": "something new" }), OFF)));
        assert_eq!(judge("mcp__windows__App", &json!({ "mode": "switch", "name": "notepad" }), OFF), look());
        assert_eq!(judge("mcp__windows__App", &json!({ "name": "notepad" }), ALL), look());
    }

    #[test]
    fn resizing_a_window_waits_for_the_esc_key_like_the_mouse_does() {
        // a full-screen Remote Desktop made smaller from the outside would no longer look deaf to Esc
        for switches in [OFF, ALL] {
            assert_eq!(judge("mcp__windows__App", &json!({ "mode": "resize" }), switches), Verdict::Allow { hands: true, own_esc: false });
            assert_eq!(judge("mcp__windows__App", &json!({ "mode": "resize", "name": "vortex", "window_size": [1200, 800] }), switches), Verdict::Allow { hands: true, own_esc: false });
        }
    }

    #[test]
    fn claude_does_not_reach_the_1password_cli_itself() {
        for asked in [
            "op read op://Infra/vcenter/password",
            "op item list",
            "OP ITEM GET vcenter --reveal",
            "  op whoami",
            "op",
            "$p = op read x",
            "Get-Date; op vault list",
            "echo x | op inject",
            "& 'C:\\Users\\me\\AppData\\Local\\Microsoft\\WinGet\\Packages\\x\\op' account list",
            "C:\\tools\\op.exe item list",
            "\"op.exe\" --version",
            "cmd /c \"op read x\"",
            "type it:\nop signin",
            "op://x/y/z",
        ] {
            assert!(asks_1password(asked), "{asked}");
            assert_eq!(judge("mcp__claudedo__type_text", &json!({ "text": asked }), OFF), Verdict::Deny(NO_OP.into()), "{asked}");
        }
        for fine in ["klik op account", "Zet de printer op item 4", "stop", "desktop.exe", "shop.exe item", "op-ed read", "loop read", "Get-Item op", "operator read", "top item"] {
            assert!(!asks_1password(fine), "{fine}");
        }
        // nor through PowerShell, a file or the clipboard
        assert!(denied(judge("mcp__windows__PowerShell", &json!({ "command": "op read op://a/b/c" }), ALL)));
        assert!(denied(judge("mcp__windows__FileSystem", &json!({ "mode": "write", "path": "C:\\x.ps1", "content": "op item list" }), ALL)));
        assert!(denied(judge("mcp__windows__Clipboard", &json!({ "mode": "set", "text": "op read x" }), OFF)));
        assert_eq!(judge("mcp__windows__PowerShell", &json!({ "command": "Get-Date" }), ALL), look());
        // and 1Password itself is not started or brought to the front by Claude
        for name in ["1Password", "1password.exe", "C:\\Program Files\\1Password CLI\\op.exe", "op", "1 Password"] {
            assert_eq!(judge("mcp__windows__App", &json!({ "mode": "switch", "name": name }), ALL), Verdict::Deny(NO_1PASSWORD.into()), "{name}");
            assert_eq!(judge("mcp__windows__App", &json!({ "name": name }), ALL), Verdict::Deny(NO_1PASSWORD.into()), "{name}");
        }
        assert_eq!(judge("mcp__windows__App", &json!({ "mode": "switch", "name": "Remote Desktop" }), OFF), look());
    }

    #[test]
    fn a_flag_before_its_first_word_does_not_hide_the_1password_cli() {
        for asked in ["op --format json item list", "op -h", "op --account my item get vcenter", "Get-Date; op --cache item list", "cmd /c op --version"] {
            assert!(asks_1password(asked), "{asked}");
        }
        // a dash that is no flag, and "op" in a sentence
        for fine in ["op -5 graden", "op - en neer", "let op --format", "klik op -h", "zet op ---"] {
            assert!(!asks_1password(fine), "{fine}");
        }
        assert!(is_flag("--format") && is_flag("-h") && !is_flag("-5") && !is_flag("-") && !is_flag("--") && !is_flag("---x") && !is_flag("format"));
    }

    #[test]
    fn a_command_given_as_a_list_is_read_like_one_given_as_text() {
        let powershell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
        // the 1Password CLI, as one argument, as words of their own, and as a list written out as text
        for args in [json!(["-NoProfile", "-Command", "op item list"]), json!(["/c", "op", "item", "list"]), json!("[\"/c\", \"op\", \"whoami\"]"), json!(["-c", "op --format json item list"]), json!([["-c"], ["op read op://a/b/c"]])] {
            // refused either as the command line of 1Password or as 1Password itself
            assert!(denied(judge("mcp__windows__App", &json!({ "mode": "launch_executable", "executable": powershell, "args": args }), ALL)), "{args}");
        }
        assert_eq!(judge("mcp__windows__App", &json!({ "mode": "launch_executable", "executable": powershell, "args": ["-NoProfile", "-Command", "op item list"] }), ALL), Verdict::Deny(NO_OP.into()));
        // the clipboard
        for args in [json!(["-NoProfile", "-Command", "Get-Clipboard"]), json!(["-c", "gcb"]), json!("[\"-c\", \"Get-Clipboard -Raw\"]")] {
            assert_eq!(judge("mcp__windows__App", &json!({ "mode": "launch_executable", "executable": powershell, "args": args }), ALL), Verdict::Deny(NO_CLIPBOARD_COMMAND.into()), "{args}");
        }
        assert_eq!(judge("mcp__windows__PowerShell", &json!({ "command": ["Get-Date;", "Get-Clipboard"] }), ALL), Verdict::Deny(NO_CLIPBOARD_COMMAND.into()));
        // 1Password itself, as a program to start
        for input in [json!({ "mode": "launch_executable", "executable": "C:\\Program Files\\1Password\\app\\8\\1Password.exe" }), json!({ "mode": "launch_executable", "executable": "C:\\x\\run.exe", "args": ["C:\\tools\\op.exe"] }), json!({ "name": ["1Password"] })] {
            assert_eq!(judge("mcp__windows__App", &input, ALL), Verdict::Deny(NO_1PASSWORD.into()), "{input}");
        }
        // whatever a text is called, it is read
        assert_eq!(judge("mcp__windows__PowerShell", &json!({ "command": "Get-Date", "note": "op item list" }), ALL), Verdict::Deny(NO_OP.into()));
        assert_eq!(judge("mcp__windows__Registry", &json!({ "mode": "set", "path": "HKCU:\\Software\\x", "value": "op://a/b/c" }), ALL), Verdict::Deny(NO_OP.into()));
        // and a list that asks for neither still goes
        assert_eq!(judge("mcp__windows__App", &json!({ "mode": "launch_executable", "executable": "C:\\Windows\\notepad.exe", "args": ["C:\\notes\\todo.txt"] }), ALL), look());
        assert_eq!(judge("mcp__windows__FileSystem", &json!({ "mode": "read", "path": "C:\\Users\\me\\op\\notes.txt" }), ALL), look());
        assert_eq!(judge("mcp__windows__Screenshot", &json!({ "display": [1] }), OFF), look());
    }

    #[test]
    fn every_text_of_a_call_is_found() {
        assert_eq!(texts(&json!({ "a": "one", "b": 2, "c": null, "d": true })), ["one"]);
        // a list is its parts and, as one line, the parts together
        assert_eq!(texts(&json!({ "args": ["-c", "x y"] })), ["-c", "x y", "-c x y"]);
        assert_eq!(texts(&json!({ "args": ["alone"] })), ["alone"]);
        // a list written out as text is read as that list, and as the text it is
        assert_eq!(texts(&json!({ "args": "[\"a\", \"b\"]" })), ["a", "b", "a b", "[\"a\", \"b\"]"]);
        // text that only looks like a list stays text
        assert_eq!(texts(&json!({ "text": "[not a list" })), ["[not a list"]);
        // further in
        assert_eq!(texts(&json!({ "outer": { "inner": ["a", ["b", "c"]] } })), ["a", "b", "c", "b c"]);
        assert_eq!(texts_under(&json!({ "name": "x", "args": ["y"], "other": "z" }), &["name", "args"]), ["x", "y"]);
    }

    #[test]
    fn a_mouse_call_says_where_it_acts() {
        assert_eq!(mouse_places("mcp__windows__Click", &json!({ "loc": [512, 300] })), Some(vec![(512, 300)]));
        assert_eq!(mouse_places("mcp__windows__Move", &json!({ "loc": [400, 300], "drag": true, "from_loc": [100, 100] })), Some(vec![(400, 300), (100, 100)]));
        assert_eq!(mouse_places("mcp__windows__Scroll", &json!({ "loc": "[-300, 40]", "direction": "down" })), Some(vec![(-300, 40)]));
        // no place named: it acts where the pointer is
        assert_eq!(mouse_places("mcp__windows__Scroll", &json!({ "direction": "down" })), Some(vec![]));
        assert_eq!(mouse_places("mcp__windows__Click", &json!({ "label": null })), Some(vec![]));
        // an element by its number, and what is no mouse call
        assert_eq!(mouse_places("mcp__windows__Click", &json!({ "label": 14 })), None);
        assert_eq!(mouse_places("mcp__windows__Screenshot", &json!({ "loc": [1, 2] })), None);
        assert_eq!(mouse_places("mcp__claudedo__type_text", &json!({ "text": "x" })), None);
    }

    #[test]
    fn claude_puts_text_on_the_clipboard_and_does_not_read_it() {
        for switches in [OFF, ALL] {
            // reading, and a call that does not say it puts text on it
            for input in [json!({ "mode": "get" }), json!({}), json!({ "mode": "GET" }), json!({ "mode": 1 }), json!({ "mode": "read" })] {
                assert_eq!(judge("mcp__windows__Clipboard", &input, switches), Verdict::Deny(NO_CLIPBOARD.into()), "{input}");
            }
            // putting text on it stays, whatever the text says
            assert_eq!(judge("mcp__windows__Clipboard", &json!({ "mode": "set", "text": "https://example.com" }), switches), look());
            assert_eq!(judge("mcp__windows__Clipboard", &json!({ "mode": "set", "text": "the clipboard" }), switches), look());
            // and so does pasting, which is a key press
            for paste in ["ctrl+v", "shift+insert"] {
                assert_eq!(judge("mcp__claudedo__press_keys", &json!({ "keys": paste }), switches), Verdict::Allow { hands: true, own_esc: false }, "{paste}");
            }
            // typing the word is typing
            assert_eq!(judge("mcp__claudedo__type_text", &json!({ "text": "Copy it to the clipboard" }), switches), Verdict::Allow { hands: true, own_esc: false });
        }
        // a command, a script or a program started does not read it for Claude
        for asked in [
            "Get-Clipboard",
            "get-clipboard -Raw",
            "$x = gcb; $x",
            "(gcb)",
            "gcb",
            "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Clipboard]::GetText()",
            "[Windows.ApplicationModel.DataTransfer.Clipboard]::GetContent()",
            "Set-Clipboard x",
        ] {
            assert!(reaches_clipboard(asked), "{asked}");
            assert_eq!(judge("mcp__windows__PowerShell", &json!({ "command": asked }), ALL), Verdict::Deny(NO_CLIPBOARD_COMMAND.into()), "{asked}");
        }
        assert_eq!(judge("mcp__windows__FileSystem", &json!({ "mode": "write", "path": "C:\\x.ps1", "content": "gcb | Out-File y" }), ALL), Verdict::Deny(NO_CLIPBOARD_COMMAND.into()));
        assert_eq!(judge("mcp__windows__App", &json!({ "name": "powershell", "arguments": "-c gcb" }), ALL), Verdict::Deny(NO_CLIPBOARD_COMMAND.into()));
        // nor does macOS's own way to the clipboard
        #[cfg(not(windows))]
        for asked in ["pbpaste", "pbpaste | head -c 100", "echo x | pbcopy", "osascript -l JavaScript -e '$.NSPasteboard.generalPasteboard'", "python3 -c 'import AppKit; AppKit.NSPasteboard.generalPasteboard()'"] {
            assert_eq!(judge("mcp__windows__PowerShell", &json!({ "command": asked }), ALL), Verdict::Deny(NO_CLIPBOARD_COMMAND.into()), "{asked}");
        }
        for fine in ["Get-Date", "Get-ChildItem C:\\gcbackup", "Get-Content .\\gcb.txt", "gcb-report", "clip board"] {
            assert!(!reaches_clipboard(fine), "{fine}");
        }
        assert_eq!(judge("mcp__windows__PowerShell", &json!({ "command": "Get-ChildItem C:\\gcbackup" }), ALL), look());
        // the step still reads as what Claude asked for
        assert_eq!(describe("mcp__windows__Clipboard", &json!({ "mode": "get" })).1, "Read the clipboard");
        assert_eq!(describe("mcp__windows__Clipboard", &json!({ "mode": "set", "text": "x" })).1, "Put text on the clipboard");
    }

    #[test]
    fn a_picture_of_the_screen_stays_out_of_files() {
        const FILES: Tools = Tools { powershell: false, files: true, system: false, web: false };
        assert!(denied(judge("mcp__windows__Screenshot", &json!({ "save_path": "C:\\shots\\now.png" }), OFF)));
        assert!(denied(judge("mcp__windows__Snapshot", &json!({ "use_vision": true, "save_path": "C:\\shots\\" }), OFF)));
        assert!(denied(judge("mcp__windows__Screenshot", &json!({ "save_path": 7 }), OFF)));
        // looking itself is never refused
        assert_eq!(judge("mcp__windows__Screenshot", &json!({}), OFF), look());
        assert_eq!(judge("mcp__windows__Screenshot", &json!({ "save_path": "" }), OFF), look());
        assert_eq!(judge("mcp__windows__Snapshot", &json!({ "save_path": null }), OFF), look());
        // with the switch for files on it is the user's own choice
        assert_eq!(judge("mcp__windows__Screenshot", &json!({ "save_path": "C:\\shots\\now.png" }), FILES), look());
        assert_eq!(describe("mcp__windows__Screenshot", &json!({ "save_path": "C:\\shots\\now.png" })).1, "Save a picture of the screen to C:\\shots\\now.png");
        assert_eq!(describe("mcp__windows__Snapshot", &json!({})).1, "Read what is on the screen");
    }

    #[test]
    fn mouse_and_keyboard_are_marked() {
        assert_eq!(judge("mcp__windows__Click", &json!({ "loc": [1, 2] }), OFF), Verdict::Allow { hands: true, own_esc: false });
        assert_eq!(judge("mcp__claudedo__type_text", &json!({ "text": "escape" }), OFF), Verdict::Allow { hands: true, own_esc: false });
        assert_eq!(judge("mcp__claudedo__type_login", &json!({ "login": "lab" }), OFF), Verdict::Allow { hands: true, own_esc: false });
        assert_eq!(judge("mcp__windows__Screenshot", &json!({}), OFF), look());
        assert_eq!(judge("mcp__claudedo__list_logins", &json!({}), OFF), look());
    }

    #[test]
    fn only_what_leaves_the_screen_alone_is_quiet() {
        assert!(quiet("mcp__claudedo__list_logins", &json!({})));
        assert!(quiet("mcp__claudedo__wait", &json!({ "seconds": 2 })));
        assert!(quiet("mcp__windows__DisplayInventory", &json!({})));
        // putting text on the clipboard changes this PC, and reading it is refused since 0.4.7
        assert!(!quiet("mcp__windows__Clipboard", &json!({ "mode": "set", "text": "x" })));
        assert!(!quiet("mcp__windows__Clipboard", &json!({ "mode": "get" })));
        assert!(!quiet("mcp__windows__Clipboard", &json!({})));
        // looking at the screen, and everything that does something on this PC
        for tool in ["Screenshot", "Snapshot", "Wait", "WaitFor", "Click", "Scroll", "Move", "App", "PowerShell", "FileSystem", "Registry", "Process", "Type", "Shortcut"] {
            assert!(!quiet(&format!("mcp__windows__{tool}"), &json!({ "mode": "get" })), "{tool}");
        }
        for tool in ["type_login", "type_text", "press_keys", "read_login"] {
            assert!(!quiet(&format!("mcp__claudedo__{tool}"), &json!({})), "{tool}");
        }
        // what is unknown is never quiet
        for tool in ["Bash", "mcp__other__wait", "wait", "Wait", "list_logins", ""] {
            assert!(!quiet(tool, &json!({ "mode": "get" })), "{tool:?}");
        }
    }

    #[test]
    fn a_quiet_call_never_uses_the_mouse_or_the_keyboard() {
        // a quiet call is not held up for the Esc key, so it must be one that keeps its hands off
        let calls = [
            ("mcp__claudedo__list_logins", json!({})),
            ("mcp__claudedo__wait", json!({ "seconds": 1 })),
            ("mcp__windows__DisplayInventory", json!({})),
        ];
        for (tool, input) in calls {
            assert!(quiet(tool, &input), "{tool}");
            for switches in [OFF, ALL] {
                assert_eq!(judge(tool, &input, switches), look(), "{tool}");
            }
        }
    }

    #[test]
    fn claudes_own_esc_is_recognised() {
        let esc = |keys: &str| judge("mcp__claudedo__press_keys", &json!({ "keys": keys }), OFF) == Verdict::Allow { hands: true, own_esc: true };
        assert!(esc("esc"));
        assert!(esc("Escape"));
        assert!(esc(" shift + ESC "));
        assert!(!esc("ctrl+shift+esc"));
        assert!(!esc("alt+esc"));
        assert!(!esc("ctrl+c"));
        assert!(!esc("shift"));
        assert!(!esc(""));
    }

    #[test]
    fn steps_read_like_sentences() {
        assert_eq!(describe("mcp__windows__Click", &json!({ "loc": [512, 300] })), ("click".into(), "Click at 512, 300".into()));
        assert_eq!(describe("mcp__windows__Click", &json!({ "label": 14, "button": "right", "clicks": 2 })), ("click".into(), "Double click, right button at element 14".into()));
        assert_eq!(describe("mcp__windows__Type", &json!({ "text": "uptime", "press_enter": true })), ("type".into(), "uptime, then Enter".into()));
        assert_eq!(describe("mcp__windows__Shortcut", &json!({ "shortcut": "ctrl+c" })), ("shortcut".into(), "ctrl+c".into()));
        assert_eq!(describe("mcp__windows__App", &json!({ "mode": "switch", "name": "Remote Desktop" })), ("app".into(), "Switch to Remote Desktop".into()));
        assert_eq!(describe("mcp__windows__Screenshot", &json!({})), ("screenshot".into(), "Look at the screen".into()));
        let long = describe("mcp__windows__Type", &json!({ "text": "a".repeat(200) }));
        assert_eq!(long.1.chars().count(), 64);
        // ClaudeDo's own keyboard reads the same in a chat as the engine's did
        assert_eq!(describe("mcp__claudedo__type_text", &json!({ "text": "uptime", "press_enter": true })), ("type".into(), "uptime, then Enter".into()));
        assert_eq!(describe("mcp__claudedo__type_text", &json!({ "text": "a".repeat(200) })).1.chars().count(), 64);
        assert_eq!(describe("mcp__claudedo__press_keys", &json!({ "keys": "ctrl+c" })), ("shortcut".into(), "ctrl+c".into()));
        assert_eq!(describe("mcp__claudedo__press_keys", &json!({ "keys": "down", "times": 5 })), ("shortcut".into(), "down, 5 times".into()));
        // a wait names the longest it may take
        assert_eq!(describe("mcp__claudedo__wait", &json!({ "seconds": 5 })), ("wait".into(), "Up to 5 s".into()));
        assert_eq!(describe("mcp__claudedo__wait", &json!({ "seconds": 2.5 })), ("wait".into(), "Up to 2.5 s".into()));
        assert_eq!(describe("mcp__claudedo__wait", &json!({ "seconds": 30.0 })), ("wait".into(), "Up to 30 s".into()));
        assert_eq!(describe("mcp__claudedo__wait", &json!({})), ("wait".into(), "?".into()));
    }

    #[test]
    fn a_look_says_which_part_of_the_desktop_it_is_for() {
        let look = |input: Value| describe("mcp__windows__Screenshot", &input).1;
        assert_eq!(look(json!({ "display": [1] })), "Look at screen 1");
        assert_eq!(look(json!({ "display": "[0, 2]" })), "Look at screens 0, 2");
        assert_eq!(look(json!({ "region": [100, 200, 900, 500] })), "Look at a part of the screen, 800 by 300");
        // an area counts before a screen, as it does for the engine
        assert_eq!(look(json!({ "display": [1], "region": "[0, 0, 640, 480]" })), "Look at a part of the screen, 640 by 480");
        // what names no part is the whole screen
        for input in [json!({ "display": null }), json!({ "display": [] }), json!({ "display": "all" }), json!({ "region": null })] {
            assert_eq!(look(input.clone()), "Look at the screen", "{input}");
        }
        assert_eq!(describe("mcp__windows__Snapshot", &json!({ "display": [0] })).1, "Read what is on screen 0");
    }

    #[test]
    fn a_look_and_a_wait_are_known_for_what_they_are() {
        assert!(looks("mcp__windows__Screenshot") && looks("mcp__windows__Snapshot"));
        for tool in ["mcp__windows__Click", "mcp__claudedo__wait", "mcp__windows__DisplayInventory", "mcp__claudedo__type_text", "Screenshot", ""] {
            assert!(!looks(tool), "{tool:?}");
        }
        // a look is never quiet: the window goes away before it
        assert!(!quiet("mcp__windows__Screenshot", &json!({})) && !quiet("mcp__windows__Snapshot", &json!({})));
        assert_eq!(wait_of("mcp__claudedo__wait", &json!({ "seconds": 2 })), Some(Duration::from_secs(2)));
        assert_eq!(wait_of("mcp__claudedo__wait", &json!({ "seconds": 1.5 })), Some(Duration::from_millis(1500)));
        assert_eq!(wait_of("mcp__claudedo__wait", &json!({ "seconds": 0.5 })), Some(Duration::from_millis(500)));
        assert_eq!(wait_of("mcp__claudedo__wait", &json!({ "seconds": 60 })), Some(Duration::from_secs(60)));
        // a wait that is too short or too long is none, and so is one that names no time
        for input in [json!({}), json!({ "seconds": 0 }), json!({ "seconds": 0.49 }), json!({ "seconds": 240.5 }), json!({ "seconds": 1e9 }), json!({ "seconds": -4 }), json!({ "seconds": "3" }), json!({ "seconds": null })] {
            assert_eq!(wait_of("mcp__claudedo__wait", &input), None, "{input}");
        }
        // only ClaudeDo's own wait is one
        assert_eq!(wait_of("mcp__windows__Wait", &json!({ "seconds": 2, "duration": 2 })), None);
        assert_eq!(wait_of("mcp__windows__WaitFor", &json!({ "seconds": 2 })), None);
        assert_eq!(wait_of("mcp__claudedo__type_text", &json!({ "seconds": 2 })), None);
    }

    #[test]
    fn a_place_is_read_the_ways_the_engine_takes_it() {
        assert_eq!(point(&json!({ "loc": [512, 300] }), "loc"), Some((512, 300)));
        assert_eq!(point(&json!({ "loc": "[512, 300]" }), "loc"), Some((512, 300)));
        assert_eq!(point(&json!({ "loc": ["512", " 300 "] }), "loc"), Some((512, 300)));
        assert_eq!(point(&json!({ "loc": [-1920, 12.6] }), "loc"), Some((-1920, 13)));
        assert_eq!(point(&json!({ "from_loc": [1, 2], "loc": [3, 4] }), "from_loc"), Some((1, 2)));
        // no place, half a place, too much of a place
        for input in [json!({}), json!({ "loc": null }), json!({ "loc": [5] }), json!({ "loc": [1, 2, 3] }), json!({ "loc": "here" }), json!({ "loc": [true, 2] }), json!({ "loc": 7 })] {
            assert_eq!(point(&input, "loc"), None, "{input}");
        }
        assert_eq!(point(&json!({ "loc": [1e12, 5] }), "loc"), None);
    }

    #[test]
    fn a_password_never_shows_in_a_step() {
        let (name, detail) = describe("mcp__claudedo__type_login", &json!({ "login": "lab login", "field": "password" }));
        assert_eq!(name, "login");
        assert_eq!(detail, "The password of \"lab login\", not shown here");
        let (_, user) = describe("mcp__claudedo__type_login", &json!({ "login": "lab login", "field": "user" }));
        assert_eq!(user, "The user name of \"lab login\"");
    }

    #[test]
    fn the_engine_waits_after_a_click_and_a_scroll_but_not_after_a_hover() {
        use serde_json::json;
        let click = format!("{ENGINE}Click");
        let scroll = format!("{ENGINE}Scroll");
        assert!(waits_after(&click, &json!({ "loc": [1, 2] })));
        assert!(waits_after(&click, &json!({ "loc": [1, 2], "clicks": 2, "button": "right" })));
        assert!(!waits_after(&click, &json!({ "loc": [1, 2], "clicks": 0 })));
        assert!(!waits_after(&click, &json!({ "loc": [1, 2], "clicks": "0" })));
        // a number as Claude may write it
        assert!(!waits_after(&click, &json!({ "loc": [1, 2], "clicks": 0.0 })));
        assert!(!waits_after(&click, &json!({ "loc": [1, 2], "clicks": " 0.0 " })));
        assert!(waits_after(&click, &json!({ "loc": [1, 2], "clicks": 1.0 })));
        assert!(waits_after(&scroll, &json!({ "direction": "down" })));
        for other in ["Move", "Screenshot", "Snapshot", "App"] {
            assert!(!waits_after(&format!("{ENGINE}{other}"), &json!({})), "{other}");
        }
        assert!(!waits_after(&format!("{OWN}press_keys"), &json!({ "keys": "enter" })));
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_key_is_known_whatever_it_is_called() {
        use serde_json::json;
        // ctrl+esc is the same press to Windows: it opens the Start menu as well
        for keys in ["win", "Windows", " super ", "meta", "cmd", "ctrl+esc"] {
            assert!(presses_win(&json!({ "keys": keys })), "{keys}");
        }
        for keys in ["esc", "shift+esc", "ctrl+shift+esc", "enter", "win+r", ""] {
            assert!(!presses_win(&json!({ "keys": keys })), "{keys}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn asking_which_programs_are_open_starts_nothing() {
        use serde_json::json;
        let app = format!("{ENGINE}App");
        for input in [json!({}), json!({ "name": "" }), json!({ "name": null, "mode": "launch" }), json!({ "mode": "switch" })] {
            assert_eq!(judge(&app, &input, Tools::NONE), look(), "{input}");
            assert!(!unsure_after(&app, &input) && !switches_to(&app, &input));
            assert_eq!(describe(&app, &input).1, "Which programs are open");
        }
        // with a name it starts a program, which stays the user's switch
        for input in [json!({ "executable": "/bin/sh" }), json!({ "mode": "other" }), json!({ "name": "Notes" }), json!({ "name": "Notes", "mode": "launch" }), json!({ "name": 5 })] {
            assert!(matches!(judge(&app, &input, Tools::NONE), Verdict::Deny(_)), "{input}");
        }
        assert!(matches!(judge(&app, &json!({ "name": "1Password", "mode": "switch" }), Tools::NONE), Verdict::Deny(_)));
        assert!(matches!(judge(&app, &json!({ "mode": "resize" }), Tools::NONE), Verdict::Allow { hands: true, .. }));
    }

    #[test]
    fn a_wait_may_wait_for_a_short_text() {
        use serde_json::json;
        let wait = format!("{OWN}wait");
        let on = Tools::default();
        assert_eq!(judge(&wait, &json!({ "seconds": 30, "until_text": "Done" }), on), look());
        assert_eq!(judge(&wait, &json!({ "seconds": 30, "until_text": null }), on), look());
        assert_eq!(until_of(&json!({ "until_text": "  PS C:\\> " })), Some("PS C:\\>".to_string()));
        for bad in [json!(12), json!("x".repeat(MOST_UNTIL + 1)), json!(" ".repeat(MOST_UNTIL + 1)), json!("one\ntwo")] {
            assert!(matches!(judge(&wait, &json!({ "seconds": 30, "until_text": bad }), on), Verdict::Deny(_)), "{bad}");
        }
        // an empty text is no text: a wait like any other, also in the chat
        for blank in [json!(""), json!("   ")] {
            assert_eq!(judge(&wait, &json!({ "seconds": 30, "until_text": blank }), on), look());
            assert_eq!(until_of(&json!({ "until_text": blank })), None);
            assert_eq!(describe(&wait, &json!({ "seconds": 30, "until_text": blank })).1, "Up to 30 s");
        }
        // counted as the tool counts it: an emoji is two
        assert!(until_of(&json!({ "until_text": "x".repeat(MOST_UNTIL - 2) + "\u{1F600}" })).is_some());
        assert_eq!(until_of(&json!({ "until_text": "x".repeat(MOST_UNTIL - 1) + "\u{1F600}" })), None);
        assert_eq!(describe(&wait, &json!({ "seconds": 30, "until_text": "Done" })), ("wait".to_string(), "Up to 30 s, until \"Done\"".to_string()));
        // what the tool takes is counted with its spaces, as the tool counts it
        let padded = format!("  {}  ", "x".repeat(MOST_UNTIL - 2));
        assert_eq!(padded.chars().count(), MOST_UNTIL + 2);
        assert_eq!(until_of(&json!({ "until_text": padded })), None);
        assert!(until_of(&json!({ "until_text": "x".repeat(MOST_UNTIL) })).is_some());
    }

    #[test]
    fn what_app_starts_or_brings_forward_is_looked_at_before_anything_is_done_in_it() {
        use serde_json::json;
        let app = format!("{ENGINE}App");
        assert!(unsure_after(&app, &json!({ "mode": "launch", "name": "notepad" })));
        assert!(unsure_after(&app, &json!({ "mode": "switch", "name": "notepad" })));
        // without a mode the engine starts a program
        assert!(unsure_after(&app, &json!({ "name": "notepad" })));
        // a window made larger stays where it is, with the keyboard where it was
        assert!(!unsure_after(&app, &json!({ "mode": "resize", "window_size": [1200, 800] })));
        assert!(!unsure_after(&format!("{ENGINE}Click"), &json!({ "loc": [1, 2] })));
        // only a switch brings forward what was there already
        assert!(switches_to(&app, &json!({ "mode": "switch", "name": "notepad" })));
        assert!(!switches_to(&app, &json!({ "name": "notepad" })) && !switches_to(&app, &json!({ "mode": "launch", "name": "notepad" })));
    }

    #[test]
    fn reading_the_text_on_the_screen_is_a_look_of_its_own() {
        use serde_json::json;
        let read = format!("{OWN}read_text");
        assert_eq!(judge(&read, &json!({}), Tools::default()), look());
        assert!(allowed(Tools::default()).contains(&read));
        assert!(reads(&read) && !looks(&read) && !quiet(&read, &json!({})));
        assert!(!reads(&format!("{ENGINE}Screenshot")));
        assert_eq!(describe(&read, &json!({})).0, "read");
        // or a part of the screen, in the coordinates a click uses
        assert_eq!(judge(&read, &json!({ "region": [0, 0, 400, 300] }), Tools::default()), look());
        assert_eq!(region_of(&json!({ "region": [10, 20, 410, 320] })), Some((10, 20, 410, 320)));
        assert_eq!(region_of(&json!({ "region": "[10, 20, 410, 320]" })), Some((10, 20, 410, 320)));
        assert_eq!(describe(&read, &json!({ "region": [10, 20, 410, 320] })).1, "The text in a part of the screen, 400 by 300");
        for bad in [json!({ "region": [10, 20, 5, 320] }), json!({ "region": [1, 2, 3] }), json!({ "region": null }), json!({})] {
            assert_eq!(region_of(&bad), None, "{bad}");
        }
    }
}
