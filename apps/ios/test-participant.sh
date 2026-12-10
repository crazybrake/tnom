#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/tests/participant"

# The native fixture has no profile or network service.
if [ "$#" -ne 1 ]; then
    echo 'usage: test-participant.sh SIMULATOR-UUID' >&2
    exit 2
fi
xcodegen generate --spec project.yml
exec caffeinate -i xcodebuild -project ParticipantTests.xcodeproj \
    -scheme ParticipantTests -destination "id=$1" \
    -derivedDataPath build -parallel-testing-enabled NO test
