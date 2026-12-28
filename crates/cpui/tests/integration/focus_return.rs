//! Focus goes back where it was once a popup, a dialog or a revealed subtree closes.

use std::time::Duration;

use crate::common::sized;
use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
use cpui::{App, Key, Response, Style, Ui};
use cpui_test::{Harness, Setup};

#[derive(Default)]
struct Page {
    fruit: usize,
    /// Declares the dialog's trigger, so that a test can take it away.
    trigger: bool,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(8)).children(|ui| {
            ui.select(
                &mut self.fruit,
                &[(0, "Apple"), (1, "Banana"), (2, "Cherry")],
            );
            let more = ui.button("More").response();
            ui.popover(&more).children(|ui| {
                ui.button("Inside");
            });
            // Keyed, so that taking it away leaves the ids of the others alone.
            let rename = self.trigger && ui.key("rename", |ui| ui.button("Rename").clicked());
            if rename {
                ui.open_dialog("rename");
            }
            ui.dialog("rename").title("Rename").children(|ui| {
                ui.button("Keep");
                if ui.button("Done").clicked() {
                    ui.close_dialog("rename");
                }
            });
            if ui.button("Delete").clicked() {
                ui.open_dialog("delete");
            }
            let _ = ui.alert_dialog("delete", "Delete?").confirm("Yes").confirmed();
            if ui.button("Goal").clicked() {
                ui.open_dialog("goal");
            }
            ui.drawer("goal").title("Goal").children(|ui| {
                ui.button("Set");
            });
        });
    }
}

fn page() -> Harness<Page> {
    let page = Page {
        trigger: true,
        ..Page::default()
    };
    sized(page, 600.0, 500.0)
}

fn dialogs(harness: &Harness<Page>) -> usize {
    harness.all(Role::Dialog).len() + harness.all(Role::AlertDialog).len()
}

#[test]
fn escape_from_a_select_list_entered_with_the_arrows_returns_to_the_select() {
    let mut harness = page();
    harness.key(Key::Tab);
    assert_eq!(harness.focused(), Some(harness.only(Role::ComboBox)));
    harness.key(Key::Enter);
    harness.frame();
    harness.key(Key::Down);
    harness.frame();
    assert_ne!(
        harness.focused(),
        Some(harness.only(Role::ComboBox)),
        "the arrows move focus into the list"
    );
    harness.key(Key::Escape);
    harness.frame();
    assert!(harness.all(Role::ListBox).is_empty());
    assert_eq!(harness.focused(), Some(harness.only(Role::ComboBox)));
}

#[test]
fn escape_from_a_popover_returns_to_its_trigger() {
    let mut harness = page();
    harness.click(Role::Button, "More");
    harness.frame();
    harness.click(Role::Button, "Inside");
    harness.frame();
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Inside")));
    harness.key(Key::Escape);
    harness.frame();
    assert!(harness.find(Role::Button, "Inside").is_none());
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "More")));
}

#[test]
fn a_dialog_returns_focus_to_its_trigger_however_it_closes() {
    let mut harness = page();
    harness.click(Role::Button, "Rename");
    harness.frame();
    harness.click(Role::Button, "Keep");
    harness.frame();
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Keep")));
    harness.key(Key::Escape);
    harness.frame();
    assert_eq!(dialogs(&harness), 0);
    assert_eq!(
        harness.focused(),
        Some(harness.get(Role::Button, "Rename")),
        "after Escape"
    );

    harness.click(Role::Button, "Rename");
    harness.frame();
    harness.click(Role::Button, "Done");
    harness.frame();
    assert_eq!(dialogs(&harness), 0);
    assert_eq!(
        harness.focused(),
        Some(harness.get(Role::Button, "Rename")),
        "after its button"
    );

    harness.click(Role::Button, "Rename");
    harness.frame();
    harness.click_at((590.0, 490.0));
    harness.frame();
    assert_eq!(dialogs(&harness), 0);
    assert_eq!(
        harness.focused(),
        Some(harness.get(Role::Button, "Rename")),
        "after the scrim"
    );
}

#[test]
fn a_dialog_whose_trigger_is_gone_leaves_focus_alone() {
    let mut harness = page();
    harness.click(Role::Button, "Rename");
    harness.frame();
    harness.app.trigger = false;
    harness.frame();
    harness.key(Key::Escape);
    harness.frame();
    assert_eq!(dialogs(&harness), 0);
    assert_eq!(harness.focused(), None, "nothing is focused");
}

