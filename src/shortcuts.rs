use crate::{
    Action, Studio, pack,
    tools::Tool,
    wardrobe::layouts::{Command::Recall, Slot},
};
use anyhow::{Context, Result, ensure};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::LazyLock,
};

const MENU: &str = "Shortcuts > ";
const CHOOSE: &str = "Assign shortcut > ";
// Keys omitted here already have a Ctrl handler (some also accept Shift).
const FREE: &str = "ceghjlmpqrtuvx";

pub(super) struct Palette {
    pub(super) prefix: String,
    pub(super) input: crate::ui::TextInput,
    pub(super) selected: usize,
}

impl Default for Palette {
    fn default() -> Self {
        Self::prompt("")
    }
}

impl Palette {
    pub(super) fn prompt(prefix: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
            input: crate::ui::TextInput::default().with_max_len(60),
            selected: 0,
        }
    }

    pub(super) fn query(&self) -> String {
        // Only an editor action may enter a case-sensitive prompt like "Position ".
        format!("{}{}", self.prefix, self.input.text.to_ascii_lowercase())
    }

    pub(super) fn rows(height: gpui::Pixels) -> usize {
        // Leave room for the top inset, input and page controls.
        ((f32::from(height) - 200.) / 34.).clamp(1., 10.) as usize
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Menu,
    Choose(usize),
    Assign(usize, Option<usize>),
    Reset,
    Copy,
    Paste,
}

const ACTIONS: &[(&str, Action)] = &[
    ("Copy garment properties", Action::Shortcut(Command::Copy)),
    ("Paste garment properties", Action::Shortcut(Command::Paste)),
    ("Check project", Action::Tool(Tool::Check)),
    ("Fit garment", Action::FitView),
    ("Expand viewport", Action::Expand),
    ("Previous garment", Action::Prev),
    ("Next garment", Action::Next),
    ("Previous texture", Action::PreviousTexture),
    ("Next texture", Action::Texture),
    ("Rename garment", Action::Tool(Tool::EditName)),
    ("Mark garment", Action::Tool(Tool::Mark)),
    ("Save PNG", Action::Snapshot),
    ("Turntable", Action::Turntable),
    ("Play or pause motion", Action::Tool(Tool::Playback)),
    (
        "Browse workspace",
        Action::WorkspaceLayout(Recall(Slot::Browse)),
    ),
    (
        "Textures workspace",
        Action::WorkspaceLayout(Recall(Slot::Textures)),
    ),
    (
        "Issues workspace",
        Action::WorkspaceLayout(Recall(Slot::Issues)),
    ),
    ("Toggle garment browser", Action::ToggleSidebar(true)),
    ("Toggle inspector", Action::ToggleSidebar(false)),
    (
        "Toggle favourite",
        Action::Browser(crate::wardrobe::Change::Favourite),
    ),
    ("Open motion preset", Action::Tool(Tool::OpenMotionPreset)),
    ("Save motion preset", Action::Tool(Tool::SaveMotionPreset)),
    (
        "Scan motion for clipping",
        Action::Tool(Tool::ScanClipping(false)),
    ),
    ("Worst clipped pose", Action::Tool(Tool::ClippingStep(0))),
    ("Frame crossings", Action::Tool(Tool::FrameCrossings)),
    ("Next clipping layer", Action::Tool(Tool::ClippingLayer(1))),
    ("Next issue", Action::Tool(Tool::StepIssue(false))),
    ("Previous issue", Action::Tool(Tool::StepIssue(true))),
    (
        "Inspect duplicate groups",
        Action::Tool(Tool::DuplicateGroups),
    ),
    (
        "Compare marked garments",
        Action::Browser(crate::wardrobe::Change::Layout(
            crate::wardrobe::Mode::Compare,
        )),
    ),
    ("Optimise entire pack", Action::Tool(Tool::OptimisePack)),
    ("Compare textures", Action::Tool(Tool::CompareTextures)),
    ("Pin 3D reference", Action::Tool(Tool::PinScene)),
    ("Before/after wipe", Action::Tool(Tool::Wipe)),
    ("Side by side", Action::Tool(Tool::SideBySide)),
    ("Toggle wireframe", Action::Tool(Tool::Wire)),
    ("Operation history", Action::HistoryLog),
];

