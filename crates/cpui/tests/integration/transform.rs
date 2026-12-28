//! Subtree 2D scale and translate transforms: layout, painting, partial redraws, pointer
//! interaction, drags, focus, scrolling, popups, IME, accessibility and widget coverage.

use std::time::Duration;

use crate::common::{rect_center, sized, window};
use cpui::accesskit::Role;
use cpui::{
    App, Color, Context, CursorIcon, IconName, Key, Offscreen, Place, Rect, TableColumn, Theme, Ui,
};
use cpui_test::{Harness, Setup};

const FRUITS: [(u8, &str); 3] = [(1, "Apple"), (2, "Banana"), (3, "Cherry")];

fn pixel(snap: &cpui::Snapshot, x: u32, y: u32) -> u32 {
    snap.pixels[(y * snap.width + x) as usize]
}

fn color_rgb(c: Color) -> u32 {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (ch(c.r) << 16) | (ch(c.g) << 8) | ch(c.b)
}

#[test]
fn scaled_and_translated_painting_matches_transformed_bounds() {
    struct BoxApp {
        scale: f32,
        pan: (f32, f32),
        fill: Color,
    }
    impl App for BoxApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack()
                .fill()
                .overflow_hidden()
                .scale(self.scale)
                .translate(self.pan.0, self.pan.1)
                .children(|ui| {
                    ui.row()
                        .absolute()
                        .left(20)
                        .top(10)
                        .size(80, 40)
                        .bg(self.fill)
                        .children(|_| {});
                });
        }
    }

    let fill = Color::hex(0x2563eb);
    let mut harness = sized(
        BoxApp {
            scale: 0.5,
            pan: (50.0, 30.0),
            fill,
        },
        300.0,
        200.0,
    );
    let snap = harness.snapshot();
    let expected = color_rgb(fill);
    // Local (20, 10, 80, 40) at scale 0.5 + pan (50, 30) -> window (60, 35, 40, 20).
    assert_eq!(pixel(snap, 60, 35) & 0x00ff_ffff, expected);
    assert_eq!(pixel(snap, 99, 54) & 0x00ff_ffff, expected);
    // Outside transformed box (and at old unscaled coords) stays background.
    assert_ne!(pixel(snap, 59, 45) & 0x00ff_ffff, expected);
    assert_ne!(pixel(snap, 100, 45) & 0x00ff_ffff, expected);
    assert_ne!(pixel(snap, 30, 20) & 0x00ff_ffff, expected);

    // Zoom to 2x and pan so part is clipped at the viewport's right edge.
    harness.app.scale = 2.0;
    harness.app.pan = (220.0, 10.0);
    harness.frame();
    let snap = harness.snapshot();
    // Local x=20..100 -> window x=260..420, clipped at viewport width 300.
    // Local y=10..50 -> window y=30..110.
    assert_eq!(pixel(snap, 260, 30) & 0x00ff_ffff, expected);
    assert_eq!(pixel(snap, 299, 109) & 0x00ff_ffff, expected);
    assert_ne!(pixel(snap, 259, 50) & 0x00ff_ffff, expected);
    assert_ne!(pixel(snap, 70, 45) & 0x00ff_ffff, expected);
}

#[test]
fn partial_redraws_during_zoom_and_pan_match_full_frames() {
    struct Graph {
        scale: f32,
        pan: (f32, f32),
        value: f32,
    }
    impl App for Graph {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack()
                .fill()
                .overflow_hidden()
                .scale(self.scale)
                .translate(self.pan.0, self.pan.1)
                .children(|ui| {
                    ui.card().absolute().left(20).top(20).w(180).children(|ui| {
                        ui.heading("Node");
                        ui.slider(&mut self.value, 0.0..=1.0);
                        ui.row().h(24).rounded_md().overflow_hidden().bg_muted().children(|ui| {
                            ui.button("Apply").primary();
                        });
                    });
                });
        }
    }

    let steps = [
        (1.0, (0.0, 0.0), 0.25),
        (0.5, (40.0, 30.0), 0.25),
        (0.5, (85.5, 12.25), 0.6),
        (1.75, (-10.0, 5.0), 0.9),
        (0.25, (100.0, 60.0), 0.1),
    ];
    let theme = Theme {
        motion: 0.0,
        ..Theme::light()
    };
    let mut target = Offscreen::with_fonts(400.0, 300.0, 1.0, &cpui_test::fonts()).unwrap();
    let mut ctx = Context::new(theme);
    let mut app = Graph {
        scale: 1.0,
        pan: (0.0, 0.0),
        value: 0.25,
    };

    for (scale, pan, value) in steps {
        (app.scale, app.pan, app.value) = (scale, pan, value);
        ctx.frame(&mut target, &mut app);

        let mut fresh_target =
            Offscreen::with_fonts(400.0, 300.0, 1.0, &cpui_test::fonts()).unwrap();
        let mut fresh_ctx = Context::new(theme);
        let mut fresh_app = Graph { scale, pan, value };
        fresh_ctx.frame(&mut fresh_target, &mut fresh_app);

        assert_eq!(
            target.snapshot().pixels,
            fresh_target.snapshot().pixels,
            "partial frame must match full frame at scale={scale}, pan={pan:?}"
        );
    }
}

