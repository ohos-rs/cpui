//! The caret of a text input: its blink while focus stays, and what the window's focus does to it.

use std::time::Duration;

use cpui::accesskit::Role;
use cpui::{App, Key, Rect, Style, TextSelection, Theme, Ui};
use cpui_test::Harness;

use crate::common::window;

/// How long the caret shows, and then hides, while the input keeps focus.
const BLINK: Duration = Duration::from_millis(530);

#[derive(Default)]
struct Form {
    value: String,
    input: Rect,
    selection: Option<TextSelection>,
}

impl App for Form {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).w(320)).children(|ui| {
            let input = ui.text_input(&mut self.value).response();
            self.input = input.rect();
            self.selection = ui.text_selection(&input);
        });
    }
}

/// Whether the accent caret is drawn along the input's middle line, borders excluded.
fn caret_shown(harness: &Harness<Form>) -> bool {
    let image = harness.snapshot();
    let accent = {
        let c = Theme::light().accent;
        let channel = |v: f32| (v * 255.0).round() as u32;
        (channel(c.r) << 16) | (channel(c.g) << 8) | channel(c.b)
    };
    let r = harness.app.input;
    let y = (r.y + r.h / 2.0) as usize;
    let row = &image.pixels[y * image.width as usize..][..image.width as usize];
    let (from, to) = ((r.x + 4.0) as usize, (r.right() - 4.0) as usize);
    (from..to).any(|x| row[x] & 0x00ff_ffff == accent)
}

/// Focused and at rest, with the caret showing from this moment.
fn focused(value: &str) -> Harness<Form> {
    let mut harness = window(Form {
        value: value.to_owned(),
        ..Form::default()
    });
    let at = harness.only(Role::TextInput).center();
    harness.click_at(at);
    assert!(
        caret_shown(&harness),
        "a pressed input shows its caret at once"
    );
    harness
}

#[test]
fn the_caret_shows_and_hides_in_turn_while_focus_stays() {
    let mut harness = focused("ab");
    harness.advance(BLINK - Duration::from_millis(100));
    assert!(caret_shown(&harness), "still in its shown half");
    harness.advance(Duration::from_millis(200));
    assert!(!caret_shown(&harness), "hidden in its hidden half");
    // The input asks for no other frame meanwhile: the next one is the change.
    assert!(
        !harness.output().repaint,
        "the caret alone does not ask for every frame"
    );
    harness.advance(BLINK - Duration::from_millis(100));
    assert!(caret_shown(&harness), "shown again after the hidden half");
}

#[test]
fn typing_and_moving_the_caret_show_it_at_once() {
    let mut harness = focused("ab");
    harness.advance(BLINK + Duration::from_millis(100));
    assert!(!caret_shown(&harness));
    harness.type_text("c");
    assert!(
        caret_shown(&harness),
        "typing shows it and restarts the half"
    );
    harness.advance(BLINK - Duration::from_millis(100));
    assert!(caret_shown(&harness));

    harness.advance(Duration::from_millis(200));
    assert!(!caret_shown(&harness));
    harness.key(Key::Left);
    assert!(
        caret_shown(&harness),
        "moving the caret shows it and restarts"
    );
    harness.advance(BLINK - Duration::from_millis(100));
    assert!(caret_shown(&harness));
}

#[test]
fn an_input_method_shows_the_caret_through_a_composition_and_after_it() {
    let mut harness = focused("ab");
    harness.advance(BLINK + Duration::from_millis(100));
    assert!(!caret_shown(&harness));
    harness.compose("ni");
    assert!(
        caret_shown(&harness),
        "a composition shows the caret at once"
    );
    harness.advance(BLINK * 3);
    assert!(caret_shown(&harness), "it keeps showing while composing");
    // Dropped without committing, the composition shows the caret from then on.
    harness.ctx.input.preedit.clear();
    harness.frame();
    assert!(caret_shown(&harness), "the caret shows at once as it ends");
    harness.advance(BLINK - Duration::from_millis(100));
    assert!(caret_shown(&harness));
    harness.advance(Duration::from_millis(200));
    assert!(!caret_shown(&harness), "and the blink goes on afterwards");
}

#[test]
fn a_window_that_loses_focus_shows_no_caret() {
    let mut harness = focused("ab");
    harness.ctx.set_window_focused(false);
    harness.frame();
    assert!(
        !caret_shown(&harness),
        "a window in the back shows no caret"
    );
    harness.advance(BLINK * 2);
    assert!(!caret_shown(&harness), "nor does it blink on");

    harness.ctx.set_window_focused(true);
    harness.frame();
    assert!(caret_shown(&harness), "focus back, the caret shows at once");
}

/// The bytes the input selects, from its other end to the caret.
fn selected(harness: &Harness<Form>) -> (usize, usize) {
    let selection = harness.app.selection.expect("the focused input keeps its caret");
    (selection.anchor, selection.caret)
}

#[test]
fn a_window_that_loses_focus_keeps_no_press_or_drag() {
    let mut harness = focused("abcdefghij");
    let r = harness.app.input;
    let y = r.y + r.h / 2.0;
    // A drag in the input selects text, as it should while the button is held.
    harness.press_at((r.x + 8.0, y));
    harness.move_to((r.x + 70.0, y));
    let (anchor, caret) = selected(&harness);
    assert_ne!(anchor, caret, "the drag selects");
    harness.release_at((r.x + 70.0, y));

    // Pressed again, the window leaves before the release reaches it.
    harness.press_at((r.x + 8.0, y));
    harness.move_to((r.x + 30.0, y));
    harness.ctx.set_window_focused(false);
    harness.frame();
    assert!(
        !harness.ctx.input.down && !harness.ctx.input.pressed && !harness.ctx.input.released,
        "the press it never saw the end of is gone"
    );
    // Back in front, a move without the button held neither drags nor selects.
    harness.ctx.set_window_focused(true);
    harness.frame();
    let kept = selected(&harness);
    harness.move_to((r.x + 90.0, y));
    assert_eq!(
        selected(&harness),
        kept,
        "no drag goes on after the window returns"
    );
}
