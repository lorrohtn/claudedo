#!/bin/bash
# Build the macOS download of ClaudeDo: release/ClaudeDo_<version>_aarch64.dmg
#
# What it does:
#   1. installs the engine's packages (npm ci in engine/)
#   2. puts an arm64 Node.js in engine/bin/node, so nothing has to be
#      installed beside ClaudeDo on the Macs it goes to
#   3. checks the speech model in src-tauri/voice/ggml-small.bin
#   4. builds in a copy of the source under the temporary folder, so the paths
#      a compiler writes into the program name no folder of yours, and
#      writes ~/.cargo and ~/.rustup as `cargo` and `rustup`
#   5. leaves the DMG in release/ and says where
#
# Needs: Xcode command line tools, CMake, Rust (rustup), the Tauri CLI
# (cargo install tauri-cli --version "^2"), Node.js 18.14+ and npm.
#
# The DMG is signed ad hoc, not with an Apple Developer ID: a Mac that
# downloads it asks the user to allow it once (see README.md, macOS).

set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

say() { printf '\n==> %s\n' "$*"; }

[ "$(uname -s)" = Darwin ] || { echo "Run this on a Mac."; exit 1; }
command -v cargo >/dev/null || export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "Rust is not installed: brew install rustup && rustup default stable"; exit 1; }
cargo tauri --version >/dev/null 2>&1 || { echo "The Tauri CLI is missing: cargo install tauri-cli --version \"^2\" --locked"; exit 1; }
command -v node >/dev/null || { echo "Node.js is not installed."; exit 1; }
command -v swiftc >/dev/null || { echo "The Xcode command line tools are missing: xcode-select --install"; exit 1; }
command -v cmake >/dev/null || { echo "CMake is missing (the speech recogniser is built with it): brew install cmake"; exit 1; }

say "engine packages"
(cd engine && npm ci --no-audit --no-fund)

say "Node.js for the app ($(node -v), arm64)"
mkdir -p engine/bin
node_path="$(command -v node)"
if lipo -archs "$node_path" 2>/dev/null | grep -qw arm64; then
  if lipo -archs "$node_path" | grep -qw x86_64; then
    lipo "$node_path" -thin arm64 -output engine/bin/node
  else
    cp "$node_path" engine/bin/node
  fi
else
  echo "This Node.js has no arm64 part: install the official macOS installer from nodejs.org."
  exit 1
fi
chmod 755 engine/bin/node
# Homebrew's Node.js loads libraries of Homebrew (libuv, icu4c, ...), which
# the Macs ClaudeDo goes to don't have: only those of macOS itself may be named.
if otool -L engine/bin/node | tail -n +2 | grep -vE '^[[:space:]]*(/usr/lib/|/System/Library/)' >/dev/null; then
  echo "This Node.js ($node_path) needs libraries outside macOS: install the official macOS installer from nodejs.org and put it first on the PATH."
  exit 1
fi

say "speech model"
model=src-tauri/voice/ggml-small.bin
want=1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b
if [ ! -s "$model" ] || [ "$(shasum -a 256 "$model" | cut -d' ' -f1)" != "$want" ]; then
  echo "Put ggml-small.bin in src-tauri/voice/ first (README.md, Build, step 2)."
  exit 1
fi

say "building in a temporary copy"
work="$(mktemp -d "${TMPDIR:-/tmp}/claudedo-build.XXXXXX")"
trap 'for disk in $(held 2>/dev/null); do hdiutil detach "$disk" -force >/dev/null 2>&1; done; rm -rf "$work"' EXIT
# (anchored with /: a folder named release deeper down, in node_modules, stays;
# the helper is built again by build.rs in the copy)
rsync -a --exclude .git --exclude /src-tauri/target --exclude /release --exclude /engine/bin/mac-helper "$root/" "$work/claudedo/"
# One argument per field, split by the unit separator: a folder with a space
# in its name stays one argument.
sep=$'\x1f'
# the oldest macOS ClaudeDo runs on, for the C++ of the recogniser as well
export MACOSX_DEPLOYMENT_TARGET=13.5
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=cargo${sep}--remap-path-prefix=$HOME/.rustup=rustup${sep}--remap-path-prefix=$work/claudedo=claudedo"
tauri() { (cd "$work/claudedo/src-tauri" && cargo tauri "$@"); }
# the disks of the build that hdiutil still has attached
held() { hdiutil info | awk -v w="$work" '/image-path/ {p=$0} /^\/dev\/disk[0-9]+\t/ && index(p, w) {print $1; p=""}'; }
if ! tauri build --bundles app,dmg; then
  # hdiutil sometimes cannot let go of the disk the DMG is made on ("Resource
  # busy", Spotlight looks at it): let it go, and make only the DMG again
  say "the DMG once more"
  for disk in $(held); do hdiutil detach "$disk" -force || true; done
  sleep 3
  tauri bundle --bundles dmg
fi

# nothing in the program may name a folder of yours
if grep -qaF "$HOME/" "$work/claudedo/src-tauri/target/release/claudedo"; then
  echo "The program names your home folder: it is not put in release/."
  echo "Was it stripped? Run cargo through rustup, not from the folder of a toolchain."
  exit 1
fi

version="$(node -p "require('$root/src-tauri/tauri.conf.json').version")"
mkdir -p release
dmg="$(ls "$work"/claudedo/src-tauri/target/release/bundle/dmg/*.dmg | head -1)"
cp "$dmg" "release/ClaudeDo_${version}_aarch64.dmg"

say "done"
ls -lh "release/ClaudeDo_${version}_aarch64.dmg"
