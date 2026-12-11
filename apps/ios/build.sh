#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# The default is a local simulator build with no signing identity.
ios_kind="${1:-simulator}"
case "$ios_kind" in
  simulator)
    ios_target=aarch64-apple-ios-sim
    ios_sdk=iphonesimulator
    ios_destination='generic/platform=iOS Simulator'
    ;;
  device)
    ios_target=aarch64-apple-ios
    ios_sdk=iphoneos
    ios_destination='generic/platform=iOS'
    ;;
  *) echo 'usage: build.sh [simulator|device]' >&2; exit 2 ;;
esac
python3 prepare.py
export IPHONEOS_DEPLOYMENT_TARGET=17.0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/rust/target}"

# Homebrew Rust has rust-src but may lack the Apple target libraries.
if command -v rustup >/dev/null 2>&1; then
  rustup target add "$ios_target"
  cargo build --manifest-path rust/Cargo.toml --target "$ios_target"
else
  RUSTC_BOOTSTRAP=1 cargo build -Z build-std=std,panic_abort \
    --manifest-path rust/Cargo.toml --target "$ios_target"
fi
# Keep the IDE library path aligned with this build's selected cache.
python3 - <<'PYCONFIG'
from pathlib import Path
import os
p = Path("Local.xcconfig")
lines = p.read_text().splitlines() if p.exists() else []
lines = [s for s in lines if not s.startswith("IM_RUST_TARGET_DIR =")]
lines.append("IM_RUST_TARGET_DIR = " + os.environ["CARGO_TARGET_DIR"])
p.write_text("\n".join(lines) + "\n")
PYCONFIG
xcodegen generate --spec project.yml
xcodebuild -project Im.xcodeproj -scheme Im -configuration Debug \
  -sdk "$ios_sdk" -destination "$ios_destination" \
  -derivedDataPath "build/$ios_kind" \
  -clonedSourcePackagesDirPath "build/tor-packages/SourcePackages" \
  CODE_SIGNING_ALLOWED=NO \
  "IM_RUST_LIBRARY=$CARGO_TARGET_DIR/$ios_target/debug/libim_ios.a" build
