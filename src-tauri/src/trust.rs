//! What ClaudeDo makes sure of before it starts anything, since 0.5.1.
//!
//! Four things, all about files and settings of this PC, none about the
//! screen or the keyboard:
//!   - the environment this program was started with. A few variables make
//!     the window (WebView2) or Node.js load code, open a port or run from
//!     another place, for whoever set them. They are taken out of this
//!     program's own environment before anything else happens
//!     (`clean_start`), so the window, Node.js and everything they start
//!     never see them. A program of this user can set such a variable for
//!     good (HKCU\Environment), and without this it would count from the next
//!     sign-in on. One that the PC itself sets for every user stays as the
//!     PC has it: that is an administrator's doing
//!   - where Windows is. Windows itself is asked (`system_dir`,
//!     `windows_dir`): the variables SystemRoot and windir can be set by any
//!     program of this user, and ClaudeDo no longer goes by them
//!   - who signed a program ClaudeDo is about to start (`signed_by`).
//!     Node.js, Claude Code and the 1Password command line tool are signed by
//!     their makers. A file with another signature, or none, is not started.
//!     Windows does the checking (WinVerifyTrust), without a window and
//!     without fetching anything. For Node.js and Claude Code the answer is
//!     kept for as long as the file keeps its size and its date; the
//!     1Password tool, which fetches the logins, is checked before every
//!     start and held against change from that check until it runs
//!   - whether a file of ClaudeDo's own still reads as the one this program
//!     was built with (`file_is`)
//!
//! What this does not do: it makes no folder safe that this user can write
//! in. Whoever can replace ClaudeDo's own program file is past every check in
//! it. That is what installing for the whole PC is for.

use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW};

// ---------------------------------------------------------------- the environment

/// Does a variable of this name make the window or Node.js load code, open a
/// port for a debugger or run from another place, for whoever set it?
///   - WEBVIEW2_...: the window's own browser takes extra arguments, another
///     program folder, another data folder or a debugger's pipe from these
///   - NODE_OPTIONS, NODE_PATH and the two below them: Node.js loads a script
///     before the helper begins, opens a debug port or looks for modules
///     elsewhere
///   - BUN_...: the same for Claude Code, which is built on Bun
///
/// A proxy and a certificate file of the network stay: a network may need
/// them, and they load no code.
pub fn unwanted(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("WEBVIEW2_") || name.starts_with("BUN_INSPECT") || matches!(name.as_str(), "NODE_OPTIONS" | "NODE_PATH" | "NODE_REPL_EXTERNAL_MODULE" | "NODE_COMPILE_CACHE" | "BUN_OPTIONS" | "BUN_BE_BUN")
}

/// What one variable becomes.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Set(String),
    Remove,
}

/// What a variable becomes that only an administrator should decide: what the
/// PC itself sets for every user, and nothing when the PC does not set it.
/// None: it already is as the PC has it.
fn as_the_pc_has_it(machine: &[(String, String)], name: &str, value: &str) -> Option<Change> {
    match machine.iter().find(|(theirs, _)| theirs.eq_ignore_ascii_case(name)) {
        Some((_, held)) if held == value => None,
        Some((_, held)) => Some(Change::Set(held.clone())),
        None => Some(Change::Remove),
    }
}

/// What changes in this program's own environment at its start: an `unwanted`
/// variable goes, or becomes what the PC itself sets for every user when the
/// PC sets it (that is an administrator's doing, and it stays).
/// `machine`: what the PC sets for every user; None when Windows did not say,
/// and then every unwanted one goes: ClaudeDo works without them.
pub fn to_clean(own: &[(String, String)], machine: Option<&[(String, String)]>) -> Vec<(String, Change)> {
    own.iter()
        .filter(|(name, _)| unwanted(name))
        .filter_map(|(name, value)| match machine {
            Some(machine) => as_the_pc_has_it(machine, name, value).map(|change| (name.clone(), change)),
            None => Some((name.clone(), Change::Remove)),
        })
        .collect()
}

fn own_env() -> Vec<(String, String)> {
    std::env::vars_os().map(|(name, value)| (name.to_string_lossy().into_owned(), value.to_string_lossy().into_owned())).collect()
}

