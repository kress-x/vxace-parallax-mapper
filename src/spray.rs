// Where the Spray tool puts objects. The mouse has a circle around it, and each
// puff puts one object at a random place in the circle that has room for it.
// Holding the button fills the circle and then stops, and so does spraying the
// same place again, so objects never pile up.

use crate::mapper::{place_at, MIDDLE};
use crate::sprites::Sprite;
use crate::tileset::TILE;
use core::ops::RangeInclusive;

/// How wide the circle is, in tiles.
pub const SIZE: RangeInclusive<i32> = 1..=20;
/// How far apart objects are, in percent of their own size. At 100 two of them
/// touch when they are side by side.
pub const SPACING: RangeInclusive<i32> = 50..=300;
pub const SPACING_STEP: i32 = 10;
/// The part of an object's height that keeps others away at 100 percent. An
/// object overlaps the one behind it, as trees in a forest do.
const DEPTH: f32 = 0.75;
/// The random places that a puff looks at before it finds the circle full.
const TRIES: usize = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub size: i32,
    pub spacing: i32,
}

pub const DEFAULT: Settings = Settings { size: 5, spacing: 100 };

impl Default for Settings {
    fn default() -> Settings {
        DEFAULT
    }
}

impl Settings {
    /// Half the circle's width, in map pixels.
    pub fn radius(&self) -> i32 {
        self.size * TILE as i32 / 2
    }
}

/// Random numbers, which SplitMix64 makes.
#[derive(Default)]
pub struct Dice(pub u64);

impl Dice {
    /// A number from 0 up to 1.
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ z >> 31) >> 40) as f32 / (1u32 << 24) as f32
    }
}

fn middle(s: &Sprite) -> (i32, i32) {
    let (x, y, w, h) = s.rect();
    (x + w / 2, y + h / 2)
}

/// `brush` at a random place in the circle around `center`, on the grid with
/// `snap`. Its middle is on the map, which is `map` pixels large, and it keeps
/// its distance from those of `placed` that are at most twice as large and at
/// least half as large as it is. None when it finds no such place.
pub fn puff(dice: &mut Dice, brush: &Sprite, center: (i32, i32), settings: Settings, snap: bool, map: (i32, i32), placed: &[Sprite]) -> Option<Sprite> {
    let area = |s: &Sprite| s.width * s.height;
    let alike = |s: &&Sprite| area(s) <= 2 * area(brush) && area(brush) <= 2 * area(s);
    let apart = settings.spacing as f32 / 100.0;
    let (across, down) = ((brush.width * TILE) as f32 * apart, (brush.height * TILE) as f32 * apart * DEPTH);
    let others: Vec<(i32, i32)> = placed.iter().filter(alike).map(middle).collect();
    (0..TRIES).find_map(|_| {
        // The square root spreads them evenly over the circle's area.
        let (from_center, angle) = (dice.roll().sqrt() * settings.radius() as f32, dice.roll() * core::f32::consts::TAU);
        let point = (center.0 + (from_center * angle.cos()) as i32, center.1 + (from_center * angle.sin()) as i32);
        let (x, y) = place_at(point, (brush.width, brush.height), MIDDLE, snap);
        let sprite = Sprite { x, y, ..brush.clone() };
        let (mx, my) = middle(&sprite);
        let on_map = (0..map.0).contains(&mx) && (0..map.1).contains(&my);
        let clear = others.iter().all(|&(ox, oy)| ((mx - ox) as f32 / across).hypot((my - oy) as f32 / down) >= 1.0);
        (on_map && clear).then_some(sprite)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: (i32, i32) = (640, 480);

    fn brush(width: usize, height: usize) -> Sprite {
        Sprite { x: 0, y: 0, width, height, group: 0, tileset: 0, tiles: vec![[0, 0, 1]; width * height] }
    }

    /// Sprays at `center` until the circle is full.
    fn fill(brush: &Sprite, center: (i32, i32), settings: Settings, snap: bool, mut placed: Vec<Sprite>) -> Vec<Sprite> {
        let mut dice = Dice(7);
        while let Some(sprite) = puff(&mut dice, brush, center, settings, snap, MAP, &placed) {
            placed.push(sprite);
            assert!(placed.len() < 500, "the circle never gets full");
        }
        placed
    }

    #[test]
    fn a_full_circle_has_objects_apart_and_inside_it() {
        let placed = fill(&brush(2, 3), (320, 240), Settings { size: 10, spacing: 100 }, false, Vec::new());
        assert!(placed.len() > 5, "{} objects", placed.len());
        for (i, a) in placed.iter().enumerate() {
            let (x, y) = (a.x + 32, a.y + 48);
            assert!((x - 320).pow(2) + (y - 240).pow(2) <= 160 * 160);
            // 64 pixels wide, they cover each other only from behind.
            assert!(placed[..i].iter().all(|b| (b.x - a.x).abs() >= 64 || b.y != a.y));
        }
    }

    #[test]
    fn a_larger_circle_and_less_spacing_fit_more() {
        let count = |size, spacing| fill(&brush(2, 3), (320, 240), Settings { size, spacing }, false, Vec::new()).len();
        let (normal, large, dense, sparse) = (count(8, 100), count(14, 100), count(8, 50), count(8, 200));
        assert!(sparse < normal && normal < large && normal < dense, "{sparse} {normal} {large} {dense}");
    }

    #[test]
    fn a_full_circle_still_has_room_for_much_smaller_objects() {
        let settings = Settings { size: 6, spacing: 100 };
        // Tighter than what goes over them, so that no gap is left.
        let trees = fill(&brush(3, 4), (320, 240), Settings { spacing: 80, ..settings }, false, Vec::new());
        let sprayed = |width, height| fill(&brush(width, height), (320, 240), settings, false, trees.clone()).len() - trees.len();
        assert_eq!(sprayed(3, 4), 0);
        assert!(sprayed(1, 1) > 0);
    }

    #[test]
    fn stays_on_the_map_and_on_the_grid() {
        let settings = Settings { size: 12, spacing: 50 };
        let placed = fill(&brush(1, 2), (0, 0), settings, true, Vec::new());
        assert!(!placed.is_empty());
        for s in &placed {
            assert!(s.x >= 0 && s.y >= -32 && s.x % 32 == 0 && s.y % 32 == 0, "{} {}", s.x, s.y);
        }
        assert!(fill(&brush(1, 2), (-900, 0), settings, false, Vec::new()).is_empty());
    }
}
