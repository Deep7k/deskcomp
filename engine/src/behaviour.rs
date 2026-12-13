//! What the pet is doing and where it is: the state machine and physics.
//! No Win32 here. Distances are pixels, times are seconds.

use crate::rng::Rng;
use crate::world::{Heading, World};

const WALK_SPEED: f32 = 70.0;
const RUN_SPEED: f32 = 220.0;
const JUMP_SPEED: f32 = 200.0;
const GRAVITY: f32 = 1800.0;
const TERMINAL_SPEED: f32 = 1500.0;
/// Height of an ordinary jump.
const JUMP_HEIGHT: f32 = 90.0;
/// The crouch before take-off, matching the first jump frames.
const JUMP_WINDUP: f32 = 0.2;
/// The tallest step up to a neighbouring monitor's floor that the pet will try.
const HOP_LIMIT: f32 = 200.0;
/// How far above that step the hop aims.
const HOP_CLEARANCE: f32 = 60.0;
const LANDING_TIME: f32 = 0.3;
const STRETCH_TIME: f32 = 0.8;

/// Personality, each from 0 to 1. Becomes per-pet config in phase 7.
#[derive(Clone, Copy)]
pub struct Traits {
    pub sleepiness: f32,
    pub playfulness: f32,
}

impl Default for Traits {
    fn default() -> Traits {
        Traits {
            sleepiness: 0.5,
            playfulness: 0.5,
        }
    }
}

/// Timed states hold the seconds they have left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Idle(f32),
    Walk(f32),
    Run(f32),
    Sit(f32),
    Groom(f32),
    Play(f32),
    Sleep(f32),
    Stretch(f32),
    /// Crouching before a jump that will rise `height`.
    Jump {
        windup: f32,
        height: f32,
    },
    /// In the air, either jumping or falling.
    Airborne {
        vx: f32,
        vy: f32,
        jumped: bool,
    },
    Landing(f32),
}

impl State {
    /// The name packs use to choose an animation.
    pub fn name(&self) -> &'static str {
        match self {
            State::Idle(_) => "idle",
            State::Walk(_) => "walk",
            State::Run(_) => "run",
            State::Sit(_) => "sit",
            State::Groom(_) => "groom",
            State::Play(_) => "play",
            State::Sleep(_) => "sleep",
            State::Stretch(_) => "stretch",
            State::Jump { .. } | State::Airborne { jumped: true, .. } => "jump",
            State::Airborne { .. } => "falling",
            State::Landing(_) => "land",
        }
    }

    /// Whether the position changes, which needs the fast tick.
    pub fn moving(&self) -> bool {
        matches!(
            self,
            State::Walk(_) | State::Run(_) | State::Airborne { .. }
        )
    }
}

/// How a sideways step ended.
#[derive(Debug, PartialEq)]
enum Step {
    Free,
    Wall,
    /// Blocked by a neighbouring floor this much higher than the pet.
    Ledge(f32),
}

pub struct Pet {
    /// Screen position of the feet.
    pub x: f32,
    pub y: f32,
    pub heading: Heading,
    pub state: State,
    traits: Traits,
    /// Index into `World::areas`.
    area: usize,
    /// Half the width of the widest frame, kept clear of walls.
    reach: f32,
}

impl Pet {
    /// A pet sitting near the right end of the primary monitor's floor.
    pub fn new(world: &World, reach: f32, traits: Traits) -> Pet {
        let area = world.areas[0];
        Pet {
            x: (area.right - 2.0 * reach).max(area.left),
            y: area.floor,
            heading: Heading::Left,
            state: State::Idle(2.0),
            traits,
            area: 0,
            reach,
        }
    }

    pub fn update(&mut self, dt: f32, world: &World, rng: &mut Rng) {
        match self.state {
            State::Idle(left)
            | State::Sit(left)
            | State::Groom(left)
            | State::Play(left)
            | State::Sleep(left)
            | State::Stretch(left)
            | State::Landing(left) => self.count_down(left - dt, rng),
            State::Walk(left) => self.travel(dt, WALK_SPEED, left - dt, world, rng),
            State::Run(left) => self.travel(dt, RUN_SPEED, left - dt, world, rng),
            State::Jump { windup, height } => {
                self.state = if windup > dt {
                    State::Jump {
                        windup: windup - dt,
                        height,
                    }
                } else {
                    State::Airborne {
                        vx: self.heading.sign() * JUMP_SPEED,
                        vy: -(2.0 * GRAVITY * height).sqrt(),
                        jumped: true,
                    }
                };
            }
            State::Airborne { vx, vy, jumped } => self.fly(dt, vx, vy, jumped, world),
        }
    }

