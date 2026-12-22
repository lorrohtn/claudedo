//! What ClaudeDo makes sure of before it starts anything, on a Mac: the
//! counterpart of trust.rs, which is about Windows.
//!
//! What is the same: the variables that make Node.js or Claude Code load
//! code are taken out of ClaudeDo's own environment first thing
//! (`clean_start`), and the helper sidecar.mjs only runs while it reads as
//! the one this program was built with (`file_is`).
//!
//! What is not done here: who signed Node.js, Claude Code or the command line
//! of 1Password is not checked before they are started, and a file cannot be
//! held against change while it runs (`hold` only opens it). A Node.js from
//! Homebrew or nvm carries no name of a maker, and people use ClaudeDo with
//! those. The log says so at the start of a task (engine.rs).

use std::path::{Path, PathBuf};

/// Does a variable of this name make Node.js or Claude Code (built on Bun)
/// load code, open a port for a debugger or run from another place?
fn unwanted(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("BUN_INSPECT") || matches!(name.as_str(), "NODE_OPTIONS" | "NODE_PATH" | "NODE_REPL_EXTERNAL_MODULE" | "NODE_COMPILE_CACHE" | "BUN_OPTIONS" | "BUN_BE_BUN")
}

/// Take those out of this program's own environment. Called first thing in
/// `main`, before a second thread exists. Gives back their names, for the log.
pub fn clean_start() -> Vec<String> {
    let names: Vec<String> = std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).filter(|name| unwanted(name)).collect();
    for name in &names {
        std::env::remove_var(name);
    }
    names
}

/// Does this text read as the one this program was built with? Only the way
/// a line ends may differ, and a mark at the very start.
fn same_text(on_disk: &str, built_in: &str) -> bool {
    let lines = |text: &str| text.replace("\r\n", "\n");
    lines(on_disk.trim_start_matches('\u{feff}')) == lines(built_in)
}

/// Is this file on disk still the one this program was built with?
pub fn file_is(path: &Path, built_in: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|on_disk| same_text(&on_disk, built_in))
}

/// A file that was opened. A Mac does not keep other programs from changing it.
pub struct Held(#[allow(dead_code)] std::fs::File);

pub fn hold(path: &Path) -> Option<Held> {
    std::fs::File::open(path).ok().map(Held)
}

/// Where programs for every user are. Only asked for where the command line
/// of 1Password is looked for.
#[allow(dead_code)]
pub fn program_files() -> PathBuf {
    PathBuf::from("/Applications")
}

pub const NODE: [&str; 2] = ["OpenJS Foundation", "Node.js Foundation"];
pub const CLAUDE: [&str; 1] = ["Anthropic, PBC"];
pub const ONEPASSWORD: [&str; 2] = ["Agilebits", "AgileBits Inc."];

/// Is this name one of these makers?
#[cfg_attr(not(test), allow(dead_code))]
pub fn is_one_of(name: &str, makers: &[&str]) -> bool {
    makers.iter().any(|maker| maker.eq_ignore_ascii_case(name.trim()))
}

/// May ClaudeDo start this program? On a Mac: when it is there. Its signature
/// is not looked at (see above).
pub fn signed_by(path: &Path, _makers: &[&str], what: &str) -> Result<(), String> {
    if path.is_file() {
        Ok(())
    } else {
        Err(format!("ClaudeDo does not start {what}: {} cannot be read.", path.display()))
    }
}

pub fn signed_by_now(path: &Path, makers: &[&str], what: &str) -> Result<(), String> {
    signed_by(path, makers, what)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_loads_code_goes_and_the_rest_stays() {
        for name in ["NODE_OPTIONS", "node_path", "BUN_INSPECT_BRK", "BUN_OPTIONS"] {
            assert!(unwanted(name), "{name}");
        }
        for name in ["PATH", "HOME", "HTTPS_PROXY", "NODE_EXTRA_CA_CERTS"] {
            assert!(!unwanted(name), "{name}");
        }
    }

    #[test]
    fn a_file_is_known_by_what_it_says() {
        assert!(same_text("a\r\nb\n", "a\nb\n") && same_text("\u{feff}a", "a"));
        assert!(!same_text("a\nb", "a\nc"));
    }
}
