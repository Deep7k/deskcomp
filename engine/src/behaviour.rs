//! What the pet is doing and where it is: the state machine and physics.
//! No Win32 here. Distances are pixels, times are seconds.

use crate::personality::Personality;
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
const REACTION_TIME: f32 = 1.2;
const ANNOYED_TIME: f32 = 2.0;
/// The little jump a click can cause.
const HOP_HEIGHT: f32 = 45.0;
/// The cursor is "near" within this far to either side, and this far above.
const NEAR_X: f32 = 150.0;
const NEAR_ABOVE: f32 = 200.0;
const CHASE_TIME: f32 = 6.0;
/// A chase ends this far beyond the pet's width, so it never sits under the
/// cursor and swallows the next click.
const STOP_GAP: f32 = 10.0;
/// A cursor higher than this above the floor is jumped at.
const POUNCE_ABOVE: f32 = 150.0;
const POUNCE_LIMIT: f32 = 180.0;

/// What the pet's config says about how it behaves.
#[derive(Clone, Copy)]
pub struct Traits {
    /// Multiplies walking and running speed.
    pub speed: f32,
    pub personality: Personality,
    /// Whether the pet may go after the cursor.
    pub chase: bool,
}

impl Default for Traits {
    fn default() -> Traits {
        Traits {
            speed: 1.0,
            personality: Personality::Balanced,
            chase: true,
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
        /// Sideways speed once in the air.
        speed: f32,
    },
    /// In the air, either jumping or falling.
    Airborne {
        vx: f32,
        vy: f32,
        jumped: bool,
    },
    Landing(f32),
    /// Running at the cursor.
    Chase(f32),
    /// Answering a click.
    Reacting(f32),
    /// Held by the mouse.
    Grabbed,
    /// Complaining after being dropped from high up.
    Annoyed(f32),
    /// Running over to deliver a reminder.
    Calling {
        to: f32,
        left: f32,
    },
    /// Pawing for attention until the reminder is answered.
    Nagging,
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
            State::Chase(_) => "chase",
            State::Reacting(_) => "reacting",
            State::Grabbed => "grabbed",
            State::Annoyed(_) => "annoyed",
            State::Calling { .. } => "run",
            State::Nagging => "play",
        }
    }

    /// Whether the position changes, which needs the fast tick.
    pub fn moving(&self) -> bool {
        matches!(
            self,
            State::Walk(_)
                | State::Run(_)
                | State::Chase(_)
                | State::Calling { .. }
                | State::Airborne { .. }
        )
    }

    /// The seconds left, for states that end by themselves.
    fn timer(&mut self) -> Option<&mut f32> {
        match self {
            State::Idle(left)
            | State::Walk(left)
            | State::Run(left)
            | State::Sit(left)
            | State::Groom(left)
            | State::Play(left)
            | State::Sleep(left)
            | State::Stretch(left)
            | State::Landing(left)
            | State::Chase(left)
            | State::Reacting(left)
            | State::Annoyed(left) => Some(left),
            State::Jump { .. }
            | State::Airborne { .. }
            | State::Grabbed
            | State::Calling { .. }
            | State::Nagging => None,
        }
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
    /// Where the cursor was when last looked at.
    cursor: Option<(f32, f32)>,
    near_for: f32,
    chase_cooldown: f32,
    /// Picked up while asleep, so it must stretch once it is down.
    woken: bool,
    /// Where the user let go, until the pet has landed.
    dropped_from: Option<f32>,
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
            cursor: None,
            near_for: 0.0,
            chase_cooldown: 0.0,
            woken: false,
            dropped_from: None,
        }
    }

    pub fn set_traits(&mut self, traits: Traits) {
        self.traits = traits;
    }

    /// Call when the pet's frames change size.
    pub fn set_reach(&mut self, reach: f32) {
        self.reach = reach;
    }

    /// Stand the pet on a monitor's floor, `slot` places in from the right.
    pub fn place(&mut self, world: &World, monitor: usize, slot: usize) {
        self.area = monitor.min(world.areas.len() - 1);
        let area = world.areas[self.area];
        self.x = (area.right - (2 + 2 * slot) as f32 * self.reach)
            .min(area.right - self.reach)
            .max(area.left + self.reach);
        self.y = area.floor;
        self.state = State::Idle(2.0 + slot as f32);
    }

    /// Lie down now, unless it is in the air or in the user's hand.
    pub fn doze(&mut self, rng: &mut Rng) {
        if !matches!(
            self.state,
            State::Jump { .. } | State::Airborne { .. } | State::Grabbed
        ) {
            self.state = State::Sleep(rng.range(60.0, 120.0));
        }
    }

    /// The speed setting, adjusted for the personality's own pace.
    fn speed(&self) -> f32 {
        self.traits.speed * self.traits.personality.temperament().pace
    }

    /// How fast the legs should move compared with normal.
    pub fn pace(&self) -> f32 {
        match self.state {
            State::Walk(_) | State::Run(_) | State::Chase(_) | State::Calling { .. } => {
                self.speed()
            }
            _ => 1.0,
        }
    }

    pub fn update(&mut self, dt: f32, world: &World, rng: &mut Rng) {
        self.watch_cursor(dt);
        match self.state {
            State::Walk(_) => self.travel(dt, WALK_SPEED, world, rng),
            State::Run(_) => self.travel(dt, RUN_SPEED, world, rng),
            State::Chase(_) => self.chase(dt, world, rng),
            State::Calling { to, left } => self.answer_call(dt, to, left, world),
            State::Nagging => {}
            State::Jump {
                windup,
                height,
                speed,
            } => {
                self.state = if windup > dt {
                    State::Jump {
                        windup: windup - dt,
                        height,
                        speed,
                    }
                } else {
                    State::Airborne {
                        vx: self.heading.sign() * speed,
                        vy: -(2.0 * GRAVITY * height).sqrt(),
                        jumped: true,
                    }
                };
            }
            State::Airborne { vx, vy, jumped } => self.fly(dt, vx, vy, jumped, world),
            _ => self.count_down(dt, rng),
        }
    }

    /// Come over to deliver a reminder, near `x` if given. False if the pet is
    /// in no position to: try again later.
    pub fn summon(&mut self, x: Option<f32>, world: &World) -> bool {
        if matches!(
            self.state,
            State::Jump { .. }
                | State::Airborne { .. }
                | State::Landing(_)
                | State::Grabbed
                | State::Annoyed(_)
        ) {
            return false;
        }
        let area = world.areas[self.area];
        // Beside the pointer, not under it.
        let beside = self.reach + STOP_GAP;
        let target = x.map_or(self.x, |x| if self.x < x { x - beside } else { x + beside });
        let to = target
            .min(area.right - self.reach)
            .max(area.left + self.reach);
        self.state = State::Calling { to, left: 10.0 };
        true
    }

    /// The reminder is over.
    pub fn dismiss(&mut self) {
        if matches!(self.state, State::Calling { .. } | State::Nagging) {
            self.state = State::Reacting(REACTION_TIME);
        }
    }

    fn answer_call(&mut self, dt: f32, to: f32, left: f32, world: &World) {
        let distance = to - self.x;
        let stride = RUN_SPEED * self.speed() * dt;
        self.heading = if distance < 0.0 {
            Heading::Left
        } else {
            Heading::Right
        };
        if distance.abs() <= stride || left <= dt {
            if distance.abs() <= stride {
                self.x = to;
            }
            self.state = State::Nagging;
            return;
        }
        self.state = match self.step(self.heading, stride, world) {
            Step::Free => State::Calling {
                to,
                left: left - dt,
            },
            Step::Wall | Step::Ledge(_) => State::Nagging,
        };
    }

    /// Tell the pet where the cursor is.
    pub fn see(&mut self, cursor: Option<(f32, f32)>) {
        self.cursor = cursor;
    }

    /// Whether the cursor matters right now, so it is worth looking at often.
    pub fn watching(&self) -> bool {
        matches!(self.state, State::Chase(_)) || self.cursor_near()
    }

    /// Pick the pet up.
    pub fn grab(&mut self) {
        self.woken |= matches!(self.state, State::Sleep(_));
        self.state = State::Grabbed;
        self.dropped_from = None;
    }

    /// Move a held pet so its feet are at the point.
    pub fn drag_to(&mut self, x: f32, y: f32) {
        (self.x, self.y) = (x, y);
    }

    /// Let go: the pet falls from wherever it is.
    pub fn release(&mut self, world: &World) {
        self.state = State::Airborne {
            vx: 0.0,
            vy: 0.0,
            jumped: false,
        };
        self.dropped_from = Some(self.y);
        self.rescue(world);
    }

    pub fn click(&mut self, rng: &mut Rng) {
        let temperament = self.traits.personality.temperament();
        match self.state {
            // Sleep always exits through a stretch.
            State::Sleep(_) => self.state = State::Stretch(STRETCH_TIME),
            State::Jump { .. }
            | State::Airborne { .. }
            | State::Landing(_)
            | State::Grabbed
            | State::Annoyed(_)
            // A click on a reminder is its answer, handled by the scene.
            | State::Calling { .. }
            | State::Nagging => {}
            _ if temperament.touchy => self.state = State::Annoyed(ANNOYED_TIME),
            _ if rng.unit() < temperament.ignore_click => {}
            _ if rng.unit() < temperament.hop => {
                self.state = State::Jump {
                    windup: JUMP_WINDUP,
                    height: HOP_HEIGHT,
                    speed: 0.0,
                };
            }
            _ => self.state = State::Reacting(REACTION_TIME),
        }
    }

    fn cursor_near(&self) -> bool {
        self.cursor.is_some_and(|(x, y)| {
            (x - self.x).abs() < NEAR_X && y > self.y - NEAR_ABOVE && y < self.y + 40.0
        })
    }

    /// Start a chase once the cursor has lingered by a pet that is not busy.
    fn watch_cursor(&mut self, dt: f32) {
        self.chase_cooldown = (self.chase_cooldown - dt).max(0.0);
        let calm = matches!(
            self.state,
            State::Idle(_) | State::Walk(_) | State::Sit(_) | State::Groom(_)
        );
        let wanted = self.traits.personality.temperament().chase_after;
        let Some((linger, cooldown)) = wanted.filter(|_| self.traits.chase) else {
            self.near_for = 0.0;
            return;
        };
        if !(calm && self.chase_cooldown == 0.0 && self.cursor_near()) {
            self.near_for = 0.0;
            return;
        }
        self.near_for += dt;
        if self.near_for >= linger {
            self.near_for = 0.0;
            self.chase_cooldown = cooldown;
            self.state = State::Chase(CHASE_TIME);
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
        // A held pet is wherever the mouse has it.
        if self.state == State::Grabbed {
            return;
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

    fn count_down(&mut self, dt: f32, rng: &mut Rng) {
        if let Some(left) = self.state.timer() {
            *left -= dt;
            if *left <= 0.0 {
                self.state = self.next_state(rng);
            }
        }
    }

    /// Every transition that happens when a state's time is up.
    fn next_state(&mut self, rng: &mut Rng) -> State {
        match self.state {
            // Waking up always means stretching first.
            State::Sleep(_) => State::Stretch(STRETCH_TIME),
            State::Landing(_)
                if self.dropped_from.take().is_some_and(|from| {
                    self.y - from > self.traits.personality.temperament().high_drop
                }) =>
            {
                State::Annoyed(ANNOYED_TIME)
            }
            State::Landing(_) | State::Annoyed(_) if self.woken => {
                self.woken = false;
                State::Stretch(STRETCH_TIME)
            }
            State::Stretch(_)
            | State::Landing(_)
            | State::Reacting(_)
            | State::Chase(_)
            | State::Annoyed(_) => State::Idle(rng.range(2.0, 5.0)),
            from => self.choose(from, rng),
        }
    }

    /// A weighted random pick, never the same state twice in a row.
    fn choose(&mut self, from: State, rng: &mut Rng) -> State {
        let temperament = self.traits.personality.temperament();
        let weights = &temperament.weights;
        let cooldown = temperament.chase_after.map(|(_, cooldown)| cooldown);
        let chase_now = self.traits.chase
            && cooldown.is_some()
            && self.cursor.is_some()
            && self.chase_cooldown == 0.0;
        // A sitting pet is much more likely to doze off.
        let drowsy = if matches!(from, State::Sit(_)) {
            3.0
        } else {
            1.0
        };
        let (walk, sleep) = (temperament.walk_time, temperament.sleep_time);
        let options = [
            (State::Walk(rng.range(walk.0, walk.1)), weights.walk),
            (State::Idle(rng.range(3.0, 8.0)), weights.idle),
            (State::Sit(rng.range(5.0, 15.0)), weights.sit),
            (State::Groom(rng.range(2.0, 5.0)), weights.groom),
            (State::Play(rng.range(2.0, 5.0)), weights.play),
            (State::Run(rng.range(1.5, 4.0)), weights.run),
            (
                State::Jump {
                    windup: JUMP_WINDUP,
                    height: JUMP_HEIGHT,
                    speed: JUMP_SPEED,
                },
                weights.jump,
            ),
            (
                State::Chase(CHASE_TIME),
                if chase_now { weights.chase } else { 0.0 },
            ),
            (
                State::Sleep(rng.range(sleep.0, sleep.1)),
                weights.sleep * drowsy,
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
        if matches!(chosen, State::Chase(_)) {
            self.chase_cooldown = cooldown.unwrap_or_default();
        }
        chosen
    }

    /// Walk or run along the floor, turning at walls.
    fn travel(&mut self, dt: f32, speed: f32, world: &World, rng: &mut Rng) {
        match self.step(self.heading, speed * self.speed() * dt, world) {
            Step::Free => {}
            Step::Wall => self.heading = self.heading.reversed(),
            Step::Ledge(rise) if rise <= HOP_LIMIT && rng.unit() < 0.5 => {
                self.hop_up(rise);
                return;
            }
            Step::Ledge(_) => self.heading = self.heading.reversed(),
        }
        if !self.drop_off(speed * self.speed(), world) {
            self.count_down(dt, rng);
        }
    }

    /// Run towards the cursor, then paw or jump at it.
    fn chase(&mut self, dt: f32, world: &World, rng: &mut Rng) {
        let Some((x, y)) = self.cursor else {
            self.state = State::Idle(rng.range(2.0, 5.0));
            return;
        };
        let distance = x - self.x;
        self.heading = if distance < 0.0 {
            Heading::Left
        } else {
            Heading::Right
        };
        if distance.abs() <= self.reach + STOP_GAP {
            self.state = if y < self.y - POUNCE_ABOVE {
                State::Jump {
                    windup: JUMP_WINDUP,
                    height: (self.y - y).min(POUNCE_LIMIT),
                    speed: 0.0,
                }
            } else {
                State::Play(rng.range(2.0, 4.0))
            };
            return;
        }
        match self.step(self.heading, RUN_SPEED * self.speed() * dt, world) {
            Step::Free => {}
            Step::Ledge(rise) if rise <= HOP_LIMIT => {
                self.hop_up(rise);
                return;
            }
            // Cannot get there.
            Step::Wall | Step::Ledge(_) => {
                self.state = State::Idle(rng.range(2.0, 5.0));
                return;
            }
        }
        if !self.drop_off(RUN_SPEED * self.speed(), world) {
            self.count_down(dt, rng);
        }
    }

    fn hop_up(&mut self, rise: f32) {
        self.state = State::Jump {
            windup: JUMP_WINDUP,
            height: rise + HOP_CLEARANCE,
            speed: JUMP_SPEED,
        };
    }

    /// Start falling if the pet has walked off onto a lower floor.
    fn drop_off(&mut self, speed: f32, world: &World) -> bool {
        let lower = world.areas[self.area].floor > self.y + 0.5;
        if lower {
            self.state = State::Airborne {
                vx: self.heading.sign() * speed,
                vy: 0.0,
                jumped: false,
            };
        }
        lower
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
            speed: JUMP_SPEED,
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
            speed: JUMP_SPEED,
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

    #[test]
    fn a_click_gets_a_reaction_and_then_idle() {
        let world = world(&[area(0.0, 800.0)]);
        let mut seen = std::collections::HashSet::new();
        for seed in 1..40 {
            let mut rng = Rng::new(seed);
            let mut pet = pet_in(&world, State::Sit(60.0), 500.0, Heading::Left);
            pet.click(&mut rng);
            seen.insert(pet.state.name());
            run(&mut pet, &world, 3.0, |pet| pet.state.name() == "idle");
            assert_eq!((pet.x, pet.y), (500.0, 800.0));
        }
        assert_eq!(seen, ["reacting", "jump"].into());
    }

    #[test]
    fn a_clicked_sleeper_stretches() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Sleep(60.0), 500.0, Heading::Left);
        pet.click(&mut Rng::new(1));
        assert_eq!(pet.state, State::Stretch(STRETCH_TIME));
    }

    #[test]
    fn a_dragged_pet_stays_put_until_released_then_falls_and_lands() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Walk(60.0), 500.0, Heading::Left);
        pet.grab();
        pet.drag_to(300.0, 200.0);
        pet.update(1.0, &world, &mut Rng::new(1));
        pet.rescue(&world); // a display change must not pull it from the hand
        assert_eq!((pet.state, pet.x, pet.y), (State::Grabbed, 300.0, 200.0));

        pet.release(&world);
        assert_eq!(pet.state.name(), "falling");
        run(&mut pet, &world, 3.0, |pet| pet.state.name() == "land");
        assert_eq!((pet.x, pet.y), (300.0, 800.0));
    }

    #[test]
    fn released_below_the_floor_or_on_another_monitor_it_lands_there() {
        let world = world(&[area(0.0, 800.0), area(1000.0, 600.0)]);
        let mut pet = pet_in(&world, State::Idle(5.0), 500.0, Heading::Left);
        pet.grab();
        pet.drag_to(500.0, 830.0); // over the taskbar
        pet.release(&world);
        assert_eq!((pet.state.name(), pet.y), ("land", 800.0));

        pet.grab();
        pet.drag_to(1500.0, 100.0);
        pet.release(&world);
        run(&mut pet, &world, 3.0, |pet| pet.state.name() == "land");
        assert_eq!((pet.area, pet.y), (1, 600.0));
    }

    #[test]
    fn only_a_drop_from_high_up_annoys_the_pet() {
        let world = world(&[area(0.0, 800.0)]);
        let limit = Personality::Balanced.temperament().high_drop;
        for (height, annoyed) in [(limit + 50.0, true), (limit - 50.0, false)] {
            let mut pet = pet_in(&world, State::Idle(5.0), 500.0, Heading::Left);
            pet.grab();
            pet.drag_to(500.0, 800.0 - height);
            pet.release(&world);
            run(&mut pet, &world, 3.0, |pet| pet.state.name() == "land");
            run(&mut pet, &world, 1.0, |pet| pet.state.name() != "land");
            assert_eq!(pet.state.name() == "annoyed", annoyed, "from {height}");
            run(&mut pet, &world, 3.0, |pet| pet.state.name() == "idle");
        }
    }

    fn with_personality(world: &World, personality: Personality, state: State) -> Pet {
        let mut pet = pet_in(world, state, 500.0, Heading::Right);
        pet.set_traits(Traits {
            personality,
            ..Traits::default()
        });
        pet
    }

    #[test]
    fn only_some_personalities_chase_a_lingering_cursor() {
        let world = world(&[area(0.0, 800.0)]);
        for personality in Personality::ALL {
            let mut pet = with_personality(&world, personality, State::Sit(60.0));
            pet.see(Some((370.0, 780.0)));
            for _ in 0..(6.0 / DT) as usize {
                pet.update(DT, &world, &mut Rng::new(7));
                if pet.state.name() != "sit" {
                    break;
                }
            }
            let never = matches!(personality, Personality::Lazy | Personality::Grumpy);
            assert_eq!(pet.state.name() != "chase", never, "{}", personality.name());
        }
    }

    #[test]
    fn a_grumpy_pet_takes_clicks_and_short_drops_badly() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = with_personality(&world, Personality::Grumpy, State::Idle(5.0));
        pet.click(&mut Rng::new(1));
        assert_eq!(pet.state.name(), "annoyed");

        let mut pet = with_personality(&world, Personality::Grumpy, State::Idle(5.0));
        pet.grab();
        pet.drag_to(500.0, 700.0);
        pet.release(&world);
        run(&mut pet, &world, 3.0, |pet| pet.state.name() == "annoyed");
    }

    #[test]
    fn a_lazy_pet_never_runs_or_jumps() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = with_personality(&world, Personality::Lazy, State::Idle(1.0));
        let mut rng = Rng::new(3);
        for _ in 0..200_000 {
            pet.update(0.1, &world, &mut rng);
            assert!(!matches!(pet.state.name(), "run" | "jump" | "chase"));
        }
    }

    #[test]
    fn a_summoned_pet_comes_beside_the_cursor_and_waits_to_be_dismissed() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Sleep(60.0), 800.0, Heading::Right);
        assert!(pet.summon(Some(300.0), &world));
        run(&mut pet, &world, 6.0, |pet| pet.state == State::Nagging);
        assert_eq!(
            (pet.x, pet.heading),
            (300.0 + REACH + STOP_GAP, Heading::Left)
        );

        // It waits, whatever time passes or however it is clicked.
        for _ in 0..2000 {
            pet.update(0.1, &world, &mut Rng::new(1));
        }
        pet.click(&mut Rng::new(1));
        assert_eq!(pet.state, State::Nagging);
        pet.dismiss();
        assert_eq!(pet.state.name(), "reacting");
    }

    #[test]
    fn a_held_pet_cannot_be_summoned() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Idle(5.0), 500.0, Heading::Left);
        pet.grab();
        assert!(!pet.summon(None, &world));
        assert_eq!(pet.state, State::Grabbed);
    }

    #[test]
    fn a_pet_picked_up_asleep_stretches_after_landing() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Sleep(60.0), 500.0, Heading::Left);
        pet.grab();
        pet.drag_to(500.0, 500.0);
        pet.release(&world);
        run(&mut pet, &world, 3.0, |pet| pet.state.name() == "stretch");
    }

    #[test]
    fn a_lingering_cursor_is_chased_and_not_sat_under() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Sit(60.0), 500.0, Heading::Right);
        pet.see(Some((370.0, 780.0)));
        run(&mut pet, &world, 2.5, |pet| pet.state.name() == "chase");
        run(&mut pet, &world, 2.0, |pet| pet.state.name() == "play");
        assert_eq!(pet.heading, Heading::Left);
        assert!(
            (pet.x - 370.0).abs() >= REACH,
            "covers the cursor at {}",
            pet.x
        );
    }

    #[test]
    fn runs_after_a_cursor_that_moves_away_and_pounces_if_it_is_high() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Chase(CHASE_TIME), 200.0, Heading::Left);
        pet.see(Some((700.0, 500.0)));
        run(&mut pet, &world, 4.0, |pet| pet.state.name() == "jump");
        assert!(pet.x > 550.0 && pet.x < 700.0 - REACH, "x = {}", pet.x);
    }

    #[test]
    fn never_chases_when_chasing_is_off() {
        let world = world(&[area(0.0, 800.0)]);
        let mut rng = Rng::new(3);
        let traits = Traits {
            chase: false,
            ..Traits::default()
        };
        let mut pet = Pet::new(&world, REACH, traits);
        for _ in 0..200_000 {
            pet.see(Some((pet.x, pet.y - 10.0)));
            pet.update(DT, &world, &mut rng);
            assert_ne!(pet.state.name(), "chase");
        }
    }

    #[test]
    fn placed_on_the_asked_monitor_without_stacking() {
        let world = world(&[area(0.0, 800.0), area(1000.0, 600.0)]);
        let mut first = Pet::new(&world, REACH, Traits::default());
        first.place(&world, 1, 0);
        assert_eq!((first.area, first.y), (1, 600.0));
        let mut second = Pet::new(&world, REACH, Traits::default());
        second.place(&world, 1, 1);
        assert!(first.x - second.x >= 2.0 * REACH);
        second.place(&world, 9, 0); // no such monitor
        assert_eq!(second.area, 1);
    }

    #[test]
    fn sleeps_on_command_unless_held() {
        let world = world(&[area(0.0, 800.0)]);
        let mut pet = pet_in(&world, State::Walk(5.0), 500.0, Heading::Left);
        pet.doze(&mut Rng::new(1));
        assert_eq!(pet.state.name(), "sleep");
        pet.grab();
        pet.doze(&mut Rng::new(1));
        assert_eq!(pet.state, State::Grabbed);
    }
}
