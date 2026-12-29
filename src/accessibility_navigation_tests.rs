use gpui::{
    AccessibleRequest, ClickEvent, Context, IntoElement, KeyDownEvent, KeyUpEvent, KeyboardButton,
    Keystroke, Render, SharedString, TestAppContext, Window, div, prelude::*, px,
};

#[derive(Default)]
struct NavigationFixture {
    clicks: Vec<(&'static str, KeyboardButton)>,
    modal: bool,
    recording_shortcut: bool,
    value: SharedString,
}

impl Render for NavigationFixture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_accessible_navigation_enabled(!self.recording_shortcut);
        let button = |name: &'static str| {
            div()
                .id(name)
                .size(px(32.))
                .accessible_name(name)
                .on_click(cx.listener(move |this, event, _, _| {
                    let ClickEvent::Keyboard(event) = event else {
                        panic!("keyboard navigation must not synthesize a pointer click");
                    };
                    this.clicks.push((name, event.button));
                }))
        };
        div()
            .size_full()
            .child(button("Background"))
            .child(
                div()
                    .relative()
                    .size(px(16.))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .size(px(32.))
                            .accessible_name("Partly shown"),
                    )
                    .child(button("Off screen").absolute().left(px(40.))),
            )
            .child(button("Invisible").opacity(0.))
            .child(
                div()
                    .size_full()
                    .when(self.modal, |overlay| overlay.accessible_scope())
                    .child(button("Disabled").accessible_disabled(true))
                    .child(div().size(px(20.)).accessible_name("Read only"))
                    .child(
                        div()
                            .size(px(20.))
                            .accessible_name("Already editing")
                            .accessible_focused(self.value.is_empty())
                            .accessible_value("")
                            .on_accessible_value(|_, _, _| {}),
                    )
                    .child(button("First").accessible_checked(!self.clicks.is_empty()))
                    .child(
                        button("Last")
                            .accessible_focused(!self.value.is_empty())
                            .accessible_value(self.value.clone())
                            .on_accessible_value(cx.listener(
                                |this, value: &SharedString, _, cx| {
                                    this.value = value.clone();
                                    cx.notify();
                                },
                            )),
                    ),
            )
    }
}

#[gpui::test]
fn accessible_navigation_uses_visible_bounds_and_leaves_shortcut_recording_alone(
    cx: &mut TestAppContext,
) {
    let (fixture, view) = cx.add_window_view(|_, _| NavigationFixture {
        recording_shortcut: true,
        ..Default::default()
    });
    let controls = view.update(|window, _| window.accessible_controls());
    assert!(
        !controls
            .iter()
            .any(|c| matches!(c.name.as_str(), "Off screen" | "Invisible"))
    );
    let clipped = controls
        .iter()
        .find(|c| c.name.as_str() == "Partly shown")
        .unwrap();
    assert_eq!(clipped.bounds.size, gpui::size(px(16.), px(16.)));
    view.simulate_keystrokes("f7 enter");
    fixture.update(view, |fixture, _| assert!(fixture.clicks.is_empty()));
}

