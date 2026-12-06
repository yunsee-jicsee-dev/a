//! The dialogs: help, opening a map, naming a file, the map's settings and
//! the questions asked before unsaved changes are lost. Each knows how a
//! key changes it and what it shows; the app does what it asks.

use crate::app::{Key, Mods};
use crate::font::{darken, fill, outline, text, text_width, CHAR_H, CHAR_W};
use crate::map::{Rgb, DEFAULT_PALETTE, MAX_SIZE, MIN_SIZE, PALETTE_LEN};
use crate::mapfile::Warning;
use crate::render::Frame;
use crate::ui::{Rect, BLACK, GOLD, GREY, WHITE};

/// The longest name, as `mapfile::valid_name` allows.
pub const MAX_NAME: usize = 32;
/// One line of a dialog, in pixels.
pub const LINE_H: i32 = CHAR_H + 1;

#[derive(Clone, Debug, PartialEq)]
pub enum OpenItem {
    NewMap,
    Sample(&'static str),
    Saved(String),
}

/// What to do once the unsaved changes are dealt with.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Open(OpenItem),
    Quit,
    /// The text of a map file to bring in.
    Import(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    None,
    Help,
    Open { items: Vec<OpenItem>, sel: usize },
    /// Naming the file to save under. While `selected`, the suggested name
    /// is replaced by the first character typed, as in a selected field.
    Name { text: String, then: Option<Pending>, selected: bool },
    /// Fields: 0 name, 1 width, 2 depth, 3 and 4 the floor colours.
    Settings { name: String, width: usize, depth: usize, floor: [u8; 2], field: usize, new_map: bool },
    /// Unsaved changes: y saves first, n carries on without saving, Esc
    /// cancels.
    Confirm { text: String, then: Pending },
    /// Another saved map has the name: y replaces it, n or Esc goes back to
    /// naming.
    Overwrite { name: String, then: Option<Pending> },
}

/// What a key or click in a dialog asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Nothing more: the dialog stays as it now is.
    None,
    Close,
    /// Open this, asking first about unsaved changes.
    Choose(OpenItem),
    /// Save under `name`, then carry on with `then`. Unless `overwrite`,
    /// ask before replacing another saved map.
    SaveAs { name: String, then: Option<Pending>, overwrite: bool },
    /// Save the map (asking for a name if it has none), then carry on.
    SaveFirst(Pending),
    /// Carry on without saving.
    Proceed(Pending),
    Apply { name: String, width: usize, depth: usize, floor: [u8; 2], new_map: bool },
}

/// One line of a dialog, with a colour swatch after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub text: String,
    pub colour: Option<Rgb>,
}

/// What a dialog shows: a title, rows (one of them may be selected) and
/// notes under them.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: String,
    pub rows: Vec<Row>,
    pub sel: Option<usize>,
    pub notes: Vec<String>,
}

/// Where a dialog goes on a picture: its panel and the rows that fit,
/// each with its index in `View::rows`.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub panel: Rect,
    pub rows: Vec<(usize, Rect)>,
}

/// Whether a name may hold the character.
pub fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// A size one step (or 8 with Shift) up or down, within 8..=64.
fn nudge(v: usize, step: usize, up: bool) -> usize {
    let v = if up { v + step } else { v.saturating_sub(step) };
    v.clamp(MIN_SIZE, MAX_SIZE)
}

