use cpui_render::Rect;

use super::*;
use crate::app::App;
use crate::context::FrameOutput;
use crate::offscreen::Offscreen;
use crate::theme::Theme;
use crate::ui::Ui;

fn setup() -> (Touch, Context, Instant) {
    (
        Touch::default(),
        Context::new(Theme::light()),
        Instant::now(),
    )
}

#[test]
fn a_tap_presses_on_lift_without_cancelling() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (10.0, 10.0), now, &mut ctx);
    assert!(!ctx.input.pressed && ctx.input.down);
    touch.moved(1, (12.0, 13.0), &mut ctx.input);
    assert!(!ctx.input.pressed);
    assert!(touch.end(1, (12.0, 13.0), false, &mut ctx.input));
    let input = &ctx.input;
    assert!(input.pressed && input.released && !input.down && !input.cancel);
    assert_eq!((input.scroll, input.scroll_x), (0.0, 0.0));
}

#[test]
fn moving_past_the_slop_scrolls_without_pressing() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (100.0, 100.0), now, &mut ctx);
    assert!(!ctx.input.pressed);
    touch.moved(1, (100.0, 80.0), &mut ctx.input);
    touch.moved(1, (90.0, 60.0), &mut ctx.input);
    let input = &ctx.input;
    assert!(!input.pressed && input.cancel && input.touch_scroll);
    // Moving up and left scrolls the content down and right, including the cancelling move.
    assert_eq!((input.scroll, input.scroll_x), (40.0, 10.0));
    assert_eq!(touch.poll(now + LONG_PRESS, &mut ctx.input), (false, None));
    ctx.input.end_frame();
    assert!(touch.end(1, (90.0, 60.0), false, &mut ctx.input));
    assert!(!ctx.input.pressed && ctx.input.released && ctx.input.cancel);
}

#[test]
fn holding_still_becomes_a_secondary_press() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (50.0, 50.0), now, &mut ctx);
    let (fired, wake) = touch.poll(now, &mut ctx.input);
    assert_eq!((fired, wake), (false, Some(now + LONG_PRESS)));
    let (fired, wake) = touch.poll(now + LONG_PRESS, &mut ctx.input);
    assert_eq!((fired, wake), (true, None));
    assert!(!ctx.input.pressed && ctx.input.secondary && ctx.input.cancel);
    // Fires once; later movement does not scroll and the lift is not a click.
    ctx.input.end_frame();
    assert_eq!(
        touch.poll(now + 2 * LONG_PRESS, &mut ctx.input),
        (false, None)
    );
    touch.moved(1, (50.0, 90.0), &mut ctx.input);
    assert_eq!(ctx.input.scroll, 0.0);
    touch.end(1, (50.0, 90.0), false, &mut ctx.input);
    assert!(!ctx.input.pressed && ctx.input.cancel && !ctx.input.secondary);
}

#[test]
fn other_fingers_are_ignored() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (10.0, 10.0), now, &mut ctx);
    ctx.input.end_frame();
    touch.start(2, (200.0, 200.0), now, &mut ctx);
    assert!(!ctx.input.pressed);
    touch.moved(2, (200.0, 300.0), &mut ctx.input);
    assert_eq!(ctx.input.pointer, Some((10.0, 10.0)));
    assert!(!touch.end(2, (200.0, 300.0), false, &mut ctx.input));
}

#[derive(Default)]
struct MobileForm {
    text: String,
    slider: f64,
    clicks: u32,
    input_rect: Rect,
    slider_rect: Rect,
    button_rect: Rect,
    first_item_y: f32,
}

impl App for MobileForm {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                let first = ui.text("Top").response();
                self.first_item_y = first.rect().y;
                for i in 0..5 {
                    ui.text(format_args!("Intro {i}"));
                }
                self.input_rect = ui.text_input(&mut self.text).w_fill().response().rect();
                self.slider_rect =
                    ui.slider(&mut self.slider, 0.0..=100.0).w_fill().response().rect();
                let btn = ui.button("Save").response();
                self.button_rect = btn.rect();
                self.clicks += u32::from(btn.clicked());
                for i in 0..30 {
                    ui.text(format_args!("Row {i}"));
                }
            });
        });
    }
}

struct TouchDriver {
    target: Offscreen,
    ctx: Context,
    touch: Touch,
    app: MobileForm,
    now: Instant,
}

impl TouchDriver {
    fn new() -> TouchDriver {
        let mut d = TouchDriver {
            target: Offscreen::new(360.0, 480.0, 1.0).unwrap(),
            ctx: Context::new(Theme::light()),
            touch: Touch::default(),
            app: MobileForm {
                text: "hello world".to_owned(),
                slider: 20.0,
                ..MobileForm::default()
            },
            now: Instant::now(),
        };
        d.frame(16);
        d.frame(16);
        d
    }

    fn frame(&mut self, dt_ms: u64) -> FrameOutput {
        self.now += Duration::from_millis(dt_ms);
        self.ctx.input.time = Some(self.now);
        self.ctx.frame(&mut self.target, &mut self.app)
    }

    fn start(&mut self, id: u64, at: (f32, f32)) -> FrameOutput {
        self.ctx.input.touch = true;
        self.touch.start(id, at, self.now, &mut self.ctx);
        self.frame(16)
    }

    fn move_to(&mut self, id: u64, at: (f32, f32)) -> FrameOutput {
        self.ctx.input.touch = true;
        self.touch.moved(id, at, &mut self.ctx.input);
        self.frame(16)
    }