#[test]
fn pointer_hit_testing_hover_and_clicks_follow_scale_and_translate() {
    #[derive(Default)]
    struct ClickApp {
        scale: f32,
        pan: (f32, f32),
        clicks: u32,
        hovered: bool,
        button_rect: Rect,
    }
    impl App for ClickApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack()
                .fill()
                .overflow_hidden()
                .scale(self.scale)
                .translate(self.pan.0, self.pan.1)
                .children(|ui| {
                    ui.column().absolute().left(40).top(20).children(|ui| {
                        let btn = ui.button("Trigger").w(120).response();
                        self.button_rect = btn.rect();
                        self.hovered = btn.hovered();
                        if btn.clicked() {
                            self.clicks += 1;
                        }
                    });
                });
        }
    }

    let mut harness = window(ClickApp {
        scale: 0.5,
        pan: (100.0, 60.0),
        ..Default::default()
    });
    // Button is at local (40, 20), width 120 -> window (120, 70), width 60.
    let rect = harness.app.button_rect;
    assert_eq!((rect.x, rect.y, rect.w), (120.0, 70.0, 60.0));

    // Clicking at the old unscaled location (60, 30) must NOT hit.
    harness.click_at((60.0, 30.0));
    assert_eq!(harness.app.clicks, 0);

    // Hovering at the transformed center hovers the button.
    let (cx, cy) = rect_center(rect);
    harness.move_to((cx, cy));
    assert!(harness.app.hovered);

    // Clicking through accessibility (cpui-test uses AccessKit bounds) hits the scaled button.
    harness.click(Role::Button, "Trigger");
    assert_eq!(harness.app.clicks, 1);

    // Works at 25% and 200% too.
    for (scale, pan) in [(0.25, (150.0, 120.0)), (2.0, (-40.0, 10.0))] {
        harness.app.scale = scale;
        harness.app.pan = pan;
        harness.frame();
        let before = harness.app.clicks;
        harness.click(Role::Button, "Trigger");
        assert_eq!(harness.app.clicks, before + 1, "scale={scale}");
    }
}

#[test]
fn scaling_moves_siblings_and_hit_targets_and_keeps_focus() {
    struct Node {
        scale: f32,
        hovered: bool,
        clicks: u32,
        value: u32,
    }
    impl App for Node {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.row().children(|ui| {
                // Container's own padding stays in parent coordinates; children and gap scale.
                ui.column().scale(self.scale).p(4).gap(6).children(|ui| {
                    let button = ui.button("Run").w(100).response();
                    self.hovered = button.hovered();
                    if self.hovered {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    self.clicks += u32::from(button.clicked());
                    ui.slider(&mut self.value, 0..=100).w(100);
                });
                ui.button("Next").w(60);
            });
        }
    }

    let mut h = window(Node {
        scale: 2.0,
        hovered: false,
        clicks: 0,
        value: 0,
    });
    let run = h.get(Role::Button, "Run");
    let r = run.rect();
    assert_eq!((r.x, r.w), (4.0, 200.0));
    assert_eq!(h.get(Role::Button, "Next").rect().x, 208.0);
    let slider = h.only(Role::Slider).rect();
    assert_eq!((slider.y, slider.h), (r.bottom() + 12.0, 32.0));

    let at = (r.right() - 5.0, run.center().1);
    assert_eq!(h.move_to(at).cursor, CursorIcon::Pointer);
    assert!(h.app.hovered);
    h.click_at(at);
    assert_eq!(h.app.clicks, 1);

    h.app.scale = 0.25;
    h.settle();
    assert_eq!(h.get(Role::Button, "Run").rect().w, 25.0);
    assert_eq!(h.get(Role::Button, "Next").rect().x, 33.0);
    assert!(!h.app.hovered);
    assert_eq!(h.focused().unwrap().id, run.id);

    h.key(Key::Space);
    assert_eq!(h.app.clicks, 2);
    h.key(Key::Tab);
    assert_eq!(h.focused().unwrap().id, h.only(Role::Slider).id);
    h.click_at(at);
    assert_eq!(h.app.clicks, 2);
}

#[test]
fn dragging_uses_the_scaled_thumb_and_keeps_capture_outside() {
    struct SliderNode {
        value: u32,
    }
    impl App for SliderNode {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().scale(2.0).p(4).children(|ui| {
                ui.slider(&mut self.value, 0..=100).w(100);
            });
        }
    }

    let mut h = window(SliderNode { value: 0 });
    let slider = h.only(Role::Slider);
    // Thumb radius is 8 local -> 16 window at 2x; usable track width is (100 - 16) * 2 = 168.
    let x = slider.rect().x + 16.0;
    let y = slider.center().1;
    h.press_at((x, y));
    h.move_to((x + 42.0, y));
    assert_eq!(h.app.value, 25);
    h.move_to((x + 210.0, y));
    assert_eq!(h.app.value, 100);
    h.release();
    h.move_to((x, y));
    assert_eq!(h.app.value, 100);
}