impl Dialog {
    /// Change with a key; returns what the app should do.
    pub fn key(&mut self, key: Key, mods: Mods) -> Act {
        let letter = match key {
            Key::Char(c) if !mods.ctrl => Some(c.to_ascii_lowercase()),
            _ => None,
        };
        match self {
            Dialog::None => Act::None,
            Dialog::Help => Act::Close,
            Dialog::Open { items, sel } => match key {
                Key::Up => {
                    *sel = sel.saturating_sub(1);
                    Act::None
                }
                Key::Down => {
                    *sel = (*sel + 1).min(items.len().saturating_sub(1));
                    Act::None
                }
                Key::Enter => items.get(*sel).cloned().map_or(Act::None, Act::Choose),
                Key::Esc => Act::Close,
                _ => Act::None,
            },
            Dialog::Name { text, then, selected } => {
                match key {
                    Key::Enter if !text.is_empty() => {
                        return Act::SaveAs { name: text.clone(), then: then.take(), overwrite: false };
                    }
                    Key::Esc => return Act::Close,
                    Key::Backspace | Key::Delete => {
                        if *selected {
                            text.clear();
                        } else {
                            text.pop();
                        }
                        *selected = false;
                    }
                    Key::Left | Key::Right | Key::Home => *selected = false,
                    Key::Char(c) if !mods.ctrl && name_char(c) => {
                        if *selected {
                            text.clear();
                            *selected = false;
                        }
                        if text.len() < MAX_NAME {
                            text.push(c);
                        }
                    }
                    _ => {}
                }
                Act::None
            }
            Dialog::Settings { name, width, depth, floor, field, new_map } => {
                let step = if mods.shift { 8 } else { 1 };
                match key {
                    Key::Up => *field = field.saturating_sub(1),
                    Key::Down => *field = (*field + 1).min(4),
                    Key::Left | Key::Right => {
                        let up = key == Key::Right;
                        match *field {
                            1 => *width = nudge(*width, step, up),
                            2 => *depth = nudge(*depth, step, up),
                            3 | 4 => {
                                let c = &mut floor[*field - 3];
                                *c = (*c as i32 + if up { 1 } else { -1 }).rem_euclid(PALETTE_LEN as i32) as u8;
                            }
                            _ => {}
                        }
                    }
                    Key::Backspace | Key::Delete if *field == 0 => {
                        name.pop();
                    }
                    Key::Char(c) if *field == 0 && !mods.ctrl && name_char(c) && name.len() < MAX_NAME => name.push(c),
                    Key::Enter if !name.is_empty() => {
                        return Act::Apply { name: name.clone(), width: *width, depth: *depth, floor: *floor, new_map: *new_map };
                    }
                    Key::Esc => return Act::Close,
                    _ => {}
                }
                Act::None
            }
            Dialog::Confirm { then, .. } => match (key, letter) {
                (_, Some('y')) => Act::SaveFirst(then.clone()),
                (_, Some('n')) => Act::Proceed(then.clone()),
                (Key::Esc, _) => Act::Close,
                _ => Act::None,
            },
            Dialog::Overwrite { name, then } => match (key, letter) {
                (_, Some('y')) => Act::SaveAs { name: name.clone(), then: then.take(), overwrite: true },
                (_, Some('n')) | (Key::Esc, _) => {
                    let back = Dialog::Name { text: std::mem::take(name), then: then.take(), selected: true };
                    *self = back;
                    Act::None
                }
                _ => Act::None,
            },
        }
    }

    /// A click on row `row` of the view: opens a map from the list, or
    /// picks a settings field.
    pub fn click_row(&mut self, row: usize) -> Act {
        match self {
            Dialog::Open { items, sel } if row < items.len() => {
                *sel = row;
                Act::Choose(items[row].clone())
            }
            Dialog::Settings { field, .. } if row <= 4 => {
                *field = row;
                Act::None
            }
            _ => Act::None,
        }
    }

    /// The mouse wheel: moves the selection in the open list (positive
    /// steps go up).
    pub fn wheel(&mut self, steps: i32) {
        if let Dialog::Open { items, sel } = self {
            let last = items.len().saturating_sub(1) as i64;
            *sel = (*sel as i64 - steps as i64).clamp(0, last) as usize;
        }
    }

