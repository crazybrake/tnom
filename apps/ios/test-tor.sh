#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
if [ "$#" -ne 1 ]; then
    echo 'usage: test-tor.sh SIMULATOR-UUID' >&2
    exit 2
fi
xcodegen generate --spec tests/tor/project.yml
exec caffeinate -i xcodebuild -project tests/tor/TorTests.xcodeproj \
    -scheme TorTests -destination "id=$1" \
    -derivedDataPath tests/tor/build \
    -clonedSourcePackagesDirPath build/tor-packages/SourcePackages \
    -parallel-testing-enabled NO test
