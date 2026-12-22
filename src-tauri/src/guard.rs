//! Where the Esc key cannot be heard, Claude does not get to use the mouse or
//! the keyboard.
//!
//! A Remote Desktop window that fills the screen keeps the whole keyboard to
//! itself: every key goes to the far computer and Windows never tells
//! ClaudeDo that Esc was pressed. So before each thing Claude does ClaudeDo
//! looks at which window is in front. This reads the class name and the size
//! of that one window, nothing of what is in it.
//!
//! What follows from the answer is in engine.rs (`Listener::clear`): ClaudeDo
//! has such a session taken out of full screen, with the key combination the
//! Remote Desktop program itself has for that, and where that does not help
//! the mouse and the keyboard stay still.
//!
//! In a window the far screen is usually larger than the window, and the
//! Remote Desktop program then shows scroll bars. Since 0.3.7 Claude is told
//! to switch on that program's own "Smart sizing" there, through the menu of
//! the window, the way a person does (the rules in engine.rs, `system`).
//! ClaudeDo itself sends that window nothing and reads nothing more of it
//! than is said above.
//!
//! One more thing is read of the window in front, and only at the moment a
//! login out of the vault or out of 1Password is about to be typed: the name
//! of its program and the text in its title bar (`front_window`). The user
//! can tie a login to both, and ClaudeDo then types it nowhere else (field.rs).
//!
//! Since 0.4.6 the name of the program in front is also read before Claude
//! uses the keyboard, and before a login of 1Password is typed
//! (`keeper_in_front`): where 1Password itself or the Windows Hello prompt
//! it asks with is in front, no key is pressed and nothing is typed, for
//! that window would get the keys. Windows is asked for the name of the
//! program and for nothing else about it.
//!
//! Since 0.5.1 a click, a scroll or a move of the mouse that would land on a
//! window of theirs is refused as well (`keeper_at`). For that Windows is
//! asked which window is at that place, and which windows are on the
//! screens, the top one first, and of each one: is it shown, how large is
//! it, and which program is it of. Nothing is sent to any of those windows
//! and nothing of what is in them is read. What this does not see:
//! 1Password in a browser.
//!
//! Since 0.5.2 Claude looks at the screen whatever is on it, at the user's
//! word: a window of 1Password that is open, in front or not, no longer
//! stops a look. From 0.4.6 a look was refused while 1Password was in front,
//! and 0.5.1 refused it while a window of 1Password showed anywhere on a
//! screen, which stopped every task for as long as 1Password was open. What
//! such a window shows at that moment goes to Claude with the rest of the
//! screen. Claude's keys and Claude's mouse stay off it, as said above. The
//! small grey copies ClaudeDo itself takes to see whether the screen changed
//! are taken there as well (engine.rs, `shoot`); those stay in memory.
//!
//! Also taken back in 0.5.2: where the Esc key stays unheard, the mouse and
//! the keyboard stay still, as they always did (`DEAF`), and a command, a
//! file, a program or a setting goes through again. 0.5.1 let only a look
//! through there.
//!
//! On macOS the window server is asked instead (CGWindowListCopyWindowInfo):
//! of the windows on the screen, front to back, the first ordinary one is
//! the window in front, and its program is the name of the application that
//! owns it, in small letters ("1password", "google chrome"). Its title is
//! only given where the user has allowed ClaudeDo to record the screen; else
//! it is empty. A Remote Desktop window there does not keep the Esc key to
//! itself the way mstsc does in full screen, so `front` always says `Other`.
//! `keeper_at` asks the same list, and takes the places of Claude's mouse
//! steps from the pixels of its pictures to points first (`scale`).

#[cfg(windows)]
use std::ffi::c_void;
use std::path::PathBuf;

#[cfg(windows)]
use windows::core::{BOOL, PWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
#[cfg(windows)]
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
#[cfg(windows)]
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WindowFromPoint, GA_ROOT,
    GWL_EXSTYLE, WS_EX_TRANSPARENT,
};

/// The window class of the Remote Desktop program of Windows (mstsc).
#[cfg(windows)]
const REMOTE_DESKTOP: &str = "TscShellContainerClass";

