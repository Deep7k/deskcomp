//! The floors and walls the pet lives among: one work area per monitor.

/// Which way the pet faces or moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    Left,
    Right,
}

impl Heading {
    pub fn sign(self) -> f32 {
        match self {
            Heading::Left => -1.0,
            Heading::Right => 1.0,
        }
    }

    pub fn reversed(self) -> Heading {
        match self {
            Heading::Left => Heading::Right,
            Heading::Right => Heading::Left,
        }
    }
}

/// A monitor's work area in screen pixels. `floor` is its bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub floor: f32,
}

impl Area {
    /// Squared distance from a point to this area. Zero when inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let dx = (self.left - x).max(x - self.right).max(0.0);
        let dy = (self.top - y).max(y - self.floor).max(0.0);
        dx * dx + dy * dy
    }
}

pub struct World {
    /// Never empty. The primary monitor comes first.
    pub areas: Vec<Area>,
}

impl World {
    /// The area that touches `from` on the given side, if any.
    pub fn neighbour(&self, from: usize, side: Heading) -> Option<usize> {
        let here = self.areas[from];
        self.areas
            .iter()
            .enumerate()
            .filter(|(index, other)| {
                let gap = match side {
                    Heading::Left => here.left - other.right,
                    Heading::Right => other.left - here.right,
                };
                *index != from
                    && gap.abs() <= 1.0
                    && other.top < here.floor
                    && here.top < other.floor
            })
            // With several, take the one whose floor is nearest in height.
            .min_by(|(_, a), (_, b)| {
                (a.floor - here.floor)
                    .abs()
                    .total_cmp(&(b.floor - here.floor).abs())
            })
            .map(|(index, _)| index)
    }

    /// The area containing the point, or else the closest one.
    pub fn locate(&self, x: f32, y: f32) -> usize {
        self.areas
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.distance(x, y).total_cmp(&b.distance(x, y)))
            .map_or(0, |(index, _)| index)
    }
}
