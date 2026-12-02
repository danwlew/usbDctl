//! Arranging free elements: align, distribute, and snapping while dragging.

use usbdctl::config::Element;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AlignOp {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
}

/// Align `idx` elements to each other (to the canvas when only one is given).
pub fn align(els: &mut [Element], idx: &[usize], op: AlignOp, canvas: (f32, f32)) {
    let sel: Vec<usize> = idx.iter().copied().filter(|&i| i < els.len()).collect();
    if sel.is_empty() {
        return;
    }
    // Reference box: the selection's bounds, or the canvas for a single element.
    let (l, t, r, b) = if sel.len() == 1 {
        (0.0, 0.0, canvas.0, canvas.1)
    } else {
        bounds(els, &sel)
    };
    for &i in &sel {
        let e = &mut els[i];
        match op {
            AlignOp::Left => e.x = l,
            AlignOp::CenterX => e.x = ((l + r - e.w) / 2.0).round(),
            AlignOp::Right => e.x = r - e.w,
            AlignOp::Top => e.y = t,
            AlignOp::CenterY => e.y = ((t + b - e.h) / 2.0).round(),
            AlignOp::Bottom => e.y = b - e.h,
        }
    }
}

/// (left, top, right, bottom) of the selected elements.
pub fn bounds(els: &[Element], idx: &[usize]) -> (f32, f32, f32, f32) {
    idx.iter().filter_map(|&i| els.get(i)).fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |(l, t, r, b), e| {
        (l.min(e.x), t.min(e.y), r.max(e.x + e.w), b.max(e.y + e.h))
    })
}

/// Equal gaps between 3+ elements along one axis (outer ones stay put).
pub fn distribute(els: &mut [Element], idx: &[usize], horizontal: bool) {
    let mut sel: Vec<usize> = idx.iter().copied().filter(|&i| i < els.len()).collect();
    if sel.len() < 3 {
        return;
    }
    let pos = |e: &Element| if horizontal { e.x } else { e.y };
    let size = |e: &Element| if horizontal { e.w } else { e.h };
    sel.sort_by(|&a, &b| pos(&els[a]).total_cmp(&pos(&els[b])));
    let first = &els[sel[0]];
    let last = &els[*sel.last().unwrap()];
    let span = pos(last) + size(last) - pos(first);
    let total: f32 = sel.iter().map(|&i| size(&els[i])).sum();
    let gap = (span - total) / (sel.len() - 1) as f32;
    let mut cursor = pos(first);
    for &i in &sel {
        let e = &mut els[i];
        if horizontal {
            e.x = cursor.round();
            cursor += e.w + gap;
        } else {
            e.y = cursor.round();
            cursor += e.h + gap;
        }
    }
}

/// A guide line drawn while snapping: vertical at x, or horizontal at y.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    V(f32),
    H(f32),
}

/// What a dragged box snaps to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapOpts {
    /// Edges and centres of the other elements, the canvas edges and centre.
    pub elements: bool,
    /// Mirror positions of the other elements across the canvas centre lines
    /// (and the centre lines themselves).
    pub symmetry: bool,
}

/// Snap a moving box (x, y, w, h). Returns the corrected (x, y) and the guides
/// to draw; a symmetric match also returns the axis of symmetry.
pub fn snap(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    others: &[(f32, f32, f32, f32)],
    canvas: (f32, f32),
    threshold: f32,
    opts: SnapOpts,
) -> (f32, f32, Vec<Guide>) {
    let (cx, cy) = (canvas.0 / 2.0, canvas.1 / 2.0);
    // Targets per axis: (line, is a mirror target).
    let mut xs: Vec<(f32, bool)> = Vec::new();
    let mut ys: Vec<(f32, bool)> = Vec::new();
    if opts.elements {
        xs.extend([(0.0, false), (cx, false), (canvas.0, false)]);
        ys.extend([(0.0, false), (cy, false), (canvas.1, false)]);
        for &(ox, oy, ow, oh) in others {
            xs.extend([(ox, false), (ox + ow / 2.0, false), (ox + ow, false)]);
            ys.extend([(oy, false), (oy + oh / 2.0, false), (oy + oh, false)]);
        }
    }
    if opts.symmetry {
        xs.push((cx, false));
        ys.push((cy, false));
        for &(ox, oy, ow, oh) in others {
            // The other box mirrored across the centre lines.
            let (mx, my) = (canvas.0 - ox - ow, canvas.1 - oy - oh);
            xs.extend([(mx, true), (mx + ow / 2.0, true), (mx + ow, true)]);
            ys.extend([(my, true), (my + oh / 2.0, true), (my + oh, true)]);
        }
    }
    // Best target for any of the box's three lines on one axis: (shift, line, mirror).
    let best = |own: [f32; 3], targets: &[(f32, bool)]| -> Option<(f32, f32, bool)> {
        let mut found: Option<(f32, f32, bool)> = None;
        for o in own {
            for &(t, m) in targets {
                let d = t - o;
                if d.abs() <= threshold && found.is_none_or(|(s, _, _)| d.abs() < s.abs()) {
                    found = Some((d, t, m));
                }
            }
        }
        found
    };
    let mut guides = Vec::new();
    let (mut nx, mut ny) = (x, y);
    if let Some((d, line, mirror)) = best([x, x + w / 2.0, x + w], &xs) {
        nx = x + d;
        guides.push(Guide::V(line));
        if mirror {
            guides.push(Guide::V(cx));
        }
    }
    if let Some((d, line, mirror)) = best([y, y + h / 2.0, y + h], &ys) {
        ny = y + d;
        guides.push(Guide::H(line));
        if mirror {
            guides.push(Guide::H(cy));
        }
    }
    (nx.round(), ny.round(), guides)
}

