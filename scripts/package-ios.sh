#!/usr/bin/env bash
# Build, sign and verify the iPhone and iPad app for App Store Connect.
set -euo pipefail
umask 077
: "${RUNNER_TEMP:?CI runner required}"
: "${APPLE_TEAM_ID:?Missing APPLE_TEAM_ID}"
: "${IOS_DIST_CERT_P12_BASE64:?Missing Apple Distribution certificate}"
: "${IOS_DIST_CERT_PASSWORD:?Missing Apple Distribution certificate password}"
: "${IOS_PROVISIONING_PROFILE_BASE64:?Missing iOS App Store provisioning profile}"
export TESTFLIGHT_DIR="$RUNNER_TEMP/nextround-testflight"
mkdir -p "$TESTFLIGHT_DIR"
trap 'rm -f "$TESTFLIGHT_DIR/app.p12"' EXIT
printf '%s' "$IOS_DIST_CERT_P12_BASE64" | base64 --decode > "$TESTFLIGHT_DIR/app.p12"
printf '%s' "$IOS_PROVISIONING_PROFILE_BASE64" | base64 --decode > "$TESTFLIGHT_DIR/profile.mobileprovision"
# Export the public certificate only.
/usr/bin/openssl pkcs12 -in "$TESTFLIGHT_DIR/app.p12" -nokeys -clcerts \
  -passin env:IOS_DIST_CERT_PASSWORD -out "$TESTFLIGHT_DIR/app.pem"
rm -f "$TESTFLIGHT_DIR/app.p12"
python3 scripts/ios-signing.py
umask 022
[ ! -f "$TESTFLIGHT_DIR/ios-entitlements.plist" ] || export NEXTROUND_IOS_ENTITLEMENTS="$TESTFLIGHT_DIR/ios-entitlements.plist"
make ios-project
# The Tauri CLI signs from a temporary keychain that it creates from these variables and then deletes.
IOS_CERTIFICATE="$IOS_DIST_CERT_P12_BASE64" IOS_CERTIFICATE_PASSWORD="$IOS_DIST_CERT_PASSWORD" \
  IOS_MOBILE_PROVISION="$IOS_PROVISIONING_PROFILE_BASE64" \
  make build-ios IOS_ARGS="--export-method app-store-connect --config $TESTFLIGHT_DIR/tauri.ios-store.json"
rm -rf testflight && mkdir testflight
cp apps/nextround/src-tauri/gen/apple/build/arm64/NextRound.ipa testflight/NextRound.ipa
ditto -x -k testflight/NextRound.ipa "$TESTFLIGHT_DIR/ipa"
app="$TESTFLIGHT_DIR/ipa/Payload/NextRound.app"
codesign --verify --deep --strict "$app"
codesign -d --entitlements :- "$app" > "$TESTFLIGHT_DIR/signed-entitlements.plist"
python3 scripts/check-ios-app.py "$app" "$TESTFLIGHT_DIR"
cp "$TESTFLIGHT_DIR/metadata.json" testflight/metadata.json
git rev-parse HEAD > testflight/commit.txt
(cd testflight && shasum -a 256 NextRound.ipa > SHA256SUMS)
