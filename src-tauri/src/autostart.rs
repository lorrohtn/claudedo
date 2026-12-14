//! Start with Windows: one line in the user's own start-up list.
//!
//! This is the only place where ClaudeDo writes to the registry, and it does
//! so only when the user flips the switch in the settings:
//!
//!   HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run
//!     ClaudeDo = "<where this program is>" --hidden
//!
//! Windows then starts ClaudeDo at sign-in without its window; it waits in
//! the tray for the shortcut. Switching off takes the line away again, and so
//! does the uninstaller.
//!
//! At every start ClaudeDo reads that line once, to say in the log how the
//! switch stands. Where it was on and is off without ClaudeDo's doing, the
//! window says so (`dropped`). ClaudeDo never puts the line back by itself:
//! a program that restores its own start-up line after someone took it away
//! is not what this is.

use std::ffi::c_void;

use serde::Serialize;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// The name of the line. The uninstaller removes the line with this name.
const NAME: PCWSTR = w!("ClaudeDo");

/// How the start-up list stands, for the switch in the settings.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Autostart {
    /// Windows starts this ClaudeDo at sign-in.
    on: bool,
    /// The line Windows has under ClaudeDo's name when that starts something
    /// other than this program: a ClaudeDo in another folder, for one.
    elsewhere: Option<String>,
}

impl Autostart {
    /// Windows starts this ClaudeDo at sign-in.
    pub(crate) fn is_on(&self) -> bool {
        self.on
    }
}

/// The switch was on the last time ClaudeDo looked and is off now, and
/// ClaudeDo did not flip it: whoever flips it in the settings is written down
/// at once (main.rs). An uninstaller that ran before an update does this.
pub(crate) fn dropped(before: Option<bool>, now: bool) -> bool {
    before == Some(true) && !now
}

/// The line for a program in this place: the program, and the word that
/// makes it start without its window.
fn line_for(program: &str) -> String {
    format!("\"{program}\" --hidden")
}

/// What a line that was found means for this program. Windows does not tell
/// capitals from small letters in a path, so neither does this.
fn weigh(found: Option<String>, mine: &str) -> Autostart {
    match found {
        Some(line) if line.trim().eq_ignore_ascii_case(mine) => Autostart { on: true, elsewhere: None },
        Some(line) if !line.trim().is_empty() => Autostart { on: false, elsewhere: Some(line) },
        _ => Autostart { on: false, elsewhere: None },
    }
}

fn mine() -> Result<String, String> {
    let program = std::env::current_exe().map_err(|e| format!("ClaudeDo could not find out where it is itself: {e}"))?;
    Ok(line_for(&program.display().to_string()))
}

/// The line under ClaudeDo's name. None: there is none.
fn read() -> Result<Option<String>, String> {
    let kinds = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let unread = |code: u32| format!("Windows' start-up list could not be read (error {code}).");
    unsafe {
        let mut bytes = 0u32;
        let found = RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, kinds, None, None, Some(&mut bytes));
        if found == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if found != ERROR_SUCCESS {
            return Err(unread(found.0));
        }
        // a little more room than Windows asked for, so the text always has its end
        let mut text = vec![0u16; bytes as usize / 2 + 2];
        let mut room = (text.len() * 2) as u32;
        let found = RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, kinds, None, Some(text.as_mut_ptr() as *mut c_void), Some(&mut room));
        if found == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if found != ERROR_SUCCESS {
            return Err(unread(found.0));
        }
        let end = text.iter().position(|&unit| unit == 0).unwrap_or(text.len());
        Ok(Some(String::from_utf16_lossy(&text[..end])))
    }
}

/// How the start-up list stands now.
pub(crate) fn state() -> Result<Autostart, String> {
    Ok(weigh(read()?, &mine()?))
}

/// Flip the switch. On: the line for this program, over whatever is there
/// under ClaudeDo's name. Off: that line goes, whatever it starts.
pub(crate) fn set(on: bool) -> Result<Autostart, String> {
    if on {
        let line = mine()?;
        let wide: Vec<u16> = line.encode_utf16().chain(std::iter::once(0)).collect();
        let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(wide.as_ptr() as *const c_void), (wide.len() * 2) as u32) };
        if done != ERROR_SUCCESS {
            return Err(format!("Windows did not take ClaudeDo into its start-up list (error {}).", done.0));
        }
    } else {
        let done = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) };
        if done != ERROR_SUCCESS && done != ERROR_FILE_NOT_FOUND {
            return Err(format!("Windows did not take ClaudeDo out of its start-up list (error {}).", done.0));
        }
    }
    // what is there now is read back, instead of believing the write
    let now = state()?;
    if now.on != on || (!on && now.elsewhere.is_some()) {
        return Err("Windows' start-up list did not keep the change.".into());
    }
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only the reading of a line is tested here. The registry itself is never
    // touched by a test.

    #[test]
    fn the_line_starts_the_program_without_its_window() {
        assert_eq!(line_for(r"C:\Users\me\AppData\Local\ClaudeDo\claudedo.exe"), r#""C:\Users\me\AppData\Local\ClaudeDo\claudedo.exe" --hidden"#);
    }

    #[test]
    fn a_switch_that_went_off_by_itself_is_noticed() {
        // it was on and is off, and nobody flipped it in ClaudeDo
        assert!(dropped(Some(true), false));
        // still on, still off, switched on outside ClaudeDo, or never looked at before: nothing to say
        assert!(!dropped(Some(true), true));
        assert!(!dropped(Some(false), false));
        assert!(!dropped(Some(false), true));
        assert!(!dropped(None, false));
        assert!(!dropped(None, true));
    }

    #[test]
    fn only_the_line_for_this_program_counts_as_on() {
        let mine = line_for(r"C:\Apps\ClaudeDo\claudedo.exe");
        assert_eq!(weigh(None, &mine), Autostart { on: false, elsewhere: None });
        assert_eq!(weigh(Some(mine.clone()), &mine), Autostart { on: true, elsewhere: None });
        assert_eq!(weigh(Some(line_for(r"c:\apps\claudedo\CLAUDEDO.EXE")), &mine), Autostart { on: true, elsewhere: None });

        let other = line_for(r"D:\old\claudedo.exe");
        assert_eq!(weigh(Some(other.clone()), &mine), Autostart { on: false, elsewhere: Some(other) });
        // the same program without the word that hides the window is not this line
        let bare = r#""C:\Apps\ClaudeDo\claudedo.exe""#.to_string();
        assert_eq!(weigh(Some(bare.clone()), &mine), Autostart { on: false, elsewhere: Some(bare) });
        assert_eq!(weigh(Some("  ".into()), &mine), Autostart { on: false, elsewhere: None });
    }
}
