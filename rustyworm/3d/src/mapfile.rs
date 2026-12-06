//! The `.rwmap` text format: one item per line, readable and forgiving.
//!
//! ```text
//! rustyworm-map 1
//! name NAME
//! size W D
//! floor C1 C2
//! palette I #rrggbb
//! smell original|left-right
//! start X Z DEG
//! food X Z
//! block X LAYER Z C
//! ```
//!
//! Any file may be opened: lines that cannot be used are skipped with a
//! warning that names the line, and the program never fails on them.

use crate::map::{Map, SmellMode, DEFAULT_SIZE, LAYERS, MAX_SIZE, MIN_SIZE, PALETTE_LEN};
use std::fmt;

pub const HEADER: &str = "rustyworm-map 1";
/// Files larger than this are refused without reading them.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

/// A line that was skipped or changed while reading (line 0: the file as a
/// whole).
#[derive(Clone, PartialEq, Debug)]
pub struct Warning {
    pub line: usize,
    pub text: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.line == 0 {
            write!(f, "{}", self.text)
        } else {
            write!(f, "line {}: {}", self.line, self.text)
        }
    }
}

/// A map read from text, with what had to be skipped or changed (sorted by
/// line).
#[derive(Clone, PartialEq, Debug)]
pub struct Loaded {
    pub map: Map,
    pub warnings: Vec<Warning>,
}

pub fn to_text(map: &Map) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let _ = writeln!(s, "{HEADER}");
    let _ = writeln!(s, "name {}", map.name);
    let _ = writeln!(s, "size {} {}", map.width, map.depth);
    let _ = writeln!(s, "floor {} {}", map.floor[0], map.floor[1]);
    for (i, [r, g, b]) in map.palette.iter().enumerate() {
        let _ = writeln!(s, "palette {i} #{r:02x}{g:02x}{b:02x}");
    }
    let smell = match map.smell {
        SmellMode::Original => "original",
        SmellMode::LeftRight => "left-right",
    };
    let _ = writeln!(s, "smell {smell}");
    let _ = writeln!(s, "start {} {} {}", map.start.x, map.start.z, map.start.dir as u32 * 45);
    for (x, z) in map.foods() {
        let _ = writeln!(s, "food {x} {z}");
    }
    for layer in 0..LAYERS {
        for z in 0..map.depth {
            for x in 0..map.width {
                if let Some(c) = map.block(x, layer, z) {
                    let _ = writeln!(s, "block {x} {layer} {z} {c}");
                }
            }
        }
    }
    s
}

/// 1 to 32 letters, digits, `-` or `_`: the window's font is ASCII only,
/// and the name is also the file name.
pub fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.chars().count()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A valid name close to the given one: other characters become `-`, the
/// name is cut to 32, and an empty name becomes `untitled`.
pub fn clean_name(name: &str) -> String {
    let s: String = name
        .chars()
        .take(32)
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    if s.is_empty() {
        "untitled".to_string()
    } else {
        s
    }
}

