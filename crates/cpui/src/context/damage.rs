//! Render hints and partial redraw: finds changed areas by comparing node paint between frames.

use std::hash::{Hash, Hasher};

use cpui_render::{Color, Font, Rect, Renderer};

use super::Context;
use crate::element::{Cmd, Content};
use crate::id::{FxHasher, Id};
use crate::layout::NONE;
use crate::style::Direction;

/// Maximum number of base rects.
const BASE_LIMIT: usize = 256;

#[derive(Clone, Copy)]
pub(super) struct PaintEntry {
    ink: Rect,
    full: Rect,
    /// Hash of node dimensions, style, opacity, `based` flag and content (position-independent).
    content_hash: u64,
    /// Full hash including `ink` and `full` position.
    exact_hash: u64,
    /// Direct parent node index (`NONE` for root).
    parent: u32,
    /// Whether the node is pinned to its parent (e.g. a scrollbar thumb).
    pinned: bool,
}

#[derive(Clone, Copy)]
pub(super) struct PaintedScroll {
    id: Id,
    node: u32,
    end: u32,
    rect: Rect,
    clip: Rect,
    scroll: f32,
    horizontal: bool,
    style_hash: u64,
}

struct ScrollBlit {
    cur_start: usize,
    cur_end: usize,
    prev_start: usize,
    prev_end: usize,
    clip: Rect,
    blit_rect: Rect,
    dx_px: i32,
    dy_px: i32,
    dx_log: f32,
    dy_log: f32,
}

impl Context {
    /// Declares areas needing no background fill: large opaque canvases and base rects.
    pub(super) fn declare_hints(&mut self, renderer: &mut Renderer) {
        let n = self.tree.nodes.len();
        self.base.clear();
        self.based.clear();
        self.chain.clear();
        let mut base_area = 0.0;
        let (w, h) = renderer.logical_size();
        let window = Rect::new(0.0, 0.0, w, h);
        for i in 0..n {
            let node = &self.tree.nodes[i];
            let style = &node.style;
            let plain = style.background.is_some_and(|c| c.a >= 1.0)
                && style.radius == 0.0
                && style.border.is_none()
                && style.outset() == 0.0
                && self.opacities[i] >= 1.0;
            let parent_ok = node.parent == NONE || self.chain[node.parent as usize];
            // Overlays draw last and cannot be a base.
            let ok = parent_ok && node.float.is_none() && (style.background.is_none() || plain);
            self.chain.push(ok);
            let take = ok && plain && i != 0;
            self.based.push(take);
            if take && let Some(color) = style.background {
                // Only the visible part in scroll areas.
                let rect = node.rect.intersect(self.clips[i]).intersect(window);
                if rect.w > 0.0 && rect.h > 0.0 {
                    self.base.push((rect, color));
                    base_area += rect.w * rect.h;
                }
            }
        }
        // Too many base rects cost more than drawing them one by one.
        if self.base.len() > BASE_LIMIT {
            self.base.clear();
            self.based.iter_mut().for_each(|b| *b = false);
            base_area = 0.0;
        }

        let cover = (self.opaque.iter())
            .map(|&i| self.clips[i as usize].intersect(self.tree.nodes[i as usize].rect))
            .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
        match cover {
            Some(rect) if rect.w * rect.h > base_area => {
                self.base.clear();
                self.based.iter_mut().for_each(|b| *b = false);
                renderer.cover_next_frame(rect);
            }
            _ => renderer.base_next_frame(&self.base),
        }
    }

