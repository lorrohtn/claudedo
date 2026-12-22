//! ClaudeDo: a small Claude window that opens with a shortcut and, on the
//! user's command, lets Claude work on this PC.
//!
//! What this program does to Windows, in full:
//!   - one window and one tray icon
//!   - from the first time Claude looks at the screen or does something on
//!     this PC until it is done: that window is away, and over every screen
//!     lies a see-through window of this program that draws a line around the
//!     screen, a note that says how to stop Claude and a pointer of Claude's
//!     own. Those windows let the mouse through, never have the keyboard, are
//!     passed by in Alt+Tab and are in no picture of the screen. The pages in
//!     them can ask this program for nothing (veil.rs). While Claude only
//!     answers, the window stays where the user has it and nothing is drawn
//!   - three keys asked for with RegisterHotKey (no keyboard hook): the
//!     shortcut that opens the window, the microphone key that starts and
//!     ends talking (let go while Claude works) and, only while Claude
//!     works, the Esc key that stops it (hotkeys.rs). The shortcut and the
//!     microphone key can each be a key on its own, such as Home and End:
//!     Windows then passes that key to no other program for as long as
//!     ClaudeDo holds it
//!   - JSON files and a log in its own folder under %APPDATA%. Logins are
//!     sealed there with Windows' own data protection and, when the user
//!     sets one, under a vault password of their own (vault.rs). Since 0.5.1
//!     a sealed record of the settings and of the stop stands next to them:
//!     a settings file that was changed outside ClaudeDo is put back from it,
//!     at the start and when a task ends, and the window says so (store.rs).
//!     What Claude saves without saying where lands in a folder of its own,
//!     ClaudeDoWork\work under %LOCALAPPDATA%, no longer inside that folder
//!   - at its start it takes a few variables out of its own environment, and
//!     so out of that of everything it starts: the ones that make the web
//!     view of Windows or Node.js load code or let another program read
//!     along. The log gets their names, never what was in them (trust.rs)
//!   - while Claude works: one helper process, Node.js running
//!     engine/sidecar.mjs, held in a job object. The helper starts Claude
//!     Code and the Windows-MCP engine; the engine sees the screen and uses
//!     the mouse. ClaudeDo decides per action whether it may happen
//!     (engine.rs, policy.rs, guard.rs). Since 0.5.1 the helper is only
//!     started while its file reads the same as the copy built into this
//!     program, and node.exe, claude.exe and op.exe only when Windows says
//!     their maker signed them: Windows is asked about the file on this PC,
//!     and nothing is fetched for that (trust.rs). And about ten times a
//!     second Windows is asked which processes are in that job object, and
//!     of each new one the name of its program: where that is the command
//!     line of 1Password, which only ClaudeDo itself may start, the task is
//!     stopped (engine.rs, `watch_family`). A program file of the same size
//!     as that command line is read once, to compare the two
//!   - every key press for Claude in one place only (keys.rs): text, a key
//!     combination or a login out of the vault, pressed by Windows PowerShell
//!     running engine/keys.ps1 (SendKeys of the .NET Framework), started for
//!     that one job and held in the same job object. The engine is not asked
//!     for its keyboard tools. This program itself only lets go of keys and
//!     mouse buttons that were still held down when Claude was stopped
//!   - before Claude looks at the screen or acts on it, it asks Windows which
//!     window is in front: its class, its size and the name of its program,
//!     nothing of what is in it. Where that is 1Password or its Windows Hello
//!     prompt, no key is pressed (guard.rs). Since 0.5.1 it also asks,
//!     before a mouse step, which window is at that place and which windows
//!     are on the screens (shown or not, how large, and of which program):
//!     no mouse step on a window of 1Password. A look is not refused for
//!     1Password (since 0.5.2; 0.5.1 gave no look while a window of it
//!     showed, and that is gone). Before a login is typed it also asks for
//!     the title of the window in front (field.rs). Where the login is tied
//!     to another program or window, nothing is typed
//!   - only once the user connects 1Password in the vault's window: the
//!     command line tool of 1Password, op.exe, started by this program
//!     without a console window, in a job object of its own (since 0.5.1), to
//!     list the accounts and the names of the
//!     logins and, at the moment one of those logins is typed, to fetch that
//!     one field. 1Password asks the user with Windows Hello before it
//!     answers. When the user asks for it, winget installs that tool, in a
//!     window the user sees (onepass.rs)
//!   - after a click on a numbered element it asks Windows where the mouse
//!     pointer is, to draw Claude's pointer there. It never moves the mouse
//!     itself: that stays the engine's work
//!   - while a task runs, and only with the switch "End a wait when the
//!     screen is ready" on: it asks Windows for a copy of the one screen that
//!     holds the window in front, made smaller to an eighth of its width and
//!     height. One before each thing Claude does and after each look, and
//!     about seven a second for as long as Claude waits. The newest one is
//!     kept in memory to lay the next beside it and is gone when the task
//!     ends: none is ever written, logged, handed to Claude's side or sent.
//!     From them ClaudeDo tells that the screen has changed and stands still
//!     again, and ends the wait before its time (watch.rs)
//!   - one line in the user's own start-up list (the Run key), written only
//!     when the user switches on "Start with Windows" and taken away when
//!     they switch it off (autostart.rs). Nothing else is written to the
//!     registry. At every start that line is read once, to say in the log
//!     how the switch stands; ClaudeDo never puts it back by itself
//!   - only while the user records, with the microphone button in the window
//!     or the microphone key, and never while Claude works or the window is
//!     away: the microphone Windows has set as the default is open, through
//!     Windows' own sound service. What it hears stays in memory and is
//!     turned into text on this PC, by whisper.cpp, which is built into this
//!     program, with the speech model in voice\ggml-small.bin next to it. The
//!     text goes into the box the user types in, and goes to Claude as a
//!     message only when the user sends it, or has switched on sending it
//!     after talking. No sound is written to a file, logged or sent anywhere
//!     (voice.rs)
//! It installs no hook, reads no other program's memory and makes no network
//! connection of its own: the talking to Claude is done by Claude Code.
//!
//! When something inside this program goes wrong for good (a panic), it
//! writes where to the log and lets go of the keys and mouse buttons that
//! were still held down, before it ends (`gave_up`, since 0.5.1).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod engine;
mod field;
mod guard;
mod hotkeys;
mod keys;
mod log;
mod onepass;
mod policy;
mod store;
// who and what ClaudeDo starts: Windows and the Mac each have their own
#[cfg_attr(not(windows), path = "trust_mac.rs")]
mod trust;
mod vault;
mod veil;
mod voice;
mod ocr;
mod watch;

#[cfg(windows)]
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
#[cfg(windows)]
use windows::Win32::Foundation::{COLORREF, HWND};
#[cfg(windows)]
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowDisplayAffinity, GetWindowLongPtrW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, LWA_ALPHA,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WS_EX_TOOLWINDOW,
};

use engine::Engine;
use store::{Bounds, Chat, ChatHead, Item, Settings, Store};
use vault::Vault;

/// Everything the window hears from the program comes over this one event.
const EVENT: &str = "claudedo://event";
const WORKING: &str = "Claude is working. Wait until it is done, or stop it with Esc.";
/// How long the main thread gets to put the window away and to mark the
/// screens, before the call that waits for it is refused.
const AWAY: Duration = Duration::from_secs(5);
/// What the switch that starts ClaudeDo with the system is called, in the log.
#[cfg(not(target_os = "macos"))]
const AUTOSTART: &str = "start with Windows";
#[cfg(target_os = "macos")]
const AUTOSTART: &str = "open at login";

/// Where a run stands.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Idle,
    Running,
    /// The emergency stop was used. Nothing runs until the user unlocks.
    Locked,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    state: Phase,
    step: u32,
    chat_id: Option<String>,
    /// Claude has looked at the screen or done something on this PC in this
    /// run. From that moment until the run is over the window is away and
    /// the screens are marked (`act`, `dress`). A run in which Claude only
    /// answers never gets here, and the window stays where it is.
    acting: bool,
    /// The name tag of the run that is on. The end of a run only ever
    /// touches its own run, never one that started after it.
    #[serde(skip)]
    tag: Option<Arc<AtomicBool>>,
}

impl Run {
    fn at_rest(state: Phase) -> Self {
        Self { state, step: 0, chat_id: None, acting: false, tag: None }
    }

    fn is(&self, tag: &Arc<AtomicBool>) -> bool {
        self.state == Phase::Running && self.tag.as_ref().is_some_and(|mine| Arc::ptr_eq(mine, tag))
    }
}

pub(crate) struct Shared {
    pub(crate) store: Store,
    run: Mutex<Run>,
    pub(crate) settings: Mutex<Settings>,
    pub(crate) engine: Engine,
    pub(crate) vault: Vault,
    /// What is drawn over the screens while Claude acts.
    pub(crate) veil: veil::Veil,
    /// The microphone, while the user talks instead of types.
    voice: voice::Voice,
    /// The window is away and dressed because Claude acts: see `dress`. Only
    /// the main thread changes this.
    curtain: AtomicBool,
    /// The window is on the screen as the user's own window, the one they
    /// type in. Only then is Claude's side started ahead of a task.
    up: AtomicBool,
    /// "Start with Windows" was on when ClaudeDo last looked and was off at
    /// this start, without ClaudeDo's doing. The window says so until the
    /// user flips the switch; ClaudeDo itself leaves it as it is.
    autostart_dropped: AtomicBool,
}

impl Shared {
    /// The state of the run. The stop has to get at it whatever went wrong
    /// elsewhere, so a thread that died while it held this lock does not
    /// close it for the others.
    fn run(&self) -> MutexGuard<'_, Run> {
        self.run.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn working(&self) -> bool {
        self.run().state == Phase::Running
    }
}

// ---------------------------------------------------------------- telling the window

pub(crate) fn emit(app: &AppHandle, event: serde_json::Value) {
    let _ = app.emit(EVENT, event);
}

