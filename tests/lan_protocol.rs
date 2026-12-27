#[path = "../src/lan.rs"]
mod lan;

use lan::{Flags, Frame, FromServer, RGBA_BYTES, Relay};
use std::time::{Duration, Instant};

const BOTH: Flags = Flags {
    send: true,
    receive: true,
};
const RECEIVE: Flags = Flags {
    send: false,
    receive: true,
};
const SEND: Flags = Flags {
    send: true,
    receive: false,
};

fn tick(relay: &mut Relay) -> Vec<(u128, Vec<u8>)> {
    let mut messages = Vec::new();
    relay.tick(|player, payload| {
        messages.push((player, payload.to_vec()));
        true
    });
    messages
}

#[test]
fn shares_only_to_subscribers_and_binds_the_owner_to_the_connection() {
    let mut relay = Relay::default();
    let now = Instant::now();
    let image = Frame::new(true, &vec![173; RGBA_BYTES]).unwrap();
    let offer = lan::upload(Some(&image));
    assert_eq!(lan::CHANNEL, "skin_tailing:sync");
    relay.handle(99, &offer, now);
    relay.handle(7, &lan::hello(SEND), now);
    relay.handle(8, &lan::hello(RECEIVE), now);
    relay.handle(9, &lan::hello(SEND), now);
    relay.handle(7, &offer, now);
    let acknowledgments = tick(&mut relay);
    assert_eq!(acknowledgments.len(), 3);
    assert!(
        acknowledgments
            .iter()
            .all(|(_, b)| matches!(lan::decode_server(b), Some(FromServer::Ready)))
    );
    let deliveries = tick(&mut relay);
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].0, 8);
    match lan::decode_server(&deliveries[0].1) {
        Some(FromServer::Skin(7, true, rgba)) => assert_eq!(rgba, image.rgba),
        _ => panic!("wrong owner or skin"),
    }
    assert!(tick(&mut relay).is_empty());
}

#[test]
fn catches_up_late_joiners_and_clears_on_leave_or_opt_out() {
    let now = Instant::now();
    let mut relay = Relay::default();
    let frame = Frame::new(false, &vec![42; RGBA_BYTES]).unwrap();
    relay.handle(1, &lan::hello(BOTH), now);
    relay.handle(1, &lan::upload(Some(&frame)), now);
    tick(&mut relay);
    relay.handle(2, &lan::hello(RECEIVE), now);
    tick(&mut relay);
    let got = tick(&mut relay);
    assert!(matches!(
        lan::decode_server(&got[0].1),
        Some(FromServer::Skin(1, false, _))
    ));
    relay.leave(1);
    let cleared = tick(&mut relay);
    assert_eq!(cleared[0].0, 2);
    assert!(matches!(
        lan::decode_server(&cleared[0].1),
        Some(FromServer::Clear(1))
    ));
    relay.handle(3, &lan::hello(BOTH), now);
    relay.handle(3, &lan::upload(Some(&frame)), now);
    let joined = tick(&mut relay);
    assert!(joined.iter().any(|(_, bytes)| matches!(
        lan::decode_server(bytes),
        Some(FromServer::Skin(3, false, _))
    )));
    relay.handle(3, &lan::hello(RECEIVE), now);
    let changed = tick(&mut relay);
    assert!(
        changed
            .iter()
            .any(|(_, bytes)| matches!(lan::decode_server(bytes), Some(FromServer::Clear(3))))
    );
    relay.disable(|_, payload| {
        assert!(matches!(
            lan::decode_server(payload),
            Some(FromServer::Reset)
        ));
        true
    });
    assert!(tick(&mut relay).is_empty());
}

#[test]
fn rejects_wrong_versions_and_malformed_messages_and_retries_a_busy_delivery() {
    let now = Instant::now();
    let mut relay = Relay::default();
    assert!(lan::decode_client(&[7, 0, 3]).is_none());
    assert!(lan::decode_client(&[1, 0, 8]).is_none());
    assert!(lan::decode_client(&[1, 1, 0, 31]).is_none());
    assert!(lan::decode_server(&[1, 2, 0]).is_none());
    assert!(Frame::new(false, &[]).is_none());
    relay.handle(1, &lan::hello(SEND), now);
    relay.handle(2, &lan::hello(RECEIVE), now);
    tick(&mut relay);
    let first = Frame::new(false, &vec![17; RGBA_BYTES]).unwrap();
    let next = Frame::new(true, &vec![19; RGBA_BYTES]).unwrap();
    relay.handle(1, &lan::upload(Some(&first)), now);
    relay.handle(1, &lan::upload(Some(&next)), now);
    relay.tick(|_, _| false);
    let got = tick(&mut relay);
    assert!(
        matches!(lan::decode_server(&got[0].1), Some(FromServer::Skin(1, false, body)) if body == first.rgba)
    );
    relay.handle(1, &lan::upload(Some(&next)), now + Duration::from_secs(2));
    let got = tick(&mut relay);
    assert!(matches!(
        lan::decode_server(&got[0].1),
        Some(FromServer::Skin(1, true, _))
    ));
}
