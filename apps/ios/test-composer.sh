#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/tests/composer"

# The fixture contains no profile, signing details, or network service.
if [ "$#" -ne 1 ]; then
    echo 'usage: test-composer.sh SIMULATOR-UUID' >&2
    exit 2
fi
xcodegen generate --spec project.yml
exec caffeinate -i xcodebuild -project ComposerTests.xcodeproj \
    -scheme ComposerTests -destination "id=$1" \
    -derivedDataPath build -parallel-testing-enabled NO test