/// Do that to this program's own environment. Called first thing in `main`,
/// before a second thread exists and before the window is made. Gives back
/// the names it changed, for the log: names only, never what they held.
pub fn clean_start() -> Vec<String> {
    let changes = to_clean(&own_env(), machine_env().as_deref());
    for (name, change) in &changes {
        match change {
            Change::Set(value) => std::env::set_var(name, value),
            Change::Remove => std::env::remove_var(name),
        }
    }
    changes.into_iter().map(|(name, _)| name).collect()
}

/// Does a variable of this name make Windows PowerShell, or the .NET
/// Framework it runs on, load code of whoever set it? A profiler (COR_...),
/// a setting of the runtime itself (COMPlus_...) and a manager for the whole
/// program (APPDOMAIN_MANAGER_...).
pub fn loads_code(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("COR_") || name.starts_with("COMPLUS_") || name.starts_with("APPDOMAIN_MANAGER_")
}

/// What the process that presses keys (keys.rs) gets that differs from this
/// program's own environment. That process is handed the logins, so nothing a
/// program of this user can set decides what it loads:
///   - PSModulePath is the module folder of Windows itself. Windows
///     PowerShell loads its own commands from a module the first time one is
///     used, and by itself it looks in the user's Documents first
///   - SystemRoot and windir are where Windows really is
///   - a variable that loads code into the .NET Framework (`loads_code`) is
///     as the PC itself sets it for every user: an administrator's profiler
///     stays, and one that only this user's settings hold is left out
///
/// `own`: this program's environment. `machine`: what the PC sets for every
/// user (`machine_env`); None when Windows did not say, and then none of
/// those variables is touched, because ClaudeDo cannot tell whose it is and
/// must never take away what an administrator watches this PC with.
pub fn for_typing(own: &[(String, String)], machine: Option<&[(String, String)]>, system: &Path, windows: &Path) -> Vec<(String, Change)> {
    let mut changes = vec![
        ("PSModulePath".to_string(), Change::Set(modules_in(system).to_string_lossy().into_owned())),
        ("SystemRoot".to_string(), Change::Set(windows.to_string_lossy().into_owned())),
        ("windir".to_string(), Change::Set(windows.to_string_lossy().into_owned())),
    ];
    if let Some(machine) = machine {
        changes.extend(own.iter().filter(|(name, _)| loads_code(name)).filter_map(|(name, value)| as_the_pc_has_it(machine, name, value).map(|change| (name.clone(), change))));
    }
    changes
}

/// The module folder of Windows PowerShell itself, under the system folder.
pub fn modules_in(system: &Path) -> PathBuf {
    system.join("WindowsPowerShell").join("v1.0").join("Modules")
}

/// Windows PowerShell itself, under the system folder.
pub fn powershell_in(system: &Path) -> PathBuf {
    system.join("WindowsPowerShell").join("v1.0").join("powershell.exe")
}

/// The longest environment ClaudeDo reads from Windows, in UTF-16 units.
const MOST_BLOCK: usize = 1 << 20;

/// Read "NAME=value" pairs out of a block as Windows hands it over: one text
/// after the other, each ended by a zero, the whole ended by an empty one.
/// A name may itself begin with "=" (Windows keeps the folder of each drive
/// that way), so the name ends at the first "=" after its first character.
fn pairs_in(block: &[u16]) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for entry in block.split(|unit| *unit == 0) {
        if entry.is_empty() {
            break;
        }
        let text = String::from_utf16_lossy(entry);
        if let Some(at) = text.char_indices().skip(1).find(|(_, c)| *c == '=').map(|(at, _)| at) {
            pairs.push((text[..at].to_string(), text[at + 1..].to_string()));
        }
    }
    pairs
}

/// The variables the PC itself sets for every user: the part of an
/// environment only an administrator can change. Windows is asked for it
/// (CreateEnvironmentBlock without a user). None: Windows did not say.
pub fn machine_env() -> Option<Vec<(String, String)>> {
    unsafe {
        let mut block: *mut c_void = std::ptr::null_mut();
        CreateEnvironmentBlock(&mut block, None, false).ok()?;
        if block.is_null() {
            return None;
        }
        // how long it is: up to the two zeros that end it, and never past the limit
        let start = block as *const u16;
        let mut length = 0usize;
        while length + 1 < MOST_BLOCK && !(*start.add(length) == 0 && *start.add(length + 1) == 0) {
            length += 1;
        }
        let pairs = pairs_in(std::slice::from_raw_parts(start, length + 1));
        let _ = DestroyEnvironmentBlock(block);
        Some(pairs)
    }
}

