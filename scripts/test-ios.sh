#!/usr/bin/env bash
# Install the simulator build on an iPhone and an iPad and run the UI tests on both.
set -euo pipefail
app="$PWD/apps/nextround/src-tauri/gen/apple/build/arm64-sim/NextRound.app"
[ -d "$app" ] || { echo "Run make build-ios-simulator first: $app is missing." >&2; exit 1; }
python3 scripts/check-ios-app.py "$app"
results="$PWD/test-results/ios"
rm -rf "$results" && mkdir -p "$results"
xcodegen generate --quiet --spec tests/ios/project.yml
xcodebuild build-for-testing -quiet -project tests/ios/NextRoundUITests.xcodeproj \
  -scheme NextRoundUITests -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$results/build"
status=0
for family in iPhone iPad; do
  device=$(xcrun simctl list devices available --json | python3 scripts/ios-simulator.py "$family")
  echo "::group::$family simulator $device"
  xcrun simctl bootstatus "$device" -b
  # A reinstall forgets earlier permission answers and saved data.
  xcrun simctl uninstall "$device" com.stormkiln.nextround || true
  xcrun simctl install "$device" "$app"
  xcodebuild test-without-building -project tests/ios/NextRoundUITests.xcodeproj \
    -scheme NextRoundUITests -destination "id=$device" -derivedDataPath "$results/build" \
    -resultBundlePath "$results/$family.xcresult" || status=1
  xcrun xcresulttool export attachments --path "$results/$family.xcresult" \
    --output-path "$results/$family" || true
  if [ "$status" -ne 0 ]; then
    xcrun simctl spawn "$device" log show --last 10m --style compact \
      --predicate '(process == "NextRound" AND subsystem == "") OR
        (subsystem CONTAINS[c] "usernotifications" AND eventMessage CONTAINS "com.stormkiln.nextround")' \
      > "$results/$family.log" || true
    head -200 "$results/$family.log" | cut -c1-400 || true
    # Artifacts are not always reachable, so put a small copy of the failing screen in the log.
    find "$results/$family" -type f ! -name '*.*' -size +0 | while read -r shot; do
      file --brief --mime-type "$shot" | grep -q '^image/' || continue
      sips -Z 640 -s format jpeg -s formatOptions 40 "$shot" --out "$results/shot.jpg" > /dev/null || continue
      echo "screenshot $(basename "$shot")"
      base64 -i "$results/shot.jpg" | fold -w 200
      echo "end screenshot"
    done || true
  fi
  xcrun simctl shutdown "$device" || true
  echo '::endgroup::'
done
rm -rf "$results/build"
exit "$status"
