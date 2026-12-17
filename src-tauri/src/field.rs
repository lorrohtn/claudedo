//! Where the keyboard is, at the moment a login is about to be typed.
//!
//! Before a login out of the vault or out of 1Password is typed, ClaudeDo
//! looks for itself at which window is in front, and does not leave that to
//! Claude: the program it belongs to and its title (guard.rs). A login can
//! be tied to both. A login is never typed into 1Password or into the
//! Windows Hello prompt it asks the user with.
//!
//! ClaudeDo does not ask what kind of field has the keyboard: it puts the
//! login where Claude put the keyboard. The user asked for that (14-12-2026).
//!
//! On macOS the program is the name of the application the window in front
//! belongs to, in small letters ("google chrome"), and its title is empty
//! where the user has not allowed ClaudeDo to record the screen (guard.rs).

use crate::guard;

/// Where the keyboard is: the window in front.
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    /// The number Windows knows the window in front by. Only ever compared:
    /// is the same window still in front a moment later? 0: no window.
    pub number: isize,
    /// The file name of the program that window belongs to, in small letters.
    pub program: Option<String>,
    pub title: String,
}

/// Where the user allows a login.
#[derive(Clone, Copy, Debug)]
pub struct Rule<'a> {
    /// Only in this program ("mstsc.exe"). Empty: any program.
    pub only_in: &'a str,
    /// Only in a window with this in its title. Empty: any window.
    pub title_has: &'a str,
}

/// Why a login is not typed.
#[derive(Clone, Debug, PartialEq)]
pub enum No {
    /// 1Password or its Windows Hello prompt is in front: no login is ever
    /// typed there (since 0.4.6).
    Keeper,
    /// The window in front belongs to another program: this one, or one
    /// Windows does not name.
    Program(Option<String>),
    /// The title of the window in front does not hold what it has to.
    Title,
}

impl No {
    /// For the log: what was wrong, without a name of a login or a title of a window.
    pub fn said(&self) -> String {
        match self {
            No::Keeper if cfg!(target_os = "macos") => "1password or its touch id prompt is in front".to_string(),
            No::Keeper => "1password or its windows hello prompt is in front".to_string(),
            No::Program(Some(program)) => format!("the window in front belongs to {program}, not to the program of the login"),
            No::Program(None) => "the program of the window in front is not known".to_string(),
            No::Title => "the title of the window in front is not the one of the login".to_string(),
        }
    }
}

/// May this login be typed where the keyboard is now? The user name and the
/// password are held to the same program and window.
pub fn decide(rule: &Rule, sight: &Sight) -> Result<(), No> {
    if sight.program.as_deref().is_some_and(guard::is_keeper) {
        return Err(No::Keeper);
    }
    if !rule.only_in.is_empty() && !same_program(rule.only_in, sight.program.as_deref()) {
        return Err(No::Program(sight.program.clone()));
    }
    if !rule.title_has.is_empty() && !sight.title.to_lowercase().contains(&rule.title_has.to_lowercase()) {
        return Err(No::Title);
    }
    Ok(())
}

/// Is the program in front the one a login is tied to? On macOS the program
/// in front is the name of an application ("google chrome"), while the vault
/// has kept the name the user wrote with ".exe" behind it ("google
/// chrome.exe", vault.rs `clean_program`): there that name counts without it.
fn same_program(only_in: &str, program: Option<&str>) -> bool {
    let Some(program) = program else { return false };
    #[cfg(not(windows))]
    if only_in.strip_suffix(".exe") == Some(program) {
        return true;
    }
    only_in == program
}

/// Where is the keyboard now: which window is in front?
pub fn look() -> Sight {
    match guard::front_window() {
        Some(window) => Sight { number: window.number, program: window.program, title: window.title },
        None => Sight { number: 0, program: None, title: String::new() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sight(program: Option<&str>, title: &str) -> Sight {
        Sight { number: 1, program: program.map(str::to_string), title: title.to_string() }
    }

    const ANYWHERE: Rule = Rule { only_in: "", title_has: "" };

    #[test]
    fn a_login_without_rules_goes_wherever_the_keyboard_is() {
        assert_eq!(decide(&ANYWHERE, &sight(Some("chrome.exe"), "Sign in")), Ok(()));
        assert_eq!(decide(&ANYWHERE, &sight(Some("mstsc.exe"), "vortex - Remote Desktop Connection")), Ok(()));
        assert_eq!(decide(&ANYWHERE, &sight(Some("windowsterminal.exe"), "ssh lab")), Ok(()));
        assert_eq!(decide(&ANYWHERE, &sight(None, "")), Ok(()));
    }

    #[test]
    fn a_login_is_held_to_its_program_and_its_window() {
        let rule = Rule { only_in: "mstsc.exe", title_has: "vortex" };
        assert_eq!(decide(&rule, &sight(Some("mstsc.exe"), "VORTEX - Remote Desktop Connection")), Ok(()));
        // another program
        assert_eq!(decide(&rule, &sight(Some("notepad.exe"), "vortex.txt - Notepad")), Err(No::Program(Some("notepad.exe".to_string()))));
        // a program Windows does not name is not the right program
        assert_eq!(decide(&rule, &sight(None, "vortex")), Err(No::Program(None)));
        // the right program, another session
        assert_eq!(decide(&rule, &sight(Some("mstsc.exe"), "callisto - Remote Desktop Connection")), Err(No::Title));
        // a part of a file name is not the file name
        let near = Rule { only_in: "mstsc.exe", title_has: "" };
        assert_eq!(decide(&near, &sight(Some("notmstsc.exe"), "")), Err(No::Program(Some("notmstsc.exe".to_string()))));
    }

    #[test]
    #[cfg(not(windows))]
    fn on_a_mac_a_login_tied_to_an_application_is_typed_in_it() {
        // the vault keeps "google chrome.exe" for what the user wrote as "Google Chrome"
        let rule = Rule { only_in: "google chrome.exe", title_has: "" };
        assert_eq!(decide(&rule, &sight(Some("google chrome"), "Sign in")), Ok(()));
        assert_eq!(decide(&rule, &sight(Some("safari"), "Sign in")), Err(No::Program(Some("safari".to_string()))));
        assert_eq!(decide(&rule, &sight(None, "Sign in")), Err(No::Program(None)));
        // a part of a name is not the name
        assert_eq!(decide(&rule, &sight(Some("chrome"), "")), Err(No::Program(Some("chrome".to_string()))));
    }

    #[test]
    fn the_log_gets_no_title_and_no_login() {
        for no in [No::Keeper, No::Program(Some("chrome.exe".into())), No::Program(None), No::Title] {
            let said = no.said();
            assert!(!said.contains("vortex") && !said.is_empty());
        }
    }

    #[test]
    fn no_login_goes_into_1password_or_its_prompt() {
        assert_eq!(decide(&ANYWHERE, &sight(Some("1password.exe"), "1Password")), Err(No::Keeper));
        assert_eq!(decide(&ANYWHERE, &sight(Some("credentialuibroker.exe"), "Windows Security")), Err(No::Keeper));
    }
}