    /// Declares old and new paint rects of changed nodes and returns the declared area. A theme or
    /// window size change redraws everything.
    pub(super) fn declare_damage(&mut self, renderer: &mut Renderer) -> f32 {
        self.paints.clear();
        for i in 0..self.tree.nodes.len() {
            let entry = self.paint_entry(i);
            self.paints.push(entry);
        }
        self.scroll_paints.clear();
        for &(id, node) in &self.scrollers {
            let n = &self.tree.nodes[node as usize];
            self.scroll_paints.push(PaintedScroll {
                id,
                node,
                end: n.end,
                rect: n.rect,
                clip: self.clips[node as usize],
                scroll: n.scroll,
                horizontal: n.style.direction == Direction::Row,
                style_hash: self.paints[node as usize].content_hash,
            });
        }
        let (w, h) = renderer.logical_size();
        if self.painted_with != Some((self.theme, (w, h))) {
            return w * h;
        }

        if let Some(blit) = self.detect_scroll_blit(renderer) {
            return self.declare_scrolled_damage(renderer, &blit);
        }

        let mut area = 0.0;
        let n = self.paints.len().max(self.painted.len());
        for i in 0..n {
            let (now, before) = (self.paints.get(i), self.painted.get(i));
            if let (Some(a), Some(b)) = (now, before)
                && a.exact_hash == b.exact_hash
            {
                continue;
            }
            // Count an unmoved rect once.
            let moved = before.filter(|b| now.is_none_or(|a| a.ink != b.ink));
            for entry in now.into_iter().chain(moved) {
                let rect = entry.ink;
                if rect.w > 0.0 && rect.h > 0.0 {
                    renderer.damage_next_frame(rect);
                    area += rect.w * rect.h;
                }
            }
        }
        if area == 0.0 {
            // Nothing changed: declare an empty area so only buffer rotation misses are redrawn.
            renderer.damage_next_frame(Rect::new(0.0, 0.0, 0.0, 0.0));
        }
        area
    }

    /// Detects whether a single scroll area can reuse most of the previous frame's pixels via an
    /// in-place blit instead of re-rasterizing the entire viewport.
    fn detect_scroll_blit(&self, renderer: &Renderer) -> Option<ScrollBlit> {
        if self.top_layer > 0 || renderer.wallpaper().is_some() || self.scale <= 0.0 {
            return None;
        }
        let scale = self.scale;
        let (win_w, win_h) = renderer.logical_size();
        let window = Rect::new(0.0, 0.0, win_w, win_h);

        let mut candidate: Option<(PaintedScroll, PaintedScroll)> = None;
        for &cur in &self.scroll_paints {
            let Some(&prev) = self.scroll_painted.iter().find(|p| p.id == cur.id) else {
                continue;
            };
            if (cur.scroll - prev.scroll).abs() <= 1e-4 {
                continue;
            }
            // Bail out if more than one scroll area scrolled in the same frame.
            if candidate.is_some() {
                return None;
            }
            candidate = Some((cur, prev));
        }
        let (cur, prev) = candidate?;
        if cur.horizontal != prev.horizontal
            || cur.rect != prev.rect
            || cur.clip != prev.clip
            || cur.style_hash != prev.style_hash
        {
            return None;
        }
        let scroller_idx = cur.node as usize;
        let scroller_end = cur.end as usize;
        let scroller = &self.tree.nodes[scroller_idx];
        // The scroll container itself must be translation-invariant (no fixed borders/corners/shadows).
        if !matches!(self.elements[scroller_idx], Content::Box)
            || scroller.style.radius != 0.0
            || scroller.style.border.is_some()
            || scroller.style.shadow.is_some()
            || scroller.style.ring.is_some()
            || self.opacities[scroller_idx] < 1.0
        {
            return None;
        }

        let clip = cur.clip.intersect(window);
        if clip.w <= 0.0 || clip.h <= 0.0 {
            return None;
        }
        // Use the interior physical-pixel rectangle so fractional clip edges never bleed outside.
        let x0 = (clip.x * scale).ceil();
        let y0 = (clip.y * scale).ceil();
        let x1 = (clip.right() * scale).floor();
        let y1 = (clip.bottom() * scale).floor();
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let blit_w_px = (x1 - x0) as i32;
        let blit_h_px = (y1 - y0) as i32;
        let blit_rect = Rect::new(x0 / scale, y0 / scale, (x1 - x0) / scale, (y1 - y0) / scale);

        let delta_log = prev.scroll - cur.scroll;
        let delta_px_f = delta_log * scale;
        let delta_px = delta_px_f.round() as i32;
        if delta_px == 0 || (delta_px_f - delta_px as f32).abs() > 1e-2 {
            return None;
        }
        let (dx_px, dy_px, dx_log, dy_log) = if cur.horizontal {
            if delta_px.unsigned_abs() >= blit_w_px as u32 {
                return None;
            }
            (delta_px, 0, delta_px as f32 / scale, 0.0)
        } else {
            if delta_px.unsigned_abs() >= blit_h_px as u32 {
                return None;
            }
            (0, delta_px, 0.0, delta_px as f32 / scale)
        };

        // Ensure nothing drawn after `scroller` overlaps `clip`.
        for j in scroller_end..self.tree.nodes.len() {
            if self.paint_reach(j).intersect(clip).area_positive() {
                return None;
            }
        }
        // If the scroller is not opaque itself, verify everything painted before it overlapping
        // `clip` is a uniform full-coverage ancestor background (no sibling content bleeding in).
        if !scroller.style.background.is_some_and(|c| c.a >= 1.0) {
            for k in 0..scroller_idx {
                if !self.paint_reach(k).intersect(clip).area_positive() {
                    continue;
                }
                let node = &self.tree.nodes[k];
                let covers = node.rect.x <= clip.x + 1e-3
                    && node.rect.y <= clip.y + 1e-3
                    && node.rect.right() >= clip.right() - 1e-3
                    && node.rect.bottom() >= clip.bottom() - 1e-3;
                let uniform = matches!(self.elements[k], Content::Box)
                    && node.style.radius == 0.0
                    && node.style.border.is_none()
                    && node.style.shadow.is_none()
                    && node.style.ring.is_none();
                if !(covers && uniform) {
                    return None;
                }
            }
        }

        Some(ScrollBlit {
            cur_start: scroller_idx,
            cur_end: scroller_end,
            prev_start: prev.node as usize,
            prev_end: prev.end as usize,
            clip,
            blit_rect,
            dx_px,
            dy_px,
            dx_log,
            dy_log,
        })
    }

