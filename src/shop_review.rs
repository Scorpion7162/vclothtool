use super::*;
use crate::Action;

const PAGE_SIZE: usize = 8;

pub(super) struct Review {
    pub(super) plan: audit::shop_recovery::Plan,
    pub(super) selected: Vec<bool>,
    selected_count: usize,
    page: usize,
    cursor: usize,
}

impl Review {
    pub(super) fn new(plan: audit::shop_recovery::Plan) -> Self {
        let count = plan.changes.len();
        Self {
            plan,
            selected: vec![true; count],
            selected_count: count,
            page: 0,
            cursor: 0,
        }
    }

    fn row_text(&self, items: &[pack::Item], index: usize) -> (String, String) {
        let change = &self.plan.changes[index];
        let values = &change.proposed;
        let name = items
            .get(change.item)
            .map_or_else(|| format!("Garment #{}", change.item + 1), garment_title);
        let mut details = Vec::new();
        if let Some(store) = &values.store {
            let label = pack::shop::STORES
                .iter()
                .find(|(_, key)| *key == store.as_str())
                .map_or(store.as_str(), |entry| entry.0);
            details.push(format!("Store · {label}"));
        }
        if let Some(price) = values.price {
            details.push(format!("Price · ${price}"));
        }
        if !values.restrictions.is_empty() {
            details.push(format!("Restrictions · {}", values.restrictions.join(", ")));
        }
        (
            format!("{name} · Variation #{}", change.variation + 1),
            details.join("    "),
        )
    }

    pub(super) fn accessibility(&self, items: &[pack::Item]) -> String {
        if self.plan.changes.is_empty() {
            return "Shop review. No changes.".into();
        }
        let (title, details) = self.row_text(items, self.cursor);
        let state = if self.selected[self.cursor] {
            "Included"
        } else {
            "Excluded"
        };
        let apply = if self.selected_count > 0 {
            "Enter applies selected changes"
        } else {
            "Apply disabled"
        };
        format!(
            "Shop review. {} of {}. {title}. {details}. {state}. {} selected. {} conflicts. Space toggles. {apply}.",
            self.cursor + 1,
            self.selected.len(),
            self.selected_count,
            self.plan.conflicts
        )
    }

    fn last_page(&self) -> usize {
        self.selected.len().saturating_sub(1) / PAGE_SIZE
    }

    pub(super) fn page(&mut self, step: i8) {
        let next = self
            .page
            .saturating_add_signed(step as isize)
            .min(self.last_page());
        if next != self.page {
            self.page = next;
            self.cursor = next * PAGE_SIZE;
        }
    }

    pub(super) fn key(&mut self, key: &str) -> Option<Action> {
        match key {
            "escape" => return Some(Action::ShopCancel),
            "enter" if self.selected_count > 0 => return Some(Action::ShopApply),
            "space" if self.cursor < self.selected.len() => {
                return Some(Action::ShopToggle(self.cursor));
            }
            "left" | "pageup" => return Some(Action::ShopPage(-1)),
            "right" | "pagedown" => return Some(Action::ShopPage(1)),
            "up" => self.cursor = self.cursor.saturating_sub(1),
            "down" => self.cursor = (self.cursor + 1).min(self.selected.len().saturating_sub(1)),
            "home" => self.cursor = 0,
            "end" => self.cursor = self.selected.len().saturating_sub(1),
            _ => return None,
        }
        self.page = self.cursor / PAGE_SIZE;
        None
    }

    pub(super) fn toggle(&mut self, index: usize) {
        if let Some(selected) = self.selected.get_mut(index) {
            *selected = !*selected;
            if *selected {
                self.selected_count += 1;
            } else {
                self.selected_count -= 1;
            }
            self.cursor = index;
            self.page = index / PAGE_SIZE;
        }
    }

    pub(super) fn select_all(&mut self, value: bool) {
        self.selected.fill(value);
        self.selected_count = if value { self.selected.len() } else { 0 };
    }

