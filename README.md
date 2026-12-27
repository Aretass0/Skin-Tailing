# Skin Tailing

Skin Tailing lets you assign a local PNG skin to another player in Horizon Minecraft. Assignments affect what your client draws in the world. The MVP targets the Linux x86-64 Horizon 26.3 client at `280c0ed`. See [compatibility and verification](docs/compatibility.md) for launcher requirements and test status.

## Install and configure

1. Build the experimental `.hnmod` source bundle with `python3 tools/build.py package`. For **Horizon Offline Launcher 1.4.4**, extract the bundle into a separate directory and run `horizon-launcher native-build /path/to/extracted-bundle --instance NAME --trust-native-code` against a test instance based on `280c0ed`. For **Horizon Free**, use the separate test-client build described in [Building](#building). Its newer mod loader does not import `.hnmod` files.
2. Create `config/skin_tailing/skins/` inside the isolated game instance directory, next to its `options.txt`.
3. Copy [the example](examples/skins.toml) to `config/skin_tailing/skins.toml` and place your own PNGs in `config/skin_tailing/skins/`.
4. Assign skins by the player's UUID on that server or their exact profile name. A UUID match takes precedence. `model = "steve"` is the default. Choose `"alex"` for slim arms.

The game checks for changes approximately once a second while resolving player skins. To replace an image, replace the PNG or edit the assigned filename. To remove an override, delete its entry. Horizon's normal skin appears when an assigned image is missing or invalid. A malformed TOML edit keeps the last valid assignments. The skin changes the remote player's model in the world. The tab list and inventory previews use Horizon's normal rendering.

PNG skins may be 64×64 or the older 64×32 layout. Skin Tailing uses Horizon's normal skin processing for the base and the transparent outer layer. The limits are 256 KiB per PNG, 32 KiB for the TOML file, and 64 assignments per instance. Use filenames such as `guest.png` or `guest-alex.png`.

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

## Privacy and license

The MVP reads assignments and textures from the game instance and displays them locally. It has no network code, telemetry or account integration. The project contains no game assets. Skin Tailing source is available under the [MIT License](LICENSE). The separately obtained Horizon source and its dependencies retain their own licenses. See [architecture](docs/architecture.md) for the renderer and future LAN integration.