    /// Put the pet somewhere valid after monitors or the taskbar changed.
    pub fn rescue(&mut self, world: &World) {
        self.area = world.locate(self.x, self.y - 1.0);
        let area = world.areas[self.area];
        if self.x < area.left || self.x > area.right {
            // Not `clamp`, which panics if the area is narrower than the pet.
            self.x = self
                .x
                .min(area.right - self.reach)
                .max(area.left + self.reach);
        }
        let airborne = matches!(self.state, State::Airborne { .. });
        if self.y >= area.floor {
            self.y = area.floor;
            if airborne {
                self.state = State::Landing(LANDING_TIME);
            }
        } else if !airborne {
            self.state = State::Airborne {
                vx: 0.0,
                vy: 0.0,
                jumped: false,
            };
        }
    }

    fn count_down(&mut self, left: f32, rng: &mut Rng) {
        self.state = match self.state {
            State::Idle(_) if left > 0.0 => State::Idle(left),
            State::Sit(_) if left > 0.0 => State::Sit(left),
            State::Groom(_) if left > 0.0 => State::Groom(left),
            State::Play(_) if left > 0.0 => State::Play(left),
            State::Sleep(_) if left > 0.0 => State::Sleep(left),
            State::Stretch(_) if left > 0.0 => State::Stretch(left),
            State::Landing(_) if left > 0.0 => State::Landing(left),
            State::Walk(_) if left > 0.0 => State::Walk(left),
            State::Run(_) if left > 0.0 => State::Run(left),
            _ => self.next_state(rng),
        };
    }

    /// Every transition that happens when a state's time is up.
    fn next_state(&mut self, rng: &mut Rng) -> State {
        match self.state {
            // Waking up always means stretching first.
            State::Sleep(_) => State::Stretch(STRETCH_TIME),
            State::Stretch(_) | State::Landing(_) => State::Idle(rng.range(2.0, 5.0)),
            from => self.choose(from, rng),
        }
    }

    /// A weighted random pick, never the same state twice in a row.
    fn choose(&mut self, from: State, rng: &mut Rng) -> State {
        let Traits {
            sleepiness,
            playfulness,
        } = self.traits;
        // A sitting pet is much more likely to doze off.
        let drowsy = if matches!(from, State::Sit(_)) {
            3.0
        } else {
            1.0
        };
        let options = [
            (State::Walk(rng.range(4.0, 12.0)), 4.0),
            (State::Idle(rng.range(3.0, 8.0)), 2.0),
            (State::Sit(rng.range(5.0, 15.0)), 2.0),
            (State::Groom(rng.range(2.0, 5.0)), 1.0),
            (State::Play(rng.range(2.0, 5.0)), 2.0 * playfulness),
            (State::Run(rng.range(1.5, 4.0)), playfulness),
            (
                State::Jump {
                    windup: JUMP_WINDUP,
                    height: JUMP_HEIGHT,
                },
                playfulness,
            ),
            (
                State::Sleep(rng.range(30.0, 120.0)),
                2.0 * sleepiness * drowsy,
            ),
        ];
        let weight = |(state, weight): &(State, f32)| {
            if state.name() == from.name() {
                0.0
            } else {
                *weight
            }
        };
        let mut pick = rng.unit() * options.iter().map(weight).sum::<f32>();
        let mut chosen = options[0].0;
        for option in &options {
            let share = weight(option);
            if share > 0.0 {
                chosen = option.0;
                if pick < share {
                    break;
                }
                pick -= share;
            }
        }
        // Setting off, the pet sometimes turns round.
        if (chosen.moving() || matches!(chosen, State::Jump { .. })) && rng.unit() < 0.3 {
            self.heading = self.heading.reversed();
        }
        chosen
    }

