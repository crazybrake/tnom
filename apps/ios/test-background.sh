#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/tests/background"

# This host uses synthetic API replies and never opens a real profile.
if [ "$#" -ne 1 ]; then
    echo 'usage: test-background.sh SIMULATOR-UUID' >&2
    exit 2
fi
xcodegen generate --spec project.yml
exec caffeinate -i xcodebuild -project BackgroundTests.xcodeproj \
    -scheme BackgroundTests -destination "id=$1" \
    -derivedDataPath build -parallel-testing-enabled NO test