#[test]
fn slider_text_input_ime_and_cursor_work_inside_transformed_subtree() {
    struct NodeApp {
        scale: f32,
        pan: (f32, f32),
        gain: f32,
        name: String,
        slider_rect: Rect,
        input_rect: Rect,
    }
    impl App for NodeApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack()
                .fill()
                .overflow_hidden()
                .scale(self.scale)
                .translate(self.pan.0, self.pan.1)
                .children(|ui| {
                    ui.card().absolute().left(20).top(20).w(200).gap(8).children(|ui| {
                        self.slider_rect =
                            ui.slider(&mut self.gain, 0.0..=100.0).w(160).response().rect();
                        self.input_rect = ui
                            .text_input(&mut self.name)
                            .w(160)
                            .placeholder("Label")
                            .response()
                            .rect();
                    });
                });
        }
    }

    let mut harness = sized(
        NodeApp {
            scale: 0.5,
            pan: (60.0, 40.0),
            gain: 0.0,
            name: String::from("abc"),
            slider_rect: Rect::default(),
            input_rect: Rect::default(),
        },
        400.0,
        300.0,
    );

    // Drag slider from left track edge to exact midpoint, then right track edge.
    let sr = harness.app.slider_rect;
    assert_eq!(sr.w, 80.0);
    let sy = sr.y + sr.h / 2.0;
    harness.drag_at((sr.x + 4.0, sy), (sr.x + sr.w / 2.0, sy));
    assert_eq!(harness.app.gain, 50.0);
    harness.drag_at((sr.x + sr.w / 2.0, sy), (sr.right() - 4.0, sy));
    assert_eq!(harness.app.gain, 100.0);

    // Hovering text input sets I-beam cursor; clicking focuses, types and sets transformed IME.
    let ir = harness.app.input_rect;
    let out = harness.move_to((ir.x + ir.w / 2.0, ir.y + ir.h / 2.0));
    assert_eq!(out.cursor, CursorIcon::Text);

    let out = harness.click_at((ir.right() - 4.0, ir.y + ir.h / 2.0));
    assert!(out.ime, "text input should enable IME");
    let ime = out.ime_area.expect("focused input should report IME area");
    assert!(
        ir.contains(ime.x, ime.y),
        "IME area {ime:?} should fall inside transformed input rect {ir:?}"
    );
    harness.type_text("!");
    assert_eq!(harness.app.name, "abc!");
}

#[test]
fn drag_and_drop_and_track_pointer_work_inside_transformed_subtree() {
    #[derive(Default)]
    struct DragApp {
        source: Rect,
        target: Rect,
        area: Rect,
        dropped: Option<u32>,
        moves: u32,
    }
    impl App for DragApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack().fill().scale(0.5).translate(40.0, 20.0).children(|ui| {
                ui.row().absolute().left(20).top(20).gap(40).children(|ui| {
                    let src = ui.button("Source").w(100).response();
                    self.source = src.rect();
                    ui.drag_source(&src, || 7_u32);
                    let dst = ui.button("Target").w(100).response();
                    self.target = dst.rect();
                    if let Some(v) = ui.drop_target::<u32>(&dst).drop() {
                        self.dropped = Some(v);
                    }
                    let canvas = ui.canvas(100, 40).track_pointer().paint(|_| {});
                    self.area = canvas.rect();
                    if canvas.hovered() {
                        self.moves += 1;
                        ui.set_cursor(CursorIcon::Crosshair);
                    }
                });
            });
        }
    }

    let mut harness = window(DragApp::default());
    let src = rect_center(harness.app.source);
    let dst = rect_center(harness.app.target);
    harness.drag_at(src, dst);
    assert_eq!(harness.app.dropped, Some(7));

    let area = harness.app.area;
    let out = harness.move_to((area.x + 10.0, area.y + 10.0));
    assert_eq!(out.cursor, CursorIcon::Crosshair);
    harness.ctx.input.pointer = Some((area.x + 15.0, area.y + 10.0));
    assert!(
        harness.ctx.pointer_moved(),
        "track_pointer inside transformed canvas should request frames on motion"
    );
}

#[test]
fn a_drag_can_leave_the_scaled_subtree() {
    struct Board(bool);
    impl App for Board {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().scale(2.0).children(|ui| {
                let card = ui.button("Card").w(80).response();
                ui.drag_source(&card, || 1_u8);
            });
            let bin = ui.button("Bin").response();
            self.0 |= ui.drop_target::<u8>(&bin).drop() == Some(1);
        }
    }

    let mut h = window(Board(false));
    let card = h.get(Role::Button, "Card").center();
    let bin = h.get(Role::Button, "Bin").center();
    h.press_at((card.0 + 40.0, card.1));
    assert_eq!(h.move_to(bin).cursor, CursorIcon::Grabbing);
    h.release();
    assert!(h.app.0);
}

