use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Field {
    Fit(bool),
    Shine,
    Falloff,
    Size(usize),
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    field: Field,
    start: f32,
    initial: f32,
    value: f32,
    index: usize,
    texture: usize,
}

impl Field {
    fn adjust(self, initial: f32, dx: f32, fine: bool) -> f32 {
        let (low, high, step) = match self {
            Self::Fit(true) => (-3., 3., 0.01),
            Self::Fit(false) => (-1., 1., 0.01),
            Self::Shine => (0., initial.max(2.), 0.01),
            Self::Falloff => (0., initial.max(100.), 0.5),
            Self::Size(_) => (1., 4096., if fine { 1. } else { 16. }),
        };
        let ticks = (dx
            / if fine && !matches!(self, Self::Size(_)) {
                8.
            } else {
                1.
            })
        .trunc();
        if ticks == 0. {
            return initial;
        }
        (initial + ticks * step).clamp(low, high)
    }
}

pub(super) fn bind(field: Field, initial: f32, element: Div, cx: &Context<Studio>) -> Div {
    element.cursor_col_resize().on_mouse_down(
        MouseButton::Left,
        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
            if s.busy {
                return;
            }
            if let Field::Size(axis) = field
                && let Some(draft) = s.tools.size_draft.as_mut()
            {
                draft.axis = axis;
                draft.replace = true;
            }
            s.tools.number_drag = Some(Drag {
                field,
                initial,
                start: f32::from(e.position.x),
                value: initial,
                index: s.index,
                texture: s.texture,
            });
            cx.stop_propagation();
            cx.notify();
        }),
    )
}

impl State {
    pub(super) fn pending(&self, field: Field) -> Option<f32> {
        self.number_drag
            .filter(|d| d.field == field && d.value != d.initial)
            .map(|d| d.value)
    }
}

impl Studio {
    pub(crate) fn cancel_number_drag(&mut self) -> bool {
        self.tools.number_drag.take().is_some()
    }

    pub(crate) fn drag_number(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.tools.number_drag.as_mut() else {
            return false;
        };
        if self.busy
            || event.pressed_button != Some(MouseButton::Left)
            || drag.index != self.index
            || drag.texture != self.texture
        {
            self.tools.number_drag = None;
        } else {
            drag.value = drag.field.adjust(
                drag.initial,
                f32::from(event.position.x) - drag.start,
                event.modifiers.shift,
            );
        }
        cx.notify();
        true
    }

    pub(crate) fn finish_number(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.tools.number_drag.take() else {
            return;
        };
        cx.notify();
        if self.busy
            || drag.index != self.index
            || drag.texture != self.texture
            || drag.value == drag.initial
        {
            return;
        }
        let delta = drag.value - drag.initial;
        let tool = match drag.field {
            Field::Fit(_) => {
                let n = (100. * drag.value).round() as i16 - (100. * drag.initial).round() as i16;
                if n == 0 {
                    return;
                }
                Tool::Fit(n)
            }
            Field::Shine => Tool::Shine(delta),
            Field::Falloff => Tool::Falloff(delta),
            Field::Size(axis) => {
                if let Some(draft) = self.tools.size_draft.as_mut() {
                    draft.values[axis] = (drag.value as u32).to_string();
                }
                return;
            }
        };
        self.act(Action::Tool(tool), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::Field;
    #[test]
    fn numeric_drags_respect_bounds_and_shift_precision() {
        assert_eq!(Field::Size(0).adjust(1024., 10., false), 1184.);
        assert_eq!(Field::Size(0).adjust(1024., 10., true), 1034.);
        assert_eq!(Field::Size(0).adjust(4095., 10., false), 4096.);
        assert_eq!(Field::Fit(false).adjust(0., -500., false), -1.);
        assert_eq!(Field::Fit(true).adjust(0., -500., false), -3.);
        assert_eq!(Field::Shine.adjust(0.3, -500., false), 0.);
        assert_eq!(Field::Falloff.adjust(35., -8., true), 34.5);
    }
}
