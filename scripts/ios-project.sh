#!/usr/bin/env bash
# Generate the Xcode project from tauri.ios.conf.json, then add what the Tauri template leaves out.
set -euo pipefail
[ "$(uname -s)" = Darwin ] || { echo 'The iOS app can only be built on macOS with Xcode 27.' >&2; exit 1; }
native=apps/nextround/src-tauri
project="$native/gen/apple"
# The project is disposable: regenerating it is the only way configuration changes are applied.
rm -rf "$project"
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
# With Xcode 27, swift-rs needs llvm-objcopy to make release builds link (tauri-apps/tauri issue 16130).
rustup component add llvm-tools
npm exec --offline --yes --package=pnpm@12.31.0 -- pnpm tauri ios init --ci --skip-targets-install
icons="$project/Assets.xcassets/AppIcon.appiconset"
rm -rf "$icons"
cp -R assets/icons/ios/AppIcon.appiconset "$icons"
cp "$native/ios/LaunchScreen.storyboard" "$project/LaunchScreen.storyboard"
cp "$native/ios/PrivacyInfo.xcprivacy" "$project/Sources/PrivacyInfo.xcprivacy"
# The privacy manifest was added after the project was generated, so generate it once more.
xcodegen generate --quiet --spec "$project/project.yml"
# Generating the project empties the entitlements, so a build with iCloud adds them last.
if [ -n "${NEXTROUND_IOS_ENTITLEMENTS:-}" ]; then
  cp "$NEXTROUND_IOS_ENTITLEMENTS" "$project/nextround_iOS/nextround_iOS.entitlements"
fi
