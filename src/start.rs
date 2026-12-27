use super::{Action, SetupChoice, Studio, tools};
use gpui::prelude::*;
use gpui::{Context, Div, KeyDownEvent, Stateful, Styled, rgb};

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

fn welcome_actions(recent_count: usize, resume: bool) -> Vec<Action> {
    let mut list: Vec<_> = START.iter().map(|&(_, action)| action).collect();
    if recent_count == 0 && resume {
        list.push(Action::Resume);
    }
    list.extend((0..recent_count).map(Action::Recent));
    list.extend([Action::Commands, Action::OpenSettings]);
    list
}

fn inspector_actions() -> Vec<(&'static str, Action)> {
    use tools::Tool::Page;
    [
        (0, "Garment"),
        (3, "Textures"),
        (1, "Outfit"),
        (2, "Issues"),
    ]
    .into_iter()
    .map(|(i, label)| (label, Action::Tool(Page(i))))
    .collect()
}

impl Studio {
    pub(super) fn region_actions(
        &self,
        region: usize,
    ) -> (&'static str, Vec<(&'static str, Action)>) {
        use Action::*;
        use tools::Tool as T;
        match region {
            0 => (
                "Library",
                vec![
                    ("Search", Search),
                    ("Previous item", Prev),
                    ("Next item", Next),
                    ("Reset filters", ClearSearch),
                ],
            ),
            1 => (
                "Preview",
                vec![
                    ("Fit", FitView),
                    ("Previous texture", PreviousTexture),
                    ("Next texture", Texture),
                    ("Expand", Expand),
                ],
            ),
            2 => ("Inspector", inspector_actions()),
            _ => (
                "Project",
                vec![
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
                actions.extend([
                    Tool(tools::Tool::MakeupIndex((k + count - 1) % count)),
                    Tool(tools::Tool::MakeupIndex((k + 1) % count)),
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
            actions.extend([
                Tool(tools::Tool::TagCatalog),
                Tool(tools::Tool::AssignMakeup),
                Tool(tools::Tool::TattooPanel),
                SettingsSection(1),
            ]);
            actions
        } else {
            Vec::new()
        }
    }

    pub(super) fn start_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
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
                self.start_focus = Some(match (self.start_focus, k.modifiers.shift) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                });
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

pub(super) fn highlight(button: Stateful<Div>, focused: bool) -> Stateful<Div> {
    button.when(focused, |d| {
        d.bg(rgb(super::ui::ACCENT_SOFT))
            .border_color(rgb(super::ui::FOCUS_RING))
            .text_color(rgb(super::ui::TEXT_PRIMARY))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
    #[test]
    fn inspector_keyboard_order_matches_visible_tabs() {
        let actions = inspector_actions();
        for (i, (label, page)) in [
            ("Garment", 0),
            ("Textures", 3),
            ("Outfit", 1),
            ("Issues", 2),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(actions[i].0, label);
            assert!(matches!(actions[i].1, Action::Tool(tools::Tool::Page(p)) if p == page));
        }
    }
}
