//! 1Password: logins ClaudeDo types without ever keeping them.
//!
//! Since 0.4.6 the user can link the 1Password account on this PC to the
//! vault (vault.rs keeps that link, sealed like a login). From then on every
//! login of that account can be typed for Claude by its name, under the same
//! rules as a login of ClaudeDo's own vault. Only the names are told to
//! Claude. A user name or a password stays in 1Password until the moment it
//! is typed: then this program asks 1Password for that one field, hands it
//! to the process that presses the keys (keys.rs) and wipes it.
//!
//! ClaudeDo talks to 1Password only through 1Password's own command line
//! tool, op.exe, with the link 1Password itself offers for it ("Integrate
//! with 1Password CLI" in 1Password's settings). 1Password then asks the
//! user with Windows Hello before it answers a program, per account, and the
//! answer holds for that program until it has not asked for 10 minutes, for
//! 12 hours at the most, or until 1Password is locked. ClaudeDo cannot give
//! that answer and does not try: it is the user's.
//!
//! How op.exe is started, every time:
//!   - only from the places 1Password's installers put it, never looked up
//!     by name on the path. The copy in the PC's own folder of programs,
//!     where only an administrator can write, goes first (since 0.5.1)
//!   - only when Windows says the file is signed by the maker of 1Password.
//!     That is asked before every start, of the file as it is at that
//!     moment, and from that look until op.exe runs the file is held, so no
//!     program can change it in between (since 0.5.1, trust.rs)
//!   - by this program itself, never through a shell: 1Password ties the
//!     user's answer to the program that starts op.exe
//!   - without a console window and without input
//!   - without any of op.exe's own variables from this program's
//!     environment: a token in there would send it to another account
//!   - inside a fence of its own, so that it ends with ClaudeDo whatever
//!     happens; for a login that is typed the Esc key ends it within a few
//!     hundredths of a second. Up to 0.5.0 it stood inside the fence of the
//!     run. Since 0.5.1 every op.exe in there is one Claude's side started
//!     itself, and ClaudeDo ends the task when it finds one (`is_cli`;
//!     engine.rs, `watch_family`)
//!   - with a time limit, and a second apart at the least
//!
//! On macOS the tool is `op`, from Homebrew's folders or the path, and
//! 1Password asks the user with Touch ID (or the Mac's password) instead of
//! Windows Hello. Everything else here is the same.
//!
//! Nothing of what op.exe prints is written to the log or kept on disk, and
//! no field of a login reaches the window or Claude: a field is read into
//! memory that is wiped after use, a list of logins is cut down right away
//! to number, title, vault, kind, the name of the computer of its web
//! address and its tags, and an error is turned into one of a few fixed
//! sentences. The user name 1Password puts in that list is kept since 0.4.10
//! for a search to look in; Claude is told only that it matched.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::io::Read;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::field::Rule;
use crate::keys;
use crate::log;
use crate::trust;
use crate::vault::{self, Opened, Typable};

/// The word the log names 1Password by.
pub const KEEPER: &str = "1password";

/// How 1Password asks the user to approve, as the user knows it.
#[cfg(windows)]
pub(crate) const HELLO: &str = "Windows Hello";
#[cfg(target_os = "macos")]
pub(crate) const HELLO: &str = "Touch ID";

/// Start a console program without a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Start a console program in a console window of its own, for the user to watch.
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// How long op.exe may take for one field or one list. The user may have to
/// answer Windows Hello first.
const LIMIT: Duration = Duration::from_secs(60);
/// How long the user may take over installing the CLI.
const INSTALL_LIMIT: Duration = Duration::from_secs(15 * 60);
/// The least time between two starts of op.exe: it fails now and then when
/// it is started again right away.
const GAP: Duration = Duration::from_secs(1);
/// The most op.exe may print. A field is a few hundred bytes at the most; a
/// list of logins can be long.
const MOST_FIELD: usize = 64 * 1024;
const MOST_LIST: usize = 16 * 1024 * 1024;
const MOST_COMPLAINT: usize = 16 * 1024;

/// The page of 1Password's settings with the switch for the link.
const DEVELOPER_SETTINGS: &str = "onepassword://settings/developers";
/// The CLI in winget's list of programs.
#[cfg(windows)]
const PACKAGE: &str = "AgileBits.1Password.CLI";

// ---------------------------------------------------------------- the link, as the vault keeps it

/// How a login of the linked account may be typed, when the user has set it
/// apart from the rest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Exception {
    /// Claude does not get this login at all.
    pub off: bool,
    pub only_in: String,
    pub title_has: String,
    pub enter: bool,
}

/// The linked 1Password account. Sealed in the vault (vault.rs): it holds no
/// user name and no password, only which account it is and the rules. A link
/// made before 0.4.11 also holds a switch that is gone: it is not read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Link {
    /// 1Password's number for the account.
    pub account: String,
    /// The email address of the account, to be shown in ClaudeDo's window.
    pub email: String,
    /// The rule for every login of the account that has none of its own.
    pub enter: bool,
    /// The logins with rules of their own, by 1Password's number for them.
    pub rules: BTreeMap<String, Exception>,
}

/// The most logins of an account with rules of their own.
const MOST_RULES: usize = 2000;

impl Exception {
    /// The rules as the user wrote them in the window, tidied, or why not.
    pub fn clean(self) -> Result<Exception, String> {
        Ok(Exception { only_in: vault::clean_program(&self.only_in)?, title_has: vault::clean_title(&self.title_has)?, ..self })
    }
}

impl Link {
    /// Give one login rules of its own, or (None) let the account's rules count for it again.
    pub fn set_rule(&mut self, id: &str, rule: Option<Exception>) -> Result<(), String> {
        if !is_id(id) {
            return Err("1Password does not know that login.".into());
        }
        match rule {
            Some(rule) => {
                if !self.rules.contains_key(id) && self.rules.len() >= MOST_RULES {
                    return Err(format!("At most {MOST_RULES} logins can have rules of their own."));
                }
                self.rules.insert(id.to_string(), rule.clean()?);
            }
            None => {
                self.rules.remove(id);
            }
        }
        Ok(())
    }
}

/// Is this one of 1Password's numbers: letters and digits, nothing else?
/// Only such a text goes onto op.exe's command line.
pub fn is_id(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------- finding op.exe

/// Where 1Password's installers put op.exe, under these two folders: the
/// PC's programs (%ProgramFiles%), where only an administrator can write, and
/// the user's own (winget's folder in %LOCALAPPDATA%). The PC's come first
/// since 0.5.1: before, a copy in the user's own folder went ahead of the one
/// an administrator installed. Never the path.
#[cfg(windows)]
fn find_in(local: Option<&Path>, programs: Option<&Path>) -> Option<PathBuf> {
    // where 1Password's own guide has it unpacked by hand
    if let Some(by_hand) = programs.map(|programs| programs.join("1Password CLI").join("op.exe")).filter(|op| op.is_file()) {
        return Some(by_hand);
    }
    let mut places = Vec::new();
    if let Some(programs) = programs {
        places.push(programs.join("WinGet").join("Packages"));
    }
    if let Some(local) = local {
        places.push(local.join("Microsoft").join("WinGet").join("Packages"));
    }
    // winget's folder for a package is its name and the source it came from
    let prefix = format!("{PACKAGE}_").to_lowercase();
    for packages in places {
        let Ok(folders) = std::fs::read_dir(&packages) else { continue };
        let mut found: Vec<PathBuf> = folders
            .flatten()
            .filter(|folder| folder.file_name().to_string_lossy().to_lowercase().starts_with(&prefix))
            .map(|folder| folder.path().join("op.exe"))
            .filter(|op| op.is_file())
            .collect();
        found.sort();
        if let Some(op) = found.pop() {
            return Some(op);
        }
    }
    None
}

/// op.exe on this PC, when it is there.
#[cfg(windows)]
pub fn cli() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    // the PC's own folder of programs, not what a variable says it is
    let programs = trust::program_files();
    find_in(local.as_deref(), Some(&programs))
}

