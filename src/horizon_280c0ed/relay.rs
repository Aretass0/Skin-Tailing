fn relay(game: &crate::game::Game<'_>, player: u128, channel: &str, data: &[u8]) {
    crate::game::skin_tailing_transport::from_client(game, player, channel, data);
}
