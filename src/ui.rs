use gpui::{prelude::*, *};

pub(crate) const BG_CANVAS: u32 = 0x111111;
pub(crate) const BG_PANEL: u32 = 0x1c1c1c;
pub(crate) const BG_CARD: u32 = 0x232323;
pub(crate) const BG_INPUT: u32 = 0x252525;
pub(crate) const BG_CONTROL: u32 = 0x303030;
pub(crate) const BG_CONTROL_HOVER: u32 = 0x414141;
pub(crate) const BORDER_SUBTLE: u32 = 0x343434;
pub(crate) const BORDER_STRONG: u32 = 0x606060;

pub(crate) const ACCENT: u32 = 0x456489;
pub(crate) const ACCENT_HOVER: u32 = 0x506e93;
pub(crate) const ACCENT_ACTIVE: u32 = 0x384f70;
pub(crate) const ACCENT_SOFT: u32 = 0x293646;
pub(crate) const ACCENT_BORDER: u32 = 0x91b4df;
pub(crate) const FOCUS_RING: u32 = 0xdcdcdc;

pub(crate) const TEXT_PRIMARY: u32 = 0xf3f3f3;
pub(crate) const TEXT_MUTED: u32 = 0xc1c1c1;
pub(crate) const TEXT_DIM: u32 = 0xbbbbbb;

pub(crate) const SUCCESS_BG: u32 = 0x183024;
pub(crate) const SUCCESS_TEXT: u32 = 0x7be8a8;
pub(crate) const SUCCESS_BORDER: u32 = 0x2a5c41;

pub(crate) const WARNING_BG: u32 = 0x362917;
pub(crate) const WARNING_TEXT: u32 = 0xffcf7a;
pub(crate) const WARNING_BORDER: u32 = 0x6b4e23;

pub(crate) const DANGER_BG: u32 = 0x3b1c22;
pub(crate) const DANGER_HOVER: u32 = 0x542630;
pub(crate) const DANGER_TEXT: u32 = 0xff9ea8;
pub(crate) const DANGER_BORDER: u32 = 0x7a3441;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BtnStyle {
    Primary,
    Secondary,
    Ghost,
    Danger,
    Chip(bool),
}

pub(crate) fn badge(text: impl Into<SharedString>, tone: Tone) -> Div {
    let (bg, fg, border) = match tone {
        Tone::Neutral => (BG_PANEL, TEXT_PRIMARY, BG_PANEL),
        Tone::Accent => (BG_CARD, TEXT_PRIMARY, BORDER_SUBTLE),
        Tone::Success => (SUCCESS_BG, SUCCESS_TEXT, SUCCESS_BORDER),
        Tone::Warning => (WARNING_BG, WARNING_TEXT, WARNING_BORDER),
        Tone::Danger => (DANGER_BG, DANGER_TEXT, DANGER_BORDER),
    };
    div()
        .min_w_0()
        .truncate()
        .px_1()
        .py(px(1.))
        .rounded_sm()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .border_1()
        .border_color(rgb(border))
        .when(
            matches!(tone, Tone::Danger | Tone::Warning | Tone::Success),
            |d| d.flex().items_center().gap_1().child(severity(tone)),
        )
        .child(div().min_w_0().truncate().child(text.into()))
}

pub(crate) fn dot(tone: Tone) -> Div {
    let color = match tone {
        Tone::Neutral => TEXT_DIM,
        Tone::Accent => ACCENT,
        Tone::Success => SUCCESS_TEXT,
        Tone::Warning => WARNING_TEXT,
        Tone::Danger => DANGER_TEXT,
    };
    div().flex_none().size(px(8.)).rounded_full().bg(rgb(color))
}

pub(crate) fn divider() -> Div {
    div().w_full().h(px(1.)).bg(rgb(BORDER_SUBTLE))
}

pub(crate) fn kbd(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(4.))
        .text_xs()
        .bg(rgb(BG_INPUT))
        .border_1()
        .border_color(rgb(BORDER_SUBTLE))
        .text_color(rgb(TEXT_DIM))
        .child(text.into())
}

pub(crate) fn vdivider() -> Div {
    div()
        .flex_none()
        .w(px(1.))
        .h(px(18.))
        .mx_1()
        .bg(rgb(BORDER_SUBTLE))
}

