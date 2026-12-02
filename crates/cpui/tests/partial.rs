//! Partial redraws over rotating buffers match full redraws pixel for pixel.

use cpui::{
    App, Color, Context, CustomOptions, Frame, FrameOutput, Offscreen, Rect, Sizing, Style, Theme,
    Ui,
};

#[derive(Default)]
struct Scene {
    count: u32,
    agree: bool,
    name: String,
    level: u64,
    button: Rect,
    input: Rect,
    check: Rect,
}

impl App for Scene {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let muted = ui.theme().muted_foreground;
        ui.container(Style::column().p(16.0).gap(10.0).w_fill()).children(|ui| {
            ui.heading("局部重画");
            ui.text(format_args!("点了 {} 次，等级 {}", self.count, self.level))
                .text_color(muted);
            ui.row().gap(8).children(|ui| {
                let r = ui.button(format_args!("点击 {}", self.count)).response();
                self.button = r.rect();
                if r.clicked() {
                    self.count += 1;
                    self.level += 1;
                }
                self.check = ui.checkbox(&mut self.agree, "同意").response().rect();
            });
            self.input = ui.text_input(&mut self.name).placeholder("输入文字").response().rect();
            ui.custom(
                1,
                Sizing::Fixed(120.0),
                Sizing::Fixed(40.0),
                CustomOptions::new().opaque().revision(self.level),
            );
        });
        ui.list(500).row_height(22.0).style(Style::column().fill()).show(|ui, i| {
            let bg = if i % 2 == 0 {
                Color::hex(0xf0f3f6)
            } else {
                Color::hex(0xffffff)
            };
            ui.container(Style::row().fill().bg(bg)).children(|ui| {
                ui.text(format_args!("第 {i} 行"));
            });
        });
    }

    fn paint(&mut self, _key: u32, frame: &mut Frame<'_>, rect: Rect) {
        frame.rect(rect, Color::hex(0x202830));
        let w = rect.w * (self.level % 10 + 1) as f32 / 10.0;
        frame.rounded(
            Rect::new(rect.x + 4.0, rect.y + 8.0, w - 8.0, rect.h - 16.0),
            4.0,
            Color::hex(0x3574f0),
        );
    }
}

/// `partial` redraws parts of three rotating buffers; `full` redraws every frame.
struct Pair {
    partial: (Offscreen, Context, Scene),
    full: (Offscreen, Context, Scene),
    frame: usize,
    /// Shared 16.7 ms clock, so motion matches.
    start: std::time::Instant,
}

impl Pair {
    fn new() -> Pair {
        let renderer = || Offscreen::new(480.0, 360.0, 2.0).unwrap();
        Pair {
            partial: (
                renderer().with_buffers(3),
                Context::new(Theme::light()),
                Scene::default(),
            ),
            full: (renderer(), Context::new(Theme::light()), Scene::default()),
            frame: 0,
            start: std::time::Instant::now(),
        }
    }

    /// Feeds both sides `input`, compares a frame and returns the partial side's output.
    fn step(&mut self, input: impl Fn(&mut Context)) -> FrameOutput {
        self.frame += 1;
        let time = Some(self.start + std::time::Duration::from_micros(16_667 * self.frame as u64));
        let (r, ctx, app) = &mut self.partial;
        ctx.input.time = time;
        input(ctx);
        let out = ctx.frame(r, app);
        let (fr, fctx, fapp) = &mut self.full;
        fctx.input.time = time;
        input(fctx);
        fr.invalidate();
        fctx.frame(fr, fapp);

        let (a, b) = (r.snapshot(), fr.snapshot());
        let diff: Vec<usize> =
            (0..a.pixels.len()).filter(|&i| a.pixels[i] != b.pixels[i]).collect();
        if let (Some(&first), Some(&last)) = (diff.first(), diff.last()) {
            let w = a.width as usize;
            panic!(
                "frame {} has {} differing pixels, from ({}, {}) to ({}, {})",
                self.frame,
                diff.len(),
                first % w,
                first / w,
                last % w,
                last / w
            );
        }
        out
    }

