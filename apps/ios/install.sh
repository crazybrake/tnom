#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

usage() {
  echo 'usage: install.sh [--prepare-only|--install-only] [DEVICE-ID]'
}
ios_mode=all
ios_device=
while [[ $# -gt 0 ]]; do
  case "$1" in
    --prepare-only|--install-only)
      if [[ "$ios_mode" != all ]]; then usage >&2; exit 2; fi
      ios_mode="${1#--}"
      ;;
    --help) usage; exit 0 ;;
    -*) usage >&2; exit 2 ;;
    *)
      if [[ -n "$ios_device" ]]; then usage >&2; exit 2; fi
      ios_device="$1"
      ;;
  esac
  shift
done
if [[ -z "$ios_device" && -f Device.local ]]; then
  ios_device="$(cat Device.local)"
fi
if [[ -z "$ios_device" || "$ios_device" == -* ||
      "$ios_device" =~ [[:space:]] ]]; then
  echo 'Set a device ID in apps/ios/Device.local or pass DEVICE-ID.' >&2
  exit 2
fi

# Xcode uses the team, bundle ID, and library from Local.xcconfig.
if [[ "$ios_mode" != install-only ]]; then
  xcodebuild -project Im.xcodeproj -scheme Im -configuration Debug \
    -sdk iphoneos -destination "id=$ios_device" \
    -derivedDataPath build/signed \
    -clonedSourcePackagesDirPath build/tor-packages/SourcePackages \
    -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
    CODE_SIGNING_ALLOWED=YES build
fi
if [[ "$ios_mode" == prepare-only ]]; then exit 0; fi

ios_app=build/signed/Build/Products/Debug-iphoneos/Im.app
if [[ ! -d "$ios_app" ]]; then
  echo 'No signed iPhone build. Run make ios-build first.' >&2
  exit 1
fi
ios_unsigned=build/device/Build/Products/Debug-iphoneos/Im.app/Im
if [[ "$ios_mode" == install-only ]] &&
   python3 - "$ios_unsigned" "$ios_app/Im" <<'PYCURRENT'
from pathlib import Path
import sys
unsigned, signed = map(Path, sys.argv[1:])
newer = unsigned.is_file() and (
    not signed.is_file()
    or unsigned.stat().st_mtime_ns > signed.stat().st_mtime_ns
)
raise SystemExit(0 if newer else 1)
PYCURRENT
then
  echo 'A newer device build exists. Run make ios-sign first.' >&2
  exit 1
fi
codesign --verify --deep --strict "$ios_app"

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
xcrun devicectl device install app --device "$ios_transport" "$ios_app"
echo 'Installed the signed iPhone build. The app was not launched.'