    fn declare_scrolled_damage(&self, renderer: &mut Renderer, blit: &ScrollBlit) -> f32 {
        renderer.scroll_next_frame(blit.blit_rect, blit.dx_px, blit.dy_px);
        let mut area = 0.0;
        let mut add = |rect: Rect| {
            if rect.w > 0.0 && rect.h > 0.0 {
                renderer.damage_next_frame(rect);
                area += rect.w * rect.h;
            }
        };

        let b = blit.blit_rect;
        // Damage newly exposed strip(s) inside `blit_rect`.
        if blit.dy_log < 0.0 {
            let h = (-blit.dy_log).min(b.h);
            add(Rect::new(b.x, b.bottom() - h, b.w, h));
        } else if blit.dy_log > 0.0 {
            let h = blit.dy_log.min(b.h);
            add(Rect::new(b.x, b.y, b.w, h));
        }
        if blit.dx_log < 0.0 {
            let w = (-blit.dx_log).min(b.w);
            add(Rect::new(b.right() - w, b.y, w, b.h));
        } else if blit.dx_log > 0.0 {
            let w = blit.dx_log.min(b.w);
            add(Rect::new(b.x, b.y, w, b.h));
        }

        // Damage any fractional 1-pixel clip edge outside `blit_rect`.
        let c = blit.clip;
        if b.y > c.y {
            add(Rect::new(c.x, c.y, c.w, b.y - c.y));
        }
        if b.bottom() < c.bottom() {
            add(Rect::new(c.x, b.bottom(), c.w, c.bottom() - b.bottom()));
        }
        if b.x > c.x {
            add(Rect::new(c.x, c.y, b.x - c.x, c.h));
        }
        if b.right() < c.right() {
            add(Rect::new(b.right(), c.y, c.right() - b.right(), c.h));
        }

        let scale = self.scale;
        let same_px_shift = |old_v: f32, new_v: f32, delta_px: i32| -> bool {
            (old_v * scale).round() as i32 + delta_px == (new_v * scale).round() as i32
        };
        let shift_in_blit = |r: Rect| {
            Rect::new(r.x + blit.dx_log, r.y + blit.dy_log, r.w, r.h).intersect(blit.clip)
        };
        let is_pinned = |e: &PaintEntry, scroller: usize| e.pinned && e.parent == scroller as u32;
        let same_shifted = |a: &PaintEntry, prev: &PaintEntry| -> bool {
            !is_pinned(a, blit.cur_start)
                && !is_pinned(prev, blit.prev_start)
                && a.content_hash == prev.content_hash
                && same_px_shift(prev.full.x, a.full.x, blit.dx_px)
                && same_px_shift(prev.full.right(), a.full.right(), blit.dx_px)
                && same_px_shift(prev.full.y, a.full.y, blit.dy_px)
                && same_px_shift(prev.full.bottom(), a.full.bottom(), blit.dy_px)
                && same_px_shift(
                    prev.full.y + prev.full.h * 0.5,
                    a.full.y + a.full.h * 0.5,
                    blit.dy_px,
                )
        };
        // 1. Nodes outside the scroll container (before `start`, and after `end` aligned relative
        // to `cur_end` / `prev_end`).
        let mut compare_outside = |now: Option<&PaintEntry>, before: Option<&PaintEntry>| {
            if let (Some(a), Some(prev)) = (now, before) {
                if a.exact_hash == prev.exact_hash {
                    return;
                }
                add(a.ink);
                if a.ink != prev.ink {
                    add(prev.ink);
                }
            } else {
                if let Some(a) = now {
                    add(a.ink);
                }
                if let Some(prev) = before {
                    add(prev.ink);
                }
            }
        };
        let prefix = blit.cur_start.max(blit.prev_start);
        for i in 0..prefix {
            let now = (i < blit.cur_start).then(|| &self.paints[i]);
            let before = (i < blit.prev_start).then(|| &self.painted[i]);
            compare_outside(now, before);
        }
        let tail_cur = self.paints.len().saturating_sub(blit.cur_end);
        let tail_prev = self.painted.len().saturating_sub(blit.prev_end);
        for k in 0..tail_cur.max(tail_prev) {
            let now = (k < tail_cur).then(|| &self.paints[blit.cur_end + k]);
            let before = (k < tail_prev).then(|| &self.painted[blit.prev_end + k]);
            compare_outside(now, before);
        }

        // 2. Nodes inside the scroll container. Virtual lists and culled trees may drop/append
        // rows at the edges when crossing a row boundary, shifting every middle row by a constant
        // node-index delta; probe a few visible nodes to recover that delta in O(N).
        let cur_in = (blit.cur_start + 1)..blit.cur_end;
        let prev_in = (blit.prev_start + 1)..blit.prev_end;
        let default_shift = blit.prev_start as isize - blit.cur_start as isize;
        let mut inner_shift = default_shift;
        if !cur_in.is_empty() && !prev_in.is_empty() {
            let mut probes = [usize::MAX; 3];
            let mut probe_count = 0;
            for frac in [1usize, 2, 3] {
                let start = cur_in.start + cur_in.len() * frac / 4;
                if let Some(idx) = (start..cur_in.end).find(|&i| {
                    let e = &self.paints[i];
                    e.ink.area_positive() && !is_pinned(e, blit.cur_start)
                }) && !probes[..probe_count].contains(&idx)
                {
                    probes[probe_count] = idx;
                    probe_count += 1;
                }
            }
            let matched_default = probes[..probe_count].iter().any(|&p| {
                let j = p as isize + default_shift;
                j >= prev_in.start as isize
                    && (j as usize) < prev_in.end
                    && same_shifted(&self.paints[p], &self.painted[j as usize])
            });
            if !matched_default {
                'probe: for &p in &probes[..probe_count] {
                    let cur = &self.paints[p];
                    for j in prev_in.clone() {
                        if same_shifted(cur, &self.painted[j]) {
                            inner_shift = j as isize - p as isize;
                            break 'probe;
                        }
                    }
                }
            }
        }