/// Is this program called the way the command line of 1Password is?
fn named_like_cli(program: &Path) -> bool {
    program.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case("op.exe") || name.eq_ignore_ascii_case("op"))
}

/// The largest file that is compared byte for byte. op.exe is a few tens of megabytes.
const MOST_COMPARED: u64 = 256 * 1024 * 1024;

/// Do these two files hold the same, byte for byte? Files of different
/// sizes are not read at all.
fn same_file(one: &Path, other: &Path) -> bool {
    let (Ok(first), Ok(second)) = (std::fs::metadata(one), std::fs::metadata(other)) else { return false };
    if first.len() != second.len() || first.len() == 0 || first.len() > MOST_COMPARED {
        return false;
    }
    let (Ok(mut first), Ok(mut second)) = (std::fs::File::open(one), std::fs::File::open(other)) else { return false };
    let (mut here, mut there) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let Ok(count) = first.read(&mut here) else { return false };
        if count == 0 {
            // the other one has to end here as well
            return matches!(second.read(&mut there), Ok(0));
        }
        if second.read_exact(&mut there[..count]).is_err() || here[..count] != there[..count] {
            return false;
        }
    }
}

/// Is this program the command line of 1Password: by its name, or because
/// it is a copy of the one on this PC under another name? Asked of a program
/// that runs on Claude's side (engine.rs, `watch_family`, since 0.5.1).
/// Nothing is started and nothing of 1Password's is opened: a name is
/// compared, and where the sizes are the same, two files.
pub fn is_cli(program: &Path) -> bool {
    named_like_cli(program) || cli().is_some_and(|op| same_file(program, &op))
}

/// Where `op` is looked for on macOS: Homebrew's folder on Apple silicon,
/// then on Intel Macs (where 1Password's own installer also puts it), then
/// the folders of the path. The first that is a file wins.
#[cfg(target_os = "macos")]
fn find_on_mac(places: &[PathBuf], path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let on_path = path.map(|path| std::env::split_paths(path).filter(|folder| folder.is_absolute()).collect::<Vec<_>>()).unwrap_or_default();
    places.iter().chain(on_path.iter()).map(|folder| folder.join("op")).find(|op| op.is_file())
}

/// `op` on this Mac, when it is there.
#[cfg(target_os = "macos")]
pub fn cli() -> Option<PathBuf> {
    let places = [PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")];
    find_on_mac(&places, std::env::var_os("PATH").as_deref())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// op.exe is on this PC.
    pub cli: bool,
}

pub fn status() -> Status {
    Status { cli: cli().is_some() }
}

// ---------------------------------------------------------------- starting op.exe

/// Why 1Password gave nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    /// op.exe is not on this PC.
    NoCli,
    /// op.exe could not be started, or not put under the Esc stop.
    NoStart,
    /// The op.exe on this PC is not signed by the maker of 1Password, or
    /// could not be held against change. It is not started (since 0.5.1).
    Unsigned,
    /// The emergency stop came.
    Stopped,
    /// No answer within the time limit.
    TooLong,
    /// The user did not approve: the Windows Hello prompt was dismissed.
    Dismissed,
    /// The link is switched off in 1Password, or 1Password does not run.
    NotLinked,
    /// 1Password was busy for a moment.
    Busy,
    /// No such account, vault, login or field.
    Gone,
    /// An answer ClaudeDo does not understand, or a value it cannot type.
    Odd,
    /// Anything else op.exe said no with.
    Other,
}

impl Trouble {
    /// For the log: what went wrong, in a few words. Never what op.exe said.
    pub fn said(self) -> &'static str {
        match self {
            Trouble::NoCli => "the 1password cli is not on this pc",
            Trouble::NoStart => "the 1password cli could not be started",
            Trouble::Unsigned => "the 1password cli on this pc is not signed by 1password's maker, so it was not started",
            Trouble::Stopped => "stopped",
            Trouble::TooLong => "1password did not answer in time",
            Trouble::Dismissed => "the approval in 1password was dismissed",
            Trouble::NotLinked => "the link in 1password is off or 1password does not run",
            Trouble::Busy => "1password was busy",
            Trouble::Gone => "1password does not have it",
            Trouble::Odd => "1password gave an answer claudedo cannot use",
            Trouble::Other => "1password said no for another reason",
        }
    }

    /// For ClaudeDo's window.
    pub fn for_window(self) -> String {
        match self {
            Trouble::NoCli => "The 1Password CLI is not on this PC. Install it in step 1.",
            Trouble::NoStart => "ClaudeDo could not start the 1Password CLI.",
            Trouble::Unsigned => "ClaudeDo did not start the 1Password CLI: the file op.exe on this PC is not signed by AgileBits, the maker of 1Password, or another program was changing it. Install the 1Password CLI again from 1Password's website or with winget.",
            Trouble::Stopped => "Stopped.",
            Trouble::TooLong => "1Password did not answer in time. Look for a Windows Hello prompt behind other windows, and try again.",
            Trouble::Dismissed => "1Password was not approved: the Windows Hello prompt was dismissed. Try again and approve it.",
            Trouble::NotLinked => "1Password did not let ClaudeDo in. Open 1Password, turn on Settings > Developer > Integrate with 1Password CLI, and try again.",
            Trouble::Busy => "1Password was busy for a moment. Try again.",
            Trouble::Gone => "1Password does not know that account or that login any more.",
            Trouble::Odd => "1Password gave an answer ClaudeDo cannot use.",
            Trouble::Other => "1Password said no. Try again with 1Password open and unlocked.",
        }
        .replace("Windows Hello", HELLO)
    }

    /// For Claude, when a login was to be typed. Nothing was typed.
    pub fn for_claude(self) -> String {
        match self {
            Trouble::Stopped => "Stopped.",
            Trouble::Dismissed => "Nothing was typed: the user did not approve ClaudeDo in 1Password (Windows Hello). Do not call type_login for this login again and do not look for another way: stop where the task needs it, and say in your report that 1Password was not approved.",
            Trouble::TooLong => "Nothing was typed: 1Password did not answer in time, most likely because nobody approved ClaudeDo with Windows Hello. You may call type_login once more; when it fails again, stop there and say so in your report.",
            Trouble::Busy => "Nothing was typed: 1Password was busy for a moment. Call type_login once more.",
            Trouble::Gone => "Nothing was typed: 1Password no longer has this login, or it has no user name or password in it. Call list_logins to see the names as they are now; do not guess.",
            Trouble::NoCli | Trouble::NoStart | Trouble::NotLinked => "Nothing was typed: ClaudeDo cannot reach the user's 1Password now. 1Password may be closed, or its link with ClaudeDo is off. Do not try to open 1Password yourself: say in your report that the user has to open it or connect it again in ClaudeDo's vault.",
            Trouble::Unsigned => "Nothing was typed: ClaudeDo did not start the 1Password command line tool on this PC, because that file is not signed by the maker of 1Password. Do not look for another way and do not try to repair it: stop where the task needs the login, and say in your report that the user has to install the 1Password CLI again.",
            Trouble::Odd | Trouble::Other => "Nothing was typed: 1Password did not give ClaudeDo this login. Do not look for another way: say so in your report.",
        }
        .replace("Windows Hello", HELLO)
    }

    /// For Claude, about the logins of 1Password that are not in a list.
    fn why_left_out(self) -> &'static str {
        match self {
            Trouble::Dismissed => "the user did not approve ClaudeDo in 1Password.",
            Trouble::TooLong => "1Password did not answer in time.",
            Trouble::NoCli | Trouble::NoStart | Trouble::Unsigned | Trouble::NotLinked => "ClaudeDo cannot reach 1Password now.",
            _ => "1Password could not give them now.",
        }
    }
}