/// Read a map. Only text that is not a map at all, a map from a newer
/// RustyWorm, or a file that is far too big is refused; anything else
/// gives a map plus warnings for the lines that were skipped.
pub fn from_text(text: &str) -> Result<Loaded, String> {
    if text.len() > MAX_BYTES {
        return Err(format!("the file is too big for a map (over {} MB)", MAX_BYTES / (1024 * 1024)));
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Meaningful lines with their numbers (counted from 1).
    let lines: Vec<(usize, Vec<&str>)> = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .map(|(n, l)| (n, l.split_whitespace().collect()))
        .collect();
    let Some((_, first)) = lines.first() else { return Err(not_a_map()) };
    if first.len() != 2 || first[0] != "rustyworm-map" {
        return Err(not_a_map());
    }
    match first[1].parse::<u32>() {
        Ok(1) => {}
        Ok(n) if n > 1 => return Err(format!("this map was made by a newer RustyWorm (format {n})")),
        _ => return Err(not_a_map()),
    }
    let body = &lines[1..];

    let mut warnings = Vec::new();
    let mut warn = |line: usize, text: String| warnings.push(Warning { line, text });

    // Pass 1: the size, wherever it is.
    let size_line = body.iter().find(|(_, t)| t[0] == "size" && parse_size(t).is_ok()).map(|(n, _)| *n);
    let (width, depth) = match size_line {
        Some(n) => parse_size(&body.iter().find(|(m, _)| *m == n).unwrap().1).unwrap(),
        None => {
            warn(0, format!("no size given, so the map is {DEFAULT_SIZE}x{DEFAULT_SIZE}"));
            (DEFAULT_SIZE, DEFAULT_SIZE)
        }
    };
    let mut map = Map::new("untitled", width, depth);

    // Pass 2: everything else, in file order.
    for (n, t) in body {
        let n = *n;
        let args = &t[1..];
        let result: Result<(), String> = match t[0] {
            "size" => match parse_size(t) {
                Ok(_) if Some(n) == size_line => Ok(()),
                Ok(_) => Err("the size was already given".to_string()),
                Err(e) => Err(e),
            },
            "name" => {
                let given = args.join(" ");
                if valid_name(&given) {
                    map.name = given;
                    Ok(())
                } else {
                    map.name = clean_name(&given);
                    Err(format!("the name was changed to {} (names use only A-Z, a-z, 0-9, - and _)", map.name))
                }
            }
            "floor" => count(args, 2).and_then(|_| {
                let a = number(args[0], 0, PALETTE_LEN as i64 - 1, "floor colour")?;
                let b = number(args[1], 0, PALETTE_LEN as i64 - 1, "floor colour")?;
                map.floor = [a as u8, b as u8];
                Ok(())
            }),
            "palette" => count(args, 2).and_then(|_| {
                let i = number(args[0], 0, PALETTE_LEN as i64 - 1, "palette number")?;
                map.palette[i as usize] = parse_rgb(args[1])?;
                Ok(())
            }),
            "smell" => count(args, 1).and_then(|_| {
                map.smell = match args[0] {
                    "original" => SmellMode::Original,
                    "left-right" => SmellMode::LeftRight,
                    other => return Err(format!("unknown smell '{}' (use original or left-right)", shorten(other))),
                };
                Ok(())
            }),
            "start" => count(args, 3).and_then(|_| {
                let x = number(args[0], 0, map.width as i64 - 1, "x")?;
                let z = number(args[1], 0, map.depth as i64 - 1, "z")?;
                let deg: f64 = args[2]
                    .parse()
                    .ok()
                    .filter(|d: &f64| d.is_finite() && d.abs() <= 1e9)
                    .ok_or_else(|| format!("'{}' is not a direction in degrees", shorten(args[2])))?;
                let steps = (deg / 45.0).round();
                map.start.x = x as usize;
                map.start.z = z as usize;
                map.start.dir = steps.rem_euclid(8.0) as u8;
                if steps * 45.0 != deg {
                    Err(format!("the start direction {} was rounded to {}", args[2], map.start.dir as u32 * 45))
                } else {
                    Ok(())
                }
            }),
            "food" => count(args, 2).and_then(|_| {
                let x = number(args[0], 0, map.width as i64 - 1, "x")? as usize;
                let z = number(args[1], 0, map.depth as i64 - 1, "z")? as usize;
                if map.block(x, 0, z).is_some() {
                    return Err("food cannot go on a block".to_string());
                }
                map.set_food(x, z, true);
                Ok(())
            }),
            "block" => count(args, 4).and_then(|_| {
                let x = number(args[0], 0, map.width as i64 - 1, "x")? as usize;
                let layer = number(args[1], 0, LAYERS as i64 - 1, "layer")? as usize;
                let z = number(args[2], 0, map.depth as i64 - 1, "z")? as usize;
                let c = number(args[3], 0, PALETTE_LEN as i64 - 1, "colour")? as u8;
                if layer == 0 && map.has_food(x, z) {
                    return Err("a bottom block cannot go on food".to_string());
                }
                map.set_block(x, layer, z, Some(c));
                Ok(())
            }),
            other => Err(format!("unknown word '{}'", shorten(other))),
        };
        if let Err(e) = result {
            warn(n, e);
        }
    }
    if map.fix_start() {
        warn(0, format!("the start was moved to {} {} (it was on a block or food)", map.start.x, map.start.z));
    }
    warnings.sort_by_key(|w| w.line);
    Ok(Loaded { map, warnings })
}

fn not_a_map() -> String {
    "not a RustyWorm map".to_string()
}

fn count(args: &[&str], n: usize) -> Result<(), String> {
    if args.len() == n {
        Ok(())
    } else {
        Err(format!("expected {n} values, found {}", args.len()))
    }
}

/// A whole number in lo..=hi.
fn number(s: &str, lo: i64, hi: i64, what: &str) -> Result<i64, String> {
    let v: i64 = s.parse().map_err(|_| format!("'{}' is not a number", shorten(s)))?;
    if v < lo || v > hi {
        return Err(format!("{what} {v} is outside {lo}..{hi}"));
    }
    Ok(v)
}

fn parse_size(t: &[&str]) -> Result<(usize, usize), String> {
    count(&t[1..], 2)?;
    let w = number(t[1], MIN_SIZE as i64, MAX_SIZE as i64, "width")?;
    let d = number(t[2], MIN_SIZE as i64, MAX_SIZE as i64, "depth")?;
    Ok((w as usize, d as usize))
}

fn parse_rgb(s: &str) -> Result<[u8; 3], String> {
    let bad = || format!("'{}' is not a colour like #ff8800", shorten(s));
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())).ok_or_else(bad)?;
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