/// What Claude reads when ClaudeDo has just taken the session out of full
/// screen, in place of the mouse or keyboard action it asked for.
pub const FREED: &str = "The Remote Desktop session in front filled the whole screen. In that state it keeps the keyboard to itself and the user's Esc key cannot stop you, so ClaudeDo has just taken it out of full screen with Ctrl+Alt+Break. It now runs in a window, and nothing of this call was done. Look at the screen again before you go on: everything is in another place now. When that window has a scroll bar of its own along its bottom or right edge, the far screen does not fit in it: turn on smart sizing first, the way your rules say, so the whole far screen is in view. Do not maximise the window and do not put it back in full screen. ClaudeDo puts the session back in full screen when the task ends, but only when this window is in front at that moment: so when your work is done, bring this window to the front again before you write your report.";

/// What Claude reads when the session still fills the screen.
pub const DEAF: &str = "The Remote Desktop window in front fills the whole screen. In that state it keeps the keyboard to itself and the user's Esc key cannot stop you, so ClaudeDo does not let you use the mouse or the keyboard there. ClaudeDo could not take it out of full screen by itself. Do not try to get around this. Tell the user to make the Remote Desktop window smaller than the screen (Ctrl+Alt+Break, or the bar at the top of the screen) and to send the task again.";

/// The window in front, as far as the Esc key goes. The number is the one
/// Windows knows that window by. It is only ever compared, to tell later on
/// whether the same window is in front again.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Front {
    /// Not a Remote Desktop session, or nothing at all: Esc is heard.
    Other,
    /// A Remote Desktop session in a window: Esc is heard.
    Windowed(isize),
    /// A Remote Desktop session that fills its screen: Esc is not heard.
    Full(isize),
}

/// Does a window with these edges cover a whole screen with those edges?
#[cfg(windows)]
fn covers(window: &RECT, screen: &RECT) -> bool {
    window.left <= screen.left && window.top <= screen.top && window.right >= screen.right && window.bottom >= screen.bottom
}

/// Does a Remote Desktop window fill its screen? When Windows does not say
/// how large the window or the screen is, the careful answer is yes.
#[cfg(windows)]
fn fills(window: Option<&RECT>, screen: Option<&RECT>) -> bool {
    match (window, screen) {
        (Some(window), Some(screen)) => covers(window, screen),
        _ => true,
    }
}

/// Which window is in front: a Remote Desktop session, and does it fill its screen?
#[cfg(windows)]
pub fn front() -> Front {
    unsafe {
        let front = GetForegroundWindow();
        if front.0.is_null() {
            return Front::Other;
        }
        let mut class = [0u16; 64];
        let length = GetClassNameW(front, &mut class);
        if length <= 0 || String::from_utf16_lossy(&class[..length as usize]) != REMOTE_DESKTOP {
            return Front::Other;
        }
        let mut edges = RECT::default();
        let window = GetWindowRect(front, &mut edges).is_ok().then_some(edges);
        let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let screen = GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST), &mut monitor).as_bool().then_some(monitor.rcMonitor);
        let number = front.0 as isize;
        if fills(window.as_ref(), screen.as_ref()) {
            Front::Full(number)
        } else {
            Front::Windowed(number)
        }
    }
}

/// The file name of a program, in small letters: "C:\Windows\System32\mstsc.exe" is "mstsc.exe".
#[cfg_attr(not(windows), allow(dead_code))]
fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// Where the program of this process is: the file it was started from.
/// This asks Windows for the name of the program and for nothing else about
/// the process. None: Windows does not say, or the process is gone.
#[cfg(windows)]
pub fn image_of(process_id: u32) -> Option<PathBuf> {
    if process_id == 0 {
        return None;
    }
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).is_ok();
        let _ = CloseHandle(process);
        if !named || length == 0 {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(&path[..length as usize])))
    }
}

/// The process this window belongs to, by the number Windows knows it by. 0: Windows does not say.
#[cfg(windows)]
fn process_of(window: HWND) -> u32 {
    let mut process_id = 0u32;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process_id)) };
    process_id
}

