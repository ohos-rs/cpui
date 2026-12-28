//! Floating panels.

use crate::common::sized;
use cpui::{App, Key, Rect, Ui};
use cpui_test::{Harness, Role};

struct Page {
    at: (f32, f32),
    size: (f32, f32),
    open: bool,
    viewport: Option<Rect>,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.open {
            return;
        }
        let panel = ui.floating_panel(&mut self.at).title("Layers").closable();
        let (_, response) = panel.resizable(&mut self.size).children_with_viewport(|ui, view| {
            self.viewport = view;
            ui.button("Hide");
        });
        self.open = !response.closed();
    }
}

fn page() -> Harness<Page> {
    let app = Page {
        at: (40.0, 30.0),
        size: (200.0, 120.0),
        open: true,
        viewport: None,
    };
    sized(app, 600.0, 400.0)
}

#[test]
fn the_title_bar_moves_the_panel_inside_the_window() {
    let mut harness = page();
    let bar = harness.get(Role::TitleBar, "Layers").center();
    // The bar is taken where it is, so the panel moves by the pointer's distance.
    harness.drag_at(bar, (bar.0 + 100.0, bar.1 + 50.0));
    assert_eq!(harness.app.at, (140.0, 80.0));
    let at = harness.get(Role::Dialog, "Layers").node.bounds().unwrap();
    assert_eq!((at.x0, at.y0), (140.0, 80.0));
    let view = harness.app.viewport.unwrap();
    let header = harness.get(Role::TitleBar, "Layers").rect();
    let button = harness.get(Role::Button, "Hide").rect();
    assert!(view.y >= header.bottom());
    assert_eq!(view.intersect(button), button);

    let bar = harness.get(Role::TitleBar, "Layers").center();
    harness.drag_at(bar, (-500.0, 900.0));
    assert_eq!(
        harness.app.at,
        (4.0, 400.0 - 4.0 - 120.0),
        "it stays inside the window"
    );

    harness.click(Role::Button, "Close");
    assert!(!harness.app.open, "the close button tells the app");
}

#[test]
fn the_edges_resize_the_panel_down_to_its_minimum() {
    let mut harness = page();
    // The bottom right corner: the size follows the pointer.
    harness.drag_at((238.0, 148.0), (338.0, 198.0));
    assert_eq!(
        (harness.app.at, harness.app.size),
        ((40.0, 30.0), (300.0, 170.0))
    );

    // The top left corner, taken far in: the opposite corner stays, at the minimum size.
    harness.drag_at((41.0, 31.0), (900.0, 900.0));
    assert_eq!(harness.app.size, (160.0, 96.0));
    assert_eq!(harness.app.at, (40.0 + 300.0 - 160.0, 30.0 + 170.0 - 96.0));

    // Shift with an arrow on the title bar resizes from the keyboard.
    harness.click(Role::TitleBar, "Layers");
    harness.hold_shift(true);
    harness.key(Key::Right);
    assert_eq!(harness.app.size.0, 176.0);
}

/// A panel against the right margin stays against it when the window narrows by a pixel.
#[test]
fn a_panel_at_the_edge_stays_against_it_when_the_window_shrinks() {
    let mut harness = sized(
        Page {
            at: (396.0, 80.0),
            size: (200.0, 120.0),
            open: true,
            viewport: None,
        },
        600.0,
        400.0,
    );
    let left =
        |harness: &Harness<Page>| harness.get(Role::Dialog, "Layers").node.bounds().unwrap().x0;
    assert_eq!(left(&harness), 396.0);
    harness.resize(599.0, 400.0);
    assert_eq!(left(&harness), 395.0);
}