/// Everything `for_typing` says, for this PC as it is now.
pub fn typing_changes() -> Vec<(String, Change)> {
    for_typing(&own_env(), machine_env().as_deref(), &system_dir(), &windows_dir())
}

// ---------------------------------------------------------------- where Windows is

fn folder(ask: unsafe fn(Option<&mut [u16]>) -> u32, otherwise: &str) -> PathBuf {
    let mut name = [0u16; 512];
    let length = unsafe { ask(Some(&mut name)) } as usize;
    if length == 0 || length >= name.len() {
        return PathBuf::from(otherwise);
    }
    PathBuf::from(String::from_utf16_lossy(&name[..length]))
}

/// The system folder of Windows (C:\Windows\System32), as Windows itself says it.
pub fn system_dir() -> PathBuf {
    folder(GetSystemDirectoryW, "C:\\Windows\\System32")
}

/// The folder of Windows (C:\Windows), as Windows itself says it.
pub fn windows_dir() -> PathBuf {
    folder(GetSystemWindowsDirectoryW, "C:\\Windows")
}

/// The folder of programs only an administrator can write in (C:\Program
/// Files), as the PC itself has it. Not the variable ProgramFiles of this
/// program's own environment: any program of this user can set that one.
pub fn program_files() -> PathBuf {
    let by_the_pc = machine_env().and_then(|machine| machine.into_iter().find(|(name, _)| name.eq_ignore_ascii_case("ProgramFiles")).map(|(_, value)| PathBuf::from(value)));
    by_the_pc.filter(|dir| dir.is_absolute()).unwrap_or_else(|| {
        // the drive Windows is on
        let windows = windows_dir();
        windows.ancestors().last().map(|root| root.join("Program Files")).unwrap_or_else(|| PathBuf::from("C:\\Program Files"))
    })
}

// ---------------------------------------------------------------- a file as it was built in

/// Does this text read as the one this program was built with? Only the way
/// a line ends may differ, and a mark at the very start that says how the
/// text is stored.
pub fn same_text(on_disk: &str, built_in: &str) -> bool {
    let lines = |text: &str| text.replace("\r\n", "\n");
    lines(on_disk.trim_start_matches('\u{feff}')) == lines(built_in)
}

/// Is this file on disk still the one this program was built with?
pub fn file_is(path: &Path, built_in: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|on_disk| same_text(&on_disk, built_in))
}

/// A file held against change. For as long as this lives no program can
/// write in the file, put another in its place or take it away: Windows
/// refuses that while a reader has it open that does not share writing.
/// Reading it and running it stay possible.
pub struct Held(#[allow(dead_code)] std::fs::File);

/// Hold this file against change. None: it cannot be opened that way, for
/// one because another program is writing in it at this moment.
pub fn hold(path: &Path) -> Option<Held> {
    use std::os::windows::fs::OpenOptionsExt;
    /// Others may read the file while this has it open, and nothing more.
    const SHARE_READ: u32 = 1;
    std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(path).ok().map(Held)
}

// ---------------------------------------------------------------- who signed a program

/// The makers ClaudeDo starts a program of, as the name stands in their
/// signature. Compared without regard to capitals.
pub const NODE: [&str; 2] = ["OpenJS Foundation", "Node.js Foundation"];
pub const CLAUDE: [&str; 1] = ["Anthropic, PBC"];
pub const ONEPASSWORD: [&str; 2] = ["Agilebits", "AgileBits Inc."];

/// What Windows said of a file, for as long as the file keeps its size and date.
struct Seen {
    size: u64,
    date: Option<SystemTime>,
    signer: Result<String, String>,
}

static SEEN: Mutex<Option<HashMap<PathBuf, Seen>>> = Mutex::new(None);

/// The name in the signature of a file, when Windows says the signature is
/// good: it belongs to this very file, and its certificate leads back to one
/// Windows trusts. Revocation lists are not fetched: that would put a network
/// call before every start. An error is the end of a sentence about the file.
fn ask_windows(path: &Path) -> Result<String, String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut file = WINTRUST_FILE_INFO { cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(wide.as_ptr()), ..Default::default() };
        let mut data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..Default::default()
        };
        data.Anonymous.pFile = &mut file;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // no window of ClaudeDo's is given, and none is asked for (WTD_UI_NONE)
        let nobody = HWND(INVALID_HANDLE_VALUE.0);
        let verdict = WinVerifyTrust(nobody, &mut action, &mut data as *mut WINTRUST_DATA as *mut c_void);
        let name = if verdict == 0 { name_in(&data) } else { None };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(nobody, &mut action, &mut data as *mut WINTRUST_DATA as *mut c_void);
        match (verdict, name) {
            (0, Some(name)) => Ok(name),
            (0, None) => Err("has a signature ClaudeDo could not read the name of.".to_string()),
            // the number Windows gave, never anything of the file
            (code, _) => Err(format!("has no signature Windows accepts (0x{:08X}).", code as u32)),
        }
    }
}

