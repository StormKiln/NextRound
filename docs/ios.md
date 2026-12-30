# NextRound on iPhone and iPad

One universal app covers iPhone and iPad. It shares the interface, workout engine and storage format with the macOS app and requires iOS 27 or iPadOS 27. Data stays on the device; nothing is synchronized with a Mac.

## Build and test

You need macOS with Xcode 27, `xcodegen` and the tools listed in the README.

```sh
make build-ios-simulator   # generate the Xcode project and build for the simulator
make test-ios              # run the UI tests on an iPhone and an iPad simulator
```

`apps/nextround/src-tauri/gen/apple` is generated and never committed. Change `tauri.ios.conf.json`, `Info.ios.plist`, the files in `ios/` or `scripts/ios-project.sh` instead. CI runs both commands for every pull request that touches the app. The iPhone test uses the newest simulator that Xcode supports, and the iPad test the oldest with iOS 27.

## What happens when you leave the app

iOS suspends an app a few seconds after it leaves the screen, including when the screen locks. NextRound does not play silent audio to avoid that.

| Situation | Behavior |
| --- | --- |
| Workout running, app on screen | The screen stays on. Cues play over other audio, and with the silent switch on. |
| Lock the screen or switch apps | The timer keeps running, but cues cannot sound. |
| Return to a running workout | It is where it would have been, with a short message. Missed cues are not replayed. |
| The workout ended while you were away | The result is ready to save. |
| A session block ended while you were away | The following rest or block starts when you return. |
| Paused workout | It stays paused. |
| iOS closes the app while it is suspended | A multi-part session can be recovered, paused where the app was last active. Other workouts are lost. |

On a Mac an interruption still pauses the workout.

## Notifications

**Settings → General → Notify me of round changes** is off by default. Turning it on asks for permission. NextRound then schedules local notifications for the coming rounds, rests and the finish each time you leave a running workout, and removes them when you return. A paused or stopped workout schedules none.

- iOS keeps at most 64 pending notifications per app. NextRound schedules up to 60: the next 59 and always the finish.
- Only the current block of a multi-part session is announced, because the next one starts when you return.
- Countdown ticks and timed-target cues are not announced.
- Focus modes, notification settings and the ringer volume can silence notifications. They are a convenience, not a guaranteed cue.

## Not yet verified on hardware

The simulator cannot show whether cues are audible with the silent switch on, over Bluetooth, or after a phone call, nor how promptly notifications arrive on a locked device. Those checks are tracked in [#27](https://github.com/StormKiln/NextRound/issues/27) and [#514](https://github.com/StormKiln/NextRound/issues/514).
