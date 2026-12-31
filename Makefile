PNPM := npm exec --offline --yes --package=pnpm@12.31.0 -- pnpm
NATIVE := apps/nextround/src-tauri/Cargo.toml
.PHONY: icons check-repo install dev dev-web lint format typecheck test test-native test-e2e build build-macos check

install:
	npm exec --yes --package=pnpm@12.31.0 -- pnpm install --frozen-lockfile

dev:
	$(PNPM) tauri dev

dev-web:
	$(PNPM) dev

lint:
	$(PNPM) lint
	cargo fmt --manifest-path $(NATIVE) --check
	cargo clippy --manifest-path $(NATIVE) --all-targets -- -D warnings

format:
	$(PNPM) format
	cargo fmt --manifest-path $(NATIVE)

typecheck:
	$(PNPM) typecheck

test:
	$(PNPM) test

test-native:
	cargo test --manifest-path $(NATIVE)

test-e2e:
	$(PNPM) test:e2e $(E2E_ARGS)

build:
	$(PNPM) build

build-macos:
	CI=true $(PNPM) tauri build --bundles app,dmg

build-app:
	$(PNPM) tauri build --bundles app $(if $(NEXTROUND_CONFIG_PATH),--config "$(NEXTROUND_CONFIG_PATH)") $(if $(NEXTROUND_CARGO_ARGS),-- $(NEXTROUND_CARGO_ARGS))

sounds:
	python3 scripts/generate-sounds.py

release-package:
	bash scripts/package-release.sh

check: check-repo test-release typecheck test test-native lint build

# Lightweight checks while the application toolchain is being scaffolded.
check-repo:
	git diff --check "$$(git hash-object -t tree /dev/null)" HEAD
	bash -n scripts/*.sh
	python3 -m json.tool assets/icons/ios/AppIcon.appiconset/Contents.json > /dev/null
	test -s assets/icons/ios/AppIcon.appiconset/AppIcon.png
	test -s assets/icons/macos/NextRound.icns
	test -s assets/brand/nextround-splash.png

# Package the approved source artwork using macOS system tools.
icons:
	bash scripts/package-icons.sh

.PHONY: test-release release-metadata release-keychain check-workflows
test-release:
	node --test scripts/testflight-processing.test.mjs
	python3 -m unittest discover -s tests/release

release-metadata:
	python3 scripts/release-metadata.py

release-keychain:
	bash scripts/setup-release-keychain.sh

check-workflows:
	actionlint

.PHONY: testflight-keychain testflight-package testflight-upload test-native-media
testflight-keychain:
	bash scripts/setup-testflight-keychain.sh

testflight-package:
	bash scripts/package-testflight.sh

testflight-upload:
	bash scripts/upload-testflight.sh

test-native-media:
	cargo test --manifest-path $(NATIVE) native_audio_and_power_lifecycle -- --ignored --nocapture

.PHONY: test-sandbox-media
test-sandbox-media:
	bash scripts/test-sandbox-media.sh

.PHONY: testflight-status
testflight-status:
	node scripts/testflight-status.mjs

.PHONY: verify-updater
verify-updater:
	cargo test --manifest-path $(NATIVE) verify_signed_updater_archive -- --ignored --nocapture

.PHONY: setup-rust
setup-rust:
	bash scripts/setup-rust.sh

# iOS and iPadOS. The Xcode project is generated, so change its inputs rather than the project.
.PHONY: ios-project build-ios-simulator build-ios-unsigned build-ios test-ios testflight-ios-package
ios-project:
	bash scripts/ios-project.sh

build-ios-simulator: ios-project
	CI=true $(PNPM) tauri ios build --debug --target aarch64-sim

# Needs an existing project and signing material; testflight-ios-package prepares both.
build-ios:
	CI=true $(PNPM) tauri ios build --target aarch64 $(IOS_ARGS)

# Proves the release build for devices compiles and is packaged correctly, without credentials.
# It carries sample iCloud settings, to prove that the ones for a signed build would arrive.
build-ios-unsigned:
	rm -rf test-results/ios-cloud && python3 scripts/cloud_signing.py sample test-results/ios-cloud
	NEXTROUND_IOS_ENTITLEMENTS=test-results/ios-cloud/entitlements.plist $(MAKE) ios-project
	$(MAKE) build-ios IOS_ARGS="--no-sign --config $(CURDIR)/test-results/ios-cloud/tauri.json"
	cmp test-results/ios-cloud/entitlements.plist apps/nextround/src-tauri/gen/apple/nextround_iOS/nextround_iOS.entitlements
	rm -rf test-results/ios-device && mkdir -p test-results/ios-device
	unzip -q apps/nextround/src-tauri/gen/apple/build/arm64/NextRound.ipa -d test-results/ios-device
	python3 scripts/check-ios-app.py test-results/ios-device/Payload/NextRound.app
	plutil -extract NextRoundCloudContainer raw test-results/ios-device/Payload/NextRound.app/Info.plist

test-ios:
	bash scripts/test-ios.sh

testflight-ios-package:
	bash scripts/package-ios.sh
