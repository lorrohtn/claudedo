//! A plain text log next to the chats, for finding out afterwards what went
//! wrong. It holds what the program did (started, shortcut taken, stopped),
//! never what was said in a chat.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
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

/// A moment on the clock of this computer, in its own time zone.
#[derive(Clone, Copy, Debug, Default)]
struct Moment {
    year: u32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

#[cfg(windows)]
fn now() -> Moment {
    let t = unsafe { GetLocalTime() };
    Moment { year: t.wYear.into(), month: t.wMonth.into(), day: t.wDay.into(), hour: t.wHour.into(), minute: t.wMinute.into(), second: t.wSecond.into() }
}

#[cfg(target_os = "macos")]
fn now() -> Moment {
    // the local time as the C library has it, time zone and summer time included
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    let seconds = unsafe { libc::time(std::ptr::null_mut()) };
    if unsafe { libc::localtime_r(&seconds, &mut t) }.is_null() {
        return Moment::default();
    }
    let part = |value: libc::c_int| u32::try_from(value).unwrap_or(0);
    Moment { year: part(t.tm_year + 1900), month: part(t.tm_mon + 1), day: part(t.tm_mday), hour: part(t.tm_hour), minute: part(t.tm_min), second: part(t.tm_sec) }
}

/// One line of the log as it goes to the file: the moment, the text, and the
/// end of the line. A line break inside the text would make two lines of it
/// and the second would have no moment, so it becomes a space.
fn whole(t: &Moment, text: &str) -> String {
    let text = text.replace(['\r', '\n'], " ");
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} {text}\n", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// The whole line goes to the file in one piece. Written in parts, as it was
/// up to 0.3.6, two lines of the same moment could end up through each other.
pub fn line(text: &str) {
    let Some(path) = FILE.get() else { return };
    let line = whole(&now(), text);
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
        let t = Moment { year: 2026, month: 12, day: 9, hour: 10, minute: 28, second: 5 };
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