    /// Walk or run along the floor, turning at walls.
    fn travel(&mut self, dt: f32, speed: f32, left: f32, world: &World, rng: &mut Rng) {
        match self.step(self.heading, speed * dt, world) {
            Step::Free => {}
            Step::Wall => self.heading = self.heading.reversed(),
            Step::Ledge(rise) if rise <= HOP_LIMIT && rng.unit() < 0.5 => {
                self.state = State::Jump {
                    windup: JUMP_WINDUP,
                    height: rise + HOP_CLEARANCE,
                };
                return;
            }
            Step::Ledge(_) => self.heading = self.heading.reversed(),
        }
        // Walked off onto a lower floor.
        if world.areas[self.area].floor > self.y + 0.5 {
            self.state = State::Airborne {
                vx: self.heading.sign() * speed,
                vy: 0.0,
                jumped: false,
            };
            return;
        }
        self.count_down(left, rng);
    }

    fn fly(&mut self, dt: f32, vx: f32, vy: f32, jumped: bool, world: &World) {
        let vy = (vy + GRAVITY * dt).min(TERMINAL_SPEED);
        if vx != 0.0 {
            let side = if vx < 0.0 {
                Heading::Left
            } else {
                Heading::Right
            };
            // A wall just holds the pet; a hop clears the ledge once high enough.
            self.step(side, vx.abs() * dt, world);
        }
        self.y += vy * dt;
        let floor = world.areas[self.area].floor;
        self.state = if vy >= 0.0 && self.y >= floor {
            self.y = floor;
            State::Landing(LANDING_TIME)
        } else {
            State::Airborne { vx, vy, jumped }
        };
    }

    /// Move sideways, crossing to a neighbouring monitor where its floor is not
    /// above the pet.
    fn step(&mut self, side: Heading, distance: f32, world: &World) -> Step {
        let area = world.areas[self.area];
        let next = self.x + side.sign() * distance;
        let neighbour = world.neighbour(self.area, side);
        if let Some(other) = neighbour
            && self.y <= world.areas[other].floor + 0.5
        {
            self.x = next;
            if next < area.left || next > area.right {
                self.area = other;
            }
            return Step::Free;
        }

        // Stop short of the wall, but never jerk a pet that is already past it.
        self.x = match side {
            Heading::Left => next.max((area.left + self.reach).min(self.x)),
            Heading::Right => next.min((area.right - self.reach).max(self.x)),
        };
        match neighbour {
            _ if self.x == next => Step::Free,
            Some(other) => Step::Ledge(self.y - world.areas[other].floor),
            None => Step::Wall,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Area;

    const DT: f32 = 1.0 / 30.0;
    const REACH: f32 = 80.0;

    fn area(left: f32, floor: f32) -> Area {
        Area {
            left,
            top: 0.0,
            right: left + 1000.0,
            floor,
        }
    }

    fn world(areas: &[Area]) -> World {
        World {
            areas: areas.to_vec(),
        }
    }

    fn pet_in(world: &World, state: State, x: f32, heading: Heading) -> Pet {
        let mut pet = Pet::new(world, REACH, Traits::default());
        (pet.state, pet.x, pet.heading) = (state, x, heading);
        pet
    }

    /// Run until `done`, failing after `seconds`.
    fn run(pet: &mut Pet, world: &World, seconds: f32, done: impl Fn(&Pet) -> bool) {
        let mut rng = Rng::new(7);
        for _ in 0..(seconds / DT) as usize {
            if done(pet) {
                return;
            }
            pet.update(DT, world, &mut rng);
        }
        panic!("not reached: state {:?} at {}, {}", pet.state, pet.x, pet.y);
    }

    #[test]
    fn sleep_always_ends_in_a_stretch_then_idle() {
        let world = world(&[area(0.0, 800.0)]);
        for seed in 1..50 {
            let mut rng = Rng::new(seed);
            let mut pet = pet_in(&world, State::Sleep(0.01), 500.0, Heading::Left);
            pet.update(DT, &world, &mut rng);
            assert_eq!(pet.state, State::Stretch(STRETCH_TIME));
            pet.update(STRETCH_TIME, &world, &mut rng);
            assert_eq!(pet.state.name(), "idle");
        }
    }

    #[test]
    fn random_behaviour_reaches_every_state_and_stays_on_screen() {
        let world = world(&[area(0.0, 800.0)]);
        let mut rng = Rng::new(1);
        let mut pet = Pet::new(&world, REACH, Traits::default());
        let mut seen = std::collections::HashSet::new();
        for _ in 0..2_000_000 {
            pet.update(DT, &world, &mut rng);
            seen.insert(pet.state.name());
            assert!((REACH..=1000.0 - REACH).contains(&pet.x), "x = {}", pet.x);
            assert!(pet.y <= 800.0 && pet.y > 600.0, "y = {}", pet.y);
        }
        for name in [
            "idle", "walk", "run", "sit", "groom", "play", "sleep", "stretch", "jump", "land",
        ] {
            assert!(seen.contains(name), "never reached {name}");
        }
    }

    #[test]
    fn a_jump_rises_to_its_height_and_lands() {
        let world = world(&[area(0.0, 800.0)]);
        let jump = State::Jump {
            windup: JUMP_WINDUP,
            height: JUMP_HEIGHT,
        };
        let mut pet = pet_in(&world, jump, 500.0, Heading::Right);
        let mut rng = Rng::new(1);
        let mut highest = 800.0_f32;
        while pet.state.name() == "jump" {
            pet.update(DT, &world, &mut rng);
            highest = highest.min(pet.y);
        }
        assert!((800.0 - highest - JUMP_HEIGHT).abs() < 15.0);
        assert_eq!((pet.state.name(), pet.y), ("land", 800.0));
        assert!(pet.x > 500.0);
    }

    #[test]
    fn turns_round_at_a_wall() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Walk(60.0), 90.0, Heading::Left);
        run(&mut pet, &world, 2.0, |pet| pet.heading == Heading::Right);
        assert_eq!(pet.x, REACH);
    }