fn emit_state(app: &AppHandle, run: &Run) {
    emit(app, json!({ "type": "state", "state": run.state, "step": run.step, "chatId": run.chat_id, "acting": run.acting }));
}

/// Add a line to a chat and show it in the window. Gives back where it landed.
pub(crate) fn say(app: &AppHandle, store: &Store, chat_id: &str, item: Item) -> Result<usize, String> {
    let (index, item) = store.append(chat_id, item)?;
    emit(app, json!({ "type": "item", "chatId": chat_id, "index": index, "item": item }));
    Ok(index)
}

/// Do something with the window. That is the main thread's work; this hands
/// it over and does not wait for it.
fn on_main(app: &AppHandle, work: fn(&AppHandle)) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || work(&handle));
}

// ---------------------------------------------------------------- chats

#[tauri::command(async)]
fn list_chats(shared: State<'_, Shared>) -> Result<Vec<ChatHead>, String> {
    Ok(shared.store.list())
}

#[tauri::command(async)]
fn load_chat(shared: State<'_, Shared>, id: String) -> Result<Chat, String> {
    shared.store.load(&id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sent {
    chat_id: String,
    title: String,
}

fn free_for_a_task(state: Phase) -> Result<(), String> {
    match state {
        Phase::Idle => Ok(()),
        Phase::Running => Err("Claude is still working.".into()),
        Phase::Locked => Err("Claude is stopped. Unlock first.".into()),
    }
}

/// The user gives Claude a task. From here Claude works by itself until it
/// is done or the user presses Esc.
#[tauri::command(async)]
fn send_message(app: AppHandle, shared: State<'_, Shared>, chat_id: Option<String>, text: String) -> Result<Sent, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("There is nothing to send.".into());
    }
    // asked once before a chat is made for nothing, and once more below where it counts
    free_for_a_task(shared.run().state)?;
    // nobody talks a task in while one runs
    shared.voice.cancel("a task was sent");
    let chat = match chat_id {
        Some(id) => shared.store.load(&id)?,
        None => shared.store.create(text)?,
    };
    // The run is taken here. From now on no second one can begin.
    let (tag, now) = {
        let mut run = shared.run();
        free_for_a_task(run.state)?;
        let tag = shared.engine.reserve();
        *run = Run { state: Phase::Running, step: 0, chat_id: Some(chat.id.clone()), acting: false, tag: Some(tag.clone()) };
        (tag, run.clone())
    };
    emit_state(&app, &now);
    let begun = say(&app, &shared.store, &chat.id, Item::user(text)).and_then(|_| engine::start(&app, &tag, &chat.id, &chat.items, text));
    emit(&app, json!({ "type": "chats" }));
    match begun {
        // The window stays where it is: the user reads along while Claude
        // thinks and answers. It goes away when Claude starts to act (`act`).
        Ok(()) => on_main(&app, dress),
        Err(why) => {
            log::line("run: claude could not be started");
            finish(&app, &tag, Some(&why));
        }
    }
    Ok(Sent { chat_id: chat.id, title: chat.title })
}

/// Is ClaudeDo waiting for a task, with its window in front of the user? Not
/// while Claude works, not while it is stopped, and not while the window is
/// away.
pub(crate) fn waits_for_a_task(app: &AppHandle) -> bool {
    let shared = app.state::<Shared>();
    let idle = shared.run().state == Phase::Idle;
    idle && shared.up.load(Ordering::SeqCst)
}

/// The user has started to type a message. Claude's side may be started
/// ahead of the task, so Claude Code and the engine are up when the task is
/// sent (engine.rs, `warm`). It gets no task from here, and none at all
/// until the user sends one.
#[tauri::command(async)]
fn warm(app: AppHandle) {
    engine::warm(&app);
}

// ---------------------------------------------------------------- talking

/// The user wants to talk instead of type: open the microphone and listen
/// (voice.rs). Only while ClaudeDo waits for a task with its window in front
/// of the user. `language` is the language the window worked out the user
/// talks in; whatever it sends, only a short code or "auto" is used.
/// True: ClaudeDo listens. False: it was stopped again while the microphone
/// was being opened, which the window does not show as something wrong.
#[tauri::command(async)]
fn voice_start(app: AppHandle, shared: State<'_, Shared>, language: Option<String>) -> Result<bool, String> {
    if !waits_for_a_task(&app) {
        return Err("ClaudeDo listens only while it waits for a task.".into());
    }
    let listening = shared.voice.start(voice::model(&engine::own_folders(&app)), &voice::language(language.as_deref()))?;
    // The window may have been put away, or a task sent, while the microphone
    // was being opened. Then it is closed again at once.
    if listening && !waits_for_a_task(&app) {
        shared.voice.close("ClaudeDo no longer waits for a task");
        return Ok(false);
    }
    Ok(listening)
}

/// How loud the microphone hears and for how long, for the window to show.
/// Nothing: ClaudeDo is not listening.
#[tauri::command(async)]
fn voice_level(shared: State<'_, Shared>) -> Option<voice::Level> {
    shared.voice.level()
}

/// The user is done talking: close the microphone and give what was said as
/// text. Nothing: it was stopped before it was written down.
#[tauri::command(async)]
fn voice_stop(shared: State<'_, Shared>) -> Result<Option<String>, String> {
    shared.voice.stop()
}

/// Stop listening, or stop writing down, and keep nothing.
#[tauri::command(async)]
fn voice_cancel(shared: State<'_, Shared>) {
    shared.voice.cancel("the user stopped it");
}

#[tauri::command(async)]
fn delete_chat(app: AppHandle, shared: State<'_, Shared>, id: String) -> Result<(), String> {
    if shared.run().chat_id.as_deref() == Some(id.as_str()) {
        return Err("Claude is working in this chat.".into());
    }
    shared.store.delete(&id)?;
    emit(&app, json!({ "type": "chats" }));
    Ok(())
}

// ---------------------------------------------------------------- pinned tasks

#[tauri::command(async)]
fn list_pins(shared: State<'_, Shared>) -> Vec<store::Pin> {
    shared.store.pins()
}

#[tauri::command(async)]
fn save_pin(app: AppHandle, shared: State<'_, Shared>, id: Option<String>, name: String, text: String) -> Result<Vec<store::Pin>, String> {
    let pins = shared.store.save_pin(id.as_deref(), &name, &text)?;
    emit(&app, json!({ "type": "pins" }));
    Ok(pins)
}

#[tauri::command(async)]
fn delete_pin(app: AppHandle, shared: State<'_, Shared>, id: String) -> Result<Vec<store::Pin>, String> {
    let pins = shared.store.delete_pin(&id)?;
    emit(&app, json!({ "type": "pins" }));
    Ok(pins)
}

// ---------------------------------------------------------------- settings

#[tauri::command]
fn get_settings(shared: State<'_, Shared>) -> Settings {
    shared.settings.lock().map(|settings| settings.clone()).unwrap_or_default()
}

#[tauri::command(async)]
fn save_settings(app: AppHandle, shared: State<'_, Shared>, settings: Settings) -> Result<Settings, String> {
    // While Claude works the settings are closed: nothing Claude does on the
    // screen may ever widen what Claude is allowed to do.
    if shared.working() {
        return Err("Settings are locked while Claude is working.".into());
    }
    let current = shared.settings.lock().map(|held| held.clone()).map_err(|_| "The settings could not be read.".to_string())?;
    let mut next = settings.cleaned();
    // where the window stands is the program's own business, not the page's,
    // and so is how far these settings were brought up to date
    next.window = current.window;
    next.revision = current.revision;
    if hotkeys::parse(&next.hotkey).is_none() {
        return Err(hotkeys::NOT_A_HOTKEY.into());
    }
    if !next.mic_key.is_empty() && hotkeys::parse(&next.mic_key).is_none() {
        return Err(hotkeys::NOT_A_MIC_KEY.into());
    }
    if hotkeys::same_keys(&next.hotkey, &next.mic_key) {
        return Err(hotkeys::SAME_KEYS.into());
    }
    let mic_changed = !next.mic_key.eq_ignore_ascii_case(&current.mic_key);
    let hotkey_changed = !next.hotkey.eq_ignore_ascii_case(&current.hotkey);
    // The microphone key lets go first, so the two can swap their keys. When
    // one of them cannot be had, both are put back as they were.
    if mic_changed {
        hotkeys::rebind_mic("")?;
    }
    if hotkey_changed {
        if let Err(why) = hotkeys::rebind(&next.hotkey) {
            if mic_changed {
                let _ = hotkeys::rebind_mic(&current.mic_key);
            }
            return Err(why);
        }
        log::line("settings: the shortcut was changed");
    }
    if mic_changed {
        if let Err(why) = hotkeys::rebind_mic(&next.mic_key) {
            if hotkey_changed {
                let _ = hotkeys::rebind(&current.hotkey);
            }
            let _ = hotkeys::rebind_mic(&current.mic_key);
            return Err(why);
        }
        log::line(&format!("settings: the microphone key is now {}", if next.mic_key.is_empty() { "none" } else { next.mic_key.as_str() }));
    }
    if next.tools != current.tools {
        log::line(&format!("settings: tools are now powershell={} files={} system={} web={}", next.tools.powershell, next.tools.files, next.tools.system, next.tools.web));
    }
    if next.model != current.model || next.effort != current.effort {
        let thinking = if next.effort.is_empty() { "as the model does" } else { next.effort.as_str() };
        log::line(&format!("settings: the model is now {}, thinking {thinking}", next.model));
    }
    if next.ahead != current.ahead {
        log::line(&format!("settings: starting claude's side while the user types is now {}", if next.ahead { "on" } else { "off" }));
    }
    if next.watch != current.watch {
        log::line(&format!("settings: ending a wait when the screen is ready is now {}", if next.watch { "on" } else { "off" }));
    }
    if next.rules != current.rules {
        // how long they are, never what they say
        log::line(&format!("settings: the user's own rules were changed, now {}", next.rules_in_a_word()));
    }
    if next.voice != current.voice {
        log::line(&format!("settings: talking is now in {}", next.voice_in_a_word()));
    }
    if next.theme != current.theme || next.light != current.light {
        log::line(&format!("settings: the colour is now {} at lightness {}", next.theme, next.light));
        if let Some(win) = app.get_webview_window("main") {
            paint_edge(&win, &next.theme, next.light);
        }
    }
    if next.auto_send != current.auto_send {
        log::line(&format!("settings: sending a message as soon as it is written down after talking is now {}", if next.auto_send { "on" } else { "off" }));
    }
    if next.turbo != current.turbo {
        log::line(&format!("settings: turbo, claude code's fast mode paid from extra usage, is now {}", if next.turbo { "on" } else { "off" }));
    }
    {
        // Written down and taken into memory in one go, with the settings
        // closed: nothing looks at the file in between and takes it for
        // changed by something else (`settings_back`).
        let mut held = shared.settings.lock().map_err(|_| "The settings could not be read.".to_string())?;
        // where the window stands may have been written down since these were read
        next.window = held.window;
        shared.store.save_settings(&next)?;
        *held = next.clone();
    }
    if next.model != current.model || next.effort != current.effort || next.tools != current.tools || next.ahead != current.ahead || next.watch != current.watch || next.turbo != current.turbo || next.rules != current.rules {
        // Claude's side that stands ready was told the old settings
        shared.engine.cool("the settings changed");
    }
    Ok(next)
}

/// Does Windows start ClaudeDo at sign-in?
#[tauri::command(async)]
fn get_autostart() -> Result<autostart::Autostart, String> {
    autostart::state()
}

/// The switch "Start with Windows". Closed while Claude works, like the
/// other settings.
#[tauri::command(async)]
fn set_autostart(shared: State<'_, Shared>, on: bool) -> Result<autostart::Autostart, String> {
    if shared.working() {
        return Err("Settings are locked while Claude is working.".into());
    }
    let now = autostart::set(on)?;
    log::line(&format!("settings: {AUTOSTART} is now {}", if on { "on" } else { "off" }));
    // the user's own flip is written down, so the next start does not take it for someone else's
    shared.store.set_autostart_seen(now.is_on());
    shared.autostart_dropped.store(false, Ordering::Relaxed);
    Ok(now)
}

// ---------------------------------------------------------------- Claude's side and the vault

/// What a run needs and what of it is on this PC. With `account` Claude Code
/// is also asked whether it is signed in, which takes a moment.
#[tauri::command(async)]
fn engine_status(app: AppHandle, account: bool) -> engine::Status {
    engine::status(&app, account)
}

/// Open Claude Code's sign-in. `again`: sign out of the account ClaudeDo has
/// first, so the user can pick another one.
#[tauri::command(async)]
fn sign_in(app: AppHandle, shared: State<'_, Shared>, again: Option<bool>) -> Result<(), String> {
    if shared.working() {
        return Err(WORKING.into());
    }
    // a Claude Code started ahead holds the sign-in it found when it started
    shared.engine.cool("the sign-in changes");
    engine::sign_in(&app, again.unwrap_or(false))
}

/// How the vault stands: whether it has a password, whether it is open, and
/// the logins by their names and by where each may be typed. Never a user
/// name, never a password.
#[tauri::command(async)]
fn vault_state(shared: State<'_, Shared>) -> vault::State {
    shared.vault.state()
}

/// Everything that changes the vault or opens it is closed while Claude
/// works: nothing Claude does on the screen may ever change where a password
/// may be typed, and Claude never gets to give the vault password.
fn vault_is_the_users(shared: &Shared) -> Result<(), String> {
    if shared.working() {
        Err(WORKING.into())
    } else {
        Ok(())
    }
}

/// A vault password passes through the window on its way here: once when it
/// is set, and once after each start of ClaudeDo. It is never kept and never
/// handed back.
#[tauri::command(async)]
fn vault_set_password(shared: State<'_, Shared>, mut password: String) -> Result<vault::State, String> {
    let done = vault_is_the_users(&shared).and_then(|()| shared.vault.set_password(&password));
    vault::wipe(&mut password);
    done.map(|()| shared.vault.state())
}

#[tauri::command(async)]
fn vault_unlock(shared: State<'_, Shared>, mut password: String) -> Result<vault::State, String> {
    let done = vault_is_the_users(&shared).and_then(|()| shared.vault.unlock(&password));
    vault::wipe(&mut password);
    done.map(|()| shared.vault.state())
}

/// Locking only ever closes: it is the one thing that may also be done while
/// Claude works.
#[tauri::command(async)]
fn vault_lock(shared: State<'_, Shared>) -> vault::State {
    shared.vault.lock();
    shared.vault.state()
}

#[tauri::command(async)]
fn vault_change_password(shared: State<'_, Shared>, mut current: String, mut next: String) -> Result<vault::State, String> {
    let done = vault_is_the_users(&shared).and_then(|()| shared.vault.change_password(&current, &next));
    vault::wipe(&mut current);
    vault::wipe(&mut next);
    done.map(|()| shared.vault.state())
}

/// Every login and the vault password go. The way out when the password is lost.
#[tauri::command(async)]
fn vault_empty(shared: State<'_, Shared>) -> Result<vault::State, String> {
    vault_is_the_users(&shared)?;
    shared.vault.empty()?;
    Ok(shared.vault.state())
}

/// The one moment a password of a login passes through the window. It is
/// sealed here and never handed back.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
fn save_login(shared: State<'_, Shared>, name: String, user: String, mut secret: String, only_in: String, title_has: String, enter: bool) -> Result<vault::State, String> {
    let new = vault::NewLogin { name: &name, user: &user, secret: &secret, only_in: &only_in, title_has: &title_has, enter };
    let done = vault_is_the_users(&shared).and_then(|()| shared.vault.add(&new));
    vault::wipe(&mut secret);
    done.map(|()| shared.vault.state())
}

/// Change where a login may be typed, and its password when a new one is given.
#[tauri::command(async)]
fn update_login(shared: State<'_, Shared>, id: String, only_in: String, title_has: String, enter: bool, mut secret: Option<String>) -> Result<vault::State, String> {
    let change = vault::Change { only_in: &only_in, title_has: &title_has, enter, secret: secret.as_deref() };
    let done = vault_is_the_users(&shared).and_then(|()| shared.vault.update(&id, &change));
    if let Some(secret) = secret.as_mut() {
        vault::wipe(secret);
    }
    done.map(|()| shared.vault.state())
}

#[tauri::command(async)]
fn delete_login(shared: State<'_, Shared>, id: String) -> Result<vault::State, String> {
    vault_is_the_users(&shared)?;
    shared.vault.delete(&id)?;
    Ok(shared.vault.state())
}

// ---------------------------------------------------------------- 1Password (since 0.4.6)
//
// The steps of connecting 1Password, in the vault's window. None of these
// gets or hands back a user name or a password: only accounts, the names
// and vaults of logins, and rules. While Claude works they are closed, like
// every other change of the vault.

/// Is the 1Password CLI on this PC? Only looks whether op.exe is in one of its places.
#[tauri::command(async)]
fn onepass_status() -> onepass::Status {
    onepass::status()
}

/// Have winget install the 1Password CLI, in a window of its own that the
/// user sees and answers. True: it is there now.
#[tauri::command(async)]
fn onepass_install(shared: State<'_, Shared>) -> Result<bool, String> {
    vault_is_the_users(&shared)?;
    onepass::install()
}

/// Open 1Password at its developer settings, where the user turns the link on.
#[tauri::command(async)]
fn onepass_open_settings() -> Result<(), String> {
    onepass::open_settings()
}

fn for_window(trouble: onepass::Trouble) -> String {
    log::line(&format!("{}: {}", onepass::KEEPER, trouble.said()));
    trouble.for_window()
}

/// The vault has to be open before 1Password is asked anything for it.
fn vault_is_open(shared: &Shared) -> Result<(), String> {
    vault_is_the_users(shared)?;
    if shared.vault.state().open {
        Ok(())
    } else {
        Err(vault::LOCKED.into())
    }
}

/// The accounts 1Password has on this PC. 1Password may first ask the user
/// to approve ClaudeDo with Windows Hello.
#[tauri::command(async)]
fn onepass_accounts(shared: State<'_, Shared>) -> Result<Vec<onepass::Account>, String> {
    vault_is_open(&shared)?;
    let accounts = onepass::accounts().map_err(for_window)?;
    log::line(&format!("{}: {} accounts on this pc", onepass::KEEPER, accounts.len()));
    Ok(accounts)
}

/// Link this account to the vault. 1Password is asked for it once more, and
/// its logins are counted: what the window says it found.
#[tauri::command(async)]
fn onepass_connect(shared: State<'_, Shared>, account: String, enter: bool) -> Result<onepass::Found, String> {
    vault_is_open(&shared)?;
    let chosen = onepass::accounts().map_err(for_window)?.into_iter().find(|one| one.id == account).ok_or("1Password does not have that account on this PC any more.")?;
    let items = onepass::items(&chosen.id, None).map_err(for_window)?;
    // the rules of the logins stay when the same account is connected again
    let rules = match shared.vault.tie() {
        vault::Tie::Open(old) if old.account == chosen.id => old.rules,
        _ => Default::default(),
    };
    let link = onepass::Link { account: chosen.id, email: chosen.email, enter, rules };
    shared.vault.set_link(Some(&link))?;
    let found = onepass::count(&items);
    log::line(&format!("{}: an account was connected, {} logins in {} vaults", onepass::KEEPER, found.logins, found.vaults));
    Ok(found)
}

fn linked(shared: &Shared) -> Result<onepass::Link, String> {
    match shared.vault.tie() {
        vault::Tie::Open(link) => Ok(link),
        vault::Tie::None => Err(vault::NOT_LINKED.into()),
        vault::Tie::Shut => Err(vault::LOCKED.into()),
        vault::Tie::Broken => Err(vault::LINK_BROKEN.into()),
    }
}

/// Every login of the linked account for the window: its name for Claude,
/// its vault and its rules. Never a user name, never a password.
#[tauri::command(async)]
fn onepass_logins(shared: State<'_, Shared>) -> Result<Vec<onepass::Row>, String> {
    vault_is_open(&shared)?;
    let link = linked(&shared)?;
    let items = onepass::items(&link.account, None).map_err(for_window)?;
    Ok(onepass::rows(&items, &shared.vault.own_names(), &link))
}

/// Give one login of the linked account rules of its own, or (None) the
/// rules of the account again.
#[tauri::command(async)]
fn onepass_rule(shared: State<'_, Shared>, id: String, rule: Option<onepass::Exception>) -> Result<vault::State, String> {
    vault_is_the_users(&shared)?;
    let off = rule.as_ref().is_some_and(|rule| rule.off);
    let own = rule.is_some();
    shared.vault.change_link(|link| link.set_rule(&id, rule))?;
    log::line(&format!(
        "{}: a login {}",
        onepass::KEEPER,
        if off { "was kept from claude" } else if own { "got rules of its own" } else { "follows the rules of the account again" }
    ));
    Ok(shared.vault.state())
}

/// The rule for every login of the linked account without rules of its own.
#[tauri::command(async)]
fn onepass_defaults(shared: State<'_, Shared>, enter: bool) -> Result<vault::State, String> {
    vault_is_the_users(&shared)?;
    shared.vault.change_link(|link| {
        link.enter = enter;
        Ok(())
    })?;
    log::line(&format!("{}: the rules of the account were changed, enter {}", onepass::KEEPER, if enter { "on" } else { "off" }));
    Ok(shared.vault.state())
}

/// Take the link away. 1Password itself is not touched.
#[tauri::command(async)]
fn onepass_disconnect(shared: State<'_, Shared>) -> Result<vault::State, String> {
    vault_is_the_users(&shared)?;
    shared.vault.set_link(None)?;
    log::line(&format!("{}: disconnected by the user", onepass::KEEPER));
    Ok(shared.vault.state())
}

/// Listen for Esc for ten seconds without a run, so the user can find out
/// whether the key reaches ClaudeDo from the window Claude is going to work in.
#[tauri::command(async)]
fn test_stop() -> Result<bool, String> {
    hotkeys::test_stop(Duration::from_secs(10))
}

// ---------------------------------------------------------------- the run and the stop

#[tauri::command]
fn get_state(shared: State<'_, Shared>) -> Run {
    shared.run().clone()
}

/// A step of this run begins: count it and tell the window. None: this run
/// is over or stopped, and the step must not happen.
pub(crate) fn begin_step(app: &AppHandle, tag: &Arc<AtomicBool>) -> Option<u32> {
    let shared = app.state::<Shared>();
    let now = {
        let mut run = shared.run();
        if !run.is(tag) {
            return None;
        }
        run.step += 1;
        run.clone()
    };
    emit_state(app, &now);
    Some(now.step)
}

/// Claude is about to look at the screen or to do something on this PC, for
/// the first time in this run or once more. Before that call runs, the window
/// is away and dressed (`dress`) and the screens are marked. Up to here the
/// window stood where the user had it: a run in which Claude only answers
/// never comes past this, so there the window never goes away and nothing is
/// drawn on the screen.
///
/// False: this run is over, or the window could not be put away. The call
/// that waits for this does not run then.
pub(crate) fn act(app: &AppHandle, tag: &Arc<AtomicBool>) -> bool {
    let shared = app.state::<Shared>();
    let first = {
        let mut run = shared.run();
        if !run.is(tag) {
            return false;
        }
        if run.acting {
            None
        } else {
            run.acting = true;
            Some(run.clone())
        }
    };
    if first.is_none() && shared.curtain.load(Ordering::SeqCst) {
        return true;
    }
    if let Some(now) = &first {
        log::line("run: claude starts to act, the window goes away and the screens are marked");
        emit_state(app, now);
    }
    // The window is the main thread's work. It is handed over, and this once
    // it is waited for: nothing of Claude's runs while the window is still up.
    let (done, waited) = std::sync::mpsc::sync_channel::<()>(1);
    let handle = app.clone();
    let asked = app.run_on_main_thread(move || {
        dress(&handle);
        let _ = done.send(());
    });
    if asked.is_err() || waited.recv_timeout(AWAY).is_err() {
        log::line("run: the window was not put away in time, the call does not run");
        return false;
    }
    if !shared.curtain.load(Ordering::SeqCst) {
        // the run ended while this waited
        return false;
    }
    if first.is_some() {
        // the line and the note are there before Claude does anything, and
        // ClaudeDo's own window is off the screen before Claude looks at it
        veil::settle(app);
    }
    true
}

/// A run is over by itself: Claude is done, or its side could not go on, or
/// it could not be started. With `note` the chat gets a line that says why.
/// A run that was stopped is left to the stop.
pub(crate) fn finish(app: &AppHandle, tag: &Arc<AtomicBool>, note: Option<&str>) {
    let shared = app.state::<Shared>();
    let (chat, now) = {
        let mut run = shared.run();
        if !run.is(tag) {
            shared.engine.close(tag);
            return;
        }
        // Inside the lock, so a next run cannot begin before this one has
        // let go of its processes and of the Esc key.
        shared.engine.close(tag);
        hotkeys::disarm_stop();
        // and the shortcut is the user's again, whatever Claude was pressing
        hotkeys::return_shortcut();
        let chat = run.chat_id.take();
        let steps = run.step;
        *run = Run::at_rest(Phase::Idle);
        log::line(&format!("run: over after {steps} steps"));
        (chat, run.clone())
    };
    if let (Some(id), Some(text)) = (&chat, note) {
        let _ = say(app, &shared.store, id, Item::note(text));
    }
    settings_back(app, chat.as_deref());
    emit_state(app, &now);
    emit(app, json!({ "type": "chats" }));
    on_main(app, dress);
}

/// What the chat says when a task left ClaudeDo's settings file changed.
const SETTINGS_PUT_BACK: &str = "ClaudeDo's settings file was changed while Claude worked, and not by ClaudeDo. ClaudeDo put its own settings back. Read what Claude did in this task.";

/// A task is over, by itself or by the stop. Nothing of ClaudeDo's writes the
/// settings file while Claude works, so a file that now says something else
/// than the settings in memory was changed by something else, the task for
/// one. ClaudeDo writes its own back and says so in the chat (since 0.5.1,
/// store.rs). The settings a task ran with are the ones in memory all along:
/// what a task writes in that file never counts in this run.
fn settings_back(app: &AppHandle, chat: Option<&str>) {
    let shared = app.state::<Shared>();
    // The settings in memory stay closed while the file is looked at: what is
    // in memory is then what ClaudeDo itself last saved, and nothing of
    // ClaudeDo's own is half way through saving.
    let put_back = match shared.settings.lock() {
        Ok(held) => shared.store.put_back(&held),
        Err(_) => return,
    };
    if put_back {
        log::line("settings: the file was changed while claude worked, and not by claudedo. claudedo's own were written back");
        if let Some(id) = chat {
            let _ = say(app, &shared.store, id, Item::note(SETTINGS_PUT_BACK));
        }
    }
}

/// The emergency stop: the Esc key while Claude works. Whatever runs for
/// Claude ends here, at once, and nothing starts again until the user
/// unlocks; that also holds after a restart. `why` is given when ClaudeDo
/// itself pulls the stop because it can no longer hear the Esc key.
pub(crate) fn stop(app: &AppHandle, why: Option<&str>) {
    let shared = app.state::<Shared>();
    // First of all, before anything can stand in the way: every process that
    // works for Claude is ended, and keys they still held are let go.
    shared.engine.kill();
    let released = keys::let_go();
    let (chat, step, now) = {
        let mut run = shared.run();
        if run.state != Phase::Running {
            return;
        }
        hotkeys::disarm_stop();
        hotkeys::return_shortcut();
        let chat = run.chat_id.take();
        let step = run.step;
        *run = Run::at_rest(Phase::Locked);
        (chat, step, run.clone())
    };
    shared.store.set_locked(true);
    log::line(&format!("stop: the run was stopped after step {step}, {released} held keys let go"));
    if let Some(id) = &chat {
        let mut text = if step > 0 { format!("Stopped after step {step}.") } else { "Stopped before the first step.".to_string() };
        if let Some(why) = why {
            text = format!("{why} {text}");
        }
        let _ = say(app, &shared.store, id, Item::note(&text));
    }
    settings_back(app, chat.as_deref());
    emit_state(app, &now);
    emit(app, json!({ "type": "chats" }));
    on_main(app, surface);
    // Once more a moment later, for a key press that was already on its way
    // when the engine was ended.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(150));
        keys::let_go();
    });
}