type Bindings = BTreeMap<String, String>;

struct Chord {
    key: String,
    shift: bool,
    stored: String,
    label: String,
}

// Older preferences store Ctrl+Shift letters as a single lower-case character.
// Leave Ctrl+C/V/X for the clipboard, Ctrl+F4 for closing and F11 for fullscreen.
static CHORDS: LazyLock<Vec<Chord>> = LazyLock::new(|| {
    let mut chords = Vec::new();
    for shift in [true, false] {
        for key in FREE
            .chars()
            .filter(|c| shift || !"cvx".contains(*c))
            .map(|c| c.to_string())
            .chain(
                (1..=12)
                    .filter(|n| !matches!(*n, 4 | 11))
                    .map(|n| format!("f{n}")),
            )
        {
            let prefix = if shift { "Ctrl+Shift+" } else { "Ctrl+" };
            let label = format!("{prefix}{}", key.to_ascii_uppercase());
            let stored = if shift && key.len() == 1 {
                key.clone()
            } else {
                label.to_ascii_lowercase()
            };
            chords.push(Chord {
                key,
                shift,
                stored,
                label,
            });
        }
    }
    chords
});

fn chord(key: &str, mods: gpui::Modifiers) -> Option<usize> {
    if mods != gpui::Modifiers::control() && mods != gpui::Modifiers::control_shift() {
        return None;
    }
    CHORDS
        .iter()
        .position(|c| c.shift == mods.shift && c.key.eq_ignore_ascii_case(key))
}

fn defaults() -> Bindings {
    [
        (ACTIONS[0].0.to_owned(), "c".into()),
        (ACTIONS[1].0.to_owned(), "v".into()),
    ]
    .into()
}

fn valid(keys: &Bindings) -> bool {
    let mut used = BTreeSet::new();
    keys.iter().all(|(name, key)| {
        CHORDS.iter().any(|c| &c.stored == key)
            && ACTIONS.iter().any(|(n, _)| n == name)
            && used.insert(key)
    })
}

fn load(path: &Path) -> Bindings {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(valid)
        .unwrap_or_else(defaults)
}

fn save(path: &Path, keys: &Bindings) -> Result<()> {
    ensure!(valid(keys), "Shortcut already assigned or unavailable");
    let parent = path.parent().context("Missing settings folder")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut tmp, keys)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

fn file() -> Option<std::path::PathBuf> {
    crate::session_file().map(|p| p.with_file_name("shortcuts.json"))
}

// Shared by every project tab on the UI thread. Do not put garment data on
// the system clipboard or load untrusted settings as executable commands.
thread_local! {
    static KEYS:RefCell<Bindings>=RefCell::new(file().as_deref().map_or_else(defaults,load));
    static CLIP:RefCell<Option<Properties>>=const{RefCell::new(None)};
}

#[derive(Clone, PartialEq)]
struct Properties {
    slot: String,
    behaviour: pack::Behavior,
    auto_compress: bool,
    map_limits: Option<[u32; 3]>,
    ydd_limit: Option<u32>,
    blink: bool,
}

impl Properties {
    fn read(item: &pack::Item) -> Self {
        Self {
            slot: item.slot.clone(),
            behaviour: item.behavior.clone(),
            auto_compress: item.auto_compress,
            map_limits: item.build_map_limits,
            ydd_limit: item.build_ydd_limit,
            blink: item.equip_blink,
        }
    }
    fn apply(self, item: &mut pack::Item) {
        item.behavior = self.behaviour;
        item.auto_compress = self.auto_compress;
        item.build_map_limits = self.map_limits;
        item.build_ydd_limit = self.ydd_limit;
        item.equip_blink = self.blink;
    }
}

fn choice(index: usize) -> Result<&'static str> {
    ACTIONS.get(index).map(|a| a.0).context("Unknown command")
}