/// At most 20 characters of a word, for messages.
fn shorten(s: &str) -> String {
    let mut out: String = s.chars().take(20).collect();
    if s.chars().count() > 20 {
        out.push_str("...");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::LAYERS;

    #[test]
    fn rejects_non_map() {
        assert!(from_text("hello").is_err());
    }

    #[test]
    fn rejects_newer_format() {
        assert!(from_text("rustyworm-map 2\n").unwrap_err().contains("newer"));
    }

    #[test]
    fn skips_bad_lines_with_warnings() {
        let l = from_text("rustyworm-map 1\nsize 10 10\nblock 1 0 1 3\nblock 99 0 1 3\nfrobnicate 1\nblock x y z\n").unwrap();
        assert_eq!(l.map.block_count(), 1);
        assert_eq!(l.warnings.iter().map(|w| w.line).collect::<Vec<_>>(), vec![4, 5, 6]);
    }

    #[test]
    fn conflicting_lines_are_skipped() {
        let l = from_text("rustyworm-map 1\nsize 10 10\nblock 2 0 2 1\nfood 2 2\nfood 3 3\nblock 3 0 3 1\nblock 3 1 3 1\n").unwrap();
        assert_eq!(l.map.foods(), vec![(3, 3)]);
        assert_eq!((l.map.block(2, 0, 2), l.map.block(3, 0, 3), l.map.block(3, 1, 3)), (Some(1), None, Some(1)));
        assert_eq!(l.warnings.iter().map(|w| w.line).collect::<Vec<_>>(), vec![4, 6]);
    }

    #[test]
    fn size_after_blocks_still_works() {
        let l = from_text("rustyworm-map 1\nblock 9 0 9 1\nsize 12 12\n").unwrap();
        assert_eq!(l.map.block(9, 0, 9), Some(1));
    }

    #[test]
    fn crlf_and_bom_are_accepted() {
        let l = from_text("\u{feff}rustyworm-map 1\r\nsize 10 10 \r\nblock 1 0 1 2\r\n").unwrap();
        assert!(l.warnings.is_empty());
        assert_eq!(l.map.block(1, 0, 1), Some(2));
    }

    #[test]
    fn oversized_rejected() {
        assert!(from_text(&"#".repeat(MAX_BYTES + 1)).is_err());
    }

    /// A fixed xorshift, so the garbage is the same on every run.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn never_panics_on_garbage() {
        // (keyword, number of values) of every real line kind.
        let kinds = [("name", 1), ("size", 2), ("floor", 2), ("palette", 2), ("smell", 1), ("start", 3), ("food", 2), ("block", 4)];
        let odd = ["-1", "99999999999999999999999", "-0", "4.5", "1e9", "0x10", "+3", "", "#", "\u{feff}", "한", "\r", "\t", "x y", "##zz", "left-right", "original", "block"];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut rich = 0;
        for _ in 0..500 {
            let mut text = String::from("rustyworm-map 1\n");
            for _ in 0..1 + rng.below(40) {
                let mut tokens = Vec::new();
                if rng.below(10) < 8 {
                    // A real line kind, usually with the right number of
                    // small values, so that many lines nearly work.
                    let (word, n) = kinds[if rng.below(2) == 0 { 6 + rng.below(2) } else { rng.below(kinds.len()) }];
                    tokens.push(word.to_string());
                    let n = if rng.below(8) == 0 { rng.below(6) } else { n };
                    for _ in 0..n {
                        tokens.push(match rng.below(10) {
                            0 => odd[rng.below(odd.len())].to_string(),
                            1 => format!("#{:06x}", rng.next() & 0xff_ffff),
                            2 => (rng.below(80) as i64 - 8).to_string(),
                            // Sizes that fit, and a small corner of the map
                            // where food, blocks and the start collide.
                            _ if word == "size" => (8 + rng.below(3)).to_string(),
                            _ => rng.below(4).to_string(),
                        });
                    }
                } else {
                    for _ in 0..rng.below(6) {
                        tokens.push(match rng.below(3) {
                            0 => kinds[rng.below(kinds.len())].0.to_string(),
                            1 => rng.below(70).to_string(),
                            _ => odd[rng.below(odd.len())].to_string(),
                        });
                    }
                }
                text.push_str(&tokens.join(" "));
                text.push('\n');
            }
            let Ok(l) = from_text(&text) else { continue };
            let m = &l.map;
            if m.block_count() > 0 && m.food_count() > 0 {
                rich += 1;
            }
            let mut any_free = false;
            for z in 0..m.depth {
                for x in 0..m.width {
                    let block = m.block(x, 0, z).is_some();
                    assert!(!(block && m.has_food(x, z)), "food on a block at {x},{z} in:\n{text}");
                    any_free |= !block && !m.has_food(x, z);
                }
            }
            assert!(m.start.x < m.width && m.start.z < m.depth, "start outside in:\n{text}");
            if any_free {
                let (x, z) = (m.start.x, m.start.z);
                assert!(m.block(x, 0, z).is_none() && !m.has_food(x, z), "start not free in:\n{text}");
            }
            assert!(m.floor.iter().all(|&c| (c as usize) < m.palette.len()) && LAYERS == 16);
        }
        // The garbage must reach the interesting cases, not only fail early.
        assert!(rich > 100, "only {rich} maps had both blocks and food");
    }

    #[test]
    fn names() {
        assert!(valid_name("my-room_2"));
        for n in ["", "a b", "한글", &"x".repeat(33)] {
            assert!(!valid_name(n), "{n}");
        }
        assert_eq!(clean_name("my room"), "my-room");
    }
}