#[tauri::command]
fn unlock(app: AppHandle, shared: State<'_, Shared>) {
    let now = {
        let mut run = shared.run();
        if run.state != Phase::Locked {
            return;
        }
        *run = Run::at_rest(Phase::Idle);
        run.clone()
    };
    shared.store.set_locked(false);
    log::line("stop: unlocked");
    emit_state(&app, &now);
}

// ---------------------------------------------------------------- the window

#[cfg(windows)]
pub(crate) fn hw(win: &WebviewWindow) -> Option<HWND> {
    let raw = win.hwnd().ok()?.0 as isize;
    if raw == 0 {
        None
    } else {
        Some(HWND(raw as *mut c_void))
    }
}

/// Is the top bar of a window with these bounds on one of the screens? The bar
/// is the handle to drag by: without it the window could not be fetched back.
/// What comes back is how much that screen is scaled (1.25 for 125%). None:
/// the bar is on no screen.
fn screen_scale(win: &WebviewWindow, bounds: Bounds) -> Option<f64> {
    let monitors = win.available_monitors().ok()?;
    let (x, y) = (bounds.x + 40, bounds.y + 16);
    monitors
        .iter()
        .find(|monitor| {
            let (at, size) = (*monitor.position(), *monitor.size());
            // On macOS the bounds are kept in points (`remember_bounds`), and
            // so is the place of a screen: its pixels are that screen's
            // points times its own scale, so the pixels of two screens with
            // another scale overlap and say nothing about where a window is.
            #[cfg(target_os = "macos")]
            let (at, size) = {
                let scale = monitor.scale_factor();
                let (at, size) = (at.to_logical::<f64>(scale), size.to_logical::<f64>(scale));
                (PhysicalPosition::new(at.x.round() as i32, at.y.round() as i32), tauri::PhysicalSize::new(size.width.round() as u32, size.height.round() as u32))
            };
            x >= at.x && x < at.x + size.width as i32 && y >= at.y && y < at.y + size.height as i32
        })
        .map(|monitor| monitor.scale_factor())
        .filter(|scale| scale.is_finite() && *scale > 0.0)
}

