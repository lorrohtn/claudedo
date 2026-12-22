//! What the user sees on the screen while Claude acts: a glowing line around
//! every screen, a note at the top that says how to stop Claude, and a
//! pointer of Claude's own that goes to where Claude uses the mouse. Since
//! 0.4.2 the note also says which step Claude is at, what that step does and
//! how long the task has been running (`progress`).
//!
//! It comes up with the first thing Claude does on this PC or the first look
//! it takes at the screen, and stays until the run is over. While Claude only
//! answers, none of it is made.
//!
//! All of it is drawing. Every screen gets one see-through window that shows
//! ui/veil.html. Such a window lets the mouse through, never has the keyboard
//! and is left out of every picture of the screen: Claude does not see it,
//! and nothing Claude clicks or types can land in it. The page in it asks
//! this program for nothing; it is only told what to draw, in numbers.
//!
//! The mouse itself stays the engine's. Claude's pointer is drawn ahead of
//! it: it travels to the place the engine is about to click, and the click
//! waits that fraction of a second. The user's own pointer still jumps to
//! that place with the click, because that is how the engine clicks.
//!
//! What this file asks of Windows: which screens there are, to place, show
//! and hide its own windows and to lay them over the other windows that stay
//! on top, to pass them by in Alt+Tab, whether Windows keeps them out of
//! pictures, and where the mouse pointer is after a mouse action whose place
//! ClaudeDo was not told (a click on a numbered element instead of on a
//! place).
//!
//! On macOS a place is counted in points, not in pixels: the points of the
//! whole desktop, from the top left corner of the main screen, as macOS
//! itself counts them for the mouse. The page over a screen is told a place
//! in the pixels of its own screen (`Pane::scale`). Since the places a call
//! names may be counted in the pixels of a smaller picture of the screen,
//! Claude's pointer does not go ahead there: it goes, once the call is back,
//! to where macOS says the mouse pointer is (`on_this_system`). The windows
//! over the screens float above the menu bar, the Dock and an application
//! that fills the screen, on every Space (main.rs, `over_all`).

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, Monitor, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
#[cfg(windows)]
use windows::Win32::Foundation::POINT;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::{log, policy, Shared};

/// A place on the whole desktop, counted in the pixels of the screens (on
/// macOS: in points).
type Place = (i32, i32);

/// How long Claude's pointer takes over its first way, in milliseconds. The
/// page lets it start from under the note, so there is no distance to go by.
/// Since 0.5.0 the pointer is quicker: a click waits for it, and the user
/// still sees where the mouse goes before it acts.
const FIRST: u64 = 160;
/// The moment ClaudeDo's own window gets to leave the screen before Claude
/// looks at it, whatever else happens.
const SHORTEST: Duration = Duration::from_millis(150);
/// How long Claude's first call waits for the line and the note to show, at
/// the most. Past that it runs without them.
const LONGEST: Duration = Duration::from_millis(1500);

/// How much of what a step does fits in the note, in characters.
const MOST_SAID: usize = 72;

/// Which step Claude is at, for the note on the screen.
#[derive(Clone)]
struct Step {
    n: u32,
    /// What the step does, in a few words.
    says: String,
    /// When the task began.
    began: Instant,
}

/// The window over one screen.
struct Pane {
    label: String,
    /// Its page is loaded and it is on the screen.
    up: bool,
    /// How many of its page's pixels a place on the desktop counts for: 1 on
    /// Windows, where places are pixels already; on macOS the scale of its
    /// screen, 2 for a Retina screen.
    scale: f64,
}

#[derive(Default)]
struct State {
    /// Goes up every time the veil comes down, so the windows of one task are
    /// never taken for those of another.
    turn: u64,
    panes: Vec<Pane>,
    /// Where Claude's pointer is drawn. None: it has not shown itself yet.
    at: Option<Place>,
    typing: bool,
    /// The step the note shows. None: Claude has not taken one yet.
    step: Option<Step>,
}

pub struct Veil {
    state: Mutex<State>,
}

impl Veil {
    pub fn new() -> Self {
        Self { state: Mutex::new(State::default()) }
    }

