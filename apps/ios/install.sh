#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Require an explicit phone to avoid installing on the wrong device.
if [[ $# != 1 ]]; then
  echo 'usage: install.sh DEVICE-ID' >&2
  exit 2
fi
ios_device="$1"

# Xcode uses the team, bundle ID, and library from Local.xcconfig.
xcodebuild -project Im.xcodeproj -scheme Im -configuration Debug \
  -sdk iphoneos -destination "id=$ios_device" \
  -derivedDataPath build/signed -allowProvisioningUpdates \
  -allowProvisioningDeviceRegistration CODE_SIGNING_ALLOWED=YES build

# CoreDevice transport calls use its current UUID, not the Xcode UDID.
ios_details=$(mktemp -t im-ios-device)
trap 'rm -f "$ios_details"' EXIT
xcrun devicectl device info details --device "$ios_device" \
  --json-output "$ios_details" > /dev/null
ios_transport=$(python3 - "$ios_details" <<'PYDEVICE'
import json
import sys
with open(sys.argv[1]) as stream:
    print(json.load(stream)["result"]["identifier"])
PYDEVICE
)

# Updating the same bundle keeps its existing app container.
ios_app=build/signed/Build/Products/Debug-iphoneos/Im.app
ios_bundle=$(/usr/libexec/PlistBuddy \
  -c 'Print :CFBundleIdentifier' "$ios_app/Info.plist")
xcrun devicectl device install app --device "$ios_transport" "$ios_app"
xcrun devicectl device process launch --device "$ios_transport" "$ios_bundle"