#[gpui::test]
fn accessible_requests_use_current_actions_and_reject_hidden_controls(cx: &mut TestAppContext) {
    let (fixture, view) = cx.add_window_view(|_, _| NavigationFixture::default());
    let controls = view.update(|window, _| window.accessible_controls());
    let request = |name: &str| AccessibleRequest {
        id: controls
            .iter()
            .find(|c| c.name.as_str() == name)
            .unwrap()
            .id,
        focus: false,
        value: None,
        selection: None,
    };
    view.simulate_event(AccessibleRequest {
        focus: true,
        ..request("First")
    });
    let focused = view.update(|window, _| window.accessible_controls());
    assert_eq!(
        focused.iter().find(|c| c.focused).unwrap().id,
        request("First").id
    );
    view.simulate_keystrokes("enter");
    view.simulate_event(AccessibleRequest {
        value: Some("coat".into()),
        ..request("Last")
    });
    // Refocusing after SetValue must preserve the draft without re-clicking the field.
    view.simulate_event(AccessibleRequest {
        focus: true,
        ..request("Last")
    });
    let updated = view.update(|window, _| window.accessible_controls());
    let toggle = updated
        .iter()
        .find(|c| c.id == request("First").id)
        .unwrap();
    assert_eq!(toggle.checked, Some(true));
    let edit = updated.iter().find(|c| c.id == request("Last").id).unwrap();
    assert!(edit.writable);
    assert_eq!(edit.value.as_ref().map(SharedString::as_str), Some("coat"));
    view.simulate_event(request("Disabled"));
    fixture.update(view, |fixture, cx| {
        fixture.modal = true;
        cx.notify();
    });
    view.simulate_event(request("Background"));
    // Same label and GPUI element ID, different scope. A stale request must not cross it.
    view.simulate_event(request("First"));
    fixture.update(view, |fixture, _| {
        assert_eq!(fixture.clicks, [("First", KeyboardButton::Enter)]);
    });
}

#[derive(Default)]
struct SelectionFixture {
    text: SharedString,
    selection: (usize, usize),
}

impl Render for SelectionFixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = div()
            .w(px(150.))
            .h(px(25.))
            .accessible_selection(self.selection.0, self.selection.1)
            .on_accessible_selection(cx.listener(|s, &range, _, cx| {
                s.selection = range;
                cx.notify();
            }))
            .when(!self.text.is_empty(), |field| {
                let run = |bytes: std::ops::Range<usize>, width| {
                    let text = gpui::StyledText::new(self.text[bytes.clone()].to_owned());
                    div()
                        .w(px(width))
                        .truncate()
                        .text_ellipsis_start()
                        .accessible_text_run(text.layout().clone(), bytes, true)
                        .child(text)
                };
                let (a, b) = self.selection;
                let len = self.text.len();
                if a == b {
                    field.child(run(0..len, 150.))
                } else {
                    field
                        .flex()
                        .child(run(0..a.min(b), 30.))
                        .child(run(a.min(b)..a.max(b), 90.))
                        .child(run(a.max(b)..len, 30.))
                }
            });
        div()
            .size_full()
            .pl(px(40.))
            .child(
                div()
                    .id("editor")
                    .accessible_name("Editor")
                    .accessible_value(self.text.clone())
                    .on_click(|_, _, _| panic!("Select must never invoke the editor"))
                    .child(field),
            )
            // A sibling without an edit parent must never claim the preceding field.
            .child(div().size(px(20.)).accessible_selection(70, 80))
    }
}

#[gpui::test]
fn accessible_selection_uses_glyph_positions_and_valid_utf8_boundaries(cx: &mut TestAppContext) {
    let (fixture, view) = cx.add_window_view(|_, _| SelectionFixture::default());
    let editor = |window: &mut Window, _: &mut gpui::App| {
        window
            .accessible_controls()
            .into_iter()
            .find(|c| c.name.as_str() == "Editor")
            .unwrap()
    };
    let empty = view.update(editor);
    assert_eq!(empty.selection, Some((0, 0)));
    assert_eq!(empty.text_positions, [(0, px(40.))]);
    let select = |anchor, caret, text: &str| AccessibleRequest {
        id: empty.id,
        focus: false,
        value: None,
        selection: Some(gpui::AccessibleSelection {
            text: text.to_owned().into(),
            anchor,
            caret,
            scroll_to_top: None,
        }),
    };
    fixture.update(view, |s, cx| {
        s.text = "aéb".into();
        cx.notify();
    });
    view.run_until_parked();
    view.simulate_event(select(3, 1, "aéb"));
    let edited = view.update(editor);
    assert_eq!(edited.selection, Some((3, 1)));
    assert!(!edited.writable);
    assert_eq!(edited.visible_text, [0..4]);
    let positions = &edited.text_positions;
    assert_eq!(positions.first().unwrap().0, 0);
    assert_eq!(positions.last().unwrap().0, 4);
    assert!(
        positions
            .iter()
            .all(|(byte, x)| *byte != 2 && *x >= px(40.))
    );
    assert!(positions.last().unwrap().1 > positions.first().unwrap().1);
    view.simulate_event(select(2, 4, "aéb"));
    view.simulate_event(select(0, 5, "aéb"));
    assert_eq!(view.update(editor).selection, Some((3, 1)));
    view.update(|window, cx| {
        fixture.update(cx, |s, _| {
            s.text = "é".repeat(100).into();
            s.selection = (200, 200);
        });
        window.refresh();
    });
    // The old offsets are valid in both strings. The new value must still reject them.
    view.simulate_event(select(0, 4, "aéb"));
    assert_eq!(view.update(editor).selection, Some((200, 200)));
    let clipped = view.update(editor);
    let positions = clipped.text_positions;
    assert_eq!(clipped.visible_text, [positions.first().unwrap().0..200]);
    assert!(positions.first().unwrap().0 > 0);
    assert_eq!(positions.last().unwrap().0, 200);
    assert!(
        positions
            .iter()
            .all(|(byte, x)| byte % 2 == 0 && *x >= px(40.) && *x <= px(190.))
    );
    view.simulate_event(select(2, 198, &"é".repeat(100)));
    let visible = view.update(editor).visible_text;
    assert_eq!(visible.len(), 2);
    assert_eq!(visible[0], 0..2);
    assert!(visible[1].start > 2 && visible[1].end == 200);
}

