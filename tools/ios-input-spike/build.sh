#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Fetch the pinned backend and apply the documented build adjustments.
python3 prepare.py

# Homebrew Rust includes rust-src, but no iOS standard library.
# Keep the workaround local to this command and this throwaway probe.
export IPHONEOS_DEPLOYMENT_TARGET=17.0
if command -v rustup >/dev/null 2>&1; then
    rustup target add aarch64-apple-ios-sim
    cargo build --target aarch64-apple-ios-sim --lib
else
    RUSTC_BOOTSTRAP=1 cargo build -Z build-std=std,panic_abort \
        --target aarch64-apple-ios-sim --lib
fi

# Package the static Rust library in a simulator-only app.
spike_lib="$PWD/target/aarch64-apple-ios-sim/debug"
xcodegen generate --spec ios/project.yml
xcodebuild -project ios/ImInputSpike.xcodeproj \
    -scheme ImInputSpike -configuration Debug \
    -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath ios/build \
    "INPUT_STATIC_LIB=$spike_lib/libim_ios_input_spike.a" build