    pub(super) fn panel(
        &self,
        items: &[pack::Item],
        window: &mut Window,
        cx: &mut Context<Studio>,
    ) -> Div {
        use Action::*;

        let heading = row()
            .child(Studio::button("Cancel   Esc", ShopCancel, false, cx))
            .child(div().flex_1().text_lg().child("Review shop changes"))
            .when(self.selected_count > 0, |d| {
                d.child(Studio::button(
                    "Apply selected   Enter",
                    ShopApply,
                    true,
                    cx,
                ))
            });
        let controls = row()
            .child(Studio::button("Select all", ShopAll(true), false, cx))
            .child(Studio::button("Clear selection", ShopAll(false), false, cx))
            .child(
                note(format!(
                    "{} of {} selected · Page {} of {}",
                    self.selected_count,
                    self.selected.len(),
                    self.page + 1,
                    self.last_page() + 1
                ))
                .flex_1(),
            )
            .when(self.page > 0, |d| {
                d.child(Studio::button("Previous   ←", ShopPage(-1), false, cx))
            })
            .when(self.page < self.last_page(), |d| {
                d.child(Studio::button("Next   →", ShopPage(1), false, cx))
            });
        let mut list = col()
            .gap_1()
            .flex_1()
            .min_h_0()
            .id(("shop-review-list", self.page))
            .track_scroll(&review_scroll(
                window,
                cx,
                self.page,
                self.cursor % PAGE_SIZE,
            ))
            .overflow_y_scroll();
        let start = self.page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(self.selected.len());
        for index in start..end {
            let (title, details) = self.row_text(items, index);
            list = list.child(
                row()
                    .flex_none()
                    .p_2()
                    .rounded_md()
                    .border_l_2()
                    .border_color(rgb(if index == self.cursor {
                        ui::FOCUS_RING
                    } else {
                        PANEL
                    }))
                    .bg(rgb(if index == self.cursor {
                        ui::ACCENT_SOFT
                    } else {
                        PANEL
                    }))
                    .child(
                        Studio::button(
                            if self.selected[index] {
                                "☑ Included"
                            } else {
                                "☐ Excluded"
                            },
                            ShopToggle(index),
                            self.selected[index],
                            cx,
                        )
                        .accessible_name(format!("Include {title}. {details}"))
                        .accessible_checked(self.selected[index])
                        .accessible_focused(index == self.cursor),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_0()
                            .child(title)
                            .child(div().text_color(rgb(0xc6e8ff)).child(details)),
                    ),
            );
        }
        col()
            .accessible_scope()
            .p_4()
            .flex_1()
            .min_h_0()
            .bg(rgb(0x141820))
            .text_color(rgb(0xf4f7fb))
            .child(heading)
            .child(note(format!(
                "{} resources · {} garments matched · {} conflicts · {} missing",
                self.plan.resources, self.plan.matched, self.plan.conflicts, self.plan.missing
            )))
            .when_some(self.plan.warnings.first(), |d, warning| {
                d.child(div().text_color(rgb(0xffd997)).child(warning.clone()))
            })
            .child(controls)
            .child(note(format!(
                "↑ ↓ Move   Home / End   Space Toggle   ·   Row {} of {}",
                self.cursor + 1,
                self.selected.len()
            )))
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, PAGE_SIZE, Review};

    #[test]
    fn keyboard_selection_stays_with_the_visible_shop_row() {
        let mut review = Review::new(Default::default());
        review.selected = vec![true; PAGE_SIZE + 2];
        review.selected_count = review.selected.len();
        review.key("end");
        assert_eq!((review.page, review.cursor), (1, PAGE_SIZE + 1));
        review.key("up");
        assert!(matches!(
            review.key("space"),
            Some(Action::ShopToggle(PAGE_SIZE))
        ));
        review.toggle(PAGE_SIZE);
        assert_eq!(review.selected_count, PAGE_SIZE + 1);
        review.key("up");
        assert_eq!((review.page, review.cursor), (0, PAGE_SIZE - 1));
        review.key("home");
        assert_eq!((review.page, review.cursor), (0, 0));
        review.page(1);
        assert!(!review.selected[review.cursor]);
    }
}
