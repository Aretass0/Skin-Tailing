# Architecture

`src/lib.rs` validates the TOML assignments, resolves them by UUID and profile name, and enforces limits on PNG input and decoded pixels. The worker caches each distinct file by its device, inode, change time and size. Multiple assignments share one decoded texture. A changed texture gets a new atlas identifier, so a replacement invalidates the old cached image without changing the identifiers of other textures. The disk reader opens each mod subdirectory and input relative to an open directory, rejects symlinks, requires regular files and never writes to the game instance. The same parser also reads the optional `[sync]` roles (`send`, `receive`, `relay`) and the explicit `[own]` outbound assignment.

`src/horizon_280c0ed/` contains the only engine-specific code. The mixin runs at the start of `Game::entity_geometry`, after the regular HUD pass resolves `Game::update_remote_skins`. Horizon resolves the stock skin first. For configured players visible in the world, Skin Tailing maps entity IDs to the server's profile UUIDs, looks up a local assignment, and sets the model's texture and arm geometry. It reuses `Game::store_skin`, Horizon's existing atlas slot budget, and the engine's 3D skin layer builder. The adapter also saves the prior appearance for each overridden avatar. If the HUD was hidden and skipped its skin resolve, the adapter restores that appearance before applying a replacement or removing the override. Cape state, player profiles and server data never pass through this adapter.

Local assignments win over received LAN skins. When there is no local assignment, the adapter can use a skin relayed for that player's UUID. It never overrides the local viewer's own avatar.

A worker thread reads and decodes away from the render thread. The client queues at most one reload request at a time, and a full queue does not block rendering. A steady frame uses the existing atlas entry. The adapter attempts an upload only when the entry is missing and delays retries if the atlas is full. The engine can evict unused entries through its normal slot policy. At most 64 decoded source textures are retained by the mod, each 16 KiB. The engine owns its additional atlas and model caches.

## LAN synchronization

`src/lan.rs` is the platform-independent protocol and relay state machine; `src/transport.rs` is the shared Horizon 26.3 adapter that wires it into `horizon:mod_net` hooks. Messages use one logical channel, `skin_tailing:sync`, with protocol version 1:

- client → host: `Hello(send, receive)` flags, `Skin(slim, 64×64 RGBA)`, `Clear`;
- host → client: `Ready` acknowledgement, `Reset`, `Skin(owner UUID, slim, 64×64 RGBA)`, `Clear(owner UUID)`.

The host takes the owner identity from the connection (`native_net_from_client` gives the player UUID), never from the message body. It enforces at most 32 tracked peers, one upload per second per player, at most 3 hello attempts per session, at most 8 outbound messages per tick, and bounded message sizes. It stores each current skin by revision and sends updates or clears only to opted-in receivers; late joiners receive the current skins, and leave, opt-out and disconnect clear the relevant state. The adapter only touches the remote display: it does not alter profiles, capes, gameplay packets or connection state.

The outbound skin offered by a client is resolved in the loader worker: an explicit `[own]` assignment first, then, where the build exposes it, the skin manager's current appearance (Android), then the launcher's offline skin. Sending and receiving are independent flags; a client with both off never advertises itself. The host only relays when `relay` is enabled, so a server without the mod stays in local mode. `src/horizon_280c0ed/*.rs` contains one short hook helper per engine hook (client tick, server tick, mod message from server/client, player logout, client disconnect, server stop); each is injected at the head of the existing `native_hooks` method by `horizon-mixin.toml`.

## Android adapter

The Android port (Horizon Android v1.0.1, `f1a105d`) uses the same core and transport. Its renderer lacks the Linux-only `Mob::skin_3d` cache and `Game::skin_3d_model` helper; those writes are compiled only for non-Android targets, and the Android renderer rebuilds the 3D layer from `skin` and `slim` at geometry time. Its skin manager exposes `skins::appearance::current()` with the selected `(RGBA, slim)` pair, which the adapter uses as the outbound default so a user does not import the same PNG twice. The native process survives switching profiles, so the launcher handoff also resets the adapter (`reset_for_launch`). `tools/stage_android.py` applies the small source patch to a verified v1.0.1 tree; the shared files are copied, not forked.

`horizon-mixin.toml` and `horizon-native.json` pin the game revision and the tool. `tools/build.py` checks the package manifests and uses an explicit file list for distribution. The checkout used for staging and the build products are ignored locally. The source bundle carries just the mod code and license.
