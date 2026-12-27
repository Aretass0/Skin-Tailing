#![cfg(unix)]

use skin_tailing::{Loader, Model};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
const NAME: &str = "LanGuest";
const UUID: &str = "00112233-4455-6677-8899-aabbccddeeff";
const ID: u128 = 0x00112233445566778899aabbccddeeff;

struct GameDir(PathBuf);

impl GameDir {
    fn new() -> Self {
        let root = loop {
            let suffix = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir()
                .join(format!("skin-tailing-test-{}-{suffix}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => break root,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        };
        fs::create_dir_all(root.join("config/skin_tailing/skins")).unwrap();
        Self(root)
    }

    fn config(&self, config: &str) {
        fs::write(self.0.join("config/skin_tailing/skins.toml"), config).unwrap();
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.join("config/skin_tailing/skins").join(file)
    }
}

impl Drop for GameDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn png(width: u32, height: u32, pixel: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&pixel.repeat((width * height) as usize))
        .unwrap();
    writer.finish().unwrap();
    bytes
}

// The game adapter supplies Horizon's real normalizer. This fixture checks the
// decoder/normalizer boundary with independently known pixels and dimensions.
fn fixture_normalizer(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    assert_eq!(w, 64);
    assert!(matches!(h, 32 | 64));
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    let mut result = rgba.to_vec();
    result.resize(64 * 64 * 4, 0);
    Some(result)
}

#[test]
fn uuid_takes_precedence_and_models_and_alpha_survive_import() {
    let game = GameDir::new();
    fs::write(game.path("named.png"), png(64, 32, [20, 40, 60, 80])).unwrap();
    fs::write(game.path("uuid.png"), png(64, 64, [30, 50, 70, 90])).unwrap();
    game.config(&format!(
        r#"
        [uuid."{UUID}"]
        file = "uuid.png"
        model = "alex"
        [name.{NAME}]
        file = "named.png"
    "#
    ));
    let skins = Loader::default().load(&game.0, fixture_normalizer).unwrap();
    let exact = skins.get(ID, Some(NAME)).unwrap();
    let named = skins.get(5, Some(NAME)).unwrap();
    assert_eq!(exact.model, Model::Alex);
    assert_eq!(&exact.texture.rgba[..4], &[30, 50, 70, 90]);
    assert_eq!(named.model, Model::Steve);
    assert_eq!(&named.texture.rgba[..4], &[20, 40, 60, 80]);
    assert_eq!(&named.texture.rgba[32 * 64 * 4..][..4], &[0; 4]);
    assert!(skins.get(5, Some("languest")).is_none());
}

#[test]
fn replaces_and_removes_an_assignment_without_redecoding_unmodified_assets() {
    let game = GameDir::new();
    let mut loader = Loader::default();
    fs::write(game.path("guest.png"), png(64, 64, [20, 40, 60, 255])).unwrap();
    game.config("[name.LanGuest]\nfile = 'guest.png'\n");
    let current = || Some(NAME);
    let before = loader.load(&game.0, fixture_normalizer).unwrap();
    let skin = &before.get(0, current()).unwrap().texture;
    fn unexpected_decode(_: u32, _: u32, _: &[u8]) -> Option<Vec<u8>> {
        panic!("cache miss")
    }
    let same = loader.load(&game.0, unexpected_decode).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        skin,
        &same.get(0, current()).unwrap().texture
    ));
    fs::write(game.path("new.png"), png(64, 64, [255, 0, 20, 140])).unwrap();
    fs::rename(game.path("new.png"), game.path("guest.png")).unwrap();
    let after = loader.load(&game.0, fixture_normalizer).unwrap();
    let updated = &after.get(0, current()).unwrap().texture;
    assert_ne!(skin.location, updated.location);
    assert_eq!(&updated.rgba[..4], &[255, 0, 20, 140]);
    game.config("");
    assert!(
        loader
            .load(&game.0, fixture_normalizer)
            .unwrap()
            .get(0, current())
            .is_none()
    );
}

