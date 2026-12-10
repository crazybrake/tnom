#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/tests/message-menu"

# This host has synthetic messages and no profile or network service.
if [ "$#" -ne 1 ]; then
    echo 'usage: test-message-menu.sh SIMULATOR-UUID' >&2
    exit 2
fi
xcodegen generate --spec project.yml
exec caffeinate -i xcodebuild -project MessageMenuTests.xcodeproj \
    -scheme MessageMenuTests -destination "id=$1" \
    -derivedDataPath build -parallel-testing-enabled NO test