// Use one Windows outline font and a fixed optical box across all toolbars.
pub(crate) fn icon(glyph: &'static str) -> Div {
    div()
        .flex_none()
        .w(px(15.))
        .text_center()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(13.))
        .child(glyph)
}

pub(crate) fn severity(tone: Tone) -> Div {
    let (glyph, colour) = match tone {
        Tone::Danger => ("\u{ea39}", DANGER_TEXT),
        Tone::Warning => ("\u{e7ba}", WARNING_TEXT),
        Tone::Success => ("\u{e73e}", SUCCESS_TEXT),
        _ => ("\u{e946}", TEXT_MUTED),
    };
    icon(glyph).text_color(rgb(colour))
}

fn section_icon(title: &str) -> Div {
    icon(match title {
        "Selection" => "\u{e762}",
        "Duplicate review" => "\u{e8c8}",
        "Tags and groups" => "\u{e8ec}",
        "Project order and IDs" => "\u{e8cb}",
        "Identity" | "Active garment" => "\u{e77b}",
        "Organisation" | "Recent projects" => "\u{e8b7}",
        "Sound & flags" => "\u{e995}",
        "Fit & behaviour" | "Preview adjustments" => "\u{e9e9}",
        "Saved outfits" => "\u{e74e}",
        "Variations" | "Embedded textures · YDD" | "External texture · YTD" => "\u{e91b}",
        "Optimise for FiveM" => "\u{e945}",
        "Texture warning limits" => "\u{e7ba}",
        "Issue details" => "\u{e946}",
        "Pack health" => "\u{e73e}",
        "External resource checks" => "\u{e721}",
        "Male body parts" | "Female body parts" | "Body presets" => "\u{e716}",
        _ if title.contains("export") || title.contains("Export") => "\u{e898}",
        _ if title.starts_with("Import") => "\u{e8b5}",
        _ => "\u{e713}",
    })
    .text_color(rgb(TEXT_MUTED))
}

pub(crate) fn section_card(title: impl Into<SharedString>) -> Div {
    let title = title.into();
    section_card_plain().child(
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(section_icon(&title))
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(TEXT_PRIMARY))
            .child(title),
    )
}

pub(crate) fn section_card_plain() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .px_2()
        .py_1()
        .border_b_1()
        .border_color(rgb(BORDER_SUBTLE))
}

pub(crate) fn property(label: &'static str) -> Div {
    div().flex().items_center().gap_1().min_w_0().child(
        div()
            .w(px(76.))
            .flex_none()
            .text_xs()
            .text_color(rgb(TEXT_MUTED))
            .child(label),
    )
}

pub(crate) fn checkbox(checked: bool) -> Div {
    div()
        .flex_none()
        .size(px(16.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .border_1()
        .border_color(rgb(if checked {
            ACCENT_BORDER
        } else {
            BORDER_STRONG
        }))
        .bg(rgb(if checked { ACCENT } else { BG_INPUT }))
        .text_color(rgb(0xffffff))
        .child(if checked { "✓" } else { "" })
}

pub(crate) fn toggle_switch(checked: bool) -> Div {
    div()
        .flex_none()
        .w(px(34.))
        .h(px(18.))
        .p(px(2.))
        .rounded_full()
        .flex()
        .items_center()
        .bg(rgb(if checked { ACCENT } else { BG_CONTROL }))
        .border_1()
        .border_color(rgb(if checked {
            ACCENT_BORDER
        } else {
            BORDER_STRONG
        }))
        .when(checked, |d| d.justify_end())
        .child(div().size(px(12.)).rounded_full().bg(rgb(if checked {
            0xffffff
        } else {
            TEXT_MUTED
        })))
}

pub(crate) fn toggle_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    checked: bool,
) -> Stateful<Div> {
    let desc: SharedString = description.into();
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .px_2()
        .py(px(2.))
        .rounded(px(2.))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(BG_CONTROL)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(label.into()),
                )
                .when(!desc.is_empty(), |d| {
                    d.child(div().text_xs().text_color(rgb(TEXT_DIM)).child(desc))
                }),
        )
        .child(toggle_switch(checked))
}

