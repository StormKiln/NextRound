#!/usr/bin/env bash
# Install the simulator build on an iPhone and an iPad and run the UI tests on both.
set -euo pipefail
# macOS has no `timeout`. A stuck simulator must fail here, while the job can still report it.
limit() {
  local seconds=$1 code=0
  shift
  perl -e 'alarm shift; exec @ARGV or die "$!\n"' "$seconds" "$@" || code=$?
  [ "$code" -ne 142 ] || echo "error: stopped after $seconds seconds: $1 $2 $3" >&2
  return "$code"
}
app="$PWD/apps/nextround/src-tauri/gen/apple/build/arm64-sim/NextRound.app"
[ -d "$app" ] || { echo "Run make build-ios-simulator first: $app is missing." >&2; exit 1; }
python3 scripts/check-ios-app.py "$app"
results="$PWD/test-results/ios"
rm -rf "$results" && mkdir -p "$results"
xcodegen generate --quiet --spec tests/ios/project.yml
limit 600 xcodebuild build-for-testing -quiet -project tests/ios/NextRoundUITests.xcodeproj \
  -scheme NextRoundUITests -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$results/build"
# On GitHub's xcode-27 image a simulator that has just booted overloads the machine for about ten
# minutes, and until then it shows no permission prompts (actions/runner-images issue 15553).
settle() {
  local load
  for _ in $(seq 60); do
    load=$(sysctl -n vm.loadavg | awk '{ print int($2) }')
    echo "$(date -u +%T) load $load"
    [ "$load" -ge 10 ] || return 0
    sleep 15
  done
  echo 'warning: the simulator is still busy; testing anyway' >&2
}
sdk=$(xcrun --sdk iphonesimulator --show-sdk-version)
status=0
for family in iPhone iPad; do
  device=$(xcrun simctl list devices available --json | python3 scripts/ios-simulator.py "$family" "$sdk")
  echo "::group::$family simulator $device (iOS up to $sdk)"
  if ! limit 420 xcrun simctl bootstatus "$device" -b; then
    status=1
    limit 60 xcrun simctl shutdown "$device" || true
    echo '::endgroup::'
    continue
  fi
  [ -z "${CI:-}" ] || settle
  # A reinstall forgets earlier permission answers and saved data.
  limit 60 xcrun simctl uninstall "$device" com.stormkiln.nextround || true
  limit 180 xcrun simctl install "$device" "$app" || status=1
  # Streamed because the simulator discards these messages within minutes.
  xcrun simctl spawn "$device" log stream --style compact --level debug \
    --predicate 'subsystem == "com.stormkiln.nextround" OR
      (subsystem CONTAINS[c] "usernotifications" AND (process == "SpringBoard" OR eventMessage CONTAINS "com.stormkiln.nextround"))' \
    > "$results/$family.log" &
  stream=$!
  limit 960 xcodebuild test-without-building -project tests/ios/NextRoundUITests.xcodeproj \
    -scheme NextRoundUITests -destination "id=$device" -derivedDataPath "$results/build" \
    -resultBundlePath "$results/$family.xcresult" || status=1
  kill "$stream" || true
  limit 180 xcrun xcresulttool export attachments --path "$results/$family.xcresult" \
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
  limit 60 xcrun simctl shutdown "$device" || true
  echo '::endgroup::'
done
rm -rf "$results/build"
exit "$status"