    /// Like the state of the run: a thread that died while it held this lock
    /// does not close it for the others.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

// ---------------------------------------------------------------- what the pointer does for a call

/// What Claude's pointer does before a call runs.
#[derive(Debug, PartialEq)]
enum Lead {
    Nothing,
    /// Go to where the mouse is about to act.
    Go(Place),
    /// Claude starts to type.
    Typing,
}

/// What it does once the call is back.
#[derive(Debug, Default, PartialEq)]
struct Trail {
    /// The typing is over.
    typed: bool,
    /// The mouse ended here: the far end of a drag.
    to: Option<Place>,
    /// ClaudeDo was not told where the mouse went: Windows is asked where the pointer is.
    find: bool,
    /// The button went down this many times.
    presses: u8,
}

/// Does the call point at a numbered element? Then it goes by that number,
/// also when it names a place as well, and only the engine knows where that
/// element is.
fn numbered(input: &Value) -> bool {
    input.get("label").is_some_and(|label| !label.is_null())
}

/// The place a call of the engine names itself.
fn aim(input: &Value) -> Option<Place> {
    if numbered(input) {
        None
    } else {
        policy::point(input, "loc")
    }
}

fn types(tool: &str) -> bool {
    matches!(tool.strip_prefix(policy::OWN), Some("type_text" | "type_login"))
}

fn lead_for(tool: &str, input: &Value) -> Lead {
    if types(tool) {
        return Lead::Typing;
    }
    let place = match tool.strip_prefix(policy::ENGINE) {
        Some("Click" | "Scroll") => aim(input),
        // a drag begins where the call says it begins, or else where the mouse already is
        Some("Move") if policy::is_true(input, "drag") => policy::point(input, "from_loc"),
        Some("Move") => aim(input),
        _ => None,
    };
    place.map_or(Lead::Nothing, Lead::Go)
}

fn trail_for(tool: &str, input: &Value, ok: bool) -> Trail {
    if types(tool) {
        return Trail { typed: true, ..Trail::default() };
    }
    let Some(name @ ("Click" | "Scroll" | "Move")) = tool.strip_prefix(policy::ENGINE) else {
        return Trail::default();
    };
    let dragged = name == "Move" && policy::is_true(input, "drag");
    let clicks = input.get("clicks").and_then(Value::as_u64).unwrap_or(1).min(3) as u8;
    Trail {
        typed: false,
        to: if dragged && ok { aim(input) } else { None },
        // a drag that failed may have ended anywhere on its way
        find: numbered(input) || (dragged && !ok),
        presses: if name == "Click" && ok { clicks } else { 0 },
    }
}

/// How long Claude's pointer takes over a way, in milliseconds: longer for a
/// longer way, and never long enough to sit and wait for.
fn glide(from: Place, to: Place) -> u64 {
    let way = (to.0 as f64 - from.0 as f64).hypot(to.1 as f64 - from.1 as f64);
    if way < 2.0 {
        return 0;
    }
    (60.0 + way * 0.07).clamp(80.0, 160.0) as u64
}

// ---------------------------------------------------------------- the windows

/// Do this on the main thread, in its own turn and not in the middle of what
/// the main thread is doing now.
fn later(app: &AppHandle, work: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || work(&handle));
    });
}

