#!/usr/bin/env bash
# Runs the Swift package's tests (mobile/swift) on an iOS simulator: the first available
# iPhone. Build the XCFramework first with mobile/scripts/build-ios.sh.
set -euo pipefail

cd "$(dirname "$0")/../swift"

if [[ ! -d OutcomeHip4FFI.xcframework ]]; then
  echo "no OutcomeHip4FFI.xcframework: run mobile/scripts/build-ios.sh first" >&2
  exit 1
fi

picked=$(xcrun simctl list devices available --json | python3 -I -c '
import json, sys
devices = json.load(sys.stdin)["devices"]
def version(runtime):
    return [int(part) for part in runtime.rsplit(".iOS-", 1)[1].split("-") if part.isdigit()]
# The newest iOS runtime first.
for runtime in sorted((r for r in devices if ".SimRuntime.iOS-" in r), key=version, reverse=True):
    for device in devices[runtime]:
        if device.get("isAvailable") and device["name"].startswith("iPhone"):
            print(device["udid"], device.get("state") or "unknown", device["name"], sep="\t")
            sys.exit(0)
sys.exit("no available iPhone simulator")
')
IFS=$'\t' read -r udid state name <<<"$picked"
echo "device   $name ($udid, $state)"
# xcodebuild boots the device if needed; this covers an interrupted run. A device that was
# already booted (likely the one a developer has open) is left as it was.
if [[ "$state" != Booted ]]; then
  trap 'xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true' EXIT
fi

schemes=$(xcodebuild -list 2>/dev/null)
scheme=
for candidate in OutcomeHip4-Package OutcomeHip4; do
  if grep -qx "[[:space:]]*$candidate" <<<"$schemes"; then
    scheme=$candidate
    break
  fi
done
if [[ -z "$scheme" ]]; then
  echo "neither scheme OutcomeHip4-Package nor OutcomeHip4 in:" >&2
  echo "$schemes" >&2
  exit 1
fi
echo "scheme   $scheme"

xcodebuild test -scheme "$scheme" -destination "id=$udid"