        for i in cur_in.clone() {
            let a = &self.paints[i];
            let j_signed = i as isize + inner_shift;
            if j_signed >= prev_in.start as isize && (j_signed as usize) < prev_in.end {
                let prev = &self.painted[j_signed as usize];
                if same_shifted(a, prev) {
                    continue;
                }
                let old = shift_in_blit(prev.ink);
                if a.ink.area_positive()
                    && old.area_positive()
                    && a.ink.intersect(old).area_positive()
                {
                    add(rect_union(a.ink, old));
                } else {
                    add(a.ink);
                    add(old);
                }
            } else {
                add(a.ink);
            }
        }
        for j in prev_in {
            let i_signed = j as isize - inner_shift;
            if i_signed < cur_in.start as isize || (i_signed as usize) >= cur_in.end {
                add(shift_in_blit(self.painted[j].ink));
            }
        }
        area
    }

    /// Actual visual reach of node `i` (used to verify no siblings bleed into a scroll blit).
    fn paint_reach(&self, i: usize) -> Rect {
        let node = &self.tree.nodes[i];
        let text_pad = match self.elements[i] {
            Content::Text { .. } | Content::Input { .. } => 2.0,
            _ => 0.0,
        };
        let out = node.style.outset() + text_pad;
        let mut r = node.rect;
        if let Content::Text { .. } = self.elements[i] {
            (r.w, r.h) = (r.w.max(node.content.0), r.h.max(node.content.1));
        }
        let reach = Rect::new(r.x - out, r.y - out, r.w + 2.0 * out, r.h + 2.0 * out)
            .intersect(self.clips[i]);
        if reach.w > 0.0 && reach.h > 0.0 {
            reach
        } else {
            Rect::new(0.0, 0.0, 0.0, 0.0)
        }
    }

    /// Paint rect and hashes of a node (position-independent content hash + exact hash).
    fn paint_entry(&self, i: usize) -> PaintEntry {
        let node = &self.tree.nodes[i];
        let clip = self.clips[i];
        let style = &node.style;
        let draws_nothing = matches!(self.elements[i], Content::Box)
            && style.background.is_none()
            && style.border.is_none()
            && style.shadow.is_none()
            && style.ring.is_none();
        let ink = if draws_nothing {
            Rect::new(0.0, 0.0, 0.0, 0.0)
        } else {
            // Shadows and focus rings draw outside; 2 more pixels cover text antialiasing.
            let out = style.outset() + 2.0;
            let mut r = node.rect;
            // Squeezed text still draws all lines: size by content.
            if let Content::Text { .. } = self.elements[i] {
                (r.w, r.h) = (r.w.max(node.content.0), r.h.max(node.content.1));
            }
            let ink =
                Rect::new(r.x - out, r.y - out, r.w + 2.0 * out, r.h + 2.0 * out).intersect(clip);
            if ink.w > 0.0 && ink.h > 0.0 {
                ink
            } else {
                Rect::new(0.0, 0.0, 0.0, 0.0)
            }
        };
        let mut h = FxHasher(0);
        for v in [node.rect.w, node.rect.h, style.radius] {
            v.to_bits().hash(&mut h);
        }
        for e in [
            style.padding.left,
            style.padding.top,
            style.padding.right,
            style.padding.bottom,
        ] {
            e.to_bits().hash(&mut h);
        }
        hash_color(style.background, &mut h);
        for (width, color) in [style.border, style.ring].into_iter().flatten() {
            width.to_bits().hash(&mut h);
            hash_color(Some(color), &mut h);
        }
        if let Some(s) = style.shadow {
            (s.blur.to_bits(), s.offset.to_bits()).hash(&mut h);
            hash_color(Some(s.color), &mut h);
        }
        self.opacities[i].to_bits().hash(&mut h);
        self.based.get(i).hash(&mut h);
        let text = |r: &std::ops::Range<u32>| &self.strings[r.start as usize..r.end as usize];
        match &self.elements[i] {
            Content::Box => 0u8.hash(&mut h),
            Content::Text {
                text: t,
                font,
                color,
                lines,
                ellipsis,
                align,
                selection,
                ..
            } => {
                1u8.hash(&mut h);
                selection.hash(&mut h);
                text(t).hash(&mut h);
                hash_font(*font, &mut h);
                (ellipsis, *align as u8).hash(&mut h);
                for &(a, b) in &self.lines[lines.start as usize..lines.end as usize] {
                    (a - t.start, b - t.start).hash(&mut h);
                }
                hash_color(Some(*color), &mut h);
            }
            Content::Switch { on, hover, press } => {
                (6u8, on.to_bits(), hover.to_bits(), press.to_bits()).hash(&mut h);
            }
            Content::Input {
                text: t,
                preedit,
                preedit_cursor,
                caret,
                selection,
                lines,
                caret_at,
                scroll,
                advance,
                placeholder,
                focused,
                size,
            } => {
                2u8.hash(&mut h);
                (
                    text(t),
                    text(preedit),
                    preedit_cursor,
                    caret,
                    selection.clone(),
                )
                    .hash(&mut h);
                for &(a, b) in &self.input_lines[lines.start as usize..lines.end as usize] {
                    (a - t.start, b - t.start).hash(&mut h);
                }
                let floats = [caret_at.0, caret_at.1, scroll.0, scroll.1, *advance, *size];
                floats.map(f32::to_bits).hash(&mut h);
                (placeholder, focused).hash(&mut h);
            }
            Content::Check {
                checked,
                mixed,
                hover,
            } => {
                (3u8, checked.to_bits(), mixed.to_bits(), hover.to_bits()).hash(&mut h);
            }
            Content::Radio { on, hover } => (8u8, on.to_bits(), hover.to_bits()).hash(&mut h),
            Content::Drawing { cmds, .. } => {
                5u8.hash(&mut h);
                for cmd in &self.cmds[cmds.start as usize..cmds.end as usize] {
                    hash_cmd(cmd, &self.strings, &mut h);
                }
            }
            Content::Image(bitmap) => (7u8, bitmap.key(), bitmap.size()).hash(&mut h),
            Content::Custom { key, revision } => {
                (4u8, key).hash(&mut h);
                revision.unwrap_or(self.frames).hash(&mut h);
                revision.is_some().hash(&mut h);
            }
        }
        let content_hash = h.finish();
        for v in [ink.x, ink.y, ink.w, ink.h, node.rect.x, node.rect.y] {
            v.to_bits().hash(&mut h);
        }
        PaintEntry {
            ink,
            full: node.rect,
            content_hash,
            exact_hash: h.finish(),
            parent: node.parent,
            pinned: node.pin.is_some(),
        }
    }
}

trait RectExt {
    fn area_positive(self) -> bool;
}

impl RectExt for Rect {
    fn area_positive(self) -> bool {
        self.w > 0.0 && self.h > 0.0
    }
}

fn rect_union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let r = a.right().max(b.right());
    let bot = a.bottom().max(b.bottom());
    Rect::new(x, y, (r - x).max(0.0), (bot - y).max(0.0))
}

fn hash_color(color: Option<Color>, h: &mut FxHasher) {
    match color {
        Some(c) => [c.r, c.g, c.b, c.a].map(f32::to_bits).hash(h),
        None => 0u8.hash(h),
    }
}

fn hash_cmd(cmd: &Cmd, strings: &str, h: &mut FxHasher) {
    let bits = |v: &[f32], h: &mut FxHasher| v.iter().for_each(|f| f.to_bits().hash(h));
    match *cmd {
        Cmd::Rect {
            rect,
            color,
            radius,
        } => {
            0u8.hash(h);
            bits(&[rect.x, rect.y, rect.w, rect.h, radius], h);
            hash_color(Some(color), h);
        }
        Cmd::Line {
            from,
            to,
            width,
            color,
        } => {
            1u8.hash(h);
            bits(&[from.0, from.1, to.0, to.1, width], h);
            hash_color(Some(color), h);
        }
        Cmd::Circle {
            center,
            radius,
            width,
            color,
        } => {
            2u8.hash(h);
            bits(&[center.0, center.1, radius, width], h);
            hash_color(Some(color), h);
        }
        Cmd::Text {
            at,
            text,
            font,
            color,
        } => {
            3u8.hash(h);
            bits(&[at.0, at.1], h);
            hash_font(font, h);
            strings[text.0 as usize..text.1 as usize].hash(h);
            hash_color(Some(color), h);
        }
        Cmd::Icon { name, rect, color } => {
            4u8.hash(h);
            name.hash(h);
            bits(&[rect.x, rect.y, rect.w, rect.h], h);
            hash_color(Some(color), h);
        }
    }
}

fn hash_font(font: Font, h: &mut impl Hasher) {
    (font.kind, font.size.to_bits(), font.weight, font.italic).hash(h);
}