#[test]
fn a_divider_drag_changes_the_pane_size_in_local_pixels() {
    struct Panes(f32);
    impl App for Panes {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().scale(2.0).fill().children(|ui| {
                ui.resizable(&mut self.0).min(20).first(|_| {}).second(|_| {});
            });
        }
    }

    let mut h = window(Panes(70.0));
    let (x, y) = h.only(Role::Splitter).center();
    h.drag_at((x, y), (x + 40.0, y));
    assert_eq!(h.app.0, 90.0);
}

#[test]
fn keyboard_focus_and_scrolling_work_inside_transformed_subtree() {
    #[derive(Default)]
    struct ScrollNodeApp {
        scale: f32,
        clicked: Option<usize>,
        scroll_rect: Rect,
    }
    impl App for ScrollNodeApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack()
                .fill()
                .overflow_hidden()
                .scale(self.scale)
                .translate(30.0, 20.0)
                .children(|ui| {
                    ui.column().absolute().left(10).top(10).w(180).gap(8).children(|ui| {
                        let (_, area) =
                            ui.scroll().w(180).h(120).gap(4).children_with_response(|ui| {
                                for i in 0..12 {
                                    if ui.button(format!("Item {i}")).w_fill().clicked() {
                                        self.clicked = Some(i);
                                    }
                                }
                            });
                        self.scroll_rect = area.rect();
                    });
                });
        }
    }

    let mut harness = sized(
        ScrollNodeApp {
            scale: 0.5,
            ..Default::default()
        },
        400.0,
        300.0,
    );
    let sr = harness.app.scroll_rect;
    assert_eq!((sr.w, sr.h), (90.0, 60.0));

    // Tab navigates focus into the scaled scroll area and scrolls hidden items into view.
    for _ in 0..8 {
        harness.key(Key::Tab);
    }
    harness.key(Key::Enter);
    assert_eq!(harness.app.clicked, Some(7));

    // Wheel over the scaled scroll area scrolls it.
    let before = harness.get(Role::Button, "Item 0").rect().y;
    harness.scroll_at((sr.x + sr.w / 2.0, sr.y + sr.h / 2.0), 0.0, -80.0);
    let after = harness.get(Role::Button, "Item 0").rect().y;
    assert!(
        after > before,
        "scrolling up should move items down: before={before}, after={after}"
    );
}

#[test]
fn popups_open_in_window_coordinates_anchored_to_transformed_triggers() {
    #[derive(Default)]
    struct PopupApp {
        trigger_rect: Rect,
        open: bool,
    }
    impl App for PopupApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack().fill().scale(0.5).translate(100.0, 50.0).children(|ui| {
                ui.column().absolute().left(40).top(20).children(|ui| {
                    let btn = ui.button("Options").w(120).response();
                    self.trigger_rect = btn.rect();
                    if btn.clicked() {
                        self.open = !self.open;
                    }
                    if self.open {
                        ui.popover(&btn).children(|ui| {
                            ui.button("Choice").w(100);
                        });
                    }
                });
            });
        }
    }

    let mut harness = window(PopupApp::default());
    harness.click(Role::Button, "Options");
    assert!(harness.app.open);

    let trigger = harness.app.trigger_rect;
    let choice = harness.get(Role::Button, "Choice").rect();
    // Popover is unscaled with 16 px padding and opens 4 px below the transformed trigger.
    assert_eq!(choice.w, 100.0);
    assert_eq!(choice.x, trigger.x + 16.0);
    assert_eq!(choice.y, trigger.bottom() + 4.0 + 16.0);
}

#[test]
fn nested_transforms_and_scroll_outer_compose() {
    #[derive(Default)]
    struct NestedApp {
        clicks: u32,
        btn_rect: Rect,
    }
    impl App for NestedApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            assert_eq!(ui.subtree_scale(), 1.0);
            ui.scroll().fill().children(|ui| {
                ui.column().scale(0.5).translate(20.0, 10.0).children(|ui| {
                    assert_eq!(ui.subtree_scale(), 0.5);
                    ui.column().scale(2.0).translate(10.0, 4.0).children(|ui| {
                        assert_eq!(ui.subtree_scale(), 1.0);
                        let btn = ui.button("Deep").w(80).response();
                        self.btn_rect = btn.rect();
                        if btn.clicked() {
                            self.clicks += 1;
                        }
                    });
                    assert_eq!(ui.subtree_scale(), 0.5);
                });
            });
            assert_eq!(ui.subtree_scale(), 1.0);
        }
    }

    let mut harness = window(NestedApp::default());
    // 0.5 * 2.0 = 1.0 net scale -> 80px width; origin = (20 + 10*0.5, 10 + 4*0.5) = (25, 12).
    let r = harness.app.btn_rect;
    assert_eq!((r.x, r.y, r.w), (25.0, 12.0, 80.0));
    harness.click(Role::Button, "Deep");
    assert_eq!(harness.app.clicks, 1);
}

