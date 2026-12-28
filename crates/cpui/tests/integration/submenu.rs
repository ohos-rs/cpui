//! Nested submenus in menu bars, context menus, dropdown menus and popovers.

use std::time::Duration;

use crate::common::sized;
use cpui::accesskit::Role;
use cpui::{App, Key, Style, Ui};
use cpui_test::Harness;

#[derive(Default)]
struct MenuApp {
    open: Vec<&'static str>,
    chosen: Option<&'static str>,
    wrap: bool,
}

impl App for MenuApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.open.clear();
        ui.menu_bar().children(|ui| {
            let file = ui.menu("File").children(|ui| {
                if ui.menu_item("New").clicked() {
                    self.chosen = Some("New");
                }
                let recent = ui.submenu("Open Recent").children(|ui| {
                    if ui.menu_item("main.rs").clicked() {
                        self.chosen = Some("main.rs");
                    }
                    let older = ui.submenu("Older").children(|ui| {
                        if ui.menu_item("archive.rs").clicked() {
                            self.chosen = Some("archive.rs");
                        }
                        if ui.menu_item("Wrap").checked(self.wrap).clicked() {
                            self.wrap = !self.wrap;
                        }
                    });
                    if older.is_some() {
                        self.open.push("Older");
                    }
                });
                if recent.is_some() {
                    self.open.push("Open Recent");
                }
                let export = ui.submenu("Export").children(|ui| {
                    if ui.menu_item("PDF").clicked() {
                        self.chosen = Some("PDF");
                    }
                });
                if export.is_some() {
                    self.open.push("Export");
                }
                let locked = ui.submenu("Locked").disabled(true).children(|ui| {
                    ui.menu_item("Hidden");
                });
                if locked.is_some() {
                    self.open.push("Locked");
                }
            });
            if file.is_some() {
                self.open.push("File");
            }
            let edit = ui.menu("Edit").children(|ui| {
                if ui.menu_item("Undo").clicked() {
                    self.chosen = Some("Undo");
                }
            });
            if edit.is_some() {
                self.open.push("Edit");
            }
        });
        ui.column().p(20).children(|ui| {
            ui.text("Document");
        });
    }
}

fn menu_app() -> Harness<MenuApp> {
    sized(MenuApp::default(), 700.0, 400.0)
}

fn hover<A: App>(harness: &mut Harness<A>, label: &str) {
    hover_at(harness, harness.get(Role::MenuItem, label).center());
}

fn hover_at<A: App>(harness: &mut Harness<A>, at: (f32, f32)) {
    harness.move_to(at);
    harness.frame();
}

#[test]
fn hovering_opens_a_submenu_and_moving_to_another_row_switches() {
    let mut harness = menu_app();
    harness.click(Role::MenuItem, "File");
    hover(&mut harness, "Locked");
    assert_eq!(
        harness.app.open,
        ["File"],
        "a disabled submenu does not open"
    );
    // The arrow is at the end of the row.
    let row = harness.get(Role::MenuItem, "Open Recent").node.bounds().unwrap();
    hover_at(
        &mut harness,
        (row.x1 as f32 - 13.0, (row.y0 + row.y1) as f32 / 2.0),
    );
    assert_eq!(harness.app.open, ["Open Recent", "File"]);
    // A move straight down to another row takes over at once.
    let arrow = (row.x1 as f32 - 13.0, (row.y0 + row.y1) as f32 / 2.0);
    hover_at(&mut harness, (arrow.0, row.y1 as f32 + 20.0));
    assert_eq!(harness.app.open, ["Export", "File"]);
    // So does a move away from the open panel onto a leaf row, closing the menu chain's submenu.
    hover_at(&mut harness, arrow);
    assert_eq!(harness.app.open, ["Open Recent", "File"]);
    hover(&mut harness, "New");
    assert_eq!(harness.app.open, ["File"]);
}

#[derive(Default)]
struct Travel;

impl App for Travel {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.menu_bar().children(|ui| {
            ui.menu("File").children(|ui| {
                ui.submenu("Recent").children(|ui| {
                    for i in 0..6 {
                        ui.menu_item(format!("File {i}"));
                    }
                });
                ui.submenu("Export").children(|ui| {
                    ui.menu_item("PDF");
                });
            });
        });
    }
}