/// Which program does this window belong to? Its file name, in small
/// letters. This asks Windows for the name of the program and for nothing
/// else about it. None: Windows does not say.
#[cfg(windows)]
fn program_of(window: HWND) -> Option<String> {
    image_of(process_of(window)).map(|path| file_name(&path.to_string_lossy()))
}

/// The window in front, as far as a login goes (field.rs): a login can be
/// tied to a program and to a window.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// The number Windows knows the window by. Only ever compared.
    pub number: isize,
    /// The file name of its program, in small letters. None: Windows does not say.
    pub program: Option<String>,
    /// What stands in its title bar. Compared with what the user wrote for a
    /// login; never kept and never written to the log.
    pub title: String,
}

/// The programs Claude's keys and Claude's mouse stay off: 1Password, and
/// the Windows prompt that asks the user to approve with Windows Hello.
/// Claude does see them, like anything else on the screen (since 0.5.2).
/// On macOS (the names of the applications, in small letters): 1Password,
/// and the system's prompts for Touch ID and for a password that it asks the
/// user with. Both lists hold on both systems: a name of the one never turns
/// up on the other.
const KEEPERS: [&str; 9] = [
    "1password.exe",
    "credentialuibroker.exe",
    "1password",
    "1password 7",
    "coreautha",
    "coreauthd",
    "localauthenticationremoteservice",
    "localauthenticationuiservice",
    "securityagent",
];

/// What Claude reads when it asks for the keyboard while 1Password or its
/// Windows Hello prompt is in front.
#[cfg(windows)]
pub const KEEPER_IN_FRONT: &str = "1Password, or the Windows Hello prompt it asks the user with, is in front, so that window would get the keys. ClaudeDo presses no key there and does not move or resize that window: only the user works in it. Nothing of this call was done. You can still look at the screen. To go on, bring the window you work in to the front with App in mode switch, look at the screen, and use the keyboard there. A Windows Hello prompt is the user's to answer: leave it alone, wait a few seconds with wait and look again, and when it stays, say in your report that it is waiting for the user.";
/// What Claude reads when it asks for the keyboard while 1Password or its
/// Touch ID or password prompt is in front.
#[cfg(not(windows))]
pub const KEEPER_IN_FRONT: &str = "1Password, or the Touch ID or password prompt it asks the user with, is in front, so that window would get the keys. ClaudeDo presses no key there and does not move or resize that window: only the user works in it. Nothing of this call was done. You can still look at the screen. To go on, bring the window you work in to the front with App in mode switch, look at the screen, and use the keyboard there. Such a prompt is the user's to answer: leave it alone, wait a few seconds with wait and look again, and when it stays, say in your report that it is waiting for the user.";

/// Is this (a file name in small letters) 1Password or the Windows Hello prompt?
pub fn is_keeper(program: &str) -> bool {
    KEEPERS.contains(&program)
}

/// Is 1Password or the Windows Hello prompt in front? Asks Windows for the
/// name of the program of the window in front, nothing else.
#[cfg(windows)]
pub fn keeper_in_front() -> bool {
    unsafe {
        let front = GetForegroundWindow();
        !front.0.is_null() && program_of(front).is_some_and(|program| is_keeper(&program))
    }
}

/// What Claude reads when a mouse step would land on a window of 1Password
/// or of its Windows Hello prompt (since 0.5.1).
#[cfg(windows)]
pub const KEEPER_THERE: &str = "The place this call acts on is on a window of 1Password, or of the Windows Hello prompt it asks the user with. Only the user works in those: ClaudeDo does not let you click, scroll or move the mouse there. Nothing of this call was done. Go on in the window you work in; when the task cannot go on without that window, say in your report what the user has to do there.";
/// What Claude reads when a mouse step would land on a window of 1Password
/// or of its Touch ID or password prompt (since 0.5.1).
#[cfg(not(windows))]
pub const KEEPER_THERE: &str = "The place this call acts on is on a window of 1Password, or of the Touch ID or password prompt it asks the user with. Only the user works in those: ClaudeDo does not let you click, scroll or move the mouse there. Nothing of this call was done. Go on in the window you work in; when the task cannot go on without that window, say in your report what the user has to do there.";