/// A size in the pixels of a screen, as the size Windows keeps the same when
/// a window goes to a screen with another scale.
fn unscaled(pixels: u32, scale: f64) -> f64 {
    f64::from(pixels) / scale
}

/// The size a window has in the pixels of the screen it stands on. `inner`
/// and `now` are the size and the scale Windows gives for the window at this
/// moment, `screen` is the scale of the screen under it. The two scales are
/// the same, except for a window that was moved to a screen with another
/// scale while Windows has not made it larger or smaller yet: it does that
/// at a moment of its own, and keeps the unscaled size when it does.
// on macOS the bounds are kept in points, and only the tests ask this there
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn on_screen(inner: (u32, u32), now: f64, screen: f64) -> (u32, u32) {
    let scaled = |pixels: u32| (unscaled(pixels, now) * screen).round().max(1.0) as u32;
    (scaled(inner.0), scaled(inner.1))
}

/// Is a window of this size, at this scale, as large as the one that was
/// left behind? Measured the way Windows keeps a size: unscaled. A pixel of
/// rounding either way is the same size.
fn same_size(inner: (u32, u32), now: f64, kept: (u32, u32), screen: f64) -> bool {
    let near = |have: u32, want: u32| (unscaled(have, now) - unscaled(want, screen)).abs() <= 1.5;
    near(inner.0, kept.0) && near(inner.1, kept.1)
}