#[test]
fn rejects_invalid_config_and_untrusted_image_inputs() {
    let game = GameDir::new();
    let mut loader = Loader::default();
    for path in [
        "../private.png",
        "/private.png",
        "guest.jpg",
        "nested/guest.png",
    ] {
        game.config(&format!("[name.LanGuest]\nfile = '{path}'\n"));
        assert!(loader.load(&game.0, fixture_normalizer).is_err());
    }
    game.config(&format!(
        "[uuid.'{UUID}']\nfile = 'missing.png'\n[name.LanGuest]\nfile = 'guest.png'\n"
    ));
    let mut truncated = png(64, 64, [5, 6, 7, 8]);
    truncated.truncate(truncated.len() - 20);
    for bad in [
        vec![0; 2],
        vec![0; 256 * 1024 + 1],
        png(128, 64, [0; 4]),
        truncated,
    ] {
        fs::write(game.path("candidate.png"), bad).unwrap();
        fs::rename(game.path("candidate.png"), game.path("guest.png")).unwrap();
        let skins = loader.load(&game.0, fixture_normalizer).unwrap();
        assert_eq!(skins.unavailable(), 2);
        assert!(skins.get(0, Some(NAME)).is_none());
    }
    fs::write(game.path("guest.png"), png(64, 64, [5, 6, 7, 8])).unwrap();
    let skins = loader.load(&game.0, fixture_normalizer).unwrap();
    assert!(skins.get(ID, Some(NAME)).is_none());
    assert!(skins.get(0, Some(NAME)).is_some());
}

#[test]
fn refuses_symlinked_assets_and_config_paths() {
    let game = GameDir::new();
    let mut loader = Loader::default();
    let external = game.0.join("other.png");
    fs::write(&external, png(64, 64, [0; 4])).unwrap();
    std::os::unix::fs::symlink(external, game.path("guest.png")).unwrap();
    game.config("[name.LanGuest]\nfile = 'guest.png'\n");
    let snapshot = loader.load(&game.0, fixture_normalizer).unwrap();
    assert_eq!(snapshot.unavailable(), 1);
    let config = game.0.join("config/skin_tailing/skins.toml");
    let moved = game.0.join("outside.toml");
    fs::rename(&config, &moved).unwrap();
    std::os::unix::fs::symlink(moved, config).unwrap();
    assert!(loader.load(&game.0, fixture_normalizer).is_err());
}

#[test]
fn sync_options_and_the_own_offer_are_parsed_and_validated() {
    let game = GameDir::new();
    let mut loader = Loader::default();
    fs::write(game.path("outgoing.png"), png(64, 64, [1, 2, 3, 255])).unwrap();
    game.config(
        "[sync]\nsend = true\nreceive = true\nrelay = false\n\
         [own]\nfile = 'outgoing.png'\nmodel = 'alex'\n",
    );
    let skins = loader.load(&game.0, fixture_normalizer).unwrap();
    assert!(skins.sync.send);
    assert!(skins.sync.receive);
    assert!(!skins.sync.relay);
    let own = skins.own.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(own.model, Model::Alex);
    assert_eq!(&own.texture.rgba[..4], &[1, 2, 3, 255]);
    game.config("");
    let idle = loader.load(&game.0, fixture_normalizer).unwrap();
    assert_eq!(idle.sync, Default::default());
    assert!(idle.own.is_none());
    game.config("[sync]\nsend = true\n[own]\nfile = 'missing.png'\n");
    let missing = loader.load(&game.0, fixture_normalizer).unwrap();
    assert!(missing.sync.send);
    assert!(missing.own.as_ref().unwrap().is_none());
    assert_eq!(missing.unavailable(), 1);
    game.config("[sync]\nsend = true\nbogus = true\n");
    assert!(loader.load(&game.0, fixture_normalizer).is_err());
}
