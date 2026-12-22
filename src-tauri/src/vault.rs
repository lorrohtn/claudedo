//! The vault: logins Claude can use without ever knowing them.
//!
//! A login is a name, a user name, a password and the place it may be typed
//! in. The name is what Claude gets to see and ask for. The whole login is
//! one sealed value in the vault file. It is opened in this program only for
//! a moment, and wiped right after: to show where it may be typed (in
//! ClaudeDo's window and in Claude's list), to change it, and to type its
//! user name or its password into the field that has the keyboard. For that
//! last moment the one text is handed to the one process that presses the
//! keys (keys.rs), in its environment: not on a command line and not in a
//! file. A user name or a password never goes to Claude, back to the
//! window's page, into a chat or into the log.
//!
//! The seal is Windows' own data protection (DPAPI), under the Windows
//! account of the user. Since 0.4.0 the user can put a vault password on top
//! of that. A key is worked out from it (PBKDF2 with HMAC-SHA256, by Windows'
//! own cryptography) and mixed into every seal. Asking Windows to open a
//! sealed login is then no longer enough: without the key it does not open,
//! and without the key no program can make a login that ClaudeDo accepts.
//! The password itself is kept nowhere. The key is in this program's memory
//! from the moment the user unlocks until ClaudeDo closes or the user locks
//! the vault, and Windows wraps it for this process while it lies unused.
//!
//! Where a login may be typed is part of what is sealed, so it cannot be
//! changed in the file: the program and the window it belongs to (field.rs),
//! and whether Enter is pressed right after the password. What the file says
//! beside the seal is only there to be shown while the vault is locked.
//!
//! On macOS the seal is ChaCha20-Poly1305 under a random key of 32 bytes
//! that is kept in the user's login Keychain (a generic password of service
//! "com.claudedo.app", account "vault-key"), made on first use. The mark is
//! the associated data, so a seal opens only with the same mark, as with
//! DPAPI's entropy. The vault password works the same on top of it (PBKDF2
//! by CommonCrypto). The key of an open vault is held XORed with a random
//! pad of this process while it lies unused.
//!
//! What this does not protect against, said plainly:
//!   - without a vault password, any program that runs as this Windows user
//!     can ask Windows to open a sealed login
//!   - a program that reads this program's memory while the vault is open
//!     and runs code inside it can get at the key
//!   - a password typed into a field that shows what is typed is on the
//!     screen, and so on Claude's next picture of the screen. ClaudeDo types
//!     a login where Claude put the keyboard and does not look at the field
//!     (the user's choice, 14-12-2026); Claude's rules tell it to click the
//!     password field first
//!   - a vault file that is deleted or overwritten is gone: nothing in it can
//!     be read by that, and nothing in it can be got back either
//!
//! Since 0.4.6 the vault can also hold a link to the user's 1Password
//! account (onepass.rs): one more seal, under the same key, with no user
//! name and no password in it. It says which account, and how its logins
//! may be typed. Its logins are told to Claude beside the vault's own, by
//! name, and fetched from 1Password at the moment one is typed. With the
//! vault locked, none of them can be used either.

use std::collections::BTreeMap;
#[cfg(windows)]
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{LocalFree, HLOCAL};
#[cfg(windows)]
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDeriveKeyPBKDF2, BCryptGenRandom, BCryptOpenAlgorithmProvider, CryptProtectData, CryptUnprotectData, BCRYPT_ALG_HANDLE, BCRYPT_ALG_HANDLE_HMAC_FLAG,
    BCRYPT_SHA256_ALGORITHM, BCRYPT_USE_SYSTEM_PREFERRED_RNG, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
#[cfg(all(windows, not(test)))]
use windows::Win32::Security::Cryptography::{CryptProtectMemory, CryptUnprotectMemory, CRYPTPROTECTMEMORY_SAME_PROCESS};

use crate::field::{self, No, Rule, Sight};
use crate::keys::{self, Typed};
use crate::log;
use crate::onepass;
use crate::store::{now_ms, read_json, write_json};

const STUCK: &str = "ClaudeDo's vault is in use. Try again.";
const UNREADABLE: &str = "The vault holds a login ClaudeDo cannot read. Delete that login and add it again.";
#[cfg(windows)]
const NOT_OPENED: &str = "This login does not open. It was sealed by another Windows account, on another PC or under another vault password: delete it and add it again.";
#[cfg(target_os = "macos")]
const NOT_OPENED: &str = "This login does not open. It was sealed by another Mac user account, on another Mac, under another vault password, or ClaudeDo's key in the login Keychain is gone: delete it and add it again.";
const CHANGED: &str = "This login was changed outside ClaudeDo, so ClaudeDo does not use it. Delete it and add it again.";
pub(crate) const LOCKED: &str = "The vault is locked. Unlock it with the vault password first.";
const GONE: &str = "That login is no longer in the vault.";
const NO_ROOM: &str = "The vault is full.";

pub(crate) const NOT_LINKED: &str = "1Password is not connected.";
#[cfg(windows)]
pub(crate) const LINK_BROKEN: &str = "The link with 1Password does not open. It was made under another Windows account, on another PC or under another vault password, or it was changed outside ClaudeDo. Disconnect 1Password and connect it again.";
#[cfg(target_os = "macos")]
pub(crate) const LINK_BROKEN: &str = "The link with 1Password does not open. It was made under another Mac user account, on another Mac or under another vault password, ClaudeDo's key in the login Keychain is gone, or it was changed outside ClaudeDo. Disconnect 1Password and connect it again.";

/// What Claude reads where the vault is locked.
pub(crate) const LOCKED_FOR_CLAUDE: &str = "The vault is locked. Only the user can unlock it, with the vault password, in ClaudeDo's own window; you cannot, and you do not try. Nothing was typed. Stop where the task needs a login, and say in your report that the vault has to be unlocked first.";
/// What Claude reads about a login ClaudeDo does not trust.
const NOT_FOR_CLAUDE: &str = "ClaudeDo does not use this login: it does not open, or it was changed outside ClaudeDo. Nothing was typed. Say in your report that the user has to delete this login in the vault and add it again.";

/// Mixed into the seals ClaudeDo made up to and including 0.3.7. It is no
/// secret: it only makes sure that a value sealed by ClaudeDo is opened by a
/// call that names ClaudeDo's vault.
const MARK: &[u8] = b"com.claudedo.app/vault/1";
/// Mixed into every seal since 0.4.0, with the key of the vault password
/// right behind it when there is one.
const MARK2: &[u8] = b"com.claudedo.app/vault/2";
/// Sealed with the key and kept in the vault file: a password is the right
/// one when its key opens this.
const CHECK: &[u8] = b"claudedo vault password check";
/// Mixed into the seal of the link with 1Password, with the key of the vault
/// password right behind it when there is one. A seal of a login does not
/// open as a link, nor the other way round.
const MARK_1P: &[u8] = b"com.claudedo.app/1password/1";
const MOST_LOGINS: usize = 200;
/// The most names Claude gets in one list. More: it is asked to search.
const MOST_TOLD: usize = 150;

/// How often the password goes through the hash on its way to the key. The
/// number says how much work one guess at the password costs: with this many
/// rounds a guess takes a few tenths of a second on this kind of PC.
const ROUNDS: u32 = if cfg!(test) { 1_000 } else { 600_000 };
/// A vault file that asks for more work than this was not written by ClaudeDo.
const MOST_ROUNDS: u32 = 10_000_000;
const SALT: usize = 16;
const KEY: usize = 32;
const SHORTEST_PASSWORD: usize = 8;
const LONGEST_PASSWORD: usize = 256;
/// A wrong vault password costs this much time, on top of the work of the key.
const WRONG: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 1000 });

/// How long the script waits between ClaudeDo's go and its first key. The
/// last look at the window comes before that go (keys.rs, `Gate`), so the
/// login follows it at once.
const HOLD_MS: u32 = 0;

// ---------------------------------------------------------------- what the vault file holds

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Login {
    id: String,
    name: String,
    /// Only in a login ClaudeDo 0.3 made: the user name and the password,
    /// each sealed apart under the Windows account alone, written as hex.
    #[serde(skip_serializing_if = "String::is_empty")]
    user: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    secret: String,
    /// The one program this login may be typed in, as a file name
    /// ("mstsc.exe"). Empty: any program.
    #[serde(skip_serializing_if = "String::is_empty")]
    only_in: String,
    /// What the title of the window has to hold. Empty: any window.
    #[serde(skip_serializing_if = "String::is_empty")]
    title_has: String,
    /// Enter is pressed right after the password.
    #[serde(skip_serializing_if = "is_false")]
    enter: bool,
    /// Since 0.4.0: the whole login in one seal, written as hex. This is
    /// what counts. The fields above repeat part of it, to be shown while
    /// the vault is locked.
    #[serde(skip_serializing_if = "String::is_empty")]
    sealed: String,
}

/// The vault password, as far as the file knows it: what the key is worked
/// out with, and a value only that key opens. Not the password, not the key.
#[derive(Clone, Serialize, Deserialize)]
struct Lock {
    salt: String,
    rounds: u32,
    check: String,
}

/// The linked 1Password account, as the vault file holds it: one seal. What
/// is in it is onepass::Link. Since 0.4.6.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Tied {
    sealed: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    #[serde(skip_serializing_if = "Option::is_none")]
    lock: Option<Lock>,
    logins: Vec<Login>,
    #[serde(skip_serializing_if = "Option::is_none")]
    onepassword: Option<Tied>,
}

/// When a login was last typed. Kept beside the vault file, not in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Used {
    /// How often its password was typed.
    pub times: u32,
    /// When that last happened, in milliseconds since 1970.
    pub last: u64,
    /// The program the window in front belonged to at that moment.
    pub program: String,
}

/// A login as the window and Claude get to see it: no user name, no password.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginHead {
    pub id: String,
    pub name: String,
    pub only_in: String,
    pub title_has: String,
    pub enter: bool,
    /// ClaudeDo does not use this login: it does not open, or it was changed
    /// outside ClaudeDo.
    pub broken: bool,
    pub used: Option<Used>,
}

/// How the vault stands, for the window.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub has_password: bool,
    /// Logins can be used and changed: there is no vault password, or the
    /// user has given it since ClaudeDo started.
    pub open: bool,
    pub logins: Vec<LoginHead>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The linked 1Password account. None: there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub one_password: Option<TieHead>,
}

/// The link with 1Password as the window gets to see it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TieHead {
    /// It can be read: the vault is open. With the vault locked only the
    /// fact that there is a link is shown.
    pub open: bool,
    /// It does not open, or it was changed outside ClaudeDo.
    pub broken: bool,
    pub email: String,
    /// The rule for every login of the account that has none of its own.
    pub enter: bool,
    /// How many logins have rules of their own, and how many of those Claude does not get.
    pub own: usize,
    pub off: usize,
}

/// The link with 1Password, for one piece of work.
pub enum Tie {
    /// There is none.
    None,
    /// The vault is locked.
    Shut,
    /// It does not open, or the vault file cannot be read.
    Broken,
    Open(onepass::Link),
}

/// One login as Claude is told of it: its name, and the words that say where
/// it may be typed.
pub struct Told {
    pub name: String,
    pub line: String,
    /// What a search looks in besides the name: for a login of 1Password the
    /// word 1Password, its vault (since 0.4.8), its web address and its tags
    /// (since 0.4.9). Empty for a login of ClaudeDo's own vault.
    pub keys: String,
    /// The user name a search also looks in, for a login of 1Password (since
    /// 0.4.10). Never in what Claude reads: Claude is told only that it matched.
    pub user: String,
}

/// A login the user adds.
pub struct NewLogin<'a> {
    pub name: &'a str,
    pub user: &'a str,
    pub secret: &'a str,
    pub only_in: &'a str,
    pub title_has: &'a str,
    pub enter: bool,
}

/// What the user changes about a login: where it may be typed, and its
/// password when a new one is given.
pub struct Change<'a> {
    pub only_in: &'a str,
    pub title_has: &'a str,
    pub enter: bool,
    pub secret: Option<&'a str>,
}

// ---------------------------------------------------------------- what may go into the vault

/// A name as the vault keeps it: one line, 1 to 40 characters, no quotes.
fn clean_name(name: &str) -> Result<String, String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let length = name.chars().count();
    if length == 0 {
        Err("Give the login a name.".into())
    } else if length > 40 {
        Err("Keep the name to 40 characters.".into())
    } else if name.chars().any(|c| c.is_control() || c == '"') {
        Err("A name cannot hold quotes.".into())
    } else {
        Ok(name)
    }
}

/// Can this be typed as it stands: at least one character, at most `most`,
/// and nothing that is a key instead of a character (Enter, Tab, Esc)?
pub(crate) fn typable(text: &str, most: usize) -> bool {
    let length = text.chars().count();
    (1..=most).contains(&length) && !text.chars().any(char::is_control)
}

fn clean_user(user: &str) -> Result<(), String> {
    if typable(user, 256) {
        Ok(())
    } else {
        Err("The user name is empty, too long, or holds something that is not a character.".into())
    }
}

fn clean_secret(secret: &str) -> Result<(), String> {
    if typable(secret, 1024) {
        Ok(())
    } else {
        Err("The password is empty, too long, or holds something that is not a character.".into())
    }
}

/// The program a login is tied to: nothing (any program) or a file name such
/// as "mstsc.exe". "mstsc" is read as "mstsc.exe".
pub(crate) fn clean_program(text: &str) -> Result<String, String> {
    let mut name = text.trim().to_lowercase();
    if name.is_empty() {
        return Ok(name);
    }
    #[cfg(windows)]
    {
        if !name.ends_with(".exe") {
            name.push_str(".exe");
        }
        let fine = name.len() > 4 && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b' '));
        if fine {
            Ok(name)
        } else {
            Err("Write the program as its file name, like mstsc.exe.".into())
        }
    }
    // macOS: the name of the application as the Mac shows it, such as
    // Google Chrome, the way guard.rs reads the window in front
    #[cfg(not(windows))]
    {
        if let Some(stem) = name.strip_suffix(".app") {
            name = stem.trim_end().to_string();
        }
        let fine = !name.is_empty() && name.chars().count() <= 64 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '&' | '+'));
        if fine {
            Ok(name)
        } else {
            Err("Write the program as the name of its application, like Google Chrome.".into())
        }
    }
}

