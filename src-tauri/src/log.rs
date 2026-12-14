//! A plain text log next to the chats, for finding out afterwards what went
//! wrong. It holds what the program did (started, shortcut taken, stopped),
//! never what was said in a chat.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// A log that has grown past this many bytes is set aside.
const LARGE: u64 = 512 * 1024;

static FILE: OnceLock<PathBuf> = OnceLock::new();
/// One line at a time. More than one thread writes here: the run, the stop,
/// and whoever reads what Claude's side says. It also holds how large the
/// log is, so a ClaudeDo that waits in the tray for weeks sets it aside as
/// well, and not only at its start.
static TURN: Mutex<u64> = Mutex::new(0);

/// Set the log aside when it has grown large: it becomes claudedo.old.log,
/// in place of the one before. Gives back how large the log is after that.
fn aside_when_large(path: &Path, size: u64) -> u64 {
    if size > LARGE && fs::rename(path, path.with_file_name("claudedo.old.log")).is_ok() {
        0
    } else {
        size
    }
}

/// Start logging in this folder. A log that has grown large is set aside first.
pub fn open(dir: &Path) {
    let path = dir.join("claudedo.log");
    let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    *TURN.lock().unwrap_or_else(|broken| broken.into_inner()) = aside_when_large(&path, size);
    let _ = FILE.set(path);
}

/// One line of the log as it goes to the file: the moment, the text, and the
/// end of the line. A line break inside the text would make two lines of it
/// and the second would have no moment, so it becomes a space.
fn whole(t: &SYSTEMTIME, text: &str) -> String {
    let text = text.replace(['\r', '\n'], " ");
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} {text}\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// The whole line goes to the file in one piece. Written in parts, as it was
/// up to 0.3.6, two lines of the same moment could end up through each other.
pub fn line(text: &str) {
    let Some(path) = FILE.get() else { return };
    let line = whole(&unsafe { GetLocalTime() }, text);
    // a thread that died while it wrote does not close the log for the others
    let mut size = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        if file.write_all(line.as_bytes()).is_ok() {
            *size += line.len() as u64;
        }
    }
    *size = aside_when_large(path, *size);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_one_piece_with_its_moment_in_front() {
        let t = SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 9, wHour: 10, wMinute: 28, wSecond: 5, ..Default::default() };
        assert_eq!(whole(&t, "run: over after 3 steps"), "2026-12-09 10:28:05 run: over after 3 steps\n");
        // whatever the text holds, it stays one line
        assert_eq!(whole(&t, "engine: one\r\ntwo"), "2026-12-09 10:28:05 engine: one  two\n");
    }

    #[test]
    fn a_large_log_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("claudedo-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("claudedo.log");
        let old = dir.join("claudedo.old.log");
        fs::write(&log, "a line\n").unwrap();
        // not large yet: it stays where it is
        assert_eq!(aside_when_large(&log, 7), 7);
        assert!(log.exists() && !old.exists());
        // large: it goes aside, over the one before, and the next line starts a new log
        fs::write(&old, "older").unwrap();
        assert_eq!(aside_when_large(&log, LARGE + 1), 0);
        assert!(!log.exists());
        assert_eq!(fs::read_to_string(&old).unwrap(), "a line\n");
        // a log that is not there is nothing to set aside
        assert_eq!(aside_when_large(&log, LARGE + 1), LARGE + 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
