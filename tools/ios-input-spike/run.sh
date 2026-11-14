#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Use the caller's simulator, or the already booted simulator.
spike_device="${1:-booted}"
spike_app="$PWD/ios/build/Build/Products"
spike_app="$spike_app/Debug-iphonesimulator/ImInputSpike.app"
test -d "$spike_app"
xcrun simctl install "$spike_device" "$spike_app"
xcrun simctl launch "$spike_device" local.im.input-spike
# Xcode 27 exposes simulator windows through Device Hub.
spike_xcode="$(xcode-select -p)/.."
if [ -d "$spike_xcode/Applications/DeviceHub.app" ]; then
    open "$spike_xcode/Applications/DeviceHub.app"
else
    open -a Simulator
fi
