#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/tests/settings"
if [ "$#" -ne 1 ]; then
    echo 'usage: test-settings.sh SIMULATOR-UUID' >&2
    exit 2
fi
xcodegen generate --spec project.yml
exec caffeinate -i xcodebuild -project SettingsTests.xcodeproj \
    -scheme SettingsTests -destination "id=$1" \
    -derivedDataPath build -parallel-testing-enabled NO test