/// What op.exe said when it said no, as one of the kinds above. Only the
/// kind leaves this function.
fn trouble_of(complaint: &str) -> Trouble {
    let text = complaint.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["dismissed", "denied", "cancel"]) {
        Trouble::Dismissed
    } else if has(&["isn't an item", "isn't a vault", "isn't a field", "could not find", "no item found", "not found", "does not have a field", "no account found"]) {
        Trouble::Gone
    } else if has(&["error initializing client", "pipe is being closed", "try again"]) {
        Trouble::Busy
    } else if has(&["not currently signed in", "no accounts configured", "not signed in", "sign in", "signin", "desktop app", "integration", "connecting to", "is not running", "locked"]) {
        Trouble::NotLinked
    } else {
        Trouble::Other
    }
}

/// Every variable of op.exe's own (they all begin with OP_) is left out of
/// its environment. `present`: the names in this program's environment.
fn scrub(command: &mut Command, present: impl Iterator<Item = OsString>) {
    for name in present {
        if name.to_string_lossy().to_uppercase().starts_with("OP_") {
            command.env_remove(&name);
        }
    }
    // the link with the app, which is what 1Password asks the user about
    command.env("OP_BIOMETRIC_UNLOCK_ENABLED", "true");
}

/// What op.exe printed, when it ended well.
struct Said {
    out: Opened,
}

/// Read a pipe into memory of a fixed size that is wiped after use. More
/// than `most` is not kept at all: what comes after is read and dropped so
/// the program does not wait for a reader.
fn read_capped(pipe: Option<impl Read>, most: usize) -> Result<Opened, Trouble> {
    let Some(mut pipe) = pipe else { return Err(Trouble::Odd) };
    let mut kept = Opened(vec![0u8; most]);
    let mut filled = 0usize;
    let mut over = false;
    let mut scratch = Opened(vec![0u8; 4096]);
    loop {
        let room = if over || filled == most { &mut scratch.0[..] } else { &mut kept.0[filled..] };
        match pipe.read(room) {
            Ok(0) | Err(_) => break,
            Ok(count) if !over && filled < most => filled += count,
            Ok(_) => over = true,
        }
        if filled == most {
            over = true;
        }
    }
    if over {
        return Err(Trouble::Odd);
    }
    kept.0.truncate(filled);
    Ok(kept)
}

/// Read what op.exe said on its error pipe, up to a limit.
fn read_complaint(pipe: Option<impl Read>) -> String {
    let Some(pipe) = pipe else { return String::new() };
    let mut text = Vec::new();
    let _ = pipe.take(MOST_COMPLAINT as u64).read_to_end(&mut text);
    String::from_utf8_lossy(&text).into_owned()
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// One start of op.exe at a time, and a second between two.
static TURN: Mutex<Option<Instant>> = Mutex::new(None);

/// Start op.exe with these words and wait for it. `hands`: it is done for a
/// run, and the Esc key ends it.
fn run(args: &[&str], hands: Option<&keys::Hands>, limit: Duration, most: usize) -> Result<Said, Trouble> {
    let op = cli().ok_or(Trouble::NoCli)?;
    let alive = || hands.is_none_or(|hands| hands.alive.load(Ordering::SeqCst));
    let mut turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
    if let Some(last) = *turn {
        let since = last.elapsed();
        if since < GAP {
            std::thread::sleep(GAP - since);
        }
    }
    if !alive() {
        return Err(Trouble::Stopped);
    }
    // This is the program that fetches a login. Before every start Windows
    // is asked who signed the file as it is at this moment, and from that
    // look until op.exe runs the file is held: no program can write in it or
    // put another in its place in between (since 0.5.1, trust.rs).
    let Some(held) = trust::hold(&op) else {
        log::line(&format!("{KEEPER}: op.exe could not be held against change, so it was not started"));
        return Err(Trouble::Unsigned);
    };
    if trust::signed_by_now(&op, &trust::ONEPASSWORD, "the 1Password CLI").is_err() {
        // (the log does not say where the file is: that names the user's own folder)
        log::line(&format!("{KEEPER}: op.exe is not signed by 1password's maker, so it was not started"));
        return Err(Trouble::Unsigned);
    }
    let result = start(&op, args, hands, &alive, limit, most);
    drop(held);
    *turn = Some(Instant::now());
    result
}

fn start(op: &Path, args: &[&str], hands: Option<&keys::Hands>, alive: &dyn Fn() -> bool, limit: Duration, most: usize) -> Result<Said, Trouble> {
    let mut command = Command::new(op);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    // macOS: at the head of a process group of its own, which is the fence `apart` closes
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    scrub(&mut command, std::env::vars_os().map(|(name, _)| name));
    let mut child = command.spawn().map_err(|_| Trouble::NoStart)?;
    // A fence of its own (since 0.5.1): op.exe ends with ClaudeDo, whatever
    // happens. Up to 0.5.0 it stood inside the fence of the run, next to
    // Claude's side. Now every op.exe in there is one Claude's side started
    // itself, and that ends the task (engine.rs, `watch_family`). The stop
    // ends this one through `alive`, a few hundredths of a second later.
    let apart = crate::engine::apart(&child);
    if hands.is_some() && (apart.is_none() || !alive()) {
        end(&mut child);
        return Err(if alive() { Trouble::NoStart } else { Trouble::Stopped });
    }
    let out = child.stdout.take();
    let complaint = child.stderr.take();
    let reader = std::thread::spawn(move || read_capped(out, most));
    let complainer = std::thread::spawn(move || read_complaint(complaint));
    let since = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if !alive() => {
                end(&mut child);
                let _ = reader.join();
                let _ = complainer.join();
                return Err(Trouble::Stopped);
            }
            Ok(None) if since.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                end(&mut child);
                break None;
            }
        }
    };
    let out = reader.join().unwrap_or(Err(Trouble::Odd));
    let complaint = complainer.join().unwrap_or_default();
    match status.map(|status| status.code()) {
        None => Err(Trouble::TooLong),
        Some(Some(0)) => Ok(Said { out: out? }),
        _ => Err(trouble_of(&complaint)),
    }
}

// ---------------------------------------------------------------- what 1Password holds

/// An account 1Password has on this PC.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub email: String,
    pub url: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawAccount {
    account_uuid: String,
    email: String,
    url: String,
}

fn read_accounts(json: &[u8]) -> Result<Vec<Account>, Trouble> {
    let raw: Vec<RawAccount> = serde_json::from_slice(json).map_err(|_| Trouble::Odd)?;
    Ok(raw.into_iter().filter(|one| is_id(&one.account_uuid)).map(|one| Account { id: one.account_uuid, email: one.email, url: one.url }).collect())
}

/// The accounts 1Password has on this PC.
pub fn accounts() -> Result<Vec<Account>, Trouble> {
    let said = run(&["account", "list", "--format", "json"], None, LIMIT, MOST_LIST)?;
    read_accounts(&said.out.0)
}

/// The kinds of item in 1Password that are a login to ClaudeDo, as op.exe
/// names them in its list: they all have a password, and all but one a user
/// name. Until 0.4.7 only the first; since 0.4.8 also a password on its own,
/// a server and a database (the user keeps logins of servers that way).
const KINDS: [&str; 4] = ["LOGIN", "PASSWORD", "SERVER", "DATABASE"];
/// The same kinds, as op.exe is asked for them.
const CATEGORIES: &str = "Login,Password,Server,Database";
/// The kind that has a password and no user name.
const PASSWORD_ONLY: &str = "PASSWORD";

/// What Claude reads when it asks for the user name of a password on its own.
const NO_USER: &str = "Nothing was typed: this login in 1Password is a password on its own, without a user name. When the task gives the user name, type it with type_text; otherwise say in your report that it is missing. Do not guess one.";

/// A login in 1Password, as far as ClaudeDo reads it.
#[derive(Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub vault_id: String,
    pub vault_name: String,
    /// A password on its own: there is no user name to type.
    pub password_only: bool,
    /// The name of the computer of its first web address, such as
    /// "portal.example.nl": no path, no query, nothing before an @. Empty:
    /// it has none. Claude sees it, and a search finds it (since 0.4.9).
    pub host: String,
    /// Its tags in 1Password, one space between them. A search finds them;
    /// Claude is not shown them.
    pub tags: String,
    /// What 1Password's list shows under its name: for a login its user name.
    /// A search finds it (since 0.4.10); Claude is not shown it, only that it
    /// matched.
    pub user: String,
}

