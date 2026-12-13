//! The personality presets: what a pet likes doing and how it takes things.
//! To tune one, change its numbers here.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Personality {
    #[default]
    Balanced,
    Playful,
    Energetic,
    Lazy,
    Curious,
    Calm,
    Grumpy,
}

/// How often each thing is picked when the pet decides what to do next.
/// Only the sizes relative to one another matter.
pub struct Weights {
    pub walk: f32,
    pub idle: f32,
    pub sit: f32,
    pub groom: f32,
    pub play: f32,
    pub run: f32,
    pub jump: f32,
    /// Setting off after the pointer unprompted.
    pub chase: f32,
    pub sleep: f32,
}

pub struct Temperament {
    pub weights: Weights,
    /// Multiplies the pet's speed setting.
    pub pace: f32,
    /// Seconds for one walk, and for one sleep.
    pub walk_time: (f32, f32),
    pub sleep_time: (f32, f32),
    /// Seconds the pointer lingers before the pet goes for it, and the quiet
    /// time between chases. `None` if it never chases.
    pub chase_after: Option<(f32, f32)>,
    /// Chances that a click is ignored, and that it causes a hop rather than
    /// the usual reaction.
    pub ignore_click: f32,
    pub hop: f32,
    /// A click annoys it.
    pub touchy: bool,
    /// Being dropped further than this, in pixels, annoys it.
    pub high_drop: f32,
}

const BALANCED: Temperament = Temperament {
    weights: Weights {
        walk: 4.0,
        idle: 2.0,
        sit: 2.0,
        groom: 1.0,
        play: 1.0,
        run: 0.5,
        jump: 0.5,
        chase: 0.2,
        sleep: 1.0,
    },
    pace: 1.0,
    walk_time: (4.0, 12.0),
    sleep_time: (30.0, 120.0),
    chase_after: Some((2.0, 20.0)),
    ignore_click: 0.0,
    hop: 0.35,
    touchy: false,
    high_drop: 250.0,
};

const PLAYFUL: Temperament = Temperament {
    weights: Weights {
        walk: 3.0,
        idle: 1.0,
        sit: 1.0,
        groom: 1.0,
        play: 4.0,
        run: 1.0,
        jump: 1.5,
        chase: 0.8,
        sleep: 0.5,
    },
    sleep_time: (20.0, 50.0),
    chase_after: Some((1.5, 15.0)),
    hop: 0.65,
    ..BALANCED
};

const ENERGETIC: Temperament = Temperament {
    weights: Weights {
        walk: 4.0,
        idle: 1.0,
        sit: 0.3,
        groom: 0.5,
        play: 1.5,
        run: 4.0,
        jump: 2.0,
        chase: 0.8,
        sleep: 0.4,
    },
    pace: 1.2,
    sleep_time: (20.0, 50.0),
    chase_after: Some((1.5, 12.0)),
    hop: 0.8,
    ..BALANCED
};

const LAZY: Temperament = Temperament {
    weights: Weights {
        walk: 1.5,
        idle: 2.0,
        sit: 4.0,
        groom: 0.5,
        play: 0.2,
        run: 0.0,
        jump: 0.0,
        chase: 0.0,
        sleep: 3.0,
    },
    pace: 0.7,
    sleep_time: (90.0, 240.0),
    chase_after: None,
    ignore_click: 0.6,
    hop: 0.0,
    ..BALANCED
};

const CURIOUS: Temperament = Temperament {
    weights: Weights {
        walk: 7.0,
        idle: 2.0,
        sit: 1.5,
        groom: 0.5,
        play: 1.0,
        run: 1.0,
        jump: 0.8,
        chase: 1.5,
        sleep: 0.4,
    },
    walk_time: (10.0, 25.0),
    chase_after: Some((0.7, 8.0)),
    ..BALANCED
};

const CALM: Temperament = Temperament {
    weights: Weights {
        walk: 2.0,
        idle: 4.0,
        sit: 5.0,
        groom: 1.5,
        play: 0.4,
        run: 0.0,
        jump: 0.1,
        chase: 0.1,
        sleep: 1.2,
    },
    pace: 0.85,
    chase_after: Some((4.0, 45.0)),
    hop: 0.1,
    ..BALANCED
};

const GRUMPY: Temperament = Temperament {
    weights: Weights {
        walk: 2.0,
        idle: 2.0,
        sit: 3.0,
        groom: 1.0,
        play: 0.2,
        run: 0.2,
        jump: 0.1,
        chase: 0.0,
        sleep: 2.5,
    },
    chase_after: None,
    hop: 0.0,
    touchy: true,
    high_drop: 60.0,
    ..BALANCED
};

impl Personality {
    pub const ALL: [Personality; 7] = [
        Personality::Balanced,
        Personality::Playful,
        Personality::Energetic,
        Personality::Lazy,
        Personality::Curious,
        Personality::Calm,
        Personality::Grumpy,
    ];

    /// The name used in the config file.
    pub fn name(self) -> &'static str {
        match self {
            Personality::Balanced => "balanced",
            Personality::Playful => "playful",
            Personality::Energetic => "energetic",
            Personality::Lazy => "lazy",
            Personality::Curious => "curious",
            Personality::Calm => "calm",
            Personality::Grumpy => "grumpy",
        }
    }

    /// A name this version does not know means a balanced pet.
    pub fn from_name(name: &str) -> Personality {
        Personality::ALL
            .into_iter()
            .find(|personality| personality.name() == name)
            .unwrap_or_default()
    }

    pub fn temperament(self) -> &'static Temperament {
        match self {
            Personality::Balanced => &BALANCED,
            Personality::Playful => &PLAYFUL,
            Personality::Energetic => &ENERGETIC,
            Personality::Lazy => &LAZY,
            Personality::Curious => &CURIOUS,
            Personality::Calm => &CALM,
            Personality::Grumpy => &GRUMPY,
        }
    }
}