pub(super) fn run(studio: &mut Studio, cmd: Command) -> Result<()> {
    match cmd {
        Command::Menu => studio.palette = Some(Palette::prompt(MENU)),
        Command::Choose(index) => {
            studio.palette = Some(Palette::prompt(format!("{CHOOSE}{}", choice(index)?)))
        }
        Command::Assign(..) | Command::Reset => {
            let mut keys = KEYS.with_borrow(Clone::clone);
            if let Command::Assign(i, key) = cmd {
                let name = choice(i)?;
                if let Some(k) = key {
                    let binding = CHORDS.get(k).context("Unknown shortcut")?;
                    keys.insert(name.to_owned(), binding.stored.clone());
                } else {
                    keys.remove(name);
                }
            } else {
                keys = defaults();
            }
            save(&file().context("Cannot locate local settings")?, &keys)?;
            KEYS.set(keys);
            studio.palette = Some(Palette::prompt(MENU));
            studio.message = "Keyboard shortcuts saved.".into();
        }
        Command::Copy | Command::Paste => {
            let item = studio
                .p
                .items
                .get(studio.index)
                .context("Select a garment first")?;
            ensure!(
                !item.reserved_drawable,
                "Choose a garment outside reserved slots"
            );
            let current = Properties::read(item);
            if matches!(cmd, Command::Copy) {
                CLIP.set(Some(current));
                studio.message = "Copied sound, flags, blink and texture settings.".into();
            } else {
                let source = CLIP
                    .with_borrow(Clone::clone)
                    .context("Copy garment properties first")?;
                ensure!(
                    source.slot == current.slot,
                    "Paste into a garment of the same category"
                );
                if current == source {
                    studio.message = "Garment properties already match.".into();
                } else {
                    studio.edit();
                    source.apply(&mut studio.p.items[studio.index]);
                    studio.message =
                        "Pasted sound, flags, blink and texture settings. Ctrl+Z to undo.".into();
                }
            }
        }
    }
    Ok(())
}

type Rows = Vec<(&'static str, Action)>;

// The command palette takes static labels. Build the bounded set just once.
static LABELS: LazyLock<Vec<Vec<String>>> = LazyLock::new(|| {
    ACTIONS
        .iter()
        .map(|(name, _)| {
            std::iter::once(format!("{name}    Unassigned"))
                .chain(CHORDS.iter().map(|c| format!("{name}    {}", c.label)))
                .collect()
        })
        .collect()
});

pub(super) fn assigning(query: &str) -> bool {
    query.starts_with(CHOOSE)
}

// Keep the action name immutable while choosing a key. A new letter replaces
// the previous filter so a reserved chord can never select a different action.
pub(super) fn handle_picker(query: &mut String, key: &str, mods: gpui::Modifiers) -> bool {
    if query == MENU && key == "backspace" {
        return true;
    }
    let Some(assignment) = query.strip_prefix(CHOOSE) else {
        return false;
    };
    let (name, typed) = assignment.split_once(" · ").unwrap_or((assignment, ""));
    let ctrl_only = typed.starts_with("Ctrl+") && !typed.starts_with("Ctrl+Shift+");
    match key {
        "tab" if ctrl_only => *query = format!("{CHOOSE}{name}"),
        "tab" => *query = format!("{CHOOSE}{name} · Ctrl+"),
        "backspace" if typed.is_empty() => *query = MENU.into(),
        "backspace" => *query = format!("{CHOOSE}{name}"),
        "space" => (),
        k if k.len() == 1 || k.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok()) => {
            // Typing a bare letter still filters the original Ctrl+Shift choices.
            let mods = if !mods.control && !mods.alt && !mods.platform {
                if ctrl_only {
                    gpui::Modifiers::control()
                } else {
                    gpui::Modifiers::control_shift()
                }
            } else {
                mods
            };
            let reserved = if ctrl_only {
                "Ctrl+Reserved"
            } else {
                "Reserved"
            };
            let label = chord(k, mods).map_or(reserved, |i| CHORDS[i].label.as_str());
            *query = format!("{CHOOSE}{name} · {label}");
        }
        _ => return false,
    }
    true
}

