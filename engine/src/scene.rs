//! All the pets, the monitors they share, and what the mouse is doing to them.

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, POINT};

use crate::behaviour::{Pet, State, Traits};
use crate::bubble::{Bubble, Spot};
use crate::config::{Config, PetConfig};
use crate::pack::Pack;
use crate::pet::PetWindow;
use crate::reminders::{Answer, Set};
use crate::rng::Rng;
use crate::sprite::Sprite;
use crate::world::{Heading, World};
use crate::{monitors, mouse};

/// Tick rate while the mouse button is down on a pet.
const HELD_TICK: Duration = Duration::from_millis(16);
/// How often to look at a cursor that is not near any pet.
const LOOK_INTERVAL: Duration = Duration::from_millis(250);
/// Longest time step, so a stall (such as an open menu) does not teleport a
/// pet. Physics needs a much finer limit than the timers of a resting one.
const MAX_MOVING_STEP: f32 = 0.1;
const MAX_RESTING_STEP: f32 = 1.0;
/// How long a reminder waits for an answer.
const PATIENCE: f32 = 60.0;

/// A pack at one size, as used in the cache.
type PackKey = (String, u32);

/// One pet on screen.
struct Actor {
    id: String,
    key: PackKey,
    monitor: usize,
    pack: Rc<Pack>,
    view: PetWindow,
    pet: Pet,
    sprite: Sprite,
    press: Option<Press>,
    /// Clicked while delivering a reminder.
    clicked: bool,
}

/// The mouse button held down on a pet.
struct Press {
    start: POINT,
    /// From the cursor to the pet's feet.
    offset: (f32, f32),
    dragging: bool,
}

/// A reminder being delivered.
struct Nudge {
    /// The id of the pet delivering it.
    actor: String,
    set: Set,
    bubble: Bubble,
    age: f32,
}

pub struct Scene {
    nudge: Option<Nudge>,
    answered: Option<(Set, Answer)>,
    instance: HINSTANCE,
    world: World,
    rng: Rng,
    /// Pets using the same pack at the same size share its decoded frames.
    packs: HashMap<PackKey, Rc<Pack>>,
    actors: Vec<Actor>,
    visible: bool,
    looked: Instant,
    /// Time between updates of a moving pet.
    moving_tick: Duration,
}

