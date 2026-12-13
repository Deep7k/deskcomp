//! Loads a sprite pack: every frame is decoded once into premultiplied BGRA.

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;

use image::RgbaImage;
use image::imageops::{FilterType, resize};
use serde::Deserialize;

pub struct Frame {
    pub width: i32,
    pub height: i32,
    /// The pixel that stays fixed on screen: bottom centre at the feet, or where
    /// a hanging pet is held.
    pub anchor: (i32, i32),
    /// Premultiplied BGRA, top row first.
    pub pixels: Vec<u32>,
}

pub struct Animation {
    pub fps: f32,
    /// Whether it starts over, or holds its last frame.
    pub loops: bool,
    /// Where a looping animation starts over, so a lead-in plays only once.
    pub loop_from: usize,
    /// The anchor is where the pet is held, not its feet.
    pub hangs: bool,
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
    #[serde(default)]
    loop_from: usize,
    #[serde(default)]
    hangs: bool,
    frames: Vec<ManifestFrame>,
}

#[derive(Deserialize)]
struct ManifestFrame {
    file: String,
    anchor: (i32, i32),
}

impl Pack {
    /// Decode every frame once, resized to `scale`.
    pub fn load(dir: &Path, scale: f32) -> Result<Pack, Box<dyn Error>> {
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
                        frames.push(load_frame(&dir.join(&entry.file), entry.anchor, scale)?);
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
                loop_from: animation.loop_from.min(indices.len() - 1),
                hangs: animation.hangs,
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

    /// For a pet that hangs while held: how far its lowest point is below where
    /// it is held. `None` if it is carried by its feet.
    pub fn hang_drop(&self) -> Option<f32> {
        let animation = &self.animations[self.animations_for("grabbed")[0]];
        let frame = &self.frames[*animation.frames.last()?];
        animation
            .hangs
            .then(|| (frame.height - frame.anchor.1) as f32)
    }

    /// The animations for a state, never empty. Falls back to idle.
    pub fn animations_for(&self, state: &str) -> &[usize] {
        match self.states.get(state) {
            Some(list) if !list.is_empty() => list,
            _ => &self.idle,
        }
    }
}

fn load_frame(path: &Path, anchor: (i32, i32), scale: f32) -> Result<Frame, Box<dyn Error>> {
    let image = image::open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .into_rgba8();
    // Premultiply first, so resizing does not bleed clear pixels into the edge.
    let mut pixels: Vec<u32> = image.pixels().map(|pixel| premultiply(pixel.0)).collect();
    let (mut width, mut height) = image.dimensions();
    let mut anchor = anchor;
    if scale != 1.0 {
        let resized = |length: u32| ((length as f32 * scale).round() as u32).max(1);
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        let source = RgbaImage::from_raw(width, height, bytes).ok_or("bad image size")?;
        (width, height) = (resized(width), resized(height));
        // Channel order does not matter to the filter.
        pixels = resize(&source, width, height, FilterType::Triangle)
            .pixels()
            .map(|pixel| u32::from_le_bytes(pixel.0))
            .collect();
        let moved = |value: i32| (value as f32 * scale).round() as i32;
        anchor = (moved(anchor.0), moved(anchor.1));
    }
    Ok(Frame {
        width: i32::try_from(width)?,
        height: i32::try_from(height)?,
        anchor,
        pixels,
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
        let pack = Pack::load(&dir, 1.0).unwrap();
        let idle = &pack.animations[pack.animations_for("idle")[0]];
        assert_eq!((idle.frames.len(), idle.loops), (8, true));
        // A state the pack does not mention falls back to idle.
        assert_eq!(pack.animations_for("dance"), pack.animations_for("idle"));
        assert_ne!(pack.animations_for("sleep"), pack.animations_for("idle"));
        for frame in &pack.frames {
            assert_eq!(frame.pixels.len(), (frame.width * frame.height) as usize);
        }
    }

    #[test]
    fn the_bundled_pets_hang_from_the_cursor() {
        for name in ["orange-cream-cat", "black-panther"] {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../assets/packs")
                .join(name);
            let pack = Pack::load(&dir, 1.0).unwrap();
            let held = &pack.animations[pack.animations_for("grabbed")[0]];
            assert!(held.loops && held.loop_from > 0, "{name}");
            assert!(pack.hang_drop().is_some_and(|drop| drop > 40.0), "{name}");
        }
    }

    #[test]
    fn every_bundled_pack_loads() {
        let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs");
        for entry in std::fs::read_dir(packs).unwrap() {
            let dir = entry.unwrap().path();
            Pack::load(&dir, 1.0).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        }
    }

    #[test]
    fn a_scaled_pack_has_smaller_frames_and_anchors() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/orange-cream-cat");
        let full = Pack::load(&dir, 1.0).unwrap();
        let half = Pack::load(&dir, 0.5).unwrap();
        let area = |pack: &Pack| pack.frames.iter().map(|f| f.pixels.len()).sum::<usize>();
        assert!(area(&half) < area(&full) / 3);
        for frame in &half.frames {
            assert_eq!(frame.pixels.len(), (frame.width * frame.height) as usize);
            assert!(frame.anchor.1 <= frame.height);
            // Still premultiplied: no channel exceeds the alpha.
            assert!(frame.pixels.iter().all(|p| {
                let [b, g, r, a] = p.to_le_bytes();
                b <= a && g <= a && r <= a
            }));
        }
    }
}
