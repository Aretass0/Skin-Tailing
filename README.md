# Skin Tailing

Skin Tailing lets you assign a local PNG skin to another player in Horizon Minecraft and, optionally, exchange skins with other players in a LAN world through the integrated server. Assignments affect what your client draws in the world. Version `0.1.0-alpha.2` targets the Linux x86-64 Horizon 26.3 client at `280c0ed` and ports the adapter to the Horizon Android v1.0.1 ARM64 client. See [compatibility and verification](docs/compatibility.md) for launcher requirements and test status.

## Install and configure

1. Get the `.hnmod` source bundle from the [releases](https://github.com/Aretass0/Skin-Tailing/releases/tag/v0.1.0-alpha.2) or build it with `python3 tools/build.py package`. For **Horizon Offline Launcher 1.4.4**, install it on a test instance based on `280c0ed`:
   - from GitHub: Mods → Add from GitHub, or `horizon-launcher mods add-github https://github.com/Aretass0/Skin-Tailing/releases/tag/v0.1.0-alpha.2 --instance NAME --trust-native-code`, then `horizon-launcher native-build --instance NAME --trust-native-code`. Use the tag URL: the plain repository URL currently resolves to the default branch because GitHub's latest-release lookup skips pre-releases.
   - from a local `.hnmod`: extract it into a directory and run `horizon-launcher native-build /path/to/extracted-bundle --instance NAME --trust-native-code`.
   For **Horizon Free**, use the separate test-client build described in [Building](#building). Its newer mod loader does not import `.hnmod` files. For **Horizon Android v1.0.1** see [Android ARM64](#android-arm64).
2. Create `config/skin_tailing/skins/` inside the isolated game instance directory, next to its `options.txt`.
3. Copy [the example](examples/skins.toml) to `config/skin_tailing/skins.toml` and place your own PNGs in `config/skin_tailing/skins/`.
4. Assign skins by the player's UUID on that server or their exact profile name. A UUID match takes precedence. `model = "steve"` is the default. Choose `"alex"` for slim arms.

The game checks for changes approximately once a second while resolving player skins. To replace an image, replace the PNG or edit the assigned filename. To remove an override, delete its entry. Horizon's normal skin appears when an assigned image is missing or invalid. A malformed TOML edit keeps the last valid assignments. The skin changes the remote player's model in the world. The tab list and inventory previews use Horizon's normal rendering.

PNG skins may be 64×64 or the older 64×32 layout. Skin Tailing uses Horizon's normal skin processing for the base and the transparent outer layer. The limits are 256 KiB per PNG, 32 KiB for the TOML file, and 64 assignments per instance. Use filenames such as `guest.png` or `guest-alex.png`.

## LAN synchronization

Automatic exchange is opt-in and runs over the existing game connection, without an external skin service. Each side enables its own roles in `skins.toml`:

```toml
[sync]
send = true      # share this instance's current skin
receive = true   # display skins the host relays
relay = true     # relay skins while this instance hosts the world
```

- The hosting instance needs `relay = true`.
- Every participant that wants to see others needs `receive = true`; every participant that wants to be seen needs `send = true`.
- The outbound skin is, in order: `[own]` (explicit PNG and model), the skin selected in Horizon's built-in Skins & Capes manager on Android, or the launcher-provided offline skin. So a skin picked in Horizon's own manager is not imported twice.
- The host binds every relayed skin to the sender's connection identity, validates its size and model, rate-limits updates to one per second per player, and keeps only a bounded (32 peer) current-skin table. Only pixels and the arm model travel, never files, names, tokens or account data.
- Manual `[name.*]`/`[uuid.*]` assignments still take precedence locally, so the manual mode remains the fallback. Turning `send` off immediately clears the skin shown to others; leaving the world clears it too.
- The protocol is versioned (`skin_tailing:sync`, version 1); incompatible or malformed messages are ignored.

## Building

Use Python 3.12+, Git, a local clone containing the `280c0ed` commit from [Horizon Offline Launcher](https://github.com/gerdaroot/Horizon-Offline-Launcher), and the version of Rust used by its native mod builder (`1.99.1`). Install the matching `horizon-mixins` tool in your development environment:

```sh
cargo +1.99.1 install --locked --git https://github.com/horizon-rust/horizon-mixins \
  --rev 5a64af938ec86b00d53d16a408aabc0038fb3e57 horizon-mixins-cli
cargo +1.99.1 test --locked
cargo +1.99.1 clippy --locked --all-targets -- -D warnings
RUSTUP_TOOLCHAIN=1.99.1 python3 tools/build.py check ../Horizon-Offline-Launcher
RUSTUP_TOOLCHAIN=1.99.1 python3 tools/build.py build ../Horizon-Offline-Launcher
python3 tools/build.py package
```

The build script exports the pinned revision without editing the source checkout. The binary goes to `.work/horizon-target/debug/horizon-client`. Use the matching Horizon 26.3 prepared resources and a fresh instance directory for testing. See [the isolated launch instructions](docs/compatibility.md#isolated-linux-client). The build script defaults to omitting Horizon's optional audio, physical controller, Discord, invite-code and heartbeat features. Ordinary LAN uses the game connection and remains part of this build. Use `--desktop-features` with the upstream Linux build dependencies to compile the standard feature set.

## Android ARM64

The Android target is Horizon Android v1.0.1 (source revision `f1a105d`, Minecraft 26.3, protocol 777), the unofficial port by GoyDevv. Its `.hnmod` loader accepts only a fixed list of known functions, so Skin Tailing is integrated into that source tree as a small patch instead of a mod bundle:

```sh
python3 tools/stage_android.py path/to/Horizon-Android \
  --reference-apk path/to/Horizon-Android-v1.0.1-arm64-v8a.apk
```

The script verifies the three pinned source files and the reference APK checksum, copies the shared core and the Android adapter into the staged tree, adds seven hook calls and the renderer call, and extracts the engine tables from the reference APK. Then build inside the staged tree with the port's own toolchain (Rust Android target, Android SDK/NDK, JDK 17):

```sh
cd /path/to/android-staged-*
python3 tools/android_build.py --abi arm64-v8a --profile dev \
  --sdk "$ANDROID_HOME" --java-home "$JAVA_HOME" \
  --ndk-version 28.2.13676358 --build-tools-version 35.0.0
```

The APK is written to `.local/android/apk/arm64-v8a/horizon-android.apk`. A type-check without linking or packaging is `python3 tools/android_build.py --abi arm64-v8a --check ...` with the same SDK/NDK/JDK options.

The local APK is debug-signed with a generated development key and keeps the official application ID `com.goydevv.horizon`, so it cannot update the official Horizon Android v1.0.1 in place and installing it over the official release requires uninstalling that app first (which removes its app-private worlds). To keep the official app and its data, build a side-by-side APK with a separate application ID after the Rust library is already staged:

```sh
gradle --no-daemon -p packaging/android -Pabi=arm64-v8a -PminSdk=28 \
  -PappId=dev.horizon.android.skintailing assembleDebug
```

That APK installs next to the official one with its own fresh profile. Install either build on a real phone, then see the [Android verification steps](docs/compatibility.md#android-verification) for what to check and which Diagnostics to provide. Android support is not confirmed until it has been tested on a device; the exact build and loader limits are described in the compatibility document.

## Privacy and license

Skin Tailing reads assignments and textures from the game instance and displays them locally. LAN synchronization sends only decoded skin pixels and the arm model to the participating clients; it has no external server, telemetry or account integration. The project contains no game assets. Skin Tailing source is available under the [MIT License](LICENSE). The separately obtained Horizon source, the Android port and their dependencies retain their own licenses; the Android staging script appends Skin Tailing's license to `THIRD_PARTY_NOTICES.md` of the staged tree. See [architecture](docs/architecture.md) for the renderer, sync and transport design.