/// A window on the screens, as far as 1Password goes: nothing of what is in it.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pane {
    /// It is 1Password's, or the Windows Hello prompt's.
    keeper: bool,
    /// It is ClaudeDo's own.
    own: bool,
    /// Clicks go through it to what lies under it: nothing to click on.
    through: bool,
    edges: RECT,
}

/// The most windows that are looked at. A desktop has a few hundred.
#[cfg(windows)]
const MOST_PANES: usize = 4000;

/// The window a mouse step at this place would land on: the top one there
/// that does not let clicks through and is not ClaudeDo's own.
#[cfg(windows)]
fn under(panes: &[Pane], place: (i32, i32)) -> Option<&Pane> {
    panes.iter().find(|pane| !pane.through && !pane.own && place.0 >= pane.edges.left && place.0 < pane.edges.right && place.1 >= pane.edges.top && place.1 < pane.edges.bottom)
}

/// What `EnumWindows` fills, window by window.
#[cfg(windows)]
struct Found {
    panes: Vec<Pane>,
    /// Which processes are 1Password's, as far as asked: one question a process.
    keepers: Vec<(u32, bool)>,
    own: u32,
}

/// One window Windows lists: is it shown, how large is it, and whose is it?
#[cfg(windows)]
unsafe extern "system" fn each(window: HWND, room: LPARAM) -> BOOL {
    let found = &mut *(room.0 as *mut Found);
    if found.panes.len() >= MOST_PANES {
        return BOOL(0);
    }
    if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
        return BOOL(1);
    }
    // on another desktop, or kept out of sight by Windows itself
    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, std::mem::size_of::<u32>() as u32).is_ok() && cloaked != 0 {
        return BOOL(1);
    }
    let mut outer = RECT::default();
    if GetWindowRect(window, &mut outer).is_err() || outer.right <= outer.left || outer.bottom <= outer.top {
        return BOOL(1);
    }
    let marks = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
    let process = process_of(window);
    let keeper = match found.keepers.iter().find(|(id, _)| *id == process) {
        Some((_, keeper)) => *keeper,
        None => {
            let keeper = image_of(process).is_some_and(|path| is_keeper(&file_name(&path.to_string_lossy())));
            found.keepers.push((process, keeper));
            keeper
        }
    };
    // A window of 1Password counts as large as Windows says it is. Any other
    // one counts as large as it is drawn: Windows gives a window an edge
    // that is not drawn, and a step on that edge counts for what lies under it.
    let mut drawn = RECT::default();
    let edges = if !keeper && DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut drawn as *mut RECT as *mut c_void, std::mem::size_of::<RECT>() as u32).is_ok() && drawn.right > drawn.left && drawn.bottom > drawn.top {
        drawn
    } else {
        outer
    };
    found.panes.push(Pane { keeper, own: process == found.own, through: marks & WS_EX_TRANSPARENT.0 != 0, edges });
    BOOL(1)
}

/// The windows that are on the screens, the top one first.
#[cfg(windows)]
fn panes() -> Vec<Pane> {
    unsafe {
        let mut found = Found { panes: Vec::new(), keepers: Vec::new(), own: GetCurrentProcessId() };
        // an early end is an error to Windows: what was found until then counts
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut Found as isize));
        found.panes
    }
}

/// Would a mouse step at one of these places land on a window of 1Password
/// or of its Windows Hello prompt? No place: where the pointer is now. Asked
/// two ways, and either yes counts: which window Windows itself finds at that
/// place, and which one is the top one there among the windows on the screens.
#[cfg(windows)]
pub fn keeper_at(places: &[(i32, i32)]) -> bool {
    let mut places = places.to_vec();
    unsafe {
        if places.is_empty() {
            let mut pointer = POINT::default();
            if GetCursorPos(&mut pointer).is_ok() {
                places.push((pointer.x, pointer.y));
            }
        }
        if places.iter().any(|&(x, y)| {
            let hit = WindowFromPoint(POINT { x, y });
            if hit.0.is_null() {
                return false;
            }
            let top = GetAncestor(hit, GA_ROOT);
            program_of(if top.0.is_null() { hit } else { top }).is_some_and(|program| is_keeper(&program))
        }) {
            return true;
        }
    }
    let panes = panes();
    places.iter().any(|&place| under(&panes, place).is_some_and(|pane| pane.keeper))
}

