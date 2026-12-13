//! When the water, break and walk reminders are due. No Win32 here.
//!
//! Only time spent at the PC counts. Times are seconds.

use serde::Deserialize;

/// Without a key press or mouse move for this long, nobody is there.
const IDLE: f32 = 120.0;
/// A longer gap than this between checks means the engine was not watching:
/// the session was locked, the PC slept or the pets were paused.
const GAP: f32 = 90.0;
/// How long "snooze" puts a reminder off.
const SNOOZE: f32 = 600.0;
/// The least time between one reminder and the next, unless the user has asked
/// for one more often than that.
const QUIET: f32 = 300.0;

/// Which reminder, in the order `Settings` lists them.
pub const COUNT: usize = 3;
/// Interval in minutes, message, and how long away counts as having done it.
const DEFAULTS: [(u32, &str, Option<f32>); COUNT] = [
    (45, "Time to drink water", None),
    (30, "Rest your eyes for a moment", Some(120.0)),
    (60, "Stand up and walk a little", Some(300.0)),
];

/// Some reminders, as bits: bit `n` is reminder `n`.
pub type Set = u8;

#[derive(Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    water: Rule,
    rest: Rule,
    walk: Rule,
    working_hours: Hours,
    /// The id of the pet that delivers them. Empty means any.
    pub pet: String,
}

#[derive(Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default)]
struct Rule {
    enabled: bool,
    minutes: Option<u32>,
    text: Option<String>,
}

#[derive(Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default)]
struct Hours {
    enabled: bool,
    /// "09:00". `to` earlier than `from` runs over midnight.
    from: String,
    to: String,
}

impl Settings {
    fn rules(&self) -> [&Rule; COUNT] {
        [&self.water, &self.rest, &self.walk]
    }

    fn enabled(&self, kind: usize) -> bool {
        self.rules()[kind].enabled
    }

    pub fn any_enabled(&self) -> bool {
        (0..COUNT).any(|kind| self.enabled(kind))
    }

    /// What "show one now" shows: those turned on, or else the first.
    pub fn preview(&self) -> Set {
        let on = (0..COUNT)
            .filter(|&kind| self.enabled(kind))
            .fold(0, |set, kind| set | 1 << kind);
        on.max(1)
    }

    fn interval(&self, kind: usize) -> f32 {
        let minutes = self.rules()[kind].minutes.unwrap_or(DEFAULTS[kind].0);
        minutes.clamp(1, 480) as f32 * 60.0
    }

    /// The messages for some reminders, one to a line.
    pub fn message(&self, set: Set) -> String {
        let lines: Vec<String> = (0..COUNT)
            .filter(|kind| set & (1 << kind) != 0)
            .map(|kind| {
                let own = self.rules()[kind].text.as_deref().unwrap_or("").trim();
                let text = if own.is_empty() {
                    DEFAULTS[kind].1
                } else {
                    own
                };
                text.chars().take(80).collect()
            })
            .collect();
        lines.join("\n")
    }

    /// Whether reminders may run at this minute of the day.
    fn working(&self, minute: u32) -> bool {
        let hours = &self.working_hours;
        if !hours.enabled {
            return true;
        }
        let parse = |text: &str, otherwise: u32| {
            text.split_once(':')
                .and_then(|(h, m)| Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?))
                .unwrap_or(otherwise)
        };
        let (from, to) = (parse(&hours.from, 9 * 60), parse(&hours.to, 18 * 60));
        if from <= to {
            (from..to).contains(&minute)
        } else {
            minute >= from || minute < to
        }
    }
}

/// What the user did with a reminder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Done,
    Snooze,
    Ignored,
}

pub struct Schedule {
    settings: Settings,
    /// Time at the PC still to pass before each one is due.
    left: [f32; COUNT],
    /// Those already ignored once.
    ignored: Set,
    quiet: f32,
}