#[test]
fn subtree_scale_reports_composed_factor_and_resets_in_overlays() {
    struct Layers(f32, f32);
    impl App for Layers {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            assert_eq!(ui.subtree_scale(), 1.0);
            ui.column().scale(self.0).children(|ui| {
                assert_eq!(ui.subtree_scale(), self.0);
                ui.row().scale(self.1).children(|ui| {
                    let expected = (self.0 * self.1).clamp(0.05, 16.0);
                    assert_eq!(ui.subtree_scale(), expected);
                    ui.button("Inner").w(40);
                    ui.overlay(Place::At(200.0, 20.0)).children(|ui| {
                        assert_eq!(ui.subtree_scale(), 1.0);
                        ui.button("Popup").w(80);
                    });
                });
                assert_eq!(ui.subtree_scale(), self.0);
            });
            assert_eq!(ui.subtree_scale(), 1.0);
        }
    }

    let mut h = window(Layers(2.0, 0.75));
    assert_eq!(h.get(Role::Button, "Inner").rect().w, 60.0);
    let popup = h.get(Role::Button, "Popup").rect();
    assert_eq!((popup.x, popup.y, popup.w), (200.0, 20.0, 80.0));

    h.app.0 = 8.0;
    h.app.1 = 4.0;
    h.frame();
    // Composed 8.0 * 4.0 = 32.0 clamps to 16.0 -> 40 * 16 = 640.
    assert_eq!(h.get(Role::Button, "Inner").rect().w, 640.0);
}

#[test]
fn non_finite_and_out_of_range_transform_values_are_sanitized() {
    struct EdgeApp {
        scale: f32,
        pan: (f32, f32),
    }
    impl App for EdgeApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().scale(self.scale).translate(self.pan.0, self.pan.1).children(|ui| {
                ui.button("OK").w(100);
            });
        }
    }

    let mut harness = window(EdgeApp {
        scale: f32::NAN,
        pan: (f32::NAN, f32::INFINITY),
    });
    let r = harness.get(Role::Button, "OK").rect();
    assert_eq!((r.x, r.y, r.w), (0.0, 0.0, 100.0));

    harness.app.scale = 0.001;
    harness.frame();
    assert_eq!(harness.get(Role::Button, "OK").rect().w, 5.0);
}

#[test]
fn rich_text_links_selectable_text_and_custom_area_work_when_transformed() {
    #[derive(Default)]
    struct RichCustomApp {
        link_clicked: bool,
        custom_rect: Rect,
        label_rect: Rect,
    }
    impl App for RichCustomApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.stack().fill().scale(0.5).translate(40.0, 20.0).children(|ui| {
                ui.column().absolute().left(20).top(20).gap(12).children(|ui| {
                    let clicked = ui
                        .rich_text(|t| {
                            t.text("See ");
                            t.link("docs", 1);
                        })
                        .clicked_key();
                    self.link_clicked |= clicked == Some(1);
                    self.label_rect = ui.text("Copy me").selectable().response().rect();
                    self.custom_rect = ui.custom_area(1, 100, 40).response().rect();
                });
            });
        }

        fn paint(&mut self, key: u32, frame: &mut cpui::Frame<'_>, rect: Rect) {
            if key == 1 {
                frame.rect(rect, Color::hex(0x16a34a));
            }
        }
    }

    let mut harness = window(RichCustomApp::default());
    harness.click(Role::Link, "docs");
    assert!(harness.app.link_clicked);

    // Custom area draws at its transformed window coordinates.
    let cr = harness.app.custom_rect;
    assert_eq!((cr.w, cr.h), (50.0, 20.0));
    let (cx, cy) = rect_center(cr);
    assert_eq!(
        pixel(harness.snapshot(), cx as u32, cy as u32) & 0x00ff_ffff,
        color_rgb(Color::hex(0x16a34a))
    );

    // Double-clicking selectable text inside the scaled subtree selects and copies the word.
    let lr = harness.app.label_rect;
    let at = (lr.x + 4.0, lr.y + lr.h / 2.0);
    harness.click_at(at);
    harness.click_at(at);
    let out = harness.key(Key::Copy);
    assert_eq!(out.clipboard.as_deref(), Some("Copy"));
}

#[test]
fn scroll_areas_and_overlays_ignore_scale_and_translate_on_themselves() {
    struct IgnoredApp;
    impl App for IgnoredApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.scroll().w(200).h(100).scale(0.5).translate(80, 40).children(|ui| {
                ui.button("InsideScroll").w(100);
            });
            ui.overlay(Place::At(20.0, 140.0)).scale(0.5).translate(80, 40).children(|ui| {
                ui.button("InsideOverlay").w(100);
            });
        }
    }

    let harness = window(IgnoredApp);
    assert_eq!(harness.get(Role::Button, "InsideScroll").rect().w, 100.0);
    assert_eq!(harness.get(Role::Button, "InsideOverlay").rect().w, 100.0);
}