    /// What the dialog shows; None when there is no dialog. `palette`
    /// colours the floor swatches of the settings.
    pub fn view(&self, palette: &[Rgb; PALETTE_LEN], can_quit: bool) -> Option<View> {
        let row = |text: String| Row { text, colour: None };
        let notes = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        Some(match self {
            Dialog::None => return None,
            Dialog::Help => View {
                title: "HELP  (any key closes)".into(),
                rows: help_rows(can_quit).into_iter().map(row).collect(),
                sel: None,
                notes: Vec::new(),
            },
            Dialog::Open { items, sel } => View {
                title: "OPEN".into(),
                rows: items
                    .iter()
                    .map(|i| {
                        row(match i {
                            OpenItem::NewMap => "new map ...".into(),
                            OpenItem::Sample(n) => format!("{n} (built in)"),
                            OpenItem::Saved(n) => n.clone(),
                        })
                    })
                    .collect(),
                sel: Some(*sel),
                notes: notes(&["Up/Down  Enter open  Esc cancel"]),
            },
            Dialog::Name { text, selected, .. } => View {
                title: "SAVE AS".into(),
                rows: vec![row(if *selected { text.clone() } else { format!("{text}_") })],
                sel: selected.then_some(0),
                notes: notes(&["letters, digits, - and _", "Enter save  Esc cancel"]),
            },
            Dialog::Settings { name, width, depth, floor, field, new_map } => {
                let pal = if *new_map { &DEFAULT_PALETTE } else { palette };
                let cursor = if *field == 0 { "_" } else { "" };
                let colour = |i: usize| Row { text: format!("floor {} < {:>2} >", i + 1, floor[i]), colour: Some(pal[floor[i] as usize % PALETTE_LEN]) };
                View {
                    title: if *new_map { "NEW MAP" } else { "MAP SETTINGS" }.into(),
                    rows: vec![
                        row(format!("name    {name}{cursor}")),
                        row(format!("width   < {width:>2} >")),
                        row(format!("depth   < {depth:>2} >")),
                        colour(0),
                        colour(1),
                    ],
                    sel: Some(*field),
                    notes: notes(&["Up/Down field  Left/Right change", "Shift: by 8  Enter ok  Esc cancel"]),
                }
            }
            Dialog::Confirm { text, .. } => View {
                title: "UNSAVED CHANGES".into(),
                rows: vec![row(text.clone())],
                sel: None,
                notes: notes(&["Y save first  N don't save  Esc cancel"]),
            },
            Dialog::Overwrite { name, .. } => View {
                title: "SAVE AS".into(),
                rows: vec![row(format!("{name} is already saved"))],
                sel: None,
                notes: notes(&["Y replace it  N choose another name"]),
            },
        })
    }
}

/// Every key and mouse action: the key (at most 9 characters) and what it
/// does (at most 14), so two columns fit the smallest picture.
const HELP: [(&str, &str); 32] = [
    ("Tab", "build / watch"),
    ("1-6", "picture size"),
    ("Ctrl+Z", "undo"),
    ("Ctrl+Y", "redo"),
    ("Ctrl+S", "save"),
    ("Ctrl+Sh+S", "save as"),
    ("Ctrl+O", "open / new map"),
    ("Ctrl+E", "export map"),
    ("Ctrl+I", "import map"),
    ("M", "map settings"),
    ("S", "smell mode"),
    ("[ ]", "block colour"),
    ("C", "follow camera"),
    ("B", "sonar beam"),
    (", .", "camera angle"),
    ("V", "robot view"),
    ("Space", "pause (watch)"),
    ("+ -", "speed (watch)"),
    ("R", "back to start"),
    ("arrows", "turn camera"),
    ("Sh+arrows", "slide camera"),
    ("Home", "whole map"),
    ("H F1", "this help"),
    ("Esc", "cancel"),
    ("Q", "quit"),
    ("L click", "place"),
    ("L drag", "fill an area"),
    ("R click", "erase"),
    ("Sh+L drag", "erase an area"),
    ("R drag", "turn camera"),
    ("mid drag", "slide camera"),
    ("wheel", "zoom, PgUp/Dn"),
];

/// The help screen's lines, every key and mouse action. The quit key only
/// where the program can quit (not on the web).
pub fn help_rows(can_quit: bool) -> Vec<String> {
    HELP.iter().filter(|(k, _)| can_quit || *k != "Q").map(|(k, d)| format!("{k:<9} {d}")).collect()
}

/// ", skipped lines 4, 7" for warnings on lines 4 and 7 (at most five
/// numbers, then "..."); "" when no line was skipped. Notes about the
/// whole file (line 0) are left out.
pub fn skipped_note(warnings: &[Warning]) -> String {
    let mut lines: Vec<usize> = warnings.iter().map(|w| w.line).filter(|&l| l > 0).collect();
    lines.sort_unstable();
    lines.dedup();
    if lines.is_empty() {
        return String::new();
    }
    let shown: Vec<String> = lines.iter().take(5).map(|l| l.to_string()).collect();
    format!(", skipped lines {}{}", shown.join(", "), if lines.len() > 5 { "..." } else { "" })
}

/// Space inside the panel's edge.
const PAD: i32 = 5;
/// Space between two columns of rows.
const GAP: i32 = 2 * CHAR_W;
const SWATCH_W: i32 = 2 * CHAR_W;
const TITLE_H: i32 = LINE_H + 3;