#[test]
fn a_diagonal_to_a_submenu_panel_keeps_it_open_while_a_vertical_move_switches() {
    let mut harness = sized(Travel, 700.0, 400.0);
    harness.click(Role::MenuItem, "File");
    let recent = harness.get(Role::MenuItem, "Recent").rect();
    let start = (recent.x + 12.0, recent.y + recent.h / 2.0);
    harness.move_to(start);
    harness.frame();
    let child = harness.get(Role::MenuItem, "File 5").rect();
    let child_center = (child.x + child.w / 2.0, child.y + child.h / 2.0);
    let export = harness.get(Role::MenuItem, "Export").rect();

    // A slow diagonal toward the child panel crosses Export without taking over.
    let mut at = (start.0, export.y + 3.0);
    for step in 0..=4 {
        if step > 0 {
            harness.advance(Duration::from_millis(80));
        }
        at.0 = recent.x + recent.w * (0.43 + 0.11 * step as f32);
        at.1 = export.y + 4.0 + step as f32 * 4.0;
        assert!(export.contains(at.0, at.1), "{at:?}");
        harness.move_to(at);
        assert!(
            harness.find(Role::MenuItem, "File 5").is_some(),
            "Recent stayed open at step {step}"
        );
    }
    // Reaching the child panel keeps it open.
    harness.move_to(child_center);
    assert!(harness.find(Role::MenuItem, "File 5").is_some());

    // A move straight down from Recent takes over at once.
    harness.move_to(start);
    harness.move_to((start.0, export.y + export.h / 2.0));
    assert!(harness.find(Role::MenuItem, "PDF").is_some());
    assert!(harness.find(Role::MenuItem, "File 5").is_none());

    // Entering the triangle and resting there takes over after the delay.
    harness.move_to(start);
    assert!(harness.find(Role::MenuItem, "File 5").is_some());
    let inside = (start.0 + 60.0, export.y + 6.0);
    harness.move_to(inside);
    assert!(harness.find(Role::MenuItem, "File 5").is_some());
    harness.advance(Duration::from_millis(300));
    assert!(harness.find(Role::MenuItem, "PDF").is_some());

    // A click takes over at once, even mid-travel.
    harness.move_to(start);
    harness.move_to(inside);
    assert!(harness.find(Role::MenuItem, "File 5").is_some());
    harness.click_at(inside);
    assert!(harness.find(Role::MenuItem, "PDF").is_some());

    // Travelling past the limit inside the triangle takes over too.
    harness.move_to(start);
    let mut far = inside;
    for _ in 0..10 {
        harness.advance(Duration::from_millis(80));
        far.0 += 4.0;
        harness.move_to(far);
    }
    assert!(harness.find(Role::MenuItem, "PDF").is_some());
}

#[derive(Default)]
struct LeftOpening;

impl App for LeftOpening {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::row().w_fill().p(8)).children(|ui| {
            ui.spacer();
            let open = ui.button("Open").response();
            ui.dropdown_menu(&open).children(|ui| {
                ui.submenu("Recent").children(|ui| {
                    for i in 0..6 {
                        ui.menu_item(format!("File {i}"));
                    }
                });
                ui.submenu("Export").children(|ui| {
                    ui.menu_item("PDF");
                });
            });
        });
    }
}

#[test]
fn a_left_opening_submenu_keeps_open_along_its_triangle() {
    let mut harness = sized(LeftOpening, 600.0, 300.0);
    harness.click(Role::Button, "Open");
    harness.frame();
    let recent = harness.get(Role::MenuItem, "Recent").rect();
    let export = harness.get(Role::MenuItem, "Export").rect();
    let start = (recent.x + recent.w - 12.0, recent.y + recent.h / 2.0);
    harness.move_to(start);
    harness.frame();
    let child = harness.get(Role::MenuItem, "File 5").rect();
    assert!(
        child.x + child.w <= recent.x,
        "child panel is left: {child:?}, {recent:?}"
    );
    // A slow diagonal left toward the child panel crosses Export without taking over.
    let mut at = (start.0, export.y + 3.0);
    for step in 0..=4 {
        if step > 0 {
            harness.advance(Duration::from_millis(80));
        }
        at.0 = recent.x + recent.w * (0.57 - 0.11 * step as f32);
        at.1 = export.y + 4.0 + step as f32 * 4.0;
        assert!(export.contains(at.0, at.1), "{at:?}");
        harness.move_to(at);
        assert!(
            harness.find(Role::MenuItem, "File 5").is_some(),
            "Recent stayed open at step {step}"
        );
    }
    // A move straight down switches at once.
    harness.move_to(start);
    harness.move_to((start.0, export.y + export.h / 2.0));
    assert!(harness.find(Role::MenuItem, "PDF").is_some());
}

