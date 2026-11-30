#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Run on an explicit simulator, in an isolated app with no profile.
if [ "$#" -ne 1 ]; then
  echo 'usage: test-keyboard.sh SIMULATOR-UUID' >&2
  exit 2
fi
python3 prepare.py
export IPHONEOS_DEPLOYMENT_TARGET=17.0
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/rust/target}"
ios_manifest="$PWD/tests/keyboard/Cargo.toml"
ios_target=aarch64-apple-ios-sim
if command -v rustup >/dev/null 2>&1; then
  rustup target add "$ios_target"
  caffeinate -i cargo build --offline --manifest-path "$ios_manifest" \
    --target "$ios_target"
else
  RUSTC_BOOTSTRAP=1 caffeinate -i cargo build \
    -Z build-std=std,panic_abort --offline --manifest-path "$ios_manifest" --target "$ios_target"
fi
xcodegen generate --spec tests/keyboard/project.yml
ios_library="$CARGO_TARGET_DIR/$ios_target/debug"
ios_library="$ios_library/libim_ios_keyboard_tests.a"
exec caffeinate -i xcodebuild \
  -project tests/keyboard/KeyboardFixture.xcodeproj \
  -scheme KeyboardTests -destination "id=$1" \
  -derivedDataPath tests/keyboard/build -parallel-testing-enabled NO \
  "KEYBOARD_STATIC_LIB=$ios_library" \
  CODE_SIGNING_ALLOWED=NO test