/// Centre the dialog on a w×h picture. Rows that do not fit scroll with
/// the selection, or, with nothing selected, go into columns.
pub fn place(v: &View, w: i32, h: i32) -> Placed {
    let n = v.rows.len() as i32;
    let notes_h = if v.notes.is_empty() { 0 } else { 3 + v.notes.len() as i32 * LINE_H };
    let room = ((h - 8 - 2 * PAD - TITLE_H - notes_h) / LINE_H).max(1);
    let (cols, per_col, first, shown) = if v.sel.is_some() || n <= room {
        let shown = n.min(room);
        let sel = v.sel.unwrap_or(0) as i32;
        (1, shown, (sel - shown / 2).clamp(0, n - shown), shown)
    } else {
        let cols = (n + room - 1) / room;
        (cols, (n + cols - 1) / cols, 0, n)
    };
    let col_w = v.rows.iter().map(|r| text_width(&r.text) + if r.colour.is_some() { CHAR_W + SWATCH_W } else { 0 }).max().unwrap_or(0);
    let notes_w = v.notes.iter().map(|s| text_width(s)).max().unwrap_or(0);
    let inner_w = (cols * (col_w + 4) + (cols - 1) * GAP).max(text_width(&v.title)).max(notes_w);
    let pw = (inner_w + 2 * PAD).min(w);
    let ph = (2 * PAD + TITLE_H + per_col * LINE_H + notes_h).min(h);
    let panel = Rect { x: (w - pw) / 2, y: (h - ph) / 2, w: pw, h: ph };
    let rows = (0..shown)
        .map(|k| {
            let (c, r) = (k / per_col, k % per_col);
            let rect = Rect { x: panel.x + PAD + c * (col_w + 4 + GAP), y: panel.y + PAD + TITLE_H + r * LINE_H, w: col_w + 4, h: LINE_H };
            ((first + k) as usize, rect)
        })
        .collect();
    Placed { panel, rows }
}

