#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Use an explicit simulator; this host never opens a real profile.
if [ "$#" -ne 1 ]; then
    echo 'usage: test-input.sh SIMULATOR-UUID' >&2
    exit 2
fi
xcodegen generate --spec tests/project.yml
exec caffeinate -i xcodebuild \
    -project tests/NativeInputTests.xcodeproj \
    -scheme NativeInputTests -destination "id=$1" \
    -derivedDataPath tests/build -parallel-testing-enabled NO test
