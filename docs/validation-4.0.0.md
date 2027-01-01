# 4.0.0 validation

Epics [#504](https://github.com/StormKiln/NextRound/issues/504) (iPhone), [#505](https://github.com/StormKiln/NextRound/issues/505) (iPad) and [#520](https://github.com/StormKiln/NextRound/issues/520) (iCloud sync). Implementation is in #515 and #516 (iPhone and iPad app), #519 and #532 (iCloud sync) and #534 (dependency and tool updates).

## Covered by automated checks
- **iPhone and iPad:** device and simulator builds with Xcode 27.2, UI tests on an iPhone and an iPad simulator, and browser layout tests at six iPhone and iPad sizes. A simulator test leaves a running workout, waits for a notification and returns.
- **Sync:** Rust tests of the merge rules, with random edits on three devices, and of the sync state against a simulated iCloud. Browser tests cover the first message, Settings and deleting the iCloud data. The simulator tests do not exercise sync.
- **Each implementation PR** passed Full validation and iOS validation on the PR and in the merge queue.
- **Mac signing:** a rehearsal of the Release workflow on `2ea8f99`, before this version bump, signed and notarized the app and DMG, and Gatekeeper accepted both ([run](https://github.com/StormKiln/NextRound/actions/runs/53167511881)). That build had no iCloud entitlement.

## Required before the tag
The release notes promise an iPhone and iPad app and working sync. None of the following has been done yet.

- [ ] Apple setup in [`icloud.md`](icloud.md#set-up-apples-side): container, App ID capabilities, production schema, new profiles and secrets.
- [ ] A Release rehearsal without the warning "iCloud sync is not included".
- [ ] iOS platform, certificate and profile in [`testflight-ios.md`](testflight-ios.md), then a TestFlight iOS build from `main`, uploaded and installed.
- [ ] Sync on a real Mac, iPhone and iPad ([device checks](icloud.md#check-on-real-devices), #531).
- [ ] The [behavior table](ios.md) on a real iPhone and iPad: silent switch, Bluetooth, phone calls and a locked screen (#27, #514).

A `v4.0.0` tag publishes the Mac download and uploads the Mac app to TestFlight. It does not build the iPhone and iPad app, which has its own manual workflow.