pub(super) fn unavailable(query: &str) -> String {
    if let Some((_, label)) = query.split_once(" · ")
        && let Some(chord) = CHORDS.iter().find(|c| c.label == label)
        && let Some(action) = KEYS.with_borrow(|keys| {
            keys.iter()
                .find(|(_, k)| **k == chord.stored)
                .map(|(name, _)| name.clone())
        })
    {
        return format!("Already assigned to {action}");
    }
    "Reserved key · Choose another shortcut".to_owned()
}

pub(super) fn menu(filter: &str) -> Option<Rows> {
    if let Some(query) = filter.strip_prefix(MENU) {
        let query = query.to_lowercase();
        let mut rows = KEYS.with_borrow(|keys| {
            ACTIONS
                .iter()
                .enumerate()
                .filter_map(|(i, (name, _))| {
                    let col = keys
                        .get(*name)
                        .and_then(|k| CHORDS.iter().position(|c| &c.stored == k))
                        .map_or(0, |v| v + 1);
                    let label = LABELS[i][col].as_str();
                    let search = label.to_lowercase();
                    query
                        .split_whitespace()
                        .all(|word| search.contains(word))
                        .then_some((label, Action::Shortcut(Command::Choose(i))))
                })
                .collect::<Rows>()
        });
        if query
            .split_whitespace()
            .all(|word| "restore default shortcuts".contains(word))
        {
            rows.push((
                "Restore default shortcuts",
                Action::Shortcut(Command::Reset),
            ));
        }
        return Some(rows);
    }
    let assignment = filter.strip_prefix(CHOOSE)?;
    let (name, typed) = assignment.split_once(" · ").unwrap_or((assignment, ""));
    let i = ACTIONS.iter().position(|a| a.0 == name)?;
    Some(KEYS.with_borrow(|keys| {
        let mut rows = Rows::new();
        for (j, c) in CHORDS.iter().enumerate() {
            if (typed.is_empty() || (typed == "Ctrl+" && !c.shift) || typed == c.label)
                && !keys.values().any(|k| k == &c.stored)
            {
                rows.push((
                    LABELS[i][j + 1].as_str(),
                    Action::Shortcut(Command::Assign(i, Some(j))),
                ));
            }
        }
        if !typed.is_empty() {
            return rows;
        }
        if keys.contains_key(name) {
            // Keep removal on the first page without making it the default action.
            rows.insert(
                1.min(rows.len()),
                (
                    "Remove shortcut",
                    Action::Shortcut(Command::Assign(i, None)),
                ),
            );
        } else if rows.is_empty() {
            rows.push((
                "All shortcuts assigned · Return to shortcuts",
                Action::Shortcut(Command::Menu),
            ));
        }
        rows
    }))
}

