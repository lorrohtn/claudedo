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
//! On macOS the start-up list is a LaunchAgent of the user's own:
//!
//!   ~/Library/LaunchAgents/com.claudedo.app.plist
//!     ProgramArguments = ["<where this program is>", "--hidden"], RunAtLoad
//!
//! launchd then starts ClaudeDo at login without its window, in the same way.
//! The program and its arguments are read back from that file as one line,
//! written as on Windows, so both are weighed the same.
//!
//! At every start ClaudeDo reads that line once, to say in the log how the
//! switch stands. Where it was on and is off without ClaudeDo's doing, the
//! window says so (`dropped`). ClaudeDo never puts the line back by itself:
//! a program that restores its own start-up line after someone took it away
//! is not what this is.

#[cfg(windows)]
use std::ffi::c_void;

use serde::Serialize;
#[cfg(windows)]
use windows::core::{w, PCWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};

#[cfg(windows)]
const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// The name of the line. The uninstaller removes the line with this name.
#[cfg(windows)]
const NAME: PCWSTR = w!("ClaudeDo");

/// The label of the LaunchAgent, and the name of its file.
#[cfg(target_os = "macos")]
const LABEL: &str = "com.claudedo.app";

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
#[cfg(windows)]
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
#[cfg(windows)]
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

// ---------------------------------------------------------------- macOS

/// Where the LaunchAgent is written: the user's own LaunchAgents folder.
#[cfg(target_os = "macos")]
fn agent_file() -> Result<std::path::PathBuf, String> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).ok_or("ClaudeDo could not find your home folder.")?;
    Ok(std::path::PathBuf::from(home).join("Library").join("LaunchAgents").join(format!("{LABEL}.plist")))
}

/// A text as it may stand between the tags of a property list.
#[cfg(any(target_os = "macos", test))]
fn xml_escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(any(target_os = "macos", test))]
fn xml_unescaped(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The LaunchAgent that starts this program at login, without its window.
#[cfg(any(target_os = "macos", test))]
fn plist_for(label: &str, program: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
\t<key>Label</key>\n\
\t<string>{}</string>\n\
\t<key>ProgramArguments</key>\n\
\t<array>\n\
\t\t<string>{}</string>\n\
\t\t<string>--hidden</string>\n\
\t</array>\n\
\t<key>RunAtLoad</key>\n\
\t<true/>\n\
\t<key>ProcessType</key>\n\
\t<string>Interactive</string>\n\
\t<key>LimitLoadToSessionType</key>\n\
\t<string>Aqua</string>\n\
</dict>\n\
</plist>\n",
        xml_escaped(label),
        xml_escaped(program)
    )
}

/// What a LaunchAgent starts, written as one line the way `line_for` writes
/// it: the program in quotes and its arguments behind it. None: the file
/// has no ProgramArguments that this can read (a binary property list, say).
#[cfg(any(target_os = "macos", test))]
fn line_of_plist(xml: &str) -> Option<String> {
    let after = &xml[xml.find("<key>ProgramArguments</key>")? + "<key>ProgramArguments</key>".len()..];
    let array = after.trim_start().strip_prefix("<array>")?;
    let array = &array[..array.find("</array>")?];
    let mut args = Vec::new();
    let mut rest = array;
    while let Some(start) = rest.find("<string>") {
        let body = &rest[start + "<string>".len()..];
        let end = body.find("</string>")?;
        args.push(xml_unescaped(&body[..end]));
        rest = &body[end + "</string>".len()..];
    }
    let (program, words) = args.split_first()?;
    let mut line = format!("\"{program}\"");
    for word in words {
        line.push(' ');
        line.push_str(word);
    }
    Some(line)
}

/// The line of ClaudeDo's LaunchAgent. None: there is none.
#[cfg(target_os = "macos")]
fn read() -> Result<Option<String>, String> {
    read_agent(&agent_file()?)
}

#[cfg(target_os = "macos")]
fn read_agent(file: &std::path::Path) -> Result<Option<String>, String> {
    match std::fs::read(file) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            // a file another tool wrote over in binary (`defaults write` does
            // that) is read as XML through plutil, the way launchd still reads it
            let line = line_of_plist(&text).or_else(|| {
                let out = std::process::Command::new("/usr/bin/plutil").args(["-convert", "xml1", "-o", "-", "--"]).arg(file).output().ok()?;
                out.status.success().then(|| line_of_plist(&String::from_utf8_lossy(&out.stdout))).flatten()
            });
            // a file that is there but cannot be read as a list of arguments
            // is something else under ClaudeDo's name
            Ok(Some(line.unwrap_or_else(|| file.display().to_string())))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("The login items of this Mac could not be read: {e}")),
    }
}