/// What the title of the window has to hold: nothing (any window) or one
/// short piece of text, such as the name of a server.
pub(crate) fn clean_title(text: &str) -> Result<String, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 60 {
        Err("Keep the text of the window title to 60 characters.".into())
    } else if text.chars().any(char::is_control) {
        Err("The text of the window title holds something that is not a character.".into())
    } else {
        Ok(text)
    }
}

fn clean_password(password: &str) -> Result<(), String> {
    let length = password.chars().count();
    if length < SHORTEST_PASSWORD {
        Err(format!("Make the vault password at least {SHORTEST_PASSWORD} characters."))
    } else if length > LONGEST_PASSWORD {
        Err(format!("Keep the vault password to {LONGEST_PASSWORD} characters."))
    } else if password.chars().any(char::is_control) {
        Err("The vault password holds something that is not a character.".into())
    } else {
        Ok(())
    }
}

fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}

// ---------------------------------------------------------------- what is opened is wiped

fn wipe_bytes(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
}

/// Overwrite a text that held a password, before its memory is given back.
pub fn wipe(text: &mut String) {
    // nothing but zeroes is still text
    wipe_bytes(unsafe { text.as_bytes_mut() });
}

/// An opened value. Its memory is overwritten when it goes out of use.
/// Also what a field of a 1Password login is read into (onepass.rs).
pub(crate) struct Opened(pub(crate) Vec<u8>);

impl Drop for Opened {
    fn drop(&mut self) {
        wipe_bytes(&mut self.0);
    }
}

fn text(opened: &Opened) -> Result<&str, String> {
    std::str::from_utf8(&opened.0).map_err(|_| UNREADABLE.to_string())
}

// ---------------------------------------------------------------- the seal

#[cfg(windows)]
fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 }
}

/// Seal a value under the Windows account of the user, with `mark` mixed in:
/// only a call that gives the same mark opens it. Windows never shows a
/// window for it.
#[cfg(windows)]
fn windows_seal(plain: &[u8], mark: &[u8]) -> Result<String, String> {
    unsafe {
        let mut sealed = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&blob(plain), PCWSTR::null(), Some(&blob(mark)), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sealed).map_err(|e| format!("Windows could not seal the login: {e}"))?;
        if sealed.pbData.is_null() {
            return Err("Windows could not seal the login.".into());
        }
        let text = hex(std::slice::from_raw_parts(sealed.pbData, sealed.cbData as usize));
        LocalFree(Some(HLOCAL(sealed.pbData as *mut c_void)));
        Ok(text)
    }
}

#[cfg(windows)]
fn windows_open(sealed: &str, mark: &[u8]) -> Result<Opened, String> {
    let bytes = unhex(sealed).ok_or(UNREADABLE)?;
    unsafe {
        let mut plain = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&blob(&bytes), None, Some(&blob(mark)), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut plain).map_err(|_| NOT_OPENED.to_string())?;
        if plain.pbData.is_null() {
            return Err(UNREADABLE.into());
        }
        let opened = Opened(std::slice::from_raw_parts(plain.pbData, plain.cbData as usize).to_vec());
        // the copy Windows made is wiped before it is given back
        std::ptr::write_bytes(plain.pbData, 0, plain.cbData as usize);
        LocalFree(Some(HLOCAL(plain.pbData as *mut c_void)));
        Ok(opened)
    }
}

#[cfg(all(windows, not(test)))]
fn seal(plain: &[u8], mark: &[u8]) -> Result<String, String> {
    windows_seal(plain, mark)
}

#[cfg(all(windows, not(test)))]
fn open(sealed: &str, mark: &[u8]) -> Result<Opened, String> {
    windows_open(sealed, mark)
}

/// The seal on macOS: ChaCha20-Poly1305 under the key in the login
/// Keychain, with the mark as associated data.
#[cfg(target_os = "macos")]
mod keychain {
    // the tests seal with paper: only the seal under a given key is used there
    #![cfg_attr(test, allow(dead_code))]

    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
    use core_foundation::data::CFData;
    use security_framework::item::{ItemAddOptions, ItemAddValue, ItemClass};
    use security_framework::passwords::get_generic_password;

    use super::{hex, unhex, wipe_bytes, Opened, NOT_OPENED, UNREADABLE};

    const SERVICE: &str = "com.claudedo.app";
    const ACCOUNT: &str = "vault-key";
    const LENGTH: usize = 32;
    const NONCE: usize = 12;
    /// The Keychain's word for "there is no such item".
    const NOT_FOUND: i32 = -25300;
    /// The Keychain's word for "there is one already".
    const DUPLICATE: i32 = -25299;
    /// How long a no of the Keychain (the user clicked Deny, the Keychain
    /// stayed locked) stands before it is asked again: one look at the vault
    /// opens every login, and asks once, not once for every login.
    const ASK_AGAIN: Duration = Duration::from_secs(5);

    /// The key, once it was read in this process: the Keychain is asked once.
    static CACHED: Mutex<Option<[u8; LENGTH]>> = Mutex::new(None);
    /// The last no of the Keychain, and when it came.
    static REFUSED: Mutex<Option<(Instant, String)>> = Mutex::new(None);

    /// The key of the vault, from the login Keychain. Made there when there
    /// is none at all; never when the Keychain only said no, as that would
    /// put a new key over the one every seal was made with.
    fn master() -> Result<Opened, String> {
        let mut cached = CACHED.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(key) = cached.as_ref() {
            return Ok(Opened(key.to_vec()));
        }
        let mut refused = REFUSED.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some((_, why)) = refused.as_ref().filter(|(when, _)| when.elapsed() < ASK_AGAIN) {
            return Err(why.clone());
        }
        let found = match from_keychain() {
            Ok(found) => found,
            Err(why) => {
                *refused = Some((Instant::now(), why.clone()));
                return Err(why);
            }
        };
        *refused = None;
        let mut key = [0u8; LENGTH];
        key.copy_from_slice(&found.0);
        *cached = Some(key);
        wipe_bytes(&mut key);
        Ok(found)
    }

    fn from_keychain() -> Result<Opened, String> {
        const REFUSAL: &str = "The login Keychain did not give ClaudeDo its vault key, so no login opens for now. Nothing in the vault was changed: try again, and allow ClaudeDo when macOS asks for the Keychain";
        let found = match get_generic_password(SERVICE, ACCOUNT) {
            Ok(found) => Opened(found),
            Err(e) if e.code() == NOT_FOUND => {
                let mut fresh = Opened(vec![0u8; LENGTH]);
                super::random(&mut fresh.0)?;
                // only added, never written over: a key that is there by now
                // (made in the meantime) is the one that is used
                let added = ItemAddOptions::new(ItemAddValue::Data { class: ItemClass::generic_password(), data: CFData::from_buffer(&fresh.0) })
                    .set_service(SERVICE)
                    .set_account_name(ACCOUNT)
                    .add();
                match added {
                    Ok(()) => {}
                    Err(e) if e.code() == DUPLICATE => {}
                    Err(e) => return Err(format!("The login Keychain did not keep ClaudeDo's vault key ({e}). Nothing in the vault was changed.")),
                }
                drop(fresh);
                // what is there now is read back, instead of believing the write
                Opened(get_generic_password(SERVICE, ACCOUNT).map_err(|e| format!("{REFUSAL} ({e})."))?)
            }
            Err(e) => return Err(format!("{REFUSAL} ({e}).")),
        };
        if found.0.len() != LENGTH {
            return Err("ClaudeDo's vault key in the login Keychain is not one ClaudeDo made. Nothing was sealed or opened.".into());
        }
        Ok(found)
    }

    /// What the Keychain said when it last did not give the key, while that
    /// no still stands.
    pub(super) fn refused() -> Option<String> {
        let refused = REFUSED.lock().unwrap_or_else(|broken| broken.into_inner());
        refused.as_ref().filter(|(when, _)| when.elapsed() < ASK_AGAIN).map(|(_, why)| why.clone())
    }