/// Draw the dialog: a darkened panel, the title, the rows with the
/// selected one inverted, and the notes.
pub fn draw(f: &mut Frame, v: &View, p: &Placed) {
    let r = p.panel;
    darken(f, r.x, r.y, r.w, r.h);
    darken(f, r.x, r.y, r.w, r.h);
    outline(f, r.x, r.y, r.w, r.h, GREY);
    text(f, r.x + PAD, r.y + PAD, &v.title, GOLD);
    for &(i, rr) in &p.rows {
        let row = &v.rows[i];
        let on = v.sel == Some(i);
        if on {
            fill(f, rr.x, rr.y, rr.w, rr.h, GOLD);
        }
        text(f, rr.x + 2, rr.y + 1, &row.text, if on { BLACK } else { WHITE });
        if let Some(c) = row.colour {
            let x = rr.x + 2 + text_width(&row.text) + CHAR_W;
            fill(f, x, rr.y + 1, SWATCH_W, CHAR_H - 1, c);
            outline(f, x, rr.y + 1, SWATCH_W, CHAR_H - 1, BLACK);
        }
    }
    let y = r.y + r.h - PAD - v.notes.len() as i32 * LINE_H + 1;
    for (k, s) in v.notes.iter().enumerate() {
        text(f, r.x + PAD, y + k as i32 * LINE_H, s, GREY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::PRESETS;

    fn press(d: &mut Dialog, k: Key) -> Act {
        d.key(k, Mods::default())
    }

    fn typ(d: &mut Dialog, s: &str) {
        for c in s.chars() {
            press(d, Key::Char(c));
        }
    }

    fn name_of(d: &Dialog) -> (String, bool) {
        let Dialog::Name { text, selected, .. } = d else { panic!("{d:?}") };
        (text.clone(), *selected)
    }

    #[test]
    fn typing_replaces_the_suggested_name() {
        let mut d = Dialog::Name { text: "classic".into(), then: Some(Pending::Quit), selected: true };
        typ(&mut d, " 한");
        assert_eq!(name_of(&d), ("classic".into(), true));
        typ(&mut d, "box-1");
        assert_eq!(name_of(&d), ("box-1".into(), false));
        press(&mut d, Key::Backspace);
        typ(&mut d, "_2");
        assert_eq!(name_of(&d).0, "box-_2");
        d.key(Key::Char('s'), Mods { shift: false, ctrl: true });
        assert_eq!(name_of(&d).0, "box-_2");
        typ(&mut d, &"x".repeat(40));
        assert_eq!(name_of(&d).0.len(), MAX_NAME);
        assert_eq!(
            press(&mut d, Key::Enter),
            Act::SaveAs { name: format!("box-_2{}", "x".repeat(26)), then: Some(Pending::Quit), overwrite: false }
        );
        // Backspace on the suggestion clears it, and Enter needs a name.
        let mut d = Dialog::Name { text: "t".into(), then: None, selected: true };
        press(&mut d, Key::Backspace);
        assert_eq!(name_of(&d), (String::new(), false));
        assert_eq!(press(&mut d, Key::Enter), Act::None);
        assert_eq!(press(&mut d, Key::Esc), Act::Close);
    }

    #[test]
    fn settings_keys_stay_in_range() {
        let mut d = Dialog::Settings { name: "m".into(), width: 24, depth: 24, floor: [14, 15], field: 0, new_map: false };
        typ(&mut d, "y z");
        press(&mut d, Key::Up);
        press(&mut d, Key::Down);
        for _ in 0..3 {
            d.key(Key::Left, Mods { shift: true, ctrl: false });
        }
        typ(&mut d, "9");
        press(&mut d, Key::Down);
        for _ in 0..50 {
            press(&mut d, Key::Right);
        }
        press(&mut d, Key::Down);
        for _ in 0..3 {
            press(&mut d, Key::Right);
        }
        for _ in 0..9 {
            press(&mut d, Key::Down);
        }
        press(&mut d, Key::Left);
        assert_eq!(d, Dialog::Settings { name: "myz".into(), width: 8, depth: 64, floor: [1, 14], field: 4, new_map: false });
        assert_eq!(
            press(&mut d, Key::Enter),
            Act::Apply { name: "myz".into(), width: 8, depth: 64, floor: [1, 14], new_map: false }
        );
        assert_eq!(d.click_row(1), Act::None);
        let Dialog::Settings { field, .. } = d else { panic!() };
        assert_eq!(field, 1);
        let mut d = Dialog::Settings { name: String::new(), width: 24, depth: 24, floor: [0, 0], field: 0, new_map: true };
        assert_eq!(press(&mut d, Key::Enter), Act::None);
        assert_eq!(press(&mut d, Key::Esc), Act::Close);
    }

    #[test]
    fn open_selection_stays_in_the_list() {
        let items = vec![OpenItem::NewMap, OpenItem::Sample("maze"), OpenItem::Saved("a".into())];
        let mut d = Dialog::Open { items: items.clone(), sel: 0 };
        press(&mut d, Key::Up);
        d.wheel(3);
        assert_eq!(d, Dialog::Open { items: items.clone(), sel: 0 });
        d.wheel(-10);
        press(&mut d, Key::Down);
        assert_eq!(d, Dialog::Open { items: items.clone(), sel: 2 });
        press(&mut d, Key::Up);
        assert_eq!(press(&mut d, Key::Enter), Act::Choose(OpenItem::Sample("maze")));
        assert_eq!(d.click_row(2), Act::Choose(OpenItem::Saved("a".into())));
        assert_eq!(d.click_row(9), Act::None);
        assert_eq!(press(&mut d, Key::Esc), Act::Close);
    }

    #[test]
    fn questions_take_y_n_and_esc() {
        let mut d = Dialog::Confirm { text: "save?".into(), then: Pending::Quit };
        assert_eq!(press(&mut d, Key::Char('x')), Act::None);
        assert_eq!(press(&mut d, Key::Char('Y')), Act::SaveFirst(Pending::Quit));
        assert_eq!(press(&mut d, Key::Char('n')), Act::Proceed(Pending::Quit));
        assert_eq!(press(&mut d, Key::Esc), Act::Close);
        let mut d = Dialog::Overwrite { name: "a".into(), then: Some(Pending::Quit) };
        assert_eq!(press(&mut d, Key::Char('y')), Act::SaveAs { name: "a".into(), then: Some(Pending::Quit), overwrite: true });
        let mut d = Dialog::Overwrite { name: "a".into(), then: Some(Pending::Quit) };
        assert_eq!(press(&mut d, Key::Char('n')), Act::None);
        assert_eq!(d, Dialog::Name { text: "a".into(), then: Some(Pending::Quit), selected: true });
        assert_eq!(Dialog::Help.key(Key::Char('q'), Mods::default()), Act::Close);
    }

    #[test]
    fn skipped_lines_are_listed() {
        let w = |line: usize| Warning { line, text: "x".into() };
        assert_eq!(skipped_note(&[]), "");
        assert_eq!(skipped_note(&[w(0)]), "");
        assert_eq!(skipped_note(&[w(0), w(3), w(3)]), ", skipped lines 3");
        assert_eq!(skipped_note(&[w(4), w(7)]), ", skipped lines 4, 7");
        assert_eq!(skipped_note(&(1..=9).map(w).collect::<Vec<_>>()), ", skipped lines 1, 2, 3, 4, 5...");
    }

    #[test]
    fn help_lists_quit_only_where_it_works() {
        let (pi, web) = (help_rows(true), help_rows(false));
        assert_eq!(pi.len(), web.len() + 1);
        assert!(pi.iter().any(|r| r.starts_with("Q ")) && !web.iter().any(|r| r.starts_with("Q ")));
        for key in ["Tab", "Ctrl+Z", "Ctrl+S", "Ctrl+O", "Ctrl+E", "Ctrl+I", "H F1", "Esc", "wheel"] {
            assert!(pi.iter().any(|r| r.starts_with(key)), "{key}");
        }
    }

    #[test]
    fn every_dialog_fits_every_preset() {
        let saved: Vec<OpenItem> = (0..40).map(|i| OpenItem::Saved(format!("{i:0>32}"))).collect();
        let mut items = vec![OpenItem::NewMap, OpenItem::Sample("playground")];
        items.extend(saved);
        let long = "a".repeat(MAX_NAME);
        let dialogs = [
            Dialog::Help,
            Dialog::Open { items: items.clone(), sel: 0 },
            Dialog::Open { items: items.clone(), sel: 20 },
            Dialog::Open { items, sel: 41 },
            Dialog::Name { text: long.clone(), then: None, selected: false },
            Dialog::Settings { name: long.clone(), width: 64, depth: 64, floor: [14, 15], field: 3, new_map: true },
            Dialog::Confirm { text: format!("save changes to {long}?"), then: Pending::Quit },
            Dialog::Overwrite { name: long, then: None },
        ];
        for (w, h, _) in PRESETS {
            let (w, h) = (w as i32, h as i32);
            for d in &dialogs {
                for can_quit in [true, false] {
                    let v = d.view(&DEFAULT_PALETTE, can_quit).unwrap();
                    let p = place(&v, w, h);
                    let r = p.panel;
                    assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h, "{w}x{h} {d:?}: {r:?}");
                    let need = |s: &str| text_width(s) + 2 * CHAR_W;
                    assert!(need(&v.title) <= r.w && v.notes.iter().all(|n| need(n) <= r.w), "{w}x{h}: {v:?}");
                    let mut shown: Vec<usize> = p.rows.iter().map(|&(i, _)| i).collect();
                    for &(i, row) in &p.rows {
                        assert!(row.x >= r.x && row.y >= r.y && row.x + row.w <= r.x + r.w && row.y + row.h <= r.y + r.h, "{w}x{h}: {row:?} in {r:?}");
                        assert!(text_width(&v.rows[i].text) + 4 <= row.w);
                    }
                    if let Some(s) = v.sel {
                        assert!(shown.contains(&s), "{w}x{h}: row {s} is not shown");
                    } else {
                        shown.sort();
                        assert_eq!(shown, (0..v.rows.len()).collect::<Vec<_>>(), "{w}x{h}: {d:?}");
                    }
                }
            }
            assert_eq!(Dialog::None.view(&DEFAULT_PALETTE, true), None);
        }
    }

    #[test]
    fn draw_inverts_the_selected_row() {
        let mut f = Frame::new(320, 200, crate::render::PixelFormat::XRGB);
        let d = Dialog::Open { items: vec![OpenItem::NewMap, OpenItem::Sample("maze")], sel: 1 };
        let v = d.view(&DEFAULT_PALETTE, true).unwrap();
        let p = place(&v, 320, 200);
        draw(&mut f, &v, &p);
        let gold = f.format.pack8(GOLD);
        let at = |r: Rect| f.px[(r.y as usize) * 320 + r.x as usize];
        let (r0, r1) = (p.rows[0].1, p.rows[1].1);
        assert_ne!(at(r0), gold);
        assert_eq!(at(r1), gold);
    }
}