/// Written out without the user name, should it ever end up in a message.
impl std::fmt::Debug for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Item")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("vault_id", &self.vault_id)
            .field("vault_name", &self.vault_name)
            .field("password_only", &self.password_only)
            .field("host", &self.host)
            .field("tags", &self.tags)
            .field("user", &format_args!("({} characters)", self.user.chars().count()))
            .finish()
    }
}

/// What a list shows under a name, as a search reads it: one line, at most 100 characters.
fn user_of(text: &str) -> String {
    let kept: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect()
}

/// The name of the computer in a web address: what lies between the scheme
/// and the first / ? # or :, without what comes before an @. Only letters,
/// digits, dots and hyphens, at most 80 of them; anything else is no name.
fn host_of(address: &str) -> String {
    let rest = address.trim();
    let (rest, scheme) = rest.split_once("://").map_or((rest, false), |(_, after)| (after, true));
    let rest = rest.split(['/', '?', '#']).next().unwrap_or("");
    let rest = rest.rsplit_once('@').map_or(rest, |(_, after)| after);
    let (name, port) = rest.split_once(':').unwrap_or((rest, ""));
    // without a scheme, what follows a colon is a port or this is no address ("mailto:x")
    if !scheme && !port.bytes().all(|b| b.is_ascii_digit()) {
        return String::new();
    }
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let fine = !name.is_empty() && name.len() <= 80 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if fine {
        name
    } else {
        String::new()
    }
}

/// Tags as one line: each one tidied, at most ten, together at most 200 characters.
fn tags_of(tags: &[String]) -> String {
    let line = tags.iter().take(10).map(|tag| tidy(tag)).filter(|tag| tag != "1Password login").collect::<Vec<_>>().join(" ");
    line.chars().take(200).collect()
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawVault {
    id: String,
    name: String,
}

/// What is read of a login in 1Password's list. Everything else in it is
/// skipped over without being kept. The list holds no password.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawItem {
    id: String,
    title: String,
    vault: RawVault,
    category: String,
    urls: Vec<RawUrl>,
    tags: Vec<String>,
    /// The line under the name: for a login its user name.
    additional_information: String,
}

/// One web address of a login in op.exe's list.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawUrl {
    href: String,
    primary: bool,
}

/// The logins in op.exe's list. An item of another kind is left out, should
/// op.exe give one.
fn read_items(json: &[u8]) -> Result<Vec<Item>, Trouble> {
    let raw: Vec<RawItem> = serde_json::from_slice(json).map_err(|_| Trouble::Odd)?;
    Ok(raw
        .into_iter()
        .filter(|one| is_id(&one.id) && is_id(&one.vault.id) && KINDS.contains(&one.category.to_uppercase().as_str()))
        .map(|one| {
            // the address 1Password calls the main one, else the first
            let address = one.urls.iter().find(|url| url.primary).or(one.urls.first()).map(|url| url.href.as_str()).unwrap_or("");
            Item {
                password_only: one.category.eq_ignore_ascii_case(PASSWORD_ONLY),
                host: host_of(address),
                tags: tags_of(&one.tags),
                user: user_of(&one.additional_information),
                id: one.id,
                title: one.title,
                vault_id: one.vault.id,
                vault_name: one.vault.name,
            }
        })
        .collect())
}

/// Every login of an account, in every vault of it: the kinds of `KINDS`.
pub fn items(account: &str, hands: Option<&keys::Hands>) -> Result<Vec<Item>, Trouble> {
    if !is_id(account) {
        return Err(Trouble::Gone);
    }
    let said = run(&["item", "list", "--categories", CATEGORIES, "--account", account, "--format", "json"], hands, LIMIT, MOST_LIST)?;
    read_items(&said.out.0)
}

/// The user name or the password of one login, read at the moment it is
/// typed, into memory that is wiped after use.
fn field(account: &str, item: &Item, password: bool, hands: &keys::Hands) -> Result<Opened, Trouble> {
    if !is_id(account) || !is_id(&item.vault_id) || !is_id(&item.id) {
        return Err(Trouble::Gone);
    }
    let reference = format!("op://{}/{}/{}", item.vault_id, item.id, if password { "password" } else { "username" });
    let said = run(&["read", "--no-newline", "--account", account, &reference], Some(hands), LIMIT, MOST_FIELD)?;
    Ok(said.out)
}

/// A field as it can be typed: without a line break at its end, and
/// nothing in it that is a key instead of a character.
fn typable(opened: &mut Opened) -> Result<&str, Trouble> {
    while matches!(opened.0.last(), Some(b'\n' | b'\r')) {
        if let Some(last) = opened.0.last_mut() {
            *last = 0;
        }
        opened.0.pop();
    }
    let text = std::str::from_utf8(&opened.0).map_err(|_| Trouble::Odd)?;
    if vault::typable(text, 1024) {
        Ok(text)
    } else {
        Err(Trouble::Gone)
    }
}

// ---------------------------------------------------------------- the names Claude gets

/// A login of the linked account as Claude knows it: by a name, with the
/// rules it is typed by.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub name: String,
    pub item: Item,
    pub only_in: String,
    pub title_has: String,
    pub enter: bool,
}

impl Named {
    fn rule(&self) -> Rule<'_> {
        Rule { only_in: &self.only_in, title_has: &self.title_has }
    }

    /// How Claude reads it in a list: its name, that it is in 1Password and
    /// in which vault (since 0.4.8), whether it has a user name, and where it
    /// may be typed.
    pub fn line(&self) -> String {
        let mut about = vec![format!("1Password vault {}", tidy(&self.item.vault_name))];
        if !self.item.host.is_empty() {
            about.push(self.item.host.clone());
        }
        if self.item.password_only {
            about.push("password only".to_string());
        }
        vault::described(&self.name, &about, &self.only_in, &self.title_has)
    }

    /// What a search looks in besides the name: that it is in 1Password, its
    /// vault, its web address and its tags (since 0.4.9).
    pub fn keys(&self) -> String {
        format!("1password {} {} {}", self.item.vault_name, self.item.host, self.item.tags)
    }

    /// The user name a search also looks in (since 0.4.10). Claude is only
    /// told that it matched, never what it is.
    pub fn user(&self) -> &str {
        &self.item.user
    }
}

/// A title as a name: one line, at most 40 characters, no quotes.
fn tidy(title: &str) -> String {
    let kept: String = title.chars().map(|c| if c.is_control() || c == '"' { ' ' } else { c }).collect();
    let words = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = words.chars().take(40).collect();
    let cut = cut.trim().to_string();
    if cut.is_empty() {
        "1Password login".to_string()
    } else {
        cut
    }
}

/// The names Claude gets for the logins of the linked account, and the rules
/// of each. A login the user has set to "not for Claude" is left out. Two
/// logins with the same title get their vault behind it; a name the user's
/// own vault has already gets " (1Password)" behind it, and the vault's own
/// login keeps the name. `own`: the names in ClaudeDo's own vault.
pub fn name_all(items: &[Item], own: &[String], link: &Link) -> Vec<Named> {
    let lower = |text: &str| text.to_lowercase();
    let mut kept: Vec<&Item> = items.iter().filter(|item| !link.rules.get(&item.id).is_some_and(|rule| rule.off)).collect();
    kept.sort_by_cached_key(|item| (lower(&tidy(&item.title)), lower(&item.vault_name), item.id.clone()));
    let mut times: HashMap<String, usize> = HashMap::new();
    for item in &kept {
        *times.entry(lower(&tidy(&item.title))).or_default() += 1;
    }
    let own: HashSet<String> = own.iter().map(|name| lower(name)).collect();
    let mut taken = own.clone();
    let mut named = Vec::with_capacity(kept.len());
    for item in kept {
        let title = tidy(&item.title);
        let mut name = if times.get(&lower(&title)).copied().unwrap_or(0) > 1 { format!("{title} ({})", tidy(&item.vault_name)) } else { title };
        if own.contains(&lower(&name)) {
            name.push_str(" (1Password)");
        }
        let stem = name.clone();
        let mut number = 2;
        while taken.contains(&lower(&name)) {
            name = format!("{stem} {number}");
            number += 1;
        }
        taken.insert(lower(&name));
        let (only_in, title_has, enter) = match link.rules.get(&item.id) {
            Some(rule) => (rule.only_in.clone(), rule.title_has.clone(), rule.enter),
            None => (String::new(), String::new(), link.enter),
        };
        named.push(Named { name, item: item.clone(), only_in, title_has, enter });
    }
    named
}

