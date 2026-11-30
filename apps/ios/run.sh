#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Select an existing booted simulator; never touch a physical device.
ios_device="${1:-booted}"
ios_app="$PWD/build/simulator/Build/Products"
ios_app="$ios_app/Debug-iphonesimulator/Im.app"
test -d "$ios_app"
xcrun simctl install "$ios_device" "$ios_app"
# Read the built identity: local signing can override the project default.
ios_bundle=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' \
  "$ios_app/Info.plist")
xcrun simctl launch --terminate-running-process \
  "$ios_device" "$ios_bundle"
if [ -d "$(xcode-select -p)/../Applications/DeviceHub.app" ]; then
  open "$(xcode-select -p)/../Applications/DeviceHub.app"
else
  open -a Simulator
fi