    fn end(&mut self, id: u64, at: (f32, f32)) -> FrameOutput {
        self.ctx.input.touch = true;
        let lifted = self.touch.end(id, at, false, &mut self.ctx.input);
        let out = self.frame(16);
        if lifted {
            self.ctx.input.pointer = None;
        }
        out
    }

    fn menu_button(&self, label: &str) -> (f32, f32) {
        let nodes = self.ctx.accessibility().nodes;
        let (_, node) = nodes
            .into_iter()
            .find(|(_, n)| n.role() == accesskit::Role::Button && n.label() == Some(label))
            .unwrap_or_else(|| panic!("no \"{label}\" in the edit menu"));
        let b = node.bounds().unwrap();
        (((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn scrolling_from_a_text_input_does_not_focus_it_or_open_ime() {
    let mut d = TouchDriver::new();
    let start_y = d.app.button_rect.y;
    let at = center(d.app.input_rect);

    // Dragging vertically starting on the input scrolls without ever focusing or opening IME.
    let out = d.start(1, at);
    assert!(!out.ime, "touch down on input must not open IME");
    let out = d.move_to(1, (at.0, at.1 - 4.0));
    assert!(!out.ime, "small jitter within slop must not open IME");
    let out = d.move_to(1, (at.0, at.1 - 30.0));
    assert!(!out.ime);
    let out = d.move_to(1, (at.0, at.1 - 70.0));
    assert!(!out.ime);
    let out = d.end(1, (at.0, at.1 - 110.0));
    assert!(!out.ime, "ending a scroll drag must not focus the input");
    assert!(
        d.app.button_rect.y < start_y - 50.0,
        "the page scrolled ({} -> {})",
        start_y,
        d.app.button_rect.y
    );
    assert!(out.repaint, "fast drag launches a fling");

    // Catching the active fling on the button or input stops the fling without clicking/focusing.
    let btn_at = center(d.app.button_rect);
    let out = d.start(2, btn_at);
    assert!(!out.ime);
    let caught_y = d.app.button_rect.y;
    let out = d.end(2, btn_at);
    assert!(!out.ime);
    assert_eq!(d.app.clicks, 0, "catching a fling must not click");
    d.frame(16);
    assert!(
        (d.app.button_rect.y - caught_y).abs() < 0.5,
        "fling stopped"
    );
}

#[test]
fn tapping_a_text_input_focuses_it_on_lift_and_scrolling_elsewhere_keeps_focus() {
    let mut d = TouchDriver::new();
    let at = center(d.app.input_rect);

    // Tap focuses on lift, not on touch down.
    let down = d.start(1, at);
    assert!(!down.ime);
    let up = d.end(1, (at.0 + 2.0, at.1 + 1.0));
    assert!(up.ime, "tap lift focuses the input");

    d.ctx.input.text.push('!');
    d.frame(16);
    assert_eq!(d.app.text, "hello world!");

    // Starting a scroll outside the focused input keeps focus instead of flickering it off.
    let outside = (200.0, 350.0);
    let out = d.start(2, outside);
    assert!(
        out.ime,
        "touch down outside must not blur before disambiguation"
    );
    let out = d.move_to(2, (outside.0, outside.1 - 40.0));
    assert!(out.ime);
    let out = d.end(2, (outside.0, outside.1 - 80.0));
    assert!(out.ime, "scrolling does not blur the focused input");

    // Tapping outside blurs the input and closes IME.
    d.start(3, outside);
    let out = d.end(3, outside);
    assert!(!out.ime, "tapping outside blurs the input");
}

#[test]
fn grabbed_slider_responds_immediately_on_touch_down() {
    let mut d = TouchDriver::new();
    let slider = d.app.slider_rect;
    let start_at = (slider.x + slider.w * 0.2, slider.y + slider.h / 2.0);
    let end_at = (slider.x + slider.w * 0.8, slider.y + slider.h / 2.0);
    let start_y = d.app.first_item_y;

    d.start(1, start_at);
    assert!(
        d.ctx.active.is_some(),
        "grabbed slider activates on touch down"
    );
    d.move_to(1, end_at);
    d.end(1, end_at);
    assert!(d.app.slider > 70.0, "slider moved to {}", d.app.slider);
    assert_eq!(
        d.app.first_item_y, start_y,
        "dragging slider did not scroll"
    );
}

#[test]
fn long_press_edit_menu_works_with_deferred_touch_press() {
    let mut d = TouchDriver::new();
    let input = d.app.input_rect;
    let at = (input.x + 16.0, input.y + input.h / 2.0);

    d.start(1, at);
    d.now += LONG_PRESS;
    let (fired, _) = d.touch.poll(d.now, &mut d.ctx.input);
    assert!(fired);
    d.frame(16);
    d.end(1, at);
    d.frame(16);

    // Tapping "Select All" and "Cut" across separate down/up frames keeps the menu visible on down.
    let select_all = d.menu_button("Select All");
    d.start(2, select_all);
    assert!(
        !d.ctx.touch.menu.is_empty(),
        "menu stays open while finger is down on a menu button"
    );
    d.end(2, select_all);
    d.frame(16);

    let cut = d.menu_button("Cut");
    d.start(3, cut);
    d.end(3, cut);
    d.frame(16);
    assert_eq!(d.app.text, "");
}
