use super::{Action, SetupChoice, Studio, tools};
use crate::ui::rgb;
use gpui::prelude::*;
use gpui::{Context, Div, KeyDownEvent, Stateful, Styled};

// Keep displayed labels and keyboard order together. The toolbar follows
// project actions so the first Tab always reaches New project.
pub(super) const START: [(&str, Action); 7] = [
    ("New clothing pack", Action::New),
    ("Open project", Action::Open),
    ("Quick preview", Action::QuickLook),
    ("Import FiveM resource", Action::FromFiveM),
    ("Import ZIP / RPF", Action::ImportArchive),
    ("Whole grzy / Durty project", Action::FromClothProject),
    ("Pick garments from a Durty project", Action::PickDurty),
];

pub(super) const SETUP_TOOLS: [(&str, Action); 4] = [
    ("Tags and groups", Action::Tool(tools::Tool::TagCatalog)),
    (
        "Assign makeup file",
        Action::Tool(tools::Tool::AssignMakeup),
    ),
    ("Tattoo editor", Action::Tool(tools::Tool::TattooPanel)),
    ("Project settings", Action::SettingsSection(1)),
];

fn welcome_actions(recent_count: usize, resume: bool) -> Vec<Action> {
    let mut list: Vec<_> = START.iter().map(|&(_, action)| action).collect();
    if recent_count == 0 && resume {
        list.push(Action::Resume);
    }
    list.extend((0..recent_count).map(Action::Recent));
    list.extend([Action::Commands, Action::OpenSettings]);
    list
}

fn inspector_actions() -> &'static [(&'static str, Action)] {
    use tools::Tool::Page;
    &[
        ("Garment", Action::Tool(Page(0))),
        ("Textures", Action::Tool(Page(3))),
        ("Outfit", Action::Tool(Page(1))),
        ("Issues", Action::Tool(Page(2))),
        ("Project", Action::Tool(Page(4))),
        ("Batch", Action::Tool(Page(5))),
    ]
}