    fn scene(&self) -> &Scene {
        &self.partial.2
    }
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn partial_frames_match_full_frames() {
    let mut p = Pair::new();
    let window = 480.0 * 360.0;
    for _ in 0..3 {
        p.step(|_| {});
    }

    let idle = p.step(|_| {});
    assert_eq!(idle.damaged, 0.0);

    let at = center(p.scene().button);
    let hover = p.step(|c| c.input.pointer = Some(at));
    assert!(
        hover.damaged > 0.0 && hover.damaged < window * 0.05,
        "hover repainted {}",
        hover.damaged
    );

    p.step(|c| c.input.pressed = true);
    p.step(|c| c.input.released = true);
    assert_eq!(p.scene().count, 1);
    for _ in 0..3 {
        p.step(|_| {});
    }

    let at = center(p.scene().check);
    p.step(|c| (c.input.pointer, c.input.pressed) = (Some(at), true));
    p.step(|c| c.input.released = true);
    assert!(p.scene().agree);
    let at = center(p.scene().input);
    p.step(|c| (c.input.pointer, c.input.pressed) = (Some(at), true));
    p.step(|c| c.input.released = true);
    p.step(|c| c.input.text.push_str("你好 CPUI"));
    p.step(|c| c.input.preedit = "shi'jie".into());
    p.step(|c| c.input.preedit.clear());
    p.step(|c| c.input.keys.push(cpui::Key::Backspace));
    assert_eq!(p.scene().name, "你好 CPU");

    // Scroll far, then wait for every buffer to catch up.
    let at = (240.0, 330.0);
    for dy in [37.0, 210.0, -15.0, 1000.0, 3.0] {
        p.step(|c| (c.input.pointer, c.input.scroll) = (Some(at), dy));
    }
    for _ in 0..4 {
        p.step(|_| {});
    }

    p.step(|c| c.input.pointer = Some((470.0, 5.0)));
    p.step(|c| c.set_theme(Theme::dark()));
    p.step(|_| {});
    p.step(|c| c.set_theme(Theme::light()));
    for _ in 0..4 {
        p.step(|_| {});
    }
}

/// Wrapped text squeezed shorter than its lines leaves no stale lines behind.
#[test]
fn text_overflowing_its_squeezed_box_is_fully_redrawn() {
    struct Squeezed {
        text: &'static str,
    }
    impl App for Squeezed {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::column().p(10)).children(|ui| {
                ui.container(Style::row().w(120).h(20).items_stretch()).children(|ui| {
                    ui.text(self.text);
                });
            });
        }
    }
    let first = "aaaa bbbb cccc dddd eeee ffff gggg";
    let second = "zzzz yyyy xxxx wwww vvvv uuuu tttt";
    let theme = Theme {
        motion: 0.0,
        ..Theme::light()
    };
    let mut partial = Offscreen::new(200.0, 120.0, 1.0).unwrap();
    let mut ctx = Context::new(theme);
    let mut app = Squeezed { text: first };
    ctx.frame(&mut partial, &mut app);
    ctx.frame(&mut partial, &mut app);
    app.text = second;
    ctx.frame(&mut partial, &mut app);

    let mut full = Offscreen::new(200.0, 120.0, 1.0).unwrap();
    let mut fresh = Context::new(theme);
    fresh.frame(&mut full, &mut Squeezed { text: second });
    let (a, b) = (partial.snapshot(), full.snapshot());
    let differ = a.pixels.iter().zip(&b.pixels).filter(|(x, y)| x != y).count();
    assert_eq!(differ, 0, "partial repaint left {differ} stale pixels");
}

