use std::collections::BTreeSet;

const PAGE: usize = 8;

#[derive(Clone, Copy)]
pub(crate) enum Review {
    First,
    Previous,
    Next,
    Last,
    Jump,
    Toggle(usize),
}

pub(crate) struct Series {
    // Snapshot the ordered marks once. Exclusions never renumber later rows.
    pub rows: Vec<usize>,
    pub excluded: BTreeSet<usize>,
    pub cursor: usize,
    pub jump: Option<String>,
    pub return_page: u8,
}

impl Series {
    pub fn new(marked: &BTreeSet<usize>, return_page: u8) -> Self {
        Self {
            rows: marked.iter().copied().collect(),
            excluded: BTreeSet::new(),
            cursor: 0,
            jump: None,
            return_page,
        }
    }

    pub fn count(&self) -> usize {
        self.rows.len() - self.excluded.len()
    }

    pub fn visible(&self) -> std::ops::Range<usize> {
        let start = self.cursor / PAGE * PAGE;
        start..(start + PAGE).min(self.rows.len())
    }

    pub fn navigate(&mut self, action: Review) {
        self.jump = None;
        let last = self.rows.len().saturating_sub(1);
        match action {
            Review::First => self.cursor = 0,
            Review::Previous => self.cursor = self.cursor.saturating_sub(PAGE),
            Review::Next => self.cursor = (self.cursor + PAGE).min(last),
            Review::Last => self.cursor = last,
            Review::Jump => self.jump = Some(String::new()),
            Review::Toggle(i) if i < self.rows.len() => {
                self.cursor = i;
                if !self.excluded.insert(i) {
                    self.excluded.remove(&i);
                }
            }
            Review::Toggle(_) => (),
        }
    }

    pub fn key(&mut self, key: &str, ctrl: bool) -> bool {
        let last = self.rows.len().saturating_sub(1);
        if let Some(value) = &mut self.jump {
            match key {
                "escape" => self.jump = None,
                "enter" => {
                    if let Ok(row) = value.parse::<usize>() {
                        self.cursor = row.saturating_sub(1).min(last);
                    }
                    self.jump = None;
                }
                "backspace" => {
                    value.pop();
                }
                k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() && value.len() < 9 => {
                    value.push_str(k)
                }
                _ => (),
            }
            return true;
        }
        match key {
            "g" if ctrl => self.navigate(Review::Jump),
            "space" if ctrl => self.navigate(Review::Toggle(self.cursor)),
            "up" => self.cursor = self.cursor.saturating_sub(1),
            "down" => self.cursor = (self.cursor + 1).min(last),
            "home" => self.navigate(Review::First),
            "end" => self.navigate(Review::Last),
            "pageup" => self.navigate(Review::Previous),
            "pagedown" => self.navigate(Review::Next),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_and_skip_preserve_project_order() {
        let mut s = Series::new(&(0..200_000).step_by(2).collect(), 2);
        for k in ["g", "5", "0", "0", "0", "1", "enter", "space"] {
            assert!(s.key(k, true));
        }
        assert_eq!(s.rows[s.cursor], 100_000);
        assert_eq!(s.count(), 99_999);
        assert!(s.excluded.contains(&50_000));
        assert_eq!(s.visible(), 50_000..50_008);
        s.key("end", false);
        assert_eq!(s.visible(), 99_992..100_000);
        s.key("home", false);
        s.key("pagedown", false);
        assert_eq!(s.visible(), 8..16);
        s.key("g", true);
        s.key("escape", false);
        assert!(!s.key("escape", false));
        s.navigate(Review::Toggle(50_000));
        assert_eq!(s.count(), 100_000);
    }
}
