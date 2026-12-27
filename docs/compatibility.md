# Compatibility

| Target | Status |
| --- | --- |
| Minecraft 26.3, Linux x86-64, `280c0ed1227262fda4972902acc7302334e3574d` | MVP target. The native adapter, LAN transport and build pins are specific to this client. |
| Horizon Offline Launcher 1.4.4 | Its native builder supports the source-only `.hnmod` format for this game revision. |
| Horizon Free 0.2.42 | This launcher uses a newer `.hmod` SDK loader and rejects the old `.hnmod` format. Build and test the separate `280c0ed` executable below. |
| Minecraft 26.3, Android ARM64, Horizon Android v1.0.1 (`f1a105d`, APK `712f83a8…`) | Adapter and shared LAN core compile for `aarch64-linux-android` against the pinned source; the source patch is staged by `tools/stage_android.py`. Device testing is still required — support is **not** confirmed yet. |
| Minecraft 26.4.1, other source revisions and Windows | Deferred. |

References: [Horizon 26.3 native builder](https://github.com/gerdaroot/Horizon-Offline-Launcher/blob/280c0ed/docs/native-mods.md), [Horizon Free import code](https://github.com/0CYBER/horizon-free/blob/b82497c/launcher/src/import.rs#L96-L107), [Horizon Android v1.0.1](https://github.com/GoyDevv/Horizon-Android/releases/tag/v1.0.1).

## Isolated Linux client

Build as shown in the [README](../README.md). Use a `horizon-ctl` and already prepared resources from the matching 26.3 installation. The following example creates a fresh game directory. Replace the two `PATH_TO_…` values with your local paths and run it from the Skin Tailing checkout.

```sh
project="$PWD"
ctl="PATH_TO_26_3_HORIZON_CTL"
resources="PATH_TO_PREPARED_26_3_RESOURCES"
mkdir -p "$project/.work"
run_dir=$(mktemp -d "$project/.work/run.XXXXXX")
cd "$run_dir"
export HORIZON_HOME="$run_dir/horizon-home"
export HORIZON_LAUNCHER_HOME="$run_dir/launcher-home"
export XDG_DATA_HOME="$run_dir/share"
export XDG_CONFIG_HOME="$run_dir/config-home"
export HORIZON_LAUNCHER_NO_SELF_UPDATE=1 HORIZON_NO_AUDIO=1
"$ctl" --socket "$run_dir/game.sock" launch \
  --game "$project/.work/horizon-target/debug/horizon-client" \
  --game-dir "$run_dir" --resources "$resources" \
  --world SkinTailingTest --creative --offscreen --no-pause --wait
```

For a visual LAN check, open a fresh world in a separate matching 26.3 client, then connect the client built with Skin Tailing. Put an unmistakable test PNG and the host's name or UUID in the modded client's assignment file. Check that the remote body changes, that Steve and Alex have different arm widths, and that the outer layer renders with transparency. Replace the file, remove its assignment, and reconnect. Repeat with an invalid PNG and check that Horizon falls back to its normal skin. Test on Android separately with the exact target APK.

## Linux verification

The staged Linux client passed `cargo check` and `cargo build` against `280c0ed` with the optional desktop features disabled, plus `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` for the project crate. The Rust integration tests cover local assignment/caching/security (5 tests) and the LAN protocol state machine (3 tests); the matching Horizon package checker accepted the `.hnmod`.

The offscreen LAN smoke test has two modes:

- Default: modded host and unmodified guest at the pinned revision. It observed a remote Alex-model PNG, a replacement from a legacy 64×32 PNG, and removal with the HUD hidden.
- `--sync`: two patched clients. It observed the host receiving the guest's `[own]` skin, the guest receiving the host's launcher-provided skin, a local manual override winning over the network skin, the network skin returning after the override is removed, and the remote skin clearing back to stock when the sender opts out. The `[sync] relay = true` host relayed both ways.

Both modes passed with the build from this revision. The checks compare visible skin colors on the rendered avatar (two color populations in a screenshot crop); geometry measurements, Android device tests and performance benchmarks remain separate checks.

To repeat the tests on Linux with a running display server and Pillow 12 or later:

```sh
python3 tests/lan_smoke.py \
  --ctl PATH_TO_26_3_HORIZON_CTL \
  --resources PATH_TO_PREPARED_26_3_RESOURCES
python3 tests/lan_smoke.py \
  --ctl PATH_TO_26_3_HORIZON_CTL \
  --resources PATH_TO_PREPARED_26_3_RESOURCES --sync
```

The control tool and unmodified client must come from `280c0ed`. Pass `--unmodded-client` if they are in different directories. The script creates a fresh LAN world and synthetic PNGs in `.work/`, connects the guest over loopback and exits both clients afterward.

## Install in Horizon Offline Launcher 1.4.4

The launcher supports two paths for this mod, both checked against 1.4.4:

- **GitHub release.** `horizon-launcher mods add-github https://github.com/Aretass0/Skin-Tailing/releases/tag/v0.1.0-alpha.2 --instance NAME --trust-native-code` (or Mods → Add from GitHub in the window) resolves that tag's release, downloads its `.hnmod` asset and compares the file with GitHub's SHA-256 digest. It installs `skin_tailing.hnmod` and `skin_tailing.origin.json` into `<instance>/horizon-native-mods/`; the origin records the repository, tag, commit and asset SHA-256. Because `v0.1.0-alpha.2` is a pre-release, a plain `https://github.com/Aretass0/Skin-Tailing` link does not use this release: GitHub's latest-release lookup skips pre-releases, so the launcher falls back to the default branch commit and packs the repository source into a `.hnmod` (a different SHA-256; that path installs too). Use the tag link for the release asset.
- **Local `.hnmod`.** Extract the downloaded bundle (`horizon-native.json` at the root, `mixins/skin_tailing/`) and pass that folder to `horizon-launcher native-build /path/to/extracted-bundle --instance NAME --trust-native-code`. `native-build` also accepts a source folder containing `horizon-mixin.toml`, such as a checkout of this repository; the `.hnmod` archive file itself is not a FOLDER.

`native-build` (also started from the Mods page) compiles the mods on Horizon `280c0ed` with the launcher's Rust 1.99.1 and `horizon-mixins` `5a64af9`, creates a new version `native-280c0ed-<key>` and pins only that instance to it. The base version, other instances and their worlds are not changed. On Linux the launcher's desktop build needs a C compiler, `pkg-config` and the ALSA and libudev development files (`sudo apt install build-essential pkg-config libasound2-dev libudev-dev`); without them it reports the missing files before downloading anything. The first build takes several minutes (about 5 minutes here after the Rust download).

Verification with the launcher build: the `Skin Tailing Test` instance was created on `280c0ed`, installed from the release, built and pinned to `native-280c0ed-1ee633c36bef`. Its client started, created the fresh test world `SkinTailingTest`, opened LAN and passed the two-client `--sync` smoke test with that same binary. The existing `horizon` instance and its world were not modified.

## LAN synchronization requirements

- Every client that should display others' skins needs `[sync] receive = true`; every client that should be seen needs `send = true`. The host also needs `relay = true`.
- The host must be a Horizon 26.3 client with Skin Tailing (integrated server) — a vanilla server or a server without the mod stays in local-only mode, and the mod never blocks joining.
- The transport is Horizon's mod-message channel (`horizon:mod_net`); the game protocol remains 777. Only 64×64 RGBA pixels (16 384 bytes) plus a model bit and owner UUID travel; the message fits the 30 000-byte transport limit.
- Consent model: nothing is advertised when both `send` and `receive` are false. The host keeps no history after the player leaves, and an explicit `send = false` clears the shared skin.
- Status: verified Linux ↔ Linux between two patched `280c0ed` clients. Linux ↔ Android and Android ↔ Android are expected to work through the same transport because the Android port has the same protocol and hooks, but they remain unverified until tested on a device.

## Android verification

`tools/stage_android.py` checks the exact v1.0.1 source hashes (`game.rs`, `game/native_hooks.rs`, `game/remote.rs`) and the reference APK SHA-256 before staging, so it refuses to patch a different source revision. Build the staged tree with its own `tools/android_build.py` as shown in the [README](../README.md#android-arm64).

The staged tree passed `cargo check --target aarch64-linux-android` and a full `cargo build` for `horizon-android` (dev profile), and the arm64-v8a APK was assembled and signed. The port's own `--clippy -- -D warnings` run still reports pre-existing warnings in the port's unrelated modules; no diagnostic was reported in the Skin Tailing files. The local build artifacts were a 57 MB debug-signed APK with the official `com.goydevv.horizon` application ID (requires uninstalling the official app to install) and a side-by-side APK with application ID `dev.horizon.android.skintailing` (fresh profile, installs next to the official app). Both contain `skin_tailing` code in `libhorizon_android.so`. No device test has been performed yet.

On a real phone:

1. Install the APK. Prefer the side-by-side build (`dev.horizon.android.skintailing`) so the official Horizon Android app and its worlds stay untouched; the same-ID build replaces the official package and needs it uninstalled first. Both local APKs are debug-signed, so a later same-ID install must be signed with the same development key.
2. In the game's instance directory (`config/skin_tailing/`) put `skins.toml` and the `skins/` PNGs. Verify the local case first: assign a PNG to another player's name, join a world with another player, and check the remote avatar changes (including Steve vs Alex arms and the outer layer).
3. Then verify the Android skin manager integration: pick a skin in Horizon's built-in Skins & Capes manager, set `[sync] send = true` on the phone, and check it appears on the Linux peer (and vice versa).
4. For LAN sync, host on Linux with `relay = true`, join from the phone with `receive = true` and `send = true`, and check: skins appear after join, a skin change on the phone updates the Linux view, `send = false` returns the other side to the stock skin, and leaving the world removes the skin.
5. If something fails, provide from the phone: the APK filename/version, `game.log` (or the Diagnostics screen text), the `skins.toml` contents (no sensitive data), whether the build was dev or release, and the exact step where it failed.

The Android `skin_3d` variation is handled by a compile-time `cfg`: on Android the renderer rebuilds the 3D layer from the skin and arm model at geometry time. No Android claim is made here beyond compilation, staging, and APK build results.