/// In-place scroll-blit across single-, double- and triple-buffered targets (`age == 1, 2, 3`)
/// matches full redraws pixel for pixel, including cards, CJK text, scrollbars, live updates,
/// direction reversals, nested scroll areas and both touch and desktop wheel scrolling.
#[test]
fn scroll_blit_matches_full_redraw_pixel_for_pixel() {
    #[derive(Default)]
    struct ScrollPage {
        tick: u32,
    }
    impl App for ScrollPage {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::row().w_fill().h(36.0).px(12.0).bg(Color::hex(0xf3f4f6)))
                .children(|ui| {
                    ui.text("Header 顶部栏");
                });
            ui.scroll().fill().children(|ui| {
                ui.container(Style::column().p(12.0).gap(10.0).w_fill()).children(|ui| {
                    for i in 0..18 {
                        let bg = if i % 2 == 0 {
                            Color::hex(0xffffff)
                        } else {
                            Color::hex(0xf8fafc)
                        };
                        ui.container(
                            Style::column()
                                .w_fill()
                                .p(10.0)
                                .gap(4.0)
                                .bg(bg)
                                .rounded(8.0)
                                .border(1.0, Color::hex(0xe2e8f0)),
                        )
                        .children(|ui| {
                            ui.heading(format_args!("Card 卡片 #{i}"));
                            if i == 2 {
                                ui.text(format_args!("Live tick {}", self.tick));
                            } else {
                                ui.text(format_args!("中文测试内容 row {i}"));
                            }
                            if i % 3 == 0 {
                                ui.button(format_args!("Action {i}"));
                            }
                        });
                    }
                    ui.scroll().w_fill().h(90.0).children(|ui| {
                        for j in 0..12 {
                            ui.text(format_args!("Nested 嵌套行 {j}"));
                        }
                    });
                });
            });
        }
    }

    for &buffers in &[1usize, 2, 3] {
        let scales: &[f32] = if buffers == 1 {
            &[1.25_f32, 1.5_f32, 2.0_f32, 3.0_f32, 3.25_f32]
        } else {
            &[1.5_f32, 2.0_f32, 3.25_f32]
        };
        for &scale in scales {
            let mut partial = Offscreen::new(360.0, 520.0, scale).unwrap().with_buffers(buffers);
            let mut full = Offscreen::new(360.0, 520.0, scale).unwrap();
            let mut pctx = Context::new(Theme::light());
            let mut fctx = Context::new(Theme::light());
            let mut papp = ScrollPage::default();
            let mut fapp = ScrollPage::default();
            let start = std::time::Instant::now();
            let mut ms = 0u64;

            let mut step = |input: &dyn Fn(&mut Context), bump_tick: bool| -> FrameOutput {
                ms += 16;
                let time = Some(start + std::time::Duration::from_millis(ms));
                if bump_tick {
                    papp.tick += 1;
                    fapp.tick += 1;
                }
                pctx.input.time = time;
                input(&mut pctx);
                let out = pctx.frame(&mut partial, &mut papp);

                fctx.input.time = time;
                input(&mut fctx);
                full.invalidate();
                fctx.frame(&mut full, &mut fapp);

                let (a, b) = (partial.snapshot(), full.snapshot());
                let diff: Vec<usize> =
                    (0..a.pixels.len()).filter(|&i| a.pixels[i] != b.pixels[i]).collect();
                if let (Some(&first), Some(&last)) = (diff.first(), diff.last()) {
                    let w = a.width as usize;
                    panic!(
                        "buffers={buffers} scale={scale} ms={ms}: {} differing pixels from ({},{}) to ({},{})",
                        diff.len(),
                        first % w,
                        first / w,
                        last % w,
                        last / w,
                    );
                }
                out
            };

            // Warm up all rotating buffers.
            for _ in 0..(buffers + 1) {
                step(&|_| {}, false);
            }

            // Touch scroll down, up, exact reversal and zigzag with changing content inside scroll.
            let at = (180.0, 260.0);
            for (idx, dy) in [
                18.0, 23.4, 41.7, 12.1, -12.1, -19.3, -35.6, 55.0, -28.0, 28.0, 32.0,
            ]
            .into_iter()
            .enumerate()
            {
                let out = step(
                    &|c| {
                        c.input.pointer = Some(at);
                        c.input.scroll = dy;
                        c.input.touch_scroll = true;
                        c.input.down = true;
                    },
                    idx % 2 == 0,
                );
                // Scroll-blit should keep repainted area well below the full viewport.
                assert!(
                    out.damaged < 360.0 * 520.0 * 0.45,
                    "buffers={buffers} scale={scale} step {idx} damaged too much: {}",
                    out.damaged
                );
            }

            // Release and let inertia fling for several frames, then stop and settle across all buffers.
            step(
                &|c| {
                    c.input.released = true;
                    c.input.down = false;
                },
                false,
            );
            for i in 0..8 {
                step(
                    &|c| {
                        if i == 0 {
                            c.input.pointer = None;
                        }
                    },
                    false,
                );
            }

            // Desktop trackpad/wheel scroll (`touch_scroll == false`) with pointer hovering inside.
            for (idx, dy) in [24.0, 30.0, 26.0, -26.0, -18.0, 40.0].into_iter().enumerate() {
                step(
                    &|c| {
                        c.input.pointer = Some((120.0, 220.0));
                        c.input.scroll = dy;
                    },
                    idx == 2,
                );
            }
            // Idle catch-up frames after wheel scroll stops (scrollbar fade + hover settle).
            for _ in 0..6 {
                step(&|_| {}, false);
            }
        }
    }
}

