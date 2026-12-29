use super::*;

// Calculated only on a Windows settings change, never in the paint loop.
#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub window: u32,
    pub selected_text: u32,
    text: u32,
    selected: u32,
    soft: u32,
    hover: u32,
    focus: u32,
    warning: u32,
    danger: u32,
    success: u32,
}

#[cfg(any(windows, test))]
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

#[cfg(any(windows, test))]
pub(super) fn ratio(a: u32, b: u32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Palette {
    #[cfg(all(windows, not(test)))]
    pub fn windows(
        settings: &windows::UI::ViewManagement::UISettings,
    ) -> windows::core::Result<Self> {
        use windows::UI::ViewManagement::UIElementType as Role;
        let colour = |role| {
            settings
                .UIElementColor(role)
                .map(|c| u32::from_be_bytes([0, c.R, c.G, c.B]))
        };
        Ok(Self::new(
            colour(Role::Window)?,
            colour(Role::WindowText)?,
            colour(Role::Highlight)?,
            colour(Role::HighlightText)?,
            colour(Role::Hotlight).unwrap_or(TEXT_PRIMARY),
        ))
    }

    #[cfg(any(windows, test))]
    pub fn fallback() -> Self {
        Self::new(0, 0xffffff, 0x005eb6, 0xffffff, 0xffff00)
    }

    #[cfg(any(windows, test))]
    pub fn new(window: u32, text: u32, selected: u32, selected_text: u32, focus: u32) -> Self {
        let readable = |fg, bg| {
            if ratio(fg, bg) >= 4.5 {
                fg
            } else if ratio(0, bg) >= ratio(0xffffff, bg) {
                0
            } else {
                0xffffff
            }
        };
        let text = readable(text, window);
        let selected = if ratio(selected, window) >= 3. {
            selected
        } else {
            text
        };
        let selected_text = readable(selected_text, selected);

        // HighlightText belongs on Highlight. Rows also contain ordinary text,
        // so tint their background only as far as that text stays readable.
        let tint = |steps| {
            (1..=steps)
                .rev()
                .find_map(|n: u32| {
                    let mix = |shift: u32| {
                        let a = (window >> shift) & 255;
                        let b = (selected >> shift) & 255;
                        ((a * (16 - n) + b * n) / 16) << shift
                    };
                    let bg = mix(16) | mix(8) | mix(0);
                    (ratio(text, bg) >= 4.5).then_some(bg)
                })
                .unwrap_or(window)
        };
        let soft = tint(16);
        let hover = tint(4);
        let legible = |fg| {
            if [window, soft, hover].iter().all(|&bg| ratio(fg, bg) >= 4.5) {
                fg
            } else {
                text
            }
        };
        Self {
            window,
            text,
            selected,
            selected_text,
            soft,
            hover,
            focus: legible(focus),
            warning: legible(0xffe28a),
            danger: legible(0xffd5d5),
            success: legible(0x81ff9c),
        }
    }

    pub fn colour(&self, token: u32) -> u32 {
        // Include the local fills and labels still used by the review panes,
        // thumbnail placeholders, tooltips and inspector.
        match token {
            BG_CANVAS | BG_PANEL | BG_CARD | BG_INPUT | BG_CONTROL | DANGER_BG | SUCCESS_BG
            | WARNING_BG | 0x121419 | 0x141414 | 0x141820 | 0x393939 | 0x515761 | 0x292d32 => {
                self.window
            }
            BG_CONTROL_HOVER | DANGER_HOVER | 0x393239 | 0x454545 | 0x45484d | 0x484848 => {
                self.hover
            }
            BORDER_STRONG | BORDER_SUBTLE | TEXT_PRIMARY | TEXT_MUTED | TEXT_DIM | 0x505050
            | 0x707070 | 0xffffff | 0xf4f7fb => self.text,
            ACCENT | ACCENT_HOVER | ACCENT_ACTIVE => self.selected,
            ACCENT_SOFT => self.soft,
            ACCENT_BORDER | FOCUS_RING | 0xc6e8ff => self.focus,
            WARNING_BORDER | WARNING_TEXT | 0xffcf79 | 0xffcc80 | 0xffd997 => self.warning,
            DANGER_BORDER | DANGER_TEXT | 0xffc7bc => self.danger,
            SUCCESS_BORDER | SUCCESS_TEXT | 0xb4ecd1 => self.success,
            other => other,
        }
    }
}