/// Put the window back where it stood and as large as it was. What comes
/// back is the scale of the screen it stands on. None: it was left alone.
///
/// The place comes first and the size after it, and the size is given in the
/// measure Windows itself keeps when a window changes screens. A window that
/// moves to a screen with another scale is made larger or smaller by Windows
/// on the way: up to 0.3.7 the size was set first, in pixels, on the main
/// screen, and the move to a screen scaled to 125% then made the window a
/// quarter larger at every start.
fn restore_bounds(win: &WebviewWindow, bounds: Bounds) -> Option<f64> {
    let Some(scale) = screen_scale(win, bounds) else {
        log::line("window: the place it last stood in is on no screen now, so it opens in the middle");
        return None;
    };
    // On macOS the bounds are points (`remember_bounds`). A place in pixels
    // would be turned into points by the scale of the screen the new window
    // was made on, not by that of the screen it goes to, and could put the
    // window beside every screen.
    if cfg!(target_os = "macos") {
        let _ = win.set_position(tauri::LogicalPosition::new(bounds.x, bounds.y));
        let _ = win.set_size(LogicalSize::new(f64::from(bounds.width), f64::from(bounds.height)));
        log::line(&format!("window: put back at {},{} as {} x {} points, on a screen scaled {:.0}%", bounds.x, bounds.y, bounds.width, bounds.height, scale * 100.0));
        // what `settle_bounds` compares and sets again is points as well: one to a point
        return Some(1.0);
    }
    let _ = win.set_position(PhysicalPosition::new(bounds.x, bounds.y));
    let _ = win.set_size(LogicalSize::new(unscaled(bounds.width, scale), unscaled(bounds.height, scale)));
    log::line(&format!("window: put back at {},{} as {} x {}, on a screen scaled {:.0}%", bounds.x, bounds.y, bounds.width, bounds.height, scale * 100.0));
    Some(scale)
}

/// A moment after the start, when Windows has done what it wanted with the
/// new window: is it as large as it was left? Where it is not, it is set
/// once more, and the log says what it had become. Compared and set in the
/// unscaled measure, so this is right whether Windows has scaled the window
/// for its screen by now or still has that to do.
fn settle_bounds(app: &AppHandle, bounds: Bounds, scale: f64) {
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let Some(win) = app.get_webview_window("main") else { return };
            let Ok(size) = win.inner_size() else { return };
            let now = win.scale_factor().ok().filter(|now| now.is_finite() && *now > 0.0).unwrap_or(scale);
            let same = same_size((size.width, size.height), now, (bounds.width, bounds.height), scale);
            if !same {
                let _ = win.set_size(LogicalSize::new(unscaled(bounds.width, scale), unscaled(bounds.height, scale)));
            }
            log::line(&format!(
                "window: after the start it is {} x {} at {:.0}%{}",
                size.width,
                size.height,
                now * 100.0,
                if same { ", as it was left".to_string() } else { format!(", not the {} x {} at {:.0}% it was left at: set once more", bounds.width, bounds.height, scale * 100.0) }
            ));
        });
    });
}

/// Dress what Windows itself draws of the window in the colour that was picked:
/// the thin edge around it, in the colour of the lines inside, and what is
/// behind the page.
fn paint_edge(win: &WebviewWindow, theme: &str, light: u8) {
    let (ink, edge) = store::surface(theme, light);
    let _ = win.set_background_color(Some(Color(ink[0], ink[1], ink[2], 255)));
    // on macOS the edge of the window is the system's own
    #[cfg(not(windows))]
    let _ = edge;
    #[cfg(windows)]
    if let Some(h) = hw(win) {
        let [r, g, b] = edge;
        // Windows writes the colour blue first
        let edge = COLORREF(u32::from(b) << 16 | u32::from(g) << 8 | u32::from(r));
        unsafe {
            let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &edge as *const _ as *const c_void, 4);
        }
    }
}

/// Make the window. It is made hidden; `show` brings it up.
fn build_window(app: &AppHandle, bounds: Option<Bounds>) -> tauri::Result<WebviewWindow> {
    let (theme, light) = app.state::<Shared>().settings.lock().map(|settings| (settings.theme.clone(), settings.light)).unwrap_or_default();
    let (ink, _) = store::surface(&theme, light);
    let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("ClaudeDo")
        .decorations(false)
        .shadow(true)
        .resizable(true)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .focused(false)
        .inner_size(420.0, 620.0)
        .min_inner_size(360.0, 460.0)
        .center()
        // the colour of the page, so the window is never white while the page loads
        .background_color(Color(ink[0], ink[1], ink[2], 255))
        .build()?;
    // on macOS the corners are left as the system draws them
    #[cfg(windows)]
    if let Some(h) = hw(&win) {
        unsafe {
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const c_void, 4);
        }
    }
    paint_edge(&win, &theme, light);
    if let Some(bounds) = bounds {
        if let Some(scale) = restore_bounds(&win, bounds) {
            settle_bounds(app, bounds, scale);
        }
    }
    Ok(win)
}

/// Keep where the window stands and how large it is, so it comes back the
/// same. The size is kept in the pixels of the screen the window stands on,
/// also for a window Windows has not scaled for that screen yet (`on_screen`):
/// a window that was never shown since the start is one.
fn remember_bounds(app: &AppHandle, win: &WebviewWindow) {
    let (Ok(at), Ok(size)) = (win.outer_position(), win.inner_size()) else { return };
    #[cfg(not(target_os = "macos"))]
    let seen = Bounds { x: at.x, y: at.y, width: size.width, height: size.height };
    let now = win.scale_factor().ok().filter(|now| now.is_finite() && *now > 0.0);
    #[cfg(not(target_os = "macos"))]
    let (width, height) = match (now, screen_scale(win, seen)) {
        (Some(now), Some(screen)) => on_screen((size.width, size.height), now, screen),
        _ => (size.width, size.height),
    };
    #[cfg(not(target_os = "macos"))]
    let bounds = Bounds { width, height, ..seen };
    // On macOS in points, the measure macOS places windows in: the pixels the
    // windowing library gives are the window's points times the scale of the
    // screen it is on, and mean another place on a screen with another scale.
    #[cfg(target_os = "macos")]
    let bounds = {
        let Some(now) = now else { return };
        let (at, size) = (at.to_logical::<f64>(now), size.to_logical::<f64>(now));
        Bounds { x: at.x.round() as i32, y: at.y.round() as i32, width: size.width.round() as u32, height: size.height.round() as u32 }
    };
    let shared = app.state::<Shared>();
    let Ok(mut settings) = shared.settings.lock() else { return };
    if settings.window != Some(bounds) {
        settings.window = Some(bounds);
        let _ = shared.store.save_settings(&settings);
    }
}

