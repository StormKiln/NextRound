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
      --predicate '(process == "NextRound" AND NOT subsystem BEGINSWITH "com.apple.WebKit") OR
        (process IN {"SpringBoard", "usernotificationsd"} AND eventMessage CONTAINS "com.stormkiln.nextround"
          AND category CONTAINS[c] "notification")' > "$results/$family.log" || true
    tail -150 "$results/$family.log" || true
  fi
  xcrun simctl shutdown "$device" || true
  echo '::endgroup::'
done
rm -rf "$results/build"
exit "$status"