/// The number Windows knows the window in front by, and nothing else of it:
/// which window a login is for, the moment Claude asks for it. 0: nothing
/// is in front.
#[cfg(windows)]
pub fn front_number() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Which window is in front, for a login that is about to be typed: its
/// program and its title. Windows itself is asked, the window gets no
/// message. None: nothing is in front.
#[cfg(windows)]
pub fn front_window() -> Option<Window> {
    unsafe {
        let front = GetForegroundWindow();
        if front.0.is_null() {
            return None;
        }
        let mut title = [0u16; 512];
        let length = GetWindowTextW(front, &mut title);
        let title = if length > 0 { String::from_utf16_lossy(&title[..length as usize]) } else { String::new() };
        Some(Window { number: front.0 as isize, program: program_of(front), title })
    }
}

// ---------------------------------------------------------------- macOS

/// On macOS no Remote Desktop program keeps the Esc key from ClaudeDo: Esc is
/// always heard.
#[cfg(target_os = "macos")]
pub fn front() -> Front {
    Front::Other
}

/// One window on the screen, as the window server describes it.
#[cfg(target_os = "macos")]
struct Seen {
    number: isize,
    /// The name of the application it belongs to, in small letters. None: not given.
    program: Option<String>,
    /// Its title. Empty without the permission to record the screen.
    title: String,
    /// 0 for an ordinary window; above it for panels, menus, the menu bar.
    layer: i64,
    /// Where it is on the desktop, in points.
    bounds: core_graphics::geometry::CGRect,
}

/// A window of 1Password or of a system prompt above the ordinary windows
/// counts as in front, but not the small icon of 1Password in the menu bar:
/// that is always there. Such an icon is less high than this, in points.
#[cfg(target_os = "macos")]
const MOST_IN_MENU_BAR: f64 = 50.0;

#[cfg(target_os = "macos")]
impl Seen {
    fn keeper(&self) -> bool {
        self.program.as_deref().is_some_and(is_keeper) && (self.layer == 0 || self.bounds.size.height > MOST_IN_MENU_BAR)
    }
}

/// The windows on the screen from the front: down to and with the first
/// ordinary one, or `all` of them. Only their numbers, programs, titles, layers and heights are
/// read; nothing of what is in them.
#[cfg(target_os = "macos")]
fn stack(all: bool) -> Vec<Seen> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::number::CFNumber;
    use core_foundation::string::{CFString, CFStringRef};
    use core_graphics::geometry::CGRect;
    use core_graphics::window::{
        copy_window_info, kCGNullWindowID, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly, kCGWindowName,
        kCGWindowNumber, kCGWindowOwnerName,
    };

    let mut seen = Vec::new();
    let Some(windows) = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID) else {
        return seen;
    };
    let key = |name: CFStringRef| unsafe { CFString::wrap_under_get_rule(name) };
    for item in windows.iter() {
        let info: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*item as CFDictionaryRef) };
        let number = |name| info.find(key(name)).and_then(|value| value.downcast::<CFNumber>());
        let text = |name| info.find(key(name)).and_then(|value| value.downcast::<CFString>()).map(|text| text.to_string());
        let (layer, alpha) = unsafe { (number(kCGWindowLayer).and_then(|n| n.to_i64()).unwrap_or(0), number(kCGWindowAlpha).and_then(|n| n.to_f64()).unwrap_or(1.0)) };
        let bounds = unsafe { info.find(key(kCGWindowBounds)) }
            .and_then(|value| value.downcast::<CFDictionary>())
            .and_then(|bounds| CGRect::from_dict_representation(&bounds));
        let Some(bounds) = bounds else { continue };
        // a window nobody can see is not in front
        if alpha <= 0.0 || bounds.size.width < 2.0 || bounds.size.height < 2.0 {
            continue;
        }
        let (program, title, window) = unsafe { (text(kCGWindowOwnerName), text(kCGWindowName), number(kCGWindowNumber).and_then(|n| n.to_i64()).unwrap_or(0)) };
        let program = program.map(|name| name.to_lowercase()).filter(|name| !name.is_empty());
        seen.push(Seen { number: window as isize, program, title: title.unwrap_or_default(), layer, bounds });
        if layer == 0 && !all {
            break;
        }
    }
    seen
}