#[test]
fn choosing_in_deep_submenu_closes_whole_chain_while_checked_keeps_it_open() {
    let mut harness = menu_app();
    harness.click(Role::MenuItem, "File");
    hover(&mut harness, "Open Recent");
    hover(&mut harness, "Older");
    assert_eq!(harness.app.open, ["Older", "Open Recent", "File"]);

    // Clicking a checked item inside a nested submenu keeps the whole chain open.
    harness.click(Role::MenuItemCheckBox, "Wrap");
    harness.frame();
    assert!(harness.app.wrap);
    assert_eq!(harness.app.open, ["Older", "Open Recent", "File"]);

    // Clicking a leaf item closes all three levels.
    harness.click(Role::MenuItem, "archive.rs");
    harness.frame();
    assert_eq!(harness.app.chosen, Some("archive.rs"));
    assert!(harness.app.open.is_empty());
}

#[test]
fn right_opens_submenu_and_left_or_escape_closes_one_level_at_a_time() {
    let mut harness = menu_app();
    harness.click(Role::MenuItem, "File");
    // Move to "Open Recent" (second item).
    harness.key(Key::Down);
    harness.key(Key::Down);
    assert_eq!(harness.focused().unwrap().name(), Some("Open Recent"));

    // Right opens the submenu instead of switching to Edit, and focuses its first item.
    harness.key(Key::Right);
    assert_eq!(harness.app.open, ["Open Recent", "File"]);
    assert_eq!(harness.focused().unwrap().name(), Some("main.rs"));

    // Navigate to nested "Older" and open it with Right.
    harness.key(Key::Down);
    assert_eq!(harness.focused().unwrap().name(), Some("Older"));
    harness.key(Key::Right);
    assert_eq!(harness.app.open, ["Older", "Open Recent", "File"]);
    assert_eq!(harness.focused().unwrap().name(), Some("archive.rs"));

    // Left closes only "Older" and returns focus to its trigger.
    harness.key(Key::Left);
    assert_eq!(harness.app.open, ["Open Recent", "File"]);
    assert_eq!(harness.focused().unwrap().name(), Some("Older"));

    // Escape closes only "Open Recent" and returns focus to its trigger.
    harness.key(Key::Escape);
    assert_eq!(harness.app.open, ["File"]);
    assert_eq!(harness.focused().unwrap().name(), Some("Open Recent"));

    // With no submenu open, Left now cycles to Edit in the menu bar.
    harness.key(Key::Left);
    assert_eq!(harness.app.open, ["Edit"]);
}

#[derive(Default)]
struct PopoverSubmenu {
    chosen: Option<&'static str>,
}

impl App for PopoverSubmenu {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let trigger = ui.button("Actions").response();
            ui.popover(&trigger).children(|ui| {
                ui.submenu("Export").children(|ui| {
                    if ui.menu_item("SVG").clicked() {
                        self.chosen = Some("SVG");
                    }
                });
            });
        });
    }
}

#[test]
fn submenu_works_inside_popover() {
    let mut harness = sized(PopoverSubmenu::default(), 600.0, 300.0);
    harness.click(Role::Button, "Actions");
    harness.frame();
    hover(&mut harness, "Export");
    harness.click(Role::MenuItem, "SVG");
    harness.frame();
    assert_eq!(harness.app.chosen, Some("SVG"));
    assert!(
        harness.all(Role::Menu).is_empty(),
        "popover and submenu closed after choosing"
    );
}