#[test]
fn tabs_switch_selection_inside_scaled_subtree() {
    struct TabApp {
        scale: f32,
        tab: u32,
    }
    impl App for TabApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().scale(self.scale).children(|ui| {
                ui.column().w(220).p(8).children(|ui| {
                    ui.tabs(&mut self.tab, &[(0, "One"), (1, "Two"), (2, "Three")]);
                });
            });
        }
    }

    for scale in [2.0_f32, 0.5] {
        let mut h = sized(TabApp { scale, tab: 0 }, 500.0, 200.0);
        h.click(Role::Tab, "Three");
        h.settle();
        assert_eq!(h.app.tab, 2, "scale={scale}");
        h.click(Role::Tab, "Two");
        h.settle();
        assert_eq!(h.app.tab, 1, "scale={scale}");
    }
}

#[test]
fn collapsible_animates_along_scaled_trajectory() {
    struct Fold {
        zoom: f32,
        open: bool,
    }
    impl App for Fold {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().scale(self.zoom).children(|ui| {
                ui.column().w(180).children(|ui| {
                    ui.collapsible("More").open(&mut self.open).children(|ui| {
                        for i in 0..6 {
                            ui.text(format_args!("Line {i}"));
                        }
                    });
                    ui.button("Below");
                });
            });
        }
    }

    let sample = |logical: (f32, f32), dpi: f32, zoom: f32| {
        let setup = Setup::new().size(logical.0, logical.1).scale(dpi).motion(true);
        let mut h = Harness::with(setup, Fold { zoom, open: false });
        h.settle();
        let mut ys = vec![h.get(Role::Button, "Below").rect().y / zoom];
        h.click(Role::Button, "More");
        for _ in 0..8 {
            h.advance(Duration::from_millis(32));
            ys.push(h.get(Role::Button, "Below").rect().y / zoom);
        }
        h.advance(Duration::from_secs(2));
        ys.push(h.get(Role::Button, "Below").rect().y / zoom);
        (h.app.open, ys)
    };

    let (open_base, base) = sample((200.0, 300.0), 2.0, 1.0);
    let (open_2x, zoomed) = sample((400.0, 600.0), 1.0, 2.0);
    let (open_half, half) = sample((100.0, 150.0), 4.0, 0.5);
    assert!(open_base && open_2x && open_half);
    assert_eq!(base, zoomed);
    assert_eq!(base, half);
}

#[test]
fn select_and_combobox_work_inside_scaled_subtree() {
    struct PickersApp {
        scale: f32,
        picked: u8,
        single: u8,
        multi: Vec<u8>,
    }
    impl App for PickersApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().scale(self.scale).children(|ui| {
                ui.column().p(8).gap(8).children(|ui| {
                    ui.select(&mut self.picked, &FRUITS).w(160);
                    ui.combobox(&mut self.single, &FRUITS).w(160).placeholder("Single");
                    ui.multi_combobox(&mut self.multi, &FRUITS).w(160).placeholder("Multi");
                });
            });
        }
    }

    for scale in [2.0_f32, 0.4] {
        let mut h = sized(
            PickersApp {
                scale,
                picked: 1,
                single: 1,
                multi: vec![1],
            },
            500.0,
            400.0,
        );
        let controls = h.all(Role::ComboBox);
        assert_eq!(controls.len(), 3, "scale={scale}");
        assert!(
            (controls[0].rect().w - 160.0 * scale).abs() <= 1.0,
            "scale={scale} select trigger width {}",
            controls[0].rect().w
        );

        let checks: &[(usize, &str)] = &[(0, "Banana"), (1, "Cherry"), (2, "Banana")];
        for &(index, option) in checks {
            h.click_at(controls[index].center());
            let list = h.only(Role::ListBox).rect();
            assert!(
                (list.w - 160.0).abs() <= 1.0,
                "scale={scale} control={index} list width {} != 160",
                list.w
            );
            h.click(Role::ListBoxOption, option);
        }
        assert_eq!(h.app.picked, 2, "scale={scale}");
        assert_eq!(h.app.single, 3, "scale={scale}");
        assert_eq!(h.app.multi, vec![1, 2], "scale={scale}");
    }
}

#[test]
fn virtual_list_scrolls_and_clicks_rows_inside_scaled_subtree() {
    struct ListApp {
        zoom: f32,
        clicked: Option<usize>,
    }
    impl App for ListApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let clicked = &mut self.clicked;
            ui.column().fill().scale(self.zoom).children(|ui| {
                ui.column().w(180).children(|ui| {
                    ui.list(1000).row_height(20.0).h(100).show(|ui, row| {
                        if ui.button(format_args!("Row {row}")).w_fill().clicked() {
                            *clicked = Some(row);
                        }
                    });
                });
            });
        }
    }

    let run = |logical: (f32, f32), dpi: f32, zoom: f32, wheel: f32| {
        let setup = Setup::new().size(logical.0, logical.1).scale(dpi);
        let mut h = Harness::with(
            setup,
            ListApp {
                zoom,
                clicked: None,
            },
        );
        h.settle();
        let at = (50.0 * zoom, 50.0 * zoom);
        h.scroll_at(at, 0.0, wheel * zoom);
        h.settle();
        h.click_at(at);
        (h.app.clicked, h.snapshot().pixels.clone())
    };

    for wheel in [0.0_f32, 60.0, 2000.0] {
        let (base_click, base_px) = run((200.0, 150.0), 2.0, 1.0, wheel);
        let (zoom_click, zoom_px) = run((400.0, 300.0), 1.0, 2.0, wheel);
        let (half_click, _) = run((100.0, 75.0), 4.0, 0.5, wheel);
        assert!(base_click.is_some(), "wheel={wheel}");
        assert_eq!(base_click, zoom_click, "wheel={wheel}");
        assert_eq!(base_click, half_click, "wheel={wheel}");
        assert_eq!(base_px, zoom_px, "wheel={wheel}");
    }
}

