//! The damaged region: up to six rectangles in physical pixels, without allocating.
//!
//! Overlapping rectangles merge (or trim L-shaped intersections when a bounding box would waste
//! substantial area), and extra ones join where area grows least. Nothing is lost, but the region
//! may exceed the true union.

use crate::draw::canvas::IRect;

/// Most rectangles a region holds.
pub(crate) const MAX: usize = 6;

/// Wasted pixels above which an L-shaped overlap between a wide/tall strip and a perpendicular
/// rect (such as an exposed scroll strip meeting a scrollbar thumb) is trimmed instead of united
/// into a bounding box.
const TRIM_WASTE: i64 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    rects: [IRect; MAX],
    count: usize,
}

impl Region {
    pub(crate) const EMPTY: Region = Region {
        rects: [IRect {
            x0: 0,
            y0: 0,
            x1: 0,
            y1: 0,
        }; MAX],
        count: 0,
    };

    pub(crate) fn add(&mut self, rect: IRect) {
        if rect.is_empty() {
            return;
        }
        // Trim giant L-shaped intersections (e.g. a full-width exposed scroll strip overlapping
        // the end of a tall narrow scrollbar thumb) into disjoint pieces before falling back to
        // bounding-box merging.
        if self.count < MAX {
            for i in 0..self.count {
                let a = self.rects[i];
                let ov = a.intersect(rect);
                if ov.is_empty() {
                    continue;
                }
                let waste = area(a.union(rect)) - (area(a) + area(rect) - area(ov));
                if waste < TRIM_WASTE {
                    continue;
                }
                if let Some((p1, p2)) = subtract_spanning(rect, a) {
                    let needed = usize::from(!p1.is_empty()) + usize::from(!p2.is_empty());
                    if self.count + needed <= MAX {
                        self.add(p1);
                        self.add(p2);
                        return;
                    }
                }
                if let Some((p1, p2)) = subtract_spanning(a, rect) {
                    let needed = usize::from(!p1.is_empty()) + usize::from(!p2.is_empty());
                    if self.count + needed <= MAX {
                        self.remove(i);
                        self.add(rect);
                        self.add(p1);
                        self.add(p2);
                        return;
                    }
                }
            }
        }
        // Merge overlapping rects and exact-edge-adjacent rects (zero extra area), so no pixel is
        // drawn twice and consecutive scrolled strips coalesce into one paint pass.
        let mut merged = rect;
        let merges = |a: IRect, b: IRect| {
            !a.intersect(b).is_empty()
                || (a.x0 == b.x0 && a.x1 == b.x1 && (a.y1 == b.y0 || b.y1 == a.y0))
                || (a.y0 == b.y0 && a.y1 == b.y1 && (a.x1 == b.x0 || b.x1 == a.x0))
        };
        while let Some(i) = (0..self.count).find(|&i| merges(self.rects[i], merged)) {
            merged = self.rects[i].union(merged);
            self.remove(i);
        }
        if self.count < MAX {
            self.rects[self.count] = merged;
            self.count += 1;
            return;
        }
        let grow = |r: IRect| area(r.union(merged)) - area(r);
        let best = (0..self.count).min_by_key(|&i| grow(self.rects[i])).unwrap_or(0);
        let combined = self.rects[best].union(merged);
        self.remove(best);
        self.add(combined);
    }

    pub(crate) fn merge(&mut self, other: &Region) {
        for &r in other.iter() {
            self.add(r);
        }
    }

    /// Disjoint rectangles.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &IRect> {
        self.rects[..self.count].iter()
    }

    /// Total area in pixels.
    pub(crate) fn area(&self) -> i64 {
        self.iter().map(|&r| area(r)).sum()
    }

    fn remove(&mut self, i: usize) {
        self.rects.copy_within(i + 1..self.count, i);
        self.count -= 1;
    }
}

/// If `cutter` spans `victim`'s full width or full height, returns the 0–2 disjoint rectangles
/// covering `victim \ cutter`.
fn subtract_spanning(victim: IRect, cutter: IRect) -> Option<(IRect, IRect)> {
    if cutter.x0 <= victim.x0 && cutter.x1 >= victim.x1 {
        let top = IRect {
            x0: victim.x0,
            y0: victim.y0,
            x1: victim.x1,
            y1: cutter.y0.min(victim.y1),
        };
        let bottom = IRect {
            x0: victim.x0,
            y0: cutter.y1.max(victim.y0),
            x1: victim.x1,
            y1: victim.y1,
        };
        return Some((top, bottom));
    }
    if cutter.y0 <= victim.y0 && cutter.y1 >= victim.y1 {
        let left = IRect {
            x0: victim.x0,
            y0: victim.y0,
            x1: cutter.x0.min(victim.x1),
            y1: victim.y1,
        };
        let right = IRect {
            x0: cutter.x1.max(victim.x0),
            y0: victim.y0,
            x1: victim.x1,
            y1: victim.y1,
        };
        return Some((left, right));
    }
    None
}

fn area(r: IRect) -> i64 {
    r.pixels() as i64
}

#[cfg(test)]
mod tests;