    fn cipher(key: &Opened) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new(Key::from_slice(&key.0))
    }

    /// Seal a value under the key in the Keychain, with `mark` mixed in:
    /// only a call that gives the same mark opens it. Written as hex: the
    /// nonce, then what was sealed with its tag.
    pub(super) fn seal(plain: &[u8], mark: &[u8]) -> Result<String, String> {
        let key = master()?;
        let mut nonce = [0u8; NONCE];
        super::random(&mut nonce)?;
        let sealed = cipher(&key).encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: mark }).map_err(|_| "macOS could not seal the login.".to_string())?;
        let mut whole = nonce.to_vec();
        whole.extend_from_slice(&sealed);
        Ok(hex(&whole))
    }

    pub(super) fn open(sealed: &str, mark: &[u8]) -> Result<Opened, String> {
        let bytes = unhex(sealed).ok_or(UNREADABLE)?;
        if bytes.len() < NONCE + 16 {
            return Err(NOT_OPENED.into());
        }
        // a Keychain that said no is said as such: the login itself is not broken
        let key = master()?;
        let (nonce, body) = bytes.split_at(NONCE);
        cipher(&key).decrypt(Nonce::from_slice(nonce), Payload { msg: body, aad: mark }).map(Opened).map_err(|_| NOT_OPENED.to_string())
    }

    /// The same seal under a key that is given, for the tests: they never
    /// touch the Keychain.
    #[cfg(test)]
    pub(super) fn seal_with(key: &Opened, nonce: &[u8; NONCE], plain: &[u8], mark: &[u8]) -> Vec<u8> {
        let mut whole = nonce.to_vec();
        whole.extend(cipher(key).encrypt(Nonce::from_slice(nonce), Payload { msg: plain, aad: mark }).unwrap());
        whole
    }

    #[cfg(test)]
    pub(super) fn open_with(key: &Opened, whole: &[u8], mark: &[u8]) -> Option<Vec<u8>> {
        let (nonce, body) = whole.split_at(NONCE);
        cipher(key).decrypt(Nonce::from_slice(nonce), Payload { msg: body, aad: mark }).ok()
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn seal(plain: &[u8], mark: &[u8]) -> Result<String, String> {
    keychain::seal(plain, mark)
}

#[cfg(all(target_os = "macos", not(test)))]
fn open(sealed: &str, mark: &[u8]) -> Result<Opened, String> {
    keychain::open(sealed, mark)
}

/// Why no login opens right now, when the login Keychain did not give the
/// key: shown above the logins, so they are not taken for broken.
#[cfg(all(target_os = "macos", not(test)))]
fn keychain_refused() -> Option<String> {
    keychain::refused()
}

#[cfg(not(all(target_os = "macos", not(test))))]
fn keychain_refused() -> Option<String> {
    None
}

/// The tests do not call Windows' data protection. They seal with paper: it
/// hides the text and opens only with the same mark, which is all the vault
/// itself counts on. It protects nothing.
#[cfg(test)]
mod paper {
    fn fnv(parts: &[&[u8]]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in parts.iter().flat_map(|part| part.iter()) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    fn stream(mark: &[u8], length: usize) -> Vec<u8> {
        let mut state = fnv(&[b"stream", mark]) | 1;
        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect()
    }

    pub fn seal(plain: &[u8], mark: &[u8]) -> Vec<u8> {
        let mut sealed = fnv(&[mark, plain]).to_le_bytes().to_vec();
        sealed.extend(plain.iter().zip(stream(mark, plain.len())).map(|(byte, mask)| byte ^ mask));
        sealed
    }

    pub fn open(sealed: &[u8], mark: &[u8]) -> Option<Vec<u8>> {
        if sealed.len() < 8 {
            return None;
        }
        let (tag, body) = sealed.split_at(8);
        let plain: Vec<u8> = body.iter().zip(stream(mark, body.len())).map(|(byte, mask)| byte ^ mask).collect();
        (fnv(&[mark, &plain]).to_le_bytes() == tag).then_some(plain)
    }
}

#[cfg(test)]
fn seal(plain: &[u8], mark: &[u8]) -> Result<String, String> {
    Ok(hex(&paper::seal(plain, mark)))
}

#[cfg(test)]
fn open(sealed: &str, mark: &[u8]) -> Result<Opened, String> {
    let bytes = unhex(sealed).ok_or(UNREADABLE)?;
    paper::open(&bytes, mark).map(Opened).ok_or_else(|| NOT_OPENED.to_string())
}

/// Random numbers from Windows itself, for a mark that must not be guessed
/// (engine.rs, `new_mark`).
pub(crate) fn random_bytes(bytes: &mut [u8]) -> Result<(), String> {
    random(bytes)
}

/// Seal something of ClaudeDo's own that is no login: its record of what it
/// last saved (store.rs, since 0.5.1). Under the Windows account of the user,
/// like a login in a vault without a password; `mark` says what it is.
pub(crate) fn seal_own(plain: &[u8], mark: &[u8]) -> Result<String, String> {
    seal(plain, mark)
}

/// Open what `seal_own` sealed. None: it does not open under this account
/// and with this mark.
pub(crate) fn open_own(sealed: &str, mark: &[u8]) -> Option<Vec<u8>> {
    open(sealed, mark).ok().map(|opened| opened.0.clone())
}

/// What is mixed into a seal: the mark of this vault and, when the vault has
/// a password, its key.
fn mark2(key: Option<&Opened>) -> Opened {
    let mut mark = Vec::with_capacity(MARK2.len() + KEY);
    mark.extend_from_slice(MARK2);
    if let Some(key) = key {
        mark.extend_from_slice(&key.0);
    }
    Opened(mark)
}

/// What is mixed into the seal of the link with 1Password.
fn mark_1p(key: Option<&Opened>) -> Opened {
    let mut mark = Vec::with_capacity(MARK_1P.len() + KEY);
    mark.extend_from_slice(MARK_1P);
    if let Some(key) = key {
        mark.extend_from_slice(&key.0);
    }
    Opened(mark)
}

// ---------------------------------------------------------------- the link with 1Password

/// What a sealed link starts with: the way it is written.
const PACKED_LINK: &[u8; 4] = b"CDA1";

fn seal_link(link: &onepass::Link, key: Option<&Opened>) -> Result<Tied, String> {
    let mut packed = PACKED_LINK.to_vec();
    packed.extend(serde_json::to_vec(link).map_err(|_| UNREADABLE.to_string())?);
    Ok(Tied { sealed: seal(&packed, &mark_1p(key).0)? })
}

fn open_link(tied: &Tied, door: &Door) -> Result<onepass::Link, String> {
    let key = door.key()?;
    let opened = open(&tied.sealed, &mark_1p(key).0).map_err(|_| LINK_BROKEN.to_string())?;
    let body = opened.0.strip_prefix(PACKED_LINK.as_slice()).ok_or(LINK_BROKEN)?;
    let link: onepass::Link = serde_json::from_slice(body).map_err(|_| LINK_BROKEN.to_string())?;
    if !onepass::is_id(&link.account) || !link.rules.keys().all(|id| onepass::is_id(id)) {
        return Err(LINK_BROKEN.into());
    }
    Ok(link)
}

/// The link as the window gets to see it.
fn tie_head(tied: &Tied, door: &Door) -> TieHead {
    if matches!(door, Door::Shut) {
        return TieHead::default();
    }
    match open_link(tied, door) {
        Ok(link) => TieHead {
            open: true,
            broken: false,
            off: link.rules.values().filter(|rule| rule.off).count(),
            own: link.rules.len(),
            email: link.email,
            enter: link.enter,
        },
        Err(_) => TieHead { broken: true, ..TieHead::default() },
    }
}

// ---------------------------------------------------------------- the vault password

#[cfg(windows)]
fn random(bytes: &mut [u8]) -> Result<(), String> {
    unsafe { BCryptGenRandom(None, bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| format!("Windows gave no random numbers: {e}"))
}

/// The key a vault password stands for: PBKDF2 with HMAC-SHA256, worked out
/// by Windows' own cryptography. The same password, salt and number of
/// rounds give the same key on any PC.
#[cfg(windows)]
fn derive(password: &str, salt: &[u8], rounds: u32) -> Result<Opened, String> {
    const FAILED: &str = "Windows could not work out the key of the vault password";
    let mut key = Opened(vec![0u8; KEY]);
    unsafe {
        let mut hash = BCRYPT_ALG_HANDLE(std::ptr::null_mut());
        BCryptOpenAlgorithmProvider(&mut hash, BCRYPT_SHA256_ALGORITHM, PCWSTR::null(), BCRYPT_ALG_HANDLE_HMAC_FLAG).ok().map_err(|e| format!("{FAILED}: {e}"))?;
        let made = BCryptDeriveKeyPBKDF2(hash, Some(password.as_bytes()), Some(salt), u64::from(rounds), &mut key.0, 0);
        let _ = BCryptCloseAlgorithmProvider(hash, 0);
        made.ok().map_err(|e| format!("{FAILED}: {e}"))?;
    }
    Ok(key)
}

#[cfg(target_os = "macos")]
fn random(bytes: &mut [u8]) -> Result<(), String> {
    security_framework::random::SecRandom::default().copy_bytes(bytes).map_err(|e| format!("macOS gave no random numbers: {e}"))
}

/// The key a vault password stands for: PBKDF2 with HMAC-SHA256, worked out
/// by CommonCrypto, which is part of macOS. The same password, salt and
/// number of rounds give the same key as on Windows.
#[cfg(target_os = "macos")]
fn derive(password: &str, salt: &[u8], rounds: u32) -> Result<Opened, String> {
    const PBKDF2: u32 = 2; // kCCPBKDF2
    const HMAC_SHA256: u32 = 3; // kCCPRFHmacAlgSHA256
    extern "C" {
        fn CCKeyDerivationPBKDF(
            algorithm: u32,
            password: *const u8,
            password_len: usize,
            salt: *const u8,
            salt_len: usize,
            prf: u32,
            rounds: u32,
            derived: *mut u8,
            derived_len: usize,
        ) -> i32;
    }
    let mut key = Opened(vec![0u8; KEY]);
    let made = unsafe { CCKeyDerivationPBKDF(PBKDF2, password.as_ptr(), password.len(), salt.as_ptr(), salt.len(), HMAC_SHA256, rounds, key.0.as_mut_ptr(), key.0.len()) };
    if made != 0 {
        return Err(format!("macOS could not work out the key of the vault password (error {made})"));
    }
    Ok(key)
}

/// A new vault password: what goes into the file for it, and its key.
fn new_lock(password: &str) -> Result<(Lock, Opened), String> {
    let mut salt = [0u8; SALT];
    random(&mut salt)?;
    let key = derive(password, &salt, ROUNDS)?;
    let check = seal(CHECK, &mark2(Some(&key)).0)?;
    Ok((Lock { salt: hex(&salt), rounds: ROUNDS, check }, key))
}

/// The key of this password, when it is the password the file was locked
/// with. None: it is not.
fn key_of(lock: &Lock, password: &str) -> Result<Option<Opened>, String> {
    const NOT_OURS: &str = "The vault file does not say how its password is checked, so it was not written by ClaudeDo. Empty the vault to start again.";
    let salt = unhex(&lock.salt).filter(|salt| !salt.is_empty()).ok_or(NOT_OURS)?;
    if lock.rounds == 0 || lock.rounds > MOST_ROUNDS {
        return Err(NOT_OURS.into());
    }
    let key = derive(password, &salt, lock.rounds)?;
    let right = match open(&lock.check, &mark2(Some(&key)).0) {
        Ok(opened) => opened.0 == CHECK,
        Err(why) if why == NOT_OPENED || why == UNREADABLE => false,
        // the Keychain said no (macOS): that says nothing about the password
        Err(why) => return Err(why),
    };
    Ok(right.then_some(key))
}

/// Have Windows wrap the key for this process alone, in place, for as long
/// as it lies unused. False: Windows did not, and the key stays as it is.
#[cfg(all(windows, not(test)))]
fn wrap(key: &mut [u8]) -> bool {
    unsafe { CryptProtectMemory(key.as_mut_ptr() as *mut c_void, key.len() as u32, CRYPTPROTECTMEMORY_SAME_PROCESS).is_ok() }
}

#[cfg(all(windows, not(test)))]
fn unwrap(key: &mut [u8]) -> bool {
    unsafe { CryptUnprotectMemory(key.as_mut_ptr() as *mut c_void, key.len() as u32, CRYPTPROTECTMEMORY_SAME_PROCESS).is_ok() }
}

/// macOS has no CryptProtectMemory: the key is XORed with a pad of random
/// bytes made once in this process, so it does not lie in memory as itself.
#[cfg(all(target_os = "macos", not(test)))]
fn pad() -> Option<&'static [u8; KEY]> {
    static PAD: std::sync::OnceLock<Option<[u8; KEY]>> = std::sync::OnceLock::new();
    PAD.get_or_init(|| {
        let mut pad = [0u8; KEY];
        random(&mut pad).ok().map(|_| pad)
    })
    .as_ref()
}

#[cfg(all(target_os = "macos", not(test)))]
fn wrap(key: &mut [u8]) -> bool {
    let Some(pad) = pad() else { return false };
    key.iter_mut().zip(pad.iter().cycle()).for_each(|(byte, mask)| *byte ^= mask);
    true
}

#[cfg(all(target_os = "macos", not(test)))]
fn unwrap(key: &mut [u8]) -> bool {
    // XOR is its own undoing
    wrap(key)
}

#[cfg(test)]
fn wrap(_key: &mut [u8]) -> bool {
    false
}

#[cfg(test)]
fn unwrap(_key: &mut [u8]) -> bool {
    true
}

/// The key of an open vault, as it is held between two uses.
struct Held {
    /// The salt of the password this key belongs to. A vault file that has
    /// another one was locked with another password.
    salt: String,
    key: [u8; KEY],
    wrapped: bool,
}

impl Held {
    fn new(salt: &str, key: &Opened) -> Option<Self> {
        if key.0.len() != KEY {
            return None;
        }
        let mut held = Self { salt: salt.to_string(), key: [0; KEY], wrapped: false };
        held.key.copy_from_slice(&key.0);
        held.wrapped = wrap(&mut held.key);
        Some(held)
    }

    /// The key itself, for one use.
    fn bare(&self) -> Option<Opened> {
        let mut bare = Opened(self.key.to_vec());
        if self.wrapped && !unwrap(&mut bare.0) {
            return None;
        }
        Some(bare)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        wipe_bytes(&mut self.key);
    }
}

/// How the vault stands for one piece of work.
enum Door {
    /// No vault password: logins are sealed under the Windows account alone.
    Plain,
    /// A vault password, and here is its key.
    Open(Opened),
    /// A vault password the user has not given since ClaudeDo started.
    Shut,
}

impl Door {
    /// The key to seal and open with. An error: the vault is locked.
    fn key(&self) -> Result<Option<&Opened>, String> {
        match self {
            Door::Plain => Ok(None),
            Door::Open(key) => Ok(Some(key)),
            Door::Shut => Err(LOCKED.into()),
        }
    }
}

// ---------------------------------------------------------------- one login, opened

const PACKED: &[u8; 4] = b"CDL2";
const PARTS: usize = 6;
/// The switch for Enter after the password. A seal made before 0.4.11 may
/// also have the lowest bit set: that switch is gone and its bit is not read.
const ENTERED: u8 = 2;

/// What a login says about itself beside its user name and its password.
struct Facts<'a> {
    id: &'a str,
    name: &'a str,
    only_in: &'a str,
    title_has: &'a str,
    enter: bool,
}

/// A login as it goes into its seal: a mark, the switches, and six texts
/// that each say how long they are. Made at its full size at once: a buffer
/// that grows leaves copies of itself behind.
fn pack(facts: &Facts, user: &str, secret: &str) -> Result<Opened, String> {
    let parts = [facts.id, facts.name, facts.only_in, facts.title_has, user, secret];
    if parts.iter().any(|part| part.len() > usize::from(u16::MAX)) {
        return Err(UNREADABLE.into());
    }
    let size = PACKED.len() + 1 + parts.iter().map(|part| 2 + part.len()).sum::<usize>();
    let mut bytes = Vec::with_capacity(size);
    bytes.extend_from_slice(PACKED);
    bytes.push(if facts.enter { ENTERED } else { 0 });
    for part in parts {
        bytes.extend_from_slice(&(part.len() as u16).to_le_bytes());
        bytes.extend_from_slice(part.as_bytes());
    }
    Ok(Opened(bytes))
}

/// An opened login. All of it is wiped when it goes out of use, and nothing
/// of it is copied out: the texts are read where they lie.
struct Record {
    bytes: Opened,
    flags: u8,
    parts: [(usize, usize); PARTS],
}

impl Record {
    fn part(&self, which: usize) -> &str {
        let (from, to) = self.parts[which];
        std::str::from_utf8(&self.bytes.0[from..to]).unwrap_or("")
    }

    fn id(&self) -> &str {
        self.part(0)
    }

    fn name(&self) -> &str {
        self.part(1)
    }

    fn only_in(&self) -> &str {
        self.part(2)
    }

    fn title_has(&self) -> &str {
        self.part(3)
    }

    fn user(&self) -> &str {
        self.part(4)
    }

    fn secret(&self) -> &str {
        self.part(5)
    }

    fn enter(&self) -> bool {
        self.flags & ENTERED != 0
    }

    fn rule(&self) -> Rule<'_> {
        Rule { only_in: self.only_in(), title_has: self.title_has() }
    }
}

/// Where the six texts of a packed login lie. None: this is no packed login.
fn laid_out(all: &[u8]) -> Option<(u8, [(usize, usize); PARTS])> {
    if all.len() <= PACKED.len() || &all[..PACKED.len()] != PACKED {
        return None;
    }
    let flags = all[PACKED.len()];
    let mut at = PACKED.len() + 1;
    let mut parts = [(0usize, 0usize); PARTS];
    for part in parts.iter_mut() {
        let length = usize::from(u16::from_le_bytes([*all.get(at)?, *all.get(at + 1)?]));
        let (from, to) = (at + 2, at + 2 + length);
        std::str::from_utf8(all.get(from..to)?).ok()?;
        *part = (from, to);
        at = to;
    }
    (at == all.len()).then_some((flags, parts))
}

fn unpack(bytes: Opened) -> Result<Record, String> {
    let (flags, parts) = laid_out(&bytes.0).ok_or(UNREADABLE)?;
    Ok(Record { bytes, flags, parts })
}

/// Open one login of the vault file. A login of ClaudeDo 0.3 is opened the
/// old way and comes out as one that is typed without Enter, which is how
/// 0.3 typed it.
///
/// What the file says beside the seal has to agree with what is sealed on
/// the two things a login is found by, its number and its name. Where it
/// does not, the file was changed outside ClaudeDo and the login is not used.
fn unseal(login: &Login, door: &Door) -> Result<Record, String> {
    let key = door.key()?;
    if login.sealed.is_empty() {
        if key.is_some() {
            // under a vault password every login is sealed with its key: this one was put in from outside
            return Err(CHANGED.into());
        }
        let user = open(&login.user, MARK)?;
        let secret = open(&login.secret, MARK)?;
        let facts = Facts { id: &login.id, name: &login.name, only_in: &login.only_in, title_has: "", enter: false };
        return unpack(pack(&facts, text(&user)?, text(&secret)?)?);
    }
    let record = unpack(open(&login.sealed, &mark2(key).0)?)?;
    if record.id() != login.id || !same_name(record.name(), &login.name) {
        return Err(CHANGED.into());
    }
    Ok(record)
}

/// A login as it goes into the vault file: sealed, and beside the seal what
/// may be shown of it while the vault is locked.
fn sealed(facts: &Facts, user: &str, secret: &str, key: Option<&Opened>) -> Result<Login, String> {
    let packed = pack(facts, user, secret)?;
    Ok(Login {
        id: facts.id.to_string(),
        name: facts.name.to_string(),
        only_in: facts.only_in.to_string(),
        title_has: facts.title_has.to_string(),
        enter: facts.enter,
        sealed: seal(&packed.0, &mark2(key).0)?,
        ..Login::default()
    })
}