#[gpui::test]
fn accessible_focus_transfers_to_the_real_editor(cx: &mut TestAppContext) {
    let (fixture, view) = cx.add_window_view(|_, _| NavigationFixture::default());
    let controls = view.update(|window, _| window.accessible_controls());
    let focus = |name: &str| AccessibleRequest {
        id: controls
            .iter()
            .find(|c| c.name.as_str() == name)
            .unwrap()
            .id,
        focus: true,
        value: None,
        selection: None,
    };
    view.simulate_keystrokes("f7");
    view.simulate_event(focus("Already editing"));
    let updated = view.update(|window, _| window.accessible_controls());
    assert_eq!(
        updated.iter().find(|c| c.focused).unwrap().id,
        focus("Already editing").id
    );
    view.simulate_keystrokes("f7");
    view.simulate_event(focus("Last"));
    view.simulate_keystrokes("enter");
    fixture.update(view, |fixture, _| {
        assert_eq!(fixture.clicks, [("Last", KeyboardButton::Enter)]);
    });
}

#[gpui::test]
fn accessible_navigation_wraps_and_respects_modal_scope(cx: &mut TestAppContext) {
    let (fixture, view) = cx.add_window_view(|_, _| NavigationFixture::default());
    view.simulate_keystrokes("f7 enter");
    fixture.update(view, |fixture, cx| {
        assert_eq!(fixture.clicks, [("Background", KeyboardButton::Enter)]);
        fixture.modal = true;
        cx.notify();
    });
    view.simulate_keystrokes("f7 enter f7 shift-tab space f7 tab tab enter");
    fixture.update(view, |fixture, _| {
        assert_eq!(
            fixture.clicks,
            [
                ("Background", KeyboardButton::Enter),
                ("First", KeyboardButton::Enter),
                ("Last", KeyboardButton::Space),
                ("First", KeyboardButton::Enter),
            ]
        );
    });
}

#[gpui::test]
fn accessible_navigation_cancels_and_consumes_held_activation(cx: &mut TestAppContext) {
    let (fixture, view) = cx.add_window_view(|_, _| NavigationFixture::default());
    view.simulate_keystrokes("f7 escape enter ctrl-f7 enter f7 f7 enter f7 tab enter");
    let keystroke = Keystroke::parse("enter").unwrap();
    view.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: true,
        prefer_character_input: false,
    });
    view.simulate_event(KeyUpEvent { keystroke });
    fixture.update(view, |fixture, _| {
        assert_eq!(fixture.clicks, [("First", KeyboardButton::Enter)]);
    });
}