/// Make the window for one screen. It is made hidden; `unveil` puts it on the
/// screen once its page is there.
fn build(app: &AppHandle, label: &str, screen: &Monitor) -> tauri::Result<WebviewWindow> {
    let (at, size) = (*screen.position(), *screen.size());
    // the colour of ClaudeDo's window (since 0.4.11): #rrggbb or one of a few names, and never anything else
    let theme = app.state::<Shared>().settings.lock().map(|settings| settings.theme.clone()).unwrap_or_default();
    let theme = if crate::store::is_colour(&theme) { theme } else { String::new() };
    // On macOS the window covers the menu bar as well, and on a MacBook with
    // a notch the camera sits in the middle of it, where the note hangs: the
    // page is told how far down its screen the menu bar reaches, in its own
    // pixels, so the note can hang below it.
    #[cfg(target_os = "macos")]
    let below = format!(" top: {},", (screen.work_area().position.y - at.y).max(0));
    #[cfg(not(target_os = "macos"))]
    let below = "";
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App("veil.html".into()))
        .title("ClaudeDo")
        // where this screen begins on the desktop, so the page can turn a
        // place on the desktop into a place on itself, and the colour to draw in
        .initialization_script(format!("window.__veil = {{ x: {}, y: {},{below} theme: '{theme}' }};", at.x, at.y))
        .on_page_load(|window, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                let label = window.label().to_string();
                later(window.app_handle(), move |app| unveil(app, &label));
            }
        })
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .focusable(false)
        .visible(false);
    #[cfg(target_os = "macos")]
    let win = win.visible_on_all_workspaces(true);
    let win = win.build()?;
    // Over its screen, from edge to edge. The place goes first: a window that
    // arrives on a screen with another scale is given another size there.
    #[cfg(not(target_os = "macos"))]
    let fits = (0..2).any(|_| {
        let _ = win.set_position(at);
        let _ = win.set_size(size);
        win.outer_position().ok() == Some(at) && win.outer_size().ok() == Some(size)
    });
    // macOS places windows in points: the pixels of a screen are turned into
    // points by that screen's own scale, not by the one the window has before
    // it gets there.
    #[cfg(target_os = "macos")]
    let fits = {
        let scale = screen.scale_factor();
        let near = |a: i64, b: i64| (a - b).abs() <= scale.ceil() as i64;
        (0..2).any(|_| {
            let _ = win.set_position(at.to_logical::<f64>(scale));
            let _ = win.set_size(size.to_logical::<f64>(scale));
            let (Ok(now), Ok(big)) = (win.outer_position(), win.outer_size()) else { return false };
            near(now.x.into(), at.x.into()) && near(now.y.into(), at.y.into()) && near(big.width.into(), size.width.into()) && near(big.height.into(), size.height.into())
        })
    };
    #[cfg(target_os = "macos")]
    crate::over_all(&win);
    if !fits {
        log::line(&format!("veil: the window for the screen at {}, {} did not take the size of its screen", at.x, at.y));
    }
    // The mouse goes through it. That makes it a layered window to Windows,
    // which draws such a window only once it was told how solid it is.
    let _ = win.set_ignore_cursor_events(true);
    crate::solid(&win);
    // Alt+Tab passes it by. From here on nothing is asked of the windowing
    // library that would make it write the marks of this window anew.
    crate::aside(&win);
    // and it is in no picture of the screen
    let _ = win.set_content_protected(true);
    Ok(win)
}

/// A page is loaded: put its window on the screen and tell the page how
/// things stand. Runs on the main thread.
fn unveil(app: &AppHandle, label: &str) {
    let shared = app.state::<Shared>();
    let (at, typing, step, scale) = {
        let mut state = shared.veil.state();
        let now = (state.at, state.typing, state.step.clone());
        // the page of a task that is over finds no window of its own
        let Some(pane) = state.panes.iter_mut().find(|pane| pane.label == label) else { return };
        if pane.up {
            return;
        }
        // from here on, what Claude's pointer does is sent to this page as well
        pane.up = true;
        (now.0, now.1, now.2, pane.scale)
    };
    let Some(win) = app.get_webview_window(label) else { return };
    if !crate::out_of_pictures(&win) {
        // a window Claude would see stays away
        if let Some(pane) = shared.veil.state().panes.iter_mut().find(|pane| pane.label == label) {
            pane.up = false;
        }
        log::line("veil: the system does not keep it out of pictures of the screen, so it stays away");
        return;
    }
    crate::glass(&win, true);
    crate::on_top(&win);
    let mut js = String::from("window.veil&&window.veil.begin();");
    if let Some(step) = &step {
        js.push_str(&step_js(step));
    }
    if let Some(at) = at {
        js.push_str(&point_js(at, scale, 0));
    }
    if typing {
        js.push_str("window.veil&&window.veil.typing(true);");
    }
    let _ = win.eval(js);
    if let (Ok(at), Ok(size)) = (win.outer_position(), win.outer_size()) {
        log::line(&format!("veil: up over the screen at {}, {} ({} x {})", at.x, at.y, size.width, size.height));
    }
}

