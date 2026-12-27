// Skin Tailing protocol v1. The game adapters only need to forward opaque payloads.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const CHANNEL: &str = "skin_tailing:sync";
const VERSION: u8 = 1;
pub const RGBA_BYTES: usize = 64 * 64 * 4;
pub const MAX_PEERS: usize = 32;
const MAX_SENDS_PER_TICK: usize = 8;
const UPDATE_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub slim: bool,
    pub rgba: Vec<u8>,
}

impl Frame {
    pub fn new(slim: bool, rgba: &[u8]) -> Option<Self> {
        (rgba.len() == RGBA_BYTES).then(|| Self {
            slim,
            rgba: rgba.to_vec(),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub send: bool,
    pub receive: bool,
}

pub enum FromClient<'a> {
    Hello(Flags),
    Skin(bool, &'a [u8]),
    Clear,
}

pub enum FromServer<'a> {
    Ready,
    Reset,
    Skin(u128, bool, &'a [u8]),
    Clear(u128),
}

pub fn decode_client(bytes: &[u8]) -> Option<FromClient<'_>> {
    match bytes {
        [VERSION, 0, flags @ 0..=3] => Some(FromClient::Hello(Flags {
            send: flags & 1 != 0,
            receive: flags & 2 != 0,
        })),
        [VERSION, 1, model @ 0..=1, rgba @ ..] if rgba.len() == RGBA_BYTES => {
            Some(FromClient::Skin(*model == 1, rgba))
        }
        [VERSION, 2] => Some(FromClient::Clear),
        _ => None,
    }
}

pub fn decode_server(bytes: &[u8]) -> Option<FromServer<'_>> {
    match bytes {
        [VERSION, 0] => Some(FromServer::Ready),
        [VERSION, 3] => Some(FromServer::Reset),
        [VERSION, 1, model @ 0..=1, body @ ..] if body.len() == 16 + RGBA_BYTES => {
            let (owner, rgba) = body.split_at(16);
            Some(FromServer::Skin(
                u128::from_be_bytes(owner.try_into().ok()?),
                *model == 1,
                rgba,
            ))
        }
        [VERSION, 2, owner @ ..] => Some(FromServer::Clear(u128::from_be_bytes(
            owner.try_into().ok()?,
        ))),
        _ => None,
    }
}

pub fn hello(flags: Flags) -> [u8; 3] {
    [
        VERSION,
        0,
        u8::from(flags.send) | (u8::from(flags.receive) << 1),
    ]
}

pub fn upload(skin: Option<&Frame>) -> Vec<u8> {
    if let Some(skin) = skin {
        let mut bytes = Vec::with_capacity(3 + RGBA_BYTES);
        bytes.extend([VERSION, 1, u8::from(skin.slim)]);
        bytes.extend(&skin.rgba);
        bytes
    } else {
        vec![VERSION, 2]
    }
}

#[derive(Default)]
struct Peer {
    flags: Flags,
    pending_ack: bool,
    last_upload: Option<Instant>,
    last_hello: Option<Instant>,
    known: BTreeMap<u128, u64>,
}

#[derive(Default)]
pub struct Relay {
    peers: BTreeMap<u128, Peer>,
    skins: BTreeMap<u128, (u64, Frame)>,
    revision: u64,
}

impl Relay {
    // `player` is supplied by Horizon's connection, never by the submitting peer.
    pub fn handle(&mut self, player: u128, bytes: &[u8], now: Instant) {
        let Some(message) = decode_client(bytes) else {
            return;
        };
        if let FromClient::Hello(flags) = message {
            if !self.peers.contains_key(&player) && self.peers.len() >= MAX_PEERS {
                return;
            }
            let peer = self.peers.entry(player).or_default();
            if peer.flags == flags
                && peer
                    .last_hello
                    .is_some_and(|last| now.duration_since(last) < UPDATE_INTERVAL)
            {
                return;
            }
            peer.last_hello = Some(now);
            peer.flags = flags;
            peer.pending_ack = true;
            if !flags.receive {
                peer.known.clear();
            }
            if !flags.send {
                self.skins.remove(&player);
            }
            return;
        }
        let Some(peer) = self.peers.get_mut(&player).filter(|peer| peer.flags.send) else {
            return;
        };
        if matches!(message, FromClient::Clear) {
            self.skins.remove(&player);
            return;
        }
        if peer
            .last_upload
            .is_some_and(|last| now.duration_since(last) < UPDATE_INTERVAL)
        {
            return;
        }
        if let FromClient::Skin(slim, rgba) = message {
            peer.last_upload = Some(now);
            if self
                .skins
                .get(&player)
                .is_some_and(|(_, skin)| skin.slim == slim && skin.rgba == rgba)
            {
                return;
            }
            if let Some(frame) = Frame::new(slim, rgba) {
                self.revision += 1;
                self.skins.insert(player, (self.revision, frame));
            }
        }
    }

    pub fn leave(&mut self, player: u128) {
        self.peers.remove(&player);
        self.skins.remove(&player);
    }

    pub fn disable(&mut self, mut send: impl FnMut(u128, &[u8]) -> bool) {
        for &peer in self.peers.keys() {
            send(peer, &[VERSION, 3]);
        }
        self.peers.clear();
        self.skins.clear();
    }

    pub fn tick(&mut self, mut send: impl FnMut(u128, &[u8]) -> bool) {
        let mut budget = MAX_SENDS_PER_TICK;
        for (&player, peer) in &mut self.peers {
            if budget == 0 {
                break;
            }
            if peer.pending_ack {
                budget -= 1;
                if send(player, &[VERSION, 0]) {
                    peer.pending_ack = false;
                }
                continue;
            }
            if !peer.flags.receive {
                continue;
            }
            if let Some(&owner) = peer
                .known
                .keys()
                .find(|owner| !self.skins.contains_key(owner))
            {
                let mut payload = [0; 18];
                payload[..2].copy_from_slice(&[VERSION, 2]);
                payload[2..].copy_from_slice(&owner.to_be_bytes());
                if send(player, &payload) {
                    peer.known.remove(&owner);
                }
                budget -= 1;
                continue;
            }
            if let Some((&owner, (revision, skin))) =
                self.skins.iter().find(|(owner, (revision, _))| {
                    **owner != player && peer.known.get(owner) != Some(revision)
                })
            {
                let mut payload = Vec::with_capacity(19 + RGBA_BYTES);
                payload.extend([VERSION, 1, u8::from(skin.slim)]);
                payload.extend(owner.to_be_bytes());
                payload.extend(&skin.rgba);
                if send(player, &payload) {
                    peer.known.insert(owner, *revision);
                }
                budget -= 1;
            }
        }
    }
}