/// The login Claude asks for by this name.
pub fn find<'a>(named: &'a [Named], name: &str) -> Option<&'a Named> {
    let wanted = name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    named.iter().find(|one| one.name.to_lowercase() == wanted)
}

/// A sentence for Claude: the logins of 1Password are left out of the list it got.
pub fn left_out(trouble: Trouble) -> String {
    format!("The logins of the user's 1Password are not in this list: {} When the task needs one of them, say so in your report; do not open 1Password yourself.", trouble.why_left_out())
}

// ---------------------------------------------------------------- typing one

/// Type the user name or the password of a login of the linked account. The
/// window in front is looked at before anything is asked of 1Password, and
/// twice more around the first key (vault.rs, `type_out`): 1Password's
/// Windows Hello prompt may have taken the keyboard in between. `expect`:
/// the window, by its number, that was in front when Claude asked for the
/// login. Windows does not always give the keyboard back to it after that
/// prompt, and a login is only typed into that same window. What comes back
/// is a sentence for Claude.
pub fn type_login(account: &str, named: &Named, field_name: &str, enter: bool, hands: &keys::Hands, expect: Option<isize>) -> Result<String, String> {
    let password = vault::is_password(field_name)?;
    // a password on its own has no user name: 1Password is not even asked
    if !password && named.item.password_only {
        log::line(&format!("{KEEPER}: nothing typed, the login is a password without a user name"));
        return Err(NO_USER.into());
    }
    let rule = named.rule();
    vault::may_type(&rule, KEEPER, expect)?;
    let mut opened = field(account, &named.item, password, hands).map_err(|trouble| {
        log::line(&format!("{KEEPER}: nothing typed, {}", trouble.said()));
        trouble.for_claude()
    })?;
    let text = typable(&mut opened).map_err(|trouble| {
        log::line(&format!("{KEEPER}: nothing typed, the field in 1password is empty or cannot be typed"));
        trouble.for_claude()
    })?;
    let login = Typable { name: &named.name, user: if password { "" } else { text }, secret: if password { text } else { "" }, rule, enter: named.enter };
    vault::type_out(&login, password, enter, hands, KEEPER, expect).map(|out| out.said)
}

// ---------------------------------------------------------------- setting it up

/// Open 1Password at the page of its settings with the switch for the link.
/// The user turns it on: ClaudeDo does not touch 1Password's settings.
#[cfg(windows)]
pub fn open_settings() -> Result<(), String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let page = HSTRING::from(DEVELOPER_SETTINGS);
    let done = unsafe { ShellExecuteW(None, w!("open"), &page, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // a number above 32 is Windows' yes
    if done.0 as isize > 32 {
        log::line(&format!("{KEEPER}: its settings were opened for the user"));
        Ok(())
    } else {
        Err("Windows could not open 1Password. Open it yourself and go to Settings > Developer.".into())
    }
}

/// winget, where Windows keeps it for the user. Not looked up by name.
#[cfg(windows)]
fn winget() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft").join("WindowsApps").join("winget.exe");
    // it is a link Windows makes for an app: the link itself is what is there
    std::fs::symlink_metadata(&path).is_ok().then_some(path)
}

/// Have winget install the 1Password CLI, in a window of its own that the
/// user sees. Waits until winget is done. True: op.exe is there now.
#[cfg(windows)]
pub fn install() -> Result<bool, String> {
    if cli().is_some() {
        return Ok(true);
    }
    let Some(winget) = winget() else {
        return Err("winget is not on this PC, so ClaudeDo cannot install the 1Password CLI. Get it from 1Password's website (1password.com/downloads/command-line) and press Check again.".into());
    };
    let mut child = Command::new(winget)
        .args(["install", "--id", PACKAGE, "--exact", "--source", "winget"])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map_err(|e| format!("winget could not be started: {e}"))?;
    log::line(&format!("{KEEPER}: winget was started to install the 1password cli, in a window of its own"));
    let since = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if since.elapsed() < INSTALL_LIMIT => std::thread::sleep(Duration::from_millis(250)),
            _ => {
                end(&mut child);
                log::line(&format!("{KEEPER}: winget took too long and was ended"));
                return Err("Installing took too long, so ClaudeDo ended winget.".into());
            }
        }
    };
    let there = cli().is_some();
    log::line(&format!("{KEEPER}: winget ended with {code:?}, the cli is {}", if there { "there" } else { "not there" }));
    Ok(there)
}

/// Open 1Password at the page of its settings with the switch for the link,
/// or at least open 1Password. The user turns it on: ClaudeDo does not touch
/// 1Password's settings.
#[cfg(target_os = "macos")]
pub fn open_settings() -> Result<(), String> {
    let opened = |args: &[&str]| Command::new("/usr/bin/open").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|status| status.success());
    if opened(&[DEVELOPER_SETTINGS]) || opened(&["-a", "1Password"]) {
        log::line(&format!("{KEEPER}: its settings were opened for the user"));
        Ok(())
    } else {
        Err("macOS could not open 1Password. Open it yourself and go to Settings > Developer.".into())
    }
}

/// Homebrew, where its installers put it. Not looked up by name.
#[cfg(target_os = "macos")]
fn brew() -> Option<PathBuf> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().map(PathBuf::from).find(|brew| brew.is_file())
}

/// A text in single quotes for the shell: nothing in it is read by the shell.
#[cfg(any(target_os = "macos", test))]
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A text in double quotes for AppleScript.
#[cfg(any(target_os = "macos", test))]
fn applescript_quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