    #[test]
    fn walks_onto_a_level_neighbouring_monitor() {
        let world = world(&[area(0.0, 800.0), area(1000.0, 800.0)]);
        let mut pet = pet_in(&world, State::Walk(60.0), 900.0, Heading::Right);
        run(&mut pet, &world, 5.0, |pet| pet.x > 1100.0);
        assert_eq!((pet.area, pet.y), (1, 800.0));
    }

    #[test]
    fn falls_onto_a_lower_neighbouring_monitor() {
        let world = world(&[area(0.0, 600.0), area(1000.0, 900.0)]);
        let mut pet = pet_in(&world, State::Walk(60.0), 900.0, Heading::Right);
        run(&mut pet, &world, 5.0, |pet| pet.state.name() == "falling");
        run(&mut pet, &world, 5.0, |pet| pet.state.name() == "land");
        assert_eq!((pet.area, pet.y), (1, 900.0));
    }

    #[test]
    fn hops_up_onto_a_higher_neighbouring_monitor() {
        let world = world(&[area(0.0, 900.0), area(1000.0, 750.0)]);
        let hop = State::Jump {
            windup: JUMP_WINDUP,
            height: 150.0 + HOP_CLEARANCE,
        };
        let mut pet = pet_in(&world, hop, 1000.0 - REACH, Heading::Right);
        run(&mut pet, &world, 3.0, |pet| pet.state.name() == "land");
        assert_eq!((pet.area, pet.y), (1, 750.0));
    }

    #[test]
    fn a_tall_ledge_is_a_wall() {
        let world = world(&[area(0.0, 900.0), area(1000.0, 400.0)]);
        let mut pet = pet_in(&world, State::Walk(60.0), 900.0, Heading::Right);
        run(&mut pet, &world, 2.0, |pet| pet.heading == Heading::Left);
        assert_eq!(pet.area, 0);
    }

    #[test]
    fn unplugging_a_monitor_does_not_strand_the_pet() {
        let both = world(&[area(0.0, 800.0), area(1000.0, 800.0)]);
        let one = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&both, State::Sit(60.0), 1500.0, Heading::Left);
        pet.area = 1;
        pet.rescue(&one);
        assert_eq!((pet.area, pet.x, pet.y), (0, 1000.0 - REACH, 800.0));
        assert_eq!(pet.state, State::Sit(60.0));
    }

    #[test]
    fn falls_when_the_floor_drops_and_snaps_up_when_it_rises() {
        let mut pet = pet_in(
            &world(&[area(0.0, 800.0)]),
            State::Sit(60.0),
            500.0,
            Heading::Left,
        );
        let lower = world(&[area(0.0, 1000.0)]);
        pet.rescue(&lower);
        assert_eq!(pet.state.name(), "falling");
        run(&mut pet, &lower, 3.0, |pet| pet.state.name() == "land");
        assert_eq!(pet.y, 1000.0);

        pet.rescue(&world(&[area(0.0, 700.0)]));
        assert_eq!(pet.y, 700.0);
    }
}