/// The first ordinary window: its number, and where it is on the desktop in
/// points. It is the one watch.rs looks at. None: there is none.
#[cfg(target_os = "macos")]
pub fn front_bounds() -> Option<(isize, core_graphics::geometry::CGRect)> {
    stack(false).into_iter().find(|seen| seen.layer == 0).map(|seen| (seen.number, seen.bounds))
}

/// Is 1Password or a Touch ID or password prompt in front? A window of one
/// of them above the ordinary windows counts as well.
#[cfg(target_os = "macos")]
pub fn keeper_in_front() -> bool {
    stack(false).iter().any(Seen::keeper)
}

/// Which window is in front, for a login that is about to be typed: the
/// first ordinary window, or a window of 1Password or of a system prompt
/// that lies above it. None: nothing is in front.
#[cfg(target_os = "macos")]
pub fn front_window() -> Option<Window> {
    stack(false).into_iter().find(|seen| seen.layer == 0 || seen.keeper()).map(|seen| Window { number: seen.number, program: seen.program, title: seen.title })
}

/// The number of the window in front, and nothing else of it: which window a
/// login is for, the moment Claude asks for it. 0: nothing is in front.
#[cfg(target_os = "macos")]
pub fn front_number() -> isize {
    front_window().map_or(0, |window| window.number)
}

/// The longest side a picture of the screen gets, in pixels: as
/// engine/mac-mcp.mjs has it (LONGEST). A test holds the two together.
#[cfg(target_os = "macos")]
const LONGEST: f64 = 1456.0;

/// How many pixels of Claude's pictures a point of the desktop is: the same
/// sum as in engine/mac-mcp.mjs, over the same screens.
#[cfg(target_os = "macos")]
pub fn scale() -> f64 {
    use core_graphics::display::CGDisplay;
    let widest = CGDisplay::active_displays().unwrap_or_default().into_iter().map(|id| CGDisplay::new(id).bounds()).map(|edges| edges.size.width.max(edges.size.height)).fold(1.0, f64::max);
    (LONGEST / widest).min(1.0)
}

/// Is the window a mouse step at this place, in points, would land on one of
/// 1Password's or of a system prompt? Looked at from the front: the first
/// ordinary window there, or a window of theirs above it. Panels and marks
/// of other programs that float above everything are not counted, for macOS
/// does not say whether a click goes through them.
#[cfg(target_os = "macos")]
fn keeper_under(windows: &[Seen], place: (f64, f64)) -> bool {
    windows
        .iter()
        .filter(|seen| seen.layer == 0 || seen.keeper())
        .find(|seen| {
            let (from, size) = (&seen.bounds.origin, &seen.bounds.size);
            place.0 >= from.x && place.0 < from.x + size.width && place.1 >= from.y && place.1 < from.y + size.height
        })
        .is_some_and(Seen::keeper)
}

/// Would a mouse step at one of these places, in the pixels of Claude's
/// pictures, land on a window of 1Password or of a Touch ID or password
/// prompt? No place: where the pointer is now.
#[cfg(target_os = "macos")]
pub fn keeper_at(places: &[(i32, i32)]) -> bool {
    use core_graphics::event::CGEvent;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    let scale = scale();
    let mut points: Vec<(f64, f64)> = places.iter().map(|&(x, y)| (f64::from(x) / scale, f64::from(y) / scale)).collect();
    if points.is_empty() {
        let pointer = CGEventSource::new(CGEventSourceStateID::HIDSystemState).and_then(CGEvent::new).map(|event| event.location());
        points.extend(pointer.map(|at| (at.x, at.y)));
    }
    let windows = stack(true);
    points.into_iter().any(|place| keeper_under(&windows, place))
}

