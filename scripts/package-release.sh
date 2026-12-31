#!/usr/bin/env bash
set -euo pipefail
script_dir="$(cd "$(dirname "$0")" && pwd)"
# The workflow can package an immutable source tag with reviewed release tooling.
cd "${NEXTROUND_SOURCE_ROOT:-$script_dir/..}"
: "${TAURI_SIGNING_PRIVATE_KEY:?Set the NextRound updater signing key}"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}"
: "${APPLE_SIGNING_IDENTITY:?Set a Developer ID Application signing identity}"
: "${NOTARYTOOL_PROFILE:?Set an existing notarytool keychain profile name}"
case "$APPLE_SIGNING_IDENTITY" in
  'Developer ID Application: '*) ;;
  *) echo 'A Developer ID Application identity is required; refusing an alternate signature.' >&2; exit 1 ;;
esac
if [ "$(uname -m)" != arm64 ]; then
  echo 'The initial release artifact must be built on Apple Silicon.' >&2; exit 1
fi
if [ -n "$(git status --porcelain)" ]; then
  echo 'Release packaging requires a clean checkout.' >&2; exit 1
fi
security find-identity -v -p codesigning | grep -F -- "$APPLE_SIGNING_IDENTITY" >/dev/null
# A keychain path is supplied only in CI; local profiles use the default keychain.
notary_args=(--keychain-profile "$NOTARYTOOL_PROFILE")
if [ -n "${NOTARYTOOL_KEYCHAIN:-}" ]; then
  notary_args+=(--keychain "$NOTARYTOOL_KEYCHAIN")
fi
make check
# Explicit configuration overrides the ad-hoc development signing identity.
sign_dir=$(mktemp -d "${TMPDIR:-/tmp}/nextround-signing.XXXXXX")
stage=''
trap 'rm -rf "$sign_dir"; if [ -n "$stage" ]; then rm -rf "$stage"; fi' EXIT
sign_config="$sign_dir/signing.json"
if [ -n "${MACOS_DEVELOPER_ID_PROFILE_BASE64:-}" ]; then
  # Without this profile the download still works, but iCloud sync is unavailable in it.
  printf '%s' "$MACOS_DEVELOPER_ID_PROFILE_BASE64" | base64 --decode > "$sign_dir/embedded.provisionprofile"
  security find-certificate -c "$APPLE_SIGNING_IDENTITY" -p | /usr/bin/openssl x509 -outform DER > "$sign_dir/certificate.der"
fi
python3 "$script_dir/cloud_signing.py" direct "$sign_dir"
printf '%s\n' 'Release stage: Build and sign application'
make build-app NEXTROUND_CONFIG_PATH="$sign_config"
app=apps/nextround/src-tauri/target/release/bundle/macos/NextRound.app
codesign --verify --deep --strict "$app"
# Authority entries are only included at verbosity 2 or greater.
codesign -dvv "$app" 2>&1 | grep -F -- "Authority=$APPLE_SIGNING_IDENTITY" >/dev/null
codesign -d --entitlements :- "$app" > "$sign_dir/signed-entitlements.plist"
python3 "$script_dir/cloud_signing.py" check "$sign_dir" "$app"
if [ -f "$sign_dir/embedded.provisionprofile" ]; then
  # macOS kills an app whose entitlements do not match its profile, which no signature check reports.
  "$app/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$app/Contents/Info.plist")" & launched=$!
  sleep 5
  kill "$launched" 2>/dev/null || true
  launch_status=0; wait "$launched" || launch_status=$?
  [ "$launch_status" -ne 137 ] || { echo 'macOS refuses to start the signed app; check the Developer ID profile.' >&2; exit 1; }
fi
mkdir -p release
if [ -e release/SHA256SUMS ]; then
  echo "Move the previous release/ output aside before packaging again." >&2; exit 1
fi
ditto -c -k --keepParent "$app" release/NextRound-notarization.zip
python3 scripts/notarize.py release/NextRound-notarization.zip release/app-notarization.json "${notary_args[@]}"
python3 -c 'import json; assert json.load(open("release/app-notarization.json"))["status"] == "Accepted", "App notarization was not accepted"'
printf '%s\n' 'Release stage: Staple and verify application'
python3 "$script_dir/staple.py" "$app"
python3 "$script_dir/staple.py" --validate "$app"
spctl --assess --type execute --verbose "$app"
stage=$(mktemp -d "${TMPDIR:-/tmp}/nextround-release.XXXXXX")
ditto "$app" "$stage/NextRound.app"
ln -s /Applications "$stage/Applications"
version=$(node -p 'JSON.parse(require("fs").readFileSync("package.json","utf8")).version')
dmg="release/NextRound_${version}_aarch64.dmg"
printf '%s\n' 'Release stage: Create disk image'
hdiutil create -volname NextRound -srcfolder "$stage" -ov -format UDZO "$dmg"
printf '%s\n' 'Release stage: Sign disk image'
codesign --force --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$dmg"
printf '%s\n' 'Release stage: Upload disk image for notarization'
python3 scripts/notarize.py "$dmg" release/dmg-notarization.json "${notary_args[@]}"
python3 -c 'import json; assert json.load(open("release/dmg-notarization.json"))["status"] == "Accepted", "DMG notarization was not accepted"'
printf '%s\n' 'Release stage: Staple and verify disk image'
python3 "$script_dir/staple.py" "$dmg"
python3 "$script_dir/staple.py" --validate "$dmg"
spctl --assess --type open --context context:primary-signature --verbose "$dmg"
# Package only after stapling the app; sign these final archive bytes.
printf '%s\n' 'Release stage: Sign and verify updater archive'
archive="release/NextRound_${version}_aarch64.app.tar.gz"
tar -czf "$archive" -C "$(dirname "$app")" NextRound.app
npm exec --offline --yes --package=pnpm@12.31.0 -- pnpm tauri signer sign --app-version "$version" "$PWD/$archive"
UPDATER_ARCHIVE="$PWD/$archive" make verify-updater
python3 scripts/updater-manifest.py release "$version"
(cd release && shasum -a 256 "$(basename "$dmg")" "$(basename "$archive")" "$(basename "$archive").sig" latest.json > SHA256SUMS)
git rev-parse HEAD > release/commit.txt
printf 'Signed release artifact ready: %s\nNo public release has been created.\n' "$dmg"
