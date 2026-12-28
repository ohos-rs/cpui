//! Dropdown menus: a click on the trigger opens and closes one, a choice or Escape closes it and
//! returns focus to the trigger, and the arrow keys move between items.

use std::time::Duration;

use crate::common::{highlight, row_span, window};
use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
use cpui::{App, Key, Style, Ui};
use cpui_test::{Harness, Setup};

#[derive(Default)]
struct Page {
    renamed: u32,
    deleted: u32,
    bold: bool,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let more = ui.button("More").response();
            ui.dropdown_menu(&more).children(|ui| {
                self.renamed += u32::from(ui.menu_item("Rename").clicked());
                self.deleted += u32::from(ui.menu_item("Delete").danger().clicked());
                let bold = ui.menu_item("Bold").description("Heavier text").checked(self.bold);
                if bold.clicked() {
                    self.bold = !self.bold;
                }
                ui.menu_item("Paste").disabled(true);
            });
        });
    }
}

fn is_open(harness: &Harness<Page>) -> bool {
    !harness.all(Role::Menu).is_empty()
}

#[test]
fn a_click_opens_it_and_a_choice_closes_it() {
    let mut harness = window(Page::default());
    assert!(!is_open(&harness));
    harness.click(Role::Button, "More");
    harness.frame();
    assert!(is_open(&harness));
    harness.click(Role::MenuItem, "Rename");
    harness.frame();
    assert_eq!((harness.app.renamed, harness.app.deleted), (1, 0));
    assert!(!is_open(&harness));
    assert_eq!(
        harness.focused().unwrap().name(),
        Some("More"),
        "focus is back on the trigger"
    );
}

#[test]
fn a_second_click_or_escape_closes_it() {
    let mut harness = window(Page::default());
    harness.click(Role::Button, "More");
    harness.frame();
    harness.click(Role::Button, "More");
    harness.frame();
    assert!(!is_open(&harness));
    harness.click(Role::Button, "More");
    harness.frame();
    harness.key(Key::Escape);
    harness.frame();
    assert!(!is_open(&harness));
    assert_eq!(harness.focused().unwrap().name(), Some("More"));
}

#[test]
fn arrows_move_between_items_and_enter_chooses() {
    let mut harness = window(Page::default());
    harness.click(Role::Button, "More");
    harness.frame();
    harness.key(Key::Down);
    harness.key(Key::Down);
    assert_eq!(harness.focused().unwrap().name(), Some("Delete"));
    harness.key(Key::Up);
    assert_eq!(harness.focused().unwrap().name(), Some("Rename"));
    harness.key(Key::Enter);
    harness.frame();
    assert_eq!((harness.app.renamed, harness.app.deleted), (1, 0));
    assert!(!is_open(&harness));
}

#[test]
fn a_checked_item_switches_and_leaves_the_menu_open() {
    let mut harness = window(Page::default());
    harness.click(Role::Button, "More");
    harness.frame();
    let bold = harness.get(Role::MenuItemCheckBox, "Bold").node;
    assert_eq!(bold.toggled(), Some(cpui::accesskit::Toggled::False));
    assert_eq!(bold.description(), Some("Heavier text"));
    harness.click(Role::MenuItemCheckBox, "Bold");
    harness.frame();
    assert!(harness.app.bold && is_open(&harness));
    let bold = harness.get(Role::MenuItemCheckBox, "Bold").node;
    assert_eq!(bold.toggled(), Some(cpui::accesskit::Toggled::True));
    // A screen reader reads its text once, and switches and focuses it as a button.
    assert!(bold.children().is_empty() && bold.supports_action(Action::Focus));
    let request = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: harness.get(Role::MenuItemCheckBox, "Bold").id,
        data: None,
    };
    assert!(harness.ctx.accessibility_action(request));
    harness.frame();
    harness.frame();
    assert!(!harness.app.bold && is_open(&harness));
}

#[test]
fn a_disabled_item_cannot_be_chosen() {
    let mut harness = window(Page::default());
    harness.click(Role::Button, "More");
    harness.frame();
    assert!(harness.get(Role::MenuItem, "Paste").node.is_disabled());
    harness.click(Role::MenuItem, "Paste");
    harness.frame();
    assert!(is_open(&harness), "the click chose nothing");
}

#[test]
fn letting_go_on_an_item_after_pressing_the_trigger_chooses_it() {
    let mut harness = window(Page::default());
    harness.press_at(harness.get(Role::Button, "More").center());
    assert!(is_open(&harness), "open while the button is held");
    let item = harness.get(Role::MenuItem, "Rename").center();
    harness.move_to(item);
    harness.release_at(item);
    assert_eq!(harness.app.renamed, 1);
    assert!(!is_open(&harness));
}

#[test]
fn the_highlight_follows_the_focused_item_and_enter_chooses_it_at_once() {
    let mut harness = Harness::with(Setup::new().size(400, 300).motion(true), Page::default());
    harness.click(Role::Button, "More");
    harness.settle();
    let rename = harness.get(Role::MenuItem, "Rename").rect();
    let panel = harness.only(Role::Menu).rect();
    let x = rename.x + 5.0;
    let span = |harness: &Harness<Page>| highlight(harness, x, panel.y, panel.bottom());
    assert_eq!(span(&harness), None, "no item is active yet");
    harness.key(Key::Down);
    assert_eq!(
        span(&harness),
        row_span(rename),
        "the first item shows at once"
    );
    harness.key(Key::Down);
    assert_eq!(span(&harness), row_span(rename), "no time has passed");
    harness.key(Key::Enter);
    assert_eq!((harness.app.renamed, harness.app.deleted), (0, 1));
}

#[test]
fn reversing_retargets_the_highlight_from_where_it_is() {
    let mut harness = Harness::with(Setup::new().size(400, 300).motion(true), Page::default());
    harness.click(Role::Button, "More");
    harness.settle();
    let rename = harness.get(Role::MenuItem, "Rename").rect();
    let delete = harness.get(Role::MenuItem, "Delete").rect();
    let panel = harness.only(Role::Menu).rect();
    let x = rename.x + 5.0;
    let span = |harness: &Harness<Page>| highlight(harness, x, panel.y, panel.bottom());
    harness.key(Key::Down);
    harness.key(Key::Down);
    harness.advance(Duration::from_millis(50));
    let moving = span(&harness).expect("the highlight is moving");
    assert!(
        moving.0 > rename.y && moving.0 < delete.y,
        "between items: {moving:?}"
    );
    harness.key(Key::Up);
    assert_eq!(
        span(&harness),
        Some(moving),
        "it carries on from where it is"
    );
    harness.advance(Duration::from_millis(400));
    assert_eq!(span(&harness), row_span(rename));
}

#[test]
fn the_highlight_fits_rows_of_different_heights_without_motion() {
    let mut harness = window(Page::default());
    harness.click(Role::Button, "More");
    harness.frame();
    let rename = harness.get(Role::MenuItem, "Rename").rect();
    let bold = harness.get(Role::MenuItemCheckBox, "Bold").rect();
    assert!(bold.h > rename.h, "a description makes its row taller");
    let panel = harness.only(Role::Menu).rect();
    let x = rename.x + 5.0;
    for _ in 0..3 {
        harness.key(Key::Down);
    }
    assert_eq!(
        highlight(&harness, x, panel.y, panel.bottom()),
        row_span(bold)
    );
    harness.key(Key::Up);
    let delete = harness.get(Role::MenuItem, "Delete").rect();
    assert_eq!(
        highlight(&harness, x, panel.y, panel.bottom()),
        row_span(delete)
    );
}