#[path = "../examples/common/gallery.rs"]
mod gallery;

#[test]
fn gallery_scroll_blit_matches_full_redraw_with_insets() {
    let scale = 3.25_f32;
    let w = 1260.0 / scale;
    let h = 2720.0 / scale;
    let insets = cpui::Edges {
        top: 100.0 / scale,
        bottom: 91.0 / scale,
        left: 0.0,
        right: 0.0,
    };
    let mut partial = Offscreen::new(w, h, scale).unwrap();
    let mut full = Offscreen::new(w, h, scale).unwrap();
    let mut pctx = Context::new(Theme::light());
    let mut fctx = Context::new(Theme::light());
    pctx.set_insets(insets);
    fctx.set_insets(insets);
    let mut papp = gallery::Gallery::new();
    let mut fapp = gallery::Gallery::new();
    let start = std::time::Instant::now();
    let mut ms = 0u64;

    let mut step = |input: &dyn Fn(&mut Context)| {
        ms += 8;
        let time = Some(start + std::time::Duration::from_millis(ms));
        pctx.input.time = time;
        input(&mut pctx);
        pctx.frame(&mut partial, &mut papp);

        fctx.input.time = time;
        input(&mut fctx);
        full.invalidate();
        fctx.frame(&mut full, &mut fapp);

        let (a, b) = (partial.snapshot(), full.snapshot());
        let diff: Vec<usize> =
            (0..a.pixels.len()).filter(|&i| a.pixels[i] != b.pixels[i]).collect();
        if let (Some(&first), Some(&last)) = (diff.first(), diff.last()) {
            let pw = a.width as usize;
            panic!(
                "gallery ms={ms}: {} differing pixels from ({},{}) to ({},{})",
                diff.len(),
                first % pw,
                first / pw,
                last % pw,
                last / pw,
            );
        }
    };

    for _ in 0..4 {
        step(&|_| {});
    }
    let at = (w * 0.5, h * 0.5);
    // Fast downward scroll + fling
    for _ in 0..30 {
        step(&|c| {
            c.input.pointer = Some(at);
            c.input.scroll = 45.0;
            c.input.touch_scroll = true;
            c.input.down = true;
        });
    }
    step(&|c| {
        c.input.released = true;
        c.input.down = false;
    });
    for i in 0..40 {
        step(&|c| {
            if i == 0 {
                c.input.pointer = None;
            }
        });
    }
    // Fast upward scroll + fling
    for _ in 0..30 {
        step(&|c| {
            c.input.pointer = Some(at);
            c.input.scroll = -45.0;
            c.input.touch_scroll = true;
            c.input.down = true;
        });
    }
    step(&|c| {
        c.input.released = true;
        c.input.down = false;
    });
    for i in 0..40 {
        step(&|c| {
            if i == 0 {
                c.input.pointer = None;
            }
        });
    }
}

