<div align="center">

<img src="assets/title.svg" alt="ClaudeDo" width="664">

### Hand Claude the keyboard and mouse of your PC, one task at a time.

Press <kbd>Home</kbd>, type or say what you want done, and watch it happen.<br>
Press <kbd>Esc</kbd> at any moment and every key is yours again.

<br>

![Platform](https://img.shields.io/badge/platform-Windows%2010%20%C2%B7%2011%20%C2%B7%20macOS-9146ff?style=for-the-badge&labelColor=0c0914)
![Tauri](https://img.shields.io/badge/built%20with-Tauri%202-9146ff?style=for-the-badge&labelColor=0c0914)
![Rust](https://img.shields.io/badge/core-Rust-9146ff?style=for-the-badge&labelColor=0c0914)
[![License](https://img.shields.io/badge/license-MIT-9146ff?style=for-the-badge&labelColor=0c0914)](LICENSE)
<br>
![Claude Agent SDK](https://img.shields.io/badge/engine-Claude%20Agent%20SDK-b592ff?style=for-the-badge&labelColor=0c0914)
![whisper.cpp](https://img.shields.io/badge/speech-whisper.cpp%2C%20on%20the%20PC-b592ff?style=for-the-badge&labelColor=0c0914)
![Unofficial](https://img.shields.io/badge/status-unofficial-46357a?style=for-the-badge&labelColor=0c0914)

<br>

[**Overview**](#overview) &nbsp;&middot;&nbsp;
[**Keys**](#keys) &nbsp;&middot;&nbsp;
[**How it works**](#how-it-works) &nbsp;&middot;&nbsp;
[**Safety**](#safety) &nbsp;&middot;&nbsp;
[**Requirements**](#requirements) &nbsp;&middot;&nbsp;
[**Build**](#build) &nbsp;&middot;&nbsp;
[**Layout**](#layout)

</div>

> [!IMPORTANT]
> ClaudeDo is not made by, endorsed by or affiliated with Anthropic. "Claude" is a trademark of Anthropic.
> ClaudeDo lets an AI model act on your computer. Read [Safety](#safety) before you use it.

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>I</b> &nbsp;&nbsp; █▓▒░

</div>

## Overview

ClaudeDo is a small window for Windows that waits on top, out of the taskbar, until you call it. You give it a task in plain words. Claude looks at the screen, clicks, scrolls and types, step by step, until the task is done. Meanwhile ClaudeDo steps aside and draws a line around the screen with the step it is at.

| &nbsp; | What it does |
|:--|:--|
| **One&nbsp;task&nbsp;at&nbsp;a&nbsp;time** | Each task runs in a process of its own. <kbd>Esc</kbd> ends it, and everything it started, at once. |
| **Talk&nbsp;instead&nbsp;of&nbsp;type** | <kbd>End</kbd> starts and stops the microphone. Speech becomes text on the PC itself with whisper.cpp, and the text appears while you talk. The sound never leaves the PC and is never saved. |
| **A&nbsp;vault&nbsp;for&nbsp;logins** | Logins are sealed with Windows DPAPI and, if you set one, a vault password. Claude only ever gets their names. When Claude needs one, ClaudeDo types it itself: the user name and password never reach Claude, Anthropic, a chat or the log. |
| **1Password** | Linked once, ClaudeDo asks the 1Password CLI for one field at the moment it types it, and keeps nothing. |
| **Rules&nbsp;of&nbsp;your&nbsp;own** | Standing instructions for Claude, a choice of model and effort, and switches for PowerShell, files, system tools and web search. |
| **Made&nbsp;to&nbsp;be&nbsp;looked&nbsp;at** | Any colour from a colour wheel, dark or light, and seven moving ASCII backgrounds or none, under a title set in a TheDraw font from the DOS art scene. |

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>II</b> &nbsp;&nbsp; █▓▒░

</div>

## Keys

```text
   ╔════════════╗        ╔════════════╗        ╔════════════╗
   ║    HOME    ║        ║    END     ║        ║    ESC     ║
   ╚════════════╝        ╚════════════╝        ╚════════════╝
    show or hide          start and             stop the task
    the window            stop talking          and all it started
```

<kbd>Home</kbd> and <kbd>End</kbd> can be set to other keys in Settings. <kbd>Esc</kbd> is always the stop. The tray icon quits ClaudeDo.

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>III</b> &nbsp;&nbsp; █▓▒░

</div>

## How it works

```text
              ╔═════════════════════════════╗
     you ───► ║        claudedo.exe         ║  the window, the vault, the
              ║                             ║  settings and the stop (Esc)
              ╚══════════════╤══════════════╝
                             │  one process per task
              ╔══════════════▼══════════════╗
              ║    engine / sidecar.mjs     ║  Claude Agent SDK
              ╚══════════════╤══════════════╝
                             │
              ╔══════════════▼══════════════╗        screenshots
              ║         Claude Code         ║ ─────────────────────►  Anthropic
              ╚═══════╤═════════════╤═══════╝
                      │             │
       look and click │             │ keys and logins
                      ▼             ▼
              ╔══════════════╗ ╔══════════════╗
              ║  Windows-MCP ║ ║   keys.ps1   ║  started by claudedo.exe,
              ╚══════════════╝ ╚══════════════╝  the only way keys are pressed
```

Every step Claude asks for is weighed by `claudedo.exe` before it runs: what the switches in Settings allow, whether <kbd>Esc</kbd> can still be heard, which window is in front. Windows-MCP only looks, clicks and scrolls. Every key goes through ClaudeDo's own script, which the program compares with the copy built into it before each use.

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>IV</b> &nbsp;&nbsp; █▓▒░

</div>

## Safety

> [!TIP]
> **Anthropic never gets your passwords.** Claude only ever sees the names of your logins. When it needs one, ClaudeDo itself takes the user name and password from the vault or from 1Password and types them, past Claude: they are never sent to Claude or Anthropic, and never written into a chat or the log. The one way a password could still reach Anthropic is on a screenshot, if it is typed into a field that shows its text instead of dots (see "Typed passwords" below).

> [!WARNING]
> **Screenshots go to Anthropic.** Whatever is on the screen while Claude works is in them: open documents, chats, tickets, other people's data.

- **Typed passwords.** ClaudeDo types a login into the field that has the keyboard. If the login is tied to a program or to words in a window title, it types only there, and it never types while 1Password or Windows Hello is in front. It does not check what kind of field has the keyboard. Claude is told to click the password field first; if it types into a field that shows text, the password is on the next screenshot.
- **Claude acts with your rights.** It can click and type and, if you switch them on, run PowerShell and change files. Use ClaudeDo only on computers and accounts where you are allowed to, and watch it work.
- **Security software** may report it: it is an unsigned program in a user folder that registers keys, sends keys through PowerShell and takes screenshots. On a managed PC, ask your IT or security team first.
- **The log** (`%APPDATA%\com.claudedo.app\claudedo.log`) is made never to hold a password. It holds what happened and how long it took, and the error lines of Claude Code and Windows-MCP, which can name a window or quote text from the screen.

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>V</b> &nbsp;&nbsp; █▓▒░

</div>

## Requirements

| For | What | Version and notes |
|:--|:--|:--|
| **Running** | Windows | 10 or 11, 64-bit, with the WebView2 runtime (part of Windows 11) |
| | Node.js | 18.14 or newer, on the `PATH` |
| | Windows&#8209;MCP | installed as a [uv](https://docs.astral.sh/uv/) tool with `uv tool install windows-mcp`, so that `%USERPROFILE%\.local\bin\windows-mcp.exe` exists |
| | Claude | an account that can use Claude Code. ClaudeDo has a sign-in of its own (Settings, Sign in), apart from any other Claude Code on the PC |
| | Speech | a processor with AVX2 |
| **Building** | Rust | stable, with the MSVC toolchain |
| | C++ | Visual Studio 2022 Build Tools with "Desktop development with C++", which brings CMake |
| | Tauri&nbsp;CLI | version 2: `cargo install tauri-cli --version "^2"` |

Claude Code itself comes along with the Claude Agent SDK in `engine/node_modules`.

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>VI</b> &nbsp;&nbsp; █▓▒░

</div>

## Build

**1. Install the packages of the engine.**

```powershell
cd engine
npm ci
cd ..
```

**2. Fetch the speech model.** Download [`ggml-small.bin`](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin) into `src-tauri\voice\` and check it:

```text
size     487,601,967 bytes
sha256   1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b
```

**3. Build.**

```powershell
cd src-tauri
cargo tauri build
```

The installer lands in `src-tauri\target\release\bundle\nsis\`. It installs for the current user only, in `%LOCALAPPDATA%\ClaudeDo`, and asks for no administrator rights.

<details>
<summary><b>Keep the folder names of your PC out of the program file</b></summary>
<br>

A compiler writes the paths of the source files into the program, and those paths name your folders. Build with these flags to have them written as `cargo`, `rustup` and `claudedo` instead. `build.rs` does the same for the C++ part.

```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo --remap-path-prefix=$env:USERPROFILE\.rustup=rustup --remap-path-prefix=$((Resolve-Path ..).Path)=claudedo"
cargo tauri build
```

</details>

### Test and preview

```powershell
cargo test --manifest-path src-tauri\Cargo.toml
node tools\md-test.mjs ui\js\markdown.js
node tools\serve.mjs
```

The last one serves the window with made-up data at `http://localhost:4320`, so the design can be looked at in a browser. Add `?vault=open`, `?onepassword=ready`, `?theme=gold` and the like to the address; `ui\js\preview.js` lists them all.

<br>

### macOS

ClaudeDo also runs on a Mac with Apple Silicon (M1 or newer), macOS 13.5 or newer. The parts that are Windows' own have a Mac counterpart:

| On Windows | On a Mac |
|:--|:--|
| Windows-MCP | `engine/mac-mcp.mjs` with `engine/mac-helper.swift`: the same tool names, so the same rules apply |
| `keys.ps1` | key presses through macOS itself (CGEvent), in the program |
| DPAPI | a key in the login Keychain |
| Windows Hello | Touch ID |
| a job object | a process group, ended as a whole by <kbd>Esc</kbd> |
| the Run key | a LaunchAgent, "Open at login" |

**Install the download.** Open `ClaudeDo_<version>_aarch64.dmg` and drag ClaudeDo to Applications. The app is not signed with an Apple Developer ID, so macOS refuses it the first time: open System Settings, Privacy & Security, scroll down to "ClaudeDo was blocked" and click **Open Anyway**. Or run once in Terminal:

```bash
xattr -dr com.apple.quarantine /Applications/ClaudeDo.app
```

Then allow ClaudeDo under **Accessibility** and **Screen & System Audio Recording** in Privacy & Security, when it asks, and sign in under Settings, Sign in. Node.js comes inside the app. <kbd>Home</kbd> and <kbd>End</kbd> are <kbd>fn</kbd>+<kbd>←</kbd> and <kbd>fn</kbd>+<kbd>→</kbd> on a Mac keyboard.

After installing a newer version, macOS no longer recognises it as the ClaudeDo it gave those permissions to, even where the switches still show on: remove ClaudeDo with **−** under Accessibility and Screen & System Audio Recording, and allow it again.

**Build the download.** With the Xcode command line tools, CMake (`brew install cmake`), Rust, the Tauri CLI and Node.js from the official installer of nodejs.org (it goes into the app; Homebrew's needs libraries of Homebrew) installed, and the speech model in `src-tauri/voice/`:

```bash
tools/mac-dist.sh
```

The DMG lands in `release/`.

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>VII</b> &nbsp;&nbsp; █▓▒░

</div>

## Layout

```text
claudedo
├── assets                the title at the top of this page (tools\make-title.mjs)
├── engine
│   ├── sidecar.mjs       the link to Claude Code, one process per task
│   └── keys.ps1          the only way ClaudeDo presses keys
├── src-tauri
│   ├── src               the program in Rust: window, run, vault, keys, speech, stop
│   ├── installer         the NSIS script of the installer
│   ├── vendor            whisper.cpp 1.9.6, unchanged, with only its CPU backend
│   └── voice             the speech model goes here (see Build)
├── tools                 preview server, Markdown tests, icons, installer check
└── ui                    the window: plain HTML, CSS and JavaScript, no framework
```

Your data stays in `%APPDATA%\com.claudedo.app`: the settings, the chats, the sealed vault and the log.

<br>

<div align="center">

░▒▓█ &nbsp;&nbsp; <b>VIII</b> &nbsp;&nbsp; █▓▒░

</div>

## Third-party

| Project | Used for | License |
|:--|:--|:--|
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp) | speech recognition | MIT |
| Whisper "small" model | by OpenAI | MIT |
| [Inter](https://rsms.me/inter/) and OpenDyslexic | fonts, see `ui\fonts\README.txt` | SIL Open Font License 1.1 |
| UG Fortress | the TheDraw font of the title | from the DOS art scene |
| [Tauri](https://tauri.app) | the window and the installer | MIT or Apache 2.0 |
| [Claude Agent SDK](https://www.npmjs.com/package/@anthropic-ai/claude-agent-sdk) | the link to Claude Code | Anthropic's terms |

## License

ClaudeDo's own code is released under the [MIT License](LICENSE). The parts made by others keep their own licenses, as listed under [Third-party](#third-party): whisper.cpp in `src-tauri\vendor` carries its own `LICENSE`, and the Claude Agent SDK and Claude Code, which `npm ci` fetches, fall under Anthropic's terms.

<br>

<div align="center">

░▒▓████████████████████████████████████▓▒░

<sub>ClaudeDo is unofficial and not affiliated with Anthropic.</sub>

</div>
