// Shared adapter for Horizon 26.3 builds exposing the native mod-net hooks.
use super::skin_tailing_core::{Model, Skin, SyncOptions, Texture};
use super::skin_tailing_lan::{self as lan, Flags, Frame, FromServer, Relay};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

const HELLO_INTERVAL: Duration = Duration::from_secs(3);
const SEND_INTERVAL: Duration = Duration::from_millis(1250);
const MAX_HELLOS: u8 = 3;

static RELAY_ENABLED: AtomicBool = AtomicBool::new(false);
thread_local! {
    static CLIENT: RefCell<Client> = RefCell::new(Client::default());
    static SERVER: RefCell<Relay> = RefCell::new(Relay::default());
}

#[derive(Default)]
struct Session {
    tries: u8,
    last_hello: Option<Instant>,
    ready: bool,
    advertised: bool,
    sent: Option<Arc<Frame>>,
    last_upload: Option<Instant>,
    received: BTreeMap<u128, Skin>,
}

#[derive(Default)]
struct Client {
    options: Flags,
    offer: Option<Arc<Frame>>,
    revision: u64,
    session: Session,
}

pub(in crate::game) fn configure(options: SyncOptions, offer: Option<Arc<Frame>>) {
    RELAY_ENABLED.store(options.relay, Ordering::Relaxed);
    CLIENT.with_borrow_mut(|client| {
        let flags = Flags {
            send: options.send,
            receive: options.receive,
        };
        if client.options != flags {
            client.options = flags;
            if !flags.receive {
                client.session.received.clear();
            }
            if !flags.send {
                client.session.sent = None;
            }
            client.session.tries = 0;
            client.session.last_hello = None;
            client.session.ready = false;
        }
        client.offer = offer;
    });
}

pub(in crate::game) fn has_received() -> bool {
    CLIENT.with_borrow(|client| !client.session.received.is_empty())
}

pub(in crate::game) fn received(player: u128) -> Option<Skin> {
    CLIENT.with_borrow(|client| client.session.received.get(&player).cloned())
}

pub(in crate::game) fn disconnect() {
    CLIENT.with_borrow_mut(|client| client.session = Session::default());
}

pub(in crate::game) fn client_tick(game: &mut super::Game<'_>) {
    if game.remote.is_none() {
        return;
    }
    CLIENT.with_borrow_mut(|client| {
        let session = &mut client.session;
        let enabled = client.options.send || client.options.receive;
        if !enabled && !session.advertised {
            return;
        }
        let now = Instant::now();
        if !session.ready {
            if session.tries < MAX_HELLOS
                && session
                    .last_hello
                    .is_none_or(|last| now.duration_since(last) >= HELLO_INTERVAL)
            {
                session.last_hello = Some(now);
                if game
                    .native_net_send_to_server(lan::CHANNEL, &lan::hello(client.options))
                    .is_ok()
                {
                    session.advertised = enabled;
                    session.tries += 1;
                }
            }
        } else if client.options.send
            && client.offer != session.sent
            && session
                .last_upload
                .is_none_or(|last| now.duration_since(last) >= SEND_INTERVAL)
        {
            let payload = lan::upload(client.offer.as_deref());
            if game
                .native_net_send_to_server(lan::CHANNEL, &payload)
                .is_ok()
            {
                session.last_upload = Some(now);
                session.sent.clone_from(&client.offer);
            }
        }
    });
}

pub(in crate::game) fn from_server(channel: &str, bytes: &[u8]) {
    if channel != lan::CHANNEL {
        return;
    }
    let Some(message) = lan::decode_server(bytes) else {
        return;
    };
    CLIENT.with_borrow_mut(|client| {
        let session = &mut client.session;
        if session.tries == 0 {
            return;
        }
        match message {
            FromServer::Ready => session.ready = true,
            FromServer::Reset => *session = Session::default(),
            _ if !(session.ready && client.options.receive) => {}
            FromServer::Clear(owner) => {
                session.received.remove(&owner);
            }
            FromServer::Skin(owner, slim, rgba) => {
                if session.received.len() >= lan::MAX_PEERS
                    && !session.received.contains_key(&owner)
                {
                    return;
                }
                client.revision += 1;
                let skin = Skin {
                    texture: Arc::new(Texture {
                        location: format!("skin_tailing/lan/{}", client.revision),
                        rgba: rgba.to_vec(),
                    }),
                    model: if slim { Model::Alex } else { Model::Steve },
                };
                session.received.insert(owner, skin);
            }
        }
    });
}

pub(in crate::game) fn from_client(
    game: &super::Game<'_>,
    player: u128,
    channel: &str,
    bytes: &[u8],
) {
    if game.serving.is_some() && channel == lan::CHANNEL && RELAY_ENABLED.load(Ordering::Relaxed) {
        SERVER.with_borrow_mut(|server| server.handle(player, bytes, Instant::now()));
    }
}

pub(in crate::game) fn server_tick(game: &mut super::Game<'_>) {
    if game.serving.is_none() {
        return;
    }
    SERVER.with_borrow_mut(|server| {
        let send = |player, data: &[u8]| {
            game.native_net_send_to_player(player, lan::CHANNEL, data)
                .is_ok()
        };
        if RELAY_ENABLED.load(Ordering::Relaxed) {
            server.tick(send);
        } else {
            server.disable(send);
        }
    });
}

pub(in crate::game) fn leave(player: u128) {
    SERVER.with_borrow_mut(|server| server.leave(player));
}

pub(in crate::game) fn stop() {
    SERVER.with_borrow_mut(|server| *server = Relay::default());
}