/// This program runs from a place that does not stay: a disk image that is
/// mounted (read-only, gone once ejected), or the read-only copy macOS makes
/// of an app opened where it was downloaded (App Translocation, a new random
/// folder at every start). A LaunchAgent for such a place starts nothing.
#[cfg(target_os = "macos")]
fn passing_place(program: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    if program.to_string_lossy().contains("/AppTranslocation/") {
        return true;
    }
    let Ok(path) = std::ffi::CString::new(program.as_os_str().as_bytes()) else { return false };
    let mut found: libc::statfs = unsafe { std::mem::zeroed() };
    let asked = unsafe { libc::statfs(path.as_ptr(), &mut found) };
    asked == 0 && found.f_flags & libc::MNT_RDONLY as u32 != 0
}

/// Flip the switch. On: the LaunchAgent for this program, over whatever is
/// there under ClaudeDo's name. Off: that file goes, whatever it starts.
#[cfg(target_os = "macos")]
pub(crate) fn set(on: bool) -> Result<Autostart, String> {
    let file = agent_file()?;
    if on {
        let program = std::env::current_exe().map_err(|e| format!("ClaudeDo could not find out where it is itself: {e}"))?;
        if passing_place(&program) {
            return Err("ClaudeDo runs from a disk image or from where it was downloaded, and macOS takes that place away again, so it could not open at login. Move ClaudeDo to the Applications folder, open it from there and switch this on again.".into());
        }
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("macOS did not take ClaudeDo into its login items: {e}"))?;
        }
        std::fs::write(&file, plist_for(LABEL, &program.display().to_string())).map_err(|e| format!("macOS did not take ClaudeDo into its login items: {e}"))?;
    } else {
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("macOS did not take ClaudeDo out of its login items: {e}")),
        }
    }
    // what is there now is read back, instead of believing the write
    let now = state()?;
    if now.on != on || (!on && now.elsewhere.is_some()) {
        return Err("The login items of this Mac did not keep the change.".into());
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

    #[test]
    fn a_launch_agent_reads_back_as_the_line_it_was_written_for() {
        let program = "/Applications/Claude & Do.app/Contents/MacOS/claudedo";
        let plist = plist_for("com.claudedo.app", program);
        assert!(plist.contains("<string>/Applications/Claude &amp; Do.app/Contents/MacOS/claudedo</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>\n\t<true/>"));
        let line = line_of_plist(&plist).unwrap();
        assert_eq!(line, line_for(program));
        assert_eq!(weigh(Some(line), &line_for(program)), Autostart { on: true, elsewhere: None });
        // one for a program in another place is not this one
        let other = line_of_plist(&plist_for("com.claudedo.app", "/Users/me/old/claudedo")).unwrap();
        assert_eq!(weigh(Some(other.clone()), &line_for(program)), Autostart { on: false, elsewhere: Some(other) });
        // a file without arguments that can be read gives no line
        assert_eq!(line_of_plist("bplist00garbage"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_launch_agent_another_tool_wrote_in_binary_still_reads_back() {
        let dir = std::env::temp_dir().join(format!("claudedo-agent-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("com.claudedo.app.plist");
        let program = "/Applications/Claude & <Do> \"x\" 'y'.app/Contents/MacOS/claudedo";
        std::fs::write(&file, plist_for("com.claudedo.app", program)).unwrap();
        assert_eq!(read_agent(&file).unwrap(), Some(line_for(program)));
        // `defaults write` and `plutil -convert binary1` leave a binary property list
        let done = std::process::Command::new("/usr/bin/plutil").args(["-convert", "binary1"]).arg(&file).status().unwrap();
        assert!(done.success() && std::fs::read(&file).unwrap().starts_with(b"bplist00"));
        assert_eq!(read_agent(&file).unwrap(), Some(line_for(program)));
        // a file that is not a property list at all is something else under ClaudeDo's name
        std::fs::write(&file, "bplist00garbage").unwrap();
        assert_eq!(read_agent(&file).unwrap(), Some(file.display().to_string()));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(read_agent(&file).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_place_macos_takes_away_again_is_noticed() {
        // the system volume is read-only, as a mounted disk image is
        assert!(passing_place(std::path::Path::new("/bin/ls")));
        assert!(passing_place(std::path::Path::new("/private/var/folders/xy/abc/T/AppTranslocation/1234-5678/d/ClaudeDo.app/Contents/MacOS/claudedo")));
        // where the tests themselves run stays
        assert!(!passing_place(&std::env::current_exe().unwrap()));
    }
}
