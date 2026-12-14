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
//! Since 0.4.6 the name of the program in front is also read before each
//! thing Claude does on the screen, and before a login of 1Password is
//! typed (`keeper_in_front`): where 1Password itself or the Windows Hello
//! prompt it asks with is in front, Claude does not look and does not act,
//! and nothing is typed. Windows is asked for the name of the program and
//! for nothing else about it.

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId};

/// The window class of the Remote Desktop program of Windows (mstsc).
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
pub enum Front {
    /// Not a Remote Desktop session, or nothing at all: Esc is heard.
    Other,
    /// A Remote Desktop session in a window: Esc is heard.
    Windowed(isize),
    /// A Remote Desktop session that fills its screen: Esc is not heard.
    Full(isize),
}

/// Does a window with these edges cover a whole screen with those edges?
fn covers(window: &RECT, screen: &RECT) -> bool {
    window.left <= screen.left && window.top <= screen.top && window.right >= screen.right && window.bottom >= screen.bottom
}

/// Does a Remote Desktop window fill its screen? When Windows does not say
/// how large the window or the screen is, the careful answer is yes.
fn fills(window: Option<&RECT>, screen: Option<&RECT>) -> bool {
    match (window, screen) {
        (Some(window), Some(screen)) => covers(window, screen),
        _ => true,
    }
}

/// Which window is in front: a Remote Desktop session, and does it fill its screen?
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
fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// Which program does this window belong to? Its file name, in small
/// letters. This asks Windows for the name of the program and for nothing
/// else about it. None: Windows does not say.
fn program_of(window: HWND) -> Option<String> {
    unsafe {
        let mut process_id = 0u32;
        GetWindowThreadProcessId(window, Some(&mut process_id));
        if process_id == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).is_ok();
        let _ = CloseHandle(process);
        if !named || length == 0 {
            return None;
        }
        Some(file_name(&String::from_utf16_lossy(&path[..length as usize])))
    }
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

/// The programs Claude never looks at or acts on while one of their windows
/// is in front: 1Password, and the Windows prompt that asks the user to
/// approve with Windows Hello.
const KEEPERS: [&str; 2] = ["1password.exe", "credentialuibroker.exe"];

/// What Claude reads when 1Password or its Windows Hello prompt is in front.
pub const KEEPER_IN_FRONT: &str = "1Password, or the Windows Hello prompt it asks the user with, is in front. ClaudeDo does not let you look at it or use the mouse or the keyboard on it: only the user approves, closes or works in it. Nothing of this call was done. Wait a few seconds with wait and try again; when it stays in front, stop there and say in your report that 1Password is waiting for the user.";

/// Is this (a file name in small letters) 1Password or the Windows Hello prompt?
pub fn is_keeper(program: &str) -> bool {
    KEEPERS.contains(&program)
}

/// Is 1Password or the Windows Hello prompt in front? Asks Windows for the
/// name of the program of the window in front, nothing else.
pub fn keeper_in_front() -> bool {
    unsafe {
        let front = GetForegroundWindow();
        !front.0.is_null() && program_of(front).is_some_and(|program| is_keeper(&program))
    }
}

/// Which window is in front, for a login that is about to be typed: its
/// program and its title. Windows itself is asked, the window gets no
/// message. None: nothing is in front.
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

    const SCREEN: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1200 };

    #[test]
    fn a_full_screen_window_covers_its_screen() {
        assert!(covers(&RECT { left: 0, top: 0, right: 1920, bottom: 1200 }, &SCREEN));
        assert!(covers(&RECT { left: -8, top: -8, right: 1928, bottom: 1208 }, &SCREEN));
    }

    #[test]
    fn a_window_that_leaves_the_taskbar_free_does_not() {
        // maximised: wider than the screen by its frame, but the taskbar stays in view
        assert!(!covers(&RECT { left: -8, top: -8, right: 1928, bottom: 1160 }, &SCREEN));
        assert!(!covers(&RECT { left: 100, top: 100, right: 1500, bottom: 900 }, &SCREEN));
    }

    #[test]
    fn a_second_screen_is_judged_by_its_own_edges() {
        let second = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(covers(&RECT { left: 1920, top: 0, right: 3840, bottom: 1080 }, &second));
        assert!(!covers(&RECT { left: 0, top: 0, right: 1920, bottom: 1200 }, &second));
    }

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
}
