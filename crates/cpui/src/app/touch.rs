//! Touch gestures: finger events become taps, drag scrolls and long presses.

use std::time::Duration;

use crate::context::Context;
use crate::input::Input;
use crate::platform::Instant;

/// Movement in logical pixels beyond which a tap becomes a drag scroll.
const DRAG_SLOP: f32 = 8.0;

/// A press held this long is a secondary press, and its release is not a click.
const LONG_PRESS: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy)]
struct Finger {
    id: u64,
    start: (f32, f32),
    last: (f32, f32),
    since: Instant,
    dragging: bool,
    /// On a widget that handles drags: press arrives on touch down, with no scrolling or long
    /// press.
    grabbed: bool,
    /// Long press fired.
    held: bool,
    /// Touch down stopped an active fling: lifting without dragging is not a tap.
    caught: bool,
}

/// Only the first finger is tracked.
#[derive(Debug, Default)]
pub(super) struct Touch {
    finger: Option<Finger>,
}

impl Touch {
    pub(super) fn start(&mut self, id: u64, at: (f32, f32), now: Instant, ctx: &mut Context) {
        if self.finger.is_some() {
            return;
        }
        ctx.input.pointer = Some(at);
        let grabbed = ctx.pointer_grabbed();
        let caught = ctx.catch_fling();
        let input = &mut ctx.input;
        input.down = true;
        // Drag-grabbing widgets (sliders, scrollbar thumbs, selection handles) receive the press
        // on touch down; other widgets receive it on lift once a tap is distinguished from a
        // scroll drag or long press, so scrolling from an input never focuses it.
        if grabbed {
            input.pressed = true;
        }
        self.finger = Some(Finger {
            id,
            start: at,
            last: at,
            since: now,
            dragging: false,
            grabbed,
            held: false,
            caught,
        });
    }

    /// Beyond [`DRAG_SLOP`] the press is cancelled and movement scrolls.
    pub(super) fn moved(&mut self, id: u64, at: (f32, f32), input: &mut Input) {
        let Some(finger) = self.finger.as_mut().filter(|f| f.id == id) else {
            return;
        };
        let travelled = (at.0 - finger.start.0).hypot(at.1 - finger.start.1);
        if !finger.dragging && !finger.grabbed && !finger.held && travelled > DRAG_SLOP {
            finger.dragging = true;
            input.cancel = true;
        }
        if finger.dragging {
            input.scroll_x += finger.last.0 - at.0;
            input.scroll += finger.last.1 - at.1;
            input.touch_scroll = true;
        }
        finger.last = at;
        input.pointer = Some(at);
    }

    /// Handles lift and cancel. Returns whether this was the tracked finger.
    pub(super) fn end(
        &mut self,
        id: u64,
        at: (f32, f32),
        cancelled: bool,
        input: &mut Input,
    ) -> bool {
        let Some(finger) = self.finger.filter(|f| f.id == id) else {
            return false;
        };
        if cancelled || finger.dragging || finger.held || finger.caught {
            input.cancel = true;
        } else if !finger.grabbed {
            input.pressed = true;
        }
        (input.pointer, input.released, input.down) = (Some(at), true, false);
        self.finger = None;
        true
    }

    /// Returns `(true, None)` on a long press, else when to check again, if at all.
    pub(super) fn poll(&mut self, now: Instant, input: &mut Input) -> (bool, Option<Instant>) {
        let Some(finger) = self.finger.as_mut() else {
            return (false, None);
        };
        if finger.dragging || finger.grabbed || finger.held || finger.caught {
            return (false, None);
        }
        let due = finger.since + LONG_PRESS;
        if now < due {
            return (false, Some(due));
        }
        finger.held = true;
        (input.secondary, input.cancel) = (true, true);
        (true, None)
    }
}

#[cfg(test)]
mod tests;