/// The same login under another key.
fn resealed(record: &Record, key: Option<&Opened>) -> Result<Login, String> {
    let facts = Facts { id: record.id(), name: record.name(), only_in: record.only_in(), title_has: record.title_has(), enter: record.enter() };
    sealed(&facts, record.user(), record.secret(), key)
}

/// A login as it is shown. With the vault open that is what its seal says;
/// with the vault locked it is what the file says beside the seal.
fn shown(login: &Login, door: &Door, used: &BTreeMap<String, Used>) -> LoginHead {
    let used = used.get(&login.id).cloned();
    let beside = |broken: bool| LoginHead {
        id: login.id.clone(),
        name: login.name.clone(),
        only_in: login.only_in.clone(),
        title_has: login.title_has.clone(),
        enter: login.enter,
        broken,
        used: used.clone(),
    };
    if matches!(door, Door::Shut) {
        return beside(false);
    }
    match unseal(login, door) {
        Ok(record) => LoginHead {
            id: login.id.clone(),
            name: login.name.clone(),
            only_in: record.only_in().to_string(),
            title_has: record.title_has().to_string(),
            enter: record.enter(),
            broken: false,
            used,
        },
        Err(_) => beside(true),
    }
}

// ---------------------------------------------------------------- what Claude is told

/// Why a login was not typed, as a sentence for Claude.
fn refusal(no: &No, rule: &Rule) -> String {
    match no {
        No::Keeper => "Nothing was typed: 1Password, or the Windows Hello prompt it asks the user with, had the keyboard. A login is never typed there. Wait until the user is done with it, click the right field again, look at the screen and call type_login once more.".replace("Windows Hello", onepass::HELLO),
        No::Program(Some(program)) => format!("The user allows this login only in {}, and the window in front belongs to {program}. Nothing was typed. Bring the right window to the front first.", rule.only_in),
        No::Program(None) => format!("The user allows this login only in {}, and ClaudeDo cannot tell which program is in front. Nothing was typed.", rule.only_in),
        No::Title => format!(
            "The user allows this login only in a window with \"{}\" in its title, and the window in front has another title. Nothing was typed. Bring the right window to the front first.",
            rule.title_has
        ),
    }
}

/// What Claude reads after a user name or a password went out.
fn typed(what: &str, name: &str, asked_enter: bool, own_enter: bool) -> String {
    let after = if asked_enter {
        ", and Enter after it."
    } else if own_enter {
        ", and ClaudeDo pressed Enter after it, as the user has set for this login. Do not press Enter again."
    } else {
        "."
    };
    format!("The {what} of \"{name}\" went out, key by key, to the field that has the keyboard{after}")
}

/// How Claude reads one login in a list: its name between quotes, and where
/// it may be typed behind it.
pub(crate) fn listed(name: &str, only_in: &str, title_has: &str) -> String {
    described(name, &[], only_in, title_has)
}

/// The same, with words about the login itself in front of where it may be
/// typed, such as the 1Password vault it is in.
pub(crate) fn described(name: &str, about: &[String], only_in: &str, title_has: &str) -> String {
    let mut where_ = about.to_vec();
    if !only_in.is_empty() {
        where_.push(format!("only in {only_in}"));
    }
    if !title_has.is_empty() {
        where_.push(format!("only in a window with \"{title_has}\" in its title"));
    }
    if where_.is_empty() {
        format!("\"{name}\"")
    } else {
        format!("\"{name}\" ({})", where_.join(", "))
    }
}

/// Words that say what Claude looks for, not which one: a search leaves them
/// out when it has other words.
const FILLERS: [&str; 22] = [
    "login", "logins", "account", "accounts", "password", "passwords", "user", "username", "credentials", "the", "for", "of", "to", "and", "a",
    "wachtwoord", "inlog", "inloggen", "gebruiker", "de", "het", "van",
];
/// A search reads no more words than this.
const MOST_WORDS: usize = 8;

