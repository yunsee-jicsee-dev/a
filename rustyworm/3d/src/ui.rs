//! Where things go on the screen: the 3D view, the palette bar of build
//! mode and the stats panel of watch mode. Units are render pixels.

use crate::app::Mode;
use crate::font::{text_width, CHAR_W};

/// The top line.
pub const TOP_H: i32 = 12;
/// A colour swatch is this many pixels square.
pub const SWATCH: i32 = 12;
const SWATCH_ROW_H: i32 = 14;
const TOOL_ROW_H: i32 = 12;
/// Build mode's bottom bar: the swatch row, then the tool row.
pub const BAR_H: i32 = SWATCH_ROW_H + TOOL_ROW_H;
/// Watch mode's bottom hint line.
pub const HINT_H: i32 = 12;
/// Watch mode's stats panel, at most half the picture.
pub const PANEL_W: i32 = 23 * CHAR_W;
pub const TOOL_LABELS: [&str; 3] = ["BLOCK", "FOOD", "START"];
pub const HEIGHT_LABEL: &str = "height";

/// The colours of the panels' text and frames.
pub const WHITE: [u8; 3] = [236, 236, 236];
pub const GREY: [u8; 3] = [160, 164, 172];
pub const GOLD: [u8; 3] = [255, 208, 80];
pub const BLACK: [u8; 3] = [16, 16, 20];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// Whether the pixel (x, y) is inside; the right and bottom edges are
    /// outside.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

pub struct Layout {
    /// The part of the picture the map is framed in, between the bars.
    pub view: Rect,
    pub swatches: [Rect; 16],
    pub tools: [Rect; 3],
    pub height_down: Rect,
    pub height_up: Rect,
    pub panel: Option<Rect>,
}

/// Build mode: a top line and two bottom rows (the 16 colours, then the
/// tools and the height). Watch mode: a top line, a stats panel on the
/// right and a hint line at the bottom; the bar's rects are empty.
pub fn layout(w: i32, h: i32, mode: Mode) -> Layout {
    let none = Rect::default();
    match mode {
        Mode::Build => {
            let bar = h - BAR_H;
            let swatches = std::array::from_fn(|i| Rect { x: 3 + i as i32 * (SWATCH + 1), y: bar + 1, w: SWATCH, h: SWATCH });
            let row = bar + SWATCH_ROW_H;
            let mut x = 3;
            let tools = std::array::from_fn(|i| {
                let r = Rect { x, y: row, w: text_width(TOOL_LABELS[i]) + 4, h: TOOL_ROW_H - 1 };
                x += r.w + 3;
                r
            });
            // "height", then [-] N [+].
            let down_x = x + CHAR_W + text_width(HEIGHT_LABEL) + 3;
            let height_down = Rect { x: down_x, y: row, w: CHAR_W + 4, h: TOOL_ROW_H - 1 };
            let height_up = Rect { x: down_x + height_down.w + CHAR_W + 4, ..height_down };
            Layout {
                view: Rect { x: 0, y: TOP_H, w, h: h - TOP_H - BAR_H },
                swatches,
                tools,
                height_down,
                height_up,
                panel: None,
            }
        }
        Mode::Watch => {
            let pw = PANEL_W.min(w / 2);
            Layout {
                view: Rect { x: 0, y: TOP_H, w: w - pw, h: h - TOP_H - HINT_H },
                swatches: [none; 16],
                tools: [none; 3],
                height_down: none,
                height_up: none,
                panel: Some(Rect { x: w - pw, y: 0, w: pw, h: h - HINT_H }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_takes_left_and_top_edges_only() {
        let r = Rect { x: 2, y: 3, w: 4, h: 5 };
        assert!(r.contains(2, 3) && r.contains(5, 7));
        assert!(!r.contains(6, 3) && !r.contains(2, 8) && !r.contains(1, 3) && !r.contains(2, 2));
        assert!(!Rect::default().contains(0, 0));
    }
}