/// Have all of these windows shown themselves? Also yes when there are none:
/// then there is nothing to wait for.
fn all_up(panes: &[Pane]) -> bool {
    panes.iter().all(|pane| pane.up)
}

/// The screens were marked a moment ago, for Claude's first look or action.
/// That call waits here until the line and the note are on the screen, so the
/// user sees them before anything happens, and for a moment at the least, so
/// ClaudeDo's own window is off the screen before Claude looks at it. Not for
/// the main thread: that is the one that puts the windows up.
pub fn settle(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let since = Instant::now();
    std::thread::sleep(SHORTEST);
    while !all_up(&shared.veil.state().panes) && since.elapsed() < LONGEST {
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Claude starts to act: mark every screen. Runs on the main thread.
pub fn raise(app: &AppHandle) {
    lower(app);
    let shared = app.state::<Shared>();
    let turn = shared.veil.state().turn;
    let screens = match app.available_monitors() {
        Ok(screens) => screens,
        Err(e) => {
            log::line(&format!("veil: the system did not say which screens there are: {e}"));
            return;
        }
    };
    let mut made = 0;
    for (n, screen) in screens.iter().enumerate() {
        let label = format!("veil-{turn}-{n}");
        // Written down before it is made: its page can be loaded before this
        // loop is done.
        {
            let mut state = shared.veil.state();
            if state.turn != turn {
                return;
            }
            state.panes.push(Pane { label: label.clone(), up: false, scale: scale_of(screen) });
        }
        match build(app, &label, screen) {
            Ok(win) => {
                if shared.veil.state().turn != turn {
                    // Claude was stopped while the windows were being made
                    let _ = win.destroy();
                    return;
                }
                made += 1;
            }
            Err(e) => {
                shared.veil.state().panes.retain(|pane| pane.label != label);
                log::line(&format!("veil: no window for screen {}: {e}", n + 1));
            }
        }
    }
    log::line(&format!("veil: made for {made} of {} screens", screens.len()));
}

/// Claude is done or was stopped: everything that was drawn goes away. Runs
/// on the main thread.
pub fn lower(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let panes: Vec<Pane> = {
        let mut state = shared.veil.state();
        state.turn += 1;
        state.at = None;
        state.typing = false;
        state.step = None;
        state.panes.drain(..).collect()
    };
    for pane in panes {
        if let Some(win) = app.get_webview_window(&pane.label) {
            // off the screen at once; the window itself is cleared away right after
            crate::glass(&win, false);
            let _ = win.destroy();
        }
    }
}

/// How many of a page's pixels a place on the desktop counts for (`Pane::scale`).
fn scale_of(screen: &Monitor) -> f64 {
    #[cfg(target_os = "macos")]
    {
        let scale = screen.scale_factor();
        if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = screen;
        1.0
    }
}

// ---------------------------------------------------------------- Claude's pointer

/// The windows that are on the screen.
fn up(state: &State) -> Vec<String> {
    state.panes.iter().filter(|pane| pane.up).map(|pane| pane.label.clone()).collect()
}

/// The windows that are on the screen, each with its scale.
fn up_scaled(state: &State) -> Vec<(String, f64)> {
    state.panes.iter().filter(|pane| pane.up).map(|pane| (pane.label.clone(), pane.scale)).collect()
}

/// What a page is told to send Claude's pointer to a place, in its own pixels.
fn point_js(to: Place, scale: f64, ms: u64) -> String {
    if scale == 1.0 {
        format!("window.veil&&window.veil.point({},{},{ms});", to.0, to.1)
    } else {
        let at = |v: i32| (f64::from(v) * scale).round() as i64;
        format!("window.veil&&window.veil.point({},{},{ms});", at(to.0), at(to.1))
    }
}

/// Tell the pages in these windows what to draw. Their windows are laid over
/// whatever came up since: Claude's pointer goes over a menu that just
/// opened, not under it.
fn tell(app: &AppHandle, labels: &[String], js: &str) {
    for label in labels {
        if let Some(win) = app.get_webview_window(label) {
            crate::on_top(&win);
            let _ = win.eval(js);
        }
    }
}

/// Send Claude's pointer to a place. Gives back how long it takes to get
/// there: no time at all when no screen shows it.
fn go(app: &AppHandle, to: Place) -> Duration {
    let shared = app.state::<Shared>();
    let (panes, from) = {
        let mut state = shared.veil.state();
        let from = state.at.replace(to);
        (up_scaled(&state), from)
    };
    if panes.is_empty() {
        return Duration::ZERO;
    }
    let ms = from.map_or(FIRST, |from| glide(from, to));
    for (label, scale) in panes {
        tell(app, &[label], &point_js(to, scale, ms));
    }
    Duration::from_millis(ms)
}

fn typing(app: &AppHandle, on: bool) {
    let shared = app.state::<Shared>();
    let labels = {
        let mut state = shared.veil.state();
        state.typing = on;
        up(&state)
    };
    tell(app, &labels, &format!("window.veil&&window.veil.typing({on});"));
}

/// The button went down where Claude's pointer is, once it has got there.
fn press(app: &AppHandle, times: u8, after: Duration) {
    let labels = up(&app.state::<Shared>().veil.state());
    tell(app, &labels, &format!("window.veil&&window.veil.press({times},{});", after.as_millis()));
}

/// What a step does, in a few words for the note on the screen. The chat
/// shows a step as its kind and its detail in two columns; the note has one
/// line, so the kind goes in front where the detail does not say it itself.
/// These are the words of the chat (policy.rs, `describe`): what is typed
/// from the vault is never among them.
fn says(name: &str, detail: &str) -> String {
    let said = match name {
        "type" => format!("Type {detail}"),
        "shortcut" => format!("Press {detail}"),
        "scroll" => format!("Scroll {detail}"),
        "wait" => match detail.strip_prefix("Up to ") {
            Some(long) => format!("Wait up to {long}"),
            None => "Wait".to_string(),
        },
        "waitfor" => format!("Wait for {detail}"),
        "search" => format!("Look up {detail}"),
        "powershell" => format!("Run {detail}"),
        "click" | "screenshot" | "snapshot" | "app" | "move" | "clipboard" | "displayinventory" | "login" | "logins" => detail.to_string(),
        _ => format!("{name}: {detail}"),
    };
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if said.chars().count() > MOST_SAID {
        format!("{}...", said.chars().take(MOST_SAID - 3).collect::<String>())
    } else {
        said
    }
}

/// What a page is told about a step. The words go as a piece of JSON text:
/// whatever they hold, the page gets them as text and as nothing else.
fn step_js(step: &Step) -> String {
    let says = serde_json::to_string(&step.says).unwrap_or_else(|_| "\"\"".to_string()).replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029");
    format!("window.veil&&window.veil.step({},{says},{});", step.n, step.began.elapsed().as_millis())
}

/// A step was let through: the note on the screen says which one it is, what
/// it does and how long the task has been running. A screen that comes up
/// later is told the same (`unveil`).
pub fn progress(app: &AppHandle, n: u32, name: &str, detail: &str, ran: Duration) {
    let now = Instant::now();
    let step = Step { n, says: says(name, detail), began: now.checked_sub(ran).unwrap_or(now) };
    let js = step_js(&step);
    let shared = app.state::<Shared>();
    let labels = {
        let mut state = shared.veil.state();
        state.step = Some(step);
        up(&state)
    };
    tell(app, &labels, &js);
}

/// Where the mouse pointer is on the desktop. Only its place is asked for.
#[cfg(windows)]
fn pointer() -> Option<Place> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some((at.x, at.y))
}

/// Where the mouse pointer is on the desktop, in points from the top left
/// corner of the main screen. Only its place is asked for: an event that is
/// made and never sent says where the pointer is now.
#[cfg(target_os = "macos")]
fn pointer() -> Option<Place> {
    use core_graphics::event::CGEvent;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
    let at = CGEvent::new(source).ok()?.location();
    (at.x.is_finite() && at.y.is_finite()).then(|| (at.x.round() as i32, at.y.round() as i32))
}

/// What the pointer does on this system. On Windows a place a call names is
/// a place on the desktop. On macOS it may be counted in the pixels of a
/// smaller picture of the screen: Claude's pointer then does not go ahead to
/// it, and once the call is back it goes to where macOS says the mouse is.
fn on_this_system(lead: Lead, trail: Trail) -> (Lead, Trail) {
    if cfg!(target_os = "macos") {
        let went = matches!(lead, Lead::Go(_)) || trail.to.is_some();
        let lead = if matches!(lead, Lead::Go(_)) { Lead::Nothing } else { lead };
        (lead, Trail { to: None, find: trail.find || went, ..trail })
    } else {
        (lead, trail)
    }
}

/// A call was let through and is about to run. Claude's pointer goes ahead of
/// the mouse; what comes back is how long the call waits for it.
pub fn lead(app: &AppHandle, tool: &str, input: &Value) -> Duration {
    let (lead, _) = on_this_system(lead_for(tool, input), Trail::default());
    match lead {
        Lead::Nothing => Duration::ZERO,
        Lead::Go(to) => go(app, to),
        Lead::Typing => {
            typing(app, true);
            Duration::ZERO
        }
    }
}

/// The call is back: the pointer shows what happened.
pub fn trail(app: &AppHandle, tool: &str, input: &Value, ok: bool) {
    let (_, trail) = on_this_system(lead_for(tool, input), trail_for(tool, input, ok));
    if trail.typed {
        typing(app, false);
    }
    let place = trail.to.or_else(|| if trail.find { pointer() } else { None });
    let wait = place.map_or(Duration::ZERO, |to| go(app, to));
    if trail.presses > 0 {
        press(app, trail.presses, wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CLICK: &str = "mcp__windows__Click";
    const MOVE: &str = "mcp__windows__Move";
    const SCROLL: &str = "mcp__windows__Scroll";

    #[test]
    fn the_pointer_goes_ahead_to_a_place_the_call_names() {
        assert_eq!(lead_for(CLICK, &json!({ "loc": [57, 75] })), Lead::Go((57, 75)));
        assert_eq!(lead_for(CLICK, &json!({ "loc": "[57, 75]", "clicks": 2 })), Lead::Go((57, 75)));
        assert_eq!(lead_for(SCROLL, &json!({ "loc": [-300, 40], "direction": "down" })), Lead::Go((-300, 40)));
        assert_eq!(lead_for(MOVE, &json!({ "loc": [10, 20] })), Lead::Go((10, 20)));
    }

    #[test]
    fn a_numbered_element_is_only_found_afterwards() {
        // the engine goes by the number, also when a place is named beside it
        assert_eq!(lead_for(CLICK, &json!({ "label": 14 })), Lead::Nothing);
        assert_eq!(lead_for(CLICK, &json!({ "label": 14, "loc": [1, 2] })), Lead::Nothing);
        assert_eq!(trail_for(CLICK, &json!({ "label": 14 }), true), Trail { find: true, presses: 1, ..Trail::default() });
        assert_eq!(trail_for(SCROLL, &json!({ "label": 3 }), true), Trail { find: true, ..Trail::default() });
        // a number that is not there is no number
        assert_eq!(lead_for(CLICK, &json!({ "label": null, "loc": [1, 2] })), Lead::Go((1, 2)));
    }

    #[test]
    fn a_click_shows_as_many_times_as_the_button_went_down() {
        assert_eq!(trail_for(CLICK, &json!({ "loc": [1, 2] }), true), Trail { presses: 1, ..Trail::default() });
        assert_eq!(trail_for(CLICK, &json!({ "loc": [1, 2], "clicks": 2 }), true), Trail { presses: 2, ..Trail::default() });
        assert_eq!(trail_for(CLICK, &json!({ "loc": [1, 2], "clicks": 9 }), true), Trail { presses: 3, ..Trail::default() });
        // hovering is no click, and neither is a click that failed
        assert_eq!(trail_for(CLICK, &json!({ "loc": [1, 2], "clicks": 0 }), true), Trail::default());
        assert_eq!(trail_for(CLICK, &json!({ "loc": [1, 2] }), false), Trail::default());
    }

    #[test]
    fn a_drag_starts_at_its_start_and_ends_at_its_end() {
        let drag = json!({ "loc": [400, 300], "drag": true, "from_loc": [100, 100] });
        assert_eq!(lead_for(MOVE, &drag), Lead::Go((100, 100)));
        assert_eq!(trail_for(MOVE, &drag, true), Trail { to: Some((400, 300)), ..Trail::default() });
        // from where the mouse already is: nothing to go to beforehand
        assert_eq!(lead_for(MOVE, &json!({ "loc": [400, 300], "drag": "true" })), Lead::Nothing);
        // a drag that failed ended somewhere on its way
        assert_eq!(trail_for(MOVE, &drag, false), Trail { find: true, ..Trail::default() });
    }

    #[test]
    fn typing_shows_while_it_lasts() {
        for tool in ["mcp__claudedo__type_text", "mcp__claudedo__type_login"] {
            assert_eq!(lead_for(tool, &json!({ "text": "uptime" })), Lead::Typing);
            assert_eq!(trail_for(tool, &json!({ "text": "uptime" }), false), Trail { typed: true, ..Trail::default() });
        }
        assert_eq!(lead_for("mcp__claudedo__press_keys", &json!({ "keys": "enter" })), Lead::Nothing);
        assert_eq!(trail_for("mcp__claudedo__press_keys", &json!({ "keys": "enter" }), true), Trail::default());
    }

    #[test]
    fn what_does_not_use_the_mouse_leaves_the_pointer_alone() {
        for tool in ["mcp__windows__Screenshot", "mcp__windows__Snapshot", "mcp__windows__App", "mcp__windows__Wait", "mcp__claudedo__wait", "mcp__other__Click", ""] {
            assert_eq!(lead_for(tool, &json!({ "loc": [1, 2] })), Lead::Nothing, "{tool}");
            assert_eq!(trail_for(tool, &json!({ "loc": [1, 2], "label": 4 }), true), Trail::default(), "{tool}");
        }
        // scrolling where the mouse already is moves nothing
        assert_eq!(lead_for(SCROLL, &json!({ "direction": "down" })), Lead::Nothing);
        assert_eq!(trail_for(SCROLL, &json!({ "direction": "down" }), true), Trail::default());
    }

    #[test]
    fn the_note_says_a_step_in_a_few_words() {
        // where the detail is a sentence of its own, it is the whole of it
        assert_eq!(says("click", "Click at 512, 300"), "Click at 512, 300");
        assert_eq!(says("screenshot", "Look at the screen"), "Look at the screen");
        assert_eq!(says("app", "Switch to Remote Desktop"), "Switch to Remote Desktop");
        assert_eq!(says("login", "The password of \"lab\", not shown here"), "The password of \"lab\", not shown here");
        // where it is not, the kind of step goes in front
        assert_eq!(says("type", "uptime, then Enter"), "Type uptime, then Enter");
        assert_eq!(says("shortcut", "ctrl+c"), "Press ctrl+c");
        assert_eq!(says("scroll", "3 down"), "Scroll 3 down");
        assert_eq!(says("wait", "Up to 10 s"), "Wait up to 10 s");
        assert_eq!(says("wait", "?"), "Wait");
        assert_eq!(says("powershell", "Get-Service  spooler"), "Run Get-Service spooler");
        assert_eq!(says("search", "what does error 0x80070005 mean"), "Look up what does error 0x80070005 mean");
        assert_eq!(says("registry", "{\"mode\":\"get\"}"), "registry: {\"mode\":\"get\"}");
        // one line, and never a long one
        assert_eq!(says("type", "one\ntwo"), "Type one two");
        let long = says("type", &"a".repeat(200));
        assert_eq!(long.chars().count(), MOST_SAID);
        assert!(long.ends_with("..."));
    }

    #[test]
    fn the_page_gets_a_step_as_text_whatever_it_holds() {
        let step = |says: &str| Step { n: 7, says: says.to_string(), began: Instant::now() };
        assert!(step_js(&step("Click at 512, 300")).starts_with("window.veil&&window.veil.step(7,\"Click at 512, 300\","));
        assert!(step_js(&step("Click at 512, 300")).ends_with(");"));
        // quotes, a backslash and what would end a line stay inside the text
        assert!(step_js(&step("Type say \"hi\"); alert(1); //\\")).starts_with("window.veil&&window.veil.step(7,\"Type say \\\"hi\\\"); alert(1); //\\\\\","));
        assert!(step_js(&step("a\u{2028}b\u{2029}c")).starts_with("window.veil&&window.veil.step(7,\"a\\u2028b\\u2029c\","));
        assert!(!step_js(&step("a\nb")).contains('\n'));
    }

    #[test]
    fn the_first_call_waits_for_every_screen_and_for_none_when_there_is_none() {
        let pane = |up: bool| Pane { label: "veil-0-0".into(), up, scale: 1.0 };
        assert!(all_up(&[]));
        assert!(all_up(&[pane(true), pane(true)]));
        assert!(!all_up(&[pane(true), pane(false)]));
        assert!(!all_up(&[pane(false)]));
        // never long: the call runs without the line when a screen does not show it
        assert!(SHORTEST < LONGEST && LONGEST <= Duration::from_secs(2));
    }

    #[test]
    fn a_page_is_told_a_place_in_its_own_pixels() {
        assert_eq!(point_js((57, -75), 1.0, 300), "window.veil&&window.veil.point(57,-75,300);");
        assert_eq!(point_js((57, -75), 2.0, 0), "window.veil&&window.veil.point(114,-150,0);");
        assert_eq!(point_js((101, 10), 1.5, 0), "window.veil&&window.veil.point(152,15,0);");
    }

    #[test]
    fn on_a_mac_the_pointer_follows_the_mouse_afterwards() {
        let click = json!({ "loc": [57, 75] });
        let drag = json!({ "loc": [400, 300], "drag": true, "from_loc": [100, 100] });
        let (lead, trail) = on_this_system(lead_for(CLICK, &click), trail_for(CLICK, &click, true));
        let (drag_lead, drag_trail) = on_this_system(lead_for(MOVE, &drag), trail_for(MOVE, &drag, true));
        let scroll = json!({ "direction": "down" });
        let (_, still) = on_this_system(lead_for(SCROLL, &scroll), trail_for(SCROLL, &scroll, true));
        if cfg!(target_os = "macos") {
            assert_eq!(lead, Lead::Nothing);
            assert_eq!(trail, Trail { find: true, presses: 1, ..Trail::default() });
            assert_eq!(drag_lead, Lead::Nothing);
            assert_eq!(drag_trail, Trail { find: true, ..Trail::default() });
        } else {
            assert_eq!(lead, Lead::Go((57, 75)));
            assert_eq!(trail, Trail { presses: 1, ..Trail::default() });
            assert_eq!(drag_lead, Lead::Go((100, 100)));
            assert_eq!(drag_trail, Trail { to: Some((400, 300)), ..Trail::default() });
        }
        // scrolling where the mouse already is moves nothing, on either system
        assert_eq!(still, Trail::default());
        // typing stays typing
        let typed = on_this_system(Lead::Typing, Trail { typed: true, ..Trail::default() });
        assert_eq!(typed, (Lead::Typing, Trail { typed: true, ..Trail::default() }));
    }

    #[test]
    fn a_longer_way_takes_longer_but_never_long() {
        assert_eq!(glide((10, 10), (10, 10)), 0);
        assert_eq!(glide((10, 10), (11, 10)), 0);
        assert_eq!(glide((0, 0), (60, 0)), 80);
        assert_eq!(glide((0, 0), (1000, 0)), 130);
        assert_eq!(glide((0, 0), (300, 400)), 95);
        assert_eq!(glide((-1920, 0), (3840, 2160)), 160);
        // a place far off the desktop does not break the sum
        assert_eq!(glide((i32::MIN, i32::MIN), (i32::MAX, i32::MAX)), 160);
        assert!(glide((0, 0), (500, 0)) < FIRST);
    }
}