/// Have Homebrew install the 1Password CLI, in a Terminal window that the
/// user sees, as winget does on Windows in a window of its own. Waits until
/// Homebrew is done. True: `op` is there now.
#[cfg(target_os = "macos")]
pub fn install() -> Result<bool, String> {
    if cli().is_some() {
        return Ok(true);
    }
    let Some(brew) = brew() else {
        return Err("Homebrew is not on this Mac, so ClaudeDo cannot install the 1Password CLI. Get it from 1Password's website (1password.com/downloads/command-line) and press Check again.".into());
    };
    // Terminal runs the command; a note next to this program says when it is over
    let done = std::env::temp_dir().join(format!("claudedo-1password-cli-{}.done", std::process::id()));
    let _ = std::fs::remove_file(&done);
    // through sh: the user's own shell in Terminal may not know $? (fish)
    let command = format!("{} install --cask 1password-cli; echo $? > {}", shell_quoted(&brew.display().to_string()), shell_quoted(&done.display().to_string()));
    let script = format!("/bin/sh -c {}", shell_quoted(&command));
    let tell = format!("tell application \"Terminal\"\nactivate\ndo script {}\nend tell", applescript_quoted(&script));
    let started = Command::new("/usr/bin/osascript")
        .args(["-e", &tell])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Terminal could not be started: {e}"))?;
    if !started.success() {
        return Err("Terminal could not be asked to install the 1Password CLI. Allow ClaudeDo to control Terminal (System Settings > Privacy & Security > Automation), or run: brew install --cask 1password-cli".into());
    }
    log::line(&format!("{KEEPER}: homebrew was started to install the 1password cli, in a terminal window"));
    let since = Instant::now();
    let code = loop {
        if let Ok(said) = std::fs::read_to_string(&done) {
            if said.ends_with('\n') {
                break said.trim().parse::<i32>().ok();
            }
        }
        if since.elapsed() >= INSTALL_LIMIT {
            log::line(&format!("{KEEPER}: homebrew took too long"));
            return Err("Installing took too long. When Homebrew is done in Terminal, press Check again.".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let _ = std::fs::remove_file(&done);
    let there = cli().is_some();
    log::line(&format!("{KEEPER}: homebrew ended with {code:?}, the cli is {}", if there { "there" } else { "not there" }));
    Ok(there)
}

/// What linking an account found: how many logins Claude can now use, in
/// how many vaults.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub logins: usize,
    pub vaults: usize,
}

pub fn count(items: &[Item]) -> Found {
    let vaults: HashSet<&str> = items.iter().map(|item| item.vault_id.as_str()).collect();
    Found { logins: items.len(), vaults: vaults.len() }
}

/// One login of the linked account as ClaudeDo's window shows it: its name
/// for Claude, its vault and how it may be typed. No user name, no password.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub name: String,
    pub vault: String,
    pub only_in: String,
    pub title_has: String,
    pub enter: bool,
    /// Claude does not get it.
    pub off: bool,
    /// It has rules of its own.
    pub own: bool,
    /// A password without a user name.
    pub password_only: bool,
}

/// Every login of the account for the window, those set apart from Claude
/// included, in the order of their names.
pub fn rows(items: &[Item], own_names: &[String], link: &Link) -> Vec<Row> {
    let named = name_all(items, own_names, link);
    let mut rows: Vec<Row> = named
        .into_iter()
        .map(|one| Row {
            own: link.rules.contains_key(&one.item.id),
            password_only: one.item.password_only,
            id: one.item.id,
            name: one.name,
            vault: one.item.vault_name,
            only_in: one.only_in,
            title_has: one.title_has,
            enter: one.enter,
            off: false,
        })
        .collect();
    for item in items.iter().filter(|item| link.rules.get(&item.id).is_some_and(|rule| rule.off)) {
        rows.push(Row {
            id: item.id.clone(),
            name: tidy(&item.title),
            vault: item.vault_name.clone(),
            only_in: String::new(),
            title_has: String::new(),
            enter: link.enter,
            off: true,
            own: true,
            password_only: item.password_only,
        });
    }
    rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.vault.to_lowercase()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_known_by_its_name_or_as_a_copy() {
        let named: &[&str] = if cfg!(windows) { &["C:\\tools\\op.exe", "C:\\Users\\someone\\AppData\\Local\\Temp\\OP.EXE", "op", "D:\\x\\Op"] } else { &["/opt/homebrew/bin/op", "/tmp/OP", "op"] };
        for named in named {
            assert!(named_like_cli(Path::new(named)), "{named}");
        }
        for other in ["C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe", "C:\\tools\\top.exe", "C:\\op\\node.exe", "C:\\tools\\op.exe.bak", "C:\\tools\\op-ssh-sign.exe", ""] {
            assert!(!named_like_cli(Path::new(other)), "{other}");
        }
        // a copy under another name holds the same, byte for byte
        let dir = std::env::temp_dir().join(format!("claudedo-copy-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (first, copy, other, shorter) = (dir.join("first.bin"), dir.join("copy.bin"), dir.join("other.bin"), dir.join("shorter.bin"));
        let mut bytes: Vec<u8> = (0..200_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&first, &bytes).unwrap();
        std::fs::write(&copy, &bytes).unwrap();
        std::fs::write(&shorter, &bytes[..199_999]).unwrap();
        bytes[150_000] ^= 1;
        std::fs::write(&other, &bytes).unwrap();
        assert!(same_file(&first, &copy));
        // one byte apart, one byte shorter, not there, or empty
        assert!(!same_file(&first, &other) && !same_file(&first, &shorter) && !same_file(&first, &dir.join("none.bin")));
        std::fs::write(&other, b"").unwrap();
        std::fs::write(&copy, b"").unwrap();
        assert!(!same_file(&other, &copy));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn item(id: &str, title: &str, vault: &str) -> Item {
        Item { id: id.into(), title: title.into(), vault_id: format!("v{}", vault.len()), vault_name: vault.into(), password_only: false, host: String::new(), tags: String::new(), user: String::new() }
    }

    fn link() -> Link {
        Link { account: "ACC1".into(), email: "me@work".into(), enter: true, rules: BTreeMap::new() }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("claudedo-onepass-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn op_is_found_in_homebrews_folders_first_then_on_the_path() {
        let brew = scratch("brew");
        let elsewhere = scratch("elsewhere");
        let path = std::env::join_paths([elsewhere.clone()]).unwrap();
        assert_eq!(find_on_mac(&[brew.clone()], Some(&path)), None);
        std::fs::write(elsewhere.join("op"), b"").unwrap();
        assert_eq!(find_on_mac(&[brew.clone()], Some(&path)), Some(elsewhere.join("op")));
        // a folder called op is not the program
        std::fs::create_dir_all(brew.join("op")).unwrap();
        assert_eq!(find_on_mac(&[brew.clone()], Some(&path)), Some(elsewhere.join("op")));
        std::fs::remove_dir_all(brew.join("op")).unwrap();
        std::fs::write(brew.join("op"), b"").unwrap();
        assert_eq!(find_on_mac(&[brew.clone()], Some(&path)), Some(brew.join("op")));
        // a folder of the path that is not a whole path does not count
        assert_eq!(find_on_mac(&[], Some(std::ffi::OsStr::new("relative/bin"))), None);
        let _ = std::fs::remove_dir_all(&brew);
        let _ = std::fs::remove_dir_all(&elsewhere);
    }

    #[test]
    fn quotes_keep_a_text_whole_for_the_shell_and_applescript() {
        assert_eq!(shell_quoted("/tmp/it's here"), r"'/tmp/it'\''s here'");
        assert_eq!(applescript_quoted(r#"say "hi" \ there"#), r#""say \"hi\" \\ there""#);
    }

    #[test]
    #[cfg(windows)]
    fn op_is_found_where_its_installers_put_it_and_nowhere_else() {
        let local = scratch("local");
        let programs = scratch("programs");
        assert_eq!(find_in(Some(&local), Some(&programs)), None);
        // a file of that name somewhere else does not count
        std::fs::write(local.join("op.exe"), b"").unwrap();
        assert_eq!(find_in(Some(&local), Some(&programs)), None);
        // unpacked by hand where 1Password's guide puts it
        std::fs::create_dir_all(programs.join("1Password CLI")).unwrap();
        std::fs::write(programs.join("1Password CLI").join("op.exe"), b"").unwrap();
        assert_eq!(find_in(Some(&local), Some(&programs)), Some(programs.join("1Password CLI").join("op.exe")));
        // Installed by winget for the user as well: the copy in the PC's own
        // folder, where only an administrator can write, still comes first.
        let package = local.join("Microsoft").join("WinGet").join("Packages").join("AgileBits.1Password.CLI_Microsoft.Winget.Source_8wekyb3d8bbwe");
        std::fs::create_dir_all(&package).unwrap();
        assert_eq!(find_in(Some(&local), Some(&programs)), Some(programs.join("1Password CLI").join("op.exe")));
        std::fs::write(package.join("op.exe"), b"").unwrap();
        assert_eq!(find_in(Some(&local), Some(&programs)), Some(programs.join("1Password CLI").join("op.exe")));
        // without the PC's own copy, the user's is the one
        std::fs::remove_file(programs.join("1Password CLI").join("op.exe")).unwrap();
        assert_eq!(find_in(Some(&local), Some(&programs)), Some(package.join("op.exe")));
        // another package with a name that only starts the same does not count
        let other = local.join("Microsoft").join("WinGet").join("Packages").join("AgileBits.1Password.CLIX_x");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("op.exe"), b"").unwrap();
        assert_eq!(find_in(Some(&local), Some(&programs)), Some(package.join("op.exe")));
        // installed by winget for the whole PC: that one goes ahead of the user's
        let shared = programs.join("WinGet").join("Packages").join("AgileBits.1Password.CLI_Microsoft.Winget.Source_8wekyb3d8bbwe");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("op.exe"), b"").unwrap();
        assert_eq!(find_in(Some(&local), Some(&programs)), Some(shared.join("op.exe")));
        let _ = std::fs::remove_dir_all(&local);
        let _ = std::fs::remove_dir_all(&programs);
    }

    #[test]
    fn op_gets_none_of_its_own_variables_from_claudedo() {
        let mut command = Command::new("op.exe");
        let present = ["PATH", "OP_SERVICE_ACCOUNT_TOKEN", "OP_CONNECT_TOKEN", "op_session_abc", "OP_ACCOUNT", "TEMP"].map(OsString::from);
        scrub(&mut command, present.into_iter());
        let set: Vec<(String, Option<String>)> = command.get_envs().map(|(name, value)| (name.to_string_lossy().to_uppercase(), value.map(|v| v.to_string_lossy().into_owned()))).collect();
        for gone in ["OP_SERVICE_ACCOUNT_TOKEN", "OP_CONNECT_TOKEN", "OP_SESSION_ABC", "OP_ACCOUNT"] {
            assert!(set.contains(&(gone.to_string(), None)), "{gone} should be left out");
        }
        assert!(set.contains(&("OP_BIOMETRIC_UNLOCK_ENABLED".to_string(), Some("true".to_string()))));
        assert!(!set.iter().any(|(name, _)| name == "PATH" || name == "TEMP"));
    }

    #[test]
    fn what_op_complains_of_becomes_a_kind_and_nothing_more() {
        assert_eq!(trouble_of("[ERROR] 2026/12/12 authorization prompt dismissed, please try again"), Trouble::Dismissed);
        assert_eq!(trouble_of("[ERROR] \"abc\" isn't an item. Specify the item with its UUID, name, or domain."), Trouble::Gone);
        assert_eq!(trouble_of("[ERROR] error initializing client: connecting to desktop app: write: The pipe is being closed."), Trouble::Busy);
        assert_eq!(trouble_of("[ERROR] You are not currently signed in. Please run `op signin --help` for instructions"), Trouble::NotLinked);
        assert_eq!(trouble_of("[ERROR] no accounts configured for use with 1Password CLI"), Trouble::NotLinked);
        assert_eq!(trouble_of("something new"), Trouble::Other);
        // none of the sentences repeats what op.exe said
        for kind in [Trouble::NoCli, Trouble::NoStart, Trouble::Unsigned, Trouble::Stopped, Trouble::TooLong, Trouble::Dismissed, Trouble::NotLinked, Trouble::Busy, Trouble::Gone, Trouble::Odd, Trouble::Other] {
            assert!(!kind.said().is_empty() && !kind.for_window().is_empty() && !kind.for_claude().is_empty());
            assert!(!kind.for_claude().contains("[ERROR]"));
            assert!(kind == Trouble::Stopped || kind.for_claude().starts_with("Nothing was typed"));
        }
    }

    #[test]
    fn accounts_are_read_by_their_number() {
        let json = br#"[{"url":"work.1password.eu","email":"me@work.example","user_uuid":"U1","account_uuid":"ACCOUNT1","shorthand":"work"},{"url":"x","email":"y","account_uuid":"bad id!"}]"#;
        assert_eq!(read_accounts(json), Ok(vec![Account { id: "ACCOUNT1".into(), email: "me@work.example".into(), url: "work.1password.eu".into() }]));
        assert_eq!(read_accounts(b"[]"), Ok(Vec::new()));
        assert_eq!(read_accounts(b"not json"), Err(Trouble::Odd));
    }

    #[test]
    fn a_list_of_logins_keeps_the_user_name_out_of_sight() {
        let json = br#"[
            {"id":"abc123","title":"vCenter","version":3,"vault":{"id":"v1","name":"Infra"},"category":"LOGIN","additional_information":"admin@vsphere.local","urls":[{"primary":true,"href":"https://vcenter"}]},
            {"id":"def456","title":"TopNotes","vault":{"id":"v2","name":"Private"},"category":"LOGIN","additional_information":"jan"},
            {"id":"../x","title":"odd","vault":{"id":"v1","name":"Infra"}},
            {"id":"ghi789","title":"no vault"}
        ]"#;
        let items = read_items(json).unwrap();
        assert_eq!(items, vec![
            Item { id: "abc123".into(), title: "vCenter".into(), vault_id: "v1".into(), vault_name: "Infra".into(), password_only: false, host: "vcenter".into(), tags: String::new(), user: "admin@vsphere.local".into() },
            Item { id: "def456".into(), title: "TopNotes".into(), vault_id: "v2".into(), vault_name: "Private".into(), password_only: false, host: String::new(), tags: String::new(), user: "jan".into() },
        ]);
        assert!(!format!("{items:?}").contains("admin@") && !format!("{items:?}").contains("jan"));
        assert_eq!(count(&items).logins, 2);
        assert_eq!(count(&items).vaults, 2);
    }

    #[test]
    fn a_password_a_server_and_a_database_are_logins_too() {
        // since 0.4.8: the user keeps the logins of servers in these kinds as well
        assert_eq!(CATEGORIES.to_uppercase().split(',').collect::<Vec<_>>(), KINDS.to_vec());
        let json = br#"[
            {"id":"p1","title":"XY Hosting","vault":{"id":"v9","name":"xyhosting"},"category":"PASSWORD"},
            {"id":"s1","title":"srv4242","vault":{"id":"v9","name":"xyhosting"},"category":"SERVER","additional_information":"Administrator"},
            {"id":"d1","title":"sql01","vault":{"id":"v1","name":"Infra"},"category":"DATABASE"},
            {"id":"l1","title":"vCenter","vault":{"id":"v1","name":"Infra"},"category":"login"},
            {"id":"n1","title":"notes","vault":{"id":"v1","name":"Infra"},"category":"SECURE_NOTE"},
            {"id":"c1","title":"card","vault":{"id":"v1","name":"Infra"},"category":"CREDIT_CARD"},
            {"id":"k1","title":"key","vault":{"id":"v1","name":"Infra"},"category":"SSH_KEY"},
            {"id":"x1","title":"no kind","vault":{"id":"v1","name":"Infra"}}
        ]"#;
        let items = read_items(json).unwrap();
        let kept: Vec<(&str, bool)> = items.iter().map(|one| (one.id.as_str(), one.password_only)).collect();
        assert_eq!(kept, vec![("p1", true), ("s1", false), ("d1", false), ("l1", false)]);
        assert!(!format!("{items:?}").contains("Administrator"));
        // Claude reads where each one is, and which has no user name
        let named = name_all(&items, &[], &link());
        let line = |name: &str| find(&named, name).unwrap().line();
        assert_eq!(line("XY Hosting"), "\"XY Hosting\" (1Password vault xyhosting, password only)");
        assert_eq!(line("srv4242"), "\"srv4242\" (1Password vault xyhosting)");
        // and the window marks it
        let rows = rows(&items, &[], &link());
        assert!(rows.iter().find(|row| row.id == "p1").is_some_and(|row| row.password_only));
        assert!(rows.iter().find(|row| row.id == "s1").is_some_and(|row| !row.password_only));
    }

    #[test]
    fn a_rule_of_its_own_goes_with_the_vault_in_the_line() {
        let items = vec![item("a1", "jump host", "Infra")];
        let mut link = link();
        link.rules.insert("a1".into(), Exception { off: false, only_in: "mstsc.exe".into(), title_has: "jump".into(), enter: false });
        let named = name_all(&items, &[], &link);
        assert_eq!(named[0].line(), "\"jump host\" (1Password vault Infra, only in mstsc.exe, only in a window with \"jump\" in its title)");
    }

    #[test]
    fn the_web_address_and_the_tags_go_along_for_a_search() {
        // since 0.4.9: only the name of the computer, never a path, a query or a name before an @
        assert_eq!(host_of("https://Portal.Example.nl:8443/login?user=jan#top"), "portal.example.nl");
        assert_eq!(host_of("admin:secret@srv4242.xyhosting.nl/x"), "srv4242.xyhosting.nl");
        assert_eq!(host_of("rdp://10.1.2.3"), "10.1.2.3");
        assert_eq!(host_of("vcenter"), "vcenter");
        for none in ["", "   ", "https://", "https://exa mple.nl", "javascript:alert(1)", "file:///C:/x"] {
            assert_eq!(host_of(none), "", "{none}");
        }
        assert_eq!(tags_of(&["group-a".into(), " ".into(), "prod \"x\"".into()]), "group-a prod x");
        let json = br#"[
            {"id":"m1","title":"Mail admin","vault":{"id":"v1","name":"Infra"},"category":"LOGIN","tags":["group-a"],
             "urls":[{"href":"https://old.example.nl"},{"primary":true,"href":"https://portal.example.nl/admin"}]},
            {"id":"m2","title":"No address","vault":{"id":"v1","name":"Infra"},"category":"LOGIN","urls":[{"href":"https://first.example.nl"}]}
        ]"#;
        let items = read_items(json).unwrap();
        assert_eq!((items[0].host.as_str(), items[0].tags.as_str()), ("portal.example.nl", "group-a"));
        assert_eq!(items[1].host, "first.example.nl");
        // Claude reads the address with the name; the tags only go to the search
        let named = name_all(&items, &[], &link());
        assert_eq!(named[0].line(), "\"Mail admin\" (1Password vault Infra, portal.example.nl)");
        assert_eq!(named[0].keys(), "1password Infra portal.example.nl group-a");
    }

    #[test]
    fn the_user_name_goes_to_the_search_and_not_to_claude() {
        // since 0.4.10: what the list shows under the name, the user name of a login
        let json = br#"[
            {"id":"p1","title":"prxy","vault":{"id":"v1","name":"Infra"},"category":"LOGIN","additional_information":"XYHOSTING\\jan.jansen\n"},
            {"id":"p2","title":"Bare","vault":{"id":"v1","name":"Infra"},"category":"LOGIN"}
        ]"#;
        let items = read_items(json).unwrap();
        assert_eq!((items[0].user.as_str(), items[1].user.as_str()), ("XYHOSTING\\jan.jansen", ""));
        assert_eq!(user_of(&"x".repeat(300)).len(), 100);
        let named = name_all(&items, &[], &link());
        let prxy = find(&named, "prxy").unwrap();
        assert!(!prxy.line().contains("jan") && !prxy.keys().contains("jan"), "{}", prxy.line());
        assert_eq!(prxy.user(), "XYHOSTING\\jan.jansen");
        assert!(!format!("{items:?}").contains("jan") && format!("{items:?}").contains("(20 characters)"));
    }

    #[test]
    fn a_link_made_before_0_4_11_still_opens() {
        // it holds the switch of the field check that is gone: that is not read, the rest is
        let old = r#"{"account":"ACC1","email":"me@work","check":true,"enter":true,"rules":{"a1":{"off":false,"onlyIn":"mstsc.exe","titleHas":"jump","check":false,"enter":false}}}"#;
        let link: Link = serde_json::from_str(old).unwrap();
        assert_eq!((link.account.as_str(), link.enter), ("ACC1", true));
        assert_eq!(link.rules["a1"], Exception { off: false, only_in: "mstsc.exe".into(), title_has: "jump".into(), enter: false });
        // and what is written again has no word of it
        assert!(!serde_json::to_string(&link).unwrap().contains("check"));
    }

    #[test]
    fn only_numbers_go_on_op_s_command_line() {
        assert!(is_id("ylmw4dc2pvdz6wuofbzh5ivuqu") && is_id("ACCOUNT1"));
        for bad in ["", "a b", "x;y", "op://v/i", "--reveal", "é", &"a".repeat(65)] {
            assert!(!is_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_title_becomes_a_name_claude_can_ask_for() {
        assert_eq!(tidy("  lab   \"jump\" host\n"), "lab jump host");
        assert_eq!(tidy(""), "1Password login");
        assert_eq!(tidy("\"\""), "1Password login");
        assert_eq!(tidy(&"x".repeat(50)).chars().count(), 40);
    }

    #[test]
    fn every_login_gets_a_name_of_its_own() {
        let items = vec![item("a1", "vCenter", "Infra"), item("a2", "vCenter", "Lab"), item("a3", "topnotes", "Private"), item("a4", "mail", "Private"), item("a5", "Mail", "Private")];
        let named = name_all(&items, &["TopNotes".to_string()], &link());
        let names: Vec<&str> = named.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, vec!["mail (Private)", "Mail (Private) 2", "topnotes (1Password)", "vCenter (Infra)", "vCenter (Lab)"]);
        // asked for the way Claude may write it
        assert_eq!(find(&named, "  VCENTER   (lab) ").map(|one| one.item.id.as_str()), Some("a2"));
        assert_eq!(find(&named, "TopNotes"), None);
        // the rules of the account count for every login without its own
        assert!(named.iter().all(|one| one.enter && one.only_in.is_empty()));
    }

    #[test]
    fn a_login_set_apart_has_its_own_rules_or_is_not_there_for_claude() {
        let items = vec![item("a1", "jump host", "Infra"), item("a2", "bank", "Private"), item("a3", "wiki", "Infra")];
        let mut link = link();
        link.rules.insert("a1".into(), Exception { off: false, only_in: "mstsc.exe".into(), title_has: "jump".into(), enter: false });
        link.rules.insert("a2".into(), Exception { off: true, ..Exception::default() });
        let named = name_all(&items, &[], &link);
        assert_eq!(named.len(), 2);
        let jump = find(&named, "jump host").unwrap();
        assert_eq!((jump.only_in.as_str(), jump.title_has.as_str(), jump.enter), ("mstsc.exe", "jump", false));
        assert!(find(&named, "bank").is_none());
        // the window still lists it, marked
        let rows = rows(&items, &[], &link);
        assert_eq!(rows.len(), 3);
        let bank = rows.iter().find(|row| row.id == "a2").unwrap();
        assert!(bank.off && bank.own);
        assert!(rows.iter().find(|row| row.id == "a3").is_some_and(|row| !row.own && !row.off));
    }

    #[test]
    fn a_field_is_typed_without_its_line_break_and_never_with_a_key_in_it() {
        let mut good = Opened(b"p@ss w0rd!\r\n".to_vec());
        assert_eq!(typable(&mut good), Ok("p@ss w0rd!"));
        assert_eq!(typable(&mut Opened(Vec::new())), Err(Trouble::Gone));
        assert_eq!(typable(&mut Opened(b"line\nbreak".to_vec())), Err(Trouble::Gone));
        assert_eq!(typable(&mut Opened(vec![0xff, 0xfe])), Err(Trouble::Odd));
    }

    #[test]
    fn what_op_prints_is_read_into_memory_of_a_fixed_size() {
        let read = read_capped(Some(&b"secret"[..]), 64).unwrap();
        assert_eq!(read.0, b"secret");
        assert_eq!(read_capped(Some(&b"0123456789"[..]), 4).err(), Some(Trouble::Odd));
        assert_eq!(read_capped(Some(&b"0123"[..]), 4).err(), Some(Trouble::Odd));
        assert_eq!(read_capped(None::<&[u8]>, 4).err(), Some(Trouble::Odd));
    }

    #[test]
    fn claude_hears_why_the_logins_of_1password_are_missing() {
        let said = left_out(Trouble::Dismissed);
        assert!(said.contains("did not approve") && said.contains("do not open 1Password yourself"));
    }
}