impl Studio {
    pub(super) fn region_actions(
        &self,
        region: usize,
    ) -> (&'static str, &'static [(&'static str, Action)]) {
        use Action::*;
        use tools::Tool as T;
        match region {
            0 => (
                "Library",
                &[
                    ("Search", Search),
                    ("Previous item", Prev),
                    ("Next item", Next),
                    ("Reset filters", ClearSearch),
                ],
            ),
            1 => (
                "Preview",
                &[
                    ("Fit", FitView),
                    ("Previous texture", PreviousTexture),
                    ("Next texture", Texture),
                    ("Expand", Expand),
                ],
            ),
            2 => ("Inspector", inspector_actions()),
            _ => (
                "Project",
                &[
                    ("Commands", Commands),
                    ("Settings", OpenSettings),
                    ("Check pack", Tool(T::Check)),
                    ("Build pack", OpenBuildWizard),
                ],
            ),
        }
    }

    pub(super) fn workspace_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let k = &event.keystroke;
        if k.modifiers.control || k.modifiers.alt {
            return false;
        }
        let (region, index) = self.keyboard_region.unwrap_or((0, 0));
        let backwards = k.modifiers.shift;
        match k.key.as_str() {
            "f6" => {
                let next = if self.keyboard_region.is_none() {
                    if backwards { 3 } else { 0 }
                } else {
                    (region + if backwards { 3 } else { 1 }) % 4
                };
                self.keyboard_region = Some((next, 0));
            }
            "tab" => {
                let count = self.region_actions(region).1.len();
                let next = if self.keyboard_region.is_none() {
                    if backwards { count - 1 } else { 0 }
                } else {
                    (index + if backwards { count - 1 } else { 1 }) % count
                };
                self.keyboard_region = Some((region, next));
            }
            "escape" if self.keyboard_region.is_some() => self.keyboard_region = None,
            "enter" | "space" if self.keyboard_region.is_some() => {
                if !event.is_held {
                    self.act(self.region_actions(region).1[index].1, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn setup_mode_count(&self) -> usize {
        if self.p.makeup.is_empty() && self.p.tattoos.is_empty() {
            3
        } else {
            0
        }
    }

    pub(super) fn start_actions(&self) -> Vec<Action> {
        use crate::Action::*;
        if self.path.is_none() {
            let mut actions = welcome_actions(self.recents.len(), self.recent.is_some());
            if self.update_status.badge().is_some() {
                actions.push(CheckUpdate);
            }
            actions
        } else if self.p.items.is_empty() && self.tools.catalog.is_none() {
            let mut actions = Vec::new();
            if self.setup_mode_count() > 0 {
                actions.extend([
                    Setup(SetupChoice::Addon),
                    Setup(SetupChoice::Stable),
                    Setup(SetupChoice::Replacement),
                ]);
            }
            actions.extend([
                Gender(false),
                Gender(true),
                Import,
                ReviewImport,
                Tool(tools::Tool::Files),
            ]);
            let count = self.p.makeup.len();
            if count > 0 {
                let k = self.tools.makeup_index.min(count - 1);
                if count > 1 {
                    actions.extend([
                        Tool(tools::Tool::MakeupIndex((k + count - 1) % count)),
                        Tool(tools::Tool::MakeupIndex((k + 1) % count)),
                    ]);
                }
                actions.extend([
                    Tool(tools::Tool::ReplaceMakeup(k)),
                    Tool(tools::Tool::BuildMakeup(k)),
                    Tool(tools::Tool::RemoveMakeup(k)),
                ]);
            }
            if self.setup_mode_count() == 0 {
                actions.extend([
                    Build,
                    Tool(tools::Tool::Archive(false)),
                    Tool(tools::Tool::ExportZip),
                ]);
            }
            actions.extend(SETUP_TOOLS.map(|(_, action)| action));
            actions
        } else {
            Vec::new()
        }
    }

    pub(super) fn start_key(
        &mut self,
        event: &KeyDownEvent,
        scroll: &StartScroll,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &event.keystroke;
        if k.modifiers.control
            || k.modifiers.alt
            || !matches!(k.key.as_str(), "tab" | "enter" | "space" | "escape")
        {
            return false;
        }
        let actions = self.start_actions();
        if actions.is_empty() {
            return false;
        }
        match k.key.as_str() {
            "tab" => {
                let n = actions.len();
                let next = match (self.start_focus, k.modifiers.shift) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                self.start_focus = Some(next);
                if !matches!(
                    actions[next],
                    Action::Commands | Action::OpenSettings | Action::CheckUpdate
                ) {
                    scroll.reveal(next);
                }
            }
            "escape" if self.start_focus.is_some() => self.start_focus = None,
            "enter" | "space" if self.start_focus.is_some() => {
                if !event.is_held
                    && let Some(&a) = self.start_focus.and_then(|i| actions.get(i))
                {
                    self.act(a, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

// Controls live inside nested cards, so the scroll handle only knows the
// outer column. Record each control’s bounds before Tab changes focus.
#[derive(Clone, Default)]
pub(super) struct StartScroll {
    pub(super) handle: gpui::ScrollHandle,
    targets: std::rc::Rc<std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>>,
}

impl StartScroll {
    pub(super) fn marker(&self, index: usize) -> impl IntoElement + use<> {
        let targets = self.targets.clone();
        gpui::canvas(
            move |bounds, _, _| {
                let mut targets = targets.borrow_mut();
                if index >= targets.len() {
                    targets.resize(index + 1, Default::default());
                }
                targets[index] = bounds;
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn reveal(&self, index: usize) {
        let Some(bounds) = self.targets.borrow().get(index).copied() else {
            return;
        };
        let viewport = self.handle.bounds();
        let margin = gpui::px(3.);
        let top = bounds.top() - margin;
        let bottom = bounds.bottom() + margin;
        let delta = if top < viewport.top() || bottom - top > viewport.size.height {
            viewport.top() - top
        } else if bottom > viewport.bottom() {
            viewport.bottom() - bottom
        } else {
            return;
        };
        let mut offset = self.handle.offset();
        offset.y += delta;
        self.handle.set_offset(offset);
    }
}

pub(super) fn highlight(button: Stateful<Div>, focused: bool) -> Stateful<Div> {
    button.accessible_focused(focused).when(focused, |d| {
        d.bg(rgb(super::ui::ACCENT_SOFT))
            .border_color(rgb(super::ui::FOCUS_RING))
            .text_color(rgb(super::ui::TEXT_PRIMARY))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn quick_preview_matches_file_menu_and_palette(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        for path in [None, Some("pack.vcloth".into())] {
            let welcome = path.is_none();
            editor.update(view, |s, cx| {
                s.path = path;
                s.file_menu = Some(false);
                for query in ["quick preview", "quick look"] {
                    assert_eq!(
                        s.commands(query)
                            .iter()
                            .any(|(_, a)| matches!(a, Action::QuickLook)),
                        welcome
                    );
                }
                cx.notify();
            });
            view.run_until_parked();
            assert!(view.debug_bounds("Open project…").is_some());
            assert_eq!(view.debug_bounds("Quick preview…").is_some(), welcome);
        }
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn single_makeup_slot_skips_unavailable_navigation(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|_, cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            studio.path = Some("art.vcloth".into());
            studio.p.makeup.insert("blush".into(), "blush.ytd".into());
            studio
        });
        view.run_until_parked();
        for label in ["‹", "›"] {
            assert!(view.debug_bounds(label).is_none());
        }
        assert!(view.debug_bounds("Replace YTD").is_some());
        editor.update(view, |s, _| {
            assert!(
                !s.start_actions()
                    .iter()
                    .any(|a| matches!(a, Action::Tool(tools::Tool::MakeupIndex(_))))
            );
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn setup_keyboard_reaches_visible_settings_and_tattoo_buttons(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            studio.focus.focus(window, cx);
            studio.path = Some("pack.vcloth".into());
            studio
        });
        view.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(640.)));
        view.run_until_parked();
        view.simulate_keystrokes("shift-tab");
        view.run_until_parked();
        for (label, _) in SETUP_TOOLS {
            let bounds = view.debug_bounds(label).expect(label);
            assert!(
                bounds.top() >= gpui::px(0.) && bounds.bottom() <= gpui::px(640.),
                "{label}: {bounds:?}"
            );
        }
        view.simulate_keystrokes("enter");
        editor.update(view, |s, _| {
            assert!(s.settings_modal && s.settings_section == 1);
            assert!(!s.tools.tattoo_open);
        });
        view.simulate_keystrokes("escape shift-tab");
        editor.update(view, |s, _| {
            assert!(!s.settings_modal);
            assert!(matches!(
                s.start_actions()[s.start_focus.unwrap()],
                Action::Tool(tools::Tool::TattooPanel)
            ));
        });
    }

    #[test]
    fn welcome_only_visits_visible_actions() {
        for (count, resume) in [(0, false), (0, true), (1, true), (9, true)] {
            let actions = welcome_actions(count, resume);
            assert!(matches!(actions.last(), Some(Action::OpenSettings)));
            assert!(matches!(actions[actions.len() - 2], Action::Commands));
            assert_eq!(
                actions.len(),
                START.len() + count + usize::from(resume && count == 0) + 2
            );
            assert!(
                !actions
                    .iter()
                    .any(|a| matches!(a, Action::Mcp | Action::CopyConnection))
            );
            for i in 0..count {
                assert!(matches!(actions[START.len()+i],Action::Recent(j) if j==i));
            }
        }
    }
    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn short_window_reveals_each_setup_choice(cx: &mut gpui::TestAppContext) {
        let (_studio, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("pack.vcloth".into());
            s
        });
        view.simulate_resize(gpui::size(gpui::px(920.), gpui::px(330.)));
        for expected in [
            "Add-on.",
            "Add-on with stable IDs.",
            "Replacement.",
            "Default gender, male",
        ] {
            view.simulate_keystrokes("tab");
            view.run_until_parked();
            let controls = view.update(|window, _| window.accessible_controls());
            let mut focused = controls.iter().filter(|c| c.focused);
            let control = focused.next().expect(expected);
            assert!(control.name.starts_with(expected), "{}", control.name);
            assert!(focused.next().is_none());
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn command_search_accepts_accessible_input_without_running_it(cx: &mut gpui::TestAppContext) {
        let (studio, view) = cx.add_window_view(|window, cx| {
            let s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s
        });
        view.simulate_keystrokes("ctrl-k down");
        let controls = view.update(|window, _| window.accessible_controls());
        let input = controls
            .iter()
            .find(|c| c.name.as_str() == "Command search")
            .unwrap();
        assert!(input.writable);
        assert!(!controls.iter().any(|c| c.name.as_str() == "File"));
        view.simulate_event(gpui::AccessibleRequest {
            selection: None,
            id: input.id,
            focus: false,
            value: Some("quick\r\n preview".into()),
        });
        studio.update(view, |s, _| {
            let p = s.palette.as_ref().unwrap();
            assert_eq!(p.input.text, "quick preview");
            assert_eq!(p.selected, 0);
            assert!(s.quick.is_none());
        });
        view.simulate_event(gpui::AccessibleRequest {
            selection: None,
            id: input.id,
            focus: false,
            value: Some("é".repeat(95).into()),
        });
        studio.update(view, |s, _| {
            let p = s.palette.as_ref().unwrap();
            assert_eq!(p.input.text, "é".repeat(60));
            assert_eq!(p.input.cursor, p.input.text.len());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn pointer_places_and_extends_the_command_caret(cx: &mut gpui::TestAppContext) {
        use gpui::{point, px, Modifiers};
        let (studio, view) = cx.add_window_view(|window, cx| {
            let s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s
        });
        view.simulate_keystrokes("ctrl-k");
        for value in ["éclair".to_owned(), "衣".repeat(60)] {
            let edit = view.update(|window, _| window.accessible_controls().into_iter()
                .find(|c| c.name.as_str() == "Command search").unwrap());
            view.simulate_event(gpui::AccessibleRequest {
                selection: None,
                id: edit.id, focus: false, value: Some(value.clone().into()),
            });
            view.run_until_parked();
            let bounds = view.update(|window, _| window.accessible_controls().into_iter()
                .find(|c| c.name.as_str() == "Command search").unwrap().bounds);
            let at = |x| point(x, bounds.center().y);
            view.simulate_click(at(bounds.left() + px(0.5)), Modifiers::default());
            let start = studio.update(view, |s, _| {
                let p = &s.palette.as_ref().unwrap().input;
                assert!(p.cursor < value.len() && value.is_char_boundary(p.cursor));
                if value.len() < 10 { assert_eq!(p.cursor, 0); }
                p.cursor
            });
            view.simulate_click(at(bounds.right() - px(0.5)), Modifiers::shift());
            studio.update(view, |s, _| {
                let p = &s.palette.as_ref().unwrap().input;
                assert_eq!(p.selection(), Some((start, value.len())));
                assert_eq!(p.text, value);
            });
            if value.len() < 10 {
                let left = at(bounds.left() + px(0.5));
                let right = at(bounds.right() - px(0.5));
                view.simulate_mouse_down(right, gpui::MouseButton::Left, Modifiers::default());
                view.simulate_mouse_move(left, gpui::MouseButton::Left, Modifiers::default());
                view.simulate_mouse_up(left, gpui::MouseButton::Left, Modifiers::default());
                view.simulate_mouse_move(right, None, Modifiers::default());
                studio.update(view, |s, _| {
                    let p = &s.palette.as_ref().unwrap().input;
                    assert_eq!(p.selection(), Some((0, value.len())));
                    assert_eq!(p.cursor, 0);
                });
                view.simulate_mouse_down(left, gpui::MouseButton::Left, Modifiers::default());
                view.simulate_mouse_up(at(bounds.right() + px(30.)), gpui::MouseButton::Left, Modifiers::default());
                studio.update(view, |s, _| {
                    let p = &s.palette.as_ref().unwrap().input;
                    assert_eq!(p.selection(), Some((0, value.len())));
                    assert_eq!(p.cursor, value.len());
                });
            }
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn inspector_keyboard_reaches_secondary_tabs(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("access.vcloth".into());
            s.p.items.push(crate::pack::Item {
                slot: "jbib".into(),
                gender: "female".into(),
                model: "coat.ydd".into(),
                ..Default::default()
            });
            s.inspector_collapsed = true;
            s
        });
        view.simulate_keystrokes("f6 f6 f6 shift-tab enter");
        editor.update(view, |s, _| {
            assert_eq!(s.tools.page, 5);
            assert!(!s.inspector_collapsed);
        });
        view.simulate_keystrokes("shift-tab space");
        editor.update(view, |s, _| assert_eq!(s.tools.page, 4));
    }

    #[test]
    fn inspector_keyboard_order_matches_visible_tabs() {
        let actions = inspector_actions();
        for (i, (label, page)) in [
            ("Garment", 0),
            ("Textures", 3),
            ("Outfit", 1),
            ("Issues", 2),
            ("Project", 4),
            ("Batch", 5),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(actions[i].0, label);
            assert!(matches!(actions[i].1, Action::Tool(tools::Tool::Page(p)) if p == page));
        }
    }
}
