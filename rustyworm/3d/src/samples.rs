//! The four built-in maps.

use crate::map::Map;
use crate::mapfile::from_text;

pub const SAMPLE_NAMES: [&str; 4] = ["classic", "maze", "food-test", "playground"];

/// The text of a built-in map.
pub fn sample_text(name: &str) -> Option<&'static str> {
    Some(match name {
        "classic" => include_str!("../maps/classic.rwmap"),
        "maze" => include_str!("../maps/maze.rwmap"),
        "food-test" => include_str!("../maps/food-test.rwmap"),
        "playground" => include_str!("../maps/playground.rwmap"),
        _ => return None,
    })
}

pub fn sample(name: &str) -> Option<Map> {
    from_text(sample_text(name)?).ok().map(|l| l.map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{SmellMode, Start};
    use crate::mapfile::from_text;

    #[test]
    fn samples_load_cleanly() {
        for n in SAMPLE_NAMES {
            let l = from_text(sample_text(n).unwrap()).unwrap();
            assert!(l.warnings.is_empty(), "{n}: {:?}", l.warnings.iter().map(|w| w.to_string()).collect::<Vec<_>>());
            assert_eq!(l.map.name, n);
        }
    }

    #[test]
    fn classic_matches_terminal_room() {
        let m = sample("classic").unwrap();
        assert_eq!((m.width, m.depth), (25, 15));
        for (x, z) in [(11, 6), (12, 9), (17, 0), (18, 5), (5, 12), (9, 14)] {
            assert!(m.ground_solid(x, z));
        }
        assert_eq!(m.start, Start { x: 5, z: 7, dir: 0 });
    }

    #[test]
    fn food_test_layout() {
        let m = sample("food-test").unwrap();
        assert_eq!(m.foods(), vec![(13, 6)]);
        assert_eq!(m.start, Start { x: 3, z: 6, dir: 0 });
        assert_eq!(m.smell, SmellMode::LeftRight);
    }
}