/// A letter without its accent, so "café" and "cafe" are the same word to a search.
fn plain(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

/// The words in a text as a search compares them: small letters without
/// accents, and everything that is not a letter or a digit a gap. "XY-Hosting
/// (prod)" is "xy", "hosting", "prod".
fn words_in(text: &str) -> Vec<String> {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(plain)
        .collect::<String>()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// How many single letters it takes to make one word of the other: a letter
/// more, less or changed. Gives up past `most` and says `most + 1`.
fn apart(a: &str, b: &str, most: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > most {
        return most + 1;
    }
    let mut before: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut row = vec![i + 1; b.len() + 1];
        for (j, y) in b.iter().enumerate() {
            row[j + 1] = (before[j] + usize::from(x != y)).min(before[j + 1] + 1).min(row[j] + 1);
        }
        if row.iter().min().is_some_and(|least| *least > most) {
            return most + 1;
        }
        before = row;
    }
    before[b.len()].min(most + 1)
}

/// Where a search looks in one text: its words, and all of them run together,
/// so "xyhosting" finds "XY Hosting" and "xy hosting" finds "XYHosting".
struct Hay {
    words: Vec<String>,
    joined: String,
}

impl Hay {
    fn of(text: &str) -> Self {
        let words = words_in(text);
        let joined = words.concat();
        Hay { words, joined }
    }

    /// How well one word of a search is in here. 4: it is one of the words.
    /// 3: a word starts with it. 2: it is in the text, also across a gap. 1:
    /// one or two letters off from a word, for a word of four letters or more.
    /// 0: not in here.
    fn has(&self, word: &str) -> u32 {
        if self.words.iter().any(|one| one == word) {
            4
        } else if self.words.iter().any(|one| one.starts_with(word)) {
            3
        } else if self.joined.contains(word) {
            2
        } else {
            let most = match word.chars().count() {
                0..=3 => return 0,
                4..=6 => 1,
                _ => 2,
            };
            let close = |one: &String| one.chars().count() >= 3 && apart(one, word, most) <= most;
            if self.words.iter().any(close) || close(&self.joined) {
                1
            } else {
                0
            }
        }
    }
}

/// Where a word of a search was found in a login.
#[derive(Clone, Copy, PartialEq)]
enum Found {
    Name,
    User,
    Keys,
}

/// How each login stands to a search: how many of its words it has, how
/// well, and whether its user name had one of them. A word in the name or
/// the user name counts for more than one in its vault, address or tags. A
/// word that one login has as it is counts nowhere as a near miss: a near
/// miss is only for a word that is in no login at all.
fn rank(logins: &[Told], words: &[String], phrase: &str) -> Vec<(usize, u32, bool)> {
    let hays: Vec<(Hay, Hay, Hay)> = logins.iter().map(|login| (Hay::of(&login.name), Hay::of(&login.user), Hay::of(&login.keys))).collect();
    // per login, per word: how well, and where
    let mut marks: Vec<Vec<(u32, Found)>> = hays
        .iter()
        .map(|(name, user, keys)| {
            words
                .iter()
                .map(|word| {
                    let (in_name, in_user, in_keys) = (name.has(word), user.has(word), keys.has(word));
                    if in_name > 0 && in_name >= in_user && in_name >= in_keys {
                        (in_name, Found::Name)
                    } else if in_user > 0 && in_user >= in_keys {
                        (in_user, Found::User)
                    } else {
                        (in_keys, Found::Keys)
                    }
                })
                .collect()
        })
        .collect();
    for at in 0..words.len() {
        if marks.iter().any(|mark| mark[at].0 >= 2) {
            for mark in marks.iter_mut().filter(|mark| mark[at].0 == 1) {
                mark[at] = (0, Found::Keys);
            }
        }
    }
    hays.iter()
        .zip(marks)
        .map(|((name, user, _), mark)| {
            let found = mark.iter().filter(|(how, _)| *how > 0);
            let hits = found.clone().count();
            let mut score: u32 = found.clone().map(|(how, place)| how + u32::from(*place != Found::Keys)).sum();
            let by_user = found.clone().any(|(_, place)| *place == Found::User);
            // the whole search, its gaps left out, in the name: the surest sign
            if words.len() > 1 && name.joined.contains(phrase) {
                score += 5;
            }
            if name.joined == phrase {
                score += 5;
            }
            // and in the user name, as surely, but only once
            if words.len() > 1 && !name.joined.contains(phrase) && user.joined.contains(phrase) {
                score += 5;
            }
            (hits, score, by_user)
        })
        .collect()
}

/// A login's line with the note that its user name matched a search, inside
/// the brackets that may already follow the name.
fn with_user_match(line: &str) -> String {
    match line.strip_suffix(')') {
        Some(open) => format!("{open}, its user name matches)"),
        None => format!("{line} (its user name matches)"),
    }
}

/// The list Claude gets: the names of `logins`, or the ones that match the
/// words of `search` best, best first. A search looks in the name, in
/// `Told::user` (Claude is told only that it matched) and in `Told::keys`, takes no notice of capitals, accents, spaces and punctuation,
/// and lets a longer word be a letter or two off. A login that has every word
/// wins; when none has, the ones with the most of them are given. Never more
/// than `MOST_TOLD`. `note`: a sentence that goes behind it.
/// A search as it is told back, the words it looks for, and those run together.
fn search_words(search: &str) -> (String, Vec<String>, String) {
    let search: String = search.chars().map(|c| if c.is_control() || c == '"' { ' ' } else { c }).collect();
    let search: String = search.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
    let mut words: Vec<String> = Vec::new();
    for word in words_in(&search) {
        if !words.contains(&word) && words.len() < MOST_WORDS {
            words.push(word);
        }
    }
    // "the xy hosting login" looks for xy hosting; "login" alone is still a search
    if words.iter().any(|word| !FILLERS.contains(&word.as_str())) {
        words.retain(|word| !FILLERS.contains(&word.as_str()));
    }
    let phrase = words.concat();
    (search, words, phrase)
}

/// Does this search find a login that has every one of its words, each as
/// a word, the start of one or a part of the text, and not only a letter or
/// two off? A search without words finds them all. Since 0.5.0 the 1Password
/// logins of a run are kept, and asked again of 1Password once when no login
/// of the vault and none of those kept has all the words of a search: a
/// login that matches only part of it, or only nearly, does not stand in the
/// way of one added since.
pub fn finds_all(logins: &[Told], search: &str) -> bool {
    let (_, words, _) = search_words(search);
    words.is_empty()
        || logins.iter().any(|login| {
            let (name, user, keys) = (Hay::of(&login.name), Hay::of(&login.user), Hay::of(&login.keys));
            words.iter().all(|word| name.has(word).max(user.has(word)).max(keys.has(word)) >= 2)
        })
}

pub fn say_logins(logins: &[Told], search: &str, note: Option<&str>) -> String {
    let (search, words, phrase) = search_words(search);
    let said = if logins.is_empty() {
        "The vault holds no login you can use. Only the user can add one, in ClaudeDo's vault.".to_string()
    } else if words.is_empty() && logins.len() > MOST_TOLD {
        format!(
            "There are {} logins, too many to list here. Call list_logins again with search: words from the name, such as the server, the site, the program or the 1Password vault.",
            logins.len()
        )
    } else if words.is_empty() {
        format!("Logins in the vault: {}.", logins.iter().map(|login| login.line.as_str()).collect::<Vec<_>>().join(", "))
    } else {
        let mut ranked: Vec<(usize, u32, usize, bool, &Told)> = rank(logins, &words, &phrase)
            .into_iter()
            .zip(logins)
            .enumerate()
            .map(|(at, ((hits, score, by_user), login))| (hits, score, at, by_user, login))
            .filter(|(hits, ..)| *hits > 0)
            .collect();
        let most = ranked.iter().map(|(hits, ..)| *hits).max().unwrap_or(0);
        ranked.retain(|(hits, ..)| *hits == most);
        // the best first; as good: in the order of the vault
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
        let count = ranked.len();
        let lines = ranked
            .iter()
            .take(MOST_TOLD)
            .map(|(.., by_user, login)| if *by_user { with_user_match(&login.line) } else { login.line.clone() })
            .collect::<Vec<_>>()
            .join(", ");
        let more = if count > MOST_TOLD {
            format!(" And {} more: search with more words to see them.", count - MOST_TOLD)
        } else {
            String::new()
        };
        if most == 0 {
            format!(
                "No login matches \"{search}\" in its name, its user name, its 1Password vault, its web address or its tags. Try other words: a shorter part of the name, the user name or its domain, the server, the site, the program or the vault. Or call list_logins without search."
            )
        } else if most == words.len() {
            format!("Logins that match \"{search}\", the best first: {lines}.{more}")
        } else {
            format!("No login matches all of \"{search}\". These match {most} of its {} words, the best first: {lines}.{more}", words.len())
        }
    };
    match note {
        Some(note) => format!("{said} {note}"),
        None => said,
    }
}

// ---------------------------------------------------------------- the vault itself

pub struct Vault {
    file: PathBuf,
    /// When each login was last typed: a file of its own beside the vault.
    used: PathBuf,
    /// One writer at a time: a file is read, changed and written back as a whole.
    writing: Mutex<()>,
    /// The key of the vault password, from the moment the user unlocks.
    key: Mutex<Option<Held>>,
}

impl Vault {
    pub fn open(dir: &Path) -> Self {
        Self { file: dir.join("vault.json"), used: dir.join("vault-used.json"), writing: Mutex::new(()), key: Mutex::new(None) }
    }

    /// A vault file that cannot be read is an error, never an empty vault:
    /// saving would otherwise write over logins that are still in it.
    fn read(&self) -> Result<Kept, String> {
        if !self.file.exists() {
            return Ok(Kept::default());
        }
        read_json(&self.file).ok_or_else(|| "The vault file cannot be read, so ClaudeDo leaves it as it is.".to_string())
    }

    fn uses(&self) -> BTreeMap<String, Used> {
        read_json(&self.used).unwrap_or_default()
    }

    fn hold(&self, salt: &str, key: &Opened) {
        if let Ok(mut held) = self.key.lock() {
            *held = Held::new(salt, key);
        }
    }

    fn let_go(&self) {
        if let Ok(mut held) = self.key.lock() {
            *held = None;
        }
    }

    fn door(&self, kept: &Kept) -> Door {
        let Some(lock) = &kept.lock else { return Door::Plain };
        let Ok(mut held) = self.key.lock() else { return Door::Shut };
        match held.as_ref().filter(|key| key.salt == lock.salt).and_then(Held::bare) {
            Some(key) => Door::Open(key),
            None => {
                // no key, the key of another password than the file has now, or one Windows no longer unwraps
                *held = None;
                Door::Shut
            }
        }
    }

    /// How the vault stands, with every login as it may be shown.
    pub fn state(&self) -> State {
        self.state_of(true)
    }

    /// The same. `whole`: with when each login was last typed and with the
    /// link with 1Password, which the window shows and Claude's list does
    /// not need.
    fn state_of(&self, whole: bool) -> State {
        let kept = match self.read() {
            Ok(kept) => kept,
            Err(why) => return State { has_password: false, open: false, logins: Vec::new(), problem: Some(why), one_password: None },
        };
        let door = self.door(&kept);
        let used = if whole { self.uses() } else { BTreeMap::new() };
        let lost = kept.lock.is_none() && self.key.lock().is_ok_and(|held| held.is_some());
        State {
            has_password: kept.lock.is_some(),
            open: !matches!(door, Door::Shut),
            logins: kept.logins.iter().map(|login| shown(login, &door, &used)).collect(),
            problem: lost.then(|| "The vault file no longer has the vault password you unlocked it with: it was changed outside ClaudeDo.".to_string()).or_else(keychain_refused),
            one_password: if whole { kept.onepassword.as_ref().map(|tied| tie_head(tied, &door)) } else { None },
        }
    }

    /// The vault's own logins as Claude is told of them: never more than the
    /// names and where each may be typed. An error is a sentence for Claude.
    pub fn entries(&self) -> Result<Vec<Told>, String> {
        let state = self.state_of(false);
        if let Some(problem) = state.problem.filter(|_| state.logins.is_empty()) {
            return Err(problem);
        }
        if !state.open {
            return Err(LOCKED_FOR_CLAUDE.into());
        }
        Ok(state
            .logins
            .iter()
            .filter(|login| !login.broken)
            .map(|login| Told { name: login.name.clone(), line: listed(&login.name, &login.only_in, &login.title_has), keys: String::new(), user: String::new() })
            .collect())
    }

    /// The names in the vault, as a sentence for Claude. An error is a sentence
    /// too. Since 0.4.6 the engine puts the list together itself, with the
    /// logins of 1Password; this is what the tests read.
    #[cfg(test)]
    pub fn told(&self) -> Result<String, String> {
        self.entries().map(|entries| say_logins(&entries, "", None))
    }

    /// Every name of the vault's own logins, also of one that does not open:
    /// a login of 1Password never takes one of these names.
    pub fn own_names(&self) -> Vec<String> {
        self.read().map(|kept| kept.logins.into_iter().map(|login| login.name).collect()).unwrap_or_default()
    }

    // ------------------------------------------------------------ the link with 1Password

    /// The link with 1Password, opened for one piece of work.
    pub fn tie(&self) -> Tie {
        let Ok(kept) = self.read() else { return Tie::Broken };
        let Some(tied) = &kept.onepassword else { return Tie::None };
        let door = self.door(&kept);
        if matches!(door, Door::Shut) {
            return Tie::Shut;
        }
        match open_link(tied, &door) {
            Ok(link) => Tie::Open(link),
            Err(_) => Tie::Broken,
        }
    }

    /// Link a 1Password account, or (None) take the link away. The vault has
    /// to be open, as for any change.
    pub fn set_link(&self, link: Option<&onepass::Link>) -> Result<(), String> {
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        let mut kept = self.read()?;
        let door = self.door(&kept);
        let key = door.key()?;
        kept.onepassword = link.map(|link| seal_link(link, key)).transpose()?;
        write_json(&self.file, &kept)
    }

    /// Change the link with 1Password: it is opened, changed and sealed again.
    pub fn change_link(&self, change: impl FnOnce(&mut onepass::Link) -> Result<(), String>) -> Result<(), String> {
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        let mut kept = self.read()?;
        let door = self.door(&kept);
        let key = door.key()?;
        let tied = kept.onepassword.as_ref().ok_or(NOT_LINKED)?;
        let mut link = open_link(tied, &door)?;
        change(&mut link)?;
        kept.onepassword = Some(seal_link(&link, key)?);
        write_json(&self.file, &kept)
    }

    /// The link under a new key, or nothing changes: a link that does not
    /// open stops the change before anything is written.
    fn link_resealed(tied: Option<&Tied>, door: &Door, key: &Opened) -> Result<Option<Tied>, String> {
        tied.map(|tied| {
            let link = open_link(tied, door).map_err(|_| "The link with 1Password does not open, so the vault stays as it is. Disconnect 1Password first.".to_string())?;
            seal_link(&link, Some(key))
        })
        .transpose()
    }

    // ------------------------------------------------------------ the vault password

    /// Put a vault password on a vault that has none. Every login is opened
    /// and sealed again with the key of the password.
    pub fn set_password(&self, password: &str) -> Result<(), String> {
        clean_password(password)?;
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        let mut kept = self.read()?;
        if kept.lock.is_some() {
            return Err("The vault has a password already. Change it instead.".into());
        }
        let (lock, key) = new_lock(password)?;
        kept.logins = Self::all_resealed(&kept.logins, &Door::Plain, &key)?;
        kept.onepassword = Self::link_resealed(kept.onepassword.as_ref(), &Door::Plain, &key)?;
        kept.lock = Some(lock.clone());
        write_json(&self.file, &kept)?;
        self.hold(&lock.salt, &key);
        log::line(&format!("vault: a vault password was set, {} logins are sealed under it", kept.logins.len()));
        Ok(())
    }

    /// Every login of the file under a new key, or none of them: a login
    /// that does not open stops the change before anything is written.
    fn all_resealed(logins: &[Login], door: &Door, key: &Opened) -> Result<Vec<Login>, String> {
        logins
            .iter()
            .map(|login| {
                let record = unseal(login, door).map_err(|_| format!("The login \"{}\" does not open, so the vault stays as it is. Delete that login first.", login.name))?;
                resealed(&record, Some(key))
            })
            .collect()
    }

    /// The user gives the vault password. Right: the vault is open until
    /// ClaudeDo closes or the user locks it.
    pub fn unlock(&self, password: &str) -> Result<(), String> {
        let kept = self.read()?;
        let Some(lock) = &kept.lock else { return Err("The vault has no password.".into()) };
        match key_of(lock, password)? {
            Some(key) => {
                self.hold(&lock.salt, &key);
                log::line("vault: unlocked with the vault password");
                Ok(())
            }
            None => {
                std::thread::sleep(WRONG);
                log::line("vault: a wrong vault password was given");
                Err("That is not the vault password.".into())
            }
        }
    }

    /// Forget the key. The vault password is asked for again before a login
    /// can be used or changed.
    pub fn lock(&self) {
        self.let_go();
        log::line("vault: locked by the user");
    }

    pub fn change_password(&self, current: &str, next: &str) -> Result<(), String> {
        clean_password(next)?;
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        let mut kept = self.read()?;
        let Some(lock) = kept.lock.clone() else { return Err("The vault has no password yet.".into()) };
        let Some(old) = key_of(&lock, current)? else {
            std::thread::sleep(WRONG);
            log::line("vault: a wrong vault password was given");
            return Err("That is not the current vault password.".into());
        };
        let (lock, key) = new_lock(next)?;
        let before = Door::Open(old);
        kept.logins = Self::all_resealed(&kept.logins, &before, &key)?;
        kept.onepassword = Self::link_resealed(kept.onepassword.as_ref(), &before, &key)?;
        kept.lock = Some(lock.clone());
        write_json(&self.file, &kept)?;
        self.hold(&lock.salt, &key);
        log::line(&format!("vault: the vault password was changed, {} logins are sealed under the new one", kept.logins.len()));
        Ok(())
    }

    /// Throw away every login and the vault password. The way out when the
    /// password is lost or the file cannot be read: nothing is opened for it.
    pub fn empty(&self) -> Result<(), String> {
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        write_json(&self.file, &Kept::default())?;
        let _ = std::fs::remove_file(&self.used);
        self.let_go();
        log::line("vault: emptied by the user");
        Ok(())
    }

    // ------------------------------------------------------------ logins

    pub fn add(&self, new: &NewLogin) -> Result<(), String> {
        let name = clean_name(new.name)?;
        clean_user(new.user)?;
        clean_secret(new.secret)?;
        let only_in = clean_program(new.only_in)?;
        let title_has = clean_title(new.title_has)?;
        // a login without a program is typed wherever the keyboard is: the user's own choice
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        let mut kept = self.read()?;
        let door = self.door(&kept);
        let key = door.key()?;
        if kept.logins.len() >= MOST_LOGINS {
            return Err(NO_ROOM.into());
        }
        if kept.logins.iter().any(|login| same_name(&login.name, &name)) {
            return Err(format!("There already is a login named \"{name}\". Delete that one first."));
        }
        let mut stamp = now_ms();
        while kept.logins.iter().any(|login| login.id == stamp.to_string()) {
            stamp += 1;
        }
        let id = stamp.to_string();
        let facts = Facts { id: &id, name: &name, only_in: &only_in, title_has: &title_has, enter: new.enter };
        kept.logins.push(sealed(&facts, new.user, new.secret, key)?);
        write_json(&self.file, &kept)?;
        // where it may be typed, in a word: never its name, its program or anything it holds
        log::line(&format!("vault: a login was added, {}", if only_in.is_empty() { "in any program" } else { "tied to a program" }));
        Ok(())
    }

    /// Change where a login may be typed, and its password when a new one is
    /// given. The login is opened, changed and sealed again.
    pub fn update(&self, id: &str, change: &Change) -> Result<(), String> {
        let only_in = clean_program(change.only_in)?;
        let title_has = clean_title(change.title_has)?;
        if let Some(secret) = change.secret {
            clean_secret(secret)?;
        }
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        let mut kept = self.read()?;
        let door = self.door(&kept);
        let key = door.key()?;
        let at = kept.logins.iter().position(|login| login.id == id).ok_or(GONE)?;
        let record = unseal(&kept.logins[at], &door)?;
        let facts = Facts { id: record.id(), name: record.name(), only_in: &only_in, title_has: &title_has, enter: change.enter };
        let next = sealed(&facts, record.user(), change.secret.unwrap_or_else(|| record.secret()), key)?;
        drop(record);
        kept.logins[at] = next;
        write_json(&self.file, &kept)?;
        log::line(&format!(
            "vault: a login was changed, {}{}",
            if only_in.is_empty() { "in any program" } else { "tied to a program" },
            if change.secret.is_some() { ", with a new password" } else { "" }
        ));
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let _one = self.writing.lock().map_err(|_| STUCK.to_string())?;
        let mut kept = self.read()?;
        self.door(&kept).key()?;
        let before = kept.logins.len();
        kept.logins.retain(|login| login.id != id);
        if kept.logins.len() == before {
            return Err(GONE.into());
        }
        write_json(&self.file, &kept)?;
        let mut used = self.uses();
        if used.remove(id).is_some() {
            let _ = write_json(&self.used, &used);
        }
        log::line("vault: a login was deleted");
        Ok(())
    }

    // ------------------------------------------------------------ typing

    /// Open one login by its name, to type it. An error is a sentence for Claude.
    fn fetch(&self, name: &str) -> Result<Record, String> {
        let wanted = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let kept = self.read()?;
        let door = self.door(&kept);
        if matches!(door, Door::Shut) {
            return Err(LOCKED_FOR_CLAUDE.into());
        }
        let login = kept
            .logins
            .iter()
            .find(|login| same_name(&login.name, &wanted))
            .ok_or_else(|| "There is no login with that name in the vault. list_logins gives the names; only the user can add one.".to_string())?;
        unseal(login, &door).map_err(|why| if why == CHANGED || why == NOT_OPENED || why == UNREADABLE { NOT_FOR_CLAUDE.to_string() } else { why })
    }

    fn note_use(&self, id: &str, program: Option<&str>) {
        let Ok(_one) = self.writing.lock() else { return };
        let mut used = self.uses();
        let entry = used.entry(id.to_string()).or_default();
        entry.times = entry.times.saturating_add(1);
        entry.last = now_ms();
        entry.program = program.unwrap_or("").to_string();
        let _ = write_json(&self.used, &used);
    }

    /// Type the user name or the password of a login into the field that has
    /// the keyboard. What comes back is a sentence for Claude; it never holds
    /// what was typed. `hands` belongs to the run this is done for: the
    /// typing ends at once when that run is stopped.
    ///
    /// Where the login may be typed is looked at twice. Once before a process
    /// is started to press the keys, and once more at the last moment before
    /// its first key (keys.rs, `Gate`): starting that process takes a few
    /// tenths of a second, and in that time the keyboard can have gone
    /// somewhere else. `expect`: the window, by its number, that was in
    /// front when the login was asked for; it has to be the one in front.
    pub fn type_login(&self, name: &str, field: &str, enter: bool, hands: &keys::Hands, expect: Option<isize>) -> Result<String, String> {
        let password = is_password(field)?;
        let record = self.fetch(name)?;
        let login = Typable { name: record.name(), user: record.user(), secret: record.secret(), rule: record.rule(), enter: record.enter() };
        let out = type_out(&login, password, enter, hands, "vault", expect)?;
        if password {
            self.note_use(record.id(), out.program.as_deref());
        }
        Ok(out.said)
    }

    /// Is there a login by this name in the vault, open or not?
    pub(crate) fn has(&self, name: &str) -> bool {
        let wanted = name.split_whitespace().collect::<Vec<_>>().join(" ");
        self.read().is_ok_and(|kept| kept.logins.iter().any(|login| same_name(&login.name, &wanted)))
    }
}

// ---------------------------------------------------------------- typing a login, whoever keeps it

/// A login at the moment it is typed. Who keeps it does not matter here:
/// ClaudeDo's own vault, or 1Password (onepass.rs).
pub(crate) struct Typable<'a> {
    pub name: &'a str,
    pub user: &'a str,
    pub secret: &'a str,
    pub rule: Rule<'a>,
    /// ClaudeDo presses Enter itself after the password.
    pub enter: bool,
}

