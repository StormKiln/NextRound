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
sdk=$(xcrun --sdk iphonesimulator --show-sdk-version)
status=0
# Between them, the two devices cover the oldest and newest systems that this Xcode can test.
for choice in 'iPhone newest' 'iPad oldest'; do
  read -r family age <<< "$choice"
  device=$(xcrun simctl list devices available --json | python3 scripts/ios-simulator.py "$family" "$age" "$sdk")
  echo "::group::$family simulator $device ($age iOS up to $sdk)"
  xcrun simctl bootstatus "$device" -b
  # A reinstall forgets earlier permission answers and saved data.
  xcrun simctl uninstall "$device" com.stormkiln.nextround || true
  xcrun simctl install "$device" "$app"
  # Streamed because the simulator discards these messages within minutes.
  xcrun simctl spawn "$device" log stream --style compact --level debug \
    --predicate 'subsystem == "com.stormkiln.nextround" OR
      (subsystem CONTAINS[c] "usernotifications" AND (process == "SpringBoard" OR eventMessage CONTAINS "com.stormkiln.nextround"))' \
    > "$results/$family.log" &
  stream=$!
  xcodebuild test-without-building -project tests/ios/NextRoundUITests.xcodeproj \
    -scheme NextRoundUITests -destination "id=$device" -derivedDataPath "$results/build" \
    -resultBundlePath "$results/$family.xcresult" || status=1
  kill "$stream" || true
  xcrun xcresulttool export attachments --path "$results/$family.xcresult" \
    --output-path "$results/$family" || true
  if [ "$status" -ne 0 ]; then
    head -300 "$results/$family.log" | cut -c1-400 || true
    # Artifacts are not always reachable, so put small copies of the screens in the log.
    find "$results/$family" -type f -name '*.png' | while read -r shot; do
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
