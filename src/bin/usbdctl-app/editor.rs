//! Grid geometry of the preview (same math as `usbdctl::widgets::Renderer`)
//! and layout edits: moving, resizing, adding tiles.

use eframe::egui::{Pos2, Rect, pos2};
use usbdctl::config::{Kind, Page, Tile};

/// Grid of a page in canvas pixels.
pub struct Geometry {
    gap: i32,
    cell_w: i32,
    cell_h: i32,
    cols: u32,
    rows: u32,
}

impl Geometry {
    pub fn new(page: &Page, w: u32, h: u32) -> Self {
        let cols = page.cols.max(1);
        let rows = page.rows.max(1);
        let gap = (w.min(h) / 60).max(4) as i32;
        let cell_w = (w as i32 - gap * (cols as i32 + 1)) / cols as i32;
        let cell_h = (h as i32 - gap * (rows as i32 + 1)) / rows as i32;
        Self { gap, cell_w, cell_h, cols, rows }
    }

    /// Rectangle of a cell span in canvas pixels.
    pub fn span(&self, col: u32, row: u32, w: u32, h: u32) -> Rect {
        let (c, r, w, h) = (col as i32, row as i32, w.max(1) as i32, h.max(1) as i32);
        let x = self.gap + c * (self.cell_w + self.gap);
        let y = self.gap + r * (self.cell_h + self.gap);
        Rect::from_min_size(
            pos2(x as f32, y as f32),
            [(w * self.cell_w + (w - 1) * self.gap) as f32, (h * self.cell_h + (h - 1) * self.gap) as f32].into(),
        )
    }

    pub fn tile(&self, t: &Tile) -> Rect {
        self.span(t.col, t.row, t.w, t.h)
    }

    /// Cell under a canvas point, clamped to the grid.
    pub fn cell_at(&self, p: Pos2) -> (u32, u32) {
        let step_x = (self.cell_w + self.gap) as f32;
        let step_y = (self.cell_h + self.gap) as f32;
        let c = ((p.x - self.gap as f32 / 2.0) / step_x).floor().clamp(0.0, (self.cols - 1) as f32);
        let r = ((p.y - self.gap as f32 / 2.0) / step_y).floor().clamp(0.0, (self.rows - 1) as f32);
        (c as u32, r as u32)
    }
}

/// An in-progress drag in the preview.
#[derive(Clone, Copy)]
pub struct Drag {
    pub tile: usize,
    pub resize: bool,
    /// Cell where the drag started.
    pub from: (u32, u32),
    /// Tile rectangle (col, row, w, h) when the drag started.
    pub orig: (u32, u32, u32, u32),
}

impl Drag {
    /// Apply the drag with the pointer now over `cell`.
    pub fn apply(&self, page: &mut Page, cell: (u32, u32)) {
        let (cols, rows) = (page.cols, page.rows);
        let Some(t) = page.tiles.get_mut(self.tile) else { return };
        let (oc, or, ow, oh) = self.orig;
        if self.resize {
            t.w = (cell.0 as i64 - oc as i64 + 1).clamp(1, (cols - oc) as i64) as u32;
            t.h = (cell.1 as i64 - or as i64 + 1).clamp(1, (rows - or) as i64) as u32;
        } else {
            let dc = cell.0 as i64 - self.from.0 as i64;
            let dr = cell.1 as i64 - self.from.1 as i64;
            t.col = (oc as i64 + dc).clamp(0, (cols - ow) as i64) as u32;
            t.row = (or as i64 + dr).clamp(0, (rows - oh) as i64) as u32;
        }
    }
}

/// Topmost tile at `cell` (later tiles are drawn on top).
pub fn tile_at(page: &Page, cell: (u32, u32)) -> Option<usize> {
    page.tiles
        .iter()
        .enumerate()
        .rev()
        .find(|(_, t)| (t.col..t.col + t.w).contains(&cell.0) && (t.row..t.row + t.h).contains(&cell.1))
        .map(|(i, _)| i)
}

/// First cell no tile covers, row by row.
pub fn free_cell(page: &Page) -> Option<(u32, u32)> {
    (0..page.rows)
        .flat_map(|r| (0..page.cols).map(move |c| (c, r)))
        .find(|&cell| tile_at(page, cell).is_none())
}

/// Add a 1x1 tile in the first free cell; returns its index.
pub fn add_tile(page: &mut Page, kind: Kind) -> Option<usize> {
    let (c, r) = free_cell(page)?;
    page.tiles.push(Tile::new(kind, c, r, 1, 1));
    Some(page.tiles.len() - 1)
}

/// Change the grid size, pulling tiles back inside it.
pub fn resize_grid(page: &mut Page, cols: u32, rows: u32) {
    page.cols = cols.clamp(1, 12);
    page.rows = rows.clamp(1, 12);
    for t in &mut page.tiles {
        t.col = t.col.min(page.cols - 1);
        t.row = t.row.min(page.rows - 1);
        t.w = t.w.clamp(1, page.cols - t.col);
        t.h = t.h.clamp(1, page.rows - t.row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use usbdctl::config::Config;

    #[test]
    fn hit_testing_matches_layout() {
        let page = &Config::default_config().pages[0];
        let g = Geometry::new(page, 1920, 462);
        // Centre of every tile maps back to that tile.
        for (i, t) in page.tiles.iter().enumerate() {
            let c = g.tile(t).center();
            assert_eq!(tile_at(page, g.cell_at(c)), Some(i));
        }
    }

    #[test]
    fn drag_moves_and_resizes_within_grid() {
        let mut page = Config::default_config().pages[0].clone();
        // Memory at (1,0): drag it two cells right -> clamps to last column.
        let d = Drag { tile: 1, resize: false, from: (1, 0), orig: (1, 0, 1, 1) };
        d.apply(&mut page, (3, 0));
        assert_eq!((page.tiles[1].col, page.tiles[1].row), (3, 0));
        // Resize CPU (0,0,1,2) to 3 wide.
        let d = Drag { tile: 0, resize: true, from: (0, 1), orig: (0, 0, 1, 2) };
        d.apply(&mut page, (2, 1));
        assert_eq!((page.tiles[0].w, page.tiles[0].h), (3, 2));
    }

    #[test]
    fn grid_shrink_keeps_tiles_inside() {
        let mut page = Config::default_config().pages[0].clone();
        resize_grid(&mut page, 2, 1);
        for t in &page.tiles {
            assert!(t.col + t.w <= 2 && t.row + t.h <= 1);
        }
        assert!(free_cell(&page).is_none());
    }
}