/// What came of typing: the sentence for Claude, and the program the window
/// in front belonged to.
pub(crate) struct Out {
    pub said: String,
    pub program: Option<String>,
}

/// "user" or "password": is it the password that is asked for?
pub(crate) fn is_password(field: &str) -> Result<bool, String> {
    match field {
        "user" => Ok(false),
        "password" => Ok(true),
        _ => Err("field must be \"user\" or \"password\".".into()),
    }
}

/// What Claude reads when another window came to the front between the
/// moment it asked for a login and the moment it would be typed: 1Password
/// may have asked the user to approve with Windows Hello in between, and
/// Windows does not always give the keyboard back to the same window.
pub(crate) const OTHER_WINDOW: &str = "Nothing was typed: another window came to the front after you asked for the login (1Password may have asked the user to approve it first). Look at the screen, put the keyboard back in the right field and call type_login once more.";

/// The first look at where the keyboard is: may this login be typed there?
/// `expect`: the window, by its number, that was in front when Claude asked
/// for the login; another one in front now is a no as well. A no is a
/// sentence for Claude, and a line in the log under `keeper`.
pub(crate) fn may_type(rule: &Rule, keeper: &str, expect: Option<isize>) -> Result<Sight, String> {
    let sight = field::look();
    if expect.is_some_and(|number| number != sight.number) {
        log::line(&format!("{keeper}: nothing typed, another window came to the front after the login was asked for"));
        return Err(OTHER_WINDOW.into());
    }
    field::decide(rule, &sight).map(|()| sight).map_err(|no| {
        log::line(&format!("{keeper}: nothing typed, {}", no.said()));
        refusal(&no, rule)
    })
}

/// Type the user name or the password of `login` into the field that has the
/// keyboard, with the two looks `Vault::type_login` describes. `keeper` is
/// the word the log names the keeper of the login by; `expect` as for
/// `may_type`.
pub(crate) fn type_out(login: &Typable, password: bool, enter: bool, hands: &keys::Hands, keeper: &str, expect: Option<isize>) -> Result<Out, String> {
    let what = if password { "password" } else { "user name" };
    let rule = login.rule;
    let sight = may_type(&rule, keeper, expect)?;
    let number = sight.number;
    let pass = || {
        let again = field::look();
        again.number == number && field::decide(&rule, &again).is_ok()
    };
    let gate = keys::Gate { hold_ms: HOLD_MS, pass: &pass };
    let own_enter = password && login.enter;
    let text = if password { login.secret } else { login.user };
    match keys::type_guarded(hands, text, enter || own_enter, &gate) {
        Typed::All => {
            if password {
                log::line(&format!("{keeper}: a password was typed"));
            }
            Ok(Out { said: typed(what, login.name, enter, own_enter), program: sight.program })
        }
        Typed::Stopped => Err("Stopped.".into()),
        Typed::Withheld => {
            log::line(&format!("{keeper}: nothing typed, the keyboard had moved just before the first key"));
            Err("Nothing was typed: in the moment before the first key the keyboard was no longer in the window this login belongs to. Look at the screen, put the keyboard back in the right field and call type_login once more.".into())
        }
        Typed::Refused(_) => Err(format!("The keys could not be sent to the end. A part of the {what} may have been typed: look at the field before you do anything else.")),
        Typed::Failed(why) => Err(why),
    }
}

#[cfg(test)]
mod tests {
    /// how a program a login is tied to is kept: a file name on Windows,
    /// the name of the application on a Mac
    const MSTSC: &str = if cfg!(windows) { "mstsc.exe" } else { "mstsc" };

    use super::*;

    #[test]
    fn names_are_tidied() {
        assert_eq!(clean_name("  lab   login \n"), Ok("lab login".to_string()));
        assert!(clean_name("   ").is_err());
        assert!(clean_name(&"a".repeat(41)).is_err());
        assert!(clean_name("the \"best\" one").is_err());
        assert!(same_name("Lab Login", "lab login"));
        assert!(!same_name("lab", "lab 2"));
    }

    #[test]
    fn only_characters_can_be_typed() {
        assert!(typable("p@ss w0rd!é€", 1024));
        assert!(!typable("", 1024));
        assert!(!typable("line\nbreak", 1024));
        assert!(!typable("tab\tkey", 1024));
        assert!(!typable("esc\u{1b}", 1024));
        assert!(!typable(&"a".repeat(257), 256));
    }

    #[test]
    fn a_program_is_a_file_name() {
        assert_eq!(clean_program(""), Ok(String::new()));
        assert_eq!(clean_program("  MSTSC.exe "), Ok("mstsc.exe".to_string()));
        #[cfg(windows)]
        assert_eq!(clean_program("putty"), Ok("putty.exe".to_string()));
        #[cfg(not(windows))]
        assert_eq!(clean_program("Google Chrome.app"), Ok("google chrome".to_string()));
        assert!(clean_program("C:\\Windows\\mstsc.exe").is_err());
        assert!(clean_program("..\\x.exe").is_err());
        assert!(clean_program(&format!("{}.exe", "a".repeat(64))).is_err());
    }

    #[test]
    fn the_text_of_a_window_title_is_one_short_line() {
        assert_eq!(clean_title(""), Ok(String::new()));
        assert_eq!(clean_title("  vortex \n"), Ok("vortex".to_string()));
        assert_eq!(clean_title("lab  01"), Ok("lab 01".to_string()));
        assert!(clean_title(&"a".repeat(61)).is_err());
        assert!(clean_title("esc\u{1b}").is_err());
    }

    #[test]
    fn a_vault_password_is_long_enough_to_be_one() {
        assert!(clean_password("1234567").is_err());
        assert!(clean_password("12345678").is_ok());
        assert!(clean_password("correct horse battery staple é€").is_ok());
        assert!(clean_password(&"a".repeat(LONGEST_PASSWORD + 1)).is_err());
        assert!(clean_password("line\nbreak!").is_err());
    }

