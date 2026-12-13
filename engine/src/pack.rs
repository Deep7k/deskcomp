//! Loads a sprite pack: every frame is decoded once into premultiplied BGRA.

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;

use serde::Deserialize;

pub struct Frame {
    pub width: i32,
    pub height: i32,
    /// The pixel that stays fixed on screen: bottom centre, at the feet.
    pub anchor: (i32, i32),
    /// Premultiplied BGRA, top row first.
    pub pixels: Vec<u32>,
}

pub struct Animation {
    pub fps: f32,
    /// Whether it starts over, or holds its last frame.
    pub loops: bool,
    /// Indices into `Pack::frames`.
    pub frames: Vec<usize>,
}

pub struct Pack {
    /// Which way the art looks. The other direction is mirrored when drawn.
    pub faces_left: bool,
    pub frames: Vec<Frame>,
    pub animations: Vec<Animation>,
    /// Pet state name to the animations that may play for it.
    states: HashMap<String, Vec<usize>>,
    idle: [usize; 1],
}

#[derive(Deserialize)]
struct Manifest {
    facing: Facing,
    animations: HashMap<String, ManifestAnimation>,
    #[serde(default)]
    states: HashMap<String, Vec<String>>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Facing {
    Left,
    Right,
}

#[derive(Deserialize)]
struct ManifestAnimation {
    fps: f32,
    #[serde(default, rename = "loop")]
    loops: bool,
    frames: Vec<ManifestFrame>,
}

#[derive(Deserialize)]
struct ManifestFrame {
    file: String,
    anchor: (i32, i32),
}

impl Pack {
    pub fn load(dir: &Path) -> Result<Pack, Box<dyn Error>> {
        let text = std::fs::read_to_string(dir.join("manifest.json"))?;
        let manifest: Manifest = serde_json::from_str(&text)?;

        let mut frames = Vec::new();
        let mut loaded: HashMap<String, usize> = HashMap::new();
        let mut animations = Vec::new();
        let mut names: HashMap<String, usize> = HashMap::new();
        for (name, animation) in manifest.animations {
            if animation.frames.is_empty() || animation.fps <= 0.0 {
                return Err(format!("animation '{name}' needs frames and a positive fps").into());
            }
            let mut indices = Vec::with_capacity(animation.frames.len());
            for entry in animation.frames {
                // Animations can share a file, which is then decoded only once.
                let index = match loaded.get(&entry.file) {
                    Some(&index) => index,
                    None => {
                        frames.push(load_frame(&dir.join(&entry.file), entry.anchor)?);
                        loaded.insert(entry.file, frames.len() - 1);
                        frames.len() - 1
                    }
                };
                indices.push(index);
            }
            names.insert(name, animations.len());
            animations.push(Animation {
                fps: animation.fps,
                loops: animation.loops,
                frames: indices,
            });
        }

        let Some(&idle) = names.get("idle") else {
            return Err("the pack has no 'idle' animation".into());
        };
        let mut states = HashMap::new();
        for (state, wanted) in manifest.states {
            let found = wanted
                .iter()
                .map(|name| names.get(name).copied())
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| format!("state '{state}' uses an unknown animation"))?;
            states.insert(state, found);
        }
        Ok(Pack {
            faces_left: manifest.facing == Facing::Left,
            frames,
            animations,
            states,
            idle: [idle],
        })
    }

    /// The animations for a state, never empty. Falls back to idle.
    pub fn animations_for(&self, state: &str) -> &[usize] {
        match self.states.get(state) {
            Some(list) if !list.is_empty() => list,
            _ => &self.idle,
        }
    }
}

fn load_frame(path: &Path, anchor: (i32, i32)) -> Result<Frame, Box<dyn Error>> {
    let image = image::open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .into_rgba8();
    Ok(Frame {
        width: i32::try_from(image.width())?,
        height: i32::try_from(image.height())?,
        anchor,
        pixels: image.pixels().map(|pixel| premultiply(pixel.0)).collect(),
    })
}

fn premultiply([r, g, b, a]: [u8; 4]) -> u32 {
    let scale = |channel: u8| (u32::from(channel) * u32::from(a) + 127) / 255;
    u32::from(a) << 24 | scale(r) << 16 | scale(g) << 8 | scale(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplies_into_bgra_order() {
        assert_eq!(premultiply([10, 20, 30, 255]), 0xFF0A_141E);
        assert_eq!(premultiply([255, 255, 255, 0]), 0);
        assert_eq!(premultiply([255, 128, 0, 128]), 0x8080_4000);
    }

    #[test]
    fn loads_the_bundled_cat_pack() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/orange-cream-cat");
        let pack = Pack::load(&dir).unwrap();
        let idle = &pack.animations[pack.animations_for("idle")[0]];
        assert_eq!((idle.frames.len(), idle.loops), (8, true));
        // A state the pack does not mention falls back to idle.
        assert_eq!(pack.animations_for("dance"), pack.animations_for("idle"));
        assert_ne!(pack.animations_for("sleep"), pack.animations_for("idle"));
        for frame in &pack.frames {
            assert_eq!(frame.pixels.len(), (frame.width * frame.height) as usize);
        }
    }
}