/// Desktop Retina (`2.0x`) multi-buffer (`with_buffers(2)` / `with_buffers(3)`, matching macOS
/// double/triple-buffered `IOSurface`) trackpad/wheel scrolling over `Gallery` matches full redraws
/// pixel for pixel.
#[test]
fn desktop_gallery_scroll_blit_matches_full_redraw_across_rotating_buffers() {
    let (w, h, scale) = (1040.0_f32, 760.0_f32, 2.0_f32);
    for &buffers in &[2usize, 3] {
        let mut partial = Offscreen::new(w, h, scale).unwrap().with_buffers(buffers);
        let mut full = Offscreen::new(w, h, scale).unwrap();
        let mut pctx = Context::new(Theme::light());
        let mut fctx = Context::new(Theme::light());
        let mut papp = gallery::Gallery::new();
        let mut fapp = gallery::Gallery::new();
        let start = std::time::Instant::now();
        let mut ms = 0u64;

        let mut step = |input: &dyn Fn(&mut Context)| -> FrameOutput {
            ms += 16;
            let time = Some(start + std::time::Duration::from_millis(ms));
            pctx.input.time = time;
            input(&mut pctx);
            let out = pctx.frame(&mut partial, &mut papp);

            fctx.input.time = time;
            input(&mut fctx);
            full.invalidate();
            fctx.frame(&mut full, &mut fapp);

            let (a, b) = (partial.snapshot(), full.snapshot());
            let diff: Vec<usize> =
                (0..a.pixels.len()).filter(|&i| a.pixels[i] != b.pixels[i]).collect();
            if let (Some(&first), Some(&last)) = (diff.first(), diff.last()) {
                let pw = a.width as usize;
                panic!(
                    "desktop gallery buffers={buffers} ms={ms}: {} differing pixels from ({},{}) to ({},{})",
                    diff.len(),
                    first % pw,
                    first / pw,
                    last % pw,
                    last / pw,
                );
            }
            out
        };

        for _ in 0..(buffers + 3) {
            step(&|_| {});
        }
        // Smooth desktop trackpad scroll down, reverse, then stop with pointer inside the page.
        let at = (w * 0.5, h * 0.5);
        for dy in [
            18.5, 24.0, 32.5, 40.0, 28.0, 22.0, 16.0, -16.0, -30.5, -24.0, -12.0, 0.0, 0.0, 0.0,
        ] {
            step(&|c| {
                c.input.pointer = Some(at);
                c.input.scroll = dy;
            });
        }
        // Move pointer away and settle remaining frames.
        for _ in 0..4 {
            step(&|c| c.input.pointer = None);
        }
    }
}

/// Virtual lists crossing row boundaries keep scroll-blit active (avoiding full repaints) across
/// single-, double- and triple-buffered targets, including a footer placed after the list.
#[test]
fn virtual_list_scroll_blit_matches_full_redraw_across_row_boundaries() {
    struct ListPage;
    impl App for ListPage {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::row().w_fill().h(32.0).px(12.0).bg(Color::hex(0xf1f5f9)))
                .children(|ui| {
                    ui.text("Header");
                });
            ui.list(1000).row_height(28.0).fill().show(|ui, i| {
                let bg = if i % 2 == 0 {
                    Color::hex(0xffffff)
                } else {
                    Color::hex(0xf8fafc)
                };
                ui.container(Style::row().fill().px(12.0).gap(8.0).bg(bg)).children(|ui| {
                    ui.text(format_args!("Row #{i} 第 {i} 行"));
                });
            });
            ui.container(Style::row().w_fill().h(24.0).px(12.0).bg(Color::hex(0xe2e8f0)))
                .children(|ui| {
                    ui.text("Footer");
                });
        }
    }

    let (w, h, scale) = (480.0_f32, 360.0_f32, 2.0_f32);
    for &buffers in &[1usize, 2, 3] {
        let mut partial = Offscreen::new(w, h, scale).unwrap().with_buffers(buffers);
        let mut full = Offscreen::new(w, h, scale).unwrap();
        let mut pctx = Context::new(Theme::light());
        let mut fctx = Context::new(Theme::light());
        let start = std::time::Instant::now();
        let mut ms = 0u64;

        let mut step = |dy: f32| -> FrameOutput {
            ms += 16;
            let time = Some(start + std::time::Duration::from_millis(ms));
            for ctx in [&mut pctx, &mut fctx] {
                ctx.input.time = time;
                ctx.input.pointer = Some((240.0, 180.0));
                ctx.input.scroll = dy;
            }
            let out = pctx.frame(&mut partial, &mut ListPage);
            full.invalidate();
            fctx.frame(&mut full, &mut ListPage);

            let (a, b) = (partial.snapshot(), full.snapshot());
            let diff: Vec<usize> =
                (0..a.pixels.len()).filter(|&i| a.pixels[i] != b.pixels[i]).collect();
            assert!(
                diff.is_empty(),
                "buffers={buffers} ms={ms}: {} differing pixels",
                diff.len()
            );
            out
        };

        for _ in 0..(buffers + 2) {
            step(0.0);
        }
        // Scroll across multiple 28 px row boundaries down and back up.
        for dy in [
            7.0, 7.0, 7.0, 7.0, 14.0, 35.0, 7.0, -7.0, -28.0, -14.0, 0.0, 0.0,
        ] {
            let out = step(dy);
            assert!(
                out.damaged < w * h * 0.45,
                "buffers={buffers} dy={dy} damaged too much: {}",
                out.damaged
            );
        }
    }
}
