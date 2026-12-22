#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/tests/settings"
if [ "$#" -ne 2 ] || [[ "$2" != local.im.settings-acceptance* ]]; then
    echo 'usage: test-settings-host.sh SIMULATOR-UUID FIXTURE-BUNDLE' >&2
    exit 2
fi
xcodegen generate --spec project.yml
exec caffeinate -i xcodebuild -project SettingsTests.xcodeproj \
    -scheme SettingsTests -destination "id=$1" \
    -derivedDataPath build-host -parallel-testing-enabled NO \
    "IM_SETTINGS_ACTUAL_HOST=$2" \
    -only-testing:SettingsUITests/SettingsActualHostTests test
