// The client-side bridge for Horizon 280c0ed's player skin resolver and atlas.

use crate::game::skin_tailing_core::{Loader, Model, Skins};
use crate::game::skin_tailing_lan::Frame;
use crate::game::skin_tailing_transport as sync;

type Update = (Skins, Option<Arc<Frame>>);

fn outbound(skins: &Skins) -> Option<Arc<Frame>> {
    if !skins.sync.send {
        return None;
    }
    if let Some(assigned) = &skins.own {
        let skin = assigned.as_ref()?;
        return Frame::new(skin.model == Model::Alex, &skin.texture.rgba).map(Arc::new);
    }
    #[cfg(target_os = "android")]
    if let Some(appearance) = horizon_client::skins::appearance::current()
        && let Some((rgba, slim)) = &appearance.skin
    {
        return Frame::new(*slim, rgba).map(Arc::new);
    }
    let (rgba, slim) = horizon_client::skins::offline_skin()?;
    Frame::new(*slim, rgba).map(Arc::new)
}
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

const RELOAD_INTERVAL: Duration = Duration::from_secs(1);
const ATLAS_RETRY: Duration = Duration::from_millis(250);

thread_local! {
    static CLIENT: RefCell<Option<Client>> = RefCell::new(Client::start());
}

struct Client {
    request: SyncSender<()>,
    updates: Receiver<Update>,
    last_request: Option<Instant>,
    skins: Skins,
    retry_at: HashMap<String, Instant>,
    previous: HashMap<u32, Previous>,
}

struct Previous {
    player: u128,
    override_location: String,
    skin: Option<String>,
    slim: bool,
    // 26.3 on Linux caches the 3D skin layer per mob; the Android renderer
    // rebuilds it from `skin` and `slim` at geometry time, so it has no field.
    #[cfg(not(target_os = "android"))]
    skin_3d: Option<Arc<horizon_client::mobs::Part>>,
}

impl Client {
    fn start() -> Option<Self> {
        let (request, requests) = sync_channel(1);
        let (publish, updates) = sync_channel(1);
        std::thread::Builder::new()
            .name("skin-tailing-loader".into())
            .spawn(move || {
                let Ok(game) = std::env::current_dir() else {
                    return;
                };
                let mut loader = Loader::default();
                let mut last = Skins::default();
                let mut error = None;
                while requests.recv().is_ok() {
                    match loader.load(&game, horizon_client::skins::process_legacy_skin) {
                        Ok(next) => {
                            if error.take().is_some() {
                                log::info!("Skin Tailing: configuration recovered");
                            }
                            if next != last {
                                if next.unavailable() != 0 {
                                    log::warn!(
                                        "Skin Tailing: {} assignment(s) have unavailable PNGs",
                                        next.unavailable()
                                    );
                                }
                                last = next.clone();
                                let offer = outbound(&next);
                                if publish.send((next, offer)).is_err() {
                                    break;
                                }
                            }
                        }
                        Err(message) if error != Some(message) => {
                            log::warn!("Skin Tailing: {message}");
                            error = Some(message);
                        }
                        Err(_) => {}
                    }
                }
            })
            .inspect_err(|error| log::warn!("Skin Tailing could not start its loader: {error}"))
            .ok()?;
        Some(Self {
            request,
            updates,
            last_request: None,
            skins: Skins::default(),
            retry_at: HashMap::new(),
            previous: HashMap::new(),
        })
    }

    fn refresh(&mut self, now: Instant) {
        if let Ok((skins, offer)) = self.updates.try_recv() {
            sync::configure(skins.sync, offer);
            self.skins = skins;
            self.retry_at.clear();
        }
        if self
            .last_request
            .is_none_or(|last| now.duration_since(last) >= RELOAD_INTERVAL)
        {
            self.last_request = Some(now);
            let _ = self.request.try_send(());
        }
    }

    fn texture(&mut self, game: &mut super::Game<'_>, player: u128) -> Option<(String, bool)> {
        let name = game
            .remote
            .as_ref()?
            .players
            .get(&player)
            .map(String::as_str);
        let received;
        let skin = if let Some(local) = self.skins.get(player, name) {
            local
        } else {
            received = sync::received(player)?;
            &received
        };
        let texture = &skin.texture;
        let location = texture.location.as_str();
        if !game.skin_slots.contains(location) || !game.gui.atlas.sprites.contains_key(location) {
            let now = Instant::now();
            if self
                .retry_at
                .get(location)
                .is_some_and(|retry| *retry > now)
            {
                return None;
            }
            self.retry_at.insert(location.to_owned(), now + ATLAS_RETRY);
            game.store_skin(location.to_owned(), texture.rgba.clone());
            if !game.skin_slots.contains(location) || !game.gui.atlas.sprites.contains_key(location)
            {
                return None;
            }
        }
        game.skin_downloads.borrow_mut().drawn(location);
        Some((location.to_owned(), skin.model == Model::Alex))
    }

    fn apply(&mut self, game: &mut super::Game<'_>) {
        self.refresh(Instant::now());
        let Some(remote) = game.remote.as_ref() else {
            self.previous.clear();
            return;
        };
        if self.previous.is_empty() && !self.skins.has_skins() && !sync::has_received() {
            return;
        }
        // Normally the HUD has already resolved stock skins again. If it was hidden,
        // restore last frame's stock state before changing or removing the override.
        let mut visible = Vec::new();
        for (index, mob) in game.mobs.iter_mut().enumerate() {
            let Some(&player) = remote.level_players.get(&(mob.id as i32)) else {
                continue;
            };
            if let Some(previous) = self.previous.remove(&mob.id)
                && previous.player == player
                && mob.skin.as_deref() == Some(&previous.override_location)
            {
                mob.skin = previous.skin;
                mob.slim = previous.slim;
                #[cfg(not(target_os = "android"))]
                {
                    mob.skin_3d = previous.skin_3d;
                }
            }
            let name = remote.players.get(&player).map(String::as_str);
            if player != remote.profile
                && (self.skins.get(player, name).is_some() || sync::received(player).is_some())
            {
                visible.push((index, player));
            }
        }
        self.previous.clear();
        for (index, player) in visible {
            if let Some((skin, slim)) = self.texture(game, player) {
                #[cfg(not(target_os = "android"))]
                let kind = game.mobs[index].kind.clone();
                #[cfg(not(target_os = "android"))]
                let skin_3d = game.skin_3d_model(&kind, &skin, slim);
                let mob = &mut game.mobs[index];
                let previous = Previous {
                    player,
                    override_location: skin.clone(),
                    skin: mob.skin.replace(skin),
                    slim: std::mem::replace(&mut mob.slim, slim),
                    #[cfg(not(target_os = "android"))]
                    skin_3d: std::mem::replace(&mut mob.skin_3d, skin_3d),
                };
                self.previous.insert(mob.id, previous);
            }
        }
    }
}

/// Overlay validated assignments immediately before the world geometry is extracted.
pub(in crate::game) fn apply(game: &mut super::Game<'_>) {
    CLIENT.with_borrow_mut(|state| {
        if let Some(client) = state {
            client.apply(game);
        }
    });
}

// Android keeps the native process alive when the launcher opens another profile.
#[cfg(target_os = "android")]
pub(in crate::game) fn reset_for_launch() {
    sync::disconnect();
    sync::configure(Default::default(), None);
    CLIENT.with_borrow_mut(|state| *state = Client::start());
}
