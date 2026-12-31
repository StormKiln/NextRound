# iCloud sync

NextRound keeps a person's data in the private database of their own iCloud account, so that their Mac, iPhone and iPad show the same workouts and history. There is no NextRound account or server.

**Status:** implemented and tested with a simulated iCloud. It has not run against the real iCloud yet, because that needs the Apple Developer account. Do not release a build with sync before the [device checks](#check-on-real-devices) pass.

## What syncs

| Synced | Stays on the device |
| --- | --- |
| Saved workouts and collections | A workout in progress and its recovery checkpoint |
| Sessions | Unsaved drafts |
| Workout and session results, with notes | Window, update, notification and Spotify settings |
| Recorded performance | Backup files and rollback copies |
| Personal exercises | |
| Favourites and equipment | |

Sync is on by default for new installations and updates. The app says so once, on Home, and sends nothing before that message is answered. An earlier choice to turn it off is kept.

## How it works

The JSON files on each device remain what the app reads and writes, and everything works offline.

- `src-tauri/src/sync.rs` holds all rules. It has no access to iCloud, files or screens, and is tested on its own, including random edits on three devices.
- `src-tauri/src/cloud.rs` applies the rules to the files and keeps the sync state.
- `src-tauri/native/sync.m` moves opaque records with Apple's `CKSyncEngine`.
- `src/features/sync` hands over favourites and equipment, which live in web storage, and refreshes the screens.

**Finding changes.** `sync-state.json` contains the last version of every record that this device and iCloud agreed on. Comparing it with the current data shows what was edited or deleted here. The data files did not change, so there is nothing to migrate and older versions can still read them. If a data file disappears, its content is brought back from this state and never deleted from iCloud.

**Interruptions.** Received records are written to disk together with CloudKit's position. Applying them writes the data first and the state second. If the app stops in between, the same step runs again with the same result.

**While the app is in use.** Nothing is applied during a workout, with an unsaved result, while a note is edited, during an update or restore, or under an open dialog. It waits. A save based on an outdated version is refused with a message, as before.

## Records

Every item is one record of type `Item` in the zone `NextRound`, named after its kind and existing ID, for example `workout:3f2a…`.

| Field | Content |
| --- | --- |
| `format` | Version of the record format, currently 1. |
| `payload` | Encrypted text: `{"key": …, "value": …}`. The value has the same shape as in the local files and passes the same validation. |

Kinds: `workout`, `collection`, `result`, `exercise`, `session`, `sessionResult`, `actuals`, `favourites` and `equipment`.

A deleted item stays as a record with the value `null`. This way a deletion cannot overwrite an edit that the deleting device has not seen.

A record with a newer `format`, or one that fails validation, is left untouched in iCloud and on the device, and Settings says so. Raise `FORMAT` in `sync.rs` whenever an older version could misread a record. A record can hold 1 MB; a larger item stays on the device and Settings says so.

## When two devices change the same item

The version that reached iCloud first counts as theirs, the other as mine. Clocks are never compared.

| Case | Result |
| --- | --- |
| Different fields changed | Both changes are kept. |
| Same field of a workout, session or personal exercise | Theirs stays. Mine is added as a copy named "… (other version)". |
| Notes | Both texts, one after the other. If that is over 2,000 characters, theirs stays and mine is kept as a replaced version. |
| Collection members, favourites, equipment | Additions and removals from both. |
| Recorded performance | Combined entry by entry. |
| Anything else, such as two new names for a collection | Theirs stays and mine is kept as a replaced version. |
| Deleted on one device, edited on the other | The edited item stays. |
| Two collections with the same name | Both stay; one gets a number. |
| Combined library over 100 workouts, sessions or collections, or 500 exercises | Everything stays. Adding more needs space first. |

Replaced versions are in `sync-replaced.json` (the last 200) and can be saved from **Settings → iCloud**. Before a device combines its data with iCloud for the first time, it writes `before-sync.json` next to the data files.

## Accounts, restore and deletion

- **Signed out:** the data stays and sync continues after signing in again.
- **Different account:** sync turns off. Nothing goes to the new account unless the person turns it on.
- **Restoring a backup:** every device ends up with the restored data, and the app says so before it asks for confirmation. Turn sync off first to restore only one device. Backups contain no sync state.
- **Deleting data from iCloud:** sync stops first, so that nothing on its way brings the data back, and then the zone is removed. Every device keeps its data and turns sync off when it finds out, also if it finds out while sending a change.

## Set up Apple's side

These steps need the Apple Developer account. Without them builds still work, and Settings says that sync is not available. A packaging workflow without them shows the warning "iCloud sync is not included".

1. In [Identifiers](https://developer.apple.com/account/resources/identifiers/list), choose **+ → iCloud Containers** and register `iCloud.com.stormkiln.nextround`. A container cannot be renamed or deleted.
2. Open the App ID `com.stormkiln.nextround`. Enable **iCloud** with CloudKit support and assign that container. Enable **Push Notifications**, which lets an open app hear about changes sooner; no push certificate is needed.
3. In the [CloudKit Console](https://icloud.developer.apple.com/), open the container and choose **Schema → Import Schema** in the development environment, with [`icloud-schema.ckdb`](icloud-schema.ckdb). Then choose **Deploy Schema Changes** to copy it to production. Released, TestFlight and Developer ID builds all use production, where records are refused until this is done.
4. Changing the App ID invalidates its profiles. Create them again and replace the secrets:

| Build | Profile | Secret |
| --- | --- | --- |
| iPhone and iPad | App Store Connect, iOS | `IOS_PROVISIONING_PROFILE_BASE64` |
| Mac App Store and TestFlight | Mac App Store Connect | `MACOS_PROVISIONING_PROFILE_BASE64` |
| GitHub download | Developer ID, macOS | `MACOS_DEVELOPER_ID_PROFILE_BASE64` (new) |

The packaging scripts read the entitlements from the profile, add them together with the `NextRoundCloudContainer` key that turns sync on in the app, and compare the signed app with both. The GitHub workflow also starts the signed app, because macOS refuses to run one whose entitlements do not match its profile.

## Check on real devices

Use a Mac, an iPhone and an iPad with the same Apple Account and builds from TestFlight.

1. Update a device that already has data. The message appears, and nothing is in iCloud before **Continue**.
2. Create one of every synced item on each device. All of them appear on the others.
3. In flight mode, edit the same workout on two devices, delete another on one and edit it on the other. Reconnect and compare with the table above.
4. Start a workout and save something on another device. The workout is not interrupted, and the item appears after it.
5. Sign out of iCloud and in again, then in to another account.
6. Restore a backup, then delete the data from iCloud.
7. Install the GitHub download and repeat step 2.

## Text for the release

App Store description and release notes, for the first version with sync:

> **Your workouts on all your devices.** NextRound now keeps workouts, collections, sessions, results, notes, personal exercises, favourites and equipment in step between your Mac, iPhone and iPad, through your own iCloud account. Sync is on by default. NextRound tells you before anything is sent, and you can turn it off there or in Settings → iCloud. There is no NextRound account, and we cannot see your data.

App Review notes: "No account in the app is needed. Data is stored on the device and, with iCloud sync, in the user's private CloudKit database. The app works fully without iCloud."

App privacy answers: the developer has no access to data in a private CloudKit database, so sync adds no collected data type.