#[test]
fn an_alert_dialog_and_a_drawer_return_focus_to_their_triggers() {
    let mut harness = page();
    harness.key(Key::Tab);
    harness.key(Key::Tab);
    harness.key(Key::Tab);
    harness.key(Key::Tab);
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Delete")));
    harness.key(Key::Enter);
    harness.frame();
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Yes")));
    harness.key(Key::Enter);
    harness.frame();
    assert_eq!(dialogs(&harness), 0);
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Delete")));

    harness.click(Role::Button, "Goal");
    harness.frame();
    harness.click(Role::Button, "Set");
    harness.key(Key::Escape);
    harness.frame();
    assert_eq!(dialogs(&harness), 0);
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Goal")));
}

struct Tools {
    open: bool,
    restore: bool,
    clicks: u32,
    builds: u32,
    shown: Option<f32>,
    trigger: Option<Response>,
}

impl App for Tools {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.shown = None;
        ui.container(Style::column().p(20).gap(8)).children(|ui| {
            let trigger = ui.button("Tools").response();
            self.trigger = Some(trigger);
            if trigger.clicked() {
                self.open = !self.open;
            }
            ui.button("Outside");
            let mut reveal = ui.reveal("tools", self.open);
            if self.restore {
                reveal = reveal.restore_focus(&trigger);
            }
            let _ = reveal.children(|ui, shown| {
                self.builds += 1;
                self.shown = Some(shown);
                ui.column().opacity(shown).children(|ui| {
                    if ui.button("Pin").clicked() {
                        self.clicks += 1;
                    }
                });
            });
        });
    }
}

fn tools(restore: bool, motion: bool) -> Harness<Tools> {
    let app = Tools {
        open: true,
        restore,
        clicks: 0,
        builds: 0,
        shown: None,
        trigger: None,
    };
    let setup = Setup::new().size(400, 300).motion(motion);
    let mut harness = Harness::with(setup, app);
    harness.settle();
    harness
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn a_reveal_closes_inert_while_drawn_and_resumes_from_its_progress() {
    let mut harness = tools(false, true);
    assert_eq!(harness.app.shown, Some(1.0));
    let pin = harness.get(Role::Button, "Pin").center();
    let pin_id = harness.get(Role::Button, "Pin").id;

    harness.app.open = false;
    harness.advance(ms(16));
    let fading = harness.app.shown.expect("still drawn while it fades out");
    assert!(fading > 0.0 && fading < 1.0, "{fading}");
    assert!(harness.find(Role::Button, "Pin").is_none());
    // A click there reaches nothing in it.
    let clicks = harness.app.clicks;
    harness.click_at(pin);
    assert_eq!(harness.app.clicks, clicks);
    // Neither does assistive technology find it, or Tab reach it.
    assert!(!harness.ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: pin_id,
        data: None,
    }));
    harness.click(Role::Button, "Outside");
    assert_eq!(
        harness.focused(),
        Some(harness.get(Role::Button, "Outside"))
    );
    harness.key(Key::Tab);
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Tools")));

    // Reopening while it fades resumes from where it is.
    harness.app.open = true;
    harness.advance(ms(16));
    let resumed = harness.app.shown.expect("reopened");
    assert!(resumed > fading && resumed < 1.0, "{fading} -> {resumed}");
    assert!(harness.find(Role::Button, "Pin").is_some());
    harness.click(Role::Button, "Pin");
    assert_eq!(harness.app.clicks, clicks + 1);

    // Once fully hidden it is no longer built.
    harness.app.open = false;
    harness.settle();
    assert_eq!(harness.app.shown, None);
    let builds = harness.app.builds;
    harness.frame();
    assert_eq!(harness.app.builds, builds);
}

#[test]
fn a_reveal_restores_focus_inside_and_preserves_it_outside() {
    let mut harness = tools(true, true);
    // Focus outside is kept.
    harness.click(Role::Button, "Outside");
    harness.app.open = false;
    harness.advance(ms(16));
    assert_eq!(
        harness.focused(),
        Some(harness.get(Role::Button, "Outside"))
    );

    // Focus inside goes back to the trigger when the caller asks.
    harness.app.open = true;
    harness.settle();
    harness.click(Role::Button, "Pin");
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Pin")));
    harness.app.open = false;
    harness.advance(ms(16));
    assert_eq!(harness.focused(), Some(harness.get(Role::Button, "Tools")));

    // Without a trigger, focus inside is cleared.
    harness.app.open = true;
    harness.settle();
    harness.click(Role::Button, "Pin");
    harness.app.restore = false;
    harness.app.open = false;
    harness.advance(ms(16));
    assert_eq!(harness.focused(), None);
}

#[test]
fn a_reveal_without_motion_closes_at_once() {
    let mut harness = tools(false, false);
    assert_eq!(harness.app.shown, Some(1.0));
    harness.app.open = false;
    harness.frame();
    assert_eq!(harness.app.shown, None);
    assert!(harness.find(Role::Button, "Pin").is_none());
}