#[test]
fn table_and_tree_interact_inside_scaled_subtree() {
    struct DataApp {
        picked: Option<u32>,
        row_clicks: u32,
    }
    impl App for DataApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().scale(2.0).children(|ui| {
                ui.column().w(220).gap(8).children(|ui| {
                    let columns = [TableColumn::new("Name"), TableColumn::new("Action").w(80)];
                    ui.table(&columns, 30).row_height(24.0).h(80).show(|row, i| {
                        row.text(format_args!("Item {i}"));
                        row.cell(|ui| {
                            if ui.button(format_args!("Open {i}")).clicked() {
                                self.row_clicks += 1;
                            }
                        });
                    });
                    ui.tree(&mut self.picked).children(|tree| {
                        tree.item(0u32, "src").default_open(false).children(|tree| {
                            tree.item(1u32, "main.rs").show();
                        });
                        tree.item(2u32, "README").show();
                    });
                });
            });
        }
    }

    let mut h = sized(
        DataApp {
            picked: None,
            row_clicks: 0,
        },
        600.0,
        500.0,
    );
    h.click(Role::Button, "Open 0");
    assert_eq!(h.app.row_clicks, 1);

    // Tree folder starts closed; clicking disclosure expands it, then clicking child selects it.
    assert!(h.find(Role::TreeItem, "main.rs").is_none());
    let src = h.get(Role::TreeItem, "src").rect();
    // Clicking near the chevron at the left of the scaled tree item expands the folder.
    h.click_at((src.x + 16.0, src.y + src.h / 2.0));
    h.settle();
    h.click(Role::TreeItem, "main.rs");
    assert_eq!(h.app.picked, Some(1));
}

#[test]
fn reorderable_reorders_items_inside_scaled_subtree() {
    struct OrderApp {
        items: Vec<&'static str>,
    }
    impl App for OrderApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().scale(2.0).children(|ui| {
                ui.column().w(160).children(|ui| {
                    ui.reorderable(&mut self.items, |item| *item).w_fill().gap(4).show(
                        |ui, item, _| {
                            ui.row().w_fill().h(28).px(8).bg_muted().children(|ui| {
                                ui.text(*item);
                            });
                        },
                    );
                });
            });
        }
    }

    let mut h = sized(
        OrderApp {
            items: vec!["First", "Second", "Third"],
        },
        400.0,
        400.0,
    );
    // Each row is 28 local (56 window) tall, gap 4 local (8 window).
    // Row 0 center y = 28, row 2 center y = 128 + 28 = 156.
    h.press_at((60.0, 28.0));
    h.move_to((60.0, 44.0));
    h.move_to((60.0, 156.0));
    h.release();
    h.settle();
    assert_eq!(h.app.items, vec!["Second", "Third", "First"]);
}