impl Schedule {
    pub fn new(settings: &Settings) -> Schedule {
        Schedule {
            settings: settings.clone(),
            left: std::array::from_fn(|kind| settings.interval(kind)),
            ignored: 0,
            quiet: 0.0,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Take new settings, keeping the progress of reminders that did not change.
    pub fn apply(&mut self, settings: &Settings) {
        for kind in 0..COUNT {
            if !settings.enabled(kind)
                || !self.settings.enabled(kind)
                || settings.interval(kind) != self.settings.interval(kind)
            {
                self.restart(kind);
            }
        }
        self.settings = settings.clone();
    }

    fn restart(&mut self, kind: usize) {
        self.left[kind] = self.settings.interval(kind);
        self.ignored &= !(1 << kind);
    }

    /// Move time on and return what is due now.
    ///
    /// `elapsed` is the time since the last call, `idle` the time since the user
    /// last touched the mouse or keyboard, `minute` the time of day.
    pub fn advance(&mut self, elapsed: f32, idle: f32, minute: u32) -> Set {
        if !self.settings.working(minute) {
            // Each working day starts afresh.
            (0..COUNT).for_each(|kind| self.restart(kind));
            return 0;
        }
        let gap = elapsed > GAP;
        let away = if gap { idle.max(elapsed) } else { idle };
        self.quiet = (self.quiet - elapsed).max(0.0);
        let mut due = 0;
        for (kind, default) in DEFAULTS.iter().enumerate() {
            if default.2.is_some_and(|reset| away >= reset) {
                self.restart(kind);
            } else if !gap && idle < IDLE {
                self.left[kind] -= elapsed;
            }
            if self.settings.enabled(kind) && self.left[kind] <= 0.0 {
                due |= 1 << kind;
            }
        }
        // Nothing is shown to an empty chair.
        if self.quiet > 0.0 || idle >= IDLE {
            0
        } else {
            due
        }
    }

    pub fn answer(&mut self, set: Set, answer: Answer) {
        self.quiet = (0..COUNT)
            .filter(|&kind| self.settings.enabled(kind))
            .map(|kind| self.settings.interval(kind))
            .fold(QUIET, f32::min);
        for kind in 0..COUNT {
            let bit = 1 << kind;
            if set & bit == 0 {
                continue;
            }
            match answer {
                Answer::Snooze => self.left[kind] = SNOOZE,
                // Ask once more, then let it go.
                Answer::Ignored if self.ignored & bit == 0 => {
                    self.ignored |= bit;
                    self.left[kind] = SNOOZE.min(self.settings.interval(kind));
                }
                Answer::Done | Answer::Ignored => self.restart(kind),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: u32 = 12 * 60;
    const WATER: Set = 1;
    const REST: Set = 2;

    fn settings(json: &str) -> Settings {
        serde_json::from_str(json).unwrap()
    }

    fn water_and_rest() -> Schedule {
        Schedule::new(&settings(
            r#"{ "water": {"enabled": true, "minutes": 10}, "rest": {"enabled": true, "minutes": 10} }"#,
        ))
    }

    /// Work for `minutes`, returning the last answer from `advance`.
    fn work(schedule: &mut Schedule, minutes: u32) -> Set {
        (0..minutes * 6).fold(0, |_, _| schedule.advance(10.0, 1.0, NOON))
    }

    #[test]
    fn a_short_interval_is_not_held_back() {
        let mut schedule =
            Schedule::new(&settings(r#"{ "water": {"enabled": true, "minutes": 1} }"#));
        assert_eq!(work(&mut schedule, 1), WATER);
        for answer in [Answer::Done, Answer::Ignored, Answer::Ignored] {
            schedule.answer(WATER, answer);
            assert_eq!(work(&mut schedule, 1), WATER, "after {answer:?}");
        }
    }

    #[test]
    fn reminders_are_off_unless_turned_on() {
        let mut schedule = Schedule::new(&Settings::default());
        assert!(!schedule.settings().any_enabled());
        assert_eq!(work(&mut schedule, 600), 0);
    }

    #[test]
    fn due_after_the_interval_at_the_pc_and_together() {
        let mut schedule = water_and_rest();
        assert_eq!(work(&mut schedule, 9), 0);
        assert_eq!(work(&mut schedule, 1), WATER | REST);
    }

    #[test]
    fn time_away_does_not_count_and_counts_as_a_break() {
        let mut schedule = water_and_rest();
        work(&mut schedule, 9);
        // Ten minutes locked: the eyes have rested, the water has not been drunk.
        schedule.advance(600.0, 2.0, NOON);
        assert_eq!(work(&mut schedule, 1), WATER);
    }

    #[test]
    fn nothing_is_shown_to_an_empty_chair() {
        let mut schedule = water_and_rest();
        work(&mut schedule, 10);
        assert_eq!(schedule.advance(10.0, 130.0, NOON), 0);
    }

    #[test]
    fn snooze_done_and_ignored_twice() {
        let mut schedule = water_and_rest();
        work(&mut schedule, 10);
        schedule.answer(WATER | REST, Answer::Snooze);
        assert_eq!(work(&mut schedule, 9), 0);
        assert_eq!(work(&mut schedule, 1), WATER | REST);

        schedule.answer(WATER | REST, Answer::Ignored);
        assert_eq!(work(&mut schedule, 10), WATER | REST);
        schedule.answer(WATER | REST, Answer::Ignored);
        assert_eq!(work(&mut schedule, 9), 0);

        schedule.answer(WATER, Answer::Done);
        // Quiet for a few minutes after any answer.
        assert_eq!(work(&mut schedule, 4), 0);
    }

    #[test]
    fn working_hours_can_run_over_midnight_and_start_afresh() {
        let day =
            settings(r#"{ "workingHours": {"enabled": true, "from": "09:00", "to": "17:30"} }"#);
        assert!(day.working(9 * 60) && !day.working(17 * 60 + 30) && !day.working(60));
        let night =
            settings(r#"{ "workingHours": {"enabled": true, "from": "22:00", "to": "06:00"} }"#);
        assert!(night.working(23 * 60) && night.working(60) && !night.working(NOON));

        let mut schedule = water_and_rest();
        work(&mut schedule, 9);
        schedule.apply(&settings(
            r#"{ "water": {"enabled": true, "minutes": 10},
                 "workingHours": {"enabled": true, "from": "09:00", "to": "17:00"} }"#,
        ));
        schedule.advance(10.0, 1.0, 20 * 60);
        assert_eq!(work(&mut schedule, 9), 0);
    }

    #[test]
    fn own_messages_replace_the_standard_ones() {
        let own = settings(r#"{ "water": {"text": "  Chai time  "}, "rest": {"text": ""} }"#);
        assert_eq!(
            own.message(WATER | REST),
            "Chai time\nRest your eyes for a moment"
        );
    }
}