/// Put a window on the screen without giving it the keyboard, or take it off
/// again, by asking Windows directly. For the window while it is dressed for
/// a run, and for the windows that lie over the screens (veil.rs).
#[cfg(windows)]
pub(crate) fn glass(win: &WebviewWindow, up: bool) {
    if let Some(h) = hw(win) {
        unsafe {
            let _ = ShowWindow(h, if up { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

/// A window the mouse goes through is a layered window to Windows, and
/// Windows draws such a window only once it was told how solid it is. This
/// says: as solid as what it shows, nothing taken off. It comes after the
/// window was made one the mouse goes through.
#[cfg(windows)]
pub(crate) fn solid(win: &WebviewWindow) {
    if let Some(h) = hw(win) {
        unsafe {
            if SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).is_err() {
                log::line("window: Windows did not take how solid a window is");
            }
        }
    }
}

/// Lay a window over the other windows that stay on top, without giving it
/// the keyboard and without moving it. A menu, a tooltip or the taskbar that
/// came up after it would otherwise lie over what is drawn in it. Windows is
/// asked and not waited for, so this can be said from any thread.
#[cfg(windows)]
pub(crate) fn on_top(win: &WebviewWindow) {
    if let Some(h) = hw(win) {
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
    }
}

/// Keep a window out of the row of windows that Alt+Tab goes through, so the
/// keyboard cannot be handed to it along that way either: not by the user by
/// accident, and not by Claude when it presses Alt+Tab. Windows calls such a
/// window a tool window. This is done while the window is off the screen, and
/// after the last thing the windowing library changes about it: the library
/// writes the whole set of marks anew each time and would leave this one out.
#[cfg(windows)]
pub(crate) fn aside(win: &WebviewWindow) {
    if let Some(h) = hw(win) {
        unsafe {
            let marks = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, marks | WS_EX_TOOLWINDOW.0 as isize);
        }
    }
}

/// Does Windows leave the window out of every picture of the screen? Windows
/// itself is asked, because the windowing library does not say whether its
/// request for that was taken.
#[cfg(windows)]
pub(crate) fn out_of_pictures(win: &WebviewWindow) -> bool {
    let Some(h) = hw(win) else { return false };
    let mut affinity = 0u32;
    unsafe { GetWindowDisplayAffinity(h, &mut affinity).is_ok() && affinity == WDA_EXCLUDEFROMCAPTURE.0 }
}

// ---------------------------------------------------------------- the same on macOS
//
// The windowing library does most of it: always on top, shown and hidden,
// the mouse let through, kept out of pictures (NSWindow sharingType none).
// What it has no call for is asked of AppKit directly (`appkit`): the level
// the windows over the screens float at, on which Spaces they are, whether
// a window is kept out of pictures, and showing ClaudeDo's windows again
// without making ClaudeDo the application in use.

/// The few things of AppKit the windowing library has no call for, asked of
/// the Objective-C runtime directly. Only ever on the main thread.
#[cfg(target_os = "macos")]
mod appkit {
    use std::ffi::{c_char, c_void, CStr};

    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }

    /// NSScreenSaverWindowLevel: above menus, the Dock and the menu bar.
    pub const OVER_ALL: usize = 1000;
    /// NSWindowCollectionBehavior: on every Space, stays where it is when
    /// the Space changes, passed by when the user cycles through windows, and
    /// beside an application that fills the screen.
    pub const EVERYWHERE: usize = (1 << 0) | (1 << 4) | (1 << 6) | (1 << 8);

    unsafe fn sel(name: &CStr) -> *const c_void {
        sel_registerName(name.as_ptr())
    }

    /// The one NSApplication of this program.
    pub unsafe fn app() -> *mut c_void {
        let class = objc_getClass(c"NSApplication".as_ptr());
        if class.is_null() {
            return class;
        }
        get(class, c"sharedApplication") as *mut c_void
    }

    /// Send a message without anything in it.
    pub unsafe fn call(to: *mut c_void, name: &CStr) {
        if to.is_null() {
            return;
        }
        let send: unsafe extern "C" fn(*mut c_void, *const c_void) = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        send(to, sel(name));
    }

    /// Send a message with one whole number in it (an NSInteger or an NSUInteger).
    pub unsafe fn set(to: *mut c_void, name: &CStr, value: usize) {
        if to.is_null() {
            return;
        }
        let send: unsafe extern "C" fn(*mut c_void, *const c_void, usize) = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        send(to, sel(name), value);
    }

    /// Ask for something that is a whole number or an object.
    pub unsafe fn get(of: *mut c_void, name: &CStr) -> usize {
        if of.is_null() {
            return 0;
        }
        let send: unsafe extern "C" fn(*mut c_void, *const c_void) -> usize = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        send(of, sel(name))
    }
}

/// Put a window on the screen without giving it the keyboard, or take it off
/// again. ClaudeDo may have been hidden as an application when its window
/// went away (`hide`): it comes back without becoming the application in
/// use, so the keyboard stays where it is.
#[cfg(target_os = "macos")]
pub(crate) fn glass(win: &WebviewWindow, up: bool) {
    if up {
        unsafe { appkit::call(appkit::app(), c"unhideWithoutActivation") };
        // a window that cannot become the key window is only laid in front
        let _ = win.show();
    } else {
        let _ = win.hide();
    }
}

/// Nothing to do on macOS: a window the mouse goes through is drawn as it is.
#[cfg(target_os = "macos")]
pub(crate) fn solid(_win: &WebviewWindow) {}

/// Lay a window over the others in its level, without giving it the keyboard
/// and without moving it; only a window that is on the screen. Can be said
/// from any thread: AppKit is asked on the main thread.
#[cfg(target_os = "macos")]
pub(crate) fn on_top(win: &WebviewWindow) {
    let window = win.clone();
    let _ = win.run_on_main_thread(move || {
        let Ok(ns) = window.ns_window() else { return };
        unsafe {
            if appkit::get(ns, c"isVisible") & 0xff != 0 {
                appkit::call(ns, c"orderFrontRegardless");
            }
        }
    });
}

/// Nothing to do on macOS: ClaudeDo has no Dock icon (`main`), so the
/// application switcher passes all of its windows by.
#[cfg(target_os = "macos")]
pub(crate) fn aside(_win: &WebviewWindow) {}

/// Does macOS leave the window out of pictures of the screen? AppKit is
/// asked for its sharing type: none (0) is out of them.
#[cfg(target_os = "macos")]
pub(crate) fn out_of_pictures(win: &WebviewWindow) -> bool {
    let Ok(ns) = win.ns_window() else { return false };
    unsafe { appkit::get(ns, c"sharingType") == 0 }
}

/// A window over a screen (veil.rs) floats above everything there: menus,
/// the Dock, the menu bar and an application that fills the screen, on
/// every Space. Runs on the main thread.
#[cfg(target_os = "macos")]
pub(crate) fn over_all(win: &WebviewWindow) {
    let Ok(ns) = win.ns_window() else { return };
    unsafe {
        appkit::set(ns, c"setLevel:", appkit::OVER_ALL);
        appkit::set(ns, c"setCollectionBehavior:", appkit::EVERYWHERE);
    }
}

fn show(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    if app.state::<Shared>().curtain.load(Ordering::SeqCst) {
        // Claude is at work on the screen and the user asked for the window
        // with the shortcut: they may look, the keyboard stays where Claude put it.
        // Only as a window that is in none of the pictures Claude takes of
        // the screen: a window Claude would see stays away.
        if !out_of_pictures(&win) {
            log::line("window: Windows does not keep it out of pictures of the screen, so it stays away while Claude works");
            return;
        }
        glass(&win, true);
    } else {
        // ClaudeDo may have been hidden as an application when the window went away
        #[cfg(target_os = "macos")]
        let _ = app.show();
        let _ = win.unminimize();
        let _ = win.show();
        app.state::<Shared>().up.store(true, Ordering::SeqCst);
        // Windows is asked, plainly, to put the window in front. The windowing
        // library's own set_focus is not used: when Windows refuses, that call
        // presses the Alt key for the user, and this window never does that.
        #[cfg(windows)]
        if let Some(h) = hw(&win) {
            unsafe {
                let _ = SetForegroundWindow(h);
            }
        }
        // On macOS that call makes ClaudeDo the application in use, which
        // is what the user asked for, and presses no key.
        #[cfg(target_os = "macos")]
        let _ = win.set_focus();
    }
    emit(app, json!({ "type": "shown" }));
}

fn hide(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    remember_bounds(app, &win);
    let shared = app.state::<Shared>();
    // The microphone is never open behind a window that is away. What was
    // said before, with the microphone closed again, is still written down.
    shared.voice.close("the window was put away");
    if shared.curtain.load(Ordering::SeqCst) {
        glass(&win, false);
    } else {
        let _ = win.hide();
        // On macOS the keyboard goes back to the application the user was
        // in only once ClaudeDo itself steps aside. Its windows over the
        // screens come back without it (`glass`).
        #[cfg(target_os = "macos")]
        let _ = app.hide();
        shared.up.store(false, Ordering::SeqCst);
        // nobody is typing a task in a window that is away
        shared.engine.cool("the window was put away");
    }
    emit(app, json!({ "type": "hidden" }));
}

/// Make the window fit what Claude is doing. Runs on the main thread, and
/// looks at how things stand now instead of at who asked.
///
/// While Claude only thinks and answers, the window stays as the user has it:
/// they read along, and nothing is drawn on the screen. From the first time
/// Claude looks at the screen or does something on this PC (`act`) until the
/// run is over, the window is away. The user then sees their own screen, with
/// a line around it and a note that says how to stop Claude (veil.rs).
/// Going away hands the keyboard back to the program the user was in. The
/// shortcut can still bring the window up to read along, and for that it is
/// dressed before anything else happens: it is left out of every picture of
/// the screen, so Claude never sees it, the mouse goes straight through it,
/// Windows never gives it the keyboard and Alt+Tab passes it by, so nothing
/// Claude clicks or types can land in ClaudeDo. When Claude is done or was
/// stopped, what was drawn goes away and the window comes back; the changes
/// the windowing library then makes take the last of the dress off.
fn dress(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let Some(win) = app.get_webview_window("main") else { return };
    let (working, acting) = {
        let run = shared.run();
        let working = run.state == Phase::Running;
        (working, working && run.acting)
    };
    if let Some(tray) = app.tray_by_id("claudedo") {
        let _ = tray.set_tooltip(Some(if working { "ClaudeDo: Claude is working. Esc stops it." } else { "ClaudeDo" }));
    }
    if shared.curtain.load(Ordering::SeqCst) == acting {
        return;
    }
    if acting {
        hide(app);
        let _ = win.set_ignore_cursor_events(true);
        solid(&win);
        let _ = win.set_focusable(false);
        aside(&win);
        let _ = win.set_content_protected(true);
        shared.curtain.store(true, Ordering::SeqCst);
        veil::raise(app);
    } else {
        veil::lower(app);
        // off the screen first, so the windowing library and Windows agree
        // again about where the window is before its dress comes off
        glass(&win, false);
        let _ = win.set_content_protected(false);
        let _ = win.set_focusable(true);
        let _ = win.set_ignore_cursor_events(false);
        shared.curtain.store(false, Ordering::SeqCst);
        show(app);
    }
}

/// After the emergency stop the window is on the screen, whatever it was
/// doing and wherever the user had put it: that is where they see that
/// Claude is stopped, and where they unlock. Runs on the main thread.
fn surface(app: &AppHandle) {
    dress(app);
    let Some(win) = app.get_webview_window("main") else { return };
    if !win.is_visible().unwrap_or(false) {
        show(app);
    }
}

/// What the shortcut does: bring the window up, or put it away when it is
/// already up. While Claude acts the window never has the keyboard, so
/// there "up" is enough; otherwise it also has to be the window in use.
pub(crate) fn toggle(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let visible = win.is_visible().unwrap_or(false);
    let up = if app.state::<Shared>().curtain.load(Ordering::SeqCst) { visible } else { visible && win.is_focused().unwrap_or(false) };
    if up {
        hide(app);
    } else {
        show(app);
    }
}

/// What the microphone key does (0.4.9): bring the window up when it is not
/// the window in use, and tell it to start or end talking instead of typing.
/// Only while ClaudeDo waits for a task: during a run the key is let go
/// (hotkeys.rs), and should a press still come in, it does nothing.
pub(crate) fn mic_key(app: &AppHandle) {
    if app.state::<Shared>().run().state != Phase::Idle {
        return;
    }
    let Some(win) = app.get_webview_window("main") else { return };
    if !(win.is_visible().unwrap_or(false) && win.is_focused().unwrap_or(false)) {
        show(app);
    }
    emit(app, json!({ "type": "mic" }));
}

/// ClaudeDo was started a second time: the window of the first comes up. On
/// macOS the plugin that hears of it calls on a thread of its own, and the
/// window and AppKit (`glass`, `out_of_pictures`) are the main thread's work.
fn second_start(app: &AppHandle) {
    #[cfg(not(target_os = "macos"))]
    show(app);
    #[cfg(target_os = "macos")]
    on_main(app, show);
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    hide(&app);
}

// ---------------------------------------------------------------- the program itself

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    version: String,
    data_dir: String,
    /// Windows did not give out the shortcut: another program has it.
    hotkey_taken: bool,
    /// Windows did not give out the microphone key: another program has it.
    mic_key_taken: bool,
    /// "Start with Windows" went off without ClaudeDo's doing (`Shared`).
    autostart_dropped: bool,
    /// What the look at the start found: was the settings file changed by
    /// something other than ClaudeDo (store.rs, since 0.5.1)? "no",
    /// "restored" or "unchecked".
    settings_outside: store::Outside,
}

#[tauri::command]
fn app_info(app: AppHandle, shared: State<'_, Shared>) -> Info {
    Info {
        version: app.package_info().version.to_string(),
        data_dir: shared.store.dir().display().to_string(),
        hotkey_taken: !hotkeys::registered(),
        mic_key_taken: !hotkeys::mic_registered(),
        autostart_dropped: shared.autostart_dropped.load(Ordering::Relaxed),
        settings_outside: shared.store.outside(),
    }
}

fn quit(app: &AppHandle) {
    let shared = app.state::<Shared>();
    shared.voice.cancel("ClaudeDo was closed");
    // Claude does not work on without ClaudeDo
    shared.engine.kill();
    let cut_short = {
        let mut run = shared.run();
        let chat = if run.state == Phase::Running { run.chat_id.take() } else { None };
        if chat.is_some() {
            *run = Run::at_rest(Phase::Idle);
        }
        chat
    };
    if let Some(id) = cut_short {
        keys::let_go();
        let _ = say(app, &shared.store, &id, Item::note("ClaudeDo was closed while Claude was working. The task ended there."));
    }
    if let Some(win) = app.get_webview_window("main") {
        remember_bounds(app, &win);
    }
    // the settings file is left as ClaudeDo itself has it
    settings_back(app, None);
    log::line("claudedo quits");
    hotkeys::stop();
    app.exit(0);
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    quit(&app);
}

/// The menu bar draws a picture that is taller than itself as tall as it is
/// (22 points), and the 32 x 32 picture is: its letters would fill the bar
/// from edge to edge, larger than every icon beside them. A see-through edge
/// around it brings them to 16 points, two pixels a point on a Retina screen.
#[cfg(target_os = "macos")]
fn menu_bar_icon(icon: &tauri::image::Image<'_>) -> tauri::image::Image<'static> {
    let (width, height) = (icon.width() as usize, icon.height() as usize);
    let side = (height * 22).div_ceil(16);
    let (wide, high) = (width + (side - height), side);
    let (left, top) = ((wide - width) / 2, (high - height) / 2);
    let mut rgba = vec![0u8; wide * high * 4];
    for (row, line) in icon.rgba().chunks_exact(width * 4).enumerate().take(height) {
        let at = ((top + row) * wide + left) * 4;
        rgba[at..at + width * 4].copy_from_slice(line);
    }
    tauri::image::Image::new_owned(rgba, wide as u32, high as u32)
}

/// macOS's permissions for Claude's mouse, keys and pictures of the screen.
#[cfg(target_os = "macos")]
mod permissions {
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::string::{CFString, CFStringRef};

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        static kAXTrustedCheckOptionPrompt: CFStringRef;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    /// Has ClaudeDo Accessibility and Screen Recording? Where not, macOS
    /// shows its prompt, which also puts ClaudeDo on the list in System
    /// Settings, switched off.
    pub fn ask() -> (bool, bool) {
        let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
        let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
        let accessibility = unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) };
        let screen = unsafe { CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() };
        (accessibility, screen)
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItemBuilder::with_id("open", "Open ClaudeDo").build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Quit ClaudeDo").build(app)?;
    let menu = MenuBuilder::new(app).item(&open).separator().item(&quit_item).build()?;
    let mut tray = TrayIconBuilder::with_id("claudedo")
        .tooltip("ClaudeDo")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show(tray.app_handle());
            }
        });
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    // on macOS the icon in the menu bar is the small picture, as a PNG
    #[cfg(target_os = "macos")]
    {
        match tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png")) {
            Ok(icon) => tray = tray.icon(menu_bar_icon(&icon)),
            Err(e) => log::line(&format!("tray icon: the picture could not be read: {e}")),
        }
    }
    tray.build(app)?;
    Ok(())
}

