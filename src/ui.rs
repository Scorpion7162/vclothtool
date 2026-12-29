mod contrast;

use contrast::Palette;
use gpui::{prelude::*, *};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

thread_local! {
    // GPUI paints all of a window's elements on its UI thread.
    static HIGH_CONTRAST: std::cell::Cell<Option<Palette>> = const { std::cell::Cell::new(None) };
    #[cfg(all(windows, not(test)))]
    static WINDOWS_SCALE: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    #[cfg(test)]
    static TEST_TEXT_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
}

// Map only the studio's interface tokens. Rendered assets and colour swatches
// use gpui::rgb directly so the user always sees the authored colour.
pub(crate) fn rgb(token: u32) -> Rgba {
    gpui::rgb(HIGH_CONTRAST.get().map_or(token, |theme| theme.colour(token)))
}

pub(crate) fn on_accent() -> Rgba {
    gpui::rgb(HIGH_CONTRAST.get().map_or(0xffffff, |theme| theme.selected_text))
}

// A contrast theme may use its text colour for borders.
pub(crate) fn strong_hover() -> u32 {
    if HIGH_CONTRAST.get().is_some() { ACCENT_SOFT } else { BORDER_STRONG }
}

pub(crate) fn viewport_label(default: u32) -> Rgba {
    HIGH_CONTRAST.get().map_or_else(|| rgba(default), |theme| gpui::rgb(theme.window))
}

#[cfg(all(windows, not(test)))]
pub(crate) fn refresh_windows_settings() {
    WINDOWS_SCALE.set(None);
}

#[cfg(all(windows, not(test)))]
fn windows_text_scale() -> f32 {
    use windows::UI::ViewManagement::{AccessibilitySettings, UISettings};

    // WM_SETTINGCHANGE invalidates both settings, even in an idle window.
    if let Some(factor) = WINDOWS_SCALE.get() {
        return factor;
    }
    let settings = UISettings::new().ok();
    if let Ok(on) = AccessibilitySettings::new().and_then(|settings| settings.HighContrast()) {
        HIGH_CONTRAST.set(on.then(|| {
            settings.as_ref().and_then(|s| Palette::windows(s).ok()).unwrap_or_else(Palette::fallback)
        }));
    }
    let factor = settings.and_then(|s| s.TextScaleFactor().ok()).unwrap_or(1.) as f32;
    WINDOWS_SCALE.set(Some(factor));
    factor
}

#[cfg(test)]
pub(crate) fn set_test_text_scale(factor: f32) {
    TEST_TEXT_SCALE.set(factor);
}

fn requested_scale() -> f32 {
    #[cfg(all(windows, not(test)))]
    let factor = windows_text_scale();
    #[cfg(test)]
    let factor = TEST_TEXT_SCALE.get();
    #[cfg(all(not(windows), not(test)))]
    let factor = 1_f32;
    if factor.is_finite() { factor.clamp(1., 2.25) } else { 1. }
}

// Prefer text alone in dense controls. For larger requests, enlarge the
// entire workspace only as far as the tested minimum layout will fit.
fn content_zoom(factor: f32, space: Size<Pixels>) -> f32 {
    (factor / 1.125)
        .min(f32::from(space.width) / 1000.)
        .min(f32::from(space.height) / 640.)
        .max(1.)
}

pub(crate) fn track_text_scale(window: &mut Window, cx: &Context<crate::Studio>) {
    fn update(window: &mut Window) {
        window.set_content_zoom(content_zoom(requested_scale(), window.bounds().size));
    }
    update(window);
    cx.observe_window_bounds(window, |_, window, _| update(window)).detach();
    window.observe_window_appearance(|window, _| {
        #[cfg(all(windows, not(test)))]
        refresh_windows_settings();
        update(window);
        window.refresh();
    }).detach();
}

pub(crate) fn apply_text_scale(window: &mut Window) -> f32 {
    let rem = text_rem(requested_scale() / window.content_zoom(), window.viewport_size());
    window.set_rem_size(px(rem));
    // Preserve row heights within each logical workspace.
    (1.618_034 * 16. / rem).max(1.3)
}

