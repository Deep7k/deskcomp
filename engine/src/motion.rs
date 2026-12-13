//! Where the pet is and which way it is going. No Win32 here.
//!
//! The walk-then-rest cycle is a placeholder for the phase 4 state machine.

/// Pixels per second at scale 1.0, chosen to match the walk animation's stride.
const WALK_SPEED: f32 = 70.0;
/// How long the pet rests after reaching an edge, in seconds.
const EDGE_REST: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    Left,
    Right,
}

pub struct Walker {
    /// Screen position of the feet.
    pub x: f32,
    pub heading: Heading,
    /// Seconds of rest left. Zero while walking.
    rest: f32,
}

impl Walker {
    pub fn new(x: f32, heading: Heading, rest: f32) -> Walker {
        Walker { x, heading, rest }
    }

    pub fn resting(&self) -> bool {
        self.rest > 0.0
    }

    /// Advance by `dt` seconds between the walls at `min_x` and `max_x`.
    pub fn update(&mut self, dt: f32, min_x: f32, max_x: f32) {
        if self.resting() {
            self.rest = (self.rest - dt).max(0.0);
            return;
        }
        let step = WALK_SPEED * dt;
        let (next, wall, turn) = match self.heading {
            Heading::Left => (self.x - step, min_x, Heading::Right),
            Heading::Right => (self.x + step, max_x, Heading::Left),
        };
        let hit = match self.heading {
            Heading::Left => next <= wall,
            Heading::Right => next >= wall,
        };
        if hit {
            self.x = wall;
            self.heading = turn;
            self.rest = EDGE_REST;
        } else {
            self.x = next;
        }
    }

    /// Pull the pet back inside after the walls have moved.
    pub fn keep_within(&mut self, min_x: f32, max_x: f32) {
        // Not `clamp`, which panics if a tiny area puts `min_x` above `max_x`.
        self.x = self.x.min(max_x).max(min_x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_in_the_direction_it_faces() {
        let mut walker = Walker::new(500.0, Heading::Left, 0.0);
        walker.update(1.0, 0.0, 1000.0);
        assert_eq!(walker.x, 500.0 - WALK_SPEED);
    }

    #[test]
    fn stops_at_a_wall_turns_round_and_rests() {
        for (start, heading, wall, turned) in [
            (10.0, Heading::Left, 0.0, Heading::Right),
            (990.0, Heading::Right, 1000.0, Heading::Left),
        ] {
            let mut walker = Walker::new(start, heading, 0.0);
            walker.update(1.0, 0.0, 1000.0);
            assert_eq!((walker.x, walker.heading), (wall, turned));
            assert!(walker.resting());

            walker.update(EDGE_REST, 0.0, 1000.0);
            assert_eq!(walker.x, wall);
            assert!(!walker.resting());
        }
    }

    #[test]
    fn comes_back_inside_when_the_area_shrinks() {
        let mut walker = Walker::new(1500.0, Heading::Right, 0.0);
        walker.keep_within(100.0, 900.0);
        assert_eq!(walker.x, 900.0);
        walker.keep_within(300.0, 200.0); // narrower than the pet
        assert_eq!(walker.x, 300.0);
    }
}