/// Only the page in the window itself may ask this program for anything. The
/// pages that are drawn over the screens while Claude works (veil.rs) are
/// told what to draw and get no answer to any question: whatever they would
/// ask is refused here, before it reaches a command.
fn only_main<F>(commands: F) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static
where
    F: Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
{
    move |invoke| {
        if invoke.message.webview_ref().label() != "main" {
            invoke.resolver.reject("This window cannot ask ClaudeDo for anything.");
            return true;
        }
        commands(invoke)
    }
}

/// A part of this program gave up (a panic). The program ends right after
/// this, and with it everything that works for Claude: Windows ends what is
/// in the job object. Before that, the log gets a line that says where it
/// happened, and keys and mouse buttons that a process of Claude's still held
/// down are let go (since 0.5.1; before, the program was gone without a word
/// and a key could stay down). Of what went wrong only a sentence that is
/// written out in this program itself goes to the log: one that was put
/// together at that moment could hold something of a chat.
fn gave_up(panic: &std::panic::PanicHookInfo) {
    let place = panic.location().map(|at| format!("{}:{}", at.file(), at.line())).unwrap_or_else(|| "an unknown place".to_string());
    let said = panic.payload().downcast_ref::<&'static str>().map(|said| format!(": {said}")).unwrap_or_default();
    log::line(&format!("crash: claudedo gave up at {place}{said}"));
    let released = keys::let_go();
    log::line(&format!("crash: {released} held keys let go, claudedo ends"));
}