fn text_rem(factor: f32, viewport: Size<Pixels>) -> f32 {
    // Dense controls have fixed logical widths. Leave space for adjacent
    // controls on shorter windows, even at Windows' largest text setting.
    let compact = viewport.width < px(1200.) || viewport.height < px(720.);
    let limit = if compact { 18. } else { 20. };
    if factor.is_finite() {
        (16. * factor).clamp(16., limit)
    } else {
        16.
    }
}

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
        .text_color(on_accent())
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
        .child(div().size(px(12.)).rounded_full().bg(if checked {
            on_accent()
        } else {
            rgb(TEXT_MUTED)
        }))
}

pub(crate) fn toggle_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    checked: bool,
) -> Stateful<Div> {
    let desc: SharedString = description.into();
    let label = label.into();
    div()
        .id(id)
        .accessible_name(label.clone())
        .accessible_checked(checked)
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
                        .child(label),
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
        .accessible_name(format!("{} {}", if open { "Collapse" } else { "Expand" }, title))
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
            strong_hover(),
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
        .accessible_name(label.clone())
        .accessible_disabled(!enabled)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .flex_none()
        .rounded(px(2.))
        .border_1()
        .when(enabled, |d| {
            let text = if style == BtnStyle::Primary { on_accent() } else { rgb(fg) };
            d.cursor_pointer()
                .border_color(rgb(border))
                .bg(rgb(bg))
                .text_color(text)
                .hover(move |d| {
                    if HIGH_CONTRAST.get().is_some() && matches!(style, BtnStyle::Primary | BtnStyle::Chip(true)) {
                        d.bg(rgb(BG_CONTROL_HOVER)).text_color(rgb(TEXT_PRIMARY))
                    } else {
                        d.bg(rgb(hover))
                    }
                })
                // GPUI applies the pressed style over hover, including its text colour.
                .active(move |d| d.bg(rgb(active_bg)).text_color(text))
        })
        .when(!enabled, |d| {
            d.opacity(if HIGH_CONTRAST.get().is_some() { 0.65 } else { 0.45 })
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

pub(crate) fn previous_grapheme(text: &str, cursor: usize) -> usize {
    GraphemeCursor::new(cursor, text.len(), true)
        .prev_boundary(text, 0)
        .expect("complete text")
        .unwrap_or(0)
}

pub(crate) fn next_grapheme(text: &str, cursor: usize) -> usize {
    GraphemeCursor::new(cursor, text.len(), true)
        .next_boundary(text, 0)
        .expect("complete text")
        .unwrap_or(text.len())
}

pub(crate) fn floor_grapheme(text: &str, cursor: usize) -> usize {
    let cursor = text.floor_char_boundary(cursor);
    if GraphemeCursor::new(cursor, text.len(), true)
        .is_boundary(text, 0)
        .expect("complete text")
    {
        cursor
    } else {
        previous_grapheme(text, cursor)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextInput {
    pub(crate) text: String,
    pub(crate) cursor: usize,
    pub(crate) anchor: Option<usize>,
    pub(crate) max_len: Option<usize>,
    pub(crate) dragging: bool,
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
            dragging: false,
        }
    }

    pub(crate) fn with_max_len(mut self, max_len: usize) -> Self {
        self.max_len = Some(max_len);
        self
    }

    pub(crate) fn clear(&mut self) {
        self.dragging = false;
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
    }

    pub(crate) fn set_text(&mut self, text: impl Into<String>) {
        self.dragging = false;
        self.text = text.into();
        self.cursor = self.text.len();
        self.anchor = None;
    }

    pub(crate) fn select(&mut self, anchor: usize, cursor: usize) {
        if self.text.is_char_boundary(anchor) && self.text.is_char_boundary(cursor) {
            self.dragging = false;
            let anchor = floor_grapheme(&self.text, anchor);
            let cursor = floor_grapheme(&self.text, cursor);
            self.anchor = (anchor != cursor).then_some(anchor);
            self.cursor = cursor;
        }
    }

    pub(crate) fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?.min(self.text.len());
        let cursor = self.cursor.min(self.text.len());
        (anchor != cursor).then_some((anchor.min(cursor), anchor.max(cursor)))
    }

    pub(crate) fn delete_selection(&mut self) -> bool {
        if let Some((start, end)) = self.selection() {
            self.replace(start, end, "");
            true
        } else {
            false
        }
    }

    fn replace(&mut self, start: usize, end: usize, replacement: &str) {
        self.text.replace_range(start..end, replacement);
        // An inserted joiner can combine the two characters around the edit.
        let cursor = start + replacement.len();
        self.cursor = if floor_grapheme(&self.text, cursor) == cursor {
            cursor
        } else {
            next_grapheme(&self.text, cursor)
        };
        self.anchor = None;
    }

    fn prev_word_boundary(&self, idx: usize) -> usize {
        let mut i = previous_grapheme(&self.text, idx);
        while i > 0 && self.text[i..].starts_with(char::is_whitespace) {
            i = previous_grapheme(&self.text, i);
        }
        while i > 0 {
            let prev = previous_grapheme(&self.text, i);
            if self.text[prev..].starts_with(char::is_whitespace) {
                break;
            }
            i = prev;
        }
        i
    }

    fn next_word_boundary(&self, idx: usize) -> usize {
        let len = self.text.len();
        let mut i = idx.min(len);
        while i < len && !self.text[i..].starts_with(char::is_whitespace) {
            i = next_grapheme(&self.text, i);
        }
        while i < len && self.text[i..].starts_with(char::is_whitespace) {
            i = next_grapheme(&self.text, i);
        }
        i
    }

    pub(crate) fn insert_str(&mut self, s: &str) {
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        let mut remaining = self.max_len.map_or(usize::MAX, |max| {
            max.saturating_sub(self.text[..start].chars().count() + self.text[end..].chars().count())
        });
        if remaining == 0 {
            return;
        }
        // Borrow ordinary keystrokes. Limit even multiline pastes before allocating.
        let mut clean = String::new();
        let allowed = if s.len() > remaining || s.contains(['\r', '\n']) {
            for cluster in s.graphemes(true) {
                if matches!(cluster, "\r" | "\n" | "\r\n") {
                    continue;
                }
                let Some(left) = remaining.checked_sub(cluster.chars().count()) else {
                    break;
                };
                clean.push_str(cluster);
                remaining = left;
                if remaining == 0 {
                    break;
                }
            }
            clean.as_str()
        } else {
            s
        };
        if allowed.is_empty() {
            return;
        }
        self.replace(start, end, allowed);
    }

    /// Handles standard text editing keys (arrows, Home/End, Shift-select, Ctrl-word,
    /// Ctrl+A/C/X/V, Backspace/Delete, printable chars). Returns `true` if the key was consumed.
    pub(crate) fn handle_key(
        &mut self,
        e: &KeyDownEvent,
        read_clipboard: impl FnOnce() -> Option<String>,
        write_clipboard: impl FnOnce(String),
    ) -> bool {
        self.dragging = false;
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
                        previous_grapheme(&self.text, self.cursor)
                    };
                } else if let Some((start, _)) = self.selection() {
                    self.cursor = start;
                    self.anchor = None;
                } else {
                    self.cursor = if ctrl {
                        self.prev_word_boundary(self.cursor)
                    } else {
                        previous_grapheme(&self.text, self.cursor)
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
                        next_grapheme(&self.text, self.cursor)
                    };
                } else if let Some((_, end)) = self.selection() {
                    self.cursor = end;
                    self.anchor = None;
                } else {
                    self.cursor = if ctrl {
                        self.next_word_boundary(self.cursor)
                    } else {
                        next_grapheme(&self.text, self.cursor)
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
                        previous_grapheme(&self.text, self.cursor)
                    };
                    self.replace(prev, self.cursor, "");
                }
                true
            }
            "delete" => {
                if !self.delete_selection() && self.cursor < self.text.len() {
                    let next = if ctrl {
                        self.next_word_boundary(self.cursor)
                    } else {
                        next_grapheme(&self.text, self.cursor)
                    };
                    self.replace(self.cursor, next, "");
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

    pub(crate) fn render(
        &self,
        placeholder: &str,
        focused: bool,
        cx: &Context<crate::Studio>,
        field: fn(&mut crate::Studio) -> Option<&mut Self>,
    ) -> Div {
        let caret = || {
            div()
                .flex_none()
                .w(px(if HIGH_CONTRAST.get().is_some() { 2.5 } else { 1.5 }))
                .h(rems(0.875))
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

        let container = container
            .accessible_selection(self.anchor.unwrap_or(self.cursor), self.cursor)
            .when(focused, |d| d.on_accessible_selection(cx.listener(move |s, &(anchor, caret): &(usize, usize), _, cx| {
                if let Some(input) = field(s) {
                    input.select(anchor, caret);
                    cx.notify();
                }
            })));
        if self.text.is_empty() {
            return container.when(focused, |d| d.child(caret())).child(
                div()
                    .text_color(rgb(TEXT_DIM))
                    .truncate()
                    .child(placeholder.to_owned()),
            );
        }

        if !focused {
            let text = StyledText::new(self.text.clone());
            return container.child(
                div()
                    .accessible_text_run(text.layout().clone(), 0..self.text.len(), false)
                    .text_color(rgb(TEXT_PRIMARY))
                    .truncate()
                    .child(text),
            );
        }

        let len = self.text.len();
        let cursor = self.cursor.min(len);
        let (start, end) = self.selection().unwrap_or((cursor, cursor));
        // Reuse the actual shaped glyphs. Measuring character counts would
        // misplace the caret on proportional fonts, ligatures and emoji.
        let mut runs = Vec::with_capacity(3);
        let mut segment = |range: std::ops::Range<usize>, selected: bool, keep_end: bool| {
            let text = StyledText::new(self.text[range.clone()].to_owned());
            runs.push((range.clone(), text.layout().clone(), keep_end));
            div()
                .accessible_text_run(text.layout().clone(), range, keep_end)
                .min_w_0()
                .truncate()
                .when(keep_end, |d| d.text_ellipsis_start())
                .text_color(if selected { on_accent() } else { rgb(TEXT_PRIMARY) })
                .when(selected, |d| d.px(px(1.)).rounded(px(2.)).bg(rgb(ACCENT)))
                .child(text)
        };
        let mut container = container.cursor_text();
        if start > 0 {
            container = container.child(segment(0..start, false, true));
        }
        container = if start == end {
            container.child(caret())
        } else {
            container.child(segment(start..end, true, cursor == end))
        };
        if end < len {
            container = container.child(segment(end..len, false, false));
        }
        let hit = std::rc::Rc::new(move |x: Pixels| {
            for (range, layout, keep_end) in &runs {
                let bounds = layout.bounds();
                if x < bounds.left() {
                    return range.start;
                }
                if x > bounds.right() {
                    continue;
                }
                let Some(line) = layout.line_layout_for_index(0) else { continue };
                let offset = line.unwrapped_layout.closest_index_for_x(x - bounds.left());
                // The synthetic ellipsis is never part of the editable string.
                let shown = layout.len();
                let dots = if layout.is_truncated() { '…'.len_utf8() } else { 0 };
                return if *keep_end {
                    range.end.saturating_sub(shown.saturating_sub(offset.max(dots))).max(range.start)
                } else {
                    range.start + offset.min(shown.saturating_sub(dots)).min(range.len())
                };
            }
            len
        });
        let down = hit.clone();
        let release = hit.clone();
        container
            .on_mouse_down(MouseButton::Left, cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                let Some(input) = field(s) else { return };
                input.dragging = e.click_count == 1;
                if e.click_count >= 2 {
                    input.anchor = Some(0);
                    input.cursor = input.text.len();
                } else {
                    input.anchor = e.modifiers.shift.then_some(input.anchor.unwrap_or(input.cursor));
                    input.cursor = floor_grapheme(&input.text, down(e.position.x));
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let Some(input) = field(s).filter(|i| i.dragging) else { return };
                if e.pressed_button != Some(MouseButton::Left) {
                    input.dragging = false;
                    return;
                }
                let index = floor_grapheme(&input.text, hit(e.position.x));
                if index != input.cursor {
                    input.anchor.get_or_insert(input.cursor);
                    input.cursor = index;
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |s, _, _, _| {
                if let Some(input) = field(s) {
                    input.dragging = false;
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                if let Some(input) = field(s).filter(|i| i.dragging) {
                    let end = floor_grapheme(&input.text, release(e.position.x));
                    input.select(input.anchor.unwrap_or(input.cursor), end);
                    cx.notify();
                }
            }))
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
    scroll: &ScrollHandle,
) -> Stateful<Div> {
    let title: SharedString = title.into();
    let sub: SharedString = subtitle.into();
    div()
        .id("modal-backdrop")
        .accessible_scope()
        .occlude()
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
                                .accessible_name(if sub.is_empty() {
                                    title.clone()
                                } else {
                                    format!("{title}. {sub}").into()
                                })
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child(title),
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
                        .track_scroll(scroll)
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
fn bounded_paste_filters_lines_and_counts_unicode_after_selection() {
    let mut input = TextInput::new("éab").with_max_len(3);
    input.anchor = Some(2);
    input.insert_str("\r\n😀\nçignored");
    assert_eq!(input.text, "é😀ç");
    assert_eq!(input.cursor, input.text.len());
    input.insert_str("ignored");
    assert_eq!(input.text, "é😀ç");
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn text_keys_move_select_and_delete_whole_graphemes() {
    let press = |input: &mut TextInput, key: &str| {
        let event = KeyDownEvent {
            keystroke: Keystroke::parse(key).unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        assert!(input.handle_key(&event, || None, |_| {}));
    };
    for cluster in ["e\u{301}", "👩🏽‍💻", "🇬🇧", "क्‍ष"] {
        let mut input = TextInput::new(format!("a{cluster}b"));
        press(&mut input, "left");
        press(&mut input, "shift-left");
        assert_eq!(input.selection(), Some((1, 1 + cluster.len())));
        press(&mut input, "left");
        assert_eq!(input.cursor, 1);
        press(&mut input, "right");
        assert_eq!(input.cursor, 1 + cluster.len());
        press(&mut input, "backspace");
        assert_eq!(input.text, "ab");
        input.insert_str(cluster);
        press(&mut input, "left");
        press(&mut input, "delete");
        assert_eq!((input.text.as_str(), input.cursor), ("ab", 1));
    }
    let mut input = TextInput::new("a\u{a0}e\u{301}_b");
    press(&mut input, "ctrl-left");
    assert_eq!(input.cursor, "a\u{a0}".len());
    press(&mut input, "ctrl-right");
    assert_eq!(input.cursor, input.text.len());
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn edits_preserve_clusters_at_character_limits_and_joins() {
    let mut input = TextInput::new("a").with_max_len(2);
    input.insert_str("e\u{301}");
    assert_eq!(input.text, "a");
    input.select(0, 1);
    input.insert_str("👩🏽‍💻");
    assert_eq!(input.selection(), Some((0, 1)));
    input.insert_str("e\u{301}b");
    assert_eq!(input.text, "e\u{301}");
    assert_eq!(floor_grapheme(&input.text, 1), 0);

    let mut input = TextInput::new("👩💻");
    input.select("👩".len(), "👩".len());
    input.insert_str("\u{200d}");
    assert_eq!(input.cursor, input.text.len());
    assert_eq!(previous_grapheme(&input.text, input.cursor), 0);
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
    #[cfg(all(feature = "ui-tests", debug_assertions))]
    use core::prelude::v1::test;
    #[::core::prelude::v1::test]
    fn enabled_control_contrast() {
        let check = |fg, bg, minimum| {
            let ratio = contrast::ratio(fg, bg);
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
        check(0xffffff, BORDER_STRONG, 4.5);
    }

    #[::core::prelude::v1::test]
    fn windows_palettes_support_light_dark_and_low_contrast_custom_colours() {
        let fallback = Palette::fallback();
        assert!(contrast::ratio(fallback.colour(ACCENT), fallback.window) >= 3.);
        assert!(contrast::ratio(fallback.colour(ACCENT), fallback.selected_text) >= 4.5);
        for (window, text, selection, selected_text, link) in [
            (0xffffff, 0, 0x1451a0, 0xffffff, 0x002277),
            (0, 0xffffff, 0xffff00, 0, 0x00ffff),
            (0x202020, 0xfff8a0, 0xfece50, 0x202020, 0xadd8ff),
            (0x777777, 0x777777, 0x777777, 0x777777, 0x777777),
        ] {
            let theme = Palette::new(window, text, selection, selected_text, link);
            let colour = |token| theme.colour(token);
            assert_eq!(colour(BG_PANEL), window);
            if text != window {
                assert_eq!(colour(TEXT_PRIMARY), text);
                assert_eq!(colour(ACCENT), selection);
                assert_eq!(theme.selected_text, selected_text);
            }
            for bg in [BG_PANEL, BG_CONTROL, BG_CONTROL_HOVER, DANGER_HOVER, ACCENT_SOFT] {
                for fg in [TEXT_PRIMARY, TEXT_DIM, 0xffffff, DANGER_TEXT, WARNING_TEXT, SUCCESS_TEXT, ACCENT_BORDER] {
                    assert!(contrast::ratio(colour(fg), colour(bg)) >= 4.5, "{fg:x} on {bg:x}");
                }
                assert!(contrast::ratio(colour(FOCUS_RING), colour(bg)) >= 3.);
            }
            assert!(contrast::ratio(colour(ACCENT), colour(BG_INPUT)) >= 3.);
            assert!(contrast::ratio(theme.selected_text, colour(ACCENT)) >= 4.5);
            assert!(contrast::ratio(colour(BORDER_STRONG), colour(BG_CONTROL)) >= 3.);
            assert_eq!(colour(0x123456), 0x123456);
        }
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn pressed_primary_restores_windows_highlight_text(cx: &mut gpui::TestAppContext) {
        struct Probe(std::rc::Rc<std::cell::Cell<Option<Hsla>>>);
        impl Render for Probe {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let colour = self.0.clone();
                styled_button("probe", "Test", BtnStyle::Primary)
                    .size(px(100.))
                    .child(canvas(
                        |_, _, _| (),
                        move |_, _, window, _| colour.set(Some(window.text_style().color)),
                    ).size(px(2.)))
            }
        }
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                HIGH_CONTRAST.set(None);
            }
        }
        let _reset = Reset;
        HIGH_CONTRAST.set(Some(Palette::new(0, 0xffffff, 0xffff00, 0, 0x00ffff)));
        let colour = std::rc::Rc::new(std::cell::Cell::new(None));
        let (_, view) = cx.add_window_view(|_, _| Probe(colour.clone()));
        let here = point(px(30.), px(20.));
        view.simulate_mouse_move(here, None, Modifiers::default());
        view.run_until_parked();
        assert_eq!(colour.get(), Some(gpui::rgb(0xffffff).into()));
        view.simulate_mouse_down(here, MouseButton::Left, Modifiers::default());
        view.run_until_parked();
        assert_eq!(colour.get(), Some(gpui::rgb(0).into()));
    }

    #[::core::prelude::v1::test]
    fn text_scale_respects_window_and_ignores_invalid_settings() {
        let large = size(px(1280.), px(720.));
        for factor in [1., 0., -1., f32::NAN, f32::INFINITY] {
            assert_eq!(text_rem(factor, large), 16.);
        }
        assert_eq!(text_rem(1.1, large), 17.6);
        assert_eq!(text_rem(2.25, large), 20.);
        assert_eq!(text_rem(2.25, size(px(940.), px(760.))), 18.);
        assert_eq!(text_rem(2.25, size(px(1920.), px(640.))), 18.);
        for (factor, w, h, expected) in [
            (1., 3840., 2160., 1.),
            (1.25, 1280., 720., 1.25),
            (2.25, 940., 472., 1.125),
            (2.25, 1280., 720., 1.265625),
            (2.25, 1920., 1080., 1.8984375),
            (2.25, 2560., 1440., 2.25),
        ] {
            let space = size(px(w), px(h));
            let zoom = content_zoom(factor, space);
            let viewport = space.map(|p| p / zoom);
            let actual = zoom * text_rem(factor / zoom, viewport) / 16.;
            assert!((actual - expected).abs() < 0.001, "{actual} at {space:?}");
        }
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn enlarged_text_keeps_keyboard_category_visible(cx: &mut gpui::TestAppContext) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                set_test_text_scale(1.);
                HIGH_CONTRAST.set(None);
            }
        }
        let _reset = Reset;
        set_test_text_scale(2.25);
        HIGH_CONTRAST.set(Some(Palette::fallback()));
        assert_eq!(rgb(FOCUS_RING), gpui::rgb(0xffff00));
        let dir = tempfile::tempdir().unwrap();
        let (_editor, view) = cx.add_window_view(|window, cx| {
            track_text_scale(window, cx);
            let mut s = crate::Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.set_project(dir.path().join("text-scale.vcloth"), true).unwrap();
            s.p.items.push(crate::pack::Item {
                model: "watch.ydd".into(),
                slot: "p_lwrist".into(),
                gender: "male".into(),
                ..Default::default()
            });
            s
        });
        for (width, height, zoom, rem) in [
            (940., 472., 1., 18.),
            (1280., 720., 1.125, 18.),
            (2560., 1440., 2., 18.),
            (1920., 1080., 1.6875, 18.),
            (1000., 640., 1., 18.),
        ] {
            view.simulate_resize(size(px(width), px(height)));
            view.run_until_parked();
            let viewport = view.update(|window, _| {
                assert_eq!(window.content_zoom(), zoom);
                assert_eq!(window.rem_size(), px(rem));
                assert_eq!(window.scale_factor(), 2. * zoom);
                window.viewport_size()
            });
            assert!((f32::from(viewport.width) * zoom - width).abs() < 0.01);
            assert!((f32::from(viewport.height) * zoom - height).abs() < 0.01);
            let edge = view.debug_bounds("resize-left").unwrap().left();
            for id in ["flt-male", "flt-female", "flt-clothing", "flt-props", "flt-cat-toggle", "flt-issues"] {
                let b = view.debug_bounds(id).unwrap_or_else(|| panic!("missing {id}"));
                assert!(b.left() >= px(0.) && b.right() <= edge && b.size.width > px(0.),
                    "{id} at {width}: {b:?}");
            }
            let button = view.debug_bounds("flt-cat-toggle").unwrap();
            let position = point(px(12.), px(24.));
            view.simulate_event(FileDropEvent::Pending { position: position * zoom });
            assert_eq!(view.update(|window, _| window.mouse_position()), position);
            view.simulate_click(button.center() * zoom, Modifiers::default());
            view.simulate_keystrokes("end");
            view.run_until_parked();
            let menu = view.debug_bounds("slot-dropdown").unwrap();
            let focus = view.debug_bounds("slot-focus").unwrap();
            assert!(menu.bottom() <= viewport.height, "{menu:?} in {viewport:?}");
            assert!(focus.top() >= menu.top() && focus.bottom() <= menu.bottom(), "{focus:?} in {menu:?}");
            view.simulate_keystrokes("escape");
            view.simulate_keystrokes("alt-f right end");
            view.run_until_parked();
            let last = view.debug_bounds("Durty folder…").unwrap();
            assert!(last.bottom() <= viewport.height, "{last:?} in {viewport:?}");
            view.simulate_keystrokes("escape escape");
        }
    }
}
