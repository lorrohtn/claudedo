//! What is built besides the program itself: the speech recogniser that turns
//! what the user says into text (src/voice.rs, since 0.4.3).
//!
//! `vendor/whisper.cpp` holds the source of whisper.cpp as its makers released
//! it (version 1.9.6, unchanged; only the folders a build needs). It is built
//! here with CMake into static libraries that become part of claudedo.exe:
//! for the processor only, without a graphics card, without OpenMP, and
//! without the examples, of which one is a server. `src/voice_shim.cpp` holds
//! the few calls ClaudeDo makes into it.
//!
//! This script starts CMake and the C++ compiler. CMake starts the build
//! tools of Visual Studio and, where git is installed, asks git which commit
//! the source is at (whisper.cpp's own build files do that; the source is in
//! no repository, so the answer is none). Nothing is read from the network.
//!
//! Since 0.5.1 this script also tells the linker where Windows may look for
//! the libraries claudedo.exe needs: in the system folder only (`system_only`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // One answer for both halves of the program: the Rust half, which the
    // Tauri build script links, and the recogniser, which is built below.
    let within = runtime_within();
    system_only();
    voice(within);
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        mac_helper();
    }
    let windows = tauri_build::WindowsAttributes::new().static_vc_runtime(within);
    if let Err(error) = tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)) {
        println!("{error:#}");
        std::process::exit(1);
    }
}

/// The program gets the Windows libraries it is linked to from the system
/// folder only (since 0.5.1). ClaudeDo is installed in a folder the user can
/// write in, and so can any program that runs as that user. Left to itself
/// Windows looks next to claudedo.exe first for most of those libraries: a
/// file of the right name put there would be loaded into the program that
/// holds the key of the vault. With this flag the folder of the program is
/// not looked in for them at all.
///
/// Every library the program names is one of Windows' own
/// (`node tools/dll-check.mjs <program file>` reads that from the file).
/// The one that comes from elsewhere, the newer comctl32, is found through
/// the program's manifest, before Windows looks in any folder. The test
/// program is linked the same way, so a test run shows that a program linked
/// like this starts on the PC it is built on. What this does not cover: a
/// library that is asked for by name while the program runs. ClaudeDo's own
/// code does not do that; the web view of Windows loads its own files by
/// their full path.
fn system_only() {
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // 0x800: LOAD_LIBRARY_SEARCH_SYSTEM32
        println!("cargo:rustc-link-arg=/DEPENDENTLOADFLAG:0x800");
    }
}

/// Is the Visual C++ runtime linked into the program, so that claudedo.exe
/// needs no Visual C++ files on the PC it is installed on? Yes, in every kind
/// of build, tests included. It is decided here and nowhere else: the answer
/// goes to the Tauri build script, which would otherwise read it from
/// tauri.conf.json (`build > windows > staticVCRuntime`), and to the two C++
/// builds below. A recogniser built for the other runtime still links, but
/// claudedo.exe then needs msvcp140.dll on the PC: that is how the first build
/// of 0.4.3 came out, seen in its import table. The environment variable of
/// older Tauri versions still says no, as the Tauri build script reads it.
fn runtime_within() -> bool {
    println!("cargo:rerun-if-env-changed=STATIC_VCRUNTIME");
    env::var_os("STATIC_VCRUNTIME").map_or(true, |set| set != "false")
}

/// CMake as the Build Tools of Visual Studio bring it along, for a PC that
/// has no CMake of its own on the path. Nothing is started to find it: the
/// folders it is installed in are looked at.
fn cmake_of_visual_studio() -> Option<PathBuf> {
    let roots = ["ProgramFiles(x86)", "ProgramFiles"].into_iter().filter_map(env::var_os).map(PathBuf::from);
    for root in roots {
        for year in ["2022", "18"] {
            for edition in ["BuildTools", "Community", "Professional", "Enterprise"] {
                let cmake = root.join("Microsoft Visual Studio").join(year).join(edition).join("Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe");
                if cmake.is_file() {
                    return Some(cmake);
                }
            }
        }
    }
    None
}

/// Is there a program of this name on the path?
fn on_path(program: &str) -> bool {
    env::var_os("PATH").is_some_and(|path| env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// The folder under `dir` that holds this file, however deep.
fn folder_of(dir: &Path, file: &str) -> Option<PathBuf> {
    let mut deeper = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            deeper.push(path);
        } else if path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(file)) {
            return Some(dir.to_path_buf());
        }
    }
    deeper.iter().find_map(|dir| folder_of(dir, file))
}

