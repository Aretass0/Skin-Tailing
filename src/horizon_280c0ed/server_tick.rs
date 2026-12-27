fn server_tick(game: &mut crate::game::Game<'_>, phase: horizon_client::mod_api::ServerTickPhase) {
    if matches!(
        phase,
        horizon_client::mod_api::ServerTickPhase::ServerTickEnd { .. }
    ) {
        crate::game::skin_tailing_transport::server_tick(game);
    }
}
