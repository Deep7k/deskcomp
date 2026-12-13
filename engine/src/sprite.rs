//! Plays the animation that belongs to the pet's current state.

use std::time::Duration;

use crate::pack::Pack;
use crate::rng::Rng;

/// Tick rate while the pet is moving.
const MOVING_TICK: Duration = Duration::from_millis(33);
/// Tick rate once a one-off animation is holding its last frame.
const HELD_TICK: Duration = Duration::from_millis(250);

pub struct Sprite {
    state: &'static str,
    /// Index into `Pack::animations`.
    animation: usize,
    /// Position within that animation.
    index: usize,
    elapsed: f32,
}

impl Sprite {
    pub fn new(state: &'static str, pack: &Pack, rng: &mut Rng) -> Sprite {
        let choices = pack.animations_for(state);
        Sprite {
            state,
            animation: choices[rng.index(choices.len())],
            index: 0,
            elapsed: 0.0,
        }
    }

    pub fn advance(&mut self, dt: f32, state: &'static str, pack: &Pack, rng: &mut Rng) {
        if state != self.state {
            *self = Sprite::new(state, pack, rng);
            return;
        }
        let animation = &pack.animations[self.animation];
        let frame_time = 1.0 / animation.fps;
        self.elapsed += dt;
        while self.elapsed >= frame_time {
            self.elapsed -= frame_time;
            if self.index + 1 < animation.frames.len() {
                self.index += 1;
            } else if animation.loops {
                self.index = 0;
            }
        }
    }

    /// Index into `Pack::frames` of the picture to show.
    pub fn frame(&self, pack: &Pack) -> usize {
        pack.animations[self.animation].frames[self.index]
    }

    /// How long to sleep before the next update.
    pub fn tick(&self, pack: &Pack, moving: bool) -> Duration {
        let animation = &pack.animations[self.animation];
        if moving {
            MOVING_TICK
        } else if !animation.loops && self.index + 1 == animation.frames.len() {
            HELD_TICK
        } else {
            Duration::from_secs_f32(1.0 / animation.fps)
        }
    }
}
