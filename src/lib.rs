// Disk-backed assignments and bounded PNG decoding shared by the game adapters.

use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{self, BufReader, Cursor, Read};
use std::sync::Arc;

const MAX_CONFIG_BYTES: usize = 32 * 1024;
const MAX_PNG_BYTES: usize = 256 * 1024;
const MAX_ASSIGNMENTS: usize = 64;
const RGBA_BYTES: usize = 64 * 64 * 4;

/// Player arm geometry to use with the texture.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    #[default]
    Steve,
    Alex,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    file: String,
    #[serde(default)]
    model: Model,
}

/// Per-instance consent for LAN skin exchange. Each role defaults to disabled.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SyncOptions {
    /// Share the current skin with a host running Skin Tailing.
    pub send: bool,
    /// Display skins the host relays.
    pub receive: bool,
    /// Relay skins when this instance hosts an integrated world.
    pub relay: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    uuid: HashMap<String, Assignment>,
    name: HashMap<String, Assignment>,
    sync: SyncOptions,
    own: Option<Assignment>,
}

fn parse_config(bytes: &[u8]) -> Result<Config, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "configuration must be UTF-8")?;
    let config: Config = toml::from_str(text).map_err(|_| "invalid assignment TOML")?;
    if config.uuid.len() + config.name.len() + usize::from(config.own.is_some()) > MAX_ASSIGNMENTS {
        return Err("at most 64 assignments are allowed");
    }
    let mut uuids = HashSet::new();
    for input in config.uuid.keys() {
        let uuid = parse_uuid(input).ok_or("invalid player UUID")?;
        if !uuids.insert(uuid) {
            return Err("duplicate player UUID");
        }
    }
    if config.name.keys().any(|n| {
        !(1..=16).contains(&n.len()) || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }) {
        return Err("invalid player name");
    }
    if config
        .uuid
        .values()
        .chain(config.name.values())
        .chain(config.own.iter())
        .any(|a| !png_name(&a.file))
    {
        return Err("skin names must be plain .png filenames");
    }
    Ok(config)
}

fn parse_uuid(text: &str) -> Option<u128> {
    if text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return u128::from_str_radix(text, 16).ok();
    }
    if text.len() != 36
        || !text.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    u128::from_str_radix(&text.replace('-', ""), 16).ok()
}

fn png_name(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(|stem| {
        (1..=64).contains(&stem.len())
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

/// Per-build adapter for normalizing a decoded Minecraft skin to 64×64 RGBA.
pub type NormalizeSkin = fn(u32, u32, &[u8]) -> Option<Vec<u8>>;

fn decode_png(bytes: &[u8], normalize: NormalizeSkin) -> Option<Vec<u8>> {
    if bytes.len() > MAX_PNG_BYTES {
        return None;
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 1024 * 1024 });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let info = decoder.read_header_info().ok()?;
    if info.width != 64 || !matches!(info.height, 32 | 64) {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() {
        return None;
    }
    let size = reader.output_buffer_size()?;
    if size > RGBA_BYTES {
        return None;
    }
    let mut decoded = vec![0; size];
    let frame = reader.next_frame(&mut decoded).ok()?;
    reader.finish().ok()?;
    let pixels = &decoded[..frame.buffer_size()];
    use png::ColorType::*;
    let convert = || {
        let mut rgba = Vec::with_capacity((frame.width * frame.height * 4) as usize);
        match frame.color_type {
            Rgb => rgba.extend(
                pixels
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|&[r, g, b]| [r, g, b, 255]),
            ),
            Grayscale => rgba.extend(pixels.iter().flat_map(|&g| [g, g, g, 255])),
            GrayscaleAlpha => rgba.extend(
                pixels
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|&[g, a]| [g, g, g, a]),
            ),
            Indexed | Rgba => return None,
        }
        Some(rgba)
    };
    let converted;
    let rgba = if frame.color_type == Rgba {
        pixels
    } else {
        converted = convert()?;
        &converted
    };
    normalize(frame.width, frame.height, rgba).filter(|data| data.len() == RGBA_BYTES)
}

/// An immutable decoded texture shared by all assignments that reference the same file.
#[derive(Debug, PartialEq, Eq)]
pub struct Texture {
    /// Atlas identifier unique to this version of the texture within the process.
    pub location: String,
    /// Normalized 64×64 RGBA pixels.
    pub rgba: Vec<u8>,
}

/// A locally selected texture and its geometry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skin {
    /// Decoded pixels and their atlas identity.
    pub texture: Arc<Texture>,
    /// Geometry chosen in the assignment.
    pub model: Model,
}

/// The last valid set of assignments, published from the loader to the client.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skins {
    by_uuid: HashMap<u128, Option<Skin>>,
    by_name: HashMap<String, Skin>,
    unavailable: usize,
    /// Local opt-in settings for sending, receiving and relaying.
    pub sync: SyncOptions,
    /// Explicit outbound assignment, including a missing image when configured.
    pub own: Option<Option<Skin>>,
}

impl Skins {
    /// Resolve an exact UUID first, then an exact profile name. A broken UUID assignment
    /// falls back to Horizon rather than borrowing the name assignment.
    pub fn get(&self, uuid: u128, name: Option<&str>) -> Option<&Skin> {
        match self.by_uuid.get(&uuid) {
            Some(skin) => skin.as_ref(),
            None => self.by_name.get(name?),
        }
    }

