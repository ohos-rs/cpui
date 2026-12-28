//! Shared setup for the integration tests, which drive apps with `cpui-test`.

use cpui::{App, Rect};
use cpui_test::{Harness, Setup};

/// The vertical span of the active-row highlight drawn at `x` between `top` and `bottom`.
pub fn highlight(harness: &Harness<impl App>, x: f32, top: f32, bottom: f32) -> Option<(f32, f32)> {
    let image = harness.snapshot();
    let width = image.width as usize;
    let ys: Vec<usize> = (top.ceil() as usize..bottom.floor() as usize)
        .filter(|&y| image.pixels[y * width + x as usize] & 0x00ff_ffff == 0x00f4_f4f5)
        .collect();
    ys.first().zip(ys.last()).map(|(&a, &b)| (a as f32, (b + 1) as f32))
}

/// The vertical span of `rect`, as [`highlight`] reports one.
pub fn row_span(rect: Rect) -> Option<(f32, f32)> {
    Some((rect.y, rect.bottom()))
}

/// Runs `app` in a 400 × 300 window, the size most of these tests are written for.
pub fn window<A: App>(app: A) -> Harness<A> {
    sized(app, 400.0, 300.0)
}

/// Runs `app` in a window of `width` × `height` logical pixels.
pub fn sized<A: App>(app: A, width: f32, height: f32) -> Harness<A> {
    Harness::with(Setup::new().size(width, height), app)
}

/// The middle of `r`.
pub fn rect_center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}