impl Scene {
    pub fn new(instance: HINSTANCE, seed: u64) -> Option<Scene> {
        Some(Scene {
            nudge: None,
            answered: None,
            instance,
            world: monitors::world()?,
            rng: Rng::new(seed),
            packs: HashMap::new(),
            actors: Vec::new(),
            visible: false,
            looked: Instant::now(),
            moving_tick: Duration::from_secs(1) / 30,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.actors.is_empty()
    }

    /// Make the pets match the config. Pets that are still there carry on where
    /// they were. Returns a message for each pet that could not be made.
    pub fn apply(&mut self, config: &Config) -> Vec<String> {
        self.let_go();
        self.moving_tick = Duration::from_secs(1) / config.general.move_fps;
        let mut old: HashMap<String, Actor> = self
            .actors
            .drain(..)
            .map(|actor| (actor.id.clone(), actor))
            .collect();
        let mut problems = Vec::new();
        for (slot, wanted) in config.pets().iter().enumerate() {
            match self.actor(wanted, slot, old.remove(&wanted.id)) {
                Ok(actor) => self.actors.push(actor),
                Err(error) => problems.push(error.to_string()),
            }
        }
        // Dropping the rest closes their windows.
        drop(old);
        // A new window or a missing pet would leave the bubble behind.
        if let Some(nudge) = &self.nudge
            && !self.actors.iter().any(|actor| actor.id == nudge.actor)
        {
            self.nudge = None;
        }
        self.packs.retain(|_, pack| Rc::strong_count(pack) > 1);
        self.draw();
        if self.visible {
            self.actors.iter().for_each(|actor| actor.view.show(true));
        }
        problems
    }

    fn actor(
        &mut self,
        wanted: &PetConfig,
        slot: usize,
        previous: Option<Actor>,
    ) -> Result<Actor, Box<dyn Error>> {
        let key = (wanted.pack.clone(), (wanted.scale * 1000.0).round() as u32);
        let monitor = wanted.monitor_index();
        let behaviour = wanted.behaviour;
        let traits = Traits {
            speed: behaviour.speed,
            chase: behaviour.chase,
            personality: behaviour.personality,
        };

        // Nothing about the picture changed: keep the window.
        let previous = match previous {
            Some(mut actor) if actor.key == key => {
                actor.pet.set_traits(traits);
                if actor.monitor != monitor {
                    actor.monitor = monitor;
                    actor.pet.place(&self.world, monitor, slot);
                }
                return Ok(actor);
            }
            other => other,
        };

        let pack = match self.packs.get(&key) {
            Some(pack) => pack.clone(),
            None => {
                let pack = Rc::new(Pack::load(&find_pack(&wanted.pack)?, wanted.scale)?);
                self.packs.insert(key.clone(), pack.clone());
                pack
            }
        };
        // The furthest any frame reaches from its anchor, in either direction.
        let reach = pack
            .frames
            .iter()
            .map(|f| f.anchor.0.max(f.width - f.anchor.0))
            .max()
            .unwrap_or(0) as f32;
        let pet = match previous {
            // A new pack or size for a pet that is already out.
            Some(actor) if actor.monitor == monitor => {
                let mut pet = actor.pet;
                pet.set_traits(traits);
                pet.set_reach(reach);
                pet.rescue(&self.world);
                pet
            }
            _ => {
                let mut pet = Pet::new(&self.world, reach, traits);
                pet.place(&self.world, monitor, slot);
                pet
            }
        };
        let view = PetWindow::create(self.instance, &pack)?;
        let sprite = Sprite::new(pet.state.name(), &pack, &mut self.rng);
        Ok(Actor {
            id: wanted.id.clone(),
            key,
            monitor,
            pack,
            view,
            pet,
            sprite,
            press: None,
            clicked: false,
        })
    }

    /// Advance every pet by the time since the last tick.
    pub fn update(&mut self, elapsed: f32) {
        let watching = self.actors.iter().any(|actor| actor.pet.watching());
        let look = watching || self.looked.elapsed() >= LOOK_INTERVAL;
        let cursor = if look {
            self.looked = Instant::now();
            mouse::cursor().map(|c| (c.x as f32, c.y as f32))
        } else {
            None
        };

        for actor in &mut self.actors {
            let limit = if actor.pet.state.moving() {
                MAX_MOVING_STEP
            } else {
                MAX_RESTING_STEP
            };
            let dt = elapsed.min(limit);
            if actor.press.is_some() {
                actor.follow_mouse(&self.world, &mut self.rng);
            } else {
                if look {
                    actor.pet.see(cursor);
                }
                actor.pet.update(dt, &self.world, &mut self.rng);
            }
            let state = actor.pet.state;
            actor.sprite.advance(
                dt * actor.pet.pace(),
                state.name(),
                &actor.pack,
                &mut self.rng,
            );
        }
        self.follow_up(elapsed.min(MAX_RESTING_STEP));
    }

    /// Ask a pet to deliver a reminder. False if none can just now.
    pub fn remind(&mut self, set: Set, message: &str, preferred: &str) -> bool {
        let cursor = mouse::cursor().map(|c| c.x as f32);
        let mut order: Vec<usize> = (0..self.actors.len()).collect();
        order.sort_by_key(|&i| self.actors[i].id != preferred);
        for i in order {
            let actor = &mut self.actors[i];
            if actor.press.is_some() || !actor.pet.summon(cursor, &self.world) {
                continue;
            }
            match Bubble::create(self.instance, message) {
                Ok(bubble) => {
                    self.nudge = Some(Nudge {
                        actor: actor.id.clone(),
                        set,
                        bubble,
                        age: 0.0,
                    });
                    return true;
                }
                Err(_) => actor.pet.dismiss(),
            }
        }
        false
    }

    pub fn reminding(&self) -> bool {
        self.nudge.is_some()
    }

    /// What the user did with the last reminder, once.
    pub fn take_answer(&mut self) -> Option<(Set, Answer)> {
        self.answered.take()
    }

    /// Put the reminder away, as the user answered or without an answer.
    pub fn end_reminder(&mut self, answer: Option<Answer>) {
        let Some(nudge) = self.nudge.take() else {
            return;
        };
        for actor in &mut self.actors {
            if actor.id == nudge.actor {
                actor.pet.dismiss();
                actor.clicked = false;
            }
        }
        self.answered = answer.map(|answer| (nudge.set, answer));
    }

    /// The reminder's bubble was clicked at this point of it.
    pub fn click_bubble(&mut self, x: i32, y: i32) {
        match self.nudge.as_ref().map(|nudge| nudge.bubble.spot(x, y)) {
            Some(Spot::Done) => self.end_reminder(Some(Answer::Done)),
            Some(Spot::Snooze) => self.end_reminder(Some(Answer::Snooze)),
            Some(Spot::Elsewhere) | None => {}
        }
    }

    fn follow_up(&mut self, elapsed: f32) {
        let Some(nudge) = &mut self.nudge else {
            return;
        };
        let Some(actor) = self.actors.iter_mut().find(|a| a.id == nudge.actor) else {
            return;
        };
        if std::mem::take(&mut actor.clicked) {
            self.end_reminder(Some(Answer::Done));
            return;
        }
        nudge.age += elapsed;
        if nudge.age >= PATIENCE {
            self.end_reminder(Some(Answer::Ignored));
        } else if !matches!(actor.pet.state, State::Calling { .. } | State::Nagging) {
            // Carried off and put down again: carry on asking.
            actor.pet.summon(None, &self.world);
        }
    }

    /// Keep the bubble above the pet that is asking.
    fn draw_bubble(&mut self) {
        let Some(nudge) = &mut self.nudge else {
            return;
        };
        let Some(actor) = self.actors.iter().find(|a| a.id == nudge.actor) else {
            return;
        };
        // Not while the pet is still on its way.
        if matches!(actor.pet.state, State::Calling { .. }) {
            return;
        }
        let pack = &actor.pack;
        // A steady height, however the animation moves.
        let tall = pack.animations[pack.animations_for("play")[0]]
            .frames
            .iter()
            .map(|&f| pack.frames[f].anchor.1)
            .max()
            .unwrap_or(0);
        let area = self.world.areas[self.world.locate(actor.pet.x, actor.pet.y - 1.0)];
        let half = nudge.bubble.width() / 2;
        let tip = POINT {
            x: (actor.pet.x.round() as i32)
                .min(area.right as i32 - half)
                .max(area.left as i32 + half),
            y: (actor.pet.y.round() as i32 - tall).max(area.top as i32 + nudge.bubble.height()),
        };
        let _ = nudge.bubble.draw(tip);
        if self.visible {
            nudge.bubble.show(true);
        }
    }

    pub fn draw(&mut self) {
        for actor in &mut self.actors {
            let pack = &actor.pack;
            let index = actor.sprite.frame(pack);
            let mirrored = (actor.pet.heading == Heading::Right) == pack.faces_left;
            let feet = POINT {
                x: actor.pet.x.round() as i32,
                y: actor.pet.y.round() as i32,
            };
            // A failure here is usually passing (display change), so go on.
            let _ = actor.view.draw(index, &pack.frames[index], mirrored, feet);
        }
        self.draw_bubble();
    }

    /// The button just went down on the pet whose window is `handle`.
    pub fn press(&mut self, handle: isize) {
        let Some(start) = mouse::cursor() else { return };
        if let Some(actor) = self.actors.iter_mut().find(|a| a.view.handle() == handle) {
            actor.press = Some(Press {
                start,
                offset: (actor.pet.x - start.x as f32, actor.pet.y - start.y as f32),
                dragging: false,
            });
        }
    }

    /// How long until something next needs doing.
    pub fn tick_length(&self) -> Duration {
        self.actors
            .iter()
            .map(|actor| {
                if actor.press.is_some() {
                    HELD_TICK
                } else {
                    let moving = actor.pet.state.moving().then_some(self.moving_tick);
                    actor.sprite.tick(&actor.pack, moving)
                }
            })
            .min()
            .unwrap_or(LOOK_INTERVAL)
    }

    pub fn put_to_sleep(&mut self) {
        self.end_reminder(Some(Answer::Snooze));
        for actor in &mut self.actors {
            actor.pet.doze(&mut self.rng);
        }
    }

    /// Re-read the monitors and put the pets back inside them.
    pub fn refresh_world(&mut self) {
        if let Some(world) = monitors::world() {
            self.world = world;
            for actor in &mut self.actors {
                actor.pet.rescue(&self.world);
            }
            self.update(0.0);
        }
    }

    /// Take the pets off the screen.
    pub fn hide(&mut self) {
        self.let_go();
        self.visible = false;
        self.actors.iter().for_each(|actor| actor.view.show(false));
        if let Some(nudge) = &self.nudge {
            nudge.bubble.show(false);
        }
    }

    /// Bring them back. Monitors may have changed while they were away.
    pub fn show(&mut self) {
        self.refresh_world();
        self.draw();
        self.visible = true;
        for actor in &self.actors {
            actor.view.show(true);
            actor.view.raise();
        }
    }

    pub fn raise(&self) {
        self.actors.iter().for_each(|actor| actor.view.raise());
        if let Some(nudge) = &self.nudge {
            nudge.bubble.raise();
        }
    }

    /// Drop any held pet.
    fn let_go(&mut self) {
        for actor in &mut self.actors {
            if let Some(press) = actor.press.take() {
                if press.dragging {
                    actor.release(&self.world);
                }
                mouse::let_go();
            }
        }
    }
}

impl Actor {
    /// Let a held pet fall.
    fn release(&mut self, world: &World) {
        // From here on its position is its feet again.
        if let Some(drop) = self.pack.hang_drop() {
            self.pet.drag_to(self.pet.x, self.pet.y + drop);
        }
        self.pet.release(world);
    }

    /// Turn the held button into a drag, or on release into a click.
    fn follow_mouse(&mut self, world: &World, rng: &mut Rng) {
        let Some(press) = &mut self.press else {
            return;
        };
        let held = mouse::button_held();
        if let Some(cursor) = mouse::cursor() {
            if !press.dragging && mouse::is_drag(press.start, cursor) {
                press.dragging = true;
                self.pet.grab();
            }
            if press.dragging {
                // A hanging pet is held under the cursor; any other stays
                // where it was relative to it.
                let offset = match self.pack.hang_drop() {
                    Some(_) => (0.0, 0.0),
                    None => press.offset,
                };
                self.pet
                    .drag_to(cursor.x as f32 + offset.0, cursor.y as f32 + offset.1);
            }
        }
        if !held {
            if press.dragging {
                self.release(world);
            } else if matches!(self.pet.state, State::Calling { .. } | State::Nagging) {
                self.clicked = true;
            } else {
                self.pet.click(rng);
            }
            self.press = None;
            mouse::let_go();
        }
    }
}

/// Look for `assets/packs/<name>` beside the executable or any folder above it.
fn find_pack(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let exe = std::env::current_exe()?;
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join("assets").join("packs").join(name))
        .find(|dir| dir.join("manifest.json").is_file())
        .ok_or_else(|| format!("sprite pack '{name}' was not found near {}", exe.display()).into())
}