#[test]
fn scaled_widgets_match_equivalent_display_scale_pixel_for_pixel() {
    const WIDGETS: &[&str] = &[
        "button",
        "text",
        "wrap",
        "checkbox",
        "switch",
        "radio",
        "slider",
        "text_input",
        "tabs",
        "select",
        "combobox",
        "multi_combobox",
        "progress",
        "badge",
        "collapsible",
        "number_input",
        "icon",
        "segmented",
        "card",
        "list",
        "table",
        "tree",
        "scroll",
        "resizable",
        "reorderable",
        "custom_area",
    ];

    struct Showcase {
        widget: &'static str,
        zoom: f32,
        on: bool,
        tab: u32,
        plan: u32,
        fruit: u8,
        fruits: Vec<u8>,
        value: f32,
        amount: f64,
        name: String,
        open: bool,
        mode: u32,
        picked: Option<u32>,
        split: f32,
        order: Vec<&'static str>,
    }

    impl Showcase {
        fn new(widget: &'static str, zoom: f32) -> Self {
            Self {
                widget,
                zoom,
                on: true,
                tab: 1,
                plan: 1,
                fruit: 2,
                fruits: vec![1, 3],
                value: 0.5,
                amount: 3.0,
                name: String::from("abc"),
                open: true,
                mode: 1,
                picked: Some(1),
                split: 70.0,
                order: vec!["Alpha", "Beta"],
            }
        }
    }

    impl App for Showcase {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().scale(self.zoom).children(|ui| {
                ui.column().w(180).p(8).gap(6).children(|ui| match self.widget {
                    "button" => {
                        ui.button("Run");
                    }
                    "text" => {
                        ui.text("Hello world");
                    }
                    "wrap" => {
                        ui.text("One two three four five six seven eight nine ten eleven twelve");
                    }
                    "checkbox" => {
                        ui.checkbox(&mut self.on, "Guides");
                    }
                    "switch" => {
                        ui.switch(&mut self.on, "Sync");
                    }
                    "radio" => {
                        ui.radio(&mut self.plan, 0, "Apple");
                        ui.radio(&mut self.plan, 1, "Pear");
                    }
                    "slider" => {
                        ui.slider(&mut self.value, 0.0..=1.0);
                    }
                    "text_input" => {
                        ui.text_input(&mut self.name);
                    }
                    "tabs" => {
                        ui.tabs(&mut self.tab, &[(0, "One"), (1, "Two"), (2, "Three")]);
                    }
                    "select" => {
                        ui.select(&mut self.fruit, &FRUITS);
                    }
                    "combobox" => {
                        ui.combobox(&mut self.fruit, &FRUITS).placeholder("Pick");
                    }
                    "multi_combobox" => {
                        ui.multi_combobox(&mut self.fruits, &FRUITS);
                    }
                    "progress" => {
                        ui.progress(0.5);
                    }
                    "badge" => {
                        ui.badge("New");
                    }
                    "collapsible" => {
                        ui.collapsible("More").open(&mut self.open).children(|ui| {
                            ui.text("Body");
                        });
                    }
                    "number_input" => {
                        ui.number_input(&mut self.amount, 0.0..=10.0);
                    }
                    "icon" => {
                        ui.icon(IconName::Folder);
                    }
                    "segmented" => {
                        ui.segmented(&mut self.mode).children(|group| {
                            group.item(0, "Off");
                            group.item(1, "On");
                        });
                    }
                    "card" => {
                        ui.card().children(|ui| {
                            ui.text("Card");
                        });
                    }
                    "list" => {
                        ui.list(100).row_height(20.0).h(100).show(|ui, row| {
                            ui.text(format_args!("Row {row}"));
                        });
                    }
                    "table" => {
                        let columns = [TableColumn::new("Name"), TableColumn::new("Size").w(60)];
                        ui.table(&columns, 100).row_height(20.0).h(100).show(|row, i| {
                            row.text(format_args!("Item {i}"));
                            row.text(i);
                        });
                    }
                    "tree" => {
                        ui.tree(&mut self.picked).children(|tree| {
                            tree.item(0u32, "src").default_open(true).children(|tree| {
                                tree.item(1u32, "main.rs").show();
                            });
                            tree.item(2u32, "README").show();
                        });
                    }
                    "scroll" => {
                        ui.scroll().h(60).children(|ui| {
                            for i in 0..10 {
                                ui.text(format_args!("Line {i}"));
                            }
                        });
                    }
                    "resizable" => {
                        ui.row().w(160).h(60).children(|ui| {
                            ui.resizable(&mut self.split)
                                .min(30)
                                .first(|ui| {
                                    ui.text("Left");
                                })
                                .second(|ui| {
                                    ui.text("Right");
                                });
                        });
                    }
                    "reorderable" => {
                        ui.reorderable(&mut self.order, |s| *s).w_fill().gap(4).show(|ui, s, _| {
                            ui.row().w_fill().h(24).px(6).bg_muted().children(|ui| {
                                ui.text(*s);
                            });
                        });
                    }
                    "custom_area" => {
                        ui.custom_area(1, 120, 40);
                    }
                    other => panic!("unknown widget {other}"),
                });
            });
        }

        fn paint(&mut self, key: u32, frame: &mut cpui::Frame<'_>, rect: Rect) {
            if key == 1 {
                frame.rounded(rect, 6.0, Color::hex(0x2563eb));
                frame.rect(
                    Rect::new(rect.x + 8.0, rect.y + 8.0, 24.0, 12.0),
                    Color::hex(0xffffff),
                );
            }
        }
    }

    for (logical, dpi, zoom) in [
        ((400.0_f32, 300.0_f32), 1.0_f32, 2.0_f32),
        ((200.0, 150.0), 2.0, 0.5),
        ((500.0, 375.0), 1.0, 1.25),
    ] {
        for &widget in WIDGETS {
            let mut reference = Harness::with(
                Setup::new().size(logical.0 / zoom, logical.1 / zoom).scale(dpi * zoom),
                Showcase::new(widget, 1.0),
            );
            let mut zoomed = Harness::with(
                Setup::new().size(logical.0, logical.1).scale(dpi),
                Showcase::new(widget, zoom),
            );
            reference.settle();
            zoomed.settle();
            assert_eq!(
                reference.snapshot().pixels,
                zoomed.snapshot().pixels,
                "widget={widget} dpi={dpi} zoom={zoom} must match display scale {}",
                dpi * zoom
            );
        }
    }
}
