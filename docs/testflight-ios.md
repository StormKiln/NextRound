# Set up NextRound for iPhone and iPad TestFlight

The iPhone and iPad app is one universal app with the same bundle ID as the Mac app, `com.stormkiln.nextround`. It is built and uploaded only by a manual workflow; version tags release the macOS app and leave this one alone. Complete the [macOS setup](testflight-macos.md) first, because the App ID, API key and possibly the certificate are shared.

## 1. Add the platform

In App Store Connect, open the existing **NextRound** app and choose **Add Platform → iOS**. This keeps one app record for all platforms. iPad needs no separate entry.

The first external test or App Store version also needs iPhone and iPad screenshots. CI keeps simulator screenshots as the `ios-simulator` artifact, which are useful as a starting point.

## 2. Check the certificate

iOS apps are signed with an **Apple Distribution** certificate. If the certificate already stored in `MACOS_DIST_CERT_P12_BASE64` is of that type, it is reused and there is nothing to add. A **Mac App Distribution** certificate cannot sign iOS apps; in that case create an Apple Distribution one and store it in the two optional secrets below.

## 3. Create the provisioning profile

In [Apple Developer → Profiles](https://developer.apple.com/account/resources/profiles/list), choose **+ → Distribution → App Store Connect** for iOS, select the NextRound App ID and the certificate from step 2, and download the `.mobileprovision` file. For iCloud sync, complete the [iCloud setup](icloud.md#set-up-apples-side) first: a profile only includes the capabilities that the App ID has when the profile is created. Without them the build still works, with sync unavailable.

## 4. Add the secrets

| Secret | Value |
| --- | --- |
| `IOS_PROVISIONING_PROFILE_BASE64` | Base64 of the `.mobileprovision` file |
| `IOS_DIST_CERT_P12_BASE64` | Optional: base64 of a separate Apple Distribution `.p12` |
| `IOS_DIST_CERT_PASSWORD` | Optional: its export password |

`APPLE_TEAM_ID` and the three `APPSTORE_API_*` secrets are shared with the macOS workflow.

```sh
openssl base64 -A -in /path/to/NextRound.mobileprovision |
  gh secret set IOS_PROVISIONING_PROFILE_BASE64 --repo StormKiln/NextRound
```

## 5. Build and upload

Run **Actions → TestFlight iOS → Run workflow → main**. By default it only builds, signs and verifies the app, and keeps the `.ipa` for 14 days. Enable **upload** to send it to App Store Connect.

The workflow checks that the certificate and profile match the team and bundle ID, then verifies the signature, build number, minimum system version, device families and privacy manifest of the finished app. Build numbers follow the macOS scheme but count separately. The checks before and after an upload compare only builds of the same platform.

To check a build that Apple is still processing, run **TestFlight processing status** with the platform set to **IOS**.

## 6. Test on devices

Add the build to an internal group under **NextRound → TestFlight → iOS**, then install it on an iPhone and an iPad running iOS or iPadOS 27. Work through the [behavior table](ios.md) with the screen locked, the silent switch on, headphones connected and during a phone call. Simulators cannot verify those. For sync, also follow the [device checks](icloud.md#check-on-real-devices).