pub(crate) fn accordion_header(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    open: bool,
) -> Stateful<Div> {
    let title = title.into();
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .gap(px(6.))
        .px_2()
        .h(px(29.))
        .flex_none()
        .cursor_pointer()
        .bg(rgb(BG_CARD))
        .border_b_1()
        .border_color(rgb(BORDER_SUBTLE))
        .hover(|d| d.bg(rgb(BG_CONTROL_HOVER)))
        .child(
            icon(if open { "\u{e70d}" } else { "\u{e76c}" })
                .text_size(px(10.))
                .text_color(rgb(TEXT_DIM)),
        )
        .child(section_icon(&title))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(title),
        )
}

pub(crate) fn slider_bar(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    fraction: f32,
) -> Div {
    let pct = fraction.clamp(0.0, 1.0);
    div()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .child(label.into()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(value.into()),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(6.))
                .rounded_full()
                .bg(rgb(BG_INPUT))
                .border_1()
                .border_color(rgb(BORDER_SUBTLE))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(pct))
                        .rounded_full()
                        .bg(rgb(TEXT_DIM)),
                ),
        )
}

pub(crate) fn styled_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: BtnStyle,
) -> Stateful<Div> {
    styled_button_enabled(id, label, style, true)
}

pub(crate) fn styled_button_enabled(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: BtnStyle,
    enabled: bool,
) -> Stateful<Div> {
    let (bg, hover, active_bg, fg, border) = match style {
        BtnStyle::Primary => (ACCENT, ACCENT_HOVER, ACCENT_ACTIVE, 0xffffff, ACCENT_BORDER),
        BtnStyle::Secondary => (
            BG_CONTROL,
            BG_CONTROL_HOVER,
            BG_CARD,
            TEXT_PRIMARY,
            BORDER_SUBTLE,
        ),
        BtnStyle::Ghost => (BG_PANEL, BG_CONTROL, BG_CARD, TEXT_MUTED, BG_PANEL),
        BtnStyle::Danger => (
            DANGER_BG,
            DANGER_HOVER,
            DANGER_BG,
            DANGER_TEXT,
            DANGER_BORDER,
        ),
        BtnStyle::Chip(true) => (
            ACCENT_SOFT,
            BORDER_STRONG,
            BG_CONTROL,
            0xffffff,
            ACCENT_BORDER,
        ),
        BtnStyle::Chip(false) => (
            BG_CARD,
            BG_CONTROL_HOVER,
            BG_CONTROL,
            TEXT_MUTED,
            BORDER_SUBTLE,
        ),
    };

    let label = label.into();
    let glyph = match label.as_ref() {
        "Tattoo editor" => Some("\u{e70f}"),
        "Makeup from PNG" => Some("\u{e91b}"),
        "Port FiveM resource" => Some("\u{e8b5}"),
        "Compare project" => Some("\u{e8b1}"),
        "Project panel" => Some("\u{e8b7}"),
        "Graphics" => Some("\u{e7f4}"),
        "Project" => Some("\u{e8b7}"),
        "Tools ▾" | "Tools ▴" => Some("\u{e90f}"),
        "Automation" => Some("\u{e943}"),
        "Save" | "Save as…" => Some("\u{e74e}"),
        "Undo" => Some("\u{e7a7}"),
        "Redo" => Some("\u{e7a6}"),
        "Open" => Some("\u{e8e5}"),
        "New" => Some("\u{e710}"),
        "Commands" | "Commands  Ctrl+K" => Some("\u{e721}"),
        "Build pack" => Some("\u{e898}"),
        "Folders" | "Flat" => Some("\u{e8b7}"),
        "View tools" | "Hide tools" => Some("\u{e713}"),
        "Settings" => Some("\u{e713}"),
        "Hide character" | "Show character" => Some("\u{e77b}"),
        "Fit garment" => Some("\u{e9a6}"),
        "Wireframe" => Some("\u{e8a9}"),
        "Motion" | "Run" | "Play clip" => Some("\u{e768}"),
        "Pause motion" => Some("\u{e769}"),
        _ => None,
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .flex_none()
        .rounded(px(2.))
        .border_1()
        .when(enabled, |d| {
            d.cursor_pointer()
                .border_color(rgb(border))
                .bg(rgb(bg))
                .text_color(rgb(fg))
                .hover(move |d| d.bg(rgb(hover)))
                .active(move |d| d.bg(rgb(active_bg)))
        })
        .when(!enabled, |d| {
            d.opacity(0.45)
                .border_color(rgb(BORDER_SUBTLE))
                .bg(rgb(BG_PANEL))
                .text_color(rgb(TEXT_DIM))
        })
        .px(px(6.))
        .py(px(2.))
        .text_xs()
        .when_some(glyph, |d, g| d.child(icon(g)))
        .when(!label.is_empty(), |d| d.child(label))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextInput {
    pub(crate) text: String,
    pub(crate) cursor: usize,
    pub(crate) anchor: Option<usize>,
    pub(crate) max_len: Option<usize>,
}

impl TextInput {
    pub(crate) fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            anchor: None,
            max_len: None,
        }
    }

    pub(crate) fn with_max_len(mut self, max_len: usize) -> Self {
        self.max_len = Some(max_len);
        self
    }

    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
    }

    pub(crate) fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.len();
        self.anchor = None;
    }

    pub(crate) fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?.min(self.text.len());
        let cursor = self.cursor.min(self.text.len());
        (anchor != cursor).then_some((anchor.min(cursor), anchor.max(cursor)))
    }

    pub(crate) fn delete_selection(&mut self) -> bool {
        if let Some((start, end)) = self.selection() {
            self.text.replace_range(start..end, "");
            self.cursor = start;
            self.anchor = None;
            true
        } else {
            false
        }
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        if idx == 0 {
            return 0;
        }
        let mut i = idx.min(self.text.len()) - 1;
        while i > 0 && !self.text.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        let len = self.text.len();
        if idx >= len {
            return len;
        }
        let mut i = idx + 1;
        while i < len && !self.text.is_char_boundary(i) {
            i += 1;
        }
        i
    }

    fn prev_word_boundary(&self, idx: usize) -> usize {
        let bytes = self.text.as_bytes();
        let mut i = self.prev_char_boundary(idx);
        while i > 0 && bytes[i].is_ascii_whitespace() {
            i = self.prev_char_boundary(i);
        }
        while i > 0 {
            let prev = self.prev_char_boundary(i);
            if bytes[prev].is_ascii_whitespace() {
                break;
            }
            i = prev;
        }
        i
    }

    fn next_word_boundary(&self, idx: usize) -> usize {
        let len = self.text.len();
        let bytes = self.text.as_bytes();
        let mut i = idx.min(len);
        while i < len && !bytes[i].is_ascii_whitespace() {
            i = self.next_char_boundary(i);
        }
        while i < len && bytes[i].is_ascii_whitespace() {
            i = self.next_char_boundary(i);
        }
        i
    }

    pub(crate) fn insert_str(&mut self, s: &str) {
        self.delete_selection();
        let clean: String = s.chars().filter(|&c| c != '\r' && c != '\n').collect();
        if clean.is_empty() {
            return;
        }
        let allowed = if let Some(max) = self.max_len {
            let current = self.text.chars().count();
            if current >= max {
                return;
            }
            clean.chars().take(max - current).collect::<String>()
        } else {
            clean
        };
        let pos = self.cursor.min(self.text.len());
        self.text.insert_str(pos, &allowed);
        self.cursor = pos + allowed.len();
        self.anchor = None;
    }

    /// Handles standard text editing keys (arrows, Home/End, Shift-select, Ctrl-word,
    /// Ctrl+A/C/X/V, Backspace/Delete, printable chars). Returns `true` if the key was consumed.
    pub(crate) fn handle_key(
        &mut self,
        e: &KeyDownEvent,
        read_clipboard: impl FnOnce() -> Option<String>,
        write_clipboard: impl FnOnce(String),
    ) -> bool {
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        self.cursor = self.cursor.min(self.text.len());

        if self.anchor == Some(self.cursor) {
            self.anchor = None;
        }
        match k.key.as_str() {
            "left" => {
                if shift {
                    if self.anchor.is_none() {
                        self.anchor = Some(self.cursor);
                    }
                    self.cursor = if ctrl {
                        self.prev_word_boundary(self.cursor)
                    } else {
                        self.prev_char_boundary(self.cursor)
                    };
                } else if let Some((start, _)) = self.selection() {
                    self.cursor = start;
                    self.anchor = None;
                } else {
                    self.cursor = if ctrl {
                        self.prev_word_boundary(self.cursor)
                    } else {
                        self.prev_char_boundary(self.cursor)
                    };
                }
                true
            }
            "right" => {
                if shift {
                    if self.anchor.is_none() {
                        self.anchor = Some(self.cursor);
                    }
                    self.cursor = if ctrl {
                        self.next_word_boundary(self.cursor)
                    } else {
                        self.next_char_boundary(self.cursor)
                    };
                } else if let Some((_, end)) = self.selection() {
                    self.cursor = end;
                    self.anchor = None;
                } else {
                    self.cursor = if ctrl {
                        self.next_word_boundary(self.cursor)
                    } else {
                        self.next_char_boundary(self.cursor)
                    };
                }
                true
            }
            "home" => {
                if shift {
                    if self.anchor.is_none() {
                        self.anchor = Some(self.cursor);
                    }
                } else {
                    self.anchor = None;
                }
                self.cursor = 0;
                true
            }
            "end" => {
                if shift {
                    if self.anchor.is_none() {
                        self.anchor = Some(self.cursor);
                    }
                } else {
                    self.anchor = None;
                }
                self.cursor = self.text.len();
                true
            }
            "backspace" => {
                if !self.delete_selection() && self.cursor > 0 {
                    let prev = if ctrl {
                        self.prev_word_boundary(self.cursor)
                    } else {
                        self.prev_char_boundary(self.cursor)
                    };
                    self.text.replace_range(prev..self.cursor, "");
                    self.cursor = prev;
                }
                true
            }
            "delete" => {
                if !self.delete_selection() && self.cursor < self.text.len() {
                    let next = if ctrl {
                        self.next_word_boundary(self.cursor)
                    } else {
                        self.next_char_boundary(self.cursor)
                    };
                    self.text.replace_range(self.cursor..next, "");
                }
                true
            }
            "a" if ctrl => {
                self.anchor = Some(0);
                self.cursor = self.text.len();
                true
            }
            "c" if ctrl => {
                let slice = if let Some((start, end)) = self.selection() {
                    &self.text[start..end]
                } else {
                    self.text.as_str()
                };
                if !slice.is_empty() {
                    write_clipboard(slice.to_owned());
                }
                true
            }
            "x" if ctrl => {
                if let Some((start, end)) = self.selection() {
                    write_clipboard(self.text[start..end].to_owned());
                    self.delete_selection();
                }
                true
            }
            "v" if ctrl => {
                if let Some(clip) = read_clipboard() {
                    self.insert_str(&clip);
                }
                true
            }
            "space" if !ctrl && !k.modifiers.alt => {
                self.insert_str(" ");
                true
            }
            other if !ctrl && !k.modifiers.alt => {
                let ch = k.key_char.as_deref().unwrap_or(other);
                if ch.chars().count() == 1 && !ch.chars().next().unwrap().is_control() {
                    self.insert_str(ch);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    pub(crate) fn render(&self, placeholder: &str, focused: bool) -> Div {
        let caret = || {
            div()
                .flex_none()
                .w(px(1.5))
                .h(px(14.))
                .rounded_full()
                .bg(rgb(ACCENT_BORDER))
        };
        let container = div()
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_xs();

        if self.text.is_empty() {
            return container.when(focused, |d| d.child(caret())).child(
                div()
                    .text_color(rgb(TEXT_DIM))
                    .truncate()
                    .child(placeholder.to_owned()),
            );
        }

        if !focused {
            return container.child(
                div()
                    .text_color(rgb(TEXT_PRIMARY))
                    .truncate()
                    .child(self.text.clone()),
            );
        }

        let len = self.text.len();
        let cursor = self.cursor.min(len);
        if let Some((start, end)) = self.selection() {
            let before = self.text[..start].to_owned();
            let selected = self.text[start..end].to_owned();
            let after = self.text[end..].to_owned();
            container
                .when(!before.is_empty(), |d| {
                    d.child(div().text_color(rgb(TEXT_PRIMARY)).child(before))
                })
                .child(
                    div()
                        .px(px(1.))
                        .rounded(px(2.))
                        .bg(rgb(ACCENT))
                        .text_color(rgb(0xffffff))
                        .child(selected),
                )
                .when(!after.is_empty(), |d| {
                    d.child(div().text_color(rgb(TEXT_PRIMARY)).child(after))
                })
        } else {
            let before = self.text[..cursor].to_owned();
            let after = self.text[cursor..].to_owned();
            container
                .when(!before.is_empty(), |d| {
                    d.child(div().text_color(rgb(TEXT_PRIMARY)).child(before))
                })
                .child(caret())
                .when(!after.is_empty(), |d| {
                    d.child(div().text_color(rgb(TEXT_PRIMARY)).child(after))
                })
        }
    }
}

pub(crate) fn modal_shell(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    width: Pixels,
    close_btn: AnyElement,
    body: Div,
    footer: Div,
) -> Stateful<Div> {
    let sub: SharedString = subtitle.into();
    div()
        .id("modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x09080bd8))
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            div()
                .id(id)
                .w(width)
                .max_w(relative(0.95))
                .max_h(relative(0.92))
                .flex()
                .flex_col()
                .rounded_xl()
                .bg(rgb(BG_PANEL))
                .border_1()
                .border_color(rgb(BORDER_STRONG))
                .shadow_lg()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .px_5()
                        .py_4()
                        .border_b_1()
                        .border_color(rgb(BORDER_SUBTLE))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child(title.into()),
                                )
                                .when(!sub.is_empty(), |d| {
                                    d.child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(sub))
                                }),
                        )
                        .child(close_btn),
                )
                .child(
                    div()
                        .id("modal-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p_5()
                        .child(body),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .px_5()
                        .py_3()
                        .bg(rgb(BG_CANVAS))
                        .border_t_1()
                        .border_color(rgb(BORDER_SUBTLE))
                        .child(footer),
                ),
        )
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn collapsed_selection_does_not_survive_deletion_or_movement() {
    for (key, text, cursor) in [
        ("backspace", "é", 0),
        ("delete", "a", 1),
        ("right", "aé", 3),
    ] {
        let mut input = TextInput::new("aé");
        for stroke in ["home", "right", "shift-left", "shift-right", key] {
            let event = KeyDownEvent {
                keystroke: Keystroke::parse(stroke).unwrap(),
                is_held: false,
                prefer_character_input: false,
            };
            assert!(input.handle_key(&event, || None, |_| {}));
        }
        assert_eq!(input.text, text);
        assert_eq!(input.cursor, cursor);
        assert_eq!(input.anchor, None);
        assert!(input.selection().is_none());
    }
}

#[cfg(test)]
mod contrast_tests {
    use super::*;
    fn luminance(rgb: u32) -> f64 {
        let channel = |shift: u32| {
            let v = ((rgb >> shift) & 255) as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    #[::core::prelude::v1::test]
    fn enabled_control_contrast() {
        let check = |fg, bg, minimum| {
            let ratio = (luminance(fg) + 0.05) / (luminance(bg) + 0.05);
            assert!(ratio >= minimum, "{fg:x} on {bg:x}: {ratio}");
        };
        for bg in [
            BG_PANEL,
            BG_CARD,
            BG_CONTROL,
            BG_CONTROL_HOVER,
            BG_INPUT,
            BG_CANVAS,
        ] {
            for fg in [TEXT_PRIMARY, TEXT_MUTED, TEXT_DIM] {
                check(fg, bg, 4.5);
            }
            check(FOCUS_RING, bg, 3.);
        }
        for bg in [ACCENT, ACCENT_HOVER, ACCENT_ACTIVE, ACCENT_SOFT] {
            check(0xffffff, bg, 4.5);
        }
        for (fg, bg) in [
            (DANGER_TEXT, DANGER_BG),
            (DANGER_TEXT, DANGER_HOVER),
            (WARNING_TEXT, WARNING_BG),
            (SUCCESS_TEXT, SUCCESS_BG),
        ] {
            check(fg, bg, 4.5);
        }
    }
}