/// The name of the first signer, out of what WinVerifyTrust kept of its work.
unsafe fn name_in(data: &WINTRUST_DATA) -> Option<String> {
    let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
    if provider.is_null() {
        return None;
    }
    let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
    if signer.is_null() {
        return None;
    }
    let certificate = WTHelperGetProvCertFromChain(signer, 0);
    if certificate.is_null() || (*certificate).pCert.is_null() {
        return None;
    }
    let mut name = [0u16; 256];
    // the length counts the zero that ends the text
    let length = CertGetNameStringW((*certificate).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name)) as usize;
    (length > 1 && length <= name.len()).then(|| String::from_utf16_lossy(&name[..length - 1]).trim().to_string()).filter(|name| !name.is_empty())
}

/// Who signed this file? Asked of Windows once, and again when the file has
/// another size or date. One file at a time: a second asker waits for the
/// first, so a large file is not checked twice at once.
pub fn signer(path: &Path) -> Result<String, String> {
    let facts = std::fs::metadata(path).map_err(|_| "cannot be read.".to_string())?;
    let (size, date) = (facts.len(), facts.modified().ok());
    let mut seen = SEEN.lock().unwrap_or_else(|broken| broken.into_inner());
    let seen = seen.get_or_insert_with(HashMap::new);
    if let Some(before) = seen.get(path) {
        if before.size == size && before.date == date && date.is_some() {
            return before.signer.clone();
        }
    }
    let signer = ask_windows(path);
    seen.insert(path.to_path_buf(), Seen { size, date, signer: signer.clone() });
    signer
}

/// Who signed this file, asked of Windows at this very moment: nothing that
/// was kept from an earlier look counts.
pub fn signer_now(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err("cannot be read.".to_string());
    }
    ask_windows(path)
}

/// Is this name one of these makers?
pub fn is_one_of(name: &str, makers: &[&str]) -> bool {
    makers.iter().any(|maker| maker.eq_ignore_ascii_case(name.trim()))
}

fn judged(signer: Result<String, String>, path: &Path, makers: &[&str], what: &str) -> Result<(), String> {
    match signer {
        Ok(name) if is_one_of(&name, makers) => Ok(()),
        Ok(name) => Err(format!("ClaudeDo does not start {what}: {} is signed by {name}, not by {}.", path.display(), makers[0])),
        Err(why) => Err(format!("ClaudeDo does not start {what}: {} {why}", path.display())),
    }
}

/// May ClaudeDo start this program: is it signed by one of these makers?
/// `what`: the program in a few words, for the sentence that says no.
pub fn signed_by(path: &Path, makers: &[&str], what: &str) -> Result<(), String> {
    judged(signer(path), path, makers, what)
}

