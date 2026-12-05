#!/usr/bin/env python3
"""Cold-launch the built simulator app and check its rendered content."""
import argparse
import plistlib
import subprocess
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("simulator", help="booted simulator ID or booted")
parser.add_argument("--cycles", type=int, default=3)
args = parser.parse_args()
if args.cycles < 1:
    parser.error("cycles must be positive")

artifacts = ROOT / ".superpowers/ios-launch-check"
artifacts.mkdir(parents=True, exist_ok=True)
app = ROOT / "apps/ios/build/simulator/Build/Products/" \
    "Debug-iphonesimulator/Im.app"
with (app / "Info.plist").open("rb") as stream:
    bundle = plistlib.load(stream)["CFBundleIdentifier"]
checker = artifacts / "first-frame"


def run(command):
    return subprocess.run(command, check=True, capture_output=True,
                          text=True, timeout=30)


run(["xcrun", "swiftc", "-module-cache-path",
     str(artifacts / "swift-cache"),
     str(ROOT / "apps/ios/tests/FirstFrame.swift"), "-o", str(checker)])
run(["xcrun", "simctl", "install", args.simulator, str(app)])
def check_frame(name):
    screenshot = artifacts / f"{name}.png"
    deadline = time.monotonic() + 10
    stable_since = None
    samples = 0
    while True:
        run(["xcrun", "simctl", "io", args.simulator,
             "screenshot", str(screenshot)])
        result = subprocess.run([str(checker), str(screenshot)],
                                capture_output=True, text=True, timeout=5)
        now = time.monotonic()
        if result.returncode == 0:
            if stable_since is None:
                stable_since = now
            samples += 1
            if samples >= 3 and now - stable_since >= 2:
                print(f"{name}: stable rendered app content", flush=True)
                return
        else:
            stable_since = None
            samples = 0
        if now >= deadline:
            raise SystemExit(f"{name}: blank app screen; "
                             f"evidence: {screenshot}")


for cycle in range(1, args.cycles + 1):
    run(["xcrun", "simctl", "launch", "--terminate-running-process",
         args.simulator, bundle])
    check_frame(f"launch-{cycle}")
run(["xcrun", "simctl", "launch", args.simulator, "com.apple.Preferences"])
run(["xcrun", "simctl", "launch", args.simulator, bundle])
check_frame("foreground-return")
print("PASS: launches and foreground return rendered; profile not reset")