fn main() {
    // Before anything else, while this is the only thread: what makes the
    // window or Node.js load code for whoever set it goes out of this
    // program's own environment (trust.rs). The window, the helper and
    // everything they start get the environment without it.
    let cleaned = trust::clean_start();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        gave_up(panic);
        before(panic);
    }));
    let app = tauri::Builder::default()
        // the windowing library then does not ask Windows for raw keyboard and mouse input
        .device_event_filter(tauri::DeviceEventFilter::Always)
        // a second start only brings up the window of the first
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| second_start(app)))
        .invoke_handler(only_main(tauri::generate_handler![
            list_chats,
            load_chat,
            send_message,
            warm,
            voice_start,
            voice_level,
            voice_stop,
            voice_cancel,
            delete_chat,
            list_pins,
            save_pin,
            delete_pin,
            get_settings,
            save_settings,
            get_autostart,
            set_autostart,
            engine_status,
            sign_in,
            vault_state,
            vault_set_password,
            vault_unlock,
            vault_lock,
            vault_change_password,
            vault_empty,
            save_login,
            update_login,
            delete_login,
            onepass_status,
            onepass_install,
            onepass_open_settings,
            onepass_accounts,
            onepass_connect,
            onepass_logins,
            onepass_rule,
            onepass_defaults,
            onepass_disconnect,
            test_stop,
            get_state,
            unlock,
            hide_window,
            app_info,
            quit_app,
        ]))
        .on_window_event(|window, event| {
            // Alt+F4 puts the window away; ClaudeDo itself stays in the tray
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                hide(window.app_handle());
            }
        })
        .setup(move |app| {
            // like the tray program it is on Windows: no icon in the Dock and
            // no place in the application switcher, only the one in the menu bar
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            let dir = app.path().app_data_dir()?;
            let store = Store::open(dir.clone());
            log::open(&dir);
            log::line(&format!("claudedo {} starts", app.package_info().version));
            // macOS: Claude needs Accessibility (mouse, keys, reading windows)
            // and Screen Recording (pictures of the screen). Where either is
            // missing, macOS's own prompts for them are shown at the start.
            // ClaudeDo asks itself, not through the engine's helper: then
            // macOS lists ClaudeDo under both, also after it was taken off
            // the list with −.
            #[cfg(target_os = "macos")]
            std::thread::spawn(|| {
                let (accessibility, screen) = permissions::ask();
                log::line(&format!("macos: accessibility {}, screen recording {}", if accessibility { "allowed" } else { "asked for" }, if screen { "allowed" } else { "asked for" }));
            });
            if !cleaned.is_empty() {
                // names only, a few of them, never what they held
                let names: Vec<String> = cleaned.iter().take(12).map(|name| name.chars().take(60).collect()).collect();
                log::line(&format!("start: {} variables of the environment that load code were left out or put back as the PC has them: {}", cleaned.len(), names.join(" ")));
            }

            let mut settings = store.settings();
            if settings.renewed() {
                // settings an older ClaudeDo wrote are brought up to date, once
                match store.save_settings(&settings) {
                    Ok(()) => log::line(&format!("settings: brought up to date, the shortcut is {}", settings.hotkey)),
                    Err(e) => log::line(&format!("settings: brought up to date but not written down: {e}")),
                }
            }
            let mut combo = hotkeys::parse(&settings.hotkey);
            if combo.is_none() {
                settings.hotkey = Settings::default().hotkey;
                combo = hotkeys::parse(&settings.hotkey);
            }
            // the microphone key: none when it cannot be one, or is the shortcut's keys
            let mic_combo = hotkeys::parse(&settings.mic_key).filter(|_| !hotkeys::same_keys(&settings.mic_key, &settings.hotkey));
            let bounds = settings.window;
            // the stop outlives a restart
            let state = if store.locked() { Phase::Locked } else { Phase::Idle };
            // "Start with Windows" is the user's own switch. ClaudeDo looks how
            // it stands and says so in the log. Where it was on and is off
            // without ClaudeDo's doing (an uninstaller takes the line away),
            // the window says so; ClaudeDo does not switch it back on.
            let dropped = match autostart::state() {
                Ok(now) => {
                    let dropped = autostart::dropped(store.autostart_seen(), now.is_on());
                    let more = if dropped { ". It was on when ClaudeDo last looked, and ClaudeDo did not switch it off" } else { "" };
                    log::line(&format!("settings: {AUTOSTART} is {}{more}", if now.is_on() { "on" } else { "off" }));
                    store.set_autostart_seen(now.is_on());
                    dropped
                }
                Err(e) => {
                    log::line(&format!("settings: how {AUTOSTART} stands could not be read: {e}"));
                    false
                }
            };
            app.manage(Shared {
                store,
                run: Mutex::new(Run::at_rest(state)),
                settings: Mutex::new(settings),
                engine: Engine::new(),
                vault: Vault::open(&dir),
                veil: veil::Veil::new(),
                voice: voice::Voice::new(),
                curtain: AtomicBool::new(false),
                up: AtomicBool::new(false),
                autostart_dropped: AtomicBool::new(dropped),
            });

            // who signed what ClaudeDo starts, looked at once and away from the window
            let ahead = handle.clone();
            std::thread::spawn(move || engine::look_over(&ahead));

            build_window(&handle, bounds)?;
            if let Err(e) = build_tray(&handle) {
                log::line(&format!("tray icon: {e}"));
            }
            hotkeys::start(handle.clone(), combo, mic_combo);
            // started by hand: show the window. Started with --hidden (at sign-in): wait for the shortcut.
            if !std::env::args().any(|arg| arg == "--hidden") {
                show(&handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("claudedo could not start");

    app.run(|_app, event| {
        // macOS starts no second ClaudeDo when the user opens it again (from
        // the Finder, Spotlight or Launchpad): it tells the one that runs,
        // and that one brings up its window
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = &event {
            show(_app);
        }
        // a window that is put away is no reason to quit: ClaudeDo waits in the tray
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for a window as Windows and the windowing library keep it:
    /// a size in pixels, and the scale Windows counts the window at. No
    /// window is made here: this is arithmetic only.
    #[derive(Clone, Copy)]
    struct Model {
        inner: (u32, u32),
        scale: f64,
    }

    impl Model {
        /// A size that is given unscaled becomes pixels at the scale of the moment.
        fn set_unscaled(&mut self, width: f64, height: f64) {
            self.inner = ((width * self.scale).round() as u32, (height * self.scale).round() as u32);
        }

        /// Windows says the window is on a screen with another scale: the
        /// unscaled size stays, so the pixels change.
        fn rescale(&mut self, scale: f64) {
            let keep = |pixels: u32| (f64::from(pixels) / self.scale * scale).round() as u32;
            self.inner = (keep(self.inner.0), keep(self.inner.1));
            self.scale = scale;
        }
    }

    /// One start of ClaudeDo on a screen with this scale, from the size that
    /// was kept, up to the size that is kept when the window is put away.
    /// `early`: Windows rescales the window at the moment it is moved to its
    /// screen. Otherwise it does so later, and only if the window is `shown`.
    fn one_start(kept: (u32, u32), screen: f64, early: bool, shown: bool) -> (u32, u32) {
        // every window is born at the size in the builder, on the main screen
        let mut window = Model { inner: (420, 620), scale: 1.0 };
        if early {
            window.rescale(screen);
        }
        window.set_unscaled(unscaled(kept.0, screen), unscaled(kept.1, screen));
        // the look a moment after the start finds nothing to mend, in either order
        assert!(same_size(window.inner, window.scale, kept, screen), "{kept:?} at {screen}, early {early}");
        if !early && shown {
            window.rescale(screen);
        }
        on_screen(window.inner, window.scale, screen)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_menu_bar_icon_is_drawn_at_16_of_its_22_points() {
        let solid = vec![255u8; 32 * 32 * 4];
        let icon = menu_bar_icon(&tauri::image::Image::new(&solid, 32, 32));
        assert_eq!((icon.width(), icon.height()), (44, 44));
        let alpha = |x: usize, y: usize| icon.rgba()[(y * 44 + x) * 4 + 3];
        // the picture itself in the middle, as it was
        assert_eq!((alpha(6, 6), alpha(37, 6), alpha(6, 37), alpha(37, 37), alpha(21, 21)), (255, 255, 255, 255, 255));
        // and a see-through edge of 6 pixels around it
        assert_eq!((alpha(5, 6), alpha(6, 5), alpha(38, 37), alpha(37, 38), alpha(0, 0), alpha(43, 43)), (0, 0, 0, 0, 0, 0));
        // with the real picture as well
        let real = tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png")).unwrap();
        let icon = menu_bar_icon(&real);
        assert_eq!((icon.width(), icon.height()), (44, 44));
        assert_eq!(icon.rgba().len(), 44 * 44 * 4);
    }

    const SCALES: [f64; 9] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0, 3.5];
    const SIZES: [(u32, u32); 6] = [(360, 460), (420, 620), (537, 824), (671, 1030), (1001, 1333), (2559, 1439)];

    #[test]
    fn a_size_is_kept_in_the_pixels_of_the_screen_under_the_window() {
        // the usual case: Windows has scaled the window for its screen
        assert_eq!(on_screen((537, 824), 1.25, 1.25), (537, 824));
        assert_eq!(on_screen((420, 620), 1.0, 1.0), (420, 620));
        // moved to a screen at 125% while Windows still counts it at 100%
        assert_eq!(on_screen((430, 659), 1.0, 1.25), (538, 824));
        // and the other way round
        assert_eq!(on_screen((537, 824), 1.25, 1.0), (430, 659));
        // never nothing
        assert_eq!(on_screen((0, 0), 1.0, 1.5), (1, 1));
        // a window that Windows has scaled already comes back as itself, at every scale
        for scale in SCALES {
            for pixels in [1_u32, 359, 360, 537, 824, 1001, 2559, 3840] {
                assert_eq!(on_screen((pixels, pixels), scale, scale), (pixels, pixels), "{pixels} at {scale}");
            }
        }
    }

    #[test]
    fn the_same_size_is_told_at_either_scale() {
        // as it was left, and Windows has scaled it
        assert!(same_size((537, 824), 1.25, (537, 824), 1.25));
        // as it was left, and Windows has that still to do
        assert!(same_size((430, 659), 1.0, (537, 824), 1.25));
        // a pixel of rounding is the same size
        assert!(same_size((538, 823), 1.25, (537, 824), 1.25));
        // what 0.3.7 made of it is not
        assert!(!same_size((671, 1030), 1.25, (537, 824), 1.25));
        // nor is the size of the builder
        assert!(!same_size((525, 775), 1.25, (537, 824), 1.25));
        assert!(!same_size((420, 620), 1.0, (537, 824), 1.25));
        // one side off is off
        assert!(!same_size((537, 900), 1.25, (537, 824), 1.25));
    }

    #[test]
    fn the_window_is_as_large_at_every_start() {
        // What 0.3.7 did, in the same stand-in: the pixels were set on the
        // main screen and the move to a screen at 125% then made them a
        // quarter more. This is what was seen: 537 wide came back as 671.
        let mut old = Model { inner: (537, 824), scale: 1.0 };
        old.rescale(1.25);
        assert_eq!(old.inner, (671, 1030));

        for screen in SCALES {
            // half a pixel of the unscaled size is the most a size can move, once
            let most = (screen / 2.0).ceil() as u32;
            for left in SIZES {
                // Windows rescales at the move: the size comes back to the pixel
                assert_eq!(one_start(left, screen, true, true), left, "{left:?} at {screen}");
                assert_eq!(one_start(left, screen, true, false), left, "{left:?} at {screen}");
                // Windows rescales later, or the window is put away unseen
                for shown in [true, false] {
                    let first = one_start(left, screen, false, shown);
                    assert!(first.0.abs_diff(left.0) <= most && first.1.abs_diff(left.1) <= most, "{left:?} became {first:?} at {screen}");
                    // and from there on it does not move again, whatever the order of the starts
                    let mut kept = first;
                    for start in 0..12 {
                        kept = one_start(kept, screen, start % 3 == 0, start % 2 == 0);
                        assert_eq!(kept, first, "start {start} of {left:?} at {screen}");
                    }
                }
            }
        }
    }
}
