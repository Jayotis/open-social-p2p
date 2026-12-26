# Open Social P2P: the phone app

The phone app is a remote control for your home node ([ADR 0001](../docs/decisions/0001-home-node-architecture.md)). It pairs with the node by QR code and then talks only to it ([ADR 0008](../docs/decisions/0008-device-pairing-and-client-protocol.md)). With it you can read your feed, search what your node has received, play videos, post photos and videos, reshare, follow people by their QR code and see whether your node is healthy.

All networking is Rust: [`crates/osp-client`](../crates/osp-client/), reached through [flutter_rust_bridge](https://cjycode.com/flutter_rust_bridge/). This directory holds the Flutter UI (`lib/`) and a thin bridge crate (`rust/`).

| Path | What it is |
| --- | --- |
| `lib/node.dart` | The app's view of its home node: pairing, reachability, health, feed |
| `lib/screens/`, `lib/widgets/` | The UI |
| `lib/uploads.dart` | Keeps a post's files in the app's own folder until the node has published it |
| `lib/background_upload.dart`, `android/.../UploadService.kt`, `ios/Runner/BackgroundUpload.swift` | Keeps a post sending in the background, with a notification on Android and a Live Activity on an iPhone |
| `lib/activity_notifications.dart`, `lib/node_warning.dart` | Android's check in the background: what's new in Activity, and the warning that the node can't be reached |
| `lib/src/rust/` | Generated Dart bindings (don't edit) |
| `rust/src/api/osp.rs` | The functions Dart calls |
| `rust/src/frb_generated.rs` | Generated Rust side of the bindings (don't edit) |
| `rust_builder/` | Cargokit, which builds the Rust library during the Flutter build (generated). `PhoneNetworkPlugin.java` in its Android part is ours |

## Build for Android

Requirements: Flutter 3.44 or newer, the Android SDK with NDK 28.2 (Android Studio's SDK manager, or `sdkmanager "ndk;28.2.13676358"`), Rust with the Android target, and Java 17 or newer.

```sh
rustup target add aarch64-linux-android      # most phones; add armv7-linux-androideabi for old ones
cd app
flutter build apk --release --target-platform android-arm64
adb install -r build/app/outputs/flutter-apk/app-release.apk
```

Without a release key (below), release builds are signed with the debug key and the build prints a warning. That's fine for testing, not for publishing.

To install without a USB cable, copy the APK to the phone and open it, allowing installs from that source.

## Release signing

Release builds are signed with the key that `android/key.properties` names. The key stays on the maintainer's computer; CI doesn't build or sign APKs, so no signing secret is stored on GitHub.

To set it up once, create a keystore outside the repository:

```sh
mkdir -p ~/keys && chmod 700 ~/keys
keytool -genkeypair -keystore ~/keys/osp-release.jks -storetype PKCS12 \
  -keyalg RSA -keysize 4096 -validity 10000 -alias release
```

Then create `android/key.properties` (git ignores it) with the keystore's full path and the password you chose. A PKCS12 keystore uses the same password for the store and the key:

```properties
storeFile=/home/you/keys/osp-release.jks
storePassword=the password
keyAlias=release
keyPassword=the password
```

Back up the keystore and its password somewhere other than this computer. Android only installs an update signed with the same key as the installed app; if the key is lost, people must uninstall the app, losing its pairing, before they can install one signed with a new key. The same applies when switching a phone from a debug-signed build to a release-signed one.

To check which key signed an APK: `apksigner verify --print-certs build/app/outputs/flutter-apk/app-release.apk` (`apksigner` is in the Android SDK's `build-tools`).

### The APK in a release

The APK in a release is built and uploaded from the maintainer's computer, after the Release workflow has made the draft for a tag:

```sh
git checkout v0.1.0-alpha.6          # the release's tag, in a clean checkout
scripts/release-apk.sh v0.1.0-alpha.6
```

The script builds the APK with the tag as its version name and the number of commits as its version code, so each release's code is higher than the last one's (Android won't install an update over a higher code). It refuses an APK not signed with OSP's release key, then uploads it to the draft as `osp-android-arm64.apk` and adds its line to the draft's `SHA256SUMS`. Run it again to replace both. `--no-upload` builds and checks without uploading.

## iPhone

Building for an iPhone needs a Mac, so the app is built on [Codemagic](https://codemagic.io)'s, by the workflows in [`codemagic.yaml`](../codemagic.yaml), started by hand:

- `ios-adhoc` makes an **ad hoc** build: signed for the iPhones registered in an Apple Developer account and installed over USB, without the App Store or TestFlight.
- `ios-testflight` makes an App Store build and uploads it to **TestFlight**, for the account's own testers. It needs the app created in App Store Connect, with its Apple ID in `APP_STORE_APPLE_ID`. Each build's number is one more than the latest in TestFlight. App Store Connect asks once per build whether the app uses encryption, until `ITSAppUsesNonExemptEncryption` in `Info.plist` answers it.

The app runs on iOS 26 and later, which keeps a post sending in the background with its progress in a Live Activity. Problems that only show on older iOS versions aren't worked on.

To set it up once:

1. With a paid Apple Developer membership, register the iPhone under Certificates, IDs & Profiles → Devices. Its UDID: plug it in, `idevicepair pair`, then `ideviceinfo -k UniqueDeviceID` (libimobiledevice).
2. Create an App Store Connect API key (Users and Access → Integrations → App Store Connect API, with App Manager access). Note its key ID and the issuer ID, and download the `.p8` file, which is offered only once.
3. Make a private key for the signing certificate, outside the repository: `ssh-keygen -t rsa -b 2048 -m PEM -f ~/keys/ios_distribution_private_key -q -N ""`.
4. In Codemagic, add the repository as a Flutter app configured by `codemagic.yaml`, and under its environment variables a group named `app_store_connect` holding `APP_STORE_CONNECT_ISSUER_ID`, `APP_STORE_CONNECT_KEY_IDENTIFIER`, `APP_STORE_CONNECT_PRIVATE_KEY` (the `.p8` file's contents) and `CERTIFICATE_PRIVATE_KEY` (the key file's contents), the `BEGIN` and `END` lines included, each marked secret. (Variables, because a key in the personal account's Developer Portal integration wasn't found by the build.)

Back up both key files like the Android keystore. Then start `ios-adhoc` on a branch, download the `.ipa` it makes, and install it on the plugged-in iPhone:

```sh
sudo apt install ideviceinstaller   # once
ideviceinstaller install osp_app.ipa
```

`Cargo.lock` holds `libc` at 0.2.189: from 0.2.190 it defines `in6_ifreq` for macOS only, and `netdev` 0.46, under iroh's `netwatch`, uses it on iOS too, so the build fails. CI's `ios` job checks those crates for the iPhone, and Dependabot leaves `libc` alone until that's fixed upstream. The Rust code is linked into the app as a static library, which doesn't bring along the Apple frameworks its crates use, so [`osp_mobile.podspec`](rust_builder/ios/osp_mobile.podspec) lists them; a crate that starts using another one fails the link with `Undefined symbol` until it's added there.

The first build makes the signing certificate and a profile listing the registered iPhones. An iPhone registered later needs a new profile: delete the old one in the Apple Developer account, and the next build makes one that includes it.

## After changing the Rust API

```sh
cargo install flutter_rust_bridge_codegen --version 2.13.0 --locked   # once
cd app && flutter_rust_bridge_codegen generate
```

The generated files are committed, so the app builds without the code generator.

## Checks

```sh
cd app
flutter analyze
flutter test
```

The Rust side is checked with the rest of the workspace (`cargo clippy`, `cargo test` at the repository root). See the [M2 testing guide](../docs/testing/m2-phone.md) for testing on a phone.

## Notes

- The device key, the pairing and the saved feed live in the app's private storage. Android backups are turned off, and on an iPhone the key is kept for this device only, out of backups, so the key never leaves the phone; a new phone pairs again.
- The video player loads media from `http://127.0.0.1:<port>/<token>/...`, served by the Rust side from the home node. On Android the network security config allows plain HTTP only to 127.0.0.1; on an iPhone `NSAllowsLocalNetworking` in `Info.plist` allows it. iOS takes back the sockets of an app it suspends, so the server opens a new socket, on the same port, when the app comes back to the foreground or its socket fails.
- A post being sent keeps the app running in the background, with a notification showing its progress. If the app stops anyway, the feed offers to carry on with the post when the app is next opened ([ADR 0008](../docs/decisions/0008-device-pairing-and-client-protocol.md)).
- The app's log is under *Home node status → Diagnostics log*. *Share* there sends the whole file, by mail for example.