    /// Whether any loaded assignment can override a remote player.
    pub fn has_skins(&self) -> bool {
        !self.by_name.is_empty() || self.by_uuid.values().any(Option::is_some)
    }

    /// Count configured entries whose file could not be loaded.
    pub fn unavailable(&self) -> usize {
        self.unavailable
    }
}

#[cfg(unix)]
mod disk {
    use super::*;
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::fs::{File, Metadata};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Stamp {
        device: u64,
        inode: u64,
        revision: (i64, i64),
        length: u64,
    }

    impl From<&Metadata> for Stamp {
        fn from(m: &Metadata) -> Self {
            Self {
                device: m.dev(),
                inode: m.ino(),
                revision: (m.ctime(), m.ctime_nsec()),
                length: m.len(),
            }
        }
    }

    fn directory(parent: &File, name: &str) -> io::Result<File> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(parent, name, flags, Mode::empty())?.into())
    }

    fn file(parent: &File, name: &str) -> io::Result<(File, Stamp)> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file: File = openat(parent, name, flags, Mode::empty())?.into();
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((file, Stamp::from(&metadata)))
    }

    fn read(file: File, stamp: Stamp, limit: usize) -> io::Result<Vec<u8>> {
        if stamp.length > limit as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = Vec::new();
        BufReader::new(&file)
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > limit || Stamp::from(&file.metadata()?) != stamp {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    #[derive(Clone)]
    struct Cached {
        stamp: Stamp,
        texture: Option<Arc<Texture>>,
    }

    /// Worker-owned disk cache. A failed config reload leaves its last snapshot usable.
    #[derive(Default)]
    pub struct Loader {
        files: HashMap<String, Cached>,
        next_texture: u64,
    }

    impl Loader {
        /// Read assignments below `<game>/config/skin_tailing` and decode new or changed files.
        pub fn load(
            &mut self,
            game: &Path,
            normalize: NormalizeSkin,
        ) -> Result<Skins, &'static str> {
            match self.load_dir(game, normalize) {
                Err(LoadError::Config(message)) => Err(message),
                Err(LoadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                    self.files.clear();
                    Ok(Skins::default())
                }
                Err(LoadError::Io(_)) => Err("could not safely read the configuration"),
                Ok(skins) => Ok(skins),
            }
        }

        fn load_dir(&mut self, game: &Path, normalize: NormalizeSkin) -> Result<Skins, LoadError> {
            let game: File = open(
                game,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(io::Error::from)?
            .into();
            let root = directory(&directory(&game, "config")?, "skin_tailing")?;
            let (config, stamp) = file(&root, "skins.toml")?;
            let config =
                parse_config(&read(config, stamp, MAX_CONFIG_BYTES)?).map_err(LoadError::Config)?;
            let skins = directory(&root, "skins").ok();
            let mut used = HashSet::new();
            let mut result = Skins {
                sync: config.sync,
                ..Skins::default()
            };
            if let Some(assignment) = config.own {
                used.insert(assignment.file.clone());
                let skin = self.load_skin(skins.as_ref(), assignment, normalize);
                result.unavailable += usize::from(skin.is_none());
                result.own = Some(skin);
            }
            for (id, assignment) in config.uuid {
                used.insert(assignment.file.clone());
                let skin = self.load_skin(skins.as_ref(), assignment, normalize);
                result.unavailable += usize::from(skin.is_none());
                if let Some(uuid) = parse_uuid(&id) {
                    result.by_uuid.insert(uuid, skin);
                }
            }
            for (name, assignment) in config.name {
                used.insert(assignment.file.clone());
                let skin = self.load_skin(skins.as_ref(), assignment, normalize);
                result.unavailable += usize::from(skin.is_none());
                if let Some(skin) = skin {
                    result.by_name.insert(name, skin);
                }
            }
            self.files.retain(|name, _| used.contains(name));
            Ok(result)
        }

        fn load_skin(
            &mut self,
            folder: Option<&File>,
            assignment: Assignment,
            normalize: NormalizeSkin,
        ) -> Option<Skin> {
            let name = assignment.file;
            let Some((file, stamp)) = folder.and_then(|folder| file(folder, &name).ok()) else {
                self.files.remove(&name);
                return None;
            };
            let previous = self.files.get(&name);
            let texture = if let Some(cached) = previous
                && cached.stamp == stamp
            {
                cached.texture.clone()
            } else {
                let texture = read(file, stamp, MAX_PNG_BYTES)
                    .ok()
                    .and_then(|bytes| decode_png(&bytes, normalize));
                let texture = texture.map(|rgba| {
                    if let Some(previous) = previous.and_then(|cached| cached.texture.as_ref())
                        && previous.rgba == rgba
                    {
                        return previous.clone();
                    }
                    self.next_texture += 1;
                    Arc::new(Texture {
                        location: format!("skin_tailing/{}", self.next_texture),
                        rgba,
                    })
                });
                self.files.insert(
                    name,
                    Cached {
                        stamp,
                        texture: texture.clone(),
                    },
                );
                texture
            };
            Some(Skin {
                texture: texture?,
                model: assignment.model,
            })
        }
    }

    enum LoadError {
        Io(io::Error),
        Config(&'static str),
    }

    impl From<io::Error> for LoadError {
        fn from(error: io::Error) -> Self {
            Self::Io(error)
        }
    }
}

#[cfg(unix)]
pub use disk::Loader;