pub(super) fn lookup(e: &gpui::KeyDownEvent, studio: &Studio) -> Option<Action> {
    if e.is_held {
        return None;
    }
    let index = chord(&e.keystroke.key, e.keystroke.modifiers)?;
    KEYS.with_borrow(|keys| {
        ACTIONS
            .iter()
            .find(|(name, _)| keys.get(*name) == Some(&CHORDS[index].stored))
            .map(|entry| match entry.1 {
                Action::Tool(Tool::StepIssue(previous)) => {
                    Action::Tool(studio.tools.issue_action(previous))
                }
                a => a,
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_keeps_prompts_out_of_search_text_and_reaches_remove() {
        let mut p = Palette::default();
        p.input.insert_str("Position 2");
        assert_eq!(p.query(), "position 2");
        let mut p = Palette::prompt("Position ");
        p.input.insert_str("2");
        assert_eq!(p.query(), "Position 2");
        KEYS.set(defaults());
        let rows = menu(&format!("{MENU}properties copy")).unwrap();
        assert!(matches!(
            rows.as_slice(),
            [(_, Action::Shortcut(Command::Choose(0)))]
        ));
        let rows = menu(&format!("{CHOOSE}{}", ACTIONS[0].0)).unwrap();
        assert!(matches!(
            rows[1].1,
            Action::Shortcut(Command::Assign(0, None))
        ));
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn palette_pages_edits_and_requires_deliberate_enter(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s
        });
        view.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(640.)));
        view.run_until_parked();
        editor.update(view, |_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("Keyboard shortcuts".into()));
        });
        view.simulate_keystrokes("ctrl-k x ctrl-a ctrl-v enter");
        view.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
            is_held: true,
            prefer_character_input: false,
        });
        view.simulate_keystrokes("pagedown");
        editor.update(view, |s, _| {
            let p = s.palette.as_ref().unwrap();
            assert_eq!(p.query(), MENU);
            assert_eq!(p.selected, 10);
        });
        view.simulate_keystrokes("end");
        editor.update(view, |s, _| {
            let p = s.palette.as_ref().unwrap();
            assert_eq!(p.selected, s.commands(MENU).len() - 1);
        });
        view.simulate_keystrokes("home c p left o");
        editor.update(view, |s, _| {
            let p = s.palette.as_ref().unwrap();
            assert_eq!(p.input.text, "cop");
            assert_eq!(p.selected, 0);
        });
        view.simulate_keystrokes("ctrl-a backspace backspace");
        editor.update(view, |s, _| {
            let p = s.palette.as_ref().unwrap();
            assert_eq!(p.query(), MENU);
            let frame = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
                image::RgbaImage::new(1, 1),
            )]));
            s.tools.comparison = Some(crate::tools::TextureComparison {
                images: [("a".into(), frame.clone()), ("b".into(), frame)],
                difference: None,
                show_difference: false,
            });
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| {
            assert!(s.palette.is_none());
            assert!(s.tools.comparison.is_some());
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn garment_shortcuts_survive_library_filters(cx: &mut gpui::TestAppContext) {
        let mut bindings = defaults();
        bindings.insert("Expand viewport".into(), "ctrl+f7".into());
        KEYS.set(bindings);
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.set_project(dir.path().join("filters.vcloth"), true).unwrap();
            for n in 0..2 {
                s.p.items.push(pack::Item {
                    model: format!("coat_{n}.ydd"),
                    gender: "female".into(),
                    slot: "jbib".into(),
                    auto_compress: n == 0,
                    ..Default::default()
                });
            }
            s
        });
        editor.update(view, |s, cx| s.act(Action::FilterGender(true), cx));
        view.simulate_keystrokes("ctrl-shift-c");
        editor.update(view, |s, cx| {
            assert!(CLIP.with_borrow(|c| c.as_ref().is_some_and(|p| p.auto_compress)));
            s.index = 1;
            s.act(Action::FilterSlot(Some("jbib")), cx);
        });
        view.simulate_keystrokes("ctrl-shift-v");
        editor.update(view, |s, _| {
            assert!(s.p.items[1].auto_compress);
            let q = s.query.as_ref().unwrap();
            assert_eq!(q.female, Some(true));
            assert_eq!(q.slot, Some("jbib"));
            assert!(q.text.is_empty());
        });
        view.simulate_keystrokes("ctrl-f c o ctrl-f7");
        editor.update(view, |s, cx| {
            assert_eq!(s.query.as_ref().unwrap().text, "co");
            assert!(!s.expanded);
            s.act(Action::FilterKind(true), cx);
            s.act(Action::FilterKind(true), cx);
        });
        view.simulate_keystrokes("ctrl-f7");
        editor.update(view, |s, _| {
            assert_eq!(s.query.as_ref().unwrap().text, "co");
            assert!(s.expanded);
        });
        KEYS.set(defaults());
        CLIP.set(None);
    }
    #[test]
    fn available_chords_do_not_shadow_editor_commands() -> Result<()> {
        assert!(!FREE.contains(|c: char| "kawfonisbzdy".contains(c)));
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("bindings.json");
        let mut keys = defaults();
        keys.insert(choice(2)?.to_string(), "j".into());
        save(&path, &keys)?;
        assert_eq!(load(&path), keys);
        keys.insert(choice(3)?.to_string(), "j".into());
        assert!(save(&path, &keys).is_err());
        keys.insert(choice(3)?.to_string(), "s".into());
        assert!(save(&path, &keys).is_err());
        assert_eq!(load(&path).len(), 3);
        Ok(())
    }
    #[test]
    fn key_filter_cannot_edit_action_name_or_assign_a_reserved_key() {
        KEYS.set(defaults());
        let mut q = format!("{CHOOSE}Browse workspace");
        assert!(handle_picker(&mut q, "k", gpui::Modifiers::default()));
        assert!(menu(&q).unwrap().is_empty());
        assert!(handle_picker(&mut q, "j", gpui::Modifiers::default()));
        assert!(matches!(
            menu(&q).unwrap().as_slice(),
            [(_, Action::Shortcut(Command::Assign(_, Some(_))))]
        ));
        assert!(handle_picker(
            &mut q,
            "backspace",
            gpui::Modifiers::default()
        ));
        assert_eq!(q, format!("{CHOOSE}Browse workspace"));
        assert!(handle_picker(
            &mut q,
            "backspace",
            gpui::Modifiers::default()
        ));
        assert_eq!(q, MENU);
        assert!(handle_picker(
            &mut q,
            "backspace",
            gpui::Modifiers::default()
        ));
        assert_eq!(q, MENU);
    }

    #[test]
    fn tab_filters_to_control_only_without_holding_modifiers() {
        KEYS.set(defaults());
        let mut q = format!("{CHOOSE}Next issue");
        let plain = gpui::Modifiers::default();
        assert!(handle_picker(&mut q, "tab", plain));
        assert!(
            menu(&q)
                .unwrap()
                .iter()
                .all(|(label, _)| !label.contains("Shift"))
        );
        assert!(handle_picker(&mut q, "k", plain));
        assert!(menu(&q).unwrap().is_empty());
        assert!(handle_picker(&mut q, "j", plain));
        assert!(menu(&q).unwrap()[0].0.ends_with("Ctrl+J"));
        assert!(handle_picker(&mut q, "tab", plain));
        assert!(handle_picker(&mut q, "f7", plain));
        assert!(menu(&q).unwrap()[0].0.ends_with("Ctrl+Shift+F7"));
    }

    #[test]
    fn capture_respects_modifiers_and_saved_legacy_letters() -> Result<()> {
        use gpui::Modifiers;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("keys.json");
        fs::write(&path, r#"{"Browse workspace":"j"}"#)?;
        let keys = load(&path);
        assert_eq!(keys["Browse workspace"], "j");
        KEYS.set(keys.clone());
        let mut q = format!("{CHOOSE}Next issue");
        for (key, mods, expected) in [
            ("j", Modifiers::control(), Some("ctrl+j")),
            ("j", Modifiers::control_shift(), None),
            ("f7", Modifiers::control_shift(), Some("ctrl+shift+f7")),
            ("f7", Modifiers::control(), Some("ctrl+f7")),
            ("f11", Modifiers::control(), None),
            ("f4", Modifiers::control(), None),
            ("s", Modifiers::control_shift(), None),
            ("v", Modifiers::control(), None),
        ] {
            assert!(handle_picker(&mut q, key, mods));
            let options = menu(&q).unwrap();
            let actual = match options.as_slice() {
                [] => None,
                [(_, Action::Shortcut(Command::Assign(_, Some(i))))] => {
                    Some(CHORDS[*i].stored.as_str())
                }
                _ => panic!("Unexpected choices for {q}"),
            };
            assert_eq!(actual, expected);
        }
        let assignments: Bindings = ACTIONS
            .iter()
            .zip(CHORDS.iter())
            .map(|((name, _), c)| (name.to_string(), c.stored.clone()))
            .collect();
        assert_eq!(assignments.len(), ACTIONS.len());
        save(&path, &assignments)?;
        assert_eq!(load(&path), assignments);
        KEYS.set(defaults());
        Ok(())
    }

    #[test]
    fn copied_properties_leave_identity_and_files_intact() {
        let source = pack::Item {
            behavior: pack::Behavior {
                flags: 123,
                ..Default::default()
            },
            auto_compress: true,
            ..Default::default()
        };
        let mut target = pack::Item {
            model: "destination.ydd".into(),
            index: 8,
            textures: vec!["keep.ytd".into()],
            ..Default::default()
        };
        Properties::read(&source).apply(&mut target);
        assert_eq!(target.behavior.flags, 123);
        assert!(target.auto_compress);
        assert_eq!(target.index, 8);
        assert_eq!(target.model, "destination.ydd");
        assert_eq!(target.textures, ["keep.ytd"]);
    }
}