fn voice(within: bool) {
    let source = Path::new("vendor/whisper.cpp");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/CMakeLists.txt");
    println!("cargo:rerun-if-changed=vendor/whisper.cpp/CMakeLists.txt");
    println!("cargo:rerun-if-changed=vendor/whisper.cpp/include/whisper.h");
    println!("cargo:rerun-if-changed=vendor/whisper.cpp/src/whisper.cpp");
    println!("cargo:rerun-if-changed=src/voice_shim.cpp");
    println!("cargo:rerun-if-env-changed=CMAKE");

    if env::var_os("CMAKE").is_none() && !on_path("cmake.exe") {
        if let Some(cmake) = cmake_of_visual_studio() {
            env::set_var("CMAKE", cmake);
        }
    }

    // The recogniser gets the same C runtime as the program it becomes part
    // of (`runtime_within`). Linked in, the C++ library goes in as well.
    let runtime = if within { "MultiThreaded" } else { "MultiThreadedDLL" };

    // The compiler writes the paths of the files it builds into the program,
    // in the messages of a check that fails, and those paths name the folders
    // of whoever built it. Here the folder of the source becomes `claudedo`.
    // A folder with a space in its name is left as it is: the flags are one
    // line of words.
    let pathmap = env::var("CARGO_MANIFEST_DIR")
        .ok()
        .and_then(|dir| Path::new(&dir).parent().map(|root| root.display().to_string()))
        .filter(|root| !root.contains(' '))
        .map(|root| ["/experimental:deterministic".to_string(), format!("/pathmap:{root}=claudedo")]);
    // (the compiler takes the second only together with the first)
    let extra = pathmap.as_ref().map(|flags| format!(" {}", flags.join(" "))).unwrap_or_default();

    // Always built for speed, whatever the program itself is built for. The
    // flags are all named here: left to itself the `cmake` crate hands CMake
    // the flags of a Rust build without the ones that ask for speed, and the
    // recogniser would be many times slower. And never as a debug build: that
    // would bring a second, debug C runtime into the program.
    // Built from the folder above it (vendor/CMakeLists.txt): then whisper.cpp
    // writes nothing into its own source folder.
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let mut config = cmake::Config::new("vendor");
    config
        .profile("Release")
        // only the recogniser itself: not `parakeet`, the other one in there
        .build_target("whisper");
    if msvc {
        config
            .define("CMAKE_POLICY_DEFAULT_CMP0091", "NEW")
            .define("CMAKE_MSVC_RUNTIME_LIBRARY", runtime)
            .define("CMAKE_C_FLAGS", format!("/DWIN32 /D_WINDOWS /utf-8 /MP{extra}"))
            .define("CMAKE_CXX_FLAGS", format!("/DWIN32 /D_WINDOWS /EHsc /utf-8 /MP{extra}"))
            .define("CMAKE_C_FLAGS_RELEASE", "/O2 /Ob2 /DNDEBUG")
            .define("CMAKE_CXX_FLAGS_RELEASE", "/O2 /Ob2 /DNDEBUG");
    } else {
        // macOS: the processor only (no Metal, no BLAS), as on Windows
        config
            .define("CMAKE_C_FLAGS_RELEASE", "-O3 -DNDEBUG")
            .define("CMAKE_CXX_FLAGS_RELEASE", "-O3 -DNDEBUG")
            .define("GGML_METAL", "OFF")
            .define("GGML_BLAS", "OFF")
            .define("GGML_ACCELERATE", "OFF");
    }
    let built = config
        .define("BUILD_SHARED_LIBS", "OFF")
        // the source is the release itself, so it carries the release's name
        .define("WHISPER_BUILD_IS_DEV", "OFF")
        .define("WHISPER_BUILD_TESTS", "OFF")
        .define("WHISPER_BUILD_EXAMPLES", "OFF")
        .define("WHISPER_BUILD_SERVER", "OFF")
        .define("WHISPER_ALL_WARNINGS", "OFF")
        .define("GGML_ALL_WARNINGS", "OFF")
        // the processor only, and its own threads
        .define("GGML_OPENMP", "OFF")
        .define("GGML_CCACHE", "OFF")
        // Not tuned to the PC it is built on by trying things out on it: the
        // instructions are named. AVX2 with FMA, F16C and BMI2, which nearly
        // every PC that runs Windows 11 has. voice.rs asks the processor for
        // them before it listens, and says so where they are missing.
        .define("GGML_NATIVE", "OFF")
        .build();

    // the libraries stay where they were built: nothing is installed
    let build = built.join("build");
    for library in ["whisper", "ggml", "ggml-cpu", "ggml-base"] {
        let file = if msvc { format!("{library}.lib") } else { format!("lib{library}.a") };
        let folder = folder_of(&build, &file).unwrap_or_else(|| panic!("{file} was not built under {}", build.display()));
        println!("cargo:rustc-link-search=native={}", folder.display());
        println!("cargo:rustc-link-lib=static={library}");
    }

    let mut shim = cc::Build::new();
    if msvc {
        for flag in pathmap.iter().flatten() {
            shim.flag(flag);
        }
        shim.flag("/utf-8");
    }
    shim.cpp(true)
        .std("c++17")
        .static_crt(within)
        .opt_level(2)
        .debug(false)
        .define("NDEBUG", None)
        .file("src/voice_shim.cpp")
        .include(source.join("include"))
        .include(source.join("ggml/include"))
        .warnings(false)
        .compile("claudedo_voice");
}

/// macOS: the native half of ClaudeDo's eyes and mouse (engine/mac-mcp.mjs),
/// built from engine/mac-helper.swift with the Swift compiler of the Xcode
/// command line tools into engine/bin/mac-helper, where the engine folder
/// (and with it the app bundle) takes it along.
fn mac_helper() {
    let source = Path::new("../engine/mac-helper.swift");
    println!("cargo:rerun-if-changed=../engine/mac-helper.swift");
    let target = Path::new("../engine/bin/mac-helper");
    // Built only when it is missing or older than its source: the Tauri build
    // script watches the whole engine folder (a resource), so a helper written
    // on every run would have every next build run this script again.
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    if let (Some(built), Some(written)) = (modified(target), modified(source)) {
        if built >= written {
            return;
        }
    }
    let _ = fs::create_dir_all("../engine/bin");
    let status = std::process::Command::new("swiftc")
        // the oldest macOS ClaudeDo runs on (tauri.macos.conf.json)
        .args(["-O", "-target", "arm64-apple-macos13.5", "-o"])
        .arg(target)
        .arg(source)
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => panic!("swiftc could not build engine/mac-helper.swift ({status})"),
        Err(error) => panic!("swiftc was not found: install the Xcode command line tools with `xcode-select --install` ({error})"),
    }
}
