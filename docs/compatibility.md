# Compatibility

| Target | Status |
| --- | --- |
| Minecraft 26.3, Linux x86-64, `280c0ed1227262fda4972902acc7302334e3574d` | MVP target. The native adapter and build pins are specific to this client. |
| Horizon Offline Launcher 1.4.4 | Its native builder supports the source-only `.hnmod` format for this game revision. |
| Horizon Free 0.2.42 | This launcher uses a newer `.hmod` SDK loader and rejects the old `.hnmod` format. Build and test the separate `280c0ed` executable below. |
| Minecraft 26.3, Android ARM64 | Primary target pending identification of the exact APK, adapter work, compilation and device testing. |
| Minecraft 26.4.1, other source revisions and Windows | Deferred. |

References: [Horizon 26.3 native builder](https://github.com/gerdaroot/Horizon-Offline-Launcher/blob/280c0ed/docs/native-mods.md) and [Horizon Free import code](https://github.com/0CYBER/horizon-free/blob/b82497c/launcher/src/import.rs#L96-L107).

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

The staged Linux client passed `cargo check` and `cargo build` against `280c0ed` with the optional desktop features disabled. All four Rust integration tests passed, and the matching Horizon package checker accepted the `.hnmod`. The offscreen LAN smoke test used the modded host and an unmodified guest at the pinned revision. It observed a remote Alex-model PNG, a replacement from a legacy 64×32 PNG, and removal with the HUD hidden. It compares visible skin colors on the rendered avatar. Geometry measurements, Android device tests and performance benchmarks remain separate checks.

To repeat the LAN test on Linux with a running display server and Pillow 12 or later:

```sh
python3 tests/lan_smoke.py \
  --ctl PATH_TO_26_3_HORIZON_CTL \
  --resources PATH_TO_PREPARED_26_3_RESOURCES
```

The control tool and unmodified client must come from `280c0ed`. Pass `--unmodded-client` if they are in different directories. The script creates a fresh LAN world and synthetic PNGs in `.work/`, connects the guest over loopback and exits both clients afterward.