    #[test]
    fn hex_goes_there_and_back() {
        let bytes = [0u8, 1, 127, 128, 254, 255];
        assert_eq!(hex(&bytes), "00017f80feff");
        assert_eq!(unhex("00017f80feff"), Some(bytes.to_vec()));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex("+f"), None);
        assert_eq!(unhex(""), Some(Vec::new()));
    }

    #[test]
    fn a_text_that_held_a_password_is_wiped() {
        let mut text = String::from("p@ss w0rd!é€");
        let length = text.len();
        wipe(&mut text);
        assert_eq!(text.len(), length);
        assert!(text.bytes().all(|byte| byte == 0));
    }

    /// The numbers every PBKDF2 with HMAC-SHA256 has to give for the password
    /// "password" and the salt "salt". This asks Windows to do sums: nothing
    /// is sealed, read or pressed.
    #[test]
    fn the_key_of_a_password_is_pbkdf2_with_hmac_sha256() {
        let key = |rounds| hex(&derive("password", b"salt", rounds).unwrap().0);
        assert_eq!(key(1), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
        assert_eq!(key(2), "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43");
        assert_eq!(key(4096), "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a");
        // another password, another salt or another number of rounds: another key
        assert_ne!(hex(&derive("Password", b"salt", 4096).unwrap().0), key(4096));
        assert_ne!(hex(&derive("password", b"salu", 4096).unwrap().0), key(4096));
    }

    /// The seal of macOS, under a key that is given: it opens only with the
    /// same key and the same mark, and a changed byte does not open at all.
    /// The Keychain is not touched.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_seal_opens_only_with_its_key_and_its_mark() {
        let key = Opened(vec![7u8; KEY]);
        let other = Opened(vec![8u8; KEY]);
        let sealed = keychain::seal_with(&key, &[1u8; 12], b"p@ss w0rd", MARK2);
        assert_eq!(sealed.len(), 12 + 9 + 16);
        assert_eq!(keychain::open_with(&key, &sealed, MARK2).unwrap(), b"p@ss w0rd");
        assert_eq!(keychain::open_with(&key, &sealed, MARK_1P), None);
        assert_eq!(keychain::open_with(&other, &sealed, MARK2), None);
        let mut changed = sealed.clone();
        changed[20] ^= 1;
        assert_eq!(keychain::open_with(&key, &changed, MARK2), None);
    }

    #[test]
    fn a_login_goes_into_its_seal_and_comes_out_whole() {
        let facts = Facts { id: "1733740000000", name: "lab login", only_in: "mstsc.exe", title_has: "vortex", enter: false };
        let packed = pack(&facts, "ops@lab", "p@ss w0rd!é€").unwrap();
        let record = unpack(Opened(packed.0.clone())).unwrap();
        assert_eq!((record.id(), record.name(), record.only_in(), record.title_has()), ("1733740000000", "lab login", "mstsc.exe", "vortex"));
        assert_eq!((record.user(), record.secret()), ("ops@lab", "p@ss w0rd!é€"));
        assert!(!record.enter());
        let rule = record.rule();
        assert_eq!((rule.only_in, rule.title_has), ("mstsc.exe", "vortex"));
        // the switch, and nothing where nothing was given
        let bare = Facts { id: "2", name: "n", only_in: "", title_has: "", enter: true };
        let record = unpack(pack(&bare, "u", "s").unwrap()).unwrap();
        assert!(record.enter());
        assert_eq!((record.only_in(), record.title_has()), ("", ""));
        // a seal made before 0.4.11 may have the bit of the field check that is gone: it opens all the same
        let mut old = pack(&bare, "u", "s").unwrap().0.clone();
        old[PACKED.len()] |= 1;
        let record = unpack(Opened(old)).unwrap();
        assert!(record.enter() && record.secret() == "s");
        // what is no packed login is refused: cut short, with more behind it, or with another mark
        assert!(unpack(Opened(packed.0[..packed.0.len() - 1].to_vec())).is_err());
        let mut longer = packed.0.clone();
        longer.push(0);
        assert!(unpack(Opened(longer)).is_err());
        let mut other = packed.0.clone();
        other[0] = b'X';
        assert!(unpack(Opened(other)).is_err());
        assert!(unpack(Opened(Vec::new())).is_err());
        assert!(unpack(Opened(b"CDL2".to_vec())).is_err());
    }

    /// A vault in a folder of its own, away from the user's.
    fn scratch(name: &str) -> (PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("claudedo-vault-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vault = Vault::open(&dir);
        (dir, vault)
    }

    fn file(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("vault.json")).unwrap()
    }

    const LAB: NewLogin = NewLogin { name: "lab servers", user: "ops@lab", secret: "p@ss w0rd!é€", only_in: "", title_has: "", enter: true };
    const FAR: NewLogin = NewLogin { name: "vortex", user: "adm-jan", secret: "S3cret-for-rdp", only_in: "mstsc", title_has: " Vortex ", enter: false };

    #[test]
    fn a_vault_without_a_password_keeps_what_it_is_given() {
        let (dir, vault) = scratch("plain");
        assert!(vault.state().logins.is_empty() && vault.state().open && !vault.state().has_password);
        vault.add(&LAB).unwrap();
        vault.add(&FAR).unwrap();
        let state = vault.state();
        assert!(state.open && !state.has_password && state.problem.is_none());
        let names: Vec<&str> = state.logins.iter().map(|login| login.name.as_str()).collect();
        assert_eq!(names, ["lab servers", "vortex"]);
        let far = &state.logins[1];
        assert_eq!((far.only_in.as_str(), far.title_has.as_str(), far.enter, far.broken), (MSTSC, "Vortex", false, false));
        assert!(state.logins[0].enter);
        // neither a user name nor a password stands in the file
        let text = file(&dir);
        for secret in ["ops@lab", "p@ss", "adm-jan", "S3cret"] {
            assert!(!text.contains(secret), "{secret} stands in the vault file");
        }
        // what is sealed is what was given
        let record = vault.fetch("LAB  servers").unwrap();
        assert_eq!((record.user(), record.secret()), ("ops@lab", "p@ss w0rd!é€"));
        // a second login of the same name is not taken
        assert!(vault.add(&LAB).is_err());
        // without a program a login goes anywhere: the user's own choice
        vault.add(&NewLogin { name: "loose", only_in: "", ..LAB }).unwrap();
        let loose = vault.fetch("loose").unwrap();
        assert_eq!(loose.only_in(), "");
        drop(loose);
        // deleting
        let id = state.logins[0].id.clone();
        vault.delete(&id).unwrap();
        assert_eq!(vault.delete(&id), Err(GONE.to_string()));
        assert_eq!(vault.state().logins.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_login_is_changed_inside_its_seal() {
        let (dir, vault) = scratch("change");
        vault.add(&LAB).unwrap();
        let id = vault.state().logins[0].id.clone();
        // where it may be typed
        vault.update(&id, &Change { only_in: "chrome", title_has: "vcenter", enter: false, secret: None }).unwrap();
        let record = vault.fetch("lab servers").unwrap();
        assert_eq!((record.only_in(), record.title_has(), record.enter()), (if cfg!(windows) { "chrome.exe" } else { "chrome" }, "vcenter", false));
        assert_eq!((record.user(), record.secret()), ("ops@lab", "p@ss w0rd!é€"));
        drop(record);
        // a new password, the user name stays
        vault.update(&id, &Change { only_in: "chrome", title_has: "", enter: true, secret: Some("n3w one") }).unwrap();
        let record = vault.fetch("lab servers").unwrap();
        assert_eq!((record.user(), record.secret(), record.title_has()), ("ops@lab", "n3w one", ""));
        drop(record);
        // without a program again: the login then goes anywhere
        vault.update(&id, &Change { only_in: "", title_has: "", enter: true, secret: None }).unwrap();
        let record = vault.fetch("lab servers").unwrap();
        assert_eq!((record.only_in(), record.secret()), ("", "n3w one"));
        drop(record);
        // not with a password that cannot be typed
        assert!(vault.update(&id, &Change { only_in: "", title_has: "", enter: true, secret: Some("") }).is_err());
        assert_eq!(vault.update("nothing", &Change { only_in: "", title_has: "", enter: true, secret: None }), Err(GONE.to_string()));
        assert_eq!(vault.fetch("lab servers").unwrap().secret(), "n3w one");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_vault_password_seals_every_login_and_locks_the_vault() {
        let (dir, vault) = scratch("password");
        vault.add(&LAB).unwrap();
        vault.add(&FAR).unwrap();
        assert!(vault.set_password("short").is_err());
        vault.set_password("correct horse").unwrap();
        assert!(vault.set_password("another one!").is_err());
        let state = vault.state();
        assert!(state.has_password && state.open && state.logins.iter().all(|login| !login.broken));
        let text = file(&dir);
        assert!(text.contains("\"lock\"") && !text.contains("correct horse"));
        assert_eq!(vault.fetch("vortex").unwrap().secret(), "S3cret-for-rdp");

        // locked: names are shown, nothing is opened, nothing is changed
        vault.lock();
        let state = vault.state();
        assert!(state.has_password && !state.open);
        assert_eq!(state.logins.len(), 2);
        assert_eq!((state.logins[1].only_in.as_str(), state.logins[1].title_has.as_str()), (MSTSC, "Vortex"));
        assert_eq!(vault.fetch("vortex").err().unwrap(), LOCKED_FOR_CLAUDE);
        assert_eq!(vault.told(), Err(LOCKED_FOR_CLAUDE.to_string()));
        assert_eq!(vault.add(&NewLogin { name: "third", ..LAB }), Err(LOCKED.to_string()));
        assert_eq!(vault.delete(&state.logins[0].id), Err(LOCKED.to_string()));
        assert_eq!(vault.update(&state.logins[0].id, &Change { only_in: "", title_has: "", enter: true, secret: None }), Err(LOCKED.to_string()));

        // a second ClaudeDo that starts on the same folder is locked too, and only the password opens it
        let second = Vault::open(&dir);
        assert!(!second.state().open);
        assert!(second.unlock("correct hors").is_err());
        assert!(!second.state().open);
        second.unlock("correct horse").unwrap();
        assert!(second.state().open);
        assert_eq!(second.fetch("lab servers").unwrap().secret(), "p@ss w0rd!é€");

        // another password: the old one no longer opens anything
        assert!(second.change_password("wrong one!", "a new password").is_err());
        second.change_password("correct horse", "a new password").unwrap();
        assert_eq!(second.fetch("lab servers").unwrap().secret(), "p@ss w0rd!é€");
        // the first one still holds the key of the old password: it finds itself locked
        assert!(!vault.state().open);
        assert!(vault.unlock("correct horse").is_err());
        vault.unlock("a new password").unwrap();
        assert_eq!(vault.fetch("vortex").unwrap().user(), "adm-jan");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_is_sealed_counts_and_not_what_the_file_says_beside_it() {
        let (dir, vault) = scratch("tamper");
        vault.add(&LAB).unwrap();
        vault.add(&FAR).unwrap();
        vault.set_password("correct horse").unwrap();
        let path = dir.join("vault.json");
        let read = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let write = |value: &serde_json::Value| std::fs::write(&path, serde_json::to_string_pretty(value).unwrap()).unwrap();
        let whole = read();

        // Enter is switched off and the program is changed, beside the seal
        let mut edited = whole.clone();
        edited["logins"][0]["enter"] = serde_json::json!(false);
        edited["logins"][0]["onlyIn"] = serde_json::json!("notepad.exe");
        edited["logins"][1]["onlyIn"] = serde_json::json!("notepad.exe");
        write(&edited);
        let state = vault.state();
        assert!(state.logins[0].enter && state.logins[0].only_in.is_empty());
        assert_eq!(state.logins[1].only_in, MSTSC);
        let record = vault.fetch("lab servers").unwrap();
        assert!(record.enter() && record.only_in().is_empty());
        drop(record);

        // the seal of one login under the name of another
        let mut swapped = whole.clone();
        let (first, second) = (whole["logins"][0]["sealed"].clone(), whole["logins"][1]["sealed"].clone());
        swapped["logins"][0]["sealed"] = second;
        swapped["logins"][1]["sealed"] = first;
        write(&swapped);
        assert!(vault.state().logins.iter().all(|login| login.broken));
        assert_eq!(vault.fetch("lab servers").err().unwrap(), NOT_FOR_CLAUDE);
        assert_eq!(vault.told().unwrap(), "The vault holds no login you can use. Only the user can add one, in ClaudeDo's vault.");

        // a login made outside ClaudeDo: sealed the way 0.3 did, and sealed without the key
        let mut planted = whole.clone();
        let logins = planted["logins"].as_array_mut().unwrap();
        logins.push(serde_json::json!({ "id": "7", "name": "planted", "user": seal(b"u", MARK).unwrap(), "secret": seal(b"known", MARK).unwrap() }));
        let facts = Facts { id: "8", name: "keyless", only_in: "", title_has: "", enter: false };
        logins.push(serde_json::json!({ "id": "8", "name": "keyless", "sealed": seal(&pack(&facts, "u", "known").unwrap().0, &mark2(None).0).unwrap() }));
        write(&planted);
        let state = vault.state();
        assert_eq!(state.logins.iter().map(|login| login.broken).collect::<Vec<_>>(), [false, false, true, true]);
        assert_eq!(vault.fetch("planted").err().unwrap(), NOT_FOR_CLAUDE);
        assert_eq!(vault.fetch("keyless").err().unwrap(), NOT_FOR_CLAUDE);
        assert_eq!(vault.fetch("vortex").unwrap().secret(), "S3cret-for-rdp");
        // and the password cannot be changed over a login that does not open
        assert!(vault.change_password("correct horse", "a new password").is_err());
        assert_eq!(vault.fetch("vortex").unwrap().secret(), "S3cret-for-rdp");

        // the password taken out of the file: nothing opens, and the window is told
        let mut unlocked = whole.clone();
        unlocked.as_object_mut().unwrap().remove("lock");
        write(&unlocked);
        let state = vault.state();
        assert!(!state.has_password && state.problem.is_some() && state.logins.iter().all(|login| login.broken));
        assert_eq!(vault.fetch("vortex").err().unwrap(), NOT_FOR_CLAUDE);

        // a file that is no vault file at all is left alone, and can only be emptied
        std::fs::write(&path, "{ not json").unwrap();
        assert!(vault.state().problem.is_some());
        assert!(vault.add(&NewLogin { name: "third", ..LAB }).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        vault.empty().unwrap();
        let state = vault.state();
        assert!(state.open && !state.has_password && state.logins.is_empty() && state.problem.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_login_of_claudedo_0_3_is_carried_over() {
        let (dir, vault) = scratch("old");
        let old = serde_json::json!({ "logins": [
            { "id": "1", "name": "lab ssh", "user": seal("ops".as_bytes(), MARK).unwrap(), "secret": seal("old secret".as_bytes(), MARK).unwrap(), "onlyIn": "mstsc.exe" },
            { "id": "2", "name": "anywhere", "user": seal("me".as_bytes(), MARK).unwrap(), "secret": seal("typed anywhere".as_bytes(), MARK).unwrap() },
        ] });
        std::fs::write(dir.join("vault.json"), serde_json::to_string_pretty(&old).unwrap()).unwrap();
        // it is typed the way 0.3 typed it: no Enter
        let state = vault.state();
        assert!(state.open && !state.has_password);
        assert_eq!(state.logins.iter().map(|login| (login.enter, login.broken)).collect::<Vec<_>>(), [(false, false), (false, false)]);
        let record = vault.fetch("lab ssh").unwrap();
        assert_eq!((record.user(), record.secret(), record.only_in()), ("ops", "old secret", "mstsc.exe"));
        drop(record);
        // adding a login leaves the old ones as they were written
        vault.add(&LAB).unwrap();
        assert!(file(&dir).contains(&seal("old secret".as_bytes(), MARK).unwrap()));
        // a vault password takes all of them under its key
        vault.set_password("correct horse").unwrap();
        let text = file(&dir);
        assert!(!text.contains("\"user\"") && !text.contains("\"secret\""));
        assert_eq!(vault.fetch("anywhere").unwrap().secret(), "typed anywhere");
        assert_eq!(vault.fetch("lab ssh").unwrap().only_in(), "mstsc.exe");
        // the one that was typed anywhere may stay that way when it is touched (0.4.4), and can be tied down
        let id = vault.state().logins[1].id.clone();
        vault.update(&id, &Change { only_in: "", title_has: "", enter: false, secret: None }).unwrap();
        vault.update(&id, &Change { only_in: "putty", title_has: "", enter: true, secret: None }).unwrap();
        let record = vault.fetch("anywhere").unwrap();
        assert!(record.only_in() == if cfg!(windows) { "putty.exe" } else { "putty" } && record.enter() && record.secret() == "typed anywhere");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_lost_password_leaves_one_way_out() {
        let (dir, vault) = scratch("lost");
        vault.add(&LAB).unwrap();
        vault.set_password("correct horse").unwrap();
        vault.note_use(&vault.state().logins[0].id, Some("chrome.exe"));
        assert!(dir.join("vault-used.json").exists());
        let locked = Vault::open(&dir);
        assert!(locked.unlock("i forgot it").is_err());
        locked.empty().unwrap();
        let state = locked.state();
        assert!(state.open && !state.has_password && state.logins.is_empty());
        assert!(!dir.join("vault-used.json").exists());
        // and it can be filled again, with or without a password
        locked.add(&LAB).unwrap();
        assert_eq!(locked.fetch("lab servers").unwrap().user(), "ops@lab");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn when_a_password_was_last_typed_is_kept_beside_the_vault() {
        let (dir, vault) = scratch("used");
        vault.add(&LAB).unwrap();
        vault.add(&FAR).unwrap();
        let ids: Vec<String> = vault.state().logins.iter().map(|login| login.id.clone()).collect();
        assert!(vault.state().logins.iter().all(|login| login.used.is_none()));
        vault.note_use(&ids[1], Some("mstsc.exe"));
        vault.note_use(&ids[1], None);
        let state = vault.state();
        assert!(state.logins[0].used.is_none());
        let used = state.logins[1].used.clone().unwrap();
        assert_eq!((used.times, used.program.as_str()), (2, ""));
        assert!(used.last > 0);
        // it holds numbers and a program, never a name or a password
        let text = std::fs::read_to_string(dir.join("vault-used.json")).unwrap();
        assert!(!text.contains("vortex") && !text.contains("S3cret"));
        // a login that goes takes its line along
        vault.delete(&ids[1]).unwrap();
        assert!(!std::fs::read_to_string(dir.join("vault-used.json")).unwrap().contains(&ids[1]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn claude_is_told_names_and_places_and_nothing_else() {
        let (dir, vault) = scratch("told");
        assert_eq!(vault.told().unwrap(), "The vault holds no login you can use. Only the user can add one, in ClaudeDo's vault.");
        vault.add(&LAB).unwrap();
        vault.add(&FAR).unwrap();
        let told = vault.told().unwrap();
        assert_eq!(told, format!("Logins in the vault: \"lab servers\", \"vortex\" (only in {MSTSC}, only in a window with \"Vortex\" in its title)."));
        for secret in ["ops@lab", "p@ss", "adm-jan", "S3cret"] {
            assert!(!told.contains(secret));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        let rule = Rule { only_in: "mstsc.exe", title_has: "vortex" };
        let program = refusal(&No::Program(Some("chrome.exe".into())), &rule);
        assert!(program.contains("only in mstsc.exe") && program.contains("belongs to chrome.exe") && program.contains("Nothing was typed"));
        assert!(refusal(&No::Program(None), &rule).contains("cannot tell which program is in front"));
        assert!(refusal(&No::Title, &rule).contains("\"vortex\" in its title"));
        assert!(refusal(&No::Keeper, &rule).contains("A login is never typed there"));
        // no word of a password field: ClaudeDo does not look at the field
        for no in [No::Keeper, No::Program(None), No::Title] {
            assert!(!refusal(&no, &rule).contains("password field"));
        }
        // locked, and a login ClaudeDo does not trust: the user's work, not Claude's
        assert!(LOCKED_FOR_CLAUDE.contains("Only the user can unlock it") && LOCKED_FOR_CLAUDE.contains("you do not try"));
        assert!(NOT_FOR_CLAUDE.contains("Nothing was typed"));
    }

    #[test]
    fn claude_reads_who_pressed_enter() {
        assert_eq!(typed("user name", "lab", false, false), "The user name of \"lab\" went out, key by key, to the field that has the keyboard.");
        assert_eq!(typed("password", "lab", true, true), "The password of \"lab\" went out, key by key, to the field that has the keyboard, and Enter after it.");
        let own = typed("password", "lab", false, true);
        assert!(own.contains("ClaudeDo pressed Enter after it") && own.contains("Do not press Enter again"));
        // the login follows the last look at once: that look comes before the go
        assert_eq!(HOLD_MS, 0);
    }

    /// Asks Windows to seal and open a value, so it only runs when asked for
    /// by name: `cargo test -- --ignored a_value_survives_the_seal`.
    #[cfg(windows)]
    #[test]
    #[ignore = "calls Windows' data protection"]
    fn a_value_survives_the_seal() {
        let key = derive("correct horse", b"0123456789abcdef", 1000).unwrap();
        let mark = mark2(Some(&key));
        let sealed = windows_seal("p@ss w0rd!é€".as_bytes(), &mark.0).unwrap();
        assert!(!sealed.contains("p@ss"));
        assert_eq!(windows_open(&sealed, &mark.0).unwrap().0, "p@ss w0rd!é€".as_bytes());
        // not without the key, and not with the key of another password
        assert!(windows_open(&sealed, &mark2(None).0).is_err());
        let other = derive("correct hors", b"0123456789abcdef", 1000).unwrap();
        assert!(windows_open(&sealed, &mark2(Some(&other)).0).is_err());
        // a seal that was tampered with does not open
        let mut broken = sealed.clone();
        broken.replace_range(40..42, if &sealed[40..42] == "00" { "01" } else { "00" });
        assert!(windows_open(&broken, &mark.0).is_err());
    }

    /// The same with the seal of macOS, under the key in the login Keychain
    /// (made there when there is none): `cargo test -- --ignored a_value_survives_the_mac_seal`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "uses the login Keychain"]
    fn a_value_survives_the_mac_seal() {
        let key = derive("correct horse", b"0123456789abcdef", 1000).unwrap();
        let mark = mark2(Some(&key));
        let sealed = keychain::seal("p@ss w0rd!é€".as_bytes(), &mark.0).unwrap();
        assert!(!sealed.contains("p@ss"));
        assert_eq!(keychain::open(&sealed, &mark.0).unwrap().0, "p@ss w0rd!é€".as_bytes());
        // not without the key, and not with the key of another password
        assert!(keychain::open(&sealed, &mark2(None).0).is_err());
        let other = derive("correct hors", b"0123456789abcdef", 1000).unwrap();
        assert!(keychain::open(&sealed, &mark2(Some(&other)).0).is_err());
        // a seal that was tampered with does not open
        let mut broken = sealed.clone();
        broken.replace_range(40..42, if &sealed[40..42] == "00" { "01" } else { "00" });
        assert!(keychain::open(&broken, &mark.0).is_err());
    }

    fn work_link() -> onepass::Link {
        let mut link = onepass::Link { account: "ACCOUNT1".into(), email: "me@work.example".into(), enter: true, ..onepass::Link::default() };
        link.rules.insert("item1".into(), onepass::Exception { off: false, only_in: "mstsc.exe".into(), title_has: "jump".into(), enter: false });
        link.rules.insert("item2".into(), onepass::Exception { off: true, ..onepass::Exception::default() });
        link
    }

    #[test]
    fn the_link_with_1password_is_sealed_like_a_login() {
        let (dir, vault) = scratch("link");
        assert!(matches!(vault.tie(), Tie::None));
        assert!(vault.state().one_password.is_none());
        vault.add(&LAB).unwrap();
        vault.set_link(Some(&work_link())).unwrap();
        // nothing of it stands in the file as it is
        let text = file(&dir);
        assert!(text.contains("\"onepassword\"") && !text.contains("ACCOUNT1") && !text.contains("me@work") && !text.contains("mstsc"));
        let Tie::Open(link) = vault.tie() else { panic!("the link does not open") };
        assert_eq!(link, work_link());
        let head = vault.state().one_password.unwrap();
        assert_eq!(head, TieHead { open: true, broken: false, email: "me@work.example".into(), enter: true, own: 2, off: 1 });
        // changed inside its seal
        vault
            .change_link(|link| {
                link.enter = false;
                link.rules.remove("item2");
                Ok(())
            })
            .unwrap();
        let Tie::Open(link) = vault.tie() else { panic!("the link does not open") };
        assert!(!link.enter && link.rules.len() == 1);
        // the vault's own logins are untouched
        assert_eq!(vault.fetch("lab servers").unwrap().secret(), "p@ss w0rd!é€");
        // taken away
        vault.set_link(None).unwrap();
        assert!(matches!(vault.tie(), Tie::None) && vault.state().one_password.is_none());
        assert_eq!(vault.change_link(|_| Ok(())), Err(NOT_LINKED.to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_link_with_1password_follows_the_vault_password() {
        let (dir, vault) = scratch("link-password");
        vault.set_link(Some(&work_link())).unwrap();
        vault.set_password("correct horse").unwrap();
        assert!(matches!(vault.tie(), Tie::Open(_)));
        // locked: it is there, and nothing of it can be read or used
        vault.lock();
        assert!(matches!(vault.tie(), Tie::Shut));
        assert_eq!(vault.state().one_password, Some(TieHead::default()));
        assert_eq!(vault.set_link(None), Err(LOCKED.to_string()));
        // a new vault password seals it again
        vault.unlock("correct horse").unwrap();
        vault.change_password("correct horse", "battery staple").unwrap();
        let Tie::Open(link) = vault.tie() else { panic!("the link does not open") };
        assert_eq!(link, work_link());
        vault.lock();
        vault.unlock("battery staple").unwrap();
        assert!(matches!(vault.tie(), Tie::Open(_)));
        // emptying the vault takes it away
        vault.empty().unwrap();
        assert!(matches!(vault.tie(), Tie::None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_link_changed_outside_claudedo_is_not_used() {
        let (dir, vault) = scratch("link-changed");
        vault.add(&LAB).unwrap();
        vault.set_link(Some(&work_link())).unwrap();
        // the seal of a login put where the link is: it does not open as a link
        let mut kept: Kept = read_json(&dir.join("vault.json")).unwrap();
        let login_seal = kept.logins[0].sealed.clone();
        kept.onepassword = Some(Tied { sealed: login_seal });
        write_json(&dir.join("vault.json"), &kept).unwrap();
        assert!(matches!(vault.tie(), Tie::Broken));
        assert!(vault.state().one_password.is_some_and(|head| head.broken && !head.open));
        // and a link does not open as a login either
        let mut kept: Kept = read_json(&dir.join("vault.json")).unwrap();
        let link = seal_link(&work_link(), None).unwrap();
        kept.logins[0].sealed = link.sealed;
        write_json(&dir.join("vault.json"), &kept).unwrap();
        assert!(vault.fetch("lab servers").is_err());
        // a link that does not open stops a new vault password, so it is not lost
        assert!(vault.set_password("correct horse").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn told(names: &[&str]) -> Vec<Told> {
        names.iter().map(|name| Told { name: name.to_string(), line: listed(name, "", ""), keys: String::new(), user: String::new() }).collect()
    }

    #[test]
    fn a_search_finds_something_or_nothing() {
        let logins = told(&["vcenter", "topnotes"]);
        assert!(finds_all(&logins, "top"));
        assert!(finds_all(&logins, "  VCENTER "));
        assert!(finds_all(&logins, ""));
        assert!(!finds_all(&logins, "mail"));
        assert!(!finds_all(&[], "top"));
        // part of the words is not enough: 1Password is asked again for a login added since
        assert!(!finds_all(&logins, "topnotes acceptance"));
        assert!(finds_all(&told(&["topnotes acceptance", "vcenter"]), "topnotes acceptance"));
        // nearly is not enough either: a login named that way may have been added since
        assert!(!finds_all(&told(&["topnotes acceptance"]), "topnotes acceptanse"));
        assert!(say_logins(&told(&["topnotes acceptance"]), "topnotes acceptanse", None).contains("topnotes acceptance"));
        // the same words as say_logins: what it lists, this finds
        assert!(say_logins(&logins, "mail", None).starts_with("No login matches"));
    }

    #[test]
    fn a_long_list_of_logins_is_searched() {
        assert_eq!(say_logins(&told(&["vcenter", "topnotes"]), "", None), "Logins in the vault: \"vcenter\", \"topnotes\".");
        assert_eq!(say_logins(&told(&["vcenter", "topnotes"]), "  TOP ", None), "Logins that match \"TOP\", the best first: \"topnotes\".");
        assert!(say_logins(&told(&["vcenter"]), "mail", None).starts_with("No login matches \"mail\" in its name, its user name, its 1Password vault, its web address or its tags."));
        assert_eq!(say_logins(&[], "", None), "The vault holds no login you can use. Only the user can add one, in ClaudeDo's vault.");
        // past the most, Claude is asked to search
        let many: Vec<String> = (0..=MOST_TOLD).map(|n| format!("server {n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let said = say_logins(&told(&many), "", None);
        assert!(said.starts_with(&format!("There are {} logins", MOST_TOLD + 1)) && !said.contains("server 1"));
        assert!(say_logins(&told(&many), "server 10", None).contains(": \"server 10\", \"server 100\""));
        // a search that finds more than the most gives the best and counts the rest
        let said = say_logins(&told(&many), "server", None);
        assert!(said.contains("\"server 0\"") && said.ends_with(" And 1 more: search with more words to see them."), "{said}");
        // a sentence goes behind it, and a search cannot put a quote in it
        assert!(say_logins(&told(&["vcenter"]), "", Some("Note.")).ends_with(". Note."));
        assert!(say_logins(&told(&["vcenter"]), "a\"b", None).contains("\"a b\""));
        // where it may be typed goes with the name
        assert_eq!(listed("jump", "mstsc.exe", "lab"), "\"jump\" (only in mstsc.exe, only in a window with \"lab\" in its title)");
    }

    /// Logins as 1Password gives them: a name, the line Claude reads, and the
    /// vault, the web address and the tags a search looks in.
    fn from_1password() -> Vec<Told> {
        let mut logins = told(&["vcenter", "prxy_ldap"]);
        for (name, line, keys) in [
            ("srv4242", "\"srv4242\" (1Password vault xyhosting)", "1password xyhosting  "),
            ("XY Hosting", "\"XY Hosting\" (1Password vault Infra, password only)", "1password Infra  "),
            ("Mail admin", "\"Mail admin\" (1Password vault Infra, portal.example.nl)", "1password Infra portal.example.nl group-a"),
            ("Café Zuid wifi", "\"Café Zuid wifi\" (1Password vault Private)", "1password Private  "),
        ] {
            logins.push(Told { name: name.into(), line: line.into(), keys: keys.into(), user: String::new() });
        }
        logins
    }

    #[test]
    fn a_search_finds_the_name_however_it_is_written() {
        let logins = from_1password();
        // the name the answer puts first
        let first = |search: &str| {
            let said = say_logins(&logins, search, None);
            said.split_once("the best first: \"").and_then(|(_, rest)| rest.split_once('"')).map(|(name, _)| name.to_string()).unwrap_or(said)
        };
        // capitals, spaces, hyphens and run together: the same login
        for search in ["xyhosting", "XY Hosting", "xy-hosting", "XY_HOSTING", "hosting xy", "the xy hosting login", "Xyhosting wachtwoord"] {
            assert_eq!(first(search), "XY Hosting", "{search}");
        }
        // a letter or two off, in a longer word
        for search in ["xyhostng", "xy hostign", "hostting"] {
            assert_eq!(first(search), "XY Hosting", "{search}");
        }
        // the vault, the web address and the tags are searched as well
        assert!(say_logins(&logins, "xyhosting", None).contains("\"srv4242\""));
        for search in ["portal.example.nl", "example portal", "group-a"] {
            assert_eq!(first(search), "Mail admin", "{search}");
        }
        // accents make no difference
        assert_eq!(first("cafe zuid"), "Café Zuid wifi");
        // the best first: the name before the vault, a whole word before a part
        assert_eq!(
            say_logins(&logins, "XY", None),
            "Logins that match \"XY\", the best first: \"XY Hosting\" (1Password vault Infra, password only), \"prxy_ldap\", \"srv4242\" (1Password vault xyhosting)."
        );
        // no login has every word: the ones with the most of them, and Claude is told so
        assert_eq!(
            say_logins(&logins, "xy hosting production", None),
            "No login matches all of \"xy hosting production\". These match 2 of its 3 words, the best first: \"XY Hosting\" (1Password vault Infra, password only), \"srv4242\" (1Password vault xyhosting)."
        );
        // a near miss counts only for a word that no login has as it is
        assert_eq!(say_logins(&told(&["mail", "mall"]), "mail", None), "Logins that match \"mail\", the best first: \"mail\".");
        assert_eq!(say_logins(&told(&["mall"]), "mail", None), "Logins that match \"mail\", the best first: \"mall\".");
        assert_eq!(first("infr"), "XY Hosting");
        // "login" alone is still a search; a search of nothing but gaps lists them all
        assert!(say_logins(&logins, "login", None).starts_with("No login matches \"login\""));
        assert!(say_logins(&logins, " - ", None).starts_with("Logins in the vault: "));
    }

    #[test]
    fn a_search_finds_the_user_name_without_telling_it() {
        let mut logins = Vec::new();
        for (name, line, keys, user) in [
            ("srv4242", "\"srv4242\" (1Password vault xyhosting)", "1password xyhosting  ", "Administrator"),
            ("prxy", "\"prxy\" (1Password vault Employee)", "1password Employee  ", "XYHOSTING\\jan.jansen"),
            ("City Council", "\"City Council\" (1Password vault Employee)", "1password Employee  ", "jan.jansen@xy.nl"),
            ("vcenter", "\"vcenter\"", "", ""),
        ] {
            logins.push(Told { name: name.into(), line: line.into(), keys: keys.into(), user: user.into() });
        }
        // a word of the user name finds the login, before one that has it only as its vault
        assert_eq!(
            say_logins(&logins, "xyhosting", None),
            "Logins that match \"xyhosting\", the best first: \"prxy\" (1Password vault Employee, its user name matches), \"srv4242\" (1Password vault xyhosting)."
        );
        // the domain with it, and the user name in a domain style
        assert!(say_logins(&logins, "xyhosting.lan", None).contains("\"prxy\" (1Password vault Employee, its user name matches)"));
        assert!(say_logins(&logins, "jan.jansen xyhosting", None).starts_with("Logins that match \"jan.jansen xyhosting\", the best first: \"prxy\""));
        // the user name itself is never in what Claude reads
        for search in ["xyhosting", "jan", "jansen", "xy.nl", "administrator"] {
            let said = say_logins(&logins, search, None);
            assert!(!said.contains("jan.jansen") && !said.contains("Administrator") && !said.contains("XYHOSTING"), "{search}: {said}");
        }
        // a login without brackets gets them
        assert_eq!(with_user_match("\"vcenter\""), "\"vcenter\" (its user name matches)");
    }

    #[test]
    fn near_misses_are_counted_in_letters() {
        assert_eq!(apart("hosting", "hosting", 2), 0);
        assert_eq!(apart("hosting", "hostng", 2), 1);
        assert_eq!(apart("hosting", "hostign", 2), 2);
        assert_eq!(apart("vcenter", "topnotes", 2), 3);
        assert_eq!(apart("a", "abcdef", 2), 3);
        assert_eq!(words_in("XY-Hosting (prod) Café"), vec!["xy", "hosting", "prod", "cafe"]);
    }
}