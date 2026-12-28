//! `OpenHarmony` platform hooks: safe-area/keyboard insets and clipboard fallback.

use std::sync::Mutex;

use winit::platform::ohos::WindowExtOpenHarmony;
use winit::platform::ohos::ability::{AvoidAreaType, Rect};
use winit::window::Window;

static CLIPBOARD: Mutex<Option<String>> = Mutex::new(None);

mod file_dialog;
pub(crate) use file_dialog::show_file_dialog;

pub(crate) fn clipboard_text() -> Option<String> {
    CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn set_clipboard_text(text: &str) {
    *CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_owned());
}

/// Insets covered by system bars, cutouts, navigation indicator and keyboard that actually overlap
/// the `XComponent` surface, in physical pixels: `[left, top, right, bottom]`.
pub(crate) fn insets(window: &Window) -> Option<[i64; 4]> {
    let surface = window.content_rect();
    if surface.width <= 0 || surface.height <= 0 {
        return None;
    }
    let app = window.openharmony_app();
    let window_id = u64::from(window.id()) as i64;
    let mut sides = [0_i64; 4];
    for kind in [
        AvoidAreaType::System,
        AvoidAreaType::Cutout,
        AvoidAreaType::NavigationIndicator,
        AvoidAreaType::Keyboard,
    ] {
        let Some(area) = app.avoid_area_for(window_id, kind) else {
            continue;
        };
        if !area.visible {
            continue;
        }
        accumulate_rect(&mut sides, surface, area.left_rect);
        accumulate_rect(&mut sides, surface, area.top_rect);
        accumulate_rect(&mut sides, surface, area.right_rect);
        accumulate_rect(&mut sides, surface, area.bottom_rect);
    }
    Some(sides)
}

fn accumulate_rect(sides: &mut [i64; 4], surface: Rect, avoid: Rect) {
    if avoid.width <= 0 || avoid.height <= 0 {
        return;
    }
    let (left, right) = edge_insets(surface.left, surface.width, avoid.left, avoid.width);
    let (top, bottom) = edge_insets(surface.top, surface.height, avoid.top, avoid.height);
    // Only apply insets along the edge where the avoid rect actually spans the surface,
    // avoiding treating a full-width top bar as a full-width horizontal inset.
    let horizontal_overlap = i64::from(avoid.left)
        < i64::from(surface.left) + i64::from(surface.width)
        && i64::from(avoid.left) + i64::from(avoid.width) > i64::from(surface.left);
    let vertical_overlap = i64::from(avoid.top)
        < i64::from(surface.top) + i64::from(surface.height)
        && i64::from(avoid.top) + i64::from(avoid.height) > i64::from(surface.top);
    if !horizontal_overlap || !vertical_overlap {
        return;
    }
    if avoid.width >= avoid.height {
        sides[1] = sides[1].max(top);
        sides[3] = sides[3].max(bottom);
    } else {
        sides[0] = sides[0].max(left);
        sides[2] = sides[2].max(right);
    }
}

fn edge_insets(
    surface_start: i32,
    surface_len: i32,
    avoid_start: i32,
    avoid_len: i32,
) -> (i64, i64) {
    if surface_len <= 0 || avoid_len <= 0 {
        return (0, 0);
    }
    let start = i64::from(surface_start);
    let len = i64::from(surface_len);
    let end = start + len;
    let avoid_start = i64::from(avoid_start);
    let avoid_end = avoid_start + i64::from(avoid_len);
    let near = if avoid_start <= start {
        (avoid_end - start).clamp(0, len)
    } else {
        0
    };
    let far = if avoid_end >= end {
        (end - avoid_start).clamp(0, len)
    } else {
        0
    };
    (near, far)
}