/// Where the program of this process is: the file it was started from. macOS
/// is asked for that and for nothing else about the process. None: macOS
/// does not say, or the process is gone.
#[cfg(target_os = "macos")]
pub fn image_of(process_id: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let length = unsafe { libc::proc_pidpath(i32::try_from(process_id).ok()?, path.as_mut_ptr().cast(), path.len() as u32) };
    if length <= 0 {
        return None;
    }
    path.truncate(length as usize);
    Some(PathBuf::from(std::ffi::OsString::from_vec(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_known_by_its_file_name() {
        assert_eq!(file_name("C:\\Windows\\System32\\mstsc.exe"), "mstsc.exe");
        assert_eq!(file_name("C:/Program Files/PuTTY/PuTTY.EXE"), "putty.exe");
        assert_eq!(file_name("notepad.exe"), "notepad.exe");
    }

    #[test]
    fn one_password_and_its_prompt_are_known_by_their_programs() {
        assert!(is_keeper(&file_name("C:\\Program Files\\WindowsApps\\Agilebits.1Password_8.12.48.25_x64__amwd9z03whsfe\\1Password.exe")));
        assert!(is_keeper(&file_name("C:\\Windows\\System32\\CredentialUIBroker.exe")));
        assert!(!is_keeper("1password-browsersupport.exe") && !is_keeper("chrome.exe") && !is_keeper("op.exe"));
    }

    #[cfg(windows)]
    const SCREEN: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1200 };

    #[cfg(windows)]
    fn pane(keeper: bool, edges: (i32, i32, i32, i32)) -> Pane {
        Pane { keeper, own: false, through: false, edges: RECT { left: edges.0, top: edges.1, right: edges.2, bottom: edges.3 } }
    }

    #[cfg(windows)]
    #[test]
    fn a_mouse_step_lands_on_the_top_window_at_that_place() {
        let keeper = pane(true, (200, 100, 1200, 900));
        let editor = pane(false, (0, 0, 1920, 1200));
        let veil = Pane { own: true, through: true, ..pane(false, (0, 0, 1920, 1200)) };
        let hit = |panes: &[Pane], place| under(panes, place).is_some_and(|pane| pane.keeper);
        // on 1Password, also under ClaudeDo's own marks on the screen
        assert!(hit(&[keeper, editor], (300, 200)));
        assert!(hit(&[veil, keeper, editor], (300, 200)));
        // next to it, on its far edge, and where another window lies over it
        assert!(!hit(&[keeper, editor], (100, 50)));
        assert!(!hit(&[keeper, editor], (1200, 900)));
        assert!(!hit(&[editor, keeper], (300, 200)));
        // nothing there at all
        assert!(!hit(&[keeper], (1500, 1000)));
    }

    #[cfg(windows)]
    #[test]
    fn a_full_screen_window_covers_its_screen() {
        assert!(covers(&RECT { left: 0, top: 0, right: 1920, bottom: 1200 }, &SCREEN));
        assert!(covers(&RECT { left: -8, top: -8, right: 1928, bottom: 1208 }, &SCREEN));
    }

    #[cfg(windows)]
    #[test]
    fn a_window_that_leaves_the_taskbar_free_does_not() {
        // maximised: wider than the screen by its frame, but the taskbar stays in view
        assert!(!covers(&RECT { left: -8, top: -8, right: 1928, bottom: 1160 }, &SCREEN));
        assert!(!covers(&RECT { left: 100, top: 100, right: 1500, bottom: 900 }, &SCREEN));
    }

    #[cfg(windows)]
    #[test]
    fn a_second_screen_is_judged_by_its_own_edges() {
        let second = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(covers(&RECT { left: 1920, top: 0, right: 3840, bottom: 1080 }, &second));
        assert!(!covers(&RECT { left: 0, top: 0, right: 1920, bottom: 1200 }, &second));
    }

    #[cfg(windows)]
    #[test]
    fn a_session_of_unknown_size_counts_as_full_screen() {
        let window = RECT { left: 100, top: 100, right: 1500, bottom: 900 };
        assert!(!fills(Some(&window), Some(&SCREEN)));
        assert!(fills(Some(&SCREEN), Some(&SCREEN)));
        // Windows did not say: where Esc may be unheard, it is taken as unheard
        assert!(fills(None, Some(&SCREEN)));
        assert!(fills(Some(&window), None));
        assert!(fills(None, None));
    }

    #[test]
    fn claude_is_told_what_happened_and_what_not_to_do() {
        // the session was taken out of full screen: look again, and leave it in its window
        assert!(FREED.contains("nothing of this call was done") && FREED.contains("Look at the screen again"));
        assert!(FREED.contains("Do not maximise the window"));
        // a window is smaller than the far screen: scale it to fit, no scroll bars
        assert!(FREED.contains("turn on smart sizing first") && !FREED.contains("drag the window's own scroll bars"));
        // and ClaudeDo can only put back a session that is in front when the task ends
        assert!(FREED.contains("bring this window to the front again before you write your report"));
        // it could not be: no way around, the user has to do it
        assert!(DEAF.contains("Do not try to get around this") && DEAF.contains("Tell the user"));
    }

    #[test]
    fn with_1password_in_front_claude_still_looks_and_is_told_how_to_go_on() {
        // no key goes to it, and Claude is not sent away empty-handed
        assert!(KEEPER_IN_FRONT.contains("ClaudeDo presses no key there") && KEEPER_IN_FRONT.contains("Nothing of this call was done"));
        assert!(KEEPER_IN_FRONT.contains("You can still look at the screen") && KEEPER_IN_FRONT.contains("App in mode switch"));
        // a look is never refused for it: neither sentence says so
        assert!(!KEEPER_IN_FRONT.contains("does not let you look") && !KEEPER_THERE.contains("look at the screen while"));
        // the mouse stays off such a window, and the task goes on elsewhere
        assert!(KEEPER_THERE.contains("does not let you click, scroll or move the mouse there") && KEEPER_THERE.contains("Go on in the window you work in"));
    }

    #[test]
    fn on_a_mac_one_password_and_the_prompts_are_known_by_their_applications() {
        assert!(is_keeper("1password") && is_keeper("1password 7"));
        assert!(is_keeper("coreautha") && is_keeper("securityagent"));
        assert!(!is_keeper("1password browser helper") && !is_keeper("google chrome") && !is_keeper("op"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mouse_step_lands_on_the_top_window_on_a_mac_too() {
        use core_graphics::geometry::{CGPoint, CGRect, CGSize};
        let window = |program: &str, layer: i64, x: f64, y: f64, width: f64, height: f64| Seen {
            number: 1,
            program: Some(program.into()),
            title: String::new(),
            layer,
            bounds: CGRect::new(&CGPoint::new(x, y), &CGSize::new(width, height)),
        };
        let keeper = || window("1password", 0, 200.0, 100.0, 1000.0, 800.0);
        let editor = || window("textedit", 0, 0.0, 0.0, 1920.0, 1200.0);
        assert!(keeper_under(&[keeper(), editor()], (300.0, 200.0)));
        // next to it, and where another window lies over it
        assert!(!keeper_under(&[keeper(), editor()], (100.0, 50.0)));
        assert!(!keeper_under(&[editor(), keeper()], (300.0, 200.0)));
        // under ClaudeDo's own marks, which float above everything
        assert!(keeper_under(&[window("claudedo", 25, 0.0, 0.0, 1920.0, 1200.0), keeper(), editor()], (300.0, 200.0)));
        // its little icon in the menu bar is no window of its own, its panel is
        assert!(!keeper_under(&[window("1password", 25, 1500.0, 0.0, 30.0, 24.0), editor()], (1510.0, 10.0)));
        assert!(keeper_under(&[window("1password", 25, 1400.0, 24.0, 400.0, 500.0), editor()], (1510.0, 100.0)));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn claudes_pictures_have_the_scale_of_the_engine() {
        let engine = include_str!("../../engine/mac-mcp.mjs");
        assert!(engine.contains(&format!("const LONGEST = {LONGEST:.0};")));
        assert!(engine.contains("SCALE = Math.min(1, LONGEST / widest);"));
        assert!(scale() > 0.0 && scale() <= 1.0);
    }

    #[test]
    fn the_program_of_a_process_is_found() {
        let own = image_of(std::process::id()).unwrap();
        assert_eq!(own.file_name(), std::env::current_exe().unwrap().file_name());
        assert_eq!(image_of(0), None);
    }
}