/// Round `v` to the nearest multiple of `step` (step 0 = unchanged).
pub fn to_grid(v: f32, step: f32) -> f32 {
    if step <= 0.0 { v } else { (v / step).round() * step }
}

#[cfg(test)]
mod tests {
    use super::*;
    use usbdctl::config::ElementKind;

    fn el(x: f32, y: f32, w: f32, h: f32) -> Element {
        let mut e = Element::new(ElementKind::Rect, x, y);
        (e.w, e.h) = (w, h);
        e
    }

    #[test]
    fn aligns_to_selection_and_single_to_canvas() {
        let mut els = vec![el(10.0, 0.0, 50.0, 20.0), el(100.0, 40.0, 30.0, 20.0)];
        align(&mut els, &[0, 1], AlignOp::Right, (500.0, 200.0));
        assert_eq!((els[0].x, els[1].x), (80.0, 100.0));
        align(&mut els, &[0, 1], AlignOp::Top, (500.0, 200.0));
        assert_eq!((els[0].y, els[1].y), (0.0, 0.0));
        align(&mut els, &[1], AlignOp::CenterX, (500.0, 200.0));
        assert_eq!(els[1].x, 235.0);
    }

    #[test]
    fn grid_rounding() {
        assert_eq!(to_grid(57.0, 20.0), 60.0);
        assert_eq!(to_grid(49.0, 20.0), 40.0);
        assert_eq!(to_grid(13.0, 0.0), 13.0);
    }

    #[test]
    fn distributes_equal_gaps() {
        let mut els = vec![el(0.0, 0.0, 10.0, 10.0), el(15.0, 0.0, 20.0, 10.0), el(100.0, 0.0, 10.0, 10.0)];
        distribute(&mut els, &[2, 0, 1], true);
        // span 110, sizes 40 -> gap 35: 0..10, 45..65, 100..110
        assert_eq!((els[0].x, els[1].x, els[2].x), (0.0, 45.0, 100.0));
    }

    const ALL: SnapOpts = SnapOpts { elements: true, symmetry: true };
    const EDGES: SnapOpts = SnapOpts { elements: true, symmetry: false };

    #[test]
    fn snaps_to_mirror_position() {
        // Other box at x 100..150 on a 1000 px canvas: its mirror is 850..900.
        let others = [(100.0, 300.0, 50.0, 50.0)];
        let (x, _, g) = snap(853.0, 10.0, 50.0, 40.0, &others, (1000.0, 400.0), 6.0, ALL);
        assert_eq!(x, 850.0);
        assert!(g.contains(&Guide::V(850.0)) && g.contains(&Guide::V(500.0)), "mirror line + axis: {g:?}");
        // Without symmetry the mirror position is not a target.
        let (x, _, _) = snap(853.0, 10.0, 50.0, 40.0, &others, (1000.0, 400.0), 6.0, EDGES);
        assert_eq!(x, 853.0);
        // Symmetry alone still centres on the axes.
        let (x, y, _) = snap(478.0, 3.0, 40.0, 40.0, &[], (1000.0, 400.0), 6.0, SnapOpts { elements: false, symmetry: true });
        assert_eq!((x, y), (480.0, 3.0));
    }

    #[test]
    fn snaps_to_nearest_edge_or_centre() {
        let others = [(100.0, 100.0, 50.0, 50.0)];
        // Left edge 3 px from the other's right edge (150).
        let (x, y, g) = snap(153.0, 10.0, 40.0, 40.0, &others, (1000.0, 400.0), 6.0, EDGES);
        assert_eq!((x, y), (150.0, 10.0));
        assert_eq!(g, vec![Guide::V(150.0)]);
        // Centre near the canvas centre on both axes.
        let (x, y, g) = snap(478.0, 182.0, 40.0, 40.0, &others, (1000.0, 400.0), 6.0, EDGES);
        assert_eq!((x, y), (480.0, 180.0));
        assert_eq!(g.len(), 2);
        // Nothing close: unchanged.
        assert_eq!(snap(300.0, 300.0, 20.0, 20.0, &[], (1000.0, 400.0), 6.0, EDGES).2, vec![]);
    }
}
