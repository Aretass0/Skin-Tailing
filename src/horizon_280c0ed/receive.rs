fn receive(channel: &str, data: &[u8]) {
    crate::game::skin_tailing_transport::from_server(channel, data);
}