/// The same, asked of Windows at this very moment (`signer_now`). For the
/// program that fetches a login: it is looked at before every start.
pub fn signed_by_now(path: &Path, makers: &[&str], what: &str) -> Result<(), String> {
    judged(signer_now(path), path, makers, what)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    #[test]
    fn what_loads_code_into_the_window_or_node_is_left_out() {
        for name in [
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "WEBVIEW2_USER_DATA_FOLDER",
            "WEBVIEW2_RELEASE_CHANNEL_PREFERENCE",
            "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
            "webview2_additional_browser_arguments",
            "NODE_OPTIONS",
            "node_options",
            "NODE_PATH",
            "NODE_REPL_EXTERNAL_MODULE",
            "NODE_COMPILE_CACHE",
            "BUN_OPTIONS",
            "BUN_BE_BUN",
            "BUN_INSPECT",
            "BUN_INSPECT_CONNECT_TO",
        ] {
            assert!(unwanted(name), "{name}");
        }
    }

    #[test]
    fn what_a_network_needs_and_everything_else_stays() {
        for name in ["PATH", "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "NODE_EXTRA_CA_CERTS", "NODE_ENV", "NODE", "NODEJS_HOME", "WEBVIEW", "USERPROFILE", "APPDATA", "TEMP", "BUN_INSTALL", "ANTHROPIC_API_KEY", "CLAUDE_CONFIG_DIR", ""] {
            assert!(!unwanted(name), "{name}");
        }
    }

    #[test]
    fn at_the_start_only_what_the_pc_does_not_set_itself_goes() {
        let own = [pair("NODE_OPTIONS", "--require C:\\Users\\someone\\x.js"), pair("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--remote-debugging-port=9222"), pair("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", "D:\\Runtime"), pair("PATH", "C:\\Windows")];
        // The PC sets two of them itself, an administrator's doing: the one
        // that is as the PC has it stays, and the one this user's settings
        // changed becomes what the PC has again.
        let machine = [pair("webview2_browser_executable_folder", "D:\\Runtime"), pair("NODE_OPTIONS", "--use-openssl-ca"), pair("PATH", "C:\\Windows")];
        assert_eq!(
            to_clean(&own, Some(&machine)),
            vec![("NODE_OPTIONS".to_string(), Change::Set("--use-openssl-ca".to_string())), ("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS".to_string(), Change::Remove)]
        );
        // Windows did not say what the PC sets: every one of them goes
        let blind = to_clean(&own, None);
        assert_eq!(blind.len(), 3);
        assert!(blind.iter().all(|(_, change)| *change == Change::Remove));
        // and an environment without them is left as it is
        assert!(to_clean(&[pair("PATH", "C:\\Windows"), pair("HTTPS_PROXY", "http://proxy:8080")], Some(&[])).is_empty());
    }

    #[test]
    fn a_profiler_of_the_net_framework_loads_code() {
        for name in ["COR_ENABLE_PROFILING", "COR_PROFILER", "COR_PROFILER_PATH", "COR_PROFILER_PATH_64", "cor_profiler", "COMPlus_Version", "COMPLUS_ETWENABLED", "APPDOMAIN_MANAGER_ASM", "APPDOMAIN_MANAGER_TYPE"] {
            assert!(loads_code(name), "{name}");
        }
        for name in ["CORE", "CORECLR_PROFILER", "DOTNET_ROOT", "PSModulePath", "__PSLockdownPolicy", "PATH", "COMPUTERNAME", "COMSPEC", "CommonProgramFiles"] {
            assert!(!loads_code(name), "{name}");
        }
    }

    const SYSTEM: &str = "C:\\Windows\\System32";
    const WINDOWS: &str = "C:\\Windows";

    fn changed(own: &[(String, String)], machine: Option<&[(String, String)]>) -> Vec<(String, Change)> {
        for_typing(own, machine, Path::new(SYSTEM), Path::new(WINDOWS))
    }

    #[test]
    fn the_typing_process_looks_for_modules_in_windows_own_folder_only() {
        let own = [pair("PSModulePath", "C:\\Users\\someone\\Documents\\WindowsPowerShell\\Modules;C:\\Program Files\\WindowsPowerShell\\Modules"), pair("SystemRoot", "C:\\Elsewhere"), pair("windir", "C:\\Elsewhere")];
        let changes = changed(&own, Some(&[]));
        assert!(changes.contains(&("PSModulePath".to_string(), Change::Set("C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\Modules".to_string()))));
        // and Windows is where Windows says it is, whatever the variables held
        assert!(changes.contains(&("SystemRoot".to_string(), Change::Set(WINDOWS.to_string()))));
        assert!(changes.contains(&("windir".to_string(), Change::Set(WINDOWS.to_string()))));
        assert_eq!(changes.len(), 3);
    }

    #[test]
    fn a_profiler_only_this_user_set_is_left_out() {
        let own = [pair("COR_ENABLE_PROFILING", "1"), pair("COR_PROFILER", "{11111111-2222-3333-4444-555555555555}"), pair("COR_PROFILER_PATH", "C:\\Users\\someone\\x.dll"), pair("PATH", "C:\\Windows")];
        let changes = changed(&own, Some(&[pair("PATH", "C:\\Windows")]));
        for name in ["COR_ENABLE_PROFILING", "COR_PROFILER", "COR_PROFILER_PATH"] {
            assert!(changes.contains(&(name.to_string(), Change::Remove)), "{name}");
        }
        assert!(!changes.iter().any(|(name, _)| name == "PATH"));
    }

    #[test]
    fn a_profiler_the_pc_itself_sets_stays() {
        // an administrator's doing: the same name with the same value in the PC's own settings
        let own = [pair("COR_ENABLE_PROFILING", "1"), pair("COR_PROFILER", "{AAAAAAAA-2222-3333-4444-555555555555}")];
        let machine = [pair("cor_enable_profiling", "1"), pair("COR_PROFILER", "{AAAAAAAA-2222-3333-4444-555555555555}")];
        assert_eq!(changed(&own, Some(&machine)).len(), 3);
        // where this user's settings put another one in its place, the PC's own comes back
        let other = [pair("COR_ENABLE_PROFILING", "1"), pair("COR_PROFILER", "{BBBBBBBB-2222-3333-4444-555555555555}")];
        assert!(changed(&own, Some(&other)).contains(&("COR_PROFILER".to_string(), Change::Set("{BBBBBBBB-2222-3333-4444-555555555555}".to_string()))));
    }

    #[test]
    fn without_the_pcs_own_settings_nothing_is_left_out() {
        // ClaudeDo cannot tell whose a variable is, so it takes away none
        let own = [pair("COR_ENABLE_PROFILING", "1"), pair("COR_PROFILER", "{11111111-2222-3333-4444-555555555555}")];
        let changes = changed(&own, None);
        assert_eq!(changes.len(), 3);
        assert!(!changes.iter().any(|(_, change)| *change == Change::Remove));
    }

    #[test]
    fn an_environment_is_read_pair_by_pair() {
        let text: Vec<u16> = "=C:=C:\\Work\0ALLUSERSPROFILE=C:\\ProgramData\0Path=C:\\Windows;C:\\Windows\\System32\0EMPTY=\0A=b=c\0\0AFTER=never\0".encode_utf16().collect();
        let pairs = pairs_in(&text);
        assert_eq!(pairs, vec![pair("=C:", "C:\\Work"), pair("ALLUSERSPROFILE", "C:\\ProgramData"), pair("Path", "C:\\Windows;C:\\Windows\\System32"), pair("EMPTY", ""), pair("A", "b=c")]);
        assert!(pairs_in(&[]).is_empty() && pairs_in(&[0, 0]).is_empty());
    }

    #[test]
    fn windows_says_where_it_is() {
        let system = system_dir();
        let windows = windows_dir();
        assert!(system.is_absolute() && system.is_dir(), "{}", system.display());
        assert!(windows.is_absolute() && windows.is_dir(), "{}", windows.display());
        assert!(system.starts_with(&windows));
        assert!(powershell_in(&system).ends_with("WindowsPowerShell/v1.0/powershell.exe") && modules_in(&system).ends_with("WindowsPowerShell/v1.0/Modules"));
    }

    #[test]
    fn the_pcs_own_settings_can_be_read() {
        let machine = machine_env().expect("Windows gave the environment of the PC");
        // every Windows sets these two for every user
        assert!(machine.iter().any(|(name, _)| name.eq_ignore_ascii_case("SystemRoot")));
        assert!(machine.iter().any(|(name, _)| name.eq_ignore_ascii_case("Path")));
    }

    #[test]
    fn a_maker_is_known_by_the_name_in_the_signature() {
        assert!(is_one_of("OpenJS Foundation", &NODE) && is_one_of("openjs foundation ", &NODE));
        assert!(is_one_of("Anthropic, PBC", &CLAUDE) && !is_one_of("Anthropic", &CLAUDE) && !is_one_of("Anthropic, PBC Ltd", &CLAUDE));
        assert!(is_one_of("Agilebits", &ONEPASSWORD) && is_one_of("AgileBits Inc.", &ONEPASSWORD) && !is_one_of("Agile", &ONEPASSWORD));
        assert!(!is_one_of("", &NODE) && !is_one_of("OpenJS Foundation", &CLAUDE));
    }

    #[test]
    fn a_file_without_a_signature_is_not_started() {
        let file = std::env::temp_dir().join(format!("claudedo-trust-{}.txt", std::process::id()));
        std::fs::write(&file, b"no program at all").unwrap();
        assert!(signer(&file).is_err());
        let said = signed_by(&file, &NODE, "Node.js").unwrap_err();
        assert!(said.starts_with("ClaudeDo does not start Node.js: ") && said.contains("has no signature Windows accepts"), "{said}");
        let _ = std::fs::remove_file(&file);
        // and a file that is not there is not started either
        assert!(signed_by(&file, &NODE, "Node.js").unwrap_err().contains("cannot be read"));
    }

    /// Node.js as it is installed on the PC this is built on, when it is: the
    /// very check a task makes before it starts the helper.
    #[test]
    fn node_as_installed_here_is_signed_by_its_maker() {
        let node = program_files().join("nodejs").join("node.exe");
        if !node.is_file() {
            return;
        }
        assert_eq!(signed_by(&node, &NODE, "Node.js"), Ok(()));
        // asked a second time, the answer comes from what was kept
        assert!(is_one_of(&signer(&node).unwrap(), &NODE));
        // and it is not taken for another maker's
        assert!(signed_by(&node, &CLAUDE, "Claude Code").unwrap_err().contains("not by Anthropic, PBC"));
    }

    /// Claude Code as it came with the SDK in ClaudeDo's engine folder, when
    /// it is there.
    #[test]
    fn claude_code_as_it_came_with_the_sdk_is_signed_by_its_maker() {
        let claude = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/node_modules/@anthropic-ai/claude-agent-sdk-win32-x64/claude.exe");
        if !claude.is_file() {
            return;
        }
        assert_eq!(signed_by(&claude, &CLAUDE, "Claude Code"), Ok(()));
    }

    #[test]
    fn the_folder_of_programs_is_the_pcs_own() {
        let programs = program_files();
        assert!(programs.is_absolute() && programs.is_dir(), "{}", programs.display());
        // on the drive Windows is on
        assert_eq!(programs.ancestors().last(), windows_dir().ancestors().last());
    }

    #[test]
    fn only_the_file_it_was_built_with_counts() {
        assert!(same_text("one\r\ntwo\r\n", "one\ntwo\n"));
        assert!(same_text("\u{feff}one\ntwo\n", "one\ntwo\n"));
        assert!(!same_text("one\ntwo\nthree\n", "one\ntwo\n"));
        assert!(!same_text("one\ntwo", "one\ntwo\n"));
        assert!(!same_text("", "one\n"));
        let file = std::env::temp_dir().join(format!("claudedo-trust-same-{}.txt", std::process::id()));
        std::fs::write(&file, "one\r\ntwo\r\n").unwrap();
        assert!(file_is(&file, "one\ntwo\n"));
        std::fs::write(&file, "one\r\ntwo\r\n// and a line more\r\n").unwrap();
        assert!(!file_is(&file, "one\ntwo\n"));
        let _ = std::fs::remove_file(&file);
        // a file that is not there is not the one either
        assert!(!file_is(&file, "one\ntwo\n"));
    }

    #[test]
    fn a_held_file_cannot_be_changed_or_replaced() {
        let dir = std::env::temp_dir().join(format!("claudedo-trust-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("program.bin");
        std::fs::write(&file, b"as it was").unwrap();
        let held = hold(&file).expect("the file can be held");
        // nobody writes in it, puts another in its place or takes it away
        assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err());
        assert!(std::fs::write(&file, b"another").is_err());
        assert!(std::fs::rename(&file, dir.join("aside.bin")).is_err());
        assert!(std::fs::remove_file(&file).is_err());
        // reading it stays possible
        assert_eq!(std::fs::read(&file).unwrap(), b"as it was");
        drop(held);
        // and once it is let go, it is a file like any other
        assert!(std::fs::write(&file, b"another").is_ok());
        // a file that is not there cannot be held
        assert!(hold(&dir.join("nothing.bin")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_look_at_this_very_moment_keeps_nothing() {
        let file = std::env::temp_dir().join(format!("claudedo-trust-now-{}.txt", std::process::id()));
        std::fs::write(&file, b"no program at all").unwrap();
        assert!(signer_now(&file).is_err());
        assert!(signed_by_now(&file, &ONEPASSWORD, "the 1Password CLI").unwrap_err().starts_with("ClaudeDo does not start the 1Password CLI: "));
        let _ = std::fs::remove_file(&file);
        assert!(signed_by_now(&file, &ONEPASSWORD, "the 1Password CLI").unwrap_err().contains("cannot be read"));
    }
}
