mod rename;
use super::*;
use anyhow::{Context as _, ensure};
use rfd::FileDialog;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};
pub(crate) struct SizeDraft {
    embedded: bool,
    encoding: pack::Encoding,
    values: [String; 2],
    axis: usize,
    replace: bool,
}

mod clipping_scan;
pub(crate) use clipping_scan::refine_phases;
mod auto_clipping;
mod encoding_batch;
#[cfg(all(test, windows))]
mod headless_defaults;
pub(crate) mod motion_slots;
mod numeric;
mod ped_defaults;

pub(super) fn scroll_page(handle: &ScrollHandle, key: &str, cx: &mut Context<Studio>) {
    let h = handle.bounds().size.height * 0.8;
    let mut pos = handle.offset();
    pos.y = match key {
        "pageup" => pos.y + h,
        "pagedown" => pos.y - h,
        "home" => px(0.),
        "end" => -handle.max_offset().height,
        _ => return,
    };
    handle.set_offset(pos);
    cx.notify();
}

// A virtual list only paints visible rows, so F7 needs a way to expose later actions.
fn list_pager(label: &str, list: &UniformListScrollHandle, cx: &Context<Studio>) -> Div {
    let scroll = &list.0.borrow().base_handle;
    let y = scroll.offset().y;
    let page = |title: &'static str, key: &'static str, enabled| {
        let handle = scroll.clone();
        ui::styled_button_enabled(title, title, ui::BtnStyle::Secondary, enabled)
            .accessible_name(format!("{title} {label}"))
            .when(enabled, |d| d.on_click(cx.listener(move |_, _, _, cx| scroll_page(&handle, key, cx))))
    };
    row()
        .child(page("Previous", "pageup", y < px(0.)))
        .child(page("Next", "pagedown", scroll.bounds().size.height == px(0.) || y > -scroll.max_offset().height))
}

fn selected_name(name: &str) -> ui::TextInput {
    let mut input = ui::TextInput::new(name);
    input.anchor = Some(0);
    input
}

pub(super) enum InlineValue<'a> {
    Name(&'a mut ui::TextInput),
    Short(&'a mut String),
}

pub(super) struct InlineEdit<'a> {
    pub value: InlineValue<'a>,
    pub limit: usize,
    pub allowed: fn(char) -> bool,
    pub submit: Option<Tool>,
}

impl State {
    // Keyboard entry, paste and assistive replacement share one set of constraints.
    pub(super) fn inline_edit(&mut self) -> Option<InlineEdit<'_>> {
        use InlineValue::*;
        let name_char = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
        let text_char = |c: char| !c.is_control();
        let (value, limit, allowed, submit): (InlineValue, usize, fn(char) -> bool, Option<Tool>) =
            if let Some(value) = &mut self.rename {
                (Name(value), 80, text_char, None)
            } else if let Some(value) = &mut self.mask_name {
                (Short(value), 96, |c| c.is_ascii_graphic(), Some(Tool::MaskName))
            } else if let Some((target, value)) = &mut self.collection_draft {
                (Short(value), 48, |c| c.is_ascii_alphanumeric() || "-_".contains(c), Some(Tool::CollectionName(*target)))
            } else if let Some(value) = &mut self.embedded_draft {
                (Short(value), 255, name_char, Some(Tool::RenameEmbedded))
            } else if let Some(value) = &mut self.order_draft {
                (Short(value), 10, |c| c.is_ascii_digit(), Some(Tool::LoadOrder))
            } else if let Some((_, _, fields, focus)) = &mut self.equip_edit {
                (Short(&mut fields[*focus]), 128, name_char, Some(Tool::ApplyEquip))
            } else if let Some(value) = &mut self.cycle_name {
                (Short(value), 96, |c| c.is_ascii_graphic(), Some(Tool::CustomCycle))
            } else if let Some(value) = &mut self.tag {
                (Name(value), usize::MAX, text_char, Some(Tool::SubmitTag))
            } else {
                return None;
            };
        Some(InlineEdit { value, limit, allowed, submit })
    }
}

fn inline_field(element: Div, label: &str, value: &str, cx: &Context<Studio>) -> Div {
    element
        .accessible_name(label.to_owned())
        .accessible_value(value.to_owned())
        .accessible_focused(true)
        .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
            let Some(edit) = s.tools.inline_edit() else { return };
            let text = text.trim_end_matches(['\r', '\n']);
            if text.len() <= edit.limit && text.chars().all(edit.allowed) {
                match edit.value {
                    InlineValue::Name(input) => input.set_text(text),
                    InlineValue::Short(input) => text.clone_into(input),
                }
            } else {
                s.message = "Can't enter that value. Check the length and characters.".into();
            }
            cx.notify();
        }))
}

fn name_field(input: &ui::TextInput, cx: &Context<Studio>) -> Div {
    row()
        .flex_1()
        .min_w_0()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(ui::BG_INPUT))
        .border_1()
        .border_color(rgb(ui::FOCUS_RING))
        .child(input.render("Type a name", true, cx, |s| s.tools.rename.as_mut().or(s.tools.tag.as_mut())))
}

fn name_prompt(input: &ui::TextInput, label: &str, cx: &Context<Studio>, expose: bool) -> Div {
    let field = name_field(input, cx).when(expose, |field| inline_field(field, label, &input.text, cx));
    col()
        .gap_1()
        .child(note(label.to_owned()).truncate())
        .child(row().child(field).child(note("Enter to apply").text_xs()))
}

fn encoding_controls(
    marked: bool,
    embedded: bool,
    open: Option<bool>,
    state: &State,
    value: pack::Encoding,
    cx: &Context<Studio>,
    btn: &mut impl FnMut(&'static str, Tool) -> Stateful<Div>,
) -> Div {
    use pack::Compression::*;
    let title = match (embedded, open == Some(embedded)) {
        (true, false) => "YDD format & custom size",
        (true, true) => "Hide embedded encoding",
        (false, false) => "YTD format & custom size",
        (false, true) => "Hide variation encoding",
    };
    let mut panel = col().child(btn(title, Tool::EncodingPanel(embedded)));
    let format = match value.compression {
        None => "Default",
        Some(AutoAlpha) => "Auto DXT",
        Some(Dxt1) => "DXT1",
        Some(Dxt3) => "DXT3",
        Some(Dxt5) => "DXT5",
        Some(Bc4) => "BC4 (R)",
        Some(Bc5) => "BC5 (RG)",
        Some(Rgba) => "RGBA",
    };
    let levels = value
        .mip_levels
        .map_or_else(|| "Auto".to_owned(), |n| n.to_string());
    if value != pack::Encoding::default() || open == Some(embedded) {
        panel = panel.child(note(format!("{format} · Mip levels {levels}")));
        if let Some([w, h]) = value.dimensions {
            panel = panel.child(note(format!("{w} × {h} px · Overrides size limits")));
        }
    }
    if open != Some(embedded) {
        return panel;
    }
    if let Some(edit) = state
        .size_draft
        .as_ref()
        .filter(|draft| draft.embedded == embedded)
    {
        let field = |axis: usize, label: &str| {
            let field = numeric::Field::Size(axis);
            let initial = edit.values[axis]
                .parse::<u32>()
                .unwrap_or(1024)
                .clamp(1, 4096);
            let value = state
                .pending(field)
                .map_or_else(|| edit.values[axis].clone(), |n| n.to_string());
            numeric::bind(
                field,
                initial as f32,
                div()
                    .accessible_name(if axis == 0 { "Width in pixels" } else { "Height in pixels" })
                    .accessible_value(value.clone())
                    .accessible_focused(axis == edit.axis)
                    .on_accessible_value(cx.listener(move |s, text: &SharedString, _, cx| {
                        if let Some(draft) = &mut s.tools.size_draft {
                            if text.len() <= 4 && text.bytes().all(|c| c.is_ascii_digit()) {
                                draft.axis = axis;
                                draft.replace = false;
                                text.as_str().clone_into(&mut draft.values[axis]);
                            } else {
                                s.message = "Enter up to four digits for the size in pixels.".into();
                            }
                            cx.notify();
                        }
                    }))
                    .p_2()
                    .rounded_md()
                    .bg(rgb(if axis == edit.axis { ACTIVE } else { 0x393939 }))
                    .child(format!("{label} {value}")),
                cx,
            )
        };
        return panel
            .child(row().gap_1().child(field(0, "W")).child(field(1, "H")))
            .child(note("1–4096 px · Drag or type · Shift for 1 px"))
            .child(
                row()
                    .child(btn("Switch", Tool::SizeKey('t')))
                    .child(btn("Apply size", Tool::SizeKey('e')))
                    .child(btn("Cancel size", Tool::SizeKey('x'))),
            );
    }
    panel = panel.child(
        row()
            .child(btn("Exact size", Tool::ExactSize(embedded, value)))
            .when(value.dimensions.is_some(), |r| {
                r.child(btn(
                    "Auto size",
                    Tool::Encode(
                        embedded,
                        pack::Encoding {
                            dimensions: None,
                            ..value
                        },
                    ),
                ))
            }),
    );
    let compression = |mode| {
        Tool::Encode(
            embedded,
            pack::Encoding {
                compression: mode,
                ..value
            },
        )
    };
    let mips = |count| {
        Tool::Encode(
            embedded,
            pack::Encoding {
                mip_levels: count,
                ..value
            },
        )
    };
    panel
        .child(
            row()
                .children(
                    [("DXT1", Some(Dxt1)), ("DXT5", Some(Dxt5)), ("Auto DXT", Some(AutoAlpha)), ("Default", None)]
                        .into_iter()
                        .map(|(label, mode)| {
                            btn(label, compression(mode)).accessible_name(format!(
                                "Compression, {label}{}",
                                if value.compression == mode { ", selected" } else { "" }
                            ))
                        }),
                ),
        )
        .child(
            row()
                .when(value.mip_levels != Some(1), |r| {
                    r.child(btn(
                        "− mip",
                        mips(Some(value.mip_levels.unwrap_or(16).saturating_sub(1))),
                    ))
                })
                .when(value.mip_levels != Some(15), |r| {
                    r.child(btn(
                        "+ mip",
                        mips(Some(value.mip_levels.unwrap_or(0).saturating_add(1))),
                    ))
                })
                .child(btn("Auto mips", mips(None))),
        )
        .when(value != pack::Encoding::default(), |d| {
            d.when(marked, |d| {
                d.child(if embedded {
                    btn("Copy to marked · same name", Tool::CopyEmbedded)
                } else {
                    btn("Copy to marked · same slot", Tool::CopyVariation)
                })
            })
            .when(!embedded, |d| {
                d.child(btn(
                    if marked {
                        "All YTDs · marked"
                    } else {
                        "All YTDs · this garment"
                    },
                    Tool::CopyAllVariations,
                ))
            })
            .child(btn(
                "Reset encoding",
                Tool::Encode(embedded, Default::default()),
            ))
        })
}

#[derive(Clone, Copy)]
pub enum LayerAction {
    Radius(i32),
    Rename,
    Next,
    Prev,
    Up,
    Down,
    Remove,
    Toggle,
    Opacity(i16),
    Redo,
    Reload,
    Discard,
}
#[derive(Clone, Copy, PartialEq)]
pub enum CollectionTarget {
    Shared,
    Female,
    Current,
    Marked,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum MotionSpeed {
    Quarter,
    Half,
    #[default]
    Normal,
    Double,
}

impl MotionSpeed {
    pub fn factor(self) -> f32 {
        match self {
            Self::Quarter => 0.25,
            Self::Half => 0.5,
            Self::Normal => 1.,
            Self::Double => 2.,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Quarter => "Speed 0.25×",
            Self::Half => "Speed 0.5×",
            Self::Normal => "Speed 1×",
            Self::Double => "Speed 2×",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Normal => Self::Half,
            Self::Half => Self::Quarter,
            Self::Quarter => Self::Double,
            Self::Double => Self::Normal,
        }
    }

    fn phase(self, start: f32, seconds: f32, duration: f32) -> f32 {
        (start + seconds * self.factor() / duration.max(0.001)).fract()
    }
}

fn sort_sequence(files: &mut [PathBuf]) {
    // Compare trailing frame numbers by significant length, then digits.
    // This also works for zero-padded frame names beyond integer range.
    files.sort_by_cached_key(|path| {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let prefix = stem.trim_end_matches(|c: char| c.is_ascii_digit());
        let number = stem[prefix.len()..].trim_start_matches('0');
        (
            prefix.to_ascii_lowercase(),
            number.len(),
            number.to_owned(),
            path.file_name().unwrap_or_default().to_owned(),
        )
    });
}

#[cfg(test)]
mod motion_tests {
    use super::MotionSpeed;
    #[test]
    #[ignore = "requires local Legacy ambient YED, freemode head and facial clips"]
    fn native_face_session() -> anyhow::Result<()> {
        use crate::preview::{
            Preview,
            animation::{AnimationLibrary, FacialRetarget},
        };
        let dir = std::path::PathBuf::from(std::env::var("VCLOTH_FACE_FIXTURES")?);
        let mut view = Preview::load(&dir.join("base-head.ydd"), None)?;
        let library = AnimationLibrary::open(&dir.join("base-face.ycd"))?;
        let clips = library.clips();
        let mut session = super::FaceSession {
            source: Some(FacialRetarget::open(&dir.join("ambient.yed"))?),
            ..Default::default()
        };
        session.apply(0, &clips[0], &mut view)?;
        for (i, clip) in clips
            .iter()
            .enumerate()
            .chain(clips.iter().enumerate().rev())
        {
            session.switch(i, Some(clip), &mut view);
            assert!(!session.choices.is_empty());
            let applied = view.animation.as_ref().unwrap();
            assert_eq!(applied.name(), clip.name());
            assert!(view.animation_matches(applied) > 0);
        }
        let mut incompatible = Preview::default();
        session.switch(0, Some(&clips[0]), &mut incompatible);
        assert!(session.choices.is_empty() && session.source.is_some());
        assert_eq!(incompatible.animation.unwrap().name(), clips[0].name());
        session.switch(0, Some(&clips[0]), &mut view);
        assert!(!session.choices.is_empty());
        eprintln!(
            "{} clips in both directions and recovery after incompatible rig passed",
            clips.len()
        );
        Ok(())
    }
    #[test]
    fn sequence_order_handles_padding_and_numeric_suffixes() {
        let mut files = [
            "frame_10.obj",
            "frame_2.obj",
            "frame_001.obj",
            "frame_coat_12.OBJ",
            "frame_coat_3.obj",
            "frame_0.obj",
        ]
        .map(std::path::PathBuf::from);
        super::sort_sequence(&mut files);
        assert_eq!(
            files,
            [
                "frame_0.obj",
                "frame_001.obj",
                "frame_2.obj",
                "frame_10.obj",
                "frame_coat_3.obj",
                "frame_coat_12.OBJ"
            ]
            .map(std::path::PathBuf::from)
        );
    }
    #[test]
    fn motion_speed_preserves_phase_and_wraps() {
        let mut speed = MotionSpeed::default();
        for expected in [0.125, 0.0625, 0.5, 0.25] {
            speed = speed.next();
            assert_eq!(speed.phase(0.75, 0., 4.), 0.75);
            assert_eq!(speed.phase(0.75, 1., 4.), (0.75 + expected as f32).fract());
        }
        assert!(speed == MotionSpeed::Normal);
    }
}

#[derive(Clone, Copy)]
pub enum Tool {
    ViewStats,
    FitSelection,
    CharacterMode(u8),

    TogglePedSlot(&'static str),
    CyclePedSlot(&'static str, i32),
    ResetPedSlots,
    Layer(LayerAction),
    Merge,
    Deduplicate,
    CleanAll,
    AdvancedDuplicates(crate::advanced_duplicates::Kind),
    DuplicateGroups,
    StepDuplicate(bool),
    CleanGroup,
    PresetLoad,
    PresetSave,
    Template,
    Entry(i32),
    Lod,
    PickLod(Option<usize>),
    Verify,
    Archive(bool),
    BuildMarked,
    BuildDesign(usize),
    BuildMakeup(usize),
    BuildCollections,
    MarkedZip,
    ExportZip,
    Catalog(bool),
    RootMotion,
    LightNext,
    Light(preview::lighting::LightingPreset),
    LightHour(i8),
    SkinLight(preview::lighting::SkinHighlights),
    MeshPick,
    MeshStep(i32),
    MeshVisibility(preview::Visibility),
    LightHdr,
    GameCapture,
    LightClear,
    UvMaterialStep,
    UvTargetStep,
    DetachAlt,
    FirstPersonAlt(Option<u8>),
    SurfaceMaps,
    SharedMaps(bool),
    AttachShared(bool),
    HighlightMissing,
    ProfileNext,
    ProfileCopy,
    ProjectSection(u8),
    OutfitSection(u8),
    LayerPage(usize),
    SelectLayer(usize),
    UnmarkLayer(usize),
    Managed(bool),
    RedoExport,
    Fit(i16),
    CopyFit,
    HideHair,
    TryHair,
    BehaviorPanel(bool),
    MarkedBehavior(Option<bool>),
    MarkAudioPreset,
    Sound(&'static str),
    SecondarySound(&'static str),
    SoundChannel(bool),
    ReviewOptions,
    MarkMatchingOptions,
    ReviewMarkedOptions(bool),
    DrawableFlag(u32),
    UsualFlags,
    PropRender(u32),
    ResetBehavior,
    Embedded(bool),
    ReplaceEmbedded(bool),
    RenameEmbedded,
    EmbeddedEntry(i32),
    ToggleSquareSnap,
    ListTextures(bool),
    StartEmbedded,
    Batch,
    BatchModels,
    BatchResources,
    OptimisePack,
    OptimizeOne(usize),
    ResizeIssue(usize),
    MarkOversized(bool),
    MarkMapLimits,
    TextureLimit(u32),
    ShowMapLimits,
    ApplyMapLimits(bool),
    MapLimit(usize, Option<u32>),
    ToggleYtdAdvice,
    ToggleEmbeddedAdvice,
    BuildYtdLimit(bool),
    BuildYddLimit(bool),
    BuildEmbeddedLimit(bool),
    EncodingPanel(bool),
    ExactSize(bool, pack::Encoding),
    SizeKey(char),
    CopyVariation,
    RepairOverrides,
    CopyEmbedded,
    CopyAllVariations,
    AutoCompress(bool),
    Encode(bool, pack::Encoding),
    EditName,
    EditTextureName,
    RenameMarked,
    ReviewName(catalog::series::Review),
    NameField(bool),
    ApplyName(bool),
    CancelName,
    Categories,
    MarkedCategories,
    Slot(&'static str),
    Page(u8),
    Mark,
    Clear,
    Tag,
    SubmitTag,
    RemoveTag,
    TagCatalog,
    ToggleRemoveFromBuild(usize),
    ToggleKeepEmptySlot(usize),
    SelectMetadataTag(usize),
    ToggleMetadataRule(usize, crate::project::MetadataRule),
    GroupCatalog,
    CreateName(bool),
    RenameCurrentGroup,
    ClearCurrentGroup,
    FindTag(usize),
    UseName(usize),
    ForgetName(usize),
    RenameTag(usize),
    SetGroup,
    SetGroupOne(usize),
    MarkMatches,
    MarkBlocking,
    MarkOverflow,
    MatchingModels,
    LayerMarked,
    ResourceReport,
    Group,
    Bulk,
    SplitTextures,
    SplitAll,
    OnlyActive,
    Wire,
    RenderMode(preview::RenderMode),
    Skeleton,
    Pose,
    FittingPose(preview::animation::FittingPose),
    SaveMotionPreset,
    OpenMotionPreset,
    BrowseMotionPresets,
    RecallMotionPreset(usize),
    SaveMotion(preview::animation::FittingPose),
    ResetMotion(preview::animation::FittingPose),
    Playback,
    PlaybackSpeed(MotionSpeed),
    FaceTemplate,
    FaceLoad,
    FaceClear,
    FaceStep(i8),
    Clips,
    BrowseClips,
    LoadRun,
    LoadMotion(&'static str),
    ToggleTransitions,
    ClipStep(i32),
    ClipSeek(f32),
    ClipClear,
    Pin,
    PinScene,
    PinTexture,
    CompareTextures,
    CloseComparison,
    Difference,
    ShowPinned,
    SideBySide,
    Wipe,
    GroundShadow,
    ClearPin,
    Heel,
    Hair,
    Tint,
    Alt,
    Base,
    BodyFolder,
    SaveBodyDefault(usize),
    ClearSlotDefault(usize),
    SaveVisibleDefaults,
    ClearBodyDefaults,
    RestoreBodyDefaults,
    BodyTextures(usize),
    CycleSkin(usize, i8),
    ClearSkin(usize),
    BetweenGarments,
    DetectClipping,
    ScanClipping(bool),
    RefineClipping,
    FullTimeline,
    ClippingSample(usize),
    ClippingLayer(i32),
    ClippingPairs,
    ClippingStep(i32),
    FrameCrossings,
    ClearScan,
    ReduceClipping,
    ToggleBody(usize),
    BodyList,
    CycleBody(usize, i8),
    LayerTexture(usize, i8),
    ToggleLayer(usize),
    RestoreLayers,
    RemoveBody(usize),
    Frames,
    Step(i32),
    Obj,
    Thumbs,
    VariationThumbs,
    ThumbnailAlternates,
    SourceOriginals(texture_export::Format),
    Check,
    CheckDisk,
    CancelCheck,
    CheckPage(usize),
    SortIssues(IssueColumn),
    ToggleIssueFilterMenu,
    ToggleIssueFilter(Option<&'static str>),
    KeepPreview,
    Unpin(usize),
    ClearPins,
    ToggleTextureAdvice,
    ShowFinding(usize),
    ReviewIssue(usize),
    EditIssue(usize, ItemSection),
    IssueRules(usize),
    IssueBehaviour(usize),
    DuplicateFor(usize, usize),
    SplitOne(usize),
    RepairOne(usize),
    StepIssue(bool),
    Report,
    Server,
    Edition,
    Inspect,
    Oiv,
    Dual,
    ChooseEnhanced,
    Port,
    PortGrzy,
    MigrateIds(crate::port_view::MigrationMode),
    MigrationBackup(bool),
    ExtraCheck,
    ExtraBuild,
    Makeup,
    MakeupTry(bool),
    MakeupExport(bool),
    MakeupStack(bool),
    MakeupEdit(usize, extras::LayerEdit),
    MakeupFolder(bool),
    MakeupPngs,
    AttachMakeup,
    AssignMakeup,
    ReplaceMakeup(usize),
    RemoveMakeup(usize),
    MakeupIndex(usize),
    AltV,
    Dlc(dlc::Target),
    Conditional(bool),
    PreviewRules,
    Timecycle(Option<&'static str>, i8),
    CollectionName(CollectionTarget),
    LoadOrder,
    CustomCycle,
    CopyLens(bool),
    MaskName,
    EquipBlink,
    EditEquip(bool),
    ApplyEquip,
    ClearEquip,
    MaskList,
    BatchMask(pack::MaskEdit),
    MaskPreset(&'static str),
    MaskImport,
    MaskClear,
    MaskOffset(usize, f32),
    TattooShop,
    TattooConfigsOnly,
    TattooFacing,
    TattooMatch(bool),
    TattooGroup,
    TattooGroupApply,
    TattooGroupReset,
    TattooGroupCancel,
    TattooOutput(tattoo::Output),
    DesignOutput(Option<tattoo::Output>),
    TattooTint,
    TattooBadge,
    TattooCost(i32),
    TattooAdd,
    TattooFolder,
    TattooClear,
    TattooBody,
    TattooMesh,
    TattooArt,
    TattooGrid,
    TattooFlat,
    TattooReset,
    TattooDetails(usize),
    TattooPick(usize),
    TattooRemove(usize),
    TattooUpdate(usize),
    TattooExport,
    TattooPanel,
    TattooTemplate,
    TattooAuto,
    TattooNext,
    TattooZone,
    TattooGender,
    TattooAdjust(usize, f32),
    TattooBuild,
    Publish,
    CheckoutRevision,
    Pull,
    Files,
    Start,
    ShaderStep(isize),
    Shine(f32),
    Falloff(f32),
    WriteMaterial,
    Paint,
    Color,
    PickColor,
    BrushPreset(usize),
    RestoreBrush,
    UndoPaint,
    Optimize,
    Compare,
    Png,
    SaveStack,
    LoadStack,
    LinkPng,
    OpenLinked,
    WatchLinks,
    Dds(Option<bool>),
    Replace,
    Apply,
    Cancel,
}
pub struct TextureComparison {
    pub images: [(String, Arc<RenderImage>); 2],
    pub difference: Option<(usize, Arc<RenderImage>)>,
    pub show_difference: bool,
}

impl TextureComparison {
    fn load(left: &(String, usize), right: &(String, usize)) -> Result<Self> {
        fn display(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
            if pixels.width().max(pixels.height()) > 1024 {
                pixels = image::DynamicImage::ImageRgba8(pixels)
                    .thumbnail(1024, 1024)
                    .into_rgba8();
            }
            for p in pixels.pixels_mut() {
                p.0.swap(0, 2);
            }
            Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
        }
        let a = texture::comparison_image(Path::new(&left.0), left.1)?;
        let b = texture::comparison_image(Path::new(&right.0), right.1)?;
        let difference = texture::difference(&a, &b).map(|(count, map)| (count, display(map)));
        let tile = |source: &(String, usize), pixels: image::RgbaImage| {
            let title = format!(
                "{}×{} · #{} · {}",
                pixels.width(),
                pixels.height(),
                source.1 + 1,
                filename(&source.0)
            );
            (title, display(pixels))
        };
        Ok(Self {
            images: [tile(left, a), tile(right, b)],
            difference,
            show_difference: false,
        })
    }
}

#[derive(Clone, Default)]
struct FaceSession {
    source: Option<preview::animation::FacialRetarget>,
    choices: Vec<preview::animation::FacialRetarget>,
    index: usize,
    selected: std::collections::BTreeMap<usize, usize>,
}

impl FaceSession {
    fn apply(
        &mut self,
        id: usize,
        clip: &preview::animation::AnimationClip,
        view: &mut preview::Preview,
    ) -> Result<()> {
        let source = self.source.as_ref().context("Load a face map first")?;
        let choices = source.clone().choices(clip, view)?;
        let index = self
            .selected
            .get(&id)
            .copied()
            .filter(|&i| i < choices.len())
            .unwrap_or(0);
        let mapped = view.retarget_facial_clip(clip, &choices[index])?;
        view.animation = Some(mapped);
        self.choices = choices;
        self.index = index;
        Ok(())
    }

    fn switch(
        &mut self,
        id: usize,
        clip: Option<&preview::animation::AnimationClip>,
        view: &mut preview::Preview,
    ) {
        self.choices.clear();
        self.index = 0;
        view.animation = clip.cloned();
        if let Some(clip) = clip.filter(|c| c.has_facial_tracks())
            && self.source.is_some()
        {
            // Incompatible clips keep their direct tags without discarding the library's map.
            let _ = self.apply(id, clip, view);
        }
    }
}

fn artwork_action(p: &Project, f: &audit::Finding) -> Option<Tool> {
    if !f.project_level {
        return None;
    }
    let makeup = p.makeup.keys().position(|name| name == &f.asset);
    let mut tattoos = p
        .tattoos
        .iter()
        .enumerate()
        .filter(|(_, d)| d.spec.name.trim().eq_ignore_ascii_case(&f.asset));
    match (makeup, tattoos.next(), tattoos.next()) {
        (Some(i), None, None) => Some(Tool::ReplaceMakeup(i)),
        (None, Some((i, _)), None) => Some(Tool::TattooDetails(i)),
        _ => None,
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn artwork_actions_require_one_unambiguous_project_target() {
    let design = |name: &str| crate::tattoo::Design {
        png: String::new(),
        template: String::new(),
        entry: 0,
        spec: crate::tattoo::TattooSpec {
            name: name.into(),
            ..Default::default()
        },
    };
    let mut p = Project::default();
    let mut issue = audit::Finding {
        project_level: true,
        alternate: None,
        item: 0,
        variation: None,
        asset: "rose".into(),
        fatal: true,
        detail: "Invalid artwork".into(),
    };
    p.tattoos.push(design("other"));
    assert!(artwork_action(&p, &issue).is_none());
    p.tattoos.push(design(" Rose "));
    assert!(matches!(
        artwork_action(&p, &issue),
        Some(Tool::TattooDetails(1))
    ));
    issue.project_level = false;
    assert!(artwork_action(&p, &issue).is_none());
    issue.project_level = true;
    p.tattoos.push(design("ROSE"));
    assert!(artwork_action(&p, &issue).is_none());
    p.tattoos.pop();
    p.makeup.insert("blue".into(), "blue.ytd".into());
    p.makeup.insert("rose".into(), "rose.ytd".into());
    assert!(artwork_action(&p, &issue).is_none());
    p.tattoos.pop();
    assert!(matches!(
        artwork_action(&p, &issue),
        Some(Tool::ReplaceMakeup(1))
    ));
    issue.project_level = false;
    assert!(artwork_action(&p, &issue).is_none());
}

fn issue_filter_label(cause: &str) -> &str {
    match cause {
        "Duplicate models" => "Duplicate",
        "Texture size and mipmaps" => "Size / mipmaps",
        other => other,
    }
}

fn duplicate_finding(detail: &str) -> bool {
    detail.starts_with("Identical model") || detail.starts_with("Same model as")
}

fn current_duplicate_group(items: &[pack::Item], group: &[usize]) -> bool {
    let Some(first) = group.first().and_then(|&i| items.get(i)) else {
        return false;
    };
    group
        .iter()
        .all(|&i| items.get(i).is_some_and(|row| row.gender == first.gender))
}

pub(super) fn issue_fix(
    p: &Project,
    id: usize,
    finding: Option<&audit::Finding>,
) -> (&'static str, Action) {
    if !p.addon && finding.is_some_and(|f| f.detail.ends_with("require add-on mode.")) {
        return ("Mode", Action::OpenBuildWizard);
    }
    let (label, tool) = issue_tool(p, id, finding);
    (label, Action::Tool(tool))
}

fn issue_tool(p: &Project, id: usize, finding: Option<&audit::Finding>) -> (&'static str, Tool) {
    use Tool::*;
    let review = ("Review", ReviewIssue(id));
    let Some(f) = finding else { return review };
    if let Some(action) = artwork_action(p, f) {
        return (
            if matches!(action, ReplaceMakeup(_)) {
                "YTD"
            } else {
                "Info"
            },
            action,
        );
    }
    if !f.linked_to(&p.items) {
        return review;
    }
    let d = f.detail.as_str();
    if duplicate_finding(d) {
        match f
            .duplicate_peer()
            .filter(|&row| row < f.item && current_duplicate_group(&p.items, &[row, f.item]))
        {
            Some(row) => ("Compare", DuplicateFor(f.item, row)),
            None => review,
        }
    } else if d.starts_with("Open tab conflict") {
        ("IDs", EditIssue(id, ItemSection::Identifiers))
    } else if d.starts_with("Replacement conflicts") {
        ("Slot", EditIssue(id, ItemSection::Identifiers))
    } else if p.addon && d.contains("splits textures") {
        ("Split", SplitOne(f.item))
    } else if d.contains("Repair texture overrides") {
        ("Repair", RepairOne(f.item))
    } else if d.starts_with("First-person") || d.starts_with("Alternate ") {
        ("Rules", IssueRules(id))
    } else if d.contains("Behaviour") || d.contains("Durty") {
        ("Edit", IssueBehaviour(id))
    } else if d.contains(" over ") && d.contains("px") && !f.fatal {
        ("Resize", ResizeIssue(f.item))
    } else if f.variation.is_some()
        || d.starts_with("No textures")
        || d.starts_with("Detach textures")
    {
        ("Textures", EditIssue(id, ItemSection::Texture))
    } else {
        ("Files", EditIssue(id, ItemSection::Files))
    }
}

fn issue_label(detail: &str) -> &str {
    // Asset diagnostics include a full path for the tooltip and JSON report.
    if detail.ends_with("Replace or reimport this file.") {
        return "File error";
    }
    if detail.contains("Legacy preview could not decode") {
        return "Decode error";
    }
    if detail.starts_with("Alternate ") {
        return "Alt. rule";
    }
    if detail.starts_with("First-person mask") {
        return "Mask";
    }
    if detail.starts_with("First-person timecycle") {
        return "Timecycle";
    }
    if detail.starts_with("Same model as") {
        return "Shared model";
    }
    match finding_cause(detail) {
        "Other checks" => detail,
        other => issue_filter_label(other),
    }
}

fn finding_cause(detail: &str) -> &'static str {
    if detail.starts_with("Open tab conflict") {
        "Tab conflicts"
    } else if detail.contains("mipmap") || detail.contains("px") {
        "Texture size and mipmaps"
    } else if detail.contains("Replacement conflicts") {
        "Slot conflicts"
    } else if duplicate_finding(detail) {
        "Duplicate models"
    } else if detail.contains("splits textures") {
        "Colour overflow"
    } else {
        "Other checks"
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IssueColumn {
    Severity,
    Asset,
    Cause,
}

#[derive(Clone)]
struct CheckResults {
    known_assets: Option<audit::KnownAssets>,
    elapsed: std::time::Duration,
    findings: Vec<audit::Finding>,
    totals: audit::SourceTotals,
    expansion: pack::ExpansionSummary,
}

pub(super) struct BuildSummary {
    totals: audit::SourceTotals,
    warnings: usize,
}

// Limit extra resident snapshots per tab. A typical 1,500-row library with
// 28 variations fits, but a very large manifest is released after the check.
fn retain_check_items(items: &[pack::Item]) -> bool {
    items.len() <= 2048
        && items.iter().map(|i| i.textures.len() + i.alternates.len()).sum::<usize>() <= 65_536
}

fn check_settings(project: &mut Project) -> Project {
    let items = std::mem::take(&mut project.items);
    let settings = project.clone();
    project.items = items;
    settings
}

// The caller verifies the job and revision on every return to the UI thread.
// Check the clock in small blocks so cheap rows don't each need a timer.
fn copy_check_slice(
    source: &[pack::Item],
    snapshot: &mut Vec<pack::Item>,
    mut next: usize,
    budget: std::time::Duration,
    unchanged: &mut bool,
) -> usize {
    *unchanged &= snapshot.len() == source.len();
    let started = std::time::Instant::now();
    while next < source.len() {
        let end = (next + 64).min(source.len());
        let cached_end = end.min(snapshot.len());
        for (cached, item) in snapshot[next..cached_end].iter_mut().zip(&source[next..cached_end]) {
            if cached != item {
                *unchanged = false;
                *cached = item.clone();
            }
        }
        snapshot.extend_from_slice(&source[cached_end..end]);
        next = end;
        if started.elapsed() >= budget {
            break;
        }
    }
    next
}

impl CheckResults {
    fn scan(
        p: &Project,
        watch: Option<&mut audit::Watched>,
        previous: Option<&audit::KnownAssets>,
    ) -> Result<Self> {
        let start = std::time::Instant::now();
        let (mut findings, totals, known_assets) = if let Some(previous) = previous {
            let (findings, totals, assets) = audit::scan_for_recovery(p, watch, previous)?;
            (findings, totals, Some(assets))
        } else {
            // Export validation may omit rows or use temporary reservations.
            let (findings, totals) = audit::check_project(p)?;
            (findings, totals, None)
        };
        {
            let _sort = crate::profile::span("ui.findings.sort");
            findings
                .sort_by_cached_key(|f| (!f.fatal, finding_cause(&f.detail), f.item, f.variation));
        }
        Ok(Self {
            known_assets,
            findings,
            totals,
            expansion: pack::estimate_expansion(p),
            elapsed: start.elapsed(),
        })
    }
}

// Duplicate review borrows the checkboxes without replacing the user's batch.
struct ReviewSelection {
    selected: BTreeSet<usize>,
    variations: BTreeMap<usize, usize>,
    hidden: BTreeSet<usize>,
    anchor: Option<usize>,
    bulk_only: bool,
    rules: bool,
    layout: wardrobe::Mode,
}

#[derive(Default)]
pub struct State {
    before_review: Option<ReviewSelection>,
    scan: Option<clipping_scan::Scan>,
    pub(super) auto_clipping: bool,
    pose_check: Option<auto_clipping::PoseCheck>,
    number_drag: Option<numeric::Drag>,
    pub(super) check_job: Option<Arc<progress::Cancellation>>,
    tab_inventory: Option<tab_conflicts::Inventory>,
    refresh_tabs: bool,
    check_items: Vec<pack::Item>,
    last_check: Option<(Vec<u8>, CheckResults)>,
    check_watch: audit::Watched,
    pub(super) known_assets: audit::KnownAssets,
    pub(super) library_layout: Option<super::LibraryCache<super::LibraryRow>>,
    pub(super) folded: BTreeSet<&'static str>,
    pub(super) view_panel: bool,
    pub(super) motion_panel: bool,
    issue_sort: Option<(IssueColumn, bool)>,
    issue_filter_open: bool,
    issue_filter: BTreeSet<&'static str>,
    pub(super) issue_indices: std::sync::OnceLock<Vec<usize>>,
    pub(super) library_health: std::sync::OnceLock<super::modals::LibraryHealth>,
    pub(super) issue_rows: Option<super::LibraryCache<usize>>,
    pub duplicate_details: Vec<crate::advanced_duplicates::Detail>,
    pub duplicate_groups: Vec<Vec<usize>>,
    pub duplicate_index: usize,
    pub makeup_layers: Vec<extras::MakeupLayer>,
    pub makeup_index: usize,
    pub(super) makeup_dirty: bool,
    makeup_target: Option<(String, String, usize)>,
    reference: Option<(String, usize)>,
    pub comparison: Option<TextureComparison>,
    show_map_limits: bool,
    encoding_panel: Option<bool>,
    pub(crate) size_draft: Option<SizeDraft>,
    pub tattoo_open: bool,
    pub(super) tattoo_group: Option<String>,
    pub(super) tattoo: tattoo::TattooSpec,
    pub(super) placement: placement::Placement,
    template: Option<(PathBuf, Vec<String>, usize)>,
    pub rename: Option<ui::TextInput>,
    pub page: u8,
    pub categories: bool,
    pub marked_categories: bool,
    behavior_panel: bool,
    secondary_channel: bool,
    marked_behavior: Option<bool>,
    pub label: Option<catalog::LabelDraft>,
    pub profiles: Vec<publish::Profile>,
    pub(super) output: Option<crate::modals::ExportOutput>,
    pub project_section: u8,
    pub outfit_section: u8,
    layer_page: usize,
    pub(super) profile: usize,
    pub selected: BTreeSet<usize>,
    pub(super) last_clicked_row: Option<usize>,
    pub marked_rows: Option<Arc<Vec<usize>>>,
    pub tag: Option<ui::TextInput>,
    pub(super) catalog: Option<Vec<(String, usize)>>,
    pub(super) group_catalog: bool,
    metadata_tag: Option<String>,
    creating_name: bool,
    rename_tag: Option<String>,
    tag_operation: bulk::Operation,
    group_target: Option<(usize, u64)>,
    preset_layers: bool,
    preview_pins: BTreeSet<usize>,
    pins_revision: Option<(u64, usize, bool)>,
    pub(super) failed_pins: BTreeSet<usize>,
    pub(super) first_failed_pin: usize,
    bulk_only: bool,
    pub collection_draft: Option<(CollectionTarget, String)>,
    pub order_draft: Option<String>,
    pub embedded_draft: Option<String>,
    pub cycle_name: Option<String>,
    pub equip_edit: Option<(usize, bool, [String; 4], usize)>,
    pub mask_name: Option<String>,
    pub mask_list: bool,
    pub export_ids: pack::impact::ExportIds,
    pub findings: Vec<audit::Finding>,
    pub check_page: usize,
    pub issue_cursor: Option<usize>,
    pub error_count: Option<usize>,
    pub stale_check: bool,
    source_totals: audit::SourceTotals,
    pub(super) check_time: std::time::Duration,
    expansion: pack::ExpansionSummary,
    pub warnings: Vec<String>,
    pub dual: bool,
    pub(crate) enhanced_source: Option<PathBuf>,
    pub inspector: bool,
    pub editor: Option<texture::TextureEditor>,
    pub link_watch: Option<Arc<()>>,
    pub bounds: Arc<Mutex<Bounds<Pixels>>>,
    history: Option<(PathBuf, u64)>,
    pub(crate) base: Vec<PathBuf>,
    pub(crate) hidden_bodies: BTreeSet<usize>,
    body_textures: BTreeMap<usize, Vec<PathBuf>>,
    body_choices: BTreeMap<usize, usize>,
    body_list: bool,
    assets: Option<tempfile::TempDir>,
    pub(super) layer: usize,

    pub(super) frames: Vec<PathBuf>,
    pub(super) frame: usize,
    variations: std::collections::BTreeMap<usize, usize>,
    hidden_layers: BTreeSet<usize>,
    pub(crate) only_active: bool,
    pub(crate) wire: bool,
    pub(crate) hide_default_ped: bool,
    pub(crate) hidden_ped_slots: BTreeSet<&'static str>,
    pub(crate) ped_slot_variant: BTreeMap<&'static str, usize>,
    flat_maps: bool,
    pub thumbnail_alternates: bool,
    pub(super) layer_cache: Arc<preview::layer_cache::LayerCache>,
    shared_maps: Option<Arc<preview::MapLibrary>>,
    library_key: Option<preview::layer_cache::LibraryKey>,
    highlight_missing: bool,
    pub(crate) render_mode: preview::RenderMode,
    lighting: preview::lighting::Lighting,
    root_motion: bool,
    uv_material: usize,
    pub playing: Option<std::time::Instant>,
    pub motion_speed: MotionSpeed,
    show_transitions: bool,
    skeleton: bool,
    phase: Option<f32>,
    phase_start: f32,
    library: Option<preview::animation::AnimationLibrary>,
    run_female: Option<bool>,
    motion_source: Option<motion_slots::Source>,
    motion_presets: Vec<motion_slots::Preset>,
    face: FaceSession,
    clip: usize,
    pub pinned: Option<Arc<RenderImage>>,
    pub(super) linked_pin: Option<crate::viewport_overlay::LinkedPin>,
    pub pinned_fit: Option<Arc<RenderImage>>,
    pub comparing: bool,
    pub side_by_side: bool,
    pub wipe: Option<f32>,
    pub dragging_wipe: bool,
    pub ground_shadow: bool,
    pub shadow_projection: Option<preview::GroundShadow>,
    pub pinned_label: String,
    pub show_stats: bool,
    pub more_view: bool,
    pub fit_selection: bool,
    pub garment_focus: bool,
    pub last_selection: Option<usize>,
    pub(crate) between_garments: bool,
    pub(crate) detect_clipping: bool,
    pub(crate) reduce_clipping: bool,
    hair: bool,
    heel: bool,
    tint: bool,
    pub alt: usize,
    pub preview_rules: bool,
    pub entry: usize,
    pub lod: Option<usize>,
    pub dictionary: Option<String>,
    pub lod_model: Option<String>,
    pub names: Vec<String>,
    embedded_names: Vec<String>,
    pub(super) embedded_preview: Option<(usize, [u32; 2], Arc<RenderImage>)>,
    literal_halves: bool,
    embedded_entry: usize,
    pub lods: Vec<preview::LodStats>,
    pub verification: Option<String>,
    enhanced: bool,
    pub painting: bool,
    pub(super) brush_cursor: Option<[f32; 2]>,
    pub(super) mesh_cursor: Option<[f32; 2]>,
    pub(super) restoring: bool,
    original: bool,
    brush: Option<[u8; 4]>,
    pub hex: Option<String>,
    pub sampling: bool,
    pub(super) brush_size: Option<u32>,
    stroke_active: bool,
}
fn encoding_model(item: &pack::Item, slot: usize) -> Option<&String> {
    match slot.checked_sub(1) {
        None => Some(&item.model),
        Some(index) => item.alternates.get(index),
    }
}

fn resolution_steps([mut w, mut h]: [u32; 2], snap: bool) -> Vec<[u32; 2]> {
    let mut sizes = vec![[w, h]];
    while w > 4 && h > 4 {
        if snap && w == h && !w.is_power_of_two() {
            w = 1 << w.ilog2();
            h = w;
        } else if w % 2 == 0 && h % 2 == 0 {
            w /= 2;
            h /= 2;
        } else {
            break;
        }
        if w.min(h) < 4 {
            break;
        }
        if w.max(h) <= 4096 {
            sizes.push([w, h]);
        }
    }
    sizes
}
#[cfg(test)]
mod size_tests {
    use super::resolution_steps;
    #[test]
    fn embedded_size_steps_preserve_ratio() {
        assert_eq!(
            resolution_steps([1536, 1536], true)[1..3],
            [[1024, 1024], [512, 512]]
        );
        assert_eq!(resolution_steps([1536, 1536], false)[1], [768, 768]);
        for size in [[1536, 768], [768, 1536], [1024, 256], [999, 555]] {
            let sizes = resolution_steps(size, true);
            for pair in sizes.windows(2) {
                assert_eq!(pair[0], pair[1].map(|n| n * 2));
            }
        }
        assert_eq!(resolution_steps([1536, 768], true)[1], [768, 384]);
        assert_eq!(resolution_steps([999, 555], true).len(), 1);
    }
}
fn embedded_encoding<'a>(
    item: &'a pack::Item,
    slot: usize,
    key: &str,
) -> Option<&'a pack::Encoding> {
    match slot.checked_sub(1) {
        None => item.build_embedded_encoding.get(key),
        Some(index) => item.build_alternate_encoding.get(&index)?.get(key),
    }
}

fn drawable_slot(item: &mut pack::Item, alternate: usize) -> Result<&mut String> {
    match alternate.checked_sub(1) {
        None => Ok(&mut item.model),
        Some(index) => item
            .alternates
            .get_mut(index)
            .context("Selected alternate no longer exists"),
    }
}

#[cfg(test)]
mod drawable_tests {
    use super::{State, drawable_slot};
    use crate::{Project, pack, progress};
    #[test]
    fn prepared_export_preserves_row_mapping_and_reuses_filtered_items() {
        let mut project = Project {
            addon: true,
            remove_from_build_tags: vec!["hidden".into()],
            ..Default::default()
        };
        for name in ["first", "second", "third"] {
            project.items.push(pack::Item {
                model: format!("{name}.ydd"),
                tags: vec![name.into()],
                ..Default::default()
            });
        }
        project.items[0].tags.push("hidden".into());
        let scratch = tempfile::tempdir().unwrap();
        let (build, map) = project.fivem_build(scratch.path()).unwrap();
        assert_eq!(map.unwrap(), [1, 2]);
        assert_eq!(build.items[0].model, "second.ydd");
        assert_eq!(build.items[1].model, "third.ydd");
        assert_eq!(project.items.len(), 3);
        let (again, _) = build.fivem_build(scratch.path()).unwrap();
        assert!(matches!(again, std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn export_preflight_leaves_packing_cancellable() {
        std::thread::spawn(|| {
            let handle = progress::Cancellation::default();
            handle.clone().attach();
            let mut state = State::default();
            state.collect_checks(&Project::default(), false).unwrap();
            handle.cancel();
            assert!(progress::checkpoint().is_err());
            assert!(progress::begin_commit().is_err());
        })
        .join()
        .unwrap();
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn makeup_commands_follow_active_skin_and_opacity(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = crate::Studio::blank(cx.focus_handle());
            s.path = Some("preview.vcloth".into());
            s.p.items.push(pack::Item {
                slot: "head".into(),
                model: "head.ydd".into(),
                textures: vec!["skin.ytd".into()],
                ..Default::default()
            });
            let has = |s: &crate::Studio, label: &str| s.commands("").iter().any(|(name, _)| *name == label);
            assert!(!has(&s, "Remove last makeup layer"));
            s.tools.makeup_target = Some(("head.ydd".into(), "skin.ytd".into(), 0));
            s.tools.makeup_layers.push(crate::extras::MakeupLayer::new(
                "Brows".into(), image::RgbaImage::new(4, 4)
            ));
            assert!(has(&s, "Decrease makeup opacity"));
            assert!(!has(&s, "Increase makeup opacity"));
            s.tools.makeup_layers[0].opacity = 0;
            assert!(has(&s, "Increase makeup opacity"));
            assert!(!has(&s, "Decrease makeup opacity"));
            assert!(!has(&s, "Export makeup layers PNG"));
            s.tools.entry = 1;
            assert!(!has(&s, "Remove last makeup layer"));
            assert!(!has(&s, "Increase makeup opacity"));
            assert!(has(&s, "Save makeup stack"));
        });
    }

    #[test]
    fn makeup_changes_survive_reload_and_failed_or_conflicting_stack_saves() {
        use crate::extras;
        let mut state = State::default();
        let target = Some(("head.ydd".into(), "skin.ytd".into(), 1));
        state.makeup_target = target.clone();
        state.makeup_layers.push(extras::MakeupLayer::new(
            "Brows".into(), image::RgbaImage::new(4, 4)
        ));
        state.makeup_dirty = true;
        state.reset_for_reload();
        assert_eq!(state.makeup_target, target);
        assert!(state.makeup_dirty);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("saved.vmakeup");
        std::fs::write(&path, b"other stack").unwrap();
        assert!(state.save_makeup(&path, Some(&path)).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"other stack");
        assert!(state.save_makeup(&dir.path().join("wrong.png"), None).is_err());
        assert!(state.makeup_dirty);
        state.save_makeup(&path, None).unwrap();
        assert_eq!(extras::open_stack(&path).unwrap()[0].name, "Brows");
        assert!(!state.makeup_dirty);
        assert!(state.confirm_makeup(None, None).unwrap());
    }

    #[test]
    fn makeup_preview_pauses_on_navigation_and_follows_managed_saves() {
        use crate::extras;
        use std::path::Path;
        let mut state = State::default();
        let mut head = pack::Item {
            slot: "head".into(),
            model: "head.ydd".into(),
            textures: vec!["skin.ytd".into(), "other.ytd".into()],
            ..Default::default()
        };
        let active = |state: &State, item: &pack::Item, index: usize| {
            state.makeup_active(item, item.textures.get(index).map(Path::new))
        };
        state.makeup_target = Some((head.model.clone(), head.textures[0].clone(), 0));
        state.makeup_layers.push(extras::MakeupLayer::new(
            "Brows".into(), image::RgbaImage::new(4, 4)
        ));
        state.sync_asset(&head, 0);
        assert!(active(&state, &head, 0));
        state.entry = 1;
        assert!(!active(&state, &head, 0));
        state.sync_asset(&head, 1);
        assert!(!active(&state, &head, 1));
        let mut other = head.clone();
        other.model = "other.ydd".into();
        state.sync_asset(&other, 0);
        assert!(!active(&state, &other, 0));
        assert_eq!(state.makeup_layers[0].name, "Brows");
        state.rebind(&[
            (head.model.clone(), "saved/head.ydd".into()),
            (head.textures[0].clone(), "saved/skin.ytd".into()),
        ].into());
        head.model = "saved/head.ydd".into();
        head.textures[0] = "saved/skin.ytd".into();
        state.sync_asset(&head, 0);
        assert!(active(&state, &head, 0));
        assert!(!active(&State::default(), &head, 0));
    }

    #[test]
    fn managed_moves_rebind_recovery_without_cascading_or_publishing_old_jobs() {
        use std::sync::Arc;
        let mut state = State::default();
        state.known_assets =
            Arc::new([("a.ytd".into(), [1; 32]), ("b.ytd".into(), [2; 32])].into());
        let job = Arc::new(progress::Cancellation::default());
        state.check_job = Some(job.clone());
        let old = state.known_assets.clone();
        state.rebind(
            &[
                ("a.ytd".into(), "b.ytd".into()),
                ("b.ytd".into(), "c.ytd".into()),
            ]
            .into(),
        );
        assert!(job.is_cancelled() && state.check_job.is_none());
        assert_eq!(old["b.ytd"], [2; 32]);
        assert_eq!(state.known_assets["b.ytd"], [1; 32]);
        assert_eq!(state.known_assets["c.ytd"], [2; 32]);
        state.invalidate_checks();
        state.collect_checks(&Project::default(), false).unwrap();
        assert_eq!(state.known_assets["c.ytd"], [2; 32]);
        state.run_checks(&Project::default()).unwrap();
        assert!(state.known_assets.is_empty());
    }

    #[test]
    fn cancelled_checks_preserve_previous_results() {
        std::thread::spawn(|| {
            let mut state = State::default();
            let mut project = Project::default();
            project.items.push(pack::Item::default());
            state.run_checks(&project).unwrap();
            let previous = state.findings.len();
            let original = state.known_assets.clone();
            assert!(previous > 0);
            let handle = progress::Cancellation::default();
            handle.clone().attach();
            handle.cancel();
            assert!(state.run_checks(&Project::default()).is_err());
            assert_eq!(state.findings.len(), previous);
            assert!(std::sync::Arc::ptr_eq(&original, &state.known_assets));
            assert!(state.error_count.unwrap() > 0);
        })
        .join()
        .unwrap();
    }
    #[test]
    fn displayed_drawable_preserves_base_and_other_alternates() {
        let mut item = crate::pack::Item {
            model: "base".into(),
            alternates: vec!["one".into(), "two".into()],
            ..Default::default()
        };
        *drawable_slot(&mut item, 2).unwrap() = "optimized".into();
        assert_eq!(item.model, "base");
        assert_eq!(item.alternates, ["one", "optimized"]);
        assert!(drawable_slot(&mut item, 3).is_err());
        assert_eq!(drawable_slot(&mut item, 0).unwrap(), "base");
    }
}
const CHECK_ROWS: usize = 12;
// Keep custom OBJ layers independent unless they follow GTA component naming.
fn body_slot(path: &Path) -> Option<(&'static str, &'static str)> {
    let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let (prefix, base) = stem.rsplit_once('^').unwrap_or(("", &stem));
    let gender = if prefix.starts_with("mp_f_") {
        "Female"
    } else if prefix.starts_with("mp_m_") {
        "Male"
    } else {
        ""
    };
    pack::SLOTS.iter().find_map(|&slot| {
        let number = base
            .strip_prefix(slot)?
            .strip_prefix('_')?
            .split('_')
            .next()?;
        number.parse::<u32>().ok().map(|_| (gender, slot))
    })
}

impl State {
    pub fn restore_editions(&mut self, path: &Path, project: &mut crate::project::Project) {
        let enhanced = crate::project::enhanced_folder(path);
        if (!project.items.is_empty() || !project.makeup.is_empty() || !project.tattoos.is_empty())
            && enhanced.join("stream").is_dir()
            && crate::project::MergeAssets::for_archive(project, path)
                .is_ok_and(|assets| assets.complete())
        {
            self.enhanced_source = Some(enhanced.join("stream"));
            self.dual = true;
        }
    }

    fn choose_enhanced(&mut self) -> Option<PathBuf> {
        let folder = FileDialog::new()
            .set_title("Select matching Enhanced assets")
            .pick_folder()?;
        self.enhanced_source = Some(folder.clone());
        self.dual = true;
        Some(folder)
    }

    /// None cancels the build. Some(None) selects Legacy only.
    pub fn enhanced_for_build(&mut self) -> Option<Option<PathBuf>> {
        if !self.dual {
            return Some(None);
        }
        if let Some(folder) = self.enhanced_source.as_ref().filter(|p| p.is_dir()) {
            return Some(Some(folder.clone()));
        }
        self.choose_enhanced().map(Some)
    }

    fn tattoo_design(&self, png: &Path, spec: tattoo::TattooSpec) -> Result<tattoo::Design> {
        let (template, entry) = match &self.template {
            Some((path, _, idx)) => (
                path.to_str().context("Invalid template path")?.to_owned(),
                *idx,
            ),
            None => (String::new(), 0),
        };
        Ok(tattoo::Design {
            png: png.to_str().context("Invalid PNG path")?.to_owned(),
            template,
            entry,
            spec,
        })
    }
}
impl State {
    pub fn visible_bodies(&self) -> usize {
        self.base.len() - self.hidden_bodies.len()
    }

    pub(super) fn fit_body(&self) -> Option<&Path> {
        if self.only_active || self.visible_bodies() != 1 {
            return None;
        }
        let (_, body) = self.base.iter().enumerate().find(|(idx, path)| {
            !self.hidden_bodies.contains(idx)
                && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ydd"))
        })?;
        Some(body)
    }

    fn body_layer(&self, idx: usize, zoom: f32) -> Result<preview::Preview> {
        let mesh = self.base.get(idx).context("Missing body mesh")?;
        let path = self
            .body_textures
            .get(&idx)
            .and_then(|paths| paths.get(self.body_choices.get(&idx).copied().unwrap_or(0)))
            .map(PathBuf::as_path);
        let decode = || {
            let mut layer = preview::Preview::load_with_maps(
                mesh,
                path.filter(|p| {
                    p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
                }),
                None,
                0,
                zoom,
                self.shared_maps.as_deref(),
            )?;
            if let Some(image) = path.filter(|p| {
                !p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
            }) {
                layer.set_texture(texture::TextureEditor::variation_pixels(image)?);
            }
            Ok(layer)
        };
        if self.shared_maps.is_some() && self.library_key.is_none() {
            decode()
        } else {
            self.layer_cache
                .load_with_library(mesh, path, zoom, self.library_key.as_ref(), decode)
        }
    }

    fn set_body_textures(&mut self, idx: usize, files: Vec<PathBuf>) -> Result<()> {
        ensure!(idx < self.base.len(), "Missing body mesh");
        ensure!(
            (1..=1024).contains(&files.len()),
            "Choose 1 to 1024 textures"
        );
        for file in &files {
            crate::progress::checkpoint()?;
            preview::Preview::load_body_texture(file)
                .with_context(|| format!("Reading {}", file.display()))?;
        }
        self.body_textures.insert(idx, files);
        self.body_choices.insert(idx, 0);
        self.only_active = false;
        Ok(())
    }

    fn skin_controls(
        &self,
        idx: usize,
        btn: &mut impl FnMut(&'static str, Tool) -> Stateful<Div>,
    ) -> Div {
        let Some(paths) = self.body_textures.get(&idx).filter(|v| !v.is_empty()) else {
            return row().child(btn("Add textures", Tool::BodyTextures(idx)));
        };
        let n = self.body_choices.get(&idx).copied().unwrap_or(0);
        col()
            .gap_1()
            .child(note(filename(&paths[n].to_string_lossy())).truncate())
            .child(
                row()
                    .when(paths.len() > 1, |r| {
                        r.child(btn("‹", Tool::CycleSkin(idx, -1)))
                            .child(note(format!("{} / {}", n + 1, paths.len())))
                            .child(btn("›", Tool::CycleSkin(idx, 1)))
                    })
                    .child(btn("Replace", Tool::BodyTextures(idx)))
                    .child(btn("Clear", Tool::ClearSkin(idx))),
            )
    }

    fn add_body_folder(&mut self, folder: &Path, gender: &str) -> Result<String> {
        let (items, warnings) = pack::scan_paths(&[folder.to_owned()], gender)?;
        let mut additions = Vec::new();
        let mut textures = 0;
        for item in items {
            if item.gender != gender || item.reserved_drawable {
                continue;
            }
            let model = PathBuf::from(item.model);
            if self.base.contains(&model) {
                continue;
            }
            ensure!(
                self.base.len() + additions.len() < outfit::MAX_BODIES,
                "Choose a smaller folder. An outfit can hold {} meshes.",
                outfit::MAX_BODIES
            );
            ensure!(
                item.textures.len() <= 1024,
                "Too many textures for {}",
                model.display()
            );
            textures += item.textures.len();
            additions.push((
                model,
                item.textures
                    .into_iter()
                    .map(PathBuf::from)
                    .collect::<Vec<_>>(),
            ));
        }
        ensure!(
            !additions.is_empty(),
            "No new {gender} body meshes in this folder"
        );
        // Check all variants before changing the visible outfit, even hidden ones.
        for (model, paths) in &additions {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!("Checking {}", model.display()));
            preview::Preview::load(model, paths.first().map(PathBuf::as_path))
                .with_context(|| format!("Reading {}", model.display()))?;
            for path in paths.iter().skip(1) {
                crate::progress::checkpoint()?;
                preview::Preview::load_body_texture(path)
                    .with_context(|| format!("Reading {}", path.display()))?;
            }
        }
        let start = self.base.len();
        self.add_bodies(additions.iter().map(|(model, _)| model.clone()).collect())?;
        for (idx, (_, paths)) in (start..).zip(additions) {
            if !paths.is_empty() {
                self.body_textures.insert(idx, paths);
                self.body_choices.insert(idx, 0);
            }
        }
        self.only_active = false;
        let mut summary = format!(
            "Added {} body meshes · {textures} textures",
            self.base.len() - start
        );
        if !warnings.is_empty() {
            summary.push_str(&format!(" · {} scan warnings", warnings.len()));
            self.issue_indices.take();
            self.warnings.extend(warnings);
        }
        Ok(summary)
    }

    pub fn add_bodies(&mut self, files: Vec<PathBuf>) -> Result<()> {
        let mut next = self.base.clone();
        let mut hidden = self.hidden_bodies.clone();
        let mut slots: BTreeSet<_> = next.iter().filter_map(|path| body_slot(path)).collect();
        for file in files {
            if !next.contains(&file) {
                ensure!(
                    next.len() < outfit::MAX_BODIES,
                    "An outfit can hold up to {} body meshes",
                    outfit::MAX_BODIES
                );
                if body_slot(&file).is_some_and(|key| !slots.insert(key)) {
                    hidden.insert(next.len());
                }
                next.push(file);
            }
        }
        self.hidden_bodies = hidden;
        self.base = next;
        Ok(())
    }

    fn issue_cause_key(&self, id: usize) -> &'static str {
        if let Some(f) = self.findings.get(id) {
            finding_cause(&f.detail)
        } else {
            "Project warnings"
        }
    }

    fn issue_cause_counts(&self) -> Vec<(&'static str, usize)> {
        let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
        for id in 0..self.findings.len() + self.warnings.len() {
            *counts.entry(self.issue_cause_key(id)).or_insert(0) += 1;
        }
        counts.into_iter().collect()
    }

    pub(super) fn check_counts(&self) -> Option<(usize, usize)> {
        let blocking = self.error_count?;
        let total = self.findings.len() + self.warnings.len();
        Some((blocking, total.saturating_sub(blocking)))
    }

    fn issue_order(&self) -> &[usize] {
        self.issue_indices.get_or_init(|| {
            let mut order: Vec<_> = (0..self.findings.len() + self.warnings.len())
                .filter(|&id| {
                    self.issue_filter.is_empty()
                        || self.issue_filter.contains(self.issue_cause_key(id))
                })
                .collect();
            if let Some((column, descending)) = self.issue_sort {
                match column {
                    IssueColumn::Severity => order.sort_by_key(|&id| {
                        !self.findings.get(id).is_some_and(|f| f.fatal)
                    }),
                    IssueColumn::Asset => order.sort_by_cached_key(|&id| {
                        self.findings.get(id).map_or_else(
                            || "project".into(),
                            |f| asset_leaf(f.source_asset()).to_lowercase(),
                        )
                    }),
                    IssueColumn::Cause => order.sort_by_cached_key(|&id| {
                        self.findings.get(id).map_or_else(
                            || self.warnings[id - self.findings.len()].as_str(),
                            |f| issue_label(&f.detail),
                        )
                    }),
                }
                if descending {
                    order.reverse();
                }
            }
            order
        })
    }

    pub(super) fn visible_issue_count(&self) -> usize {
        if self.issue_filter.is_empty() {
            self.findings.len() + self.warnings.len()
        } else {
            self.issue_order().len()
        }
    }

    fn toggle_issue_filter(&mut self, cause: Option<&'static str>) {
        self.issue_indices.take();
        match cause {
            None => self.issue_filter.clear(),
            Some(key) => {
                if !self.issue_filter.insert(key) {
                    self.issue_filter.remove(key);
                }
            }
        }
        self.issue_cursor = self
            .issue_cursor
            .filter(|id| self.issue_order().contains(id));
        self.check_page = 0;
    }

    pub(super) fn issue_position(&self, id: usize) -> usize {
        if self.issue_sort.is_none() && self.issue_filter.is_empty() {
            return id;
        }
        self.issue_order()
            .iter()
            .position(|&v| v == id)
            .unwrap_or(0)
    }

    pub fn issue_action(&self, previous: bool) -> Tool {
        if self.error_count.is_none() || self.visible_issue_count() == 0 {
            Tool::Check
        } else {
            Tool::StepIssue(previous)
        }
    }

    fn edit_targets(
        &self,
        single: Option<usize>,
        active: usize,
        count: usize,
    ) -> Result<BTreeSet<usize>> {
        if let Some(idx) = single {
            ensure!(idx < count, "Garment no longer available. Reopen the menu.");
            return Ok(BTreeSet::from([idx]));
        }
        if self.selected.is_empty() {
            ensure!(active < count, "Select a garment first.");
            Ok(BTreeSet::from([active]))
        } else {
            Ok(self.selected.clone())
        }
    }

    pub fn cancel_tag(&mut self) {
        self.group_target = None;
        self.tag = None;
        self.rename_tag = None;
        self.creating_name = false;
    }
    fn tag_text(&self) -> &str {
        self.tag.as_ref().map_or("", |input| &input.text)
    }
    fn tag_prompt(&self, cx: &Context<Studio>) -> Option<Div> {
        let input = self.tag.as_ref()?;
        let label = if self.creating_name {
            "New name"
        } else if let Some(old) = &self.rename_tag {
            return Some(name_prompt(input, &format!("Rename {old} everywhere"), cx, true));
        } else {
            match self.tag_operation {
                bulk::Operation::Remove => "Remove tag",
                bulk::Operation::Group if self.group_target.is_some() => "One garment · Set group",
                bulk::Operation::Group => "Set group",
                _ => "Add tag",
            }
        };
        Some(name_prompt(input, label, cx, true))
    }
    pub(super) fn cancel_check(&mut self) {
        if let Some(job) = self.check_job.take() {
            job.cancel();
            // The cancelled worker owns the directory watches. A prior
            // Ready result is no longer monitored and cannot be trusted.
            self.clear_check_results();
        }
    }

    pub fn invalidate_checks(&mut self) {
        // Project edits can renumber rows. Never restore obsolete indices.
        self.before_review = None;
        self.duplicate_details.clear();
        self.duplicate_groups.clear();
        self.duplicate_index = 0;
        self.invalidate_settings_checks();
    }

    pub(super) fn invalidate_settings_checks(&mut self) {
        self.cancel_check();
        self.catalog = None;
        self.cancel_tag();
        self.export_ids.clear();
        self.clear_check_results();
    }

    fn clear_check_results(&mut self) {
        self.library_health.take();
        self.issue_rows = None;
        self.issue_indices.take();
        self.findings.clear();
        self.stale_check |= self.error_count.is_some();
        self.error_count = None;
        self.source_totals = Default::default();
        self.expansion = pack::ExpansionSummary::default();
        self.check_page = 0;
        self.issue_cursor = None;
    }
    pub fn check_fivem_export<'a>(
        &mut self,
        p: &'a Project,
    ) -> Result<(tempfile::TempDir, std::borrow::Cow<'a, Project>, BuildSummary)> {
        // Reserved models live in scratch until the checked build is published.
        let scratch = tempfile::tempdir()?;
        let (build, indices) = p.fivem_build(scratch.path())?;
        let mut results = CheckResults::scan(&build, None, None)?;
        crate::progress::checkpoint()?;
        let summary = BuildSummary {
            totals: results.totals,
            warnings: results.findings.len(),
        };
        if let Some(indices) = indices {
            // A passing subset says nothing about omitted garments. Keep the
            // full project diagnostics, including if the destination is cancelled.
            if !results.findings.first().is_some_and(|f| f.fatal) {
                return Ok((scratch, build, summary));
            }
            for finding in &mut results.findings {
                finding.remap(&indices);
            }
        }
        self.apply_checks(results);
        self.ensure_export_valid()?;
        Ok((scratch, build, summary))
    }

    pub fn check_export(&mut self, p: &Project) -> Result<()> {
        self.collect_checks(p, false)?;
        self.ensure_export_valid()
    }

    fn ensure_export_valid(&mut self) -> Result<()> {
        if let Some(issue) = self.findings.first().filter(|issue| issue.fatal) {
            self.page = 2;
            anyhow::bail!("Export stopped. {}", issue.message());
        }
        Ok(())
    }

    pub fn run_checks(&mut self, p: &Project) -> Result<()> {
        self.collect_checks(p, true)
    }

    fn collect_checks(&mut self, p: &Project, standalone: bool) -> Result<()> {
        let results = CheckResults::scan(p, None, standalone.then_some(&self.known_assets))?;
        if standalone {
            crate::progress::begin_commit()?;
        } else {
            crate::progress::checkpoint()?;
        }
        self.apply_checks(results);
        if self.error_count.is_some_and(|n| n > 0) {
            self.page = 2;
        }
        Ok(())
    }

    fn apply_checks(&mut self, results: CheckResults) {
        if let Some(known) = results.known_assets {
            self.known_assets = known;
        }
        self.source_totals = results.totals;
        self.check_time = results.elapsed;
        self.library_health.take();
        self.issue_rows = None;
        self.issue_indices.take();
        self.findings = results.findings;
        // After a fix the last matching cause may be gone. Keep F8 and the
        // issue list usable without making the user clear an invisible filter.
        if !self.issue_filter.is_empty() {
            let available = self.issue_cause_counts();
            self.issue_filter
                .retain(|key| available.iter().any(|(cause, _)| cause == key));
        }
        let errors = self.findings.partition_point(|f| f.fatal);
        self.stale_check = false;
        self.error_count = Some(errors);
        self.expansion = results.expansion;
        self.check_page = 0;
        self.issue_cursor = None;
    }

    pub fn end_texture_edit(&mut self) {
        self.brush_cursor = None;
        self.size_draft = None;
        self.embedded_draft = None;
        self.editor = None;
        self.link_watch = None;
        self.painting = false;
        self.restoring = false;
        self.sampling = false;
        self.hex = None;
        self.stroke_active = false;
        self.original = false;
        self.rename = None;
        self.layer = 0;
    }

    pub fn rebind(&mut self, paths: &project::ManagedPaths) {
        if !paths.is_empty() {
            // Managed saves can relocate assets without changing the revision.
            self.cancel_check();
            // Capture before writing so simultaneous moves never cascade. Old
            // keys remain available to undo until the next project check.
            let moved: Vec<_> = paths
                .iter()
                .filter_map(|(source, dest)| {
                    self.known_assets
                        .get(source)
                        .map(|&hash| (dest.clone(), hash))
                })
                .collect();
            if !moved.is_empty() {
                Arc::make_mut(&mut self.known_assets).extend(moved);
            }
        }
        let makeup = self.makeup_target.iter_mut().flat_map(|(model, skin, _)| [model, skin]);
        for name in self.dictionary.iter_mut().chain(self.lod_model.iter_mut()).chain(makeup) {
            if let Some(dest) = paths.get(name) {
                name.clone_from(dest);
            }
        }
        if let Some((file, _, _)) = &mut self.template
            && let Some(dest) = file.to_str().and_then(|s| paths.get(s))
        {
            *file = dest.into();
        }
        self.placement.rebind(paths);
    }
    // Reload and restore replace the clothing data, not the separate preview stack.
    pub(super) fn reset_for_reload(&mut self) {
        *self = Self {
            makeup_layers: std::mem::take(&mut self.makeup_layers),
            makeup_target: self.makeup_target.take(),
            makeup_dirty: self.makeup_dirty,
            ..Self::default()
        };
    }

    fn save_makeup(&mut self, path: &Path, opening: Option<&Path>) -> Result<()> {
        ensure!(
            !project::open_paths::occupied(path, opening.into_iter()),
            "Choose a different filename to preserve the stack you are opening."
        );
        extras::save_stack(path, &self.makeup_layers)?;
        self.makeup_dirty = false;
        Ok(())
    }

    fn choose_makeup_save(&mut self, opening: Option<&Path>) -> Result<Option<PathBuf>> {
        let path = FileDialog::new()
            .set_title("Save makeup stack")
            .add_filter("Editable makeup", &["vmakeup"])
            .set_file_name("layers.vmakeup")
            .save_file();
        if let Some(path) = &path {
            self.save_makeup(path, opening)?;
        }
        Ok(path)
    }

    pub(super) fn confirm_makeup(&mut self, project: Option<&Path>, opening: Option<&Path>) -> Result<bool> {
        if !self.makeup_dirty {
            return Ok(true);
        }
        let name = project.map(|p| p.display().to_string()).unwrap_or_default();
        let choice = rfd::MessageDialog::new()
            .set_title("Save makeup changes?")
            .set_description(format!(
                "{name}\n\nThe clothing project does not include the editable makeup stack.\n\nChoose Yes to save a .vmakeup file, No to discard makeup changes or Cancel to keep editing."
            ))
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show();
        match choice {
            rfd::MessageDialogResult::Yes => Ok(self.choose_makeup_save(opening)?.is_some()),
            // Keep the original marked until the replacement or close actually succeeds.
            rfd::MessageDialogResult::No => Ok(true),
            _ => Ok(false),
        }
    }

    // Keep unsaved layers in this tab while browsing, but never paint another skin.
    pub(super) fn makeup_active(&self, item: &pack::Item, texture: Option<&Path>) -> bool {
        !self.makeup_layers.is_empty()
            && item.slot == "head"
            && self.makeup_target.as_ref().is_some_and(|(model, skin, entry)| {
                item.model == *model && texture == Some(Path::new(skin)) && self.entry == *entry
            })
    }

    pub fn sync_asset(&mut self, item: &pack::Item, variation: usize) {
        let female = item.gender == "female";
        if self
            .motion_source
            .as_ref()
            .and_then(|source| source.female)
            .is_some_and(|gender| gender != female)
        {
            self.library = None;
            self.motion_source = None;
            self.playing = None;
            self.phase = None;
            self.clip = 0;
            self.face = FaceSession::default();
        }
        if self.run_female.is_some_and(|previous| previous != female) {
            if let Ok((library, index)) = preview::animation::AnimationLibrary::bundled_motion(
                female,
                self.library
                    .as_ref()
                    .and_then(|l| l.clips().get(self.clip))
                    .map_or("run_up", |c| c.name()),
            ) {
                self.library = Some(library);
                self.clip = index;
                self.run_female = Some(female);
            } else {
                self.library = None;
                self.run_female = None;
                self.phase = None;
                self.playing = None;
            }
        }
        if self.alt > item.alternates.len() {
            self.alt = 0;
        }
        let dictionary = item.textures.get(variation);
        if self.dictionary.as_ref() != dictionary {
            self.entry = 0;
            self.names.clear();
            self.dictionary = dictionary.cloned();
        }
        let model = item
            .alternates
            .get(self.alt.wrapping_sub(1))
            .unwrap_or(&item.model);
        if self.lod_model.as_ref() != Some(model) {
            self.lod = None;
            self.lods.clear();
            self.embedded_names.clear();
            self.embedded_preview = None;
            self.embedded_entry = 0;
            self.lod_model = Some(model.clone());
        }
    }
    pub(super) fn duplicate_notice(&self) -> Option<String> {
        let group = self.duplicate_groups.get(self.duplicate_index)?;
        let detail = self
            .duplicate_details
            .get(self.duplicate_index)
            .map(|d| d.label.clone())
            .unwrap_or_else(|| {
                format!(
                    "{} matching models. Textures and settings may differ.",
                    group.len()
                )
            });
        Some(format!(
            "Group {} of {} · {detail}",
            self.duplicate_index + 1,
            self.duplicate_groups.len()
        ))
    }

    pub(super) fn restore_review_marks(&mut self, mode: &mut wardrobe::Mode) {
        self.marked_rows = None;
        if let Some(saved) = self.before_review.take() {
            self.selected = saved.selected;
            self.variations = saved.variations;
            self.hidden_layers = saved.hidden;
            self.last_clicked_row = saved.anchor;
            self.bulk_only = saved.bulk_only;
            self.preview_rules = saved.rules;
            if *mode == wardrobe::Mode::List {
                *mode = saved.layout;
            }
        } else {
            self.selected.clear();
            self.bulk_only = false;
            self.last_clicked_row = None;
            self.variations.clear();
        }
    }

    pub(super) fn reviewing_duplicates(&self) -> bool {
        self.before_review.is_some()
            && self.marked_rows.as_ref().is_some_and(|rows| {
                self.duplicate_groups.get(self.duplicate_index) == Some(rows.as_ref())
            })
    }
    // Inspector pages include hidden layers so they can be restored individually.
    fn layer_rows(&self, active: usize) -> impl Iterator<Item = usize> + '_ {
        let marked = (!self.bulk_only)
            .then_some(&self.selected)
            .into_iter()
            .flatten()
            .filter(|idx| !self.preview_pins.contains(*idx));
        self.preview_pins
            .iter()
            .chain(marked)
            .copied()
            .filter(move |&idx| idx != active)
    }

    fn layer_window(&self, active: usize) -> (usize, usize, Vec<usize>) {
        const PAGE: usize = 8;
        let pinned = self.preview_pins.len() - usize::from(self.preview_pins.contains(&active));
        let extra = if self.bulk_only {
            0
        } else {
            self.selected
                .iter()
                .filter(|&&idx| idx != active && !self.preview_pins.contains(&idx))
                .count()
        };
        let pages = (pinned + extra).div_ceil(PAGE).max(1);
        let page = self.layer_page.min(pages - 1);
        let rows = self
            .layer_rows(active)
            .skip(page * PAGE)
            .take(PAGE)
            .collect();
        (page, pages, rows)
    }

    fn preview_rows(&self) -> BTreeSet<usize> {
        // Compare one drawable at a time without changing saved outfit pins.
        if self.reviewing_duplicates() {
            return BTreeSet::new();
        }
        let mut rows = self.visible_marks();
        rows.extend(self.preview_pins.difference(&self.hidden_layers).copied());
        rows.retain(|idx| !self.failed_pins.contains(idx));
        rows
    }
    pub(super) fn preview_variation(&self, items: &[pack::Item], idx: usize) -> usize {
        let pin = items
            .get(idx)
            .and_then(|i| i.keep_preview.filter(|&n| n < i.textures.len()));
        self.variations
            .get(&idx)
            .copied()
            .or(if self.preset_layers { None } else { pin })
            .unwrap_or_else(|| items.get(idx).map_or(0, pack::Item::default_variation))
    }
    pub(super) fn toggle_mark(&mut self, idx: usize) -> bool {
        self.hidden_layers.remove(&idx);
        if !self.selected.insert(idx) {
            self.selected.remove(&idx);
            self.variations.remove(&idx);
            if self.selected.is_empty() && !self.reviewing_duplicates() {
                self.bulk_only = false;
            }
        } else if self.selected.len() + self.visible_bodies() > 32 {
            self.bulk_only = true;
            self.preview_rules = false;
            self.alt = 0;
            return true;
        }
        false
    }
    pub(crate) fn clear_marks(&mut self) {
        self.before_review = None;
        self.last_clicked_row = None;
        self.marked_rows = None;
        self.bulk_only = false;
        self.selected.clear();
        self.hidden_layers.clear();
        self.variations.clear();
    }
    fn visible_marks(&self) -> BTreeSet<usize> {
        if self.bulk_only {
            return BTreeSet::new();
        }
        self.selected
            .difference(&self.hidden_layers)
            .copied()
            .collect()
    }
    pub fn sync_switches(&mut self, items: &[pack::Item], index: usize, revision: u64) {
        self.failed_pins.clear();
        // Navigation changes the active row, but only edits change pin membership.
        let key = (revision, items.len(), self.preset_layers);
        if self.pins_revision != Some(key) {
            self.preview_pins.clear();
            if !self.preset_layers {
                self.preview_pins
                    .extend(items.iter().enumerate().filter_map(|(idx, item)| {
                        (item.keep_preview.is_some() && !item.reserved_drawable).then_some(idx)
                    }));
            }
            self.pins_revision = Some(key);
        }
        self.hidden_layers.retain(|i| {
            *i != index && (self.selected.contains(i) || self.preview_pins.contains(i))
        });
        if self.preview_rules {
            self.alt = switched_items(items, &self.preview_rows(), index)
                .ok()
                .and_then(|map| map.get(&index).copied())
                .unwrap_or_default();
        }
    }
    pub fn remember(&mut self, idx: usize, texture: usize) {
        if self.selected.contains(&idx) {
            self.variations.insert(idx, texture);
        }
    }
    #[cfg(test)]
    pub fn variation(&self, idx: usize) -> usize {
        self.variations.get(&idx).copied().unwrap_or(0)
    }
    pub fn moved_garment(&mut self, from: usize, to: usize) {
        let remap = |i: usize| {
            if i == from {
                to
            } else if from < i && i <= to {
                i - 1
            } else if to <= i && i < from {
                i + 1
            } else {
                i
            }
        };
        self.remap_rows(remap);
    }
    pub fn remap_rows(&mut self, remap: impl Fn(usize) -> usize + Copy) {
        self.last_clicked_row = self.last_clicked_row.map(remap);
        self.selected = self.selected.iter().copied().map(remap).collect();
        self.hidden_layers = self.hidden_layers.iter().copied().map(remap).collect();
        if let Some(rows) = &mut self.marked_rows {
            let rows = Arc::make_mut(rows);
            for i in rows.iter_mut() {
                *i = remap(*i);
            }
            rows.sort_unstable();
        }
        self.variations = self
            .variations
            .iter()
            .map(|(&i, &v)| (remap(i), v))
            .collect();
        self.frames.clear();
        self.frame = 0;
    }
    pub fn reset_selection(&mut self) {
        self.last_clicked_row = None;
        self.layer_cache.invalidate();
        self.pins_revision = None;
        self.preview_pins.clear();
        self.layer_page = 0;
        self.failed_pins.clear();
        self.preset_layers = false;
        self.marked_rows = None;
        self.marked_behavior = None;
        self.only_active = false;
        self.selected.clear();
        self.hidden_layers.clear();
        self.bulk_only = false;
        self.variations.clear();
        self.frames.clear();
        self.frame = 0;
        self.invalidate_checks();
        self.alt = 0;
        self.preview_rules = false;
    }
}
use crate::bulk::overflow_rows;

fn matching_hair(
    items: &[pack::Item],
    selected: &BTreeSet<usize>,
    hidden: &BTreeSet<usize>,
    active: usize,
) -> Result<usize> {
    let source = items.get(active).context("Select a mask or hat.")?;
    ensure!(
        matches!(source.slot.as_str(), "berd" | "p_head"),
        "Select a mask or hat."
    );
    let mask = source.slot == "berd";
    let matches = |index: usize| {
        items.get(index).is_some_and(|item| {
            item.slot == "hair"
                && item.gender == source.gender
                && (!mask || !item.alternates.is_empty())
        })
    };
    if let Some(index) = selected
        .difference(hidden)
        .copied()
        .find(|&idx| matches(idx))
    {
        return Ok(index);
    }
    if let Some(index) = selected.iter().copied().find(|&idx| matches(idx)) {
        return Ok(index);
    }
    if mask
        && let Some(link) = pack::conditional_switches(items)?
            .iter()
            .find(|link| link.source == active && matches(link.target))
    {
        return Ok(link.target);
    }
    (0..items.len())
        .find(|&index| matches(index))
        .context(if mask {
            "Import matching hair with alternate 1 to preview this mask."
        } else {
            "Import matching hair to preview this hat."
        })
}

fn switched_items(
    items: &[pack::Item],
    selected: &BTreeSet<usize>,
    active: usize,
) -> Result<BTreeMap<usize, usize>> {
    let mut visible = selected.clone();
    visible.insert(active);
    let mut switched = BTreeMap::new();
    let links = pack::preview_switches(items, &visible)?;
    let mut activate = |idx, alt| -> Result<()> {
        ensure!(
            switched.insert(idx, alt).is_none_or(|prev| prev == alt),
            "Conflicting alternates. Unmark a trigger garment."
        );
        Ok(())
    };
    for link in &links {
        activate(link.target, usize::from(link.alternate))?;
    }
    for src in visible.iter().copied() {
        let Some(mask) = items.get(src).filter(|i| i.hides_hair()) else {
            continue;
        };
        for dst in visible.iter().copied() {
            if let Some(item) = items.get(dst)
                && item.gender == mask.gender
                && item.slot == "hair"
                && !item.alternates.is_empty()
                && !links.iter().any(|l| l.source == src && l.target == dst)
            {
                activate(dst, 1)?;
            }
        }
    }
    Ok(switched)
}

impl State {
    pub fn brush_color(&self) -> [u8; 4] {
        self.brush.unwrap_or(COLORS[0])
    }
    pub fn commit_color(&mut self) -> Result<()> {
        let code = self
            .hex
            .as_deref()
            .context("Enter a colour")?
            .trim()
            .trim_start_matches('#');
        ensure!(
            code.len() == 6 && code.bytes().all(|b| b.is_ascii_hexdigit()),
            "Enter six hex digits, for example #F02A6F."
        );
        let [_, r, g, b] = u32::from_str_radix(code, 16)?.to_be_bytes();
        self.restoring = false;
        self.brush = Some([r, g, b, 255]);
        self.hex = None;
        self.stroke_active = false;
        Ok(())
    }
}
const COLORS: [[u8; 4]; 4] = [
    [240, 42, 111, 255],
    [255; 4],
    [10, 10, 10, 255],
    [25, 112, 246, 255],
];
fn thumbnail_models(item: &pack::Item, include: bool) -> impl Iterator<Item = (usize, &str)> {
    std::iter::once(item.model.as_str())
        .chain(
            item.alternates
                .iter()
                .filter(move |_| include)
                .map(String::as_str),
        )
        .enumerate()
}

fn thumbnail_suffix(number: usize) -> String {
    if number == 0 {
        String::new()
    } else {
        format!("_alt{number}")
    }
}

fn thumbnail_rows<'a>(
    project: &'a Project,
    selected: &'a BTreeSet<usize>,
) -> impl Iterator<Item = (usize, &'a pack::Item)> + Clone + 'a {
    let all = if selected.is_empty() {
        project.items.len()
    } else {
        0
    };
    (0..all)
        .chain(selected.iter().copied())
        .filter_map(|n| project.items.get(n).map(|item| (n, item)))
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn thumbnail_rows_preserve_project_order_and_skip_stale_indices() {
    let mut project = Project::default();
    project.items.resize_with(4, pack::Item::default);
    let indices = |selected: &BTreeSet<usize>| {
        thumbnail_rows(&project, selected)
            .map(|(n, _)| n)
            .collect::<Vec<_>>()
    };
    assert_eq!(indices(&BTreeSet::new()), [0, 1, 2, 3]);
    assert_eq!(indices(&BTreeSet::from([3, 1, 9])), [1, 3]);
}

pub(crate) fn export_first_textures(
    project: &project::Project,
    selected: &BTreeSet<usize>,
    include_alternates: bool,
    destination: &Path,
    mut render: impl FnMut(&mut preview::Preview, &Path) -> Result<()>,
) -> Result<usize> {
    ensure!(
        !destination.try_exists()? && !destination.is_symlink(),
        "Choose a new thumbnail folder."
    );
    let rows = thumbnail_rows(project, selected);
    let total: usize = rows
        .clone()
        .map(|(_, item)| thumbnail_models(item, include_alternates).count())
        .sum();
    ensure!(
        total > 0 && selected.last().is_none_or(|&n| n < project.items.len()),
        "Select valid garments first."
    );
    let parent = std::path::absolute(destination)?;
    let stage = tempfile::tempdir_in(parent.parent().context("Missing thumbnail folder parent")?)?;
    let mut count = 0;
    for (n, item) in rows {
        for (number, path) in thumbnail_models(item, include_alternates) {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!("Thumbnail {} of {total}", count + 1));
            ensure!(pack::SLOTS.contains(&item.slot.as_str()), "Invalid slot");
            let file = stage.path().join(format!(
                "{}_{n:04}{}.png",
                item.slot,
                thumbnail_suffix(number)
            ));
            let mut view =
                preview::Preview::load(Path::new(path), item.preview_texture().map(Path::new))
                    .with_context(|| format!("Garment {}", n + 1))?;
            render(&mut view, &file)?;
            count += 1;
        }
    }
    crate::progress::begin_commit()?;
    project::publish_directory(stage.path(), destination)?;
    Ok(count)
}

pub(crate) fn export_variations(
    project: &project::Project,
    project_path: &Path,
    selected: &BTreeSet<usize>,
    export_ids: &pack::impact::ExportIds,
    include_alternates: bool,
    destination: &Path,
    mut render: impl FnMut(&mut preview::Preview, &Path) -> Result<()>,
) -> Result<usize> {
    use std::io::Write;
    ensure!(
        !destination.try_exists()? && !destination.is_symlink(),
        "Choose a new thumbnail folder."
    );
    let parent = destination
        .parent()
        .context("Missing thumbnail folder parent")?;
    let stage = tempfile::tempdir_in(parent)?;
    let mut index = std::io::BufWriter::new(std::fs::File::create_new(
        stage.path().join("thumbnails.jsonl"),
    )?);
    let resource = project_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let rows = thumbnail_rows(project, selected);
    let total: usize = rows
        .clone()
        .map(|(_, item)| {
            item.textures.len().max(1).saturating_sub(if project.addon {
                0
            } else {
                item.texture_gaps.len()
            }) * thumbnail_models(item, include_alternates).count()
        })
        .sum();
    ensure!(total > 0, "Select garments first.");
    let mut count = 0;
    for (n, item) in rows {
        crate::progress::checkpoint()?;
        for (number, path) in thumbnail_models(item, include_alternates) {
            crate::progress::checkpoint()?;
            let mut model = preview::Variations::new(Path::new(path))
                .with_context(|| format!("Garment {}", n + 1))?;
            for variation in 0..item.textures.len().max(1) {
                if !project.addon && item.texture_gaps.contains(&variation) {
                    continue;
                }
                let assignment = export_ids.lookup(
                    &project.items,
                    n,
                    variation,
                    project.addon,
                    &project.layout().collection(resource, &item.gender, 0),
                );
                crate::progress::checkpoint()?;
                crate::progress::report(format_args!("Thumbnail {} of {total}", count + 1));
                let texture = item.textures.get(variation);
                let view = model
                    .load(texture.map(Path::new))
                    .with_context(|| format!("Garment {} variation {}", n + 1, variation + 1))?;
                ensure!(view.has_geometry(), "No 3D model for garment {}", n + 1);
                let file = format!(
                    "item_{:06}_{variation:03}{}.png",
                    n + 1,
                    thumbnail_suffix(number)
                );
                render(view, &stage.path().join(&file))?;
                let mut record = serde_json::json!({
                    "file":file,"row":n+1,"gender":item.gender,"slot":item.slot,
                    "collection":assignment.as_ref().map(|a|&a.0),
                    "drawable_id":assignment.as_ref().map(|a|a.1),
                    "texture_id":assignment.as_ref().map(|a|a.2),"variation":variation,"texture":texture.map(|s|filename(s)),
                    "model":filename(path),"labels":item.labels
                });
                if let Some(alt) = number.checked_sub(1) {
                    record["alternate"] = serde_json::json!(alt);
                }
                serde_json::to_writer(&mut index, &record)?;
                writeln!(index)?;
                count += 1;
            }
        }
    }
    index.flush()?;
    drop(index);
    crate::progress::begin_commit()?;
    project::publish_directory(stage.path(), destination)?;
    Ok(count)
}
impl State {
    fn thumbnail_writer<'a>(
        &'a self,
        renderer: &'a mut DesktopRenderer,
        camera: preview::ViewportCamera,
        transparent: bool,
        side: usize,
    ) -> impl FnMut(&mut preview::Preview, &Path) -> Result<()> + 'a {
        move |view, path| {
            view.lighting = self.lighting.clone();
            view.material_maps_enabled = !self.flat_maps;
            let pixels = renderer.render_target(view, camera, [side; 2], transparent);
            let size = [side as u32; 2];
            preview::Preview::write_png(path, size, pixels, transparent, renderer.backdrop)
        }
    }
}
impl Studio {
    pub(super) fn exit_duplicate_review(&mut self) {
        if self.tools.reviewing_duplicates() {
            self.tools.restore_review_marks(&mut self.wardrobe.mode);
            self.texture = self.tools.preview_variation(&self.p.items, self.index);
            self.message.clear();
            self.load_preview(true);
        }
    }


    pub(crate) fn variation_thumbnails(&mut self, destination: &Path) -> Result<usize> {
        let camera = self.viewport_camera();
        export_variations(
            &self.p,
            self.path.as_deref().unwrap_or(Path::new("")),
            &self.tools.selected,
            &self.tools.export_ids,
            self.tools.thumbnail_alternates,
            destination,
            self.tools
                .thumbnail_writer(&mut self.renderer, camera, self.transparent, 512),
        )
    }
    fn tab_conflicts(&self, name: &str) -> Vec<audit::Finding> {
        crate::tab_conflicts::conflicts(
            &self.p,
            name,
            self.tabs
                .iter()
                .filter_map(|tab| Some((&tab.p, tab.path.as_deref()?))),
        )
    }

    pub fn confirm_build(
        &self,
        build: &Project,
        checked: BuildSummary,
        target: &Path,
        action: &str,
        inspector: bool,
        enhanced: Option<&Path>,
    ) -> Result<bool> {
        let dual = enhanced.is_some();
        let totals = checked.totals;
        let mode = if self.p.addon {
            "Add-on"
        } else {
            "Replacement"
        };
        let edition = if dual { "Legacy + Enhanced" } else { "Legacy" };
        let inspector = if inspector { "on" } else { "off" };
        let mut summary = format!(
            "{}\n\n{mode} · {edition} · Inspector {inspector}\n{} garments · {} tattoos · {} makeup slots · {} warnings\n{} source references · {:.1} MiB before conversion",
            target.display(),
            build.items.len(),
            build.tattoos.len(),
            build.makeup.len(),
            checked.warnings,
            totals.references,
            totals.bytes as f64 / 1048576.
        );
        if !self.tools.warnings.is_empty() {
            summary.push_str(&format!("\n{} import warnings in the project.", self.tools.warnings.len()));
        }
        if self.p.addon {
            let extra: usize = build
                .items
                .iter()
                .map(|item| item.textures.len().saturating_sub(1) / 26)
                .sum();
            if extra > 0 {
                summary.push_str(&format!("\nTexture overflow adds {extra} drawables to the build. Your project stays unchanged."));
            }
        }
        if let Some(folder) = enhanced {
            summary.push_str(&format!("\nEnhanced files from {}", folder.display()));
        }
        let resource = if target
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            self.path.as_deref().and_then(Path::file_stem)
        } else {
            target.file_name()
        };
        let conflicts = crate::tab_conflicts::conflicts(
            build,
            &resource.unwrap_or_default().to_string_lossy(),
            self.tabs
                .iter()
                .filter_map(|tab| Some((&tab.p, tab.path.as_deref()?))),
        );
        if let Some(first) = conflicts.first() {
            summary.push_str(&format!("\n\n{}", first.detail));
            if conflicts.len() > 1 {
                summary.push_str(&format!(
                    "\n{} more conflicts. Run Check project for details.",
                    conflicts.len() - 1
                ));
            }
        }
        Ok(rfd::MessageDialog::new()
            .set_title(action)
            .set_description(summary)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            == rfd::MessageDialogResult::Ok)
    }
    fn build_marked(&mut self, zip: bool) -> Result<()> {
        let _snapshot = crate::snapshot::begin();
        let (project, indices) = self.p.build_selection(&self.tools.selected)?;
        let (findings, _) = audit::check_project(&project)?;
        if let Some(issue) = findings.iter().find(|f| f.fatal) {
            ensure!(!issue.project_level, "Project · {}", issue.message());
            let index = indices
                .get(issue.item)
                .context("Check the selected garments.")?;
            anyhow::bail!("Garment {} · {}", index + 1, issue.detail);
        }
        let dialog = if zip {
            FileDialog::new()
                .add_filter("FiveM ZIP", &["zip"])
                .set_title("Save marked FiveM ZIP")
                .set_file_name("marked_clothing.zip")
        } else {
            FileDialog::new()
                .set_title("Choose a new resource folder")
                .set_file_name("marked_clothing")
        };
        let Some(target) = dialog.save_file() else {
            return Ok(());
        };
        let name = if zip {
            target.file_stem()
        } else {
            target.file_name()
        }
        .and_then(|n| n.to_str())
        .context("Choose a resource name")?;
        pack::validate_name(name)?;
        let parent = target.parent().context("Choose a resource folder")?;
        ensure!(
            !target.try_exists()? && !target.is_symlink(),
            "Choose an unused resource name."
        );
        let Some(enhanced) = self.tools.enhanced_for_build() else {
            return Ok(());
        };
        let mut summary = format!(
            "{} marked + {} linked · {} warnings
{} · {} · Inspector {}
{}",
            self.tools.selected.len(),
            indices.len() - self.tools.selected.len(),
            findings.len(),
            if project.addon {
                "Add-on"
            } else {
                "Replacement"
            },
            if enhanced.is_some() {
                "Legacy + Enhanced"
            } else {
                "Legacy"
            },
            if self.tools.inspector { "on" } else { "off" },
            target.display()
        );
        if let Some(folder) = &enhanced {
            summary.push_str(&format!("\nEnhanced files from {}", folder.display()));
        }
        if rfd::MessageDialog::new()
            .set_title("Build marked garments?")
            .set_description(summary)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            != rfd::MessageDialogResult::Ok
        {
            return Ok(());
        }
        if zip {
            package::export_resource_zip(
                &target,
                name,
                &project,
                self.tools.inspector,
                enhanced.as_deref(),
            )?;
            self.message = format!(
                "Packaged {} garments in {}.",
                indices.len(),
                target.display()
            );
            self.tools.record_output(target);
            return Ok(());
        }
        let profile = publish::build(parent, name, &project, self.tools.inspector, enhanced)?;
        // Full-project rebuild profiles must never overwrite a subset.
        self.tools.record_fivem_folder(profile.target);
        self.message = format!("Built {} garments in {name}.", indices.len());
        Ok(())
    }
    pub fn record_build(&mut self, profile: publish::Profile) {
        self.tools.record_fivem_folder(profile.target.clone());
        let dest = profile.target.display().to_string();
        let path = self.path.as_deref().unwrap();
        self.message = match publish::remember(path, profile) {
            Ok(()) => {
                self.tools.profiles = publish::recent(path).unwrap_or_default();
                self.tools.profile = 0;
                format!("Published {dest}")
            }
            Err(e) => format!("Published {dest}. Could not store profile. {e:#}"),
        };
    }
    pub fn rename_layer(&mut self) {
        if let (Some(ed), Some(name)) = (&mut self.tools.editor, self.tools.rename.take())
            && !name.text.trim().is_empty()
        {
            ed.set_layer_name(
                self.tools.layer.min(ed.layers().len().saturating_sub(1)),
                name.text.trim().to_string(),
            );
        }
    }
    pub(super) fn interactive_scene(
        &mut self,
        decoded: Option<SelectionResult>,
    ) -> Result<preview::Preview> {
        let items = &self.p.items;
        let item = &items[self.index];
        let tex = item.textures.get(self.texture).map(Path::new);
        let t = &mut self.tools;
        let mut failures = BTreeSet::new();
        if let Some(SelectionResult {
            mut view,
            skipped,
            resolved_alt,
            ..
        }) = decoded
        {
            // View controls and playback may have changed during assembly.
            view.wireframe = t.wire;
            t.apply_playback(&mut view)?;
            if let Some(&first) = skipped.first() {
                t.first_failed_pin = first;
            }
            t.failed_pins = skipped;
            t.alt = resolved_alt;
            return Ok(view);
        }
        loop {
            let view = t.compose(
                items,
                self.index,
                item,
                tex,
                self.camera[2],
                Some(&mut failures),
            )?;
            let Some(&first) = failures.first() else {
                return Ok(view);
            };
            let rebuild = t.needs_pin_rebuild(items, item, &failures);
            if t.failed_pins.is_empty() {
                t.first_failed_pin = first;
            }
            t.failed_pins.append(&mut failures);
            if !rebuild {
                return Ok(view);
            }
            // Restoring a default part can in turn displace a pin at the layer
            // limit. Each retry excludes all previously failed pins.
            drop(view);
            if t.preview_rules {
                t.alt = switched_items(items, &t.preview_rows(), self.index)?
                    .get(&self.index)
                    .copied()
                    .unwrap_or_default();
            }
        }
    }
    pub fn scene(&self, i: &pack::Item, tex: Option<&Path>) -> Result<preview::Preview> {
        // Zoom, texture entry and makeup changes rebuild the visible side of Fit A/B.
        if self.fit.open && self.fit.show_after {
            let t = &self.tools;
            ensure!(
                t.selection_model(i) == self.fit.garment_path.as_deref(),
                "The fitted garment changed. Run Fit again."
            );
            let model = self.fit.scratch_ydd.as_deref().context("Run Fit again.")?;
            let zoom = self.camera[2];
            let view = preview::Preview::load_with_maps(
                model,
                tex,
                t.lod,
                t.entry,
                zoom,
                t.shared_maps.as_deref(),
            )?;
            return t.finish_scene(&self.p.items, self.index, (i, tex), zoom, view, None, None);
        }
        self.tools
            .compose(&self.p.items, self.index, i, tex, self.camera[2], None)
    }
    pub(super) fn outfit_scene(&self) -> outfit::Scene {
        let t = &self.tools;
        let mut selected = t.preview_rows();
        selected.extend(&t.selected);
        let variations = selected
            .iter()
            .map(|&idx| (idx, t.preview_variation(&self.p.items, idx)))
            .collect();
        outfit::Scene {
            appearance: outfit::Appearance {
                lighting: t.lighting.clone(),
                render_mode: t.render_mode,
                skeleton: t.skeleton,
                flat_maps: t.flat_maps,
                highlight_missing: t.highlight_missing,
                floor: self.floor,
                pinned_floor: self.pinned_floor,
                only_active: t.only_active,
                hide_default_ped: t.hide_default_ped,
                preview_rules: t.preview_rules,
                reduce_clipping: t.reduce_clipping,
                bulk_only: t.bulk_only,
            },
            index: self.index,
            texture: self.texture,
            selected,
            hidden_layers: t.hidden_layers.clone(),
            variations,
            base: t.base.clone(),
            body_textures: t.body_textures.clone(),
            body_choices: t.body_choices.clone(),
            hidden_bodies: t.hidden_bodies.clone(),
            camera: self.camera,
            pan: self.pan,
            wire: t.wire,
            heel: t.heel,
            hair: t.hair,
            tint: t.tint,
            alt: t.alt,
            entry: t.entry,
            lod: t.lod,
        }
    }
}
pub(super) struct SelectionResult {
    pub(super) view: preview::Preview,
    skipped: BTreeSet<usize>,
    resolved_alt: usize,
    pub(super) still: Option<SelectionStill>,
}

// Only built by the ordinary selection worker, before paint, animation or
// manual edits can mutate a preview. Decode IDs include every body and pin.
#[derive(PartialEq)]
pub(super) struct SelectionStill {
    layers: Vec<u64>,
    garments: Vec<(String, String, Option<f32>, Option<f32>)>,
    mode: preview::RenderMode,
    lighting: preview::lighting::LightingPreset,
    skin_highlights: preview::lighting::SkinHighlights,
    flags: [bool; 11],
}

impl SelectionStill {
    fn capture(t: &State, rows: &[pack::Item], view: &preview::Preview) -> Option<Self> {
        if t.visible_bodies() != 0 || t.lighting.panorama.is_some() || t.phase.is_some() {
            return None;
        }
        Some(Self {
            layers: view.decoded_layers()?,
            garments: rows
                .iter()
                .map(|i| {
                    (
                        i.slot.clone(),
                        i.gender.clone(),
                        i.hair_scale(),
                        i.heel_height(),
                    )
                })
                .collect(),
            mode: t.render_mode,
            lighting: t.lighting.preset,
            skin_highlights: t.lighting.skin_highlights,
            flags: [
                t.only_active,
                t.flat_maps,
                t.skeleton,
                t.highlight_missing,
                t.hair,
                t.heel,
                t.tint,
                t.reduce_clipping,
                t.between_garments,
                t.detect_clipping,
                t.garment_focus,
            ],
        })
    }
}
#[derive(Debug)]
struct LayerFailure(usize);
impl std::fmt::Display for LayerFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cannot preview garment {}", self.0 + 1)
    }
}
impl State {
    fn apply_outfit(
        &mut self,
        loaded: outfit::Loaded,
        items: &[pack::Item],
    ) -> (usize, usize, [f32; 3], [f32; 2]) {
        let t = self;
        let scene = loaded.scene;
        t.reset_selection();
        t.preset_layers = true;
        t.assets = loaded.assets;
        t.base = scene.base;
        t.body_textures = scene.body_textures;
        t.body_choices = scene.body_choices;
        t.hidden_bodies = scene.hidden_bodies;
        t.selected = scene.selected;
        t.hidden_layers = scene.hidden_layers;
        t.bulk_only = scene.appearance.bulk_only;
        t.lighting = scene.appearance.lighting;
        t.render_mode = scene.appearance.render_mode;
        t.skeleton = scene.appearance.skeleton;
        t.flat_maps = scene.appearance.flat_maps;
        t.highlight_missing = scene.appearance.highlight_missing;
        t.only_active = scene.appearance.only_active;
        t.hide_default_ped = scene.appearance.hide_default_ped;
        t.variations = scene.variations;
        t.wire = scene.wire;
        t.heel = scene.heel;
        t.reduce_clipping = scene.appearance.reduce_clipping;
        t.hair = scene.hair;
        t.tint = scene.tint;
        t.preview_rules = scene.appearance.preview_rules;
        t.alt = scene.alt;
        t.names.clear();
        t.lods.clear();
        t.sync_asset(&items[scene.index], scene.texture);
        t.lod = scene.lod;
        t.entry = scene.entry;
        (scene.index, scene.texture, scene.camera, scene.pan)
    }

    pub(crate) fn compose_outfit(
        items: &[pack::Item],
        loaded: outfit::Loaded,
    ) -> Result<(preview::Preview, preview::ViewportCamera)> {
        Self::compose_outfit_for_scan(items, loaded, false)
    }
    pub(crate) fn compose_outfit_for_scan(
        items: &[pack::Item],
        loaded: outfit::Loaded,
        between_garments: bool,
    ) -> Result<(preview::Preview, preview::ViewportCamera)> {
        let mut state = Self::default();
        let (index, texture, camera, pan) = state.apply_outfit(loaded, items);
        state.between_garments = between_garments;
        state.sync_switches(items, index, 0);
        let item = &items[index];
        state.sync_asset(item, texture);
        let view = state.compose(
            items,
            index,
            item,
            item.textures.get(texture).map(Path::new),
            camera[2],
            None,
        )?;
        Ok((view, preview::ViewportCamera::new(camera, pan)))
    }
    pub(super) fn selection_model<'a>(&self, item: &'a pack::Item) -> Option<&'a Path> {
        let model = Path::new(
            item.alternates
                .get(self.alt.wrapping_sub(1))
                .unwrap_or(&item.model),
        );
        (self.frames.is_empty()
            && model
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ydd")))
        .then_some(model)
    }
    fn default_decode(&self) -> bool {
        self.shared_maps.is_none() && self.lod.is_none() && self.entry == 0
    }

    fn needs_pin_rebuild(
        &self,
        items: &[pack::Item],
        active: &pack::Item,
        failed: &BTreeSet<usize>,
    ) -> bool {
        if failed.is_empty() {
            return false;
        }
        let bundled = !self.hide_default_ped && !self.only_active && self.visible_bodies() == 0;
        self.preview_rules || failed.iter().any(|&idx| {
            let pin = &items[idx];
            pin.hair_scale().is_some()
                || (bundled && PED_SLOTS.iter().any(|&(slot, _)| {
                    !self.hidden_ped_slots.contains(slot)
                        && !covers_body_part(active, slot, &active.gender)
                        && covers_body_part(pin, slot, &active.gender)
                }))
        })
    }

    // Preview rules resolve tags only among visible items. Preserve the original
    // row map for clipping labels and layer failures after compacting the outfit.
    pub(super) fn selection_job(
        &self,
        items: &[pack::Item],
        index: usize,
        model: PathBuf,
        texture: Option<PathBuf>,
        zoom: f32,
    ) -> impl FnOnce() -> Result<SelectionResult> + Send + 'static + use<> {
        let rows = self.preview_rows();
        // Never reuse a static image for a painted texture or a rule-driven change.
        let makeup = self.makeup_active(&items[index], texture.as_deref());
        let allow_still = self.library.is_none() && !makeup && !self.preview_rules;
        let mut state = Box::new(State {
            base: self.base.clone(),
            preview_rules: self.preview_rules,
            alt: self.alt,
            makeup_target: if makeup { self.makeup_target.clone() } else { None },
            makeup_layers: if makeup { self.makeup_layers.clone() } else { Vec::new() },
            body_textures: self.body_textures.clone(),
            body_choices: self.body_choices.clone(),
            hidden_bodies: self.hidden_bodies.clone(),
            layer_cache: self.layer_cache.clone(),
            shared_maps: self.shared_maps.clone(),
            wire: self.wire,
            flat_maps: self.flat_maps,
            render_mode: self.render_mode,
            lighting: self.lighting.clone(),
            highlight_missing: self.highlight_missing,
            only_active: self.only_active,
            hide_default_ped: self.hide_default_ped,
            hidden_ped_slots: self.hidden_ped_slots.clone(),
            ped_slot_variant: self.ped_slot_variant.clone(),
            skeleton: self.skeleton,
            phase: self.phase,
            root_motion: self.root_motion,
            hair: self.hair,
            heel: self.heel,
            tint: self.tint,
            reduce_clipping: self.reduce_clipping,
            between_garments: self.between_garments,
            detect_clipping: self.detect_clipping,
            garment_focus: self.garment_focus,
            entry: self.entry,
            ..Default::default()
        });
        let mut original = vec![index];
        for idx in rows
            .into_iter()
            .filter(|&idx| idx != index && idx < items.len())
        {
            let local = original.len();
            original.push(idx);
            if self.preview_pins.contains(&idx) {
                state.preview_pins.insert(local);
            } else {
                state.selected.insert(local);
            }
        }
        // Keep only fields used by outfit composition. A pin can refer to a
        // garment with hundreds of texture paths and per-export overrides.
        let visible: Vec<_> = original
            .iter()
            .map(|&idx| {
                let item = &items[idx];
                let texture = item.textures.get(self.preview_variation(items, idx));
                pack::Item {
                    model: item.model.clone(),
                    slot: item.slot.clone(),
                    gender: item.gender.clone(),
                    reserved_drawable: item.reserved_drawable,
                    alternates: if self.preview_rules || idx == index {
                        item.alternates.clone()
                    } else {
                        Vec::new()
                    },
                    tags: item.tags.clone(),
                    textures: texture.cloned().into_iter().collect(),
                    ..Default::default()
                }
            })
            .collect();
        let maps = self.shared_maps.clone();
        let cache = self.layer_cache.clone();
        let (lod, entry) = (self.lod, self.entry);
        move || {
            let tex = texture.as_deref();
            // Check the shared dictionaries once per selection on the worker.
            let library = maps
                .as_deref()
                .and_then(preview::layer_cache::LibraryKey::capture);
            let load = |path: &Path| {
                let decode = || {
                    preview::Preview::load_with_maps(path, tex, lod, entry, zoom, maps.as_deref())
                };
                if lod.is_none() && entry == 0 && (maps.is_none() || library.is_some()) {
                    cache.load_with_library(path, tex, zoom, library.as_ref(), decode)
                } else {
                    decode()
                }
            };
            let mut active = load(&model)?;
            state.library_key = library.clone();
            let view = loop {
                progress::checkpoint()?;
                let mut failed = BTreeSet::new();
                let view = state
                    .finish_scene(
                        &visible,
                        0,
                        (&visible[0], tex),
                        zoom,
                        active,
                        Some(&mut failed),
                        Some(&original),
                    )
                    .map_err(|error| {
                        if let Some(&LayerFailure(local)) = error.downcast_ref::<LayerFailure>() {
                            error.context(LayerFailure(original[local]))
                        } else {
                            error
                        }
                    })?;
                // A missing pin can change the model, hair or default body layers.
                // Failed pins stay excluded, so every retry removes at least one row.
                let rebuild = state.needs_pin_rebuild(&visible, &visible[0], &failed);
                state.failed_pins.extend(failed);
                if !rebuild {
                    break view;
                }
                drop(view);
                if state.preview_rules {
                    state.alt = switched_items(&visible, &state.preview_rows(), 0)?
                        .get(&0)
                        .copied()
                        .unwrap_or_default();
                }
                let item = &visible[0];
                active = load(Path::new(
                    item.alternates
                        .get(state.alt.wrapping_sub(1))
                        .unwrap_or(&item.model),
                ))?;
            };
            Ok(SelectionResult {
                still: if state.failed_pins.is_empty() && allow_still {
                    SelectionStill::capture(&state, &visible, &view)
                } else {
                    None
                },
                view,
                resolved_alt: state.alt,
                skipped: state
                    .failed_pins
                    .into_iter()
                    .map(|idx| original[idx])
                    .collect(),
            })
        }
    }
    pub(super) fn compose(
        &self,
        items: &[pack::Item],
        index: usize,
        i: &pack::Item,
        tex: Option<&Path>,
        zoom: f32,
        failures: Option<&mut BTreeSet<usize>>,
    ) -> Result<preview::Preview> {
        let t = self;
        let model = i.alternates.get(t.alt.wrapping_sub(1)).unwrap_or(&i.model);
        let model = t
            .frames
            .get(t.frame)
            .map_or(Path::new(model), PathBuf::as_path);
        let lod = if t.frames.is_empty() { t.lod } else { None };
        let decode = || {
            preview::Preview::load_with_maps(
                model,
                tex,
                lod,
                t.entry,
                zoom,
                t.shared_maps.as_deref(),
            )
        };
        // Only the default drawable view shares the outfit layer cache key.
        let v = if failures.is_some() && t.default_decode() && t.selection_model(i).is_some() {
            t.layer_cache.load(model, tex, zoom, decode)?
        } else {
            decode()?
        };
        self.finish_scene(items, index, (i, tex), zoom, v, failures, None)
    }
    fn apply_playback(&self, v: &mut preview::Preview) -> Result<()> {
        v.pose_phase = self.phase;
        v.animation_root_motion = self.root_motion;
        v.animation = self
            .library
            .as_ref()
            .and_then(|a| a.clips().get(self.clip))
            .cloned();
        if let (Some(clip), Some(mapping)) = (&v.animation, self.face.choices.get(self.face.index))
        {
            v.animation = Some(v.retarget_facial_clip(clip, mapping)?);
        }
        Ok(())
    }

    pub(super) fn finish_scene(
        &self,
        items: &[pack::Item],
        index: usize,
        (i, tex): (&pack::Item, Option<&Path>),
        zoom: f32,
        mut v: preview::Preview,
        mut failures: Option<&mut BTreeSet<usize>>,
        project_rows: Option<&[usize]>,
    ) -> Result<preview::Preview> {
        let row_number = |local: usize| project_rows.map_or(local, |rows| rows[local]) + 1;
        let t = self;
        if let Some(skin) = tex
            && t.makeup_active(i, tex)
        {
            let pixels = texture::comparison_image(skin, t.entry)?;
            let painted = extras::composite_makeup(pixels, &t.makeup_layers);
            ensure!(
                v.set_texture_entry(t.entry, false, painted),
                "Choose the head diffuse texture entry."
            );
        }
        v.highlight_missing = t.highlight_missing;
        v.only_active = t.only_active;
        v.wireframe = t.wire;
        v.mode = t.render_mode;
        v.lighting = t.lighting.clone();
        v.material_maps_enabled = !t.flat_maps;
        v.show_skeleton = t.skeleton;
        // A head prop drives matching hair regardless of which layer has focus.
        // With multiple hats in a comparison, use the strongest compression.
        let rows = t.preview_rows();
        let marked = rows
            .iter()
            .filter(|&&idx| idx != index && !t.hidden_layers.contains(&idx))
            .filter_map(|&idx| items.get(idx).map(|item| (idx, item)));
        let compression = |slot: &str, gender: &str| {
            if slot != "hair" {
                return 0.;
            }
            if t.hair {
                return 0.5;
            }
            std::iter::once(i)
                .chain(marked.clone().map(|(_, item)| item))
                .filter(|hat| hat.gender.eq_ignore_ascii_case(gender))
                .filter_map(pack::Item::hair_scale)
                .reduce(f32::max)
                .unwrap_or(0.)
        };
        let fit_hair = |layer: &mut preview::Preview, slot: &str, gender: &str| {
            layer.hair_layer = slot == "hair";
            layer.hair_compression = compression(slot, gender);
        };
        let fit_layer = |layer: &mut preview::Preview, item: &pack::Item| {
            layer.apply_prop_anchor(&item.slot);
            layer.skin_surface = matches!(item.slot.as_str(), "head" | "uppr");
            fit_hair(layer, &item.slot, &item.gender);
        };
        fit_layer(&mut v, i);
        if t.tint {
            v.tint = [1., 0.55, 0.7]
        }
        let mut bodies = Vec::new();
        let fit_slot = |slot: &str| {
            matches!(
                slot,
                "uppr" | "lowr" | "jbib" | "accs" | "task" | "feet" | "hand" | "teef"
            )
        };
        let mut garments = vec![fit_slot(&i.slot)];
        let active_model = i.alternates.get(t.alt.wrapping_sub(1)).unwrap_or(&i.model);
        let mut scan_names = vec![format!(
            "#{} · {}",
            row_number(index),
            asset_leaf(active_model)
        )];
        if t.visible_bodies() == 0
            && !t.hide_default_ped
            && !t.only_active
            && !cfg!(test)
            && !i.reserved_drawable
            && let Some(ped_dir) = default_ped_dir(i.gender == "female")
        {
            let models = ped_models(&ped_dir);
            for (slot, _) in PED_SLOTS {
                if t.hidden_ped_slots.contains(slot)
                    || ped_replacement(slot, i, marked.clone().map(|(_, item)| item)).is_some()
                {
                    continue;
                }
                let Some(variants) = models.get(slot) else {
                    continue;
                };
                let chosen = t
                    .ped_slot_variant
                    .get(slot)
                    .copied()
                    .unwrap_or_else(|| default_ped_variant_index(slot, variants))
                    % variants.len();
                let mesh = &variants[chosen];
                let tex = ped_texture(&ped_dir, slot, mesh);
                let decode = || {
                    preview::Preview::load_with_maps(
                        mesh,
                        tex.as_deref(),
                        None,
                        0,
                        zoom,
                        t.shared_maps.as_deref(),
                    )
                };
                let layer = if t.shared_maps.is_some() && t.library_key.is_none() {
                    decode()
                } else {
                    t.layer_cache.load_with_library(
                        mesh,
                        tex.as_deref(),
                        zoom,
                        t.library_key.as_ref(),
                        decode,
                    )
                };
                if let Ok(layer) = layer {
                    let mut layer = layer;
                    // Only the bundled base variants are known here. User
                    // garments and custom body libraries retain their own finish.
                    layer.skin_surface = matches!(slot, "head" | "uppr")
                        || (BUNDLED_PEDS
                            .get()
                            .and_then(Option::as_ref)
                            .is_some_and(|root| ped_dir.starts_with(root))
                            && matches!(
                                mesh.file_name().and_then(|n| n.to_str()),
                                Some("lowr_015_r.ydd" | "feet_005_r.ydd")
                            ));
                    fit_hair(&mut layer, slot, &i.gender);
                    if v.append(layer).is_ok() {
                        bodies.push(fit_slot(slot));
                    }
                }
            }
        }
        for (idx, base) in t.base.iter().enumerate() {
            if t.hidden_bodies.contains(&idx) {
                continue;
            }
            bodies.push(body_slot(base).is_none_or(|(_, slot)| fit_slot(slot)));
            let mut layer = t.body_layer(idx, zoom)?;
            if let Some((gender, slot)) = body_slot(base) {
                layer.skin_surface = matches!(slot, "head" | "uppr");
                fit_hair(&mut layer, slot, if gender.is_empty() { &i.gender } else { gender });
            }
            v.append(layer)?;
        }
        let switched = if t.preview_rules {
            switched_items(items, &rows, index)?
        } else {
            BTreeMap::new()
        };
        scan_names.resize(bodies.len() + 1, String::new());
        for (idx, item) in marked.clone() {
            progress::checkpoint()?;
            if v.layer_limit_reached()
                && let Some(skipped) = failures.as_deref_mut()
                && t.preview_pins.contains(&idx)
            {
                skipped.insert(idx);
                continue;
            }
            let model = Path::new(if let Some(&alt) = switched.get(&idx) {
                &item.alternates[alt - 1]
            } else {
                &item.model
            });
            let texture = item
                .textures
                .get(t.preview_variation(items, idx))
                .map(Path::new);
            let decode = || {
                preview::Preview::load_with_maps(
                    model,
                    texture,
                    None,
                    0,
                    zoom,
                    t.shared_maps.as_deref(),
                )
            };
            let result = if t.shared_maps.is_some() && t.library_key.is_none() {
                decode()
            } else {
                t.layer_cache.load_with_library(
                    model,
                    texture,
                    zoom,
                    t.library_key.as_ref(),
                    decode,
                )
            }
            .and_then(|mut layer| {
                fit_layer(&mut layer, item);
                v.append(layer)
            });
            if let Err(error) = result {
                if let Some(skipped) = failures.as_deref_mut()
                    && t.preview_pins.contains(&idx)
                {
                    skipped.insert(idx);
                    continue;
                }
                return Err(error.context(LayerFailure(idx)));
            }
            garments.push(fit_slot(&item.slot));
            scan_names.push(format!(
                "#{} · {}",
                row_number(idx),
                asset_leaf(&model.to_string_lossy())
            ));
        }
        v.bind_character_layers();
        v.between_garments = t.between_garments;
        v.set_clipping_layers(&bodies, &garments)?;
        v.clipping_names = scan_names;
        v.highlight_intersections = t.detect_clipping;
        if t.reduce_clipping && bodies.iter().any(|&b| b) {
            v.reduce_body_clipping(&bodies, &garments)?;
        }
        if let Some(shoe) = std::iter::once(i)
            .chain(
                marked
                    .filter(|(idx, _)| !failures.as_deref().is_some_and(|set| set.contains(idx)))
                    .map(|(_, item)| item),
            )
            .find(|item| item.slot == "feet" && item.gender == i.gender)
        {
            v.fit_outfit(shoe.heel_height().unwrap_or_default(), t.heel);
        } else if t.heel {
            v.heel_offset = 0.05;
        }
        t.apply_playback(&mut v)?;
        v.focus_garment(t.garment_focus);
        Ok(v)
    }
}
impl Studio {
    pub(super) fn texture_key(
        &mut self,
        event: &KeyDownEvent,
        direction: Option<[f32; 2]>,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let plain = mods == Modifiers::default();
        let shift = mods == Modifiers::shift();
        if shift && matches!(key, "left" | "right") && self.tools.wipe.is_some() {
            return false;
        }
        if (self.tools.painting || self.tools.sampling)
            && (direction.is_some() || key == "space")
            && (plain || shift || mods == Modifiers::alt())
        {
            if self.awaiting_selection_frame || self.frame.is_none() || self.tools.comparing {
                return true;
            }
            let bounds = *self.tools.bounds.lock().unwrap();
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if w < 1. || h < 1. {
                return true;
            }
            let mut cursor = self.tools.brush_cursor.unwrap_or([0.5, 0.5]);
            if let Some([x, y]) = direction {
                let step = if mods.alt { 16. } else { 1. };
                cursor[0] = (cursor[0] + x * step / w).clamp(0., 1.);
                cursor[1] = (cursor[1] + y * step / h).clamp(0., 1.);
            }
            let visible = self.tools.brush_cursor.replace(cursor).is_some();
            let draw = shift && direction.is_some() && self.tools.painting;
            if visible && (draw || (plain && key == "space" && !event.is_held)) {
                let pos = bounds.origin + point(px(cursor[0] * w), px(cursor[1] * h));
                self.paint(pos, draw && event.is_held, cx);
            } else {
                self.tools.stroke_active = false;
            }
            cx.notify();
            return true;
        }
        let action = match key {
            "b" if plain => Tool::Paint,
            "e" if plain => Tool::RestoreBrush,
            "i" if plain => Tool::PickColor,
            "c" if plain => Tool::Color,
            "o" if plain => Tool::Compare,
            "f2" if plain => Tool::Layer(LayerAction::Rename),
            "v" if plain => Tool::Layer(LayerAction::Toggle),
            "pageup" if plain => Tool::Layer(LayerAction::Prev),
            "pagedown" if plain => Tool::Layer(LayerAction::Next),
            "pageup" if shift => Tool::Layer(LayerAction::Up),
            "pagedown" if shift => Tool::Layer(LayerAction::Down),
            "[" if plain => Tool::Layer(LayerAction::Radius(-1)),
            "]" if plain => Tool::Layer(LayerAction::Radius(1)),
            "enter" | "delete" if mods == Modifiers::control() => {
                if self.tools.editor.as_ref().is_none_or(|ed| ed.layers().is_empty()) {
                    self.message = "No layers to apply or discard.".into();
                    cx.notify();
                    return true;
                }
                if key == "enter" { Tool::Apply } else { Tool::Layer(LayerAction::Discard) }
            }
            // Keep library navigation from silently closing an empty editor.
            "up" | "down" | "space" | "delete" if plain || shift => return true,
            _ => return false,
        };
        if !event.is_held || matches!(action, Tool::Layer(LayerAction::Radius(_))) {
            self.act(Action::Tool(action), cx);
            if self.tools.painting || self.tools.sampling {
                self.tools.brush_cursor.get_or_insert([0.5, 0.5]);
            }
        }
        true
    }

    pub fn paint(&mut self, pos: Point<Pixels>, drag: bool, cx: &mut Context<Self>) {
        if self.awaiting_selection_frame || (!self.tools.painting && !self.tools.sampling) {
            return;
        }
        if !drag {
            self.tools.stroke_active = false;
        }
        let size = self.displayed_size();
        let Some(uv) = self.live_point(pos, size) else {
            if self.tools.stroke_active && let Some(ed) = &mut self.tools.editor {
                ed.break_stroke();
            }
            if !drag && self.tools.wipe.is_some() {
                self.orbit = None;
                self.message = "Edit the live garment to the right of the divider.".into();
                cx.notify();
            }
            return;
        };
        let camera = self.frame_camera;
        if let Some(view) = &mut self.view
            && let Some(ed) = &mut self.tools.editor
        {
            let embedded = ed.is_embedded();
            let entry = if embedded {
                self.tools.embedded_entry
            } else {
                self.tools.entry
            };
            if self.tools.sampling {
                if let Some([r, g, b, _]) =
                    view.pick_texture_color(camera, size, uv, entry, embedded)
                {
                    self.tools.brush = Some([r, g, b, 255]);
                    self.tools.sampling = false;
                    self.orbit = None;
                    self.message = format!("Sampled #{r:02X}{g:02X}{b:02X}");
                } else {
                    self.message = "Click the selected texture on the garment.".into();
                }
                cx.notify();
                return;
            }
            let Some(p) = view.pick_viewport_texture_uv(camera, size, uv, entry, embedded) else {
                if !drag && self.tools.brush_cursor.is_some() {
                    self.message = "Move the brush onto the selected texture.".into();
                }
                if self.tools.stroke_active {
                    ed.break_stroke()
                }
                return;
            };
            if self.tools.stroke_active {
                if !ed.extend_stroke(p) {
                    return;
                }
            } else {
                if self.tools.restoring {
                    ed.restore(p, self.tools.brush_size.unwrap_or(12));
                } else {
                    ed.paint(
                        p,
                        self.tools.brush_size.unwrap_or(12),
                        self.tools.brush.unwrap_or(COLORS[0]),
                    );
                }
                self.tools.stroke_active = true;
            }
            self.tools.layer = ed.layers().len().saturating_sub(1);
            let (image, alpha_changed) = ed.live_image();
            view.set_texture_entry_checked(entry, embedded, image, alpha_changed);
            // Present intermediate strokes while coalescing pointer events.
            // Invalidating every in-flight frame would freeze a continuous drag.
            if self.frame.is_some() {
                self.camera_dirty = true;
            } else {
                self.queue_preview();
            }
            cx.notify();
        }
    }
    pub(super) fn save_shader_copy(&mut self, dest: &Path) -> Result<()> {
        let alt = self.tools.alt;
        let item = self
            .p
            .items
            .get_mut(self.index)
            .context("Select a garment")?;
        ensure!(
            !item.reserved_drawable
                && self.tools.frames.is_empty()
                && !self.awaiting_selection_frame,
            "Select an editable garment model first."
        );
        let source = drawable_slot(item, alt)?;
        ensure!(
            self.tools.lod_model.as_ref() == Some(source),
            "Reload the selected model first."
        );
        let view = self.view.as_ref().context("No preview")?;
        let mut material = preview::material::Material::open(Path::new(source))?;
        material.values.clone_from(&view.shine_values);
        let output = dest.to_str().context("Invalid output filename")?.to_owned();
        material.save(dest)?;
        self.edit();
        *drawable_slot(&mut self.p.items[self.index], alt)? = output;
        self.load();
        self.message = "Assigned the edited YDD. Undo to restore the previous model.".into();
        Ok(())
    }
    pub(crate) fn open_outfit(&mut self, path: &Path) -> Result<()> {
        let loaded = outfit::load(path, &self.p.items)?;
        self.open_loaded_outfit(loaded)
    }

    pub(crate) fn open_available_outfit(&mut self, path: &Path) -> Result<Vec<String>> {
        let (loaded, warnings) = outfit::load_available(path, &self.p.items)?;
        self.open_loaded_outfit(loaded)?;
        Ok(warnings)
    }

    fn open_loaded_outfit(&mut self, loaded: outfit::Loaded) -> Result<()> {
        loaded.validate_inactive_bodies()?;
        // Keep the existing editor and its extraction directory alive until
        // the replacement has decoded with the current animation and maps.
        let mut next = Box::new(State {
            library: self.tools.library.clone(),
            run_female: self.tools.run_female,
            motion_source: self.tools.motion_source.clone(),
            face: self.tools.face.clone(),
            shared_maps: self.tools.shared_maps.clone(),
            makeup_layers: self.tools.makeup_layers.clone(),
            makeup_target: self.tools.makeup_target.clone(),
            phase: self.tools.phase,
            root_motion: self.tools.root_motion,
            clip: self.tools.clip,
            ..Default::default()
        });
        let items = &self.p.items;
        let (index, texture, camera, _) = next.apply_outfit(
            outfit::Loaded {
                scene: loaded.scene.clone(),
                assets: None,
            },
            items,
        );
        next.sync_switches(items, index, self.draft_revision);
        let item = &items[index];
        next.sync_asset(item, texture);
        let result = next.compose(
            items,
            index,
            item,
            item.textures.get(texture).map(Path::new),
            camera[2],
            None,
        );
        let view = result.context("Cannot display the selected outfit")?;
        drop(next);
        self.floor = loaded.scene.appearance.floor;
        self.pinned_floor = loaded.scene.appearance.pinned_floor;
        self.clearance_mm = None;
        (self.index, self.texture, self.camera, self.pan) = self.tools.apply_outfit(loaded, items);
        self.install_preview(false, Some(view));
        Ok(())
    }

    #[cfg(windows)]
    pub(super) fn refresh_changed_sources(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self.tools.check_job.is_some()
            || self.tools.error_count.is_none()
            || !self.tools.check_watch.changed()
        {
            return;
        }
        // A changed or restored source can invalidate successful and failed tiles.
        self.thumbnail_epoch = std::time::Instant::now();
        let page = self.tools.check_page;
        self.tools.clear_check_results();
        self.tools.check_page = page;
        self.run_check(cx, false, true);
    }

    pub(super) fn start_check(&mut self, cx: &mut Context<Self>, from_disk: bool) {
        self.run_check(cx, from_disk, false);
    }

    pub(super) fn tabs_changed(&mut self) {
        // The worker belongs to the previous set of documents. Preserve the
        // file watchers on completed checks, but discard outdated tab warnings.
        self.tools.cancel_check();
        if !self.p.items.is_empty() {
            let page = self.tools.check_page;
            self.tools.clear_check_results();
            self.tools.check_page = page;
            self.tools.refresh_tabs = true;
        }
    }

    pub(super) fn refresh_tab_checks(&mut self, cx: &mut Context<Self>) {
        if !self.busy && std::mem::take(&mut self.tools.refresh_tabs) && !self.p.items.is_empty() {
            self.run_check(cx, false, true);
        }
    }

    fn run_check(&mut self, cx: &mut Context<Self>, from_disk: bool, automatic: bool) {
        self.tools.refresh_tabs = false;
        if from_disk {
            self.tools.cancel_check();
        }
        if self.tools.check_job.is_some() {
            cx.notify();
            return;
        }
        let started = std::time::Instant::now();
        let job = Arc::new(progress::Cancellation::default());
        self.tools.check_job = Some(job.clone());
        const DROP_THRESHOLD: usize = 2048;
        let count = self.p.items.len();
        let retain = retain_check_items(&self.p.items);
        // Always snapshot project settings and revalidate files on disk.
        let mut project = check_settings(&mut self.p);
        let resource = self.path.as_deref().and_then(Path::file_stem)
            .unwrap_or_default().to_string_lossy().into_owned();
        let mut peers = Vec::new();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let Some(path) = &tab.path else { continue };
            if tab.p.addon != project.addon || tab.p.items.is_empty() {
                continue;
            }
            let cache = &mut tab.tools.tab_inventory;
            if !cache.as_ref().is_some_and(|v| v.matches(path, tab.draft_revision)) {
                *cache = Some(tab_conflicts::Inventory::new(path, tab.draft_revision));
            }
            let inventory = cache.as_ref().unwrap().clone();
            let snapshot = (!inventory.ready()).then(|| check_settings(&mut tab.p));
            peers.push((index, inventory, snapshot, tab.p.items.len()));
        }
        project.items = std::mem::take(&mut self.tools.check_items);
        let mut unchanged = project.items.len() == count;
        let last_check = self.tools.last_check.take();
        if project.items.len() > count {
            let unused = project.items.split_off(count);
            cx.background_spawn(async move { drop(unused) }).detach();
        }
        project.items.reserve(count - project.items.len());
        let mut watch = std::mem::take(&mut self.tools.check_watch);
        let previous_assets = self.tools.known_assets.clone();
        let revision = self.draft_revision;
        let token = job.as_ref().clone();
        cx.spawn(async move |this, cx| {
            let mut next = 0;
            while next < count {
                let copied = this.update(cx, |s, _| {
                    if !s
                        .tools
                        .check_job
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &job))
                    {
                        return false;
                    }
                    if s.draft_revision != revision || s.p.items.len() != count {
                        s.tools.cancel_check();
                        return false;
                    }
                    next = copy_check_slice(
                        &s.p.items,
                        &mut project.items,
                        next,
                        std::time::Duration::from_millis(3),
                        &mut unchanged,
                    );
                    true
                });
                if !matches!(copied, Ok(true)) {
                    cx.background_spawn(async move { drop((project, watch, previous_assets)) }).detach();
                    return;
                }
                if next < count {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(1))
                        .await;
                }
            }
            // Warm checks only clone the shared inventory handles. Copy cold
            // peers in slices, then release each snapshot on the worker.
            let mut inventories = Vec::with_capacity(peers.len());
            for (index, inventory, snapshot, rows) in peers {
                if let Some(mut other) = snapshot {
                    let mut copied = 0;
                    while copied < rows {
                        let current = this.update(cx, |s, _| {
                            if !s.tools.check_job.as_ref().is_some_and(|active| Arc::ptr_eq(active, &job)) {
                                return false;
                            }
                            let tab = &s.tabs[index];
                            copied = copy_check_slice(
                                &tab.p.items, &mut other.items, copied,
                                std::time::Duration::from_millis(3), &mut false,
                            );
                            true
                        });
                        if !matches!(current, Ok(true)) {
                            cx.background_spawn(async move { drop((project, other, watch, previous_assets)) }).detach();
                            return;
                        }
                        if copied < rows {
                            cx.background_executor().timer(std::time::Duration::from_millis(1)).await;
                        }
                    }
                    let pending = inventory.clone();
                    let cancel = token.clone();
                    let prepared = cx.background_spawn(async move {
                        progress::with_cancellation(Some(cancel), || pending.prepare(&other))
                    }).await;
                    if prepared.is_err() {
                        cx.background_spawn(async move { drop((project, watch, previous_assets)) }).detach();
                        return;
                    }
                }
                inventories.push(inventory);
            }
            let task = cx.background_spawn(async move {
                // Restore the pool thread's previous token on success, cancellation or panic.
                std::panic::catch_unwind(move || {
                    progress::with_cancellation(Some(token), || {
                        // The retained rows were compared field by field during the UI
                        // snapshot. Match settings separately and never reuse a scan
                        // for files outside the YDD/YTD directory watches.
                        let settings = (retain && !from_disk && project.makeup.is_empty()
                            && project.tattoos.is_empty() && project.zone_meshes.is_empty()
                            && project.items.iter().all(|i| i.physics.is_none()
                                && i.first_person_mask.is_none() && i.texture_gaps.is_empty())
                            && crate::snapshot::current().is_none())
                            .then(|| serde_json::to_vec(&check_settings(&mut project)).ok())
                            .flatten().filter(|bytes| bytes.len() <= 1 << 20);
                        let mut results = if from_disk {
                            watch = Default::default();
                            #[cfg(windows)]
                            watch.start(&project.items, project.check_limits())?;
                            CheckResults::scan(&project, None, Some(&previous_assets))?
                        } else if unchanged
                            && let Some((key, cached)) = last_check
                            && settings.as_ref() == Some(&key)
                            && cached.known_assets.as_ref().is_some_and(|old| Arc::ptr_eq(old, &previous_assets))
                            && watch.confirm_unchanged()
                        {
                            let _hit = crate::profile::span("watch.project_hit");
                            cached
                        } else {
                            CheckResults::scan(&project, Some(&mut watch), Some(&previous_assets))?
                        };
                        // Peer conflicts change independently of this tab.
                        let saved = settings.filter(|_| watch.complete
                            && results.findings.len() <= 16_384
                            && results.findings.iter().map(|f| f.asset.len() + f.detail.len()).sum::<usize>() <= 4 << 20)
                            .map(|key| (key, results.clone()));
                        results.findings.extend(tab_conflicts::compare(&project, &resource, inventories));
                        progress::checkpoint()?;
                        Ok((
                            results,
                            if retain { project.items } else { Vec::new() },
                            watch, saved,
                        ))
                    })
                })
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Project check failed")))
            });
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if !s
                    .tools
                    .check_job
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &job))
                {
                    cx.background_spawn(async move { drop(result) }).detach();
                    return;
                }
                s.tools.check_job = None;
                if s.draft_revision != revision {
                    s.tools.clear_check_results();
                    cx.background_spawn(async move { drop(result) }).detach();
                } else {
                    match result {
                        Ok((results, items, watch, saved)) => {
                            s.tools.last_check = saved;
                            s.tools.check_watch = watch;
                            s.tools.check_items = items;
                            let previous = std::mem::take(&mut s.tools.findings);
                            if previous.len() > DROP_THRESHOLD {
                                cx.background_spawn(async move { drop(previous) }).detach();
                            }
                            let page = s.tools.check_page;
                            if s.tools.known_assets.len() > DROP_THRESHOLD {
                                let old = std::mem::take(&mut s.tools.known_assets);
                                cx.background_spawn(async move { drop(old) }).detach();
                            }
                            s.tools.apply_checks(results);
                            if automatic {
                                s.tools.check_page = page;
                            }
                            s.finish_check(!automatic);
                            // Include snapshot, queue time and UI publication,
                            // not just the validation worker's elapsed time.
                            s.tools.check_time = started.elapsed();
                        }
                        Err(err) => {
                            s.tools.clear_check_results();
                            s.message = format!("Check failed: {err:#}");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_check(&mut self, announce: bool) {
        let t = &mut self.tools;
        if !announce || t.page != 2 {
            return;
        }
        let total = t.findings.len() + t.warnings.len();
        let errors = t.error_count.unwrap_or_default();
        self.message = if total == 0 {
            "Checks passed. Choose Build pack to export.".into()
        } else {
            format!(
                "{errors} blocking · {} to review. F8 opens the first issue.",
                total - errors
            )
        };
    }

    pub(super) fn clip_detail(&self, action: Action) -> Option<String> {
        let (source, clip) = match action {
            Action::Tool(Tool::ClipStep(delta)) => {
                let index = self.tools.clip.checked_add_signed(delta as isize)?;
                ("Loaded", self.tools.library.as_ref()?.clips().get(index)?)
            }
            Action::Tool(Tool::LoadMotion(name)) => {
                let female = self.p.items.get(self.index)?.gender == "female";
                let (library, _) =
                    preview::animation::AnimationLibrary::bundled_library(female).ok()?;
                (
                    if female { "Female" } else { "Male" },
                    library.clips().iter().find(|clip| clip.name() == name)?,
                )
            }
            _ => return None,
        };
        Some(format!("{source} · {:.2} s", clip.duration()))
    }

    pub(super) fn preset_commands(&self, filter: &str) -> Vec<(&str, Action)> {
        motion_slots::search(&self.tools.motion_presets, filter)
            .into_iter()
            .map(|(label, i)| (label, Action::Tool(Tool::RecallMotionPreset(i))))
            .collect()
    }

    pub(super) fn clip_commands(&self, filter: &str) -> Vec<(&str, Action)> {
        let t = &self.tools;
        let custom = t.library.as_ref().filter(|library| {
            t.run_female.is_none()
                && library
                    .clips()
                    .get(t.clip)
                    .is_some_and(|clip| clip.fitting_pose().is_none())
        });
        let mut entries: Vec<_> = if let Some(library) = custom {
            library
                .clips()
                .iter()
                .enumerate()
                .map(|(i, clip)| {
                    (
                        clip.name(),
                        Action::Tool(Tool::ClipStep(i as i32 - t.clip as i32)),
                    )
                })
                .collect()
        } else {
            let Some(item) = self.p.items.get(self.index) else {
                return Vec::new();
            };
            let Ok((library, _)) =
                preview::animation::AnimationLibrary::bundled_library(item.gender == "female")
            else {
                return Vec::new();
            };
            library
                .clips()
                .iter()
                .map(|clip| (clip.name(), Action::Tool(Tool::LoadMotion(clip.name()))))
                .collect()
        };
        let query = filter.trim().to_ascii_lowercase().replace(' ', "_");
        if !query.is_empty() {
            entries.retain(|(name, _)| {
                let name = name.to_ascii_lowercase();
                query.split('_').all(|word| name.contains(word))
            });
        }
        entries.sort_by_cached_key(|(name, _)| {
            let name = name.to_ascii_lowercase();
            (name != query, !name.starts_with(&query), name)
        });
        entries
    }

    fn run_tool(&mut self, action: Tool) -> Result<()> {
        self.run_tool_with_review(action, None)
    }

    pub(super) fn finish_batch_review(&mut self, apply: bool) -> Result<()> {
        let Some(review) = self.batch_review.take() else {
            return Ok(());
        };
        if !apply {
            return Ok(());
        }
        match &review.content {
            crate::batch_review::BatchContent::Tool(tool, _) => self.run_tool_with_review(*tool, Some(&review)),
            crate::batch_review::BatchContent::Folder(_) => self.apply_folder_review(&review),
        }
    }

    fn run_tool_with_review(
        &mut self,
        action: Tool,
        approved: Option<&crate::batch_review::BatchReview>,
    ) -> Result<()> {
        use Tool::*;
        // Rebuild the proposal on Apply. A changed proposal needs a fresh
        // decision, including changes on pages the user hasn't visited.
        let mut confirm_batch = |title: &'static str,
                                 summary: String,
                                 rows: Vec<String>,
                                 inputs: &BTreeMap<String, String>| {
            if approved.is_some_and(|review| {
                review.title == title
                    && review.summary == summary
                    && matches!(&review.content, crate::batch_review::BatchContent::Tool(_, prior) if *prior == rows)
                    && &review.inputs == inputs
            }) {
                return true;
            }
            self.batch_review = Some(Box::new(crate::batch_review::BatchReview {
                title,
                summary,
                content: crate::batch_review::BatchContent::Tool(action, rows),
                inputs: inputs.clone(),
                refreshed: approved.is_some(),
                page: 0,
            }));
            false
        };
        if self.awaiting_selection_frame
            && (matches!(action, Pin | PinScene)
                || (matches!(action, SideBySide | Wipe) && self.tools.pinned.is_none()))
        {
            anyhow::bail!("Wait for the selected garment to appear before pinning.");
        }
        let t = &mut self.tools;
        let dialog = FileDialog::new();
        if !matches!(action, RenameEmbedded) {
            t.embedded_draft = None;
        }
        if !matches!(action, CollectionName(_)) {
            t.collection_draft = None;
        }
        if !matches!(action, LoadOrder) {
            t.order_draft = None;
        }
        if !matches!(action, SizeKey(_)) {
            t.size_draft = None;
        }
        match action {
            MarkMatches if t.reviewing_duplicates() => {
                let rows = self.filtered_rows().unwrap_or_default();
                self.tools.selected.extend(rows.iter().copied());
                self.message = format!("Marked {} visible garments in this comparison.", rows.len());
                return Ok(());
            }
            MarkMatches if t.marked_rows.is_some() => {
                self.message = "All visible garments are already marked.".into();
                return Ok(());
            }
            MarkMatches | MarkOversized(_) | MarkMapLimits | MarkBlocking | MarkOverflow
            | MatchingModels => {
                let (marked, message) = if matches!(action, MatchingModels) {
                    let (marked, skipped) = audit::matching_models(&self.p.items, self.index)?;
                    ensure!(
                        marked.len() > 1,
                        "No other matching models. {skipped} unreadable. Marks unchanged."
                    );
                    crate::progress::begin_commit()?;
                    let message = format!(
                        "{} matching models including this one. {skipped} unreadable. Compare textures before merging.",
                        marked.len()
                    );
                    (marked, message)
                } else if matches!(action, MarkBlocking) {
                    let marked: BTreeSet<_> = t
                        .findings
                        .iter()
                        .filter(|f| f.fatal && f.linked_to(&self.p.items))
                        .map(|f| f.item)
                        .collect();
                    ensure!(
                        !marked.is_empty(),
                        "No blocking garment issues. Marks unchanged."
                    );
                    let summary = format!("{} garments with blocking issues marked.", marked.len());
                    (marked, summary)
                } else if matches!(action, MarkOverflow) {
                    let marked = overflow_rows(&self.p.items);
                    ensure!(
                        !marked.is_empty(),
                        "No garments exceed 26 textures. Marks unchanged."
                    );
                    let summary = format!(
                        "{} garments with more than 26 textures marked.",
                        marked.len()
                    );
                    (marked, summary)
                } else if matches!(action, MarkMapLimits) {
                    let (marked, skipped) = texture::oversized_maps(&self.p)?;
                    let summary = format!(
                        "{} garments over map limits · {skipped} unreadable",
                        marked.len()
                    );
                    if marked.is_empty() {
                        self.message = format!("{summary}. Marks unchanged.");
                        return Ok(());
                    }
                    (marked, summary)
                } else if let MarkOversized(embedded) = action {
                    let limit = self.p.texture_limit.unwrap_or(1024);
                    let (marked, skipped) = texture::oversized(&self.p.items, embedded, limit)?;
                    let kind = if embedded { "YDD" } else { "YTD" };
                    let summary = format!(
                        "{} garments over {limit} px ({kind}) · {skipped} unreadable",
                        marked.len()
                    );
                    if marked.is_empty() {
                        self.message = format!("{summary}. Marks unchanged.");
                        return Ok(());
                    }
                    (marked, summary)
                } else {
                    let marked: BTreeSet<_> = match self.filtered_rows() {
                        Some(rows) => rows.iter().copied().collect(),
                        None => (0..self.p.items.len()).collect(),
                    };
                    ensure!(!marked.is_empty(), "No garments match the filter.");
                    let summary = format!(
                        "{} garments marked. Preview shows the active garment.",
                        marked.len()
                    );
                    (marked, summary)
                };
                let t = &mut self.tools;
                t.marked_rows = None;
                t.selected = marked;
                t.variations.retain(|i, _| t.selected.contains(i));
                t.bulk_only = true;
                t.preview_rules = false;
                t.alt = 0;
                self.message = message;
                if matches!(action, MatchingModels) {
                    self.tools.page = 5;
                    self.tools.folded.remove("Duplicate review");
                    self.expanded = false;
                }
                if matches!(
                    action,
                    MarkBlocking | MarkOverflow | MatchingModels | MarkMapLimits
                ) {
                    self.review_marks();
                }
                self.load();
                return Ok(());
            }
            ResourceReport => {
                let Some(path) = FileDialog::new()
                    .add_filter("Resource report", &["json"])
                    .set_file_name("resource-report.json")
                    .save_file()
                else {
                    return Ok(());
                };
                let projects = std::iter::once(&*self)
                    .chain(self.tabs.iter())
                    .filter_map(|tab| {
                        Some(resource_report::ProjectInput {
                            path: tab.path.as_deref()?,
                            project: &tab.p,
                        })
                    })
                    .collect::<Vec<_>>();
                self.message = resource_report::write(&path, &projects)?;
                return Ok(());
            }
            BatchMask(mode) => {
                ensure!(self.p.addon, "Choose an add-on project");
                let changes = mode.changes(
                    &self.p.items,
                    &t.selected,
                    (mode != pack::MaskEdit::Clear).then_some(self.index),
                )?;
                let count = changes.len();
                if count > 0 {
                    self.edit();
                    for (idx, mask) in changes {
                        self.p.items[idx].first_person_mask = mask;
                    }
                    self.load();
                }
                self.message = format!("Updated {count} first-person masks");
                return Ok(());
            }
            EditEquip(put_on) => {
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?;
                ensure!(
                    self.p.addon && item.supports_equip_effects() && !item.reserved_drawable,
                    "Choose an add-on hat, glasses, mask, legs or undershirt"
                );
                let mut pair = item.equip_effects.as_deref().cloned().unwrap_or_default();
                let effect = if put_on {
                    pair.put_on.take()
                } else {
                    pair.take_off.take()
                };
                let values = effect
                    .map(|e| {
                        [
                            e.name,
                            e.intensity.to_string(),
                            e.duration.to_string(),
                            e.delay.to_string(),
                        ]
                    })
                    .unwrap_or_else(|| [String::new(), "1".into(), "0.4".into(), "0".into()]);
                t.page = 1;
                t.outfit_section = 3;
                t.equip_edit = Some((self.index, put_on, values, 0));
                return Ok(());
            }
            ApplyEquip | ClearEquip => {
                let (idx, put_on, values, _) =
                    t.equip_edit.as_ref().context("Choose an effect first")?;
                ensure!(
                    *idx == self.index,
                    "Garment changed. Choose an effect again."
                );
                let item = &self.p.items[*idx];
                let mut effects = item.equip_effects.as_deref().cloned().unwrap_or_default();
                if !item.equip_blink {
                    effects.put_on = None;
                    effects.take_off = None;
                }
                let target = if *put_on {
                    &mut effects.put_on
                } else {
                    &mut effects.take_off
                };
                *target = if matches!(action, ClearEquip) {
                    None
                } else {
                    Some(pack::EquipEffect {
                        name: values[0].trim().to_owned(),
                        intensity: values[1]
                            .parse()
                            .context("Enter intensity between 0 and 1")?,
                        duration: values[2].parse().context("Enter a duration in seconds")?,
                        delay: values[3].parse().context("Enter a delay in seconds")?,
                    })
                };
                let enabled = effects.put_on.is_some() || effects.take_off.is_some();
                if enabled {
                    effects.validate()?;
                }
                t.equip_edit = None;
                self.edit();
                let item = &mut self.p.items[self.index];
                item.equip_blink = enabled;
                item.equip_effects = (enabled && effects != pack::EquipEffects::default())
                    .then(|| Box::new(effects));
                self.message = "Equip effects updated".into();
                return Ok(());
            }
            EquipBlink => {
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                ensure!(
                    item.supports_equip_effects() && !item.reserved_drawable,
                    "Choose a hat, glasses, mask, legs or undershirt."
                );
                let next = !item.equip_blink;
                self.edit();
                self.p.items[self.index].equip_blink = next;
                self.p.items[self.index].equip_effects = None;
                self.tools.equip_edit = None;
                return Ok(());
            }
            MaskList => {
                t.mask_list = !t.mask_list;
                return Ok(());
            }
            MaskPreset(_) | MaskName | MaskImport | MaskClear | MaskOffset(_, _) => {
                let mut item = self.p.items[self.index].clone();
                let previous = item.first_person_mask.as_ref();
                let offset = previous.map_or([0.; 3], |m| m.offset);
                let value = match action {
                    MaskPreset(model) => {
                        t.mask_list = false;
                        t.mask_name = None;
                        Some(pack::FirstPersonMask {
                            model: model.into(),
                            offset,
                            custom: None,
                        })
                    }
                    MaskName => {
                        let Some(model) = t.mask_name.take() else {
                            t.mask_name =
                                Some(previous.map_or_else(String::new, |m| m.model.clone()));
                            return Ok(());
                        };
                        Some(pack::FirstPersonMask {
                            model,
                            offset,
                            custom: None,
                        })
                    }
                    MaskImport => {
                        let Some(files) = dialog
                            .set_title("Select one matching YDR and YTYP, plus an optional YTD")
                            .add_filter("Mask assets", &["ydr", "ytyp", "ytd"])
                            .pick_files()
                        else {
                            return Ok(());
                        };
                        let find = |ext: &str| -> Result<Option<String>> {
                            let mut matched = files.iter().filter(|f| {
                                f.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
                            });
                            let path = matched.next();
                            ensure!(matched.next().is_none(), "Select only one .{ext} file");
                            path.map(|p| {
                                p.to_str()
                                    .map(str::to_owned)
                                    .context("Invalid mask asset path")
                            })
                            .transpose()
                        };
                        let drawable = find("ydr")?.context("Include a YDR file")?;
                        let model = Path::new(&drawable)
                            .file_stem()
                            .and_then(|n| n.to_str())
                            .context("Name the drawable after its archetype")?
                            .to_owned();
                        Some(pack::FirstPersonMask {
                            model,
                            offset,
                            custom: Some(pack::FirstPersonMaskAssets {
                                drawable,
                                archetypes: find("ytyp")?.context("Include a YTYP file")?,
                                texture: find("ytd")?,
                            }),
                        })
                    }
                    MaskOffset(axis, amount) => {
                        let mut mask = previous
                            .context("Assign a first-person mask first")?
                            .clone();
                        mask.offset[axis] = (mask.offset[axis] + amount).clamp(-5., 5.);
                        Some(mask)
                    }
                    _ => None,
                };
                if matches!(action, MaskImport)
                    && let Some(mask) = &value
                {
                    mask.check_assets(|_| {})?;
                }
                item.set_first_person_mask(value)?;
                self.edit();
                self.p.items[self.index] = item;
                self.message = "Updated first-person mask. Check positioning in game.".into();
                return Ok(());
            }
            CollectionName(target) => {
                use CollectionTarget::*;
                ensure!(self.p.addon, "Collections require an add-on project");
                let current = match target {
                    Shared => self.p.collection_name.as_str(),
                    Female => self.p.female_collection_name.as_str(),
                    Current => self
                        .p
                        .items
                        .get(self.index)
                        .context("Select a garment")?
                        .collection
                        .as_str(),
                    Marked => {
                        ensure!(!t.selected.is_empty(), "Mark garments first.");
                        ""
                    }
                };
                let Some((_, draft)) = t
                    .collection_draft
                    .as_ref()
                    .filter(|(kind, _)| *kind == target)
                else {
                    t.collection_draft = Some((target, current.to_owned()));
                    self.message =
                        "Collection name · Enter to apply · Empty resets · Esc cancels".into();
                    return Ok(());
                };
                if !draft.is_empty() {
                    pack::validate_name(draft)?;
                }
                let value = draft.to_ascii_lowercase();
                t.collection_draft = None;
                if matches!(target, Current | Marked) {
                    let rows = if target == Current {
                        [self.index].into()
                    } else {
                        t.selected.clone()
                    };
                    let (items, count) =
                        bulk::edit_selected(&self.p.items, &rows, bulk::Operation::Collection, &value)?;
                    if count > 0 {
                        self.edit();
                        for (&idx, item) in rows.iter().zip(items) {
                            self.p.items[idx] = item;
                        }
                    }
                    self.message = format!("Updated collection for {count} garments.");
                } else {
                    if current != value {
                        self.edit();
                        if target == Female {
                            self.p.female_collection_name = value;
                        } else {
                            self.p.collection_name = value;
                        }
                    }
                    self.message = "Collection settings applied.".into();
                }
                return Ok(());
            }
            LoadOrder => {
                let Some(input) = t.order_draft.as_ref() else {
                    t.order_draft = Some(String::new());
                    return Ok(());
                };
                let order = if input.is_empty() {
                    None
                } else {
                    Some(
                        input
                            .parse::<u32>()
                            .context("Enter a whole number up to 4294967295")?,
                    )
                };
                t.order_draft = None;
                if self.p.single_player_order != order {
                    self.edit();
                    self.p.single_player_order = order;
                }
                self.message = format!("Single-player load order {}", order.unwrap_or(100));
                return Ok(());
            }
            CopyLens(clear) => {
                let mut item = self.p.items[self.index].clone();
                let value = if clear {
                    None
                } else {
                    ensure!(
                        self.p.addon,
                        "First-person effects require an add-on project"
                    );
                    let effect = self.p.items[self.index]
                        .first_person_timecycle(self.texture)?
                        .context("Choose an effect first")?;
                    Some((effect.name, effect.intensity))
                };
                let count = item.apply_lens(None, value)?;
                if count > 0 {
                    self.edit();
                    self.p.items[self.index] = item;
                }
                self.message = format!("Updated {count} first-person effects.");
                return Ok(());
            }
            CustomCycle | Timecycle(_, _) => {
                let mut item = self.p.items[self.index].clone();
                let old = item.first_person_timecycle(self.texture)?;
                let intensity = old.map_or(0.3, |v| v.intensity);
                let value = match action {
                    CustomCycle => {
                        let Some(name) = t.cycle_name.take() else {
                            t.cycle_name = Some(old.map_or(String::new(), |v| v.name.into()));
                            return Ok(());
                        };
                        Some((name, intensity))
                    }
                    Timecycle(Some(name), _) => Some((name.to_owned(), intensity)),
                    Timecycle(None, 0) => None,
                    Timecycle(None, delta) => Some((
                        old.context("Choose a modifier first")?.name.to_owned(),
                        ((intensity * 10.).round() + delta as f32).clamp(1., 10.) / 10.,
                    )),
                    _ => unreachable!(),
                };
                item.set_first_person_timecycle(
                    self.texture,
                    value.as_ref().map(|(name, i)| (name.as_str(), *i)),
                )?;
                self.edit();
                self.p.items[self.index] = item;
                self.message =
                    "First-person effect updated for this variation. Check the effect in-game."
                        .into();
                return Ok(());
            }
            Conditional(enabled) => {
                let mut marked = t.selected.iter().copied().filter(|&i| i != self.index);
                let trigger = marked.next().context(
                    "Mark a trigger garment, then select the garment that should switch.",
                )?;
                ensure!(
                    marked.next().is_none(),
                    "Mark only one other garment as a trigger."
                );
                let mut items = self.p.items.clone();
                let alt = u8::try_from(t.alt.max(1))?;
                pack::set_conditional_switch(&mut items, trigger, self.index, alt, enabled)?;
                self.edit();
                self.p.items = items;
                if self.tools.preview_rules {
                    self.load();
                }
                self.message = if enabled {
                    format!("Alternate {alt} will activate with the marked garment.")
                } else {
                    "Removed conditional switch.".into()
                };
                return Ok(());
            }
            TattooBadge => {
                t.tattoo.badge = !t.tattoo.badge;
                if t.tattoo.badge {
                    t.tattoo.shop = false;
                    t.tattoo.configs_only = false;
                }
                return Ok(());
            }
            TattooTint => {
                t.tattoo.uses_tint_color = !t.tattoo.uses_tint_color;
                return Ok(());
            }
            TattooOutput(output) => {
                self.edit();
                let enabled = &mut self.p.tattoo_outputs.0;
                if !enabled.remove(&output) {
                    enabled.insert(output);
                }
                return Ok(());
            }
            DesignOutput(choice) => {
                if let Some(format) = choice {
                    ensure!(
                        self.p.tattoo_outputs.0.contains(&format),
                        "Enable this format in Project files first."
                    );
                    let formats = t
                        .tattoo
                        .companion_formats
                        .get_or_insert_with(|| self.p.tattoo_outputs.clone());
                    if !formats.0.remove(&format) {
                        formats.0.insert(format);
                    }
                } else {
                    t.tattoo.companion_formats = None;
                }
                self.message = "Use Add or Update to save this design's files.".into();
                return Ok(());
            }
            TattooGroup => {
                t.tattoo_group = Some(t.tattoo.update_group.clone().unwrap_or_default());
                return Ok(());
            }
            TattooGroupApply | TattooGroupReset | TattooGroupCancel => {
                let Some(value) = t.tattoo_group.take() else {
                    return Ok(());
                };
                if !matches!(action, TattooGroupCancel) {
                    t.tattoo.update_group =
                        (matches!(action, TattooGroupApply) && !value.is_empty()).then_some(value);
                }
                return Ok(());
            }
            TattooMatch(facing) => {
                let mut designs = self.p.tattoos.clone();
                let count = tattoo::apply_matching(&mut designs, &t.tattoo, facing);
                if count == 0 {
                    self.message = "No matching tattoos with an unset value.".into();
                } else {
                    self.edit();
                    self.p.tattoos = designs;
                    self.message = format!("Filled {count} matching tattoos. Ctrl+Z to undo.");
                }
                return Ok(());
            }
            TattooFacing => {
                t.tattoo.cycle_facing();
                return Ok(());
            }
            TattooShop => {
                t.tattoo.configs_only = false;
                t.tattoo.shop = !t.tattoo.shop;
                return Ok(());
            }
            TattooConfigsOnly => {
                t.tattoo.shop = false;
                t.tattoo.configs_only = !t.tattoo.configs_only;
                return Ok(());
            }
            TattooCost(delta) => {
                t.tattoo.cost = t.tattoo.cost.saturating_add_signed(delta).min(999999);
                return Ok(());
            }
            TattooDetails(i) => return self.show_tattoo_details(i),
            TattooPick(i) => {
                let design = self.p.tattoos.get(i).context("Select an existing tattoo")?;
                let template = PathBuf::from(&design.template);
                let names = texture::TextureEditor::entries(&template)?;
                ensure!(
                    design.entry < names.len(),
                    "The saved template entry is missing."
                );
                t.placement.load_png(Path::new(&design.png))?;
                t.template = Some((template, names, design.entry));
                t.tattoo = design.spec.clone();
                t.placement.draw(&t.tattoo);
                self.message = format!(
                    "Editing {}. Use Update to save placement.",
                    design.spec.name
                );
                return Ok(());
            }
            TattooRemove(i) | TattooUpdate(i) => {
                let mut design = self
                    .p
                    .tattoos
                    .get(i)
                    .context("Select an existing tattoo")?
                    .clone();
                if matches!(action, TattooUpdate(_)) {
                    ensure!(
                        t.tattoo.identity() == design.spec.identity(),
                        "Select this tattoo before updating it."
                    );
                    design = t.tattoo_design(Path::new(&design.png), t.tattoo.clone())?;
                    let generated = design.prepare_template()?;
                    tattoo::validate(&design)?;
                    self.generated_variations.extend(generated);
                    self.edit();
                    self.p.tattoos[i] = design;
                    self.message = format!("Updated {}. Ctrl+S saves the project.", self.p.tattoos[i].spec.name);
                } else {
                    self.edit();
                    self.p.tattoos.remove(i);
                    self.message = format!("Removed {}. Ctrl+Z to undo.", design.spec.name);
                }
                return Ok(());
            }
            TattooClear => {
                let mut files = self.p.zone_meshes.clone();
                files.retain(|m| m.female != t.tattoo.female || m.zone != t.tattoo.zone);
                if files.len() == self.p.zone_meshes.len() {
                    return Ok(());
                }
                if let Err(e) = t
                    .placement
                    .load_with_defaults(&files, default_freemode_zone_meshes())
                {
                    t.placement.load_set(&[])?;
                    self.message = format!("Remaining meshes could not load. Using UV view. {e}");
                }
                t.placement.draw(&t.tattoo);
                self.edit();
                self.p.zone_meshes = files;
                return Ok(());
            }
            TattooBody | TattooMesh => {
                let files = if matches!(action, TattooBody) {
                    let Some(folder) = dialog
                        .set_title("Choose body set with male or female folders")
                        .pick_folder()
                    else {
                        return Ok(());
                    };
                    placement::read_set(&folder)?
                } else {
                    let Some(path) = dialog.add_filter("Zone model", &["obj", "ydd"]).pick_file()
                    else {
                        return Ok(());
                    };
                    vec![placement::ZoneMesh {
                        female: t.tattoo.female,
                        zone: t.tattoo.zone,
                        path: path.to_string_lossy().into_owned(),
                    }]
                };
                let files = placement::merge_set(files, &self.p.zone_meshes);
                t.placement
                    .load_with_defaults(&files, default_freemode_zone_meshes())?;
                t.placement.draw(&t.tattoo);
                self.edit();
                self.p.zone_meshes = files;
                return Ok(());
            }
            TattooArt | TattooGrid | TattooFlat | TattooReset => {
                match action {
                    TattooArt => {
                        let Some(png) = dialog
                            .set_title("Choose tattoo artwork")
                            .add_filter("PNG", &["png"])
                            .pick_file()
                        else {
                            return Ok(());
                        };
                        t.placement.load_png(&png)?;
                        if let Some(i) = t.tattoo.saved_index(&self.p.tattoos)
                            && t.template.as_ref().is_some_and(|(path, _, _)| path == Path::new(&self.p.tattoos[i].template))
                        {
                            t.template = None;
                        }
                        t.tattoo.reset_artwork();
                        t.tattoo.collection = None;
                    }
                    TattooGrid => t.placement.grid = !t.placement.grid,
                    TattooFlat => t.placement.flat = !t.placement.flat,
                    _ => t.placement.camera = [0., 0., 1.],
                }
                t.placement.draw(&t.tattoo);
                return Ok(());
            }
            TattooFolder => {
                ensure!(self.p.addon, "Choose an add-on project first");
                let Some(folder) = dialog
                    .set_title("Choose tattoo PNG folder or FiveM resource")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let (designs, temp) = tattoo::import_folder(&folder, &t.tattoo, &self.p.tattoos)?;
                crate::progress::begin_commit()?;
                self.edit();
                self.generated_variations.push(temp);
                let count = designs.append_to(&mut self.p);
                self.message = format!("Added {count} tattoos. Save to keep them.");
                return Ok(());
            }
            TattooAdd => {
                ensure!(
                    t.tattoo.saved_index(&self.p.tattoos).is_none(),
                    "Use Update (U) to keep changes or choose a new PNG (P)."
                );
                let png = t
                    .placement
                    .png()
                    .context("Choose PNG artwork first.")?
                    .to_owned();
                let name = png
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .context("Invalid artwork name")?
                    .to_ascii_lowercase();
                let mut spec = t.tattoo.clone();
                spec.shop_id = None;
                spec.name = name.clone();
                ensure!(
                    !self
                        .p
                        .tattoos
                        .iter()
                        .any(|d| d.spec.identity() == spec.identity()),
                    "Duplicate tattoo in this collection."
                );
                let mut design = t.tattoo_design(png.as_path(), spec)?;
                let generated = design.prepare_template()?;
                tattoo::validate(&design)?;
                self.generated_variations.extend(generated);
                t.tattoo.name = name;
                self.edit();
                self.p.tattoos.push(design);
                self.message =
                    "Added tattoo. Save to keep a project copy of the artwork and template.".into();
                return Ok(());
            }
            TattooExport => {
                ensure!(!self.p.tattoos.is_empty(), "Add a design to the project before exporting saved tattoos.");
                let Some(dest) = dialog
                    .set_title("New tattoo resource folder")
                    .set_file_name("tattoo_pack")
                    .save_file()
                else {
                    return Ok(());
                };
                self.message =
                    tattoo::build_selected(&self.p.tattoos, &dest, &self.p.tattoo_outputs)?;
                return Ok(());
            }
            AltV | Dlc(_) => {
                let _snapshot = matches!(action, AltV).then(crate::snapshot::begin);
                ensure!(
                    self.p.addon
                        || self.p.items.is_empty()
                            && (!self.p.makeup.is_empty() || !self.p.tattoos.is_empty()),
                    "Switch to add-on mode to build clothing DLC."
                );
                let platform = match action {
                    Dlc(dlc::Target::SinglePlayer) => "single-player",
                    Dlc(_) => "RAGE Multiplayer",
                    _ => "alt:V",
                };
                t.check_export(&self.p)?;
                let Some(target) = dialog
                    .set_title(format!("New {platform} clothing folder"))
                    .set_file_name("clothing_pack")
                    .save_file()
                else {
                    return Ok(());
                };
                let name = target
                    .file_name()
                    .and_then(|v| v.to_str())
                    .context("Choose a resource name")?;
                let parent = target.parent().context("Choose a parent folder")?;
                let output = match action {
                    Dlc(mode) => dlc::export_project(
                        parent,
                        name,
                        &self.p,
                        mode,
                        self.p.single_player_order,
                    )?,
                    _ => altv::export(parent, name, &self.p)?,
                };
                self.tools.record_output(output.clone());
                self.message = format!("Built {platform} files in {}.", output.display());
                return Ok(());
            }
            TattooPanel => {
                t.tattoo_group = None;
                if !t.tattoo_open
                    && let Err(e) = t
                        .placement
                        .load_with_defaults(&self.p.zone_meshes, default_freemode_zone_meshes())
                {
                    t.placement.load_set(&[])?;
                    self.message =
                        format!("Using UV view. Replace or remove invalid zone meshes. {e}");
                }
                t.tattoo_open = !t.tattoo_open;
                self.orbit = None;
                if t.tattoo_open {
                    t.placement.draw(&t.tattoo)
                }
                return Ok(());
            }
            TattooAuto => {
                t.template = None;
                return Ok(());
            }
            TattooTemplate => {
                let Some(path) = dialog
                    .add_filter("Legacy texture dictionary", &["ytd"])
                    .pick_file()
                else {
                    return Ok(());
                };
                let entries = texture::TextureEditor::entries(&path)?;
                ensure!(!entries.is_empty(), "No entries found.");
                t.template = Some((path, entries, 0));
                return Ok(());
            }
            TattooNext => {
                if let Some((_, names, index)) = &mut t.template {
                    *index = (*index + 1) % names.len()
                }
                return Ok(());
            }
            TattooZone => {
                let zones = tattoo::TattooZone::ALL;
                let index = zones
                    .iter()
                    .position(|z| z.label() == t.tattoo.zone.label())
                    .unwrap_or_default();
                t.tattoo.set_zone(zones[(index + 1) % zones.len()]);
                t.placement.draw(&t.tattoo);
                return Ok(());
            }
            TattooGender => {
                t.tattoo.female = !t.tattoo.female;
                t.placement.draw(&t.tattoo);
                return Ok(());
            }
            TattooAdjust(field, delta) => {
                let spec = &mut t.tattoo;
                match field {
                    0 | 1 => spec.position[field] = (spec.position[field] + delta).clamp(0., 1.),
                    2 | 3 => {
                        spec.scale[field - 2] = (spec.scale[field - 2] + delta).clamp(0.01, 1.)
                    }
                    _ => spec.rotation = (spec.rotation + delta).rem_euclid(360.),
                }
                t.placement.draw(spec);
                return Ok(());
            }
            TattooBuild => {
                let png = t.placement.png().context("Choose PNG artwork first.")?;
                let Some(target) = FileDialog::new()
                    .set_title("New tattoo resource folder")
                    .set_file_name("custom_tattoo")
                    .save_file()
                else {
                    return Ok(());
                };
                let mut spec = t.tattoo.clone();
                spec.name = target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("Use a valid tattoo name")?
                    .to_owned();
                let mut design = t.tattoo_design(png, spec)?;
                let _generated = design.prepare_template()?;
                self.message = tattoo::build_selected(&[design], &target, &self.p.tattoo_outputs)?;
                return Ok(());
            }
            Page(page) => {
                t.marked_behavior = None;
                self.expanded = false;
                self.inspector_collapsed = false;
                t.page = page;
                t.categories = false;
                t.cancel_tag();
                t.cycle_name = None;
                t.mask_name = None;
                return Ok(());
            }
            Pull | CheckoutRevision => {
                let numbered = matches!(action, CheckoutRevision);
                let Some(chosen) = dialog
                    .set_title(if numbered {
                        "Choose a revision folder such as r2"
                    } else {
                        "Choose shared history"
                    })
                    .pick_folder()
                else {
                    return Ok(());
                };
                let (root, n) = if numbered {
                    let name = chosen
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    let n = name
                        .strip_prefix('r')
                        .and_then(|s| s.parse::<u64>().ok())
                        .context("Choose a revision folder such as r2")?;
                    ensure!(
                        name == format!("r{n}") && n > 0,
                        "Choose a numbered revision folder"
                    );
                    (
                        chosen
                            .parent()
                            .context("Missing history folder")?
                            .to_owned(),
                        n,
                    )
                } else {
                    let n = project::revision(&chosen)?;
                    ensure!(n > 0, "No published revisions here");
                    (chosen, n)
                };
                let revision_file = root.join(format!("r{n}/project.vcloth"));
                // Looks live beside the manifest. Swapping only the in-memory
                // project would hide incoming looks or retain unrelated local ones.
                let has_looks = |path: &Path| {
                    crate::outfit::library::names(path).map(|names| !names.is_empty())
                };
                if numbered
                    || root.join(format!("r{n}/Enhanced")).is_dir()
                    || self
                        .path
                        .as_deref()
                        .is_some_and(|p| project::enhanced_folder(p).join("stream").is_dir())
                    || has_looks(&revision_file)?
                    || self
                        .path
                        .as_deref()
                        .map(has_looks)
                        .transpose()?
                        .unwrap_or(false)
                {
                    let Some(dest) = FileDialog::new()
                        .set_title("Save revision in a new working folder")
                        .set_file_name(format!("revision_{n}"))
                        .save_file()
                    else {
                        return Ok(());
                    };
                    let (_, file) = project::checkout(&root, Some(n), &dest)?;
                    self.set_project(file, false)?;
                    self.tools.history = Some((root, n));
                    self.message = format!("Opened revision {n} in a new working folder.");
                    return Ok(());
                }
                let p = project::open(&revision_file)?;
                self.edit();
                self.p = p;
                self.tools.reset_selection();
                self.tools.history = Some((root, n));
                self.index = 0;
                self.message = format!("Loaded revision {n}. Undo to return to the local copy.");
            }
            Publish => {
                let Some(root) = dialog.pick_folder() else {
                    return Ok(());
                };
                let expected = t
                    .history
                    .as_ref()
                    .filter(|(r, _)| *r == root)
                    .map_or(0, |(_, n)| *n);
                let n = project::publish_revision(
                    &root,
                    &self.p,
                    expected,
                    self.path.as_deref().context("Open a project first")?,
                )?;
                t.history = Some((root, n));
                self.message = format!("Published revision {n}.");
                return Ok(());
            }
            MigrationBackup(restore) => {
                let Some(folder) = dialog
                    .set_title("Choose the migration folder with rollback-checks.json")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let dest = if restore {
                    let Some(out) = FileDialog::new()
                        .set_title("Restore backup into a new folder")
                        .set_file_name("restored_clothing")
                        .save_file()
                    else {
                        return Ok(());
                    };
                    Some(out)
                } else {
                    None
                };
                let count = crate::port_view::check_backup(&folder, dest.as_deref())?;
                self.message = if let Some(out) = dest {
                    t.record_output(out.clone());
                    format!("Restored {count} verified files to {}", out.display())
                } else {
                    format!("Migration backup verified · {count} files")
                };
                return Ok(());
            }
            MigrateIds(mode) => {
                if let Some((folder, review)) = crate::port_view::migrate_ids(mode, self.path.as_deref())? {
                    self.port_review = Some(review);
                    self.message.clear();
                    t.record_output(folder);
                }
                return Ok(());
            }
            Port | PortGrzy => {
                let Some(source) = dialog
                    .set_title("Choose a FiveM resource or a Legacy + Enhanced folder")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let Some(dest) = FileDialog::new()
                    .set_title("Choose a new resource folder name")
                    .set_file_name("ported_clothing")
                    .save_file()
                else {
                    return Ok(());
                };
                self.port_review = Some(crate::port_view::Review::new(
                    source,
                    dest,
                    matches!(action, PortGrzy),
                )?);
                self.message.clear();
                return Ok(());
            }
            Verify => {
                let Some(root) = dialog
                    .set_title("Choose a FiveM resource or the top-level export folder")
                    .pick_folder()
                else {
                    return Ok(());
                };
                t.verification = None;
                let report = crate::verify::verify_pack(&root)
                    .with_context(|| format!("Could not verify {}", root.display()))?;
                self.message = format!(
                    "{} collections · {} assets · {} errors · {} warnings",
                    report.collections,
                    report.assets,
                    report.errors.len(),
                    report.warnings.len()
                );
                let mut lines = vec![root.display().to_string(), self.message.clone()];
                lines.extend(report.errors.iter().map(|e| format!("Error: {e}")));
                lines.extend(report.warnings.iter().map(|e| format!("Warning: {e}")));
                let result = t.verification.insert(lines.join("\n"));
                if let Some(first) = report.errors.first() {
                    self.message.push_str(&format!(" · {first}"));
                }
                if self.p.items.is_empty() {
                    rfd::MessageDialog::new()
                        .set_title("Resource verification")
                        .set_description(
                            lines
                                .iter()
                                .take(15)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                        .show();
                }
                if let Some(path) = FileDialog::new()
                    .add_filter("Verification report", &["txt"])
                    .set_file_name("resource-check.txt")
                    .save_file()
                {
                    audit::write_text_report(&path, result)?;
                    self.message.push_str(&format!(" · Report saved to {}", path.display()));
                }
                return Ok(());
            }
            MakeupExport(build) => {
                ensure!(
                    t.makeup_layers.iter().any(|layer| layer.visible && layer.opacity > 0),
                    "Show at least one makeup layer with nonzero opacity before exporting."
                );
                let template = if build {
                    let Some(template) = FileDialog::new()
                        .set_title("Choose replacement makeup YTD")
                        .add_filter("Legacy YTD", &["ytd"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    Some(template)
                } else {
                    None
                };
                let dialog = if build {
                    dialog
                        .set_title("Save layered makeup resource")
                        .set_file_name("makeup_resource")
                } else {
                    dialog
                        .set_title("Save transparent makeup PNG")
                        .add_filter("PNG", &["png"])
                        .set_file_name("makeup.png")
                };
                let Some(dest) = dialog.save_file() else {
                    return Ok(());
                };
                extras::export_layers(&t.makeup_layers, template.as_deref(), &dest)?;
                self.message = format!("Saved visible makeup layers · {}", dest.display());
                if build {
                    t.record_fivem_folder(dest);
                } else {
                    t.record_output(dest);
                }
                return Ok(());
            }
            MakeupStack(true) => {
                let Some(path) = t.choose_makeup_save(None)? else {
                    return Ok(());
                };
                self.message = format!(
                    "Saved {} editable layers · {}",
                    t.makeup_layers.len(),
                    path.display()
                );
                return Ok(());
            }
            MakeupTry(_) | MakeupEdit(..) | MakeupStack(false) => {
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a head first.")?;
                ensure!(item.slot == "head", "Select a head with a skin texture.");
                let skin = item
                    .textures
                    .get(self.texture)
                    .context("Attach a head YTD first.")?;
                let previous = t.makeup_layers.clone();
                let previous_target = t.makeup_target.clone();
                let active = t.makeup_active(item, Some(Path::new(skin)));
                if matches!(action, MakeupStack(false)) {
                    let Some(path) = dialog
                        .set_title("Open makeup stack")
                        .add_filter("Editable makeup", &["vmakeup"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    let layers = extras::open_stack(&path)?;
                    if !t.confirm_makeup(self.path.as_deref(), Some(&path))? {
                        return Ok(());
                    }
                    t.makeup_layers = layers;
                    t.makeup_target = Some((item.model.clone(), skin.clone(), t.entry));
                } else if matches!(action, MakeupTry(true)) {
                    ensure!(
                        !active || t.makeup_layers.len() < 8,
                        "Remove a layer before adding another."
                    );
                    let Some(path) = dialog
                        .set_title("Choose makeup PNG, DDS or YTD")
                        .add_filter("Makeup", &["png", "dds", "ytd"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    let layer = extras::makeup_image(&path)?;
                    ensure!(
                        !active || t.makeup_layers
                            .iter()
                            .map(|l| l.pixels.len())
                            .sum::<usize>()
                            + layer.len()
                            <= 128 * 1024 * 1024,
                        "Makeup preview exceeds 128 MiB. Remove a layer first."
                    );
                    if !active {
                        if !t.confirm_makeup(self.path.as_deref(), None)? {
                            return Ok(());
                        }
                        t.makeup_layers.clear();
                    }
                    t.makeup_target = Some((item.model.clone(), skin.clone(), t.entry));
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    t.makeup_layers.push(extras::MakeupLayer::new(name, layer));
                } else {
                    ensure!(active, "Return to the original head, skin and texture entry to edit these layers.");
                    if let MakeupEdit(index, op) = action {
                        op.apply(&mut t.makeup_layers, index)?;
                    } else {
                        t.makeup_layers.pop().context("No makeup layers to remove.")?;
                    }
                }
                match self.scene(item, Some(Path::new(skin))) {
                    Ok(view) => {
                        self.tools.makeup_dirty = !self.tools.makeup_layers.is_empty()
                            && !matches!(action, MakeupStack(false));
                        if self.tools.makeup_layers.is_empty() {
                            self.tools.makeup_target = None;
                        }
                        self.tools.page = 4;
                        self.tools.project_section = 2;
                        self.view = Some(view.into());
                        self.draw();
                        self.message = format!(
                            "Preview only · {} makeup layers",
                            self.tools.makeup_layers.len()
                        );
                    }
                    Err(err) => {
                        self.tools.makeup_layers = previous;
                        self.tools.makeup_target = previous_target;
                        if self.tools.makeup_layers.is_empty() {
                            self.tools.makeup_target = None;
                        }
                        return Err(err);
                    }
                }
                return Ok(());
            }
            BuildDesign(i) | BuildMakeup(i) => {
                let mut subset = self.p.new_from_settings();
                subset.details = self.p.details.clone();
                subset.clothes_dump = false;
                let label = if matches!(action, BuildDesign(_)) {
                    let design = self
                        .p
                        .tattoos
                        .get(i)
                        .context("Select a saved tattoo or badge")?;
                    subset.tattoos.push(design.clone());
                    design.spec.name.clone()
                } else {
                    let (name, path) = self
                        .p
                        .makeup
                        .iter()
                        .nth(i)
                        .context("Select a makeup replacement")?;
                    subset.makeup.insert(name.clone(), path.clone());
                    subset.tattoo_outputs = Default::default();
                    subset.tattoos_dump = false;
                    name.clone()
                };
                let (issues, _) = audit::check_project(&subset)?;
                if let Some(issue) = issues.iter().find(|f| f.fatal) {
                    anyhow::bail!("{label} · {}", issue.detail);
                }
                let Some(target) = FileDialog::new()
                    .set_title(format!("Build FiveM resource for {label}"))
                    .set_file_name("artwork")
                    .save_file()
                else {
                    return Ok(());
                };
                let name = target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("Choose a resource name")?;
                pack::validate_name(name)?;
                ensure!(
                    !target.try_exists()? && !target.is_symlink(),
                    "Choose an unused resource name."
                );
                let parent = target.parent().context("Choose a resource folder")?;
                let Some(enhanced) = t.enhanced_for_build() else {
                    return Ok(());
                };
                let profile = publish::build(parent, name, &subset, false, enhanced)?;
                // A one-design export must not become the full project's rebuild target.
                t.record_fivem_folder(profile.target);
                self.message = format!("Built {label} in {name}.");
                return Ok(());
            }
            AttachMakeup | AssignMakeup | ReplaceMakeup(_) => {
                let mut generated = None;
                let incoming = if let ReplaceMakeup(index) = action {
                    let slot = self
                        .p
                        .makeup
                        .keys()
                        .nth(index)
                        .context("Select a makeup slot")?;
                    let Some(source) = dialog
                        .set_title(format!("Replace {slot}"))
                        .add_filter("Makeup dictionary", &["ytd"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    ensure!(
                        project::store::unlinked(&source)?.is_some_and(|m| m.is_file()),
                        "Choose a local YTD file."
                    );
                    let temp = tempfile::tempdir()?;
                    let incoming = extras::replacement_ytd(&source, slot, temp.path())?;
                    generated = Some(temp);
                    incoming
                } else if matches!(action, AssignMakeup) {
                    let Some(source) = dialog
                        .set_title("Choose makeup artwork")
                        .add_filter("Artwork", &["png", "dds", "ytd"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    let Some(template) = FileDialog::new()
                        .set_title("Choose target makeup slot · mp_fm_faov_*.ytd")
                        .add_filter("Makeup slot", &["ytd"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    let temp = tempfile::tempdir()?;
                    let incoming = extras::assign_makeup(&source, &template, temp.path())?;
                    generated = Some(temp);
                    incoming
                } else {
                    let Some(dir) = dialog
                        .set_title("Choose makeup replacement folder")
                        .pick_folder()
                    else {
                        return Ok(());
                    };
                    extras::import_makeup(&dir, &mut generated)?
                };
                ensure!(
                    !incoming.is_empty(),
                    "Choose mp_fm_faov_ artwork in PNG, DDS or YTD format."
                );
                let replacements = incoming
                    .keys()
                    .filter(|k| self.p.makeup.contains_key(*k))
                    .count();
                if replacements>0 && rfd::MessageDialog::new().set_title("Replace makeup slots?")
                  .set_description(format!("{replacements} existing slots will be replaced. Source files stay unchanged."))
                  .set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes {return Ok(());}
                let count = incoming.len();
                let selected = incoming.keys().next().cloned();
                self.edit();
                self.generated_variations.extend(generated);
                self.p.makeup.extend(incoming);
                self.tools.makeup_index = self
                    .p
                    .makeup
                    .keys()
                    .position(|k| Some(k) == selected.as_ref())
                    .unwrap_or(0);
                self.message = if matches!(action, ReplaceMakeup(_)) {
                    "Makeup replaced. F8 to recheck · Ctrl+Z to undo.".into()
                } else {
                    format!(
                        "Added {} makeup slots, replaced {replacements}. Ctrl+Z to undo.",
                        count - replacements
                    )
                };
                return Ok(());
            }
            MakeupIndex(index) => {
                t.makeup_index = index;
                return Ok(());
            }
            RemoveMakeup(index) => {
                let name = self
                    .p
                    .makeup
                    .keys()
                    .nth(index)
                    .context("Select a makeup slot")?
                    .clone();
                self.edit();
                self.p.makeup.remove(&name);
                self.tools.makeup_index = index.min(self.p.makeup.len().saturating_sub(1));
                self.message = format!("Removed {name}. Ctrl+Z to undo.");
                return Ok(());
            }
            MakeupPngs | MakeupFolder(_) => {
                let extract = matches!(action, MakeupFolder(true));
                let direct = matches!(action, MakeupPngs);
                let Some(source) = dialog
                    .set_title(if direct {
                        "Choose mp_fm_faov_ PNG or DDS folder"
                    } else if extract {
                        "Choose overlay YTD folder"
                    } else {
                        "Choose editable makeup folder"
                    })
                    .pick_folder()
                else {
                    return Ok(());
                };
                let Some(dest) = FileDialog::new()
                    .set_title("New output folder")
                    .set_file_name(if extract {
                        "makeup_artwork"
                    } else {
                        "makeup_resource"
                    })
                    .save_file()
                else {
                    return Ok(());
                };
                let count = if direct {
                    extras::makeup_pngs(&source, &dest)?
                } else {
                    extras::makeup_folder(&source, &dest, extract)?
                };
                self.message = format!(
                    "{} {count} overlays · {}",
                    if extract { "Extracted" } else { "Built" },
                    dest.display()
                );
                return Ok(());
            }
            Makeup => {
                let Some(template) = dialog
                    .set_title("Select an existing mp_fm_faov_ facial overlay")
                    .add_filter("Legacy YTD", &["ytd"])
                    .pick_file()
                else {
                    return Ok(());
                };
                let Some(png) = FileDialog::new()
                    .set_title("Select transparent artwork matching the overlay size")
                    .add_filter("PNG", &["png"])
                    .pick_file()
                else {
                    return Ok(());
                };
                let Some(dest) = FileDialog::new()
                    .set_title("New replacement resource folder")
                    .set_file_name("face_overlay")
                    .save_file()
                else {
                    return Ok(());
                };
                self.message = extras::makeup(&template, &png, &dest)?;
                return Ok(());
            }
            ExtraCheck | ExtraBuild => {
                let Some(source) = dialog
                    .set_title("Choose a ped or overlay source folder")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let summary = extras::inspect(&source)?;
                rfd::MessageDialog::new()
                    .set_title("Asset inspection")
                    .set_description(&summary)
                    .show();
                if matches!(action, ExtraBuild)
                    && let Some(dest) = FileDialog::new()
                        .set_title("Choose a new resource folder name")
                        .set_file_name("custom_assets")
                        .save_file()
                {
                    self.message = extras::build(&source, &dest)?;
                }
                return Ok(());
            }
            Oiv => {
                ensure!(
                    !self.p.addon,
                    "Switch to Replacement mode to use original component indices."
                );
                t.check_export(&self.p)?;
                if let Some(path) = dialog.add_filter("OpenIV package", &["oiv"]).save_file() {
                    oiv::export(&path, &self.p.items)?;
                    self.tools.record_output(path);
                    self.message = "Saved single-player replacement package.".into();
                }
                return Ok(());
            }
            ChooseEnhanced => {
                if let Some(folder) = t.choose_enhanced() {
                    self.message = format!("Enhanced files from {}", folder.display());
                }
                return Ok(());
            }
            Dual => {
                t.dual = !t.dual;
                return Ok(());
            }
            Files => {
                let Some(paths) = dialog
                    .add_filter("Clothing", &["ydd", "ytd", "yld", "zip", "rpf"])
                    .pick_files()
                else {
                    return Ok(());
                };
                return self.import_clothing(&paths);
            }
            CreateName(groups) => {
                t.cancel_tag();
                t.page = 5;
                t.folded.remove("Tags and groups");
                t.group_catalog = groups;
                t.catalog = Some(self.p.name_catalog(groups));
                t.creating_name = true;
                t.tag = Some(ui::TextInput::default());
                self.message = "Type a name. Enter creates it. Esc cancels.".into();
                return Ok(());
            }
            SubmitTag if t.creating_name => {
                let groups = t.group_catalog;
                let name = t.tag_text().trim().to_string();
                self.p.validate_new_name(groups, &name)?;
                self.edit();
                if groups {
                    self.p.catalog_groups.push(name.clone());
                } else {
                    self.p.catalog_tags.push(name.clone());
                }
                self.tools.catalog = Some(self.p.name_catalog(groups));
                self.message = format!("Created {name}. Ctrl+Z to undo.");
                return Ok(());
            }
            SelectMetadataTag(idx) => {
                let name = t
                    .catalog
                    .as_ref()
                    .and_then(|tags| tags.get(idx))
                    .context("Choose a project tag.")?
                    .0
                    .clone();
                t.metadata_tag = (t.metadata_tag.as_ref() != Some(&name)).then_some(name);
                return Ok(());
            }
            ToggleRemoveFromBuild(idx) | ToggleKeepEmptySlot(idx) | ToggleMetadataRule(idx, _) => {
                ensure!(
                    self.p.addon && !t.group_catalog,
                    "Choose a project tag in add-on mode."
                );
                let (tag, _) = t
                    .catalog
                    .as_ref()
                    .and_then(|tags| tags.get(idx))
                    .context("Choose a project tag.")?
                    .clone();
                self.edit();
                if let ToggleMetadataRule(_, rule) = action {
                    self.p.set_metadata_tag_rule(
                        rule,
                        &tag,
                        !self.p.omits_metadata_for_tag(rule, &tag),
                    )?;
                } else if matches!(action, ToggleKeepEmptySlot(_)) {
                    self.p
                        .set_keep_empty_slot(&tag, !self.p.keeps_tag_as_empty_slot(&tag))?;
                } else {
                    self.p
                        .set_remove_from_build(&tag, !self.p.removes_tag_from_build(&tag))?;
                }
                self.tools.catalog = Some(self.p.name_catalog(false));
                return Ok(());
            }
            TagCatalog | GroupCatalog => {
                t.cancel_tag();
                t.page = 5;
                t.folded.remove("Tags and groups");
                let groups = matches!(action, GroupCatalog);
                t.catalog = if t.catalog.is_some() && t.group_catalog == groups {
                    None
                } else {
                    Some(self.p.name_catalog(groups))
                };
                t.group_catalog = groups;
                return Ok(());
            }
            FindTag(idx) | RenameTag(idx) | UseName(idx) | ForgetName(idx) => {
                let (label, count) = t
                    .catalog
                    .as_ref()
                    .and_then(|c| c.get(idx))
                    .context("Reopen project tags.")?
                    .clone();
                t.cancel_tag();
                if self.p.items.is_empty() && matches!(action, FindTag(_) | UseName(_)) {
                    self.message = "Import a garment to assign a name.".into();
                    return Ok(());
                }
                if matches!(action, ForgetName(_)) {
                    let groups = t.group_catalog;
                    ensure!(count == 0, "Only unused names can be removed.");
                    self.edit();
                    self.p.rename_catalog_entry(groups, &label, "");
                    self.tools.catalog = Some(self.p.name_catalog(groups));
                    self.message = format!("Removed {label}. Ctrl+Z to undo.");
                } else if matches!(action, UseName(_))
                    || (matches!(action, FindTag(_)) && count == 0)
                {
                    t.tag_operation = if t.group_catalog {
                        bulk::Operation::Group
                    } else {
                        bulk::Operation::Add
                    };
                    t.tag = Some(ui::TextInput::new(label));
                    self.message =
                        "Press Enter to apply to marked garments or the current garment.".into();
                } else if matches!(action, RenameTag(_)) {
                    t.tag = Some(selected_name(&label));
                    t.rename_tag = Some(label);
                    self.message = format!("Renaming across {count} garments. Esc cancels.");
                } else {
                    let prefix = if t.group_catalog { "group:" } else { "tag:" };
                    let query = LibraryQuery::from(format!("{prefix}{label}").as_str());
                    let index = self
                        .p
                        .items
                        .iter()
                        .position(|item| query.matches(item))
                        .context("No matching garments.")?;
                    t.marked_rows = None;
                    self.query = Some(query);
                    self.index = index;
                    self.texture = 0;
                    self.load();
                }
                return Ok(());
            }
            SubmitTag if t.rename_tag.is_some() => {
                let old = t.rename_tag.clone().unwrap();
                let new = t.tag_text().trim().to_owned();
                let groups = t.group_catalog;
                if groups {
                    bulk::check_group_names(&old, &new)?;
                } else {
                    bulk::check_tag_names(&old, &new)?;
                }
                if old == new {
                    t.cancel_tag();
                    return Ok(());
                }
                self.edit();
                let count = if groups {
                    bulk::rename_group(&mut self.p.items, &old, &new)?
                } else {
                    bulk::rename_tag(&mut self.p.items, &old, &new)?
                };
                if self.query.as_ref().is_some_and(|q| {
                    q.text
                        .strip_prefix(if groups { "group:" } else { "tag:" })
                        .is_some_and(|v| v.eq_ignore_ascii_case(&old))
                }) {
                    self.query = None;
                }
                self.p.rename_catalog_entry(groups, &old, &new);
                self.tools.catalog = Some(self.p.name_catalog(groups));
                self.message =
                    format!("Renamed {old} to {new} on {count} garments. Ctrl+Z to undo.");
                return Ok(());
            }
            Archive(selection) => {
                let subset = if selection {
                    let (subset, indices) = self.p.build_selection(&t.selected)?;
                    let extra = indices.len() - t.selected.len();
                    if extra>0 && rfd::MessageDialog::new().set_title("Include linked garments?").set_description(format!("{} marked and {extra} linked garments will be packaged together to preserve outfit switches.",t.selected.len())).set_buttons(rfd::MessageButtons::OkCancel).show()!=rfd::MessageDialogResult::Ok{return Ok(());}
                    Some(subset)
                } else {
                    None
                };
                let Some(path) = dialog
                    .add_filter("Portable project", &["zip"])
                    .set_file_name(if selection {
                        "items.zip"
                    } else {
                        "project.zip"
                    })
                    .save_file()
                else {
                    return Ok(());
                };
                let mut snapshot = subset.unwrap_or_else(|| self.p.clone());
                let enhanced = project::MergeAssets::for_archive(
                    &mut snapshot,
                    self.path.as_deref().context("Open a project first.")?,
                )?;
                package::write_snapshot(
                    &path,
                    snapshot,
                    &enhanced,
                    self.path.as_deref().filter(|_| !selection),
                )?;
                self.tools.record_output(path.clone());
                self.message = format!("Packaged {}", path.display());
                if enhanced.available() {
                    self.message
                        .push_str(&format!(" · {} Enhanced assets", enhanced.files().len()));
                }
                return Ok(());
            }
            ExportZip => {
                let _snapshot = crate::snapshot::begin();
                let name = publish::project_resource_name(self.path.as_deref(), &self.p, t.inspector)?;
                let (_scratch, build, checked) = t.check_fivem_export(&self.p)?;
                let Some(file) = dialog
                    .add_filter("FiveM ZIP", &["zip"])
                    .set_file_name(format!("{name}.zip"))
                    .save_file()
                else {
                    return Ok(());
                };
                ensure!(
                    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")),
                    "Choose a .zip filename for the FiveM resource archive."
                );
                let Some(enhanced) = self.tools.enhanced_for_build() else {
                    return Ok(());
                };
                if !self.confirm_build(
                    &build,
                    checked,
                    &file,
                    "Create resource ZIP",
                    self.tools.inspector,
                    enhanced.as_deref(),
                )? {
                    return Ok(());
                }
                package::export_resource_zip(
                    &file,
                    name,
                    &build,
                    self.tools.inspector,
                    enhanced.as_deref(),
                )?;
                self.tools.record_output(file.clone());
                self.message = format!("Packaged {}", file.display());
                return Ok(());
            }
            MeshPick => {
                if t.mesh_cursor.take().is_some() {
                    self.message = "Mesh inspection closed.".into();
                } else {
                    let available = if let Some(quick) = &self.quick {
                        quick.view.has_geometry()
                    } else {
                        !t.comparing && !t.tattoo_open && t.editor.is_none() && !self.awaiting_selection_frame
                            && self.frame.is_some() && self.view.as_ref().is_some_and(|v| v.has_geometry())
                    };
                    ensure!(available, "Open a live 3D preview to inspect a surface.");
                    self.turntable = None;
                    self.keyboard_region = None;
                    self.start_focus = None;
                    t.view_panel = false;
                    t.motion_panel = false;
                    if let Some(query) = &mut self.query { query.editing = false; }
                    t.mesh_cursor = Some([0.5, 0.5]);
                    self.message = "Move the target with arrows. Enter inspects the surface.".into();
                }
                return Ok(());
            }
            CancelCheck => {
                t.cancel_check();
                return Ok(());
            }
            _ if self.p.items.is_empty()
                && (!matches!(action, Catalog(_)) || self.p.tattoos.is_empty())
                && !matches!(
                    action,
                    ProfileNext
                        | ProfileCopy
                        | Managed(_)
                        | RedoExport
                        | Check
                        | CheckDisk
                        | Report
                        | StepIssue(_)
                ) =>
            {
                return Ok(());
            }
            ProjectSection(section) => {
                t.project_section = section;
                return Ok(());
            }
            ProfileNext => {
                t.profile = (t.profile + 1) % t.profiles.len().max(1);
                return Ok(());
            }
            ProfileCopy | Managed(_) | RedoExport => {
                let copy = matches!(action, ProfileCopy);
                let redo = matches!(action, RedoExport);
                let profile = t
                    .profiles
                    .get(t.profile)
                    .context("Build a resource to create a profile")?
                    .clone();
                let next = if redo || matches!(action, Managed(true)) {
                    if rfd::MessageDialog::new()
                        .set_title(if redo {
                            "Restore newer resource?"
                        } else {
                            "Restore previous resource?"
                        })
                        .set_description(profile.target.display().to_string())
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        != rfd::MessageDialogResult::Yes
                    {
                        return Ok(());
                    }
                    if redo {
                        profile.redo()?
                    } else {
                        profile.rollback()?
                    }
                } else {
                    let _snapshot = copy.then(crate::snapshot::begin);
                    let (_scratch, build, checked) = t.check_fivem_export(&self.p)?;
                    if copy {
                        let mut dialog = FileDialog::new()
                            .set_title("Choose a parent folder for the new resource");
                        if let Some(parent) = profile.target.parent() {
                            dialog = dialog.set_directory(parent);
                        }
                        let Some(parent) = dialog.pick_folder() else {
                            return Ok(());
                        };
                        let target = profile.copy_target(&parent, &self.p)?;
                        if !self.confirm_build(
                            &build,
                            checked,
                            &target,
                            "Build new resource from profile",
                            profile.inspector,
                            profile.enhanced.as_deref(),
                        )? {
                            return Ok(());
                        }
                        let next = profile.build_copy(&parent, &build)?;
                        self.record_build(next);
                        return Ok(());
                    }
                    if !self.confirm_build(
                        &build,
                        checked,
                        &profile.target,
                        "Update managed resource",
                        profile.inspector,
                        profile.enhanced.as_deref(),
                    )? {
                        return Ok(());
                    }
                    profile.update(&build)?
                };
                self.record_build(next);
                return Ok(());
            }
            Catalog(import) => {
                let name = self
                    .path
                    .as_deref()
                    .and_then(Path::file_stem)
                    .and_then(|s| s.to_str())
                    .context("Choose a project first")?;
                if import {
                    let Some(file) = dialog
                        .set_title("Select edited translations.json")
                        .add_filter("Translations", &["json"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    let next = catalog::translated(&self.p, name, &file)?;
                    self.edit();
                    self.p = next;
                    if let Some(design) = self
                        .p
                        .tattoos
                        .iter()
                        .find(|d| d.spec.identity() == self.tools.tattoo.identity())
                    {
                        self.tools.tattoo.labels = design.spec.labels.clone();
                    }
                    self.message="Imported translations. Save the project, then export the catalog again to generate language files.".into();
                } else {
                    let Some(dest) = dialog
                        .set_title("New catalog directory")
                        .set_file_name(format!("{name}_catalog"))
                        .save_file()
                    else {
                        return Ok(());
                    };
                    let count = catalog::export(&self.p, name, &dest)?;
                    self.tools.record_output(dest.clone());
                    self.message = format!(
                        "Exported {count} entries to {}. Edit names in translations.json, then import translations.",
                        dest.display()
                    );
                }
                return Ok(());
            }
            MarkAudioPreset => {
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                let id = item
                    .behavior
                    .pending_durty_audio
                    .context("No pending sound.")?;
                t.selected = self
                    .p
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, i)| {
                        (i.slot == item.slot && i.behavior.pending_durty_audio == Some(id))
                            .then_some(idx)
                    })
                    .collect();
                t.marked_rows = None;
                t.marked_behavior = Some(true);
                t.secondary_channel = false;
                t.behavior_panel = true;
                t.folded.insert("Fit & behaviour");
                t.page = 0;
                self.message =
                    format!("Choose a sound for {} matching garments.", t.selected.len());
                return Ok(());
            }
            MarkedBehavior(mode) => {
                ensure!(
                    mode.is_none() || !t.selected.is_empty(),
                    "Mark garments first."
                );
                t.behavior_panel = true;
                t.folded.insert("Fit & behaviour");
                t.page = 0;
                t.marked_behavior = mode;
                return Ok(());
            }
            SoundChannel(second) => {
                t.secondary_channel = second;
                return Ok(());
            }
            BehaviorPanel(show) => {
                t.secondary_channel = false;
                t.marked_behavior = None;
                t.behavior_panel = show;
                if show {
                    t.folded.insert("Fit & behaviour");
                }
                t.categories = false;
                t.page = 0;
                return Ok(());
            }
            UsualFlags => {
                let single = [self.index].into_iter().collect();
                let targets = if t.marked_behavior.is_some() {
                    &t.selected
                } else {
                    &single
                };
                let changes = bulk::BehaviorEdit {
                    usual_flags: true,
                    ..Default::default()
                }
                .changes(&self.p.items, targets)?;
                if changes.is_empty() {
                    self.message = "No changes. GTA defaults apply to hats, bags and heads.".into();
                    return Ok(());
                }
                let mut summary = std::collections::BTreeMap::new();
                for (idx, next) in &changes {
                    let item = &self.p.items[*idx];
                    let old = item.behavior.flags;
                    *summary
                        .entry((item.slot.as_str(), next.flags & !old, old & !next.flags))
                        .or_insert(0usize) += 1;
                }
                let mut lines = vec![format!(
                    "{} of {} garments will change.",
                    changes.len(),
                    targets.len()
                )];
                for ((slot, add, remove), count) in summary.iter().take(8) {
                    lines.push(format!("{count} × {}", slot_name(slot)));
                    if *add != 0 {
                        lines.push(format!("+ {}", pack::flags::names(*add)));
                    }
                    if *remove != 0 {
                        lines.push(format!("− {}", pack::flags::names(*remove)));
                    }
                }
                if summary.len() > 8 {
                    lines.push(format!(
                        "{} more combinations. Select fewer items for details.",
                        summary.len() - 8
                    ));
                }
                if rfd::MessageDialog::new()
                    .set_title("Apply usual GTA flags?")
                    .set_description(lines.join("\n"))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    != rfd::MessageDialogResult::Yes
                {
                    return Ok(());
                }
                self.edit();
                self.message = format!("Updated {} garments. Ctrl+Z to undo.", changes.len());
                for (idx, next) in changes {
                    self.p.items[idx].behavior = next;
                }
                return Ok(());
            }
            Sound(_) | SecondarySound(_) | DrawableFlag(_) | PropRender(_)
                if t.marked_behavior.is_some() =>
            {
                let mut edit = bulk::BehaviorEdit::default();
                match action {
                    Sound(name) => edit.sound = Some(name),
                    SecondarySound(name) => edit.secondary_sound = Some(name),
                    DrawableFlag(mask) if t.marked_behavior == Some(true) => edit.set_flags = mask,
                    DrawableFlag(mask) => edit.clear_flags = mask,
                    PropRender(mode) => edit.prop_render = Some(mode),
                    _ => unreachable!(),
                }
                let changes = edit.changes(&self.p.items, &t.selected)?;
                let count = changes.len();
                if count > 0 {
                    self.edit();
                    for (idx, next) in changes {
                        self.p.items[idx].behavior = next;
                    }
                }
                self.message = format!(
                    "Updated {count} of {} marked garments.",
                    self.tools.selected.len()
                );
                return Ok(());
            }
            MarkMatchingOptions => {
                let current = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                let options = current
                    .durty_options
                    .as_deref()
                    .context("No imported settings.")?;
                t.selected = self
                    .p
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, item)| {
                        (item.slot == current.slot
                            && item.durty_options.as_deref() == Some(options))
                        .then_some(idx)
                    })
                    .collect();
                t.marked_rows = None;
                t.marked_behavior = Some(true);
                t.behavior_panel = true;
                t.folded.insert("Fit & behaviour");
                t.page = 0;
                self.message = format!(
                    "Marked {} garments with the same category, settings and review status.",
                    t.selected.len()
                );
                return Ok(());
            }
            ReviewMarkedOptions(reviewed) => {
                let current = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                let options = current
                    .durty_options
                    .as_deref()
                    .context("No imported settings.")?;
                ensure!(!t.selected.is_empty(), "Mark matching settings first.");
                let mut changes = Vec::new();
                for &idx in &t.selected {
                    let row = self.p.items.get(idx).context("Unknown marked garment.")?;
                    let opts = row
                        .durty_options
                        .as_deref()
                        .context("Mark matching Durty settings first.")?;
                    ensure!(
                        row.slot == current.slot && opts.switches == options.switches,
                        "Marked garments differ. Use Mark matching settings first."
                    );
                    if opts.reviewed != reviewed {
                        changes.push(idx);
                    }
                }
                let count = changes.len();
                if count > 0 {
                    self.edit();
                    for idx in changes {
                        if let Some(opts) = self.p.items[idx].durty_options.as_mut() {
                            opts.reviewed = reviewed;
                        }
                    }
                }
                self.message =
                    format!("Updated review status for {count} garments. Export flags unchanged.");
                return Ok(());
            }
            ReviewOptions => {
                let reviewed = self
                    .p
                    .items
                    .get(self.index)
                    .and_then(|i| i.durty_options.as_ref())
                    .context("No imported options")?
                    .reviewed;
                self.edit();
                if let Some(options) = self.p.items[self.index].durty_options.as_mut() {
                    options.reviewed = !reviewed;
                }
                return Ok(());
            }
            Sound(_) | SecondarySound(_) | DrawableFlag(_) | PropRender(_) | ResetBehavior => {
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                let prop = item.slot.starts_with("p_");
                let mut next = item.behavior.clone();
                match action {
                    SecondarySound(name) => next.set_secondary_sound(&item.slot, name)?,
                    Sound(name) => {
                        ensure!(
                            pack::audio::presets(&item.slot).contains(&name),
                            "Unsupported sound for this category"
                        );
                        next.audio = (name != "none").then(|| name.into());
                        next.pending_durty_audio = None;
                    }
                    DrawableFlag(mask) => {
                        ensure!(
                            pack::flags::options().iter().any(|&(_, v)| v == mask),
                            "Unknown flag"
                        );
                        next.flags ^= mask;
                    }
                    PropRender(mode) => {
                        ensure!(prop && mode <= 2, "Select a prop first.");
                        next.render = mode;
                    }
                    _ => next = Default::default(),
                }
                if next != item.behavior {
                    self.edit();
                    self.p.items[self.index].behavior = next;
                }
                return Ok(());
            }
            BuildCollections => {
                let Some(dest) = dialog
                    .set_title("Choose a new folder for separate resources")
                    .set_file_name("clothing")
                    .save_file()
                else {
                    return Ok(());
                };
                let name = dest
                    .file_name()
                    .and_then(|v| v.to_str())
                    .context("Choose a folder name")?;
                let parent = dest.parent().context("Choose a folder")?;
                let Some(enhanced) = t.enhanced_for_build() else {
                    return Ok(());
                };
                let _snapshot = crate::snapshot::begin();
                let (_scratch, build, _) = t.check_fivem_export(&self.p)?;
                let out = publish::export_collections(
                    parent,
                    name,
                    &build,
                    t.inspector,
                    enhanced.as_deref(),
                )?;
                self.message = format!("Built separate resources in {}", out.display());
                t.record_output(out);
            }
            BuildMarked | MarkedZip => return self.build_marked(matches!(action, MarkedZip)),
            CopyFit => {
                let fit = bulk::Fitting::read(
                    self.p
                        .items
                        .get(self.index)
                        .context("Select a garment first.")?,
                )?;
                let changes = fit.changes(&self.p.items, &t.selected)?;
                let count = changes.len();
                if count > 0 {
                    self.edit();
                    for (i, tags) in changes {
                        self.p.items[i].tags = tags;
                    }
                    self.load();
                }
                self.message = format!("Updated fit on {count} marked garments.");
                return Ok(());
            }
            TryHair => {
                ensure!(!t.bulk_only, "Enable marked layers first.");
                let hair = matching_hair(&self.p.items, &t.selected, &t.hidden_layers, self.index)?;
                let mut selected = t.selected.clone();
                selected.insert(hair);
                ensure!(
                    selected.len()
                        + usize::from(!selected.contains(&self.index))
                        + t.visible_bodies()
                        <= 32,
                    "Unmark a layer before adding hair."
                );
                let mut visible = t.visible_marks();
                visible.insert(hair);
                switched_items(&self.p.items, &visible, self.index)?;
                t.hidden_layers.remove(&hair);
                t.selected = selected;
                t.preview_rules = true;
                t.frames.clear();
                t.frame = 0;
                t.alt = 0;
                t.only_active = false;
                t.hair = false;
                self.message = format!(
                    "Previewing {}. Unmark in Outfit to remove.",
                    asset_leaf(&self.p.items[hair].model)
                );
            }
            Fit(_) | HideHair => {
                let mut item = self.p.items[self.index].clone();
                match action {
                    Fit(step) => {
                        let height = item.slot == "feet";
                        let value = if height {
                            item.heel_height()
                        } else {
                            item.hair_scale()
                        };
                        let amount = if step == 0 {
                            None
                        } else {
                            Some(
                                ((value.unwrap_or(0.) * 100.).round() + step as f32).clamp(
                                    if height { -300. } else { -100. },
                                    if height { 300. } else { 100. },
                                ) / 100.,
                            )
                        };
                        if height {
                            item.set_heel_height(amount)?;
                            self.floor = true;
                        } else {
                            item.set_hair_scale(amount)?
                        }
                    }
                    _ => {
                        item.set_hides_hair(!item.hides_hair());
                        if !t.bulk_only
                            && t.visible_marks().iter().any(|&idx| {
                                self.p.items.get(idx).is_some_and(|layer| {
                                    layer.slot == "hair"
                                        && layer.gender == item.gender
                                        && !layer.alternates.is_empty()
                                })
                            })
                        {
                            t.preview_rules = true;
                        }
                    }
                }
                self.edit();
                self.p.items[self.index] = item;
            }
            ReplaceEmbedded(_) | RenameEmbedded => {
                ensure!(t.frames.is_empty(), "Close the frame sequence first.");
                let alternate = t.alt;
                let source =
                    PathBuf::from(t.lod_model.as_deref().context("Select a drawable first")?);
                let item = &mut self.p.items[self.index];
                ensure!(
                    !item.reserved_drawable && Path::new(drawable_slot(item, alternate)?) == source,
                    "Select an editable garment model."
                );
                let picker = dialog.add_filter("Texture images", &["png", "jpg", "jpeg", "dds"]);
                let mut renames = std::collections::BTreeMap::new();
                let changes = if matches!(action, RenameEmbedded) {
                    let old = t
                        .embedded_names
                        .get(t.embedded_entry)
                        .context("Select a texture")?;
                    let Some(new) = t.embedded_draft.take() else {
                        t.embedded_draft = Some(String::new());
                        self.message =
                            format!("Rename {old}. Enter saves a new YDD. Escape cancels.");
                        return Ok(());
                    };
                    ensure!(
                        !new.is_empty() && new != *old,
                        "Enter a different texture name."
                    );
                    renames.insert(old.clone(), new);
                    std::collections::BTreeMap::new()
                } else if matches!(action, ReplaceEmbedded(true)) {
                    let Some(paths) = picker
                        .set_title("Select named images or extracted textures beside names.json")
                        .pick_files()
                    else {
                        return Ok(());
                    };
                    texture::embedded_selection(&paths)?
                } else {
                    let name = t
                        .embedded_names
                        .get(t.embedded_entry)
                        .context("Select a texture")?;
                    let Some(path) = picker.set_title(format!("Replace {name}")).pick_file() else {
                        return Ok(());
                    };
                    std::collections::BTreeMap::from([(name.clone(), path)])
                };
                let Some(dest) = FileDialog::new()
                    .add_filter("Drawable", &["ydd"])
                    .set_title("Save edited model as a new YDD")
                    .set_file_name(format!(
                        "{}_edited.ydd",
                        source.file_stem().unwrap_or_default().to_string_lossy()
                    ))
                    .save_file()
                else {
                    return Ok(());
                };
                ensure!(!dest.try_exists()?, "Choose a new YDD file.");
                texture::edit_embedded_copy(&source, &dest, &changes, &renames)?;
                self.edit();
                *drawable_slot(&mut self.p.items[self.index], alternate)? =
                    dest.to_string_lossy().into_owned();
                texture::remap_settings(
                    &mut self.p.items[self.index],
                    alternate.checked_sub(1),
                    &renames,
                );
                self.message = format!(
                    "Updated {} embedded textures. Undo restores the original model.",
                    changes.len() + renames.len()
                );
            }
            Embedded(optimize) => {
                ensure!(t.frames.is_empty(), "Close the frame sequence first.");
                let alternate = t.alt;
                let source =
                    PathBuf::from(t.lod_model.as_deref().context("Select a drawable first")?);
                let names = texture::TextureEditor::entries(&source)?;
                ensure!(!names.is_empty(), "No embedded textures in this model.");
                if optimize {
                    let protected = crate::pack_optimise::optimisation_preflight(
                        self.path.as_deref(), &self.p.items,
                    )?;
                    let (stage, folder) = crate::pack_optimise::project_stage(self.path.as_deref())?;
                    let name = source.file_name().context("Missing model filename")?;
                    let dest = folder.join(name).into_os_string().into_string()
                        .map_err(|_| anyhow::anyhow!("Invalid model path"))?;
                    let limit = self.p.texture_limit.unwrap_or(1024);
                    let count = texture::optimize_embedded(&source, &stage.path().join(name), limit)?;
                    if count == 0 {
                        self.message =
                            format!("All embedded textures already fit within {limit} pixels.");
                        return Ok(());
                    }
                    drawable_slot(&mut self.p.items[self.index], alternate)?;
                    crate::pack_optimise::publish_stage(stage.path(), &folder)?;
                    if stage.path() == folder {
                        self.generated_variations.push(stage);
                    }
                    self.apply_optimised_rows([self.index], &protected, |item| {
                        *drawable_slot(item, alternate)? = dest.clone();
                        Ok(())
                    })?;
                    self.load();
                    self.message = format!(
                        "Optimised {count} embedded textures. Undo restores the original model."
                    );
                } else {
                    let Some(dest) = dialog
                        .set_title("Choose a new folder for embedded PNGs")
                        .set_file_name("embedded_textures")
                        .save_file()
                    else {
                        return Ok(());
                    };
                    ensure!(!dest.try_exists()?, "Choose a new folder.");
                    let stage = tempfile::tempdir_in(dest.parent().context("Choose a folder")?)?;
                    for index in 0..names.len() {
                        texture::TextureEditor::open_entry(&source, index)?
                            .export_png(&stage.path().join(format!("texture_{index:03}.png")))?;
                    }
                    std::fs::write(
                        stage.path().join("names.json"),
                        serde_json::to_vec_pretty(&names)?,
                    )?;
                    crate::project::publish_directory(stage.path(), &dest)?;
                    self.tools.record_output(dest);
                    self.message = format!(
                        "Exported {} embedded textures and their names.",
                        names.len()
                    );
                }
                return Ok(());
            }
            ExactSize(embedded, encoding) => {
                let values = encoding
                    .dimensions
                    .map(|size| size.map(|n| n.to_string()))
                    .unwrap_or_default();
                t.size_draft = Some(SizeDraft {
                    embedded,
                    encoding,
                    values,
                    axis: 0,
                    replace: true,
                });
                return Ok(());
            }
            SizeKey(key) => {
                let draft = t.size_draft.as_mut().context("Choose Exact size first.")?;
                match key {
                    'x' => t.size_draft = None,
                    't' => {
                        draft.axis ^= 1;
                        draft.replace = true;
                    }
                    'b' => {
                        draft.values[draft.axis].pop();
                        draft.replace = false;
                    }
                    '0'..='9' => {
                        let field = &mut draft.values[draft.axis];
                        if draft.replace {
                            field.clear();
                            draft.replace = false;
                        }
                        ensure!(field.len() < 4, "Enter at most four digits.");
                        field.push(key);
                    }
                    'e' => {
                        let dimension = |s: &str| {
                            s.parse::<u32>()
                                .ok()
                                .filter(|n| (1..=4096).contains(n))
                                .context("Enter width and height from 1 to 4096 px.")
                        };
                        let size = [dimension(&draft.values[0])?, dimension(&draft.values[1])?];
                        let next = Encode(
                            draft.embedded,
                            pack::Encoding {
                                dimensions: Some(size),
                                ..draft.encoding
                            },
                        );
                        return self.tool(next);
                    }
                    _ => {}
                }
                return Ok(());
            }
            EncodingPanel(embedded) => {
                t.encoding_panel = (t.encoding_panel != Some(embedded)).then_some(embedded);
                return Ok(());
            }
            Encode(embedded, next) => {
                let alternate = t.alt;
                ensure!(
                    next.dimensions
                        .is_none_or(|size| size.iter().all(|n| (1..=4096).contains(n))),
                    "Choose dimensions from 1 to 4096 px."
                );
                ensure!(
                    next.mip_levels.is_none_or(|n| (1..=15).contains(&n)),
                    "Choose 1 to 15 mip levels."
                );
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                let name = if embedded {
                    let model = encoding_model(item, alternate).context("Select a valid model.")?;
                    ensure!(
                        t.frames.is_empty()
                            && t.lod_model.as_ref() == Some(model)
                            && Path::new(model)
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case("ydd")),
                        "Select a YDD model."
                    );
                    let name = t
                        .embedded_names
                        .get(t.embedded_entry)
                        .context("Select an embedded texture.")?;
                    ensure!(
                        !name.trim().is_empty()
                            && t.embedded_names
                                .iter()
                                .filter(|n| n.eq_ignore_ascii_case(name))
                                .count()
                                == 1,
                        "Choose an embedded texture with a unique name."
                    );
                    Some(name.clone())
                } else {
                    ensure!(
                        item.textures
                            .get(self.texture)
                            .and_then(|p| Path::new(p).extension())
                            .is_some_and(|e| e.eq_ignore_ascii_case("ytd")),
                        "Select a YTD variation."
                    );
                    None
                };
                let current = match &name {
                    Some(key) => embedded_encoding(item, alternate, key),
                    None => item.build_ytd_encoding.get(&self.texture),
                };
                let setting = (next != pack::Encoding::default()).then_some(next);
                if current.copied() != setting {
                    self.edit();
                    let item = &mut self.p.items[self.index];
                    match (name, setting) {
                        (Some(key), Some(value)) => {
                            if alternate == 0 {
                                item.build_embedded_encoding.insert(key, value);
                            } else {
                                item.build_alternate_encoding
                                    .entry(alternate - 1)
                                    .or_default()
                                    .insert(key, value);
                            }
                        }
                        (Some(key), None) => {
                            if alternate == 0 {
                                item.build_embedded_encoding.remove(&key);
                            } else if let Some(map) =
                                item.build_alternate_encoding.get_mut(&(alternate - 1))
                            {
                                map.remove(&key);
                                if map.is_empty() {
                                    item.build_alternate_encoding.remove(&(alternate - 1));
                                }
                            }
                        }
                        (None, Some(value)) => {
                            item.build_ytd_encoding.insert(self.texture, value);
                        }
                        (None, None) => {
                            item.build_ytd_encoding.remove(&self.texture);
                        }
                    }
                }
                self.message = "Legacy export encoding updated. Source unchanged.".into();
                return Ok(());
            }
            BuildEmbeddedLimit(enable) => {
                let slot = t.alt;
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                ensure!(
                    encoding_model(item, slot).is_some_and(|m| t.lod_model.as_ref() == Some(m)),
                    "Select a valid model."
                );
                let name = t
                    .embedded_names
                    .get(t.embedded_entry)
                    .context("Select an embedded texture.")?
                    .clone();
                ensure!(
                    t.embedded_names.iter().filter(|n| **n == name).count() == 1,
                    "Multiple embedded textures have this name."
                );
                let limit = self.p.texture_limit.unwrap_or(1024);
                ensure!(matches!(limit, 512 | 1024 | 2048), "Invalid export size.");
                let current = if slot == 0 {
                    item.build_embedded_limits.get(&name)
                } else {
                    item.build_alternate_limits
                        .get(&(slot - 1))
                        .and_then(|v| v.entries.get(&name))
                };
                if current.copied() != enable.then_some(limit) {
                    self.edit();
                    let item = &mut self.p.items[self.index];
                    let settings = if slot == 0 {
                        &mut item.build_embedded_limits
                    } else {
                        &mut item
                            .build_alternate_limits
                            .entry(slot - 1)
                            .or_default()
                            .entries
                    };
                    if enable {
                        settings.insert(name.clone(), limit);
                    } else {
                        settings.remove(&name);
                    }
                    item.build_alternate_limits.retain(|_, v| !v.is_empty());
                }
                self.message = if enable {
                    format!("{name} will export at up to {limit} px.")
                } else {
                    format!("{name} follows the model default.")
                };
                return Ok(());
            }
            BuildYddLimit(enable) => {
                let slot = t.alt;
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                let limit = self.p.texture_limit.unwrap_or(1024);
                ensure!(matches!(limit, 512 | 1024 | 2048), "Invalid export size.");
                let value = enable.then_some(limit);
                ensure!(
                    encoding_model(item, slot).is_some_and(|m| t.lod_model.as_ref() == Some(m)),
                    "Select a valid model."
                );
                let (current, entries) = if slot == 0 {
                    (item.build_ydd_limit, !item.build_embedded_limits.is_empty())
                } else {
                    item.build_alternate_limits
                        .get(&(slot - 1))
                        .map_or((None, false), |v| (v.model, !v.entries.is_empty()))
                };
                if current != value || (!enable && entries) {
                    self.edit();
                    let item = &mut self.p.items[self.index];
                    if slot == 0 {
                        item.build_ydd_limit = value;
                        if !enable {
                            item.build_embedded_limits.clear();
                        }
                    } else if enable {
                        item.build_alternate_limits
                            .entry(slot - 1)
                            .or_default()
                            .model = value;
                    } else {
                        item.build_alternate_limits.remove(&(slot - 1));
                    }
                    item.build_alternate_limits.retain(|_, v| !v.is_empty());
                }
                self.message = if enable {
                    format!(
                        "Selected model default set to {limit} px. Individual limits take priority."
                    )
                } else {
                    "Model size limits cleared.".into()
                };
                return Ok(());
            }
            BuildYtdLimit(enable) => {
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first.")?;
                ensure!(
                    self.texture < item.textures.len(),
                    "Select a texture variation."
                );
                let limit = self.p.texture_limit.unwrap_or(1024);
                ensure!(matches!(limit, 512 | 1024 | 2048), "Invalid export size.");
                if item.build_ytd_limits.get(&self.texture).copied() != enable.then_some(limit) {
                    self.edit();
                    let settings = &mut self.p.items[self.index].build_ytd_limits;
                    if enable {
                        settings.insert(self.texture, limit);
                    } else {
                        settings.remove(&self.texture);
                    }
                }
                self.message = if enable {
                    format!(
                        "Legacy export limits variation {} to {limit} px. Source unchanged.",
                        self.texture + 1
                    )
                } else {
                    "Variation size limit cleared.".into()
                };
                return Ok(());
            }
            ShowMapLimits => {
                t.show_map_limits = !t.show_map_limits;
                return Ok(());
            }
            ToggleYtdAdvice | ToggleEmbeddedAdvice => {
                self.edit_preserving_review();
                let muted = if matches!(action, ToggleYtdAdvice) {
                    &mut self.p.mute_ytd_advice
                } else {
                    &mut self.p.mute_embedded_advice
                };
                *muted = !*muted;
                self.message = "Texture advice changed.".into();
                return Ok(());
            }
            MapLimit(role, limit) => {
                ensure!(
                    role < 3 && matches!(limit, None | Some(512 | 1024 | 2048 | 4096)),
                    "Invalid map warning limit"
                );
                if self.p.map_limits[role] != limit {
                    self.edit_preserving_review();
                    self.p.map_limits[role] = limit;
                    self.message = "Texture warnings changed.".into();
                }
                return Ok(());
            }
            TextureLimit(limit) => {
                ensure!(matches!(limit, 512 | 1024 | 2048), "Invalid texture limit");
                if self.p.texture_limit != Some(limit) {
                    self.edit_preserving_review();
                    self.p.texture_limit = Some(limit);
                }
                return Ok(());
            }
            RepairOverrides | RepairOne(_) => {
                let mut cache = crate::override_check::OverrideCheck::default();
                let mut changes = Vec::new();
                let rows = match action {
                    RepairOne(index) => BTreeSet::from([index]),
                    _ if t.selected.is_empty() => BTreeSet::from([self.index]),
                    _ => t.selected.clone(),
                };
                for idx in rows {
                    progress::checkpoint()?;
                    let item = self.p.items.get(idx).context("Select a garment first.")?;
                    for setting in cache.stale(item)? {
                        changes.push((idx, setting));
                    }
                }
                let count = changes.len();
                if count > 0 {
                    progress::begin_commit()?;
                    self.edit();
                    for (idx, setting) in changes {
                        setting.clear(&mut self.p.items[idx]);
                    }
                    self.message =
                        format!("Removed {count} unmatched texture overrides. Ctrl+Z to undo.");
                } else {
                    self.message = "All texture overrides match.".into();
                }
                return Ok(());
            }
            CopyVariation | CopyEmbedded | CopyAllVariations => return self.copy_encoding(action),
            ApplyMapLimits(enable) => {
                let limits = enable.then(|| self.p.check_limits().0);
                let mut rows = t.selected.clone();
                if rows.is_empty() {
                    rows.insert(self.index);
                }
                ensure!(
                    rows.iter().all(|&idx| idx < self.p.items.len()),
                    "Select a garment first."
                );
                rows.retain(|&idx| {
                    let item = &self.p.items[idx];
                    !item.reserved_drawable && item.build_map_limits != limits
                });
                if !rows.is_empty() {
                    let lines = rows
                        .iter()
                        .map(|&idx| {
                            let item = &self.p.items[idx];
                            format!(
                                "Row {} · {} · {} {}",
                                idx + 1,
                                item.model,
                                item.textures.len(),
                                if item.textures.len() == 1 { "colour" } else { "colours" }
                            )
                        })
                        .collect::<Vec<_>>();
                    let change = limits.map_or_else(
                        || "Clear export limits".to_owned(),
                        |[a, b, c]| format!("Diffuse {a}px · Normal {b}px · Specular {c}px"),
                    );
                    if !confirm_batch(
                        "Preview export limits",
                        format!(
                            "{change} · {} {} · Explicit sizes take priority",
                            rows.len(),
                            if rows.len() == 1 { "garment" } else { "garments" }
                        ),
                        lines,
                        &BTreeMap::new(),
                    ) {
                        return Ok(());
                    }
                    progress::begin_commit()?;
                    self.edit();
                    for &idx in &rows {
                        self.p.items[idx].build_map_limits = limits;
                    }
                }
                self.message = match rows.len() {
                    0 => "No changes. Selected rows are reserved or already use these export limits.".into(),
                    1 => "Updated export limits for 1 garment. Ctrl+Z to undo.".into(),
                    n => format!("Updated export limits for {n} garments. Ctrl+Z to undo."),
                };
                return Ok(());
            }
            AutoCompress(enable) => {
                let mut rows = t.selected.clone();
                if rows.is_empty() {
                    rows.insert(self.index);
                }
                ensure!(
                    rows.iter().all(|&idx| idx < self.p.items.len()),
                    "Select a garment first."
                );
                rows.retain(|&idx| {
                    !self.p.items[idx].reserved_drawable
                        && self.p.items[idx].auto_compress != enable
                });
                if !rows.is_empty() {
                    self.edit();
                    for &idx in &rows {
                        self.p.items[idx].auto_compress = enable;
                    }
                }
                self.message = format!(
                    "Updated automatic DXT compression for {} garments. Explicit formats take priority.",
                    rows.len()
                );
                return Ok(());
            }
            OptimisePack => return self.optimise_pack(),
            Batch | BatchModels | BatchResources | OptimizeOne(_) | ResizeIssue(_) => {
                use texture::ResizeScope;
                let scope = match action {
                    Batch => ResizeScope::Dictionaries,
                    BatchModels => ResizeScope::Models,
                    _ => ResizeScope::Both,
                };
                let marked = match action {
                    OptimizeOne(idx) | ResizeIssue(idx) => {
                        t.edit_targets(Some(idx), self.index, self.p.items.len())?
                    }
                    BatchModels => t.selected.clone(),
                    _ => t.edit_targets(None, self.index, self.p.items.len())?,
                };
                ensure!(!marked.is_empty(), "Mark garments first.");
                let (limits, description) = if matches!(action, ResizeIssue(_)) {
                    let [diffuse, normal, specular] = self.p.check_limits().0;
                    (
                        texture::ResizeLimits::Maps([diffuse, normal, specular]),
                        format!("Diffuse {diffuse}px · Normal {normal}px · Specular {specular}px"),
                    )
                } else {
                    let limit = self.p.texture_limit.unwrap_or(1024);
                    (texture::ResizeLimits::Uniform(limit), format!("{limit}px"))
                };
                let plan = texture::resize_plan(&self.p.items, &marked, limits, scope)?;
                if plan.rows.is_empty() {
                    self.message = "No textures need resizing.".into();
                    return Ok(());
                }
                let title = if matches!(action, Batch) {
                    "Preview texture copies"
                } else {
                    "Preview texture changes"
                };
                if !confirm_batch(
                    title,
                    format!(
                        "{} files · {} maps over the limit · {description}",
                        plan.inputs.len(),
                        plan.rows.len()
                    ),
                    plan.rows,
                    &plan.inputs,
                ) {
                    return Ok(());
                }
                let (scratch, dest, protected) =
                    crate::pack_optimise::batch_destination(self.path.as_deref(), &self.p.items)?;
                let copies = texture::apply_resize_plan(&plan.inputs, &dest, limits)?;
                if copies.is_empty() {
                    self.message = "No textures needed resizing.".into();
                    return Ok(());
                }
                self.generated_variations.extend(scratch);
                self.apply_optimised_rows(marked, &protected, |item| {
                    texture::assign_resources(item, &copies);
                    Ok(())
                })?;
                self.load();
                self.message = format!(
                    "Optimised {} files. Undo restores the original paths.",
                    copies.len()
                );
                return Ok(());
            }
            SplitTextures | SplitAll | SplitOne(_) => {
                anyhow::ensure!(self.p.addon, "Splitting requires an add-on project.");
                let indices = if let SplitOne(index) = action {
                    BTreeSet::from([index])
                } else if matches!(action, SplitAll) {
                    let rows = overflow_rows(&self.p.items);
                    if rows.is_empty() {
                        self.message = "All garments fit within 26 textures.".into();
                        return Ok(());
                    }
                    rows
                } else if t.selected.is_empty() {
                    BTreeSet::from([self.index])
                } else {
                    t.selected.clone()
                };
                let plan = bulk::prepare_split(&self.p.items, &indices)?;
                crate::progress::begin_commit()?;
                if plan.is_empty() {
                    self.message = "All selected garments already fit within 26 textures.".into();
                    return Ok(());
                }
                self.edit();
                let added = plan.apply(&mut self.p.items);
                for (idx, variation) in &mut self.tools.variations {
                    if indices.contains(idx) {
                        *variation = (*variation).min(25);
                    }
                }
                self.load();
                self.message =
                    format!("Added {added} drawables. All variations kept. Ctrl+Z to undo.");
                return Ok(());
            }
            AdvancedDuplicates(kind) => return self.scan_advanced_duplicates(kind),
            DuplicateGroups | DuplicateFor(..) | StepDuplicate(_) => {
                let same_pair = matches!(action, DuplicateFor(index, peer)
                    if t.reviewing_duplicates() && [peer, index].contains(&self.index)
                        && t.duplicate_groups[t.duplicate_index] == [peer, index]);
                if let StepDuplicate(previous) = action {
                    let n = t.duplicate_groups.len();
                    ensure!(n > 0, "Inspect duplicate groups first.");
                    let next = (t.duplicate_index + if previous { n - 1 } else { 1 }) % n;
                    ensure!(
                        current_duplicate_group(&self.p.items, &t.duplicate_groups[next]),
                        "This group has changed. Run checks again."
                    );
                    t.duplicate_index = next;
                } else {
                    let groups = if let DuplicateFor(index, peer) = action {
                        let items = &self.p.items;
                        ensure!(
                            peer < index
                                && current_duplicate_group(items, &[peer, index])
                                && audit::digest(&items[peer].model)?
                                    == audit::digest(&items[index].model)?,
                            "This pair has changed. Run checks again."
                        );
                        vec![vec![peer, index]]
                    } else {
                        audit::duplicate_groups(&self.p.items)?
                    };
                    crate::progress::begin_commit()?;
                    if groups.is_empty() {
                        self.message = "No duplicate models found.".into();
                        return Ok(());
                    }
                    t.duplicate_index = 0;
                    t.duplicate_details.clear();
                    t.duplicate_groups = groups;
                }
                let Some(group) = t.duplicate_groups.get(t.duplicate_index) else {
                    self.message = "No duplicate models found.".into();
                    return Ok(());
                };
                self.issues_only = false;
                self.search_input.clear();
                self.slot_picker_open = false;
                for &row in group {
                    let item = &self.p.items[row];
                    self.collapsed_categories.remove(&item.slot);
                    self.collapsed_subfolders.remove(&format!(
                        "{}/{}",
                        item.slot,
                        item.source_group.trim()
                    ));
                }
                if t.before_review.is_none() || t.marked_rows.is_none() {
                    t.before_review = Some(ReviewSelection {
                        selected: std::mem::take(&mut t.selected),
                        variations: t.variations.clone(),
                        hidden: t.hidden_layers.clone(),
                        anchor: t.last_clicked_row,
                        bulk_only: t.bulk_only,
                        rules: t.preview_rules,
                        layout: self.wardrobe.mode,
                    });
                }
                t.last_clicked_row = None;
                t.selected = group.iter().copied().collect();
                t.variations.retain(|i, _| t.selected.contains(i));
                if let Some(detail) = t.duplicate_details.get(t.duplicate_index) {
                    t.variations
                        .extend(group.iter().copied().zip(detail.variations.iter().copied()));
                }
                t.bulk_only = true;
                t.preview_rules = false;
                t.alt = 0;
                // Frame sequences override the selected YDD in compose().
                t.frames.clear();
                t.frame = 0;
                t.folded.remove("Duplicate review");
                t.page = if matches!(action, DuplicateFor(..)) {
                    2
                } else {
                    5
                };
                t.issue_cursor = None;
                self.expanded = false;
                self.index = if let DuplicateFor(index, peer) = action {
                    if same_pair && self.index == index { peer } else { index }
                } else {
                    group[0]
                };
                if same_pair {
                    // The two models have identical geometry. Keep the inspected
                    // detail in place even when automatic fitting is enabled.
                    t.last_selection = Some(self.index);
                } else {
                    self.camera[2] = 1.;
                    self.pan = [0.; 2];
                }
                self.texture = t.preview_variation(&self.p.items, self.index);
                self.message = t.duplicate_notice().context("Missing duplicate group")?;
                self.review_marks();
                self.load();
                return Ok(());
            }
            CleanAll => return self.review_all_duplicates(),
            Deduplicate | CleanGroup => {
                ensure!(
                    self.p.addon,
                    "Exact duplicate cleanup is available for add-on projects."
                );
                let (copies, scope) = if matches!(action, CleanGroup) {
                    let group = t
                        .duplicate_groups
                        .get(t.duplicate_index)
                        .context("Inspect duplicate groups first.")?;
                    ensure!(
                        t.selected.iter().eq(group.iter())
                            && current_duplicate_group(&self.p.items, group),
                        "Marks changed. Select a duplicate group again."
                    );
                    (
                        audit::exact_in_group(&self.p.items, Some(group))?,
                        "in this group",
                    )
                } else {
                    (
                        audit::exact_duplicates(&self.p.items)?,
                        "across the project",
                    )
                };
                return self.review_cleanup(copies, scope);
            }
            Merge => {
                if self.port_review.is_none() {
                    return self.review_marked_merge();
                }
                self.merge_advanced_duplicates()?;
            }
            EditName | EditTextureName | RenameMarked => {
                let numbered = matches!(action, RenameMarked);
                ensure!(
                    !numbered || !t.selected.is_empty(),
                    "Mark garments first with Ctrl+A or Batch."
                );
                let return_page = t.page;
                self.expanded = false;
                self.inspector_collapsed = false;
                t.page = 0;
                t.categories = false;
                let mut draft = catalog::LabelDraft::new(&self.p.items[self.index].labels);
                if matches!(action, EditTextureName) {
                    let item = &self.p.items[self.index];
                    ensure!(
                        self.texture < item.textures.len()
                            && !item.reserved_drawable
                            && !item.reserved_textures.contains(&self.texture),
                        "Select a filled texture first."
                    );
                    t.page = 3;
                    draft.texture = Some(self.texture);
                    draft.value = item.texture_label(self.texture).unwrap_or_default().into();
                }
                if numbered {
                    draft.series = Some(catalog::series::Series::new(&t.selected, return_page));
                    draft.value.clear();
                }
                t.label = Some(draft);
                return Ok(());
            }
            ReviewName(action) => {
                if let Some(series) = t.label.as_mut().and_then(|d| d.series.as_mut()) {
                    series.navigate(action);
                }
                return Ok(());
            }
            NameField(code) => {
                if let Some(draft) = &mut t.label {
                    if let Some(series) = &mut draft.series {
                        series.jump = None;
                    }
                    draft.focus(code);
                }
                return Ok(());
            }
            CancelName => {
                if let Some(series) = t.label.take().and_then(|d| d.series) {
                    t.page = series.return_page;
                }
                return Ok(());
            }
            ApplyName(remove) => {
                if let Some(draft) = t.label.as_ref()
                    && let Some(index) = draft.texture
                {
                    let mut item = self.p.items[self.index].clone();
                    item.set_texture_label(index, if remove { "" } else { &draft.value })?;
                    t.label = None;
                    if item.texture_labels != self.p.items[self.index].texture_labels {
                        self.edit();
                        self.p.items[self.index] = item;
                        self.message = "Texture name updated. Source file unchanged.".into();
                    }
                    return Ok(());
                }
                if let Some(draft) = &t.label
                    && let Some(series) = &draft.series
                {
                    ensure!(!remove, "Use Item to remove a translation.");
                    ensure!(series.jump.is_none(), "Finish choosing a row first.");
                    ensure!(series.count() > 0, "Select at least one name.");
                    ensure!(
                        series.rows.iter().copied().eq(t.selected.iter().copied())
                            && series.rows.last().is_some_and(|&i| i < self.p.items.len()),
                        "Marks changed. Reopen the rename preview."
                    );
                    draft.validate_series(series.rows.len())?;
                    let draft = t.label.take().unwrap();
                    let series = draft.series.as_ref().unwrap();
                    let count = series.count();
                    self.edit();
                    for (offset, &idx) in series.rows.iter().enumerate() {
                        if !series.excluded.contains(&offset) {
                            self.p.items[idx]
                                .labels
                                .insert(draft.language.clone(), draft.numbered_name(offset + 1));
                        }
                    }
                    self.tools.page = series.return_page;
                    self.message = format!("Renamed {count} garments. Ctrl+Z to undo.");
                    return Ok(());
                }
                let labels = &self.p.items[self.index].labels;
                let updated = t
                    .label
                    .as_ref()
                    .context("Choose a garment name first")?
                    .updated(labels, remove)?;
                t.label = None;
                if &updated != labels {
                    self.edit();
                    self.p.items[self.index].labels = updated;
                    self.message = "Catalog name updated. Source filename unchanged.".into();
                }
                return Ok(());
            }
            Categories => {
                t.categories = !t.categories;
                t.marked_categories = false;
                return Ok(());
            }
            MarkedCategories => {
                ensure!(!t.selected.is_empty(), "Mark garments first.");
                t.marked_categories = !t.marked_categories;
                return Ok(());
            }
            Slot(slot) => {
                let rows = if t.categories && t.marked_categories {
                    ensure!(!t.selected.is_empty(), "Mark garments first.");
                    t.selected.clone()
                } else {
                    [self.index].into()
                };
                let (items, count) =
                    bulk::edit_selected(&self.p.items, &rows, bulk::Operation::Category, slot)?;
                t.categories = false;
                t.marked_categories = false;
                if count > 0 {
                    self.edit();
                    for (&idx, item) in rows.iter().zip(items) {
                        self.p.items[idx] = item;
                    }
                }
                self.message = format!("Changed category for {count} of {} garments.", rows.len());
            }
            PresetSave => {
                ensure!(
                    !t.bulk_only || t.selected.is_empty(),
                    "Enable marked layers before saving an outfit."
                );
                let Some(path) = dialog.add_filter("Outfit", &["voutfit"]).save_file() else {
                    return Ok(());
                };
                outfit::save(&path, &self.p.items, &self.outfit_scene())?;
                self.message = "Outfit saved.".into();
                return Ok(());
            }
            PresetLoad => {
                let Some(path) = dialog.add_filter("Outfit", &["voutfit"]).pick_file() else {
                    return Ok(());
                };
                self.open_outfit(&path)?;
                return Ok(());
            }
            ToggleSquareSnap => {
                t.literal_halves = !t.literal_halves;
                return Ok(());
            }
            ListTextures(embedded) => {
                let (path, names) = if embedded {
                    (&t.lod_model, &mut t.embedded_names)
                } else {
                    (&t.dictionary, &mut t.names)
                };
                let path = path.as_deref().context("Select a texture source first")?;
                *names = texture::TextureEditor::entries(Path::new(path))?;
                if embedded && !names.is_empty() {
                    t.embedded_entry = 0;
                    return self.tool(EmbeddedEntry(0));
                }
                if names.is_empty() {
                    self.message = "No textures in this file.".into();
                } else {
                    self.message = format!("{} textures in {}", names.len(), filename(path));
                }
                return Ok(());
            }
            Entry(step) => {
                let file = t
                    .dictionary
                    .as_deref()
                    .context("Attach a YTD to inspect entries.")?;
                if t.names.is_empty() {
                    t.names = texture::TextureEditor::entries(Path::new(file))?;
                }
                ensure!(!t.names.is_empty(), "Empty texture dictionary.");
                let entry =
                    (t.entry as i64 + i64::from(step)).rem_euclid(t.names.len() as i64) as usize;
                let old = t.entry;
                t.entry = entry;
                match self.scene(
                    &self.p.items[self.index],
                    self.p.items[self.index]
                        .textures
                        .get(self.texture)
                        .map(Path::new),
                ) {
                    Ok(v) => {
                        self.view = Some(v.into());
                        self.diagnostic.clear();
                        self.draw();
                    }
                    Err(e) => {
                        self.tools.entry = old;
                        return Err(e);
                    }
                }
                return Ok(());
            }
            Lod | PickLod(_) => {
                ensure!(
                    t.frames.is_empty(),
                    "Close the OBJ sequence to inspect drawable LODs."
                );
                if t.lods.is_empty() {
                    t.lods = preview::Preview::lod_stats(Path::new(
                        t.lod_model.as_deref().context("Select a model")?,
                    ))?;
                }
                ensure!(!t.lods.is_empty(), "No LODs detected.");
                t.lod = match action {
                    PickLod(level) => {
                        ensure!(
                            level.is_none_or(|l| t.lods.iter().any(|r| r.level == l)),
                            "LOD unavailable"
                        );
                        level
                    }
                    _ => t
                        .lods
                        .iter()
                        .map(|r| r.level)
                        .find(|&v| t.lod.is_none_or(|x| v > x)),
                };
                self.load();
                return Ok(());
            }
            Template => {
                let Some(path) = dialog.add_filter("UV template", &["png"]).save_file() else {
                    return Ok(());
                };
                self.view
                    .as_ref()
                    .context("Load a mesh first")?
                    .save_uv_template(&path, 2048, 2048)?;
                self.message = "Saved 2048 × 2048 UV template.".into();
                return Ok(());
            }
            ToggleTransitions => {
                t.show_transitions = !t.show_transitions;
                return Ok(());
            }
            LayerPage(page) => {
                t.layer_page = page;
                return Ok(());
            }
            OutfitSection(section) => {
                if section == 2 {
                    t.motion_panel = !t.motion_panel;
                    t.view_panel = false;
                    return Ok(());
                }
                if section == 1 {
                    t.motion_panel = false;
                    t.view_panel = !t.view_panel;
                    t.more_view = true;
                    return Ok(());
                }
                t.page = 1;
                t.outfit_section = section;
                t.mask_name = None;
                t.cycle_name = None;
                return Ok(());
            }
            ToggleLayer(idx) => {
                ensure!(
                    idx != self.index
                        && idx < self.p.items.len()
                        && (t.preview_pins.contains(&idx)
                            || (!t.bulk_only && t.selected.contains(&idx))),
                    "Select an outfit layer."
                );
                if !t.hidden_layers.insert(idx) {
                    t.hidden_layers.remove(&idx);
                }
                t.only_active = false;
            }
            RestoreLayers => {
                ensure!(
                    !t.bulk_only || !t.preview_pins.is_empty(),
                    "Show marked layers first."
                );
                t.hidden_layers.clear();
                t.only_active = false;
            }
            SelectLayer(idx) | UnmarkLayer(idx) => {
                ensure!(
                    idx < self.p.items.len()
                        && (t.selected.contains(&idx)
                            || (matches!(action, SelectLayer(_)) && t.preview_pins.contains(&idx))),
                    "Layer is no longer available"
                );
                t.hidden_layers.remove(&idx);
                if matches!(action, SelectLayer(_)) {
                    self.query = None;
                    self.index = idx;
                    self.texture = t.preview_variation(&self.p.items, idx);
                } else {
                    t.selected.remove(&idx);
                    t.variations.remove(&idx);
                    if t.selected.is_empty() {
                        t.bulk_only = false;
                    }
                }
            }
            LayerMarked => {
                if t.bulk_only {
                    ensure!(
                        t.selected.len()
                            + t.visible_bodies()
                            + usize::from(!t.selected.contains(&self.index))
                            <= 32,
                        "Reduce the selection to 32 layers including the active item and body."
                    );
                } else {
                    t.preview_rules = false;
                    t.alt = 0;
                }
                t.bulk_only = !t.bulk_only;
            }
            Mark => {
                if t.toggle_mark(self.index) {
                    self.message =
                        "More than 32 layers marked. Preview shows the active garment.".into();
                }
            }
            Clear => t.clear_marks(),
            RenameCurrentGroup | ClearCurrentGroup => {
                let old = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment.")?
                    .source_group
                    .trim()
                    .to_owned();
                anyhow::ensure!(!old.is_empty(), "Select a garment in a group.");
                bulk::check_group_names(&old, &old)?;
                if matches!(action, ClearCurrentGroup) {
                    self.edit();
                    let count = bulk::rename_group(&mut self.p.items, &old, "")?;
                    self.p.rename_catalog_entry(true, &old, "");
                    self.query = None;
                    self.message = format!("Cleared {old} on {count} garments. Ctrl+Z to undo.");
                } else {
                    t.page = 5;
                    t.folded.remove("Tags and groups");
                    t.catalog = None;
                    t.group_catalog = true;
                    t.cancel_tag();
                    t.tag = Some(selected_name(&old));
                    t.rename_tag = Some(old);
                    self.message = "Enter a new group name. Esc cancels.".into();
                }
                return Ok(());
            }
            Tag | SubmitTag | RemoveTag | SetGroup | SetGroupOne(_) | Bulk => {
                use bulk::Operation;
                if matches!(action, Tag | RemoveTag | SetGroup | SetGroupOne(_)) {
                    t.cancel_tag();
                    t.tag_operation = match action {
                        RemoveTag => Operation::Remove,
                        SetGroup => Operation::Group,
                        SetGroupOne(idx) => {
                            ensure!(idx < self.p.items.len(), "Select a garment first.");
                            t.group_target = Some((idx, self.draft_revision));
                            Operation::Group
                        }
                        _ => Operation::Add,
                    };
                    t.tag = Some(ui::TextInput::default());
                    t.page = 5;
                    t.folded.remove("Tags and groups");
                    return Ok(());
                }
                let op = if matches!(action, Bulk) {
                    Operation::Flip
                } else {
                    t.tag_operation
                };
                let single = if matches!(action, SubmitTag) {
                    ensure!(t.tag.is_some(), "Reopen the tag or group editor.");
                    if let Some((idx, revision)) = t.group_target {
                        ensure!(
                            revision == self.draft_revision,
                            "Project changed. Reopen the garment menu."
                        );
                        Some(idx)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let indices = t.edit_targets(single, self.index, self.p.items.len())?;
                let (items, count) = bulk::edit_selected(
                    &self.p.items,
                    &indices,
                    op,
                    t.tag_text(),
                )?;
                t.cancel_tag();
                if count > 0 {
                    self.edit();
                    for (&idx, item) in indices.iter().zip(items) {
                        self.p.items[idx] = item;
                    }
                }
                self.message = format!("Updated {count} of {} garments.", indices.len());
                return Ok(());
            }
            Group => {
                t.reset_selection();
                self.edit();
                self.p.items.sort_by(|a, b| {
                    (&a.source_group, &a.gender, &a.slot, a.index).cmp(&(
                        &b.source_group,
                        &b.gender,
                        &b.slot,
                        b.index,
                    ))
                });
            }
            PinTexture | CompareTextures => {
                let source = (
                    t.dictionary
                        .clone()
                        .context("Select a YTD texture first.")?,
                    t.entry,
                );
                if matches!(action, PinTexture) {
                    self.message =
                        "Texture pinned. Select another variation, then Compare textures.".into();
                    t.reference = Some(source);
                } else {
                    let reference = t.reference.as_ref().context("Pin a texture first.")?;
                    t.comparison = Some(TextureComparison::load(reference, &source)?);
                    self.message =
                        "Pinned texture on the left, current texture on the right.".into();
                }
                return Ok(());
            }
            CloseComparison => {
                t.comparison = None;
                return Ok(());
            }
            Difference => {
                if let Some(view) = &mut t.comparison {
                    view.show_difference = !view.show_difference;
                }
                return Ok(());
            }
            GroundShadow => {
                t.ground_shadow = !t.ground_shadow;
                self.queue_preview();
                return Ok(());
            }
            GameCapture => {
                if let Some(path) = dialog
                    .set_title("Compare game screenshot")
                    .add_filter("Screenshot", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                {
                    self.compare_game_capture(&path)?;
                }
                return Ok(());
            }
            Pin | PinScene | SideBySide | Wipe => {
                if matches!(action, Pin | PinScene) || t.pinned.is_none() {
                    let frame = self.frame.clone().context("Load a model first")?;
                    t.linked_pin = if matches!(action, PinScene) {
                        let view = self.view.as_ref().context("Load a 3D garment first")?;
                        ensure!(view.has_geometry(), "Load a 3D garment first");
                        Some(crate::viewport_overlay::LinkedPin::new(view.0.clone()))
                    } else {
                        None
                    };
                    t.pinned_fit = Some(if t.linked_pin.is_some() {
                        frame.clone()
                    } else {
                        comparison_still(&frame)
                    });
                    t.pinned_label = format!(
                        "{} · colour {}",
                        crate::filename(&self.p.items[self.index].model),
                        self.texture + 1
                    );
                    t.pinned = Some(frame);
                }
                t.comparing = false;
                t.dragging_wipe = false;
                if matches!(action, Wipe) {
                    t.side_by_side = false;
                    t.wipe = t.wipe.is_none().then_some(0.5);
                    self.message = if t.wipe.is_some() {
                        "Pinned left · Live right · Drag or use Shift+Left/Right · Esc to close"
                    } else {
                        "Live view."
                    }
                    .into();
                    return Ok(());
                }
                t.wipe = None;
                if matches!(action, PinScene) {
                    t.side_by_side = true;
                    t.view_panel = false;
                    self.message = "3D reference pinned. Both cameras align after dragging.".into();
                    return Ok(());
                }
                if matches!(action, Pin) {
                    self.message = "Pinned current render for comparison.".into();
                    return Ok(());
                }
                t.side_by_side = !t.side_by_side;
                self.message = if t.side_by_side {
                    "Pinned on the left. Drag the live model on the right. Esc closes comparison."
                } else {
                    "Live view. The reference is still pinned."
                }
                .into();
                return Ok(());
            }
            ClearPin => {
                t.wipe = None;
                t.dragging_wipe = false;
                t.side_by_side = false;
                t.comparing = false;
                t.linked_pin = None;
                t.pinned = None;
                t.pinned_fit = None;
                self.message = "Reference cleared.".into();
                return Ok(());
            }
            ShowPinned => {
                t.wipe = None;
                t.dragging_wipe = false;
                t.side_by_side = false;
                t.comparing = !t.comparing;
                if t.comparing {
                    t.view_panel = false;
                    self.message = "Pinned reference · Press Esc to return to the live garment.".into();
                } else {
                    self.message = "Live view. The reference is still pinned.".into();
                }
                return Ok(());
            }
            FaceTemplate | FaceLoad | FaceClear | FaceStep(_) => {
                if matches!(action, FaceClear) {
                    t.face = FaceSession::default();
                    self.load();
                    return Ok(());
                }
                let v = self.view.as_mut().context("Load a rigged preview first.")?;
                let clip = t
                    .library
                    .as_ref()
                    .and_then(|lib| lib.clips().get(t.clip))
                    .context("Select a facial clip.")?;
                if let FaceStep(delta) = action {
                    let count = t.face.choices.len();
                    ensure!(count > 1, "Load a YED with multiple matching expressions.");
                    let next = (t.face.index as isize + delta as isize).rem_euclid(count as isize)
                        as usize;
                    v.animation = Some(v.retarget_facial_clip(clip, &t.face.choices[next])?);
                    t.face.index = next;
                    t.face.selected.insert(t.clip, next);
                    self.queue_preview();
                    self.message = format!("Expression {} of {count}", next + 1);
                    return Ok(());
                }
                let dialog = if matches!(action, FaceTemplate) {
                    dialog.add_filter("Face rig bindings", &["json"])
                } else {
                    dialog.add_filter("Face map or Legacy expression dictionary", &["json", "yed"])
                };
                if matches!(action, FaceTemplate) {
                    if let Some(path) = dialog.set_file_name("face-map.json").save_file() {
                        preview::animation::FacialRetarget::template(clip, v, &path)?;
                        self.message="Matching tags are filled in. Edit targets in JSON, then choose Load face map. Missing rig tags use unique bone names.".into();
                    }
                } else if let Some(path) = dialog.pick_file() {
                    let mut face = FaceSession {
                        source: Some(preview::animation::FacialRetarget::open(&path)?),
                        ..Default::default()
                    };
                    face.apply(t.clip, clip, v)?;
                    t.face = face;
                    self.queue_preview();
                    self.message = "Face map loaded for compatible clips.".into();
                }
                return Ok(());
            }
            BrowseMotionPresets => {
                ensure!(self.view.is_some(), "Load an outfit first");
                let female = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?
                    .gender
                    == "female";
                t.motion_presets = motion_slots::catalogue(&motion_slots::directory(female)?)?;
                self.palette = Some(crate::shortcuts::Palette::prompt("Presets > "));
                return Ok(());
            }
            BrowseClips => {
                ensure!(self.view.is_some(), "Load an outfit first");
                self.palette = Some(crate::shortcuts::Palette::prompt("Clips > "));
                return Ok(());
            }
            Clips | LoadRun | LoadMotion(_) | ClipStep(_) | ClipSeek(_) | ClipClear => {
                let view = self.view.as_mut().context("Load an outfit first")?;
                t.playing = None;
                match action {
                    Clips | LoadRun | LoadMotion(_) => {
                        let run = matches!(action, LoadRun | LoadMotion(_));
                        let female = self.p.items[self.index].gender == "female";
                        let (library, index, source) = if run {
                            let (library, index) =
                                preview::animation::AnimationLibrary::bundled_motion(
                                    female,
                                    if let LoadMotion(name) = action {
                                        name
                                    } else {
                                        "run_up"
                                    },
                                )?;
                            ensure!(
                                view.animation_matches(&library.clips()[index]) > 0,
                                "Run needs a compatible character skeleton."
                            );
                            (library, index, None)
                        } else {
                            let Some(file) = dialog
                                .set_title("Select YCD or CodeWalker XML")
                                .add_filter("Animation clips", &["ycd", "xml"])
                                .pick_file()
                            else {
                                return Ok(());
                            };
                            let (library, source) = motion_slots::Source::import(&file)?;
                            let index = view
                                .preferred_clip(library.clips())
                                .or_else(|| {
                                    library.clips().iter().position(|c| {
                                        c.has_facial_tracks() && view.rig_stats().bones > 0
                                    })
                                })
                                .context(
                                    "No clip matches this outfit’s skeleton or UV materials.",
                                )?;
                            (library, index, source)
                        };
                        t.motion_source = source;
                        t.run_female = run.then_some(female);
                        for m in view.uv_materials() {
                            view.set_animation_uv_binding(m, None)?;
                        }
                        t.uv_material = 0;
                        t.library = Some(library);
                        t.clip = index;
                        t.phase = Some(0.);
                        t.frames.clear();
                        t.frame = 0;
                    }
                    ClipClear => {
                        t.run_female = None;
                        t.motion_source = None;
                        t.library = None;
                        t.phase = None;
                        t.clip = 0;
                    }
                    ClipStep(step) => {
                        // Stepping within the bundled dictionary must retain its
                        // gender so sync_asset can resolve this name on the next rig.
                        let count = t
                            .library
                            .as_ref()
                            .context("Load a clip library first")?
                            .clips()
                            .len();
                        t.clip = (t.clip as i64 + step as i64).rem_euclid(count as i64) as usize;
                        t.phase = Some(0.);
                    }
                    ClipSeek(delta) => {
                        t.phase = Some((t.phase.unwrap_or_default() + delta).rem_euclid(1.))
                    }
                    _ => unreachable!(),
                }
                if !matches!(action, ClipSeek(_)) {
                    if !matches!(action, ClipStep(_)) {
                        t.face = FaceSession::default();
                    }
                    t.face.switch(
                        t.clip,
                        t.library.as_ref().and_then(|lib| lib.clips().get(t.clip)),
                        view,
                    );
                }
                view.pose_phase = t.phase;
                if matches!(action, LoadRun | LoadMotion(_)) {
                    t.phase_start = 0.;
                    t.playing = Some(std::time::Instant::now());
                }
                self.queue_preview();
                return Ok(());
            }
            PlaybackSpeed(speed) => {
                t.motion_speed = speed;
                if t.playing.is_some() {
                    t.phase_start = t.phase.unwrap_or_default();
                    t.playing = Some(std::time::Instant::now());
                }
                self.message = speed.label().into();
                return Ok(());
            }
            SaveMotionPreset => {
                let female = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?
                    .gender
                    == "female";
                let clip = t
                    .library
                    .as_ref()
                    .and_then(|lib| lib.clips().get(t.clip))
                    .context("Select a movement first")?;
                ensure!(
                    self.view
                        .as_ref()
                        .is_some_and(|v| if clip.fitting_pose().is_some() {
                            v.supports_fitting_pose()
                        } else {
                            v.animation_matches(clip) > 0
                        }),
                    "Choose a clip that moves this character’s skeleton."
                );
                let source = if let Some(pose) = clip.fitting_pose() {
                    motion_slots::Source::fitting(female, pose)
                } else if t.run_female == Some(female) {
                    motion_slots::Source::bundled(female)
                } else {
                    t.motion_source
                        .clone()
                        .context("Choose a bundled movement or import a YCD or XML up to 256 MiB")?
                };
                let phase = t.phase.unwrap_or_default();
                let seconds = phase * clip.duration();
                let name: String = clip
                    .name()
                    .chars()
                    .take(64)
                    .map(|c| {
                        if c.is_alphanumeric() || c == '-' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let Some(path) = dialog
                    .set_title("Save motion preset")
                    .set_directory(motion_slots::directory(female)?)
                    .add_filter("Motion preset", &["vmotion"])
                    .set_file_name(format!("{name} - {seconds:.3}s.vmotion"))
                    .save_file()
                else {
                    return Ok(());
                };
                source.save_preset(&path, female, t.clip, phase)?;
                self.message = format!("Saved {} at {seconds:.2} s", clip.name());
                return Ok(());
            }
            SaveMotion(pose) | ResetMotion(pose) => {
                let gender = &self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?
                    .gender;
                let path = motion_slots::location(gender == "female", pose)?;
                if matches!(action, ResetMotion(_)) {
                    motion_slots::reset(&path)?;
                    self.message = format!(
                        "{pose:?} reset for {gender} characters. Select the pose to use it."
                    );
                } else {
                    let source = t
                        .motion_source
                        .as_ref()
                        .context("Load a YCD or XML up to 256 MiB first")?;
                    let clip = t
                        .library
                        .as_ref()
                        .and_then(|l| l.clips().get(t.clip))
                        .context("Choose an animation clip first")?;
                    ensure!(
                        self.view
                            .as_ref()
                            .is_some_and(|v| v.animation_matches(clip) > 0),
                        "Choose a clip that moves this character’s skeleton."
                    );
                    ensure!(
                        clip.fitting_pose().is_none(),
                        "Choose an imported movement first"
                    );
                    let phase = t.phase.unwrap_or_default();
                    source.save(&path, t.clip, phase)?;
                    self.message = format!(
                        "{pose:?} for {gender} characters · {} at {:.2} s",
                        clip.name(),
                        phase * clip.duration()
                    );
                }
                return Ok(());
            }
            FittingPose(_) | OpenMotionPreset | RecallMotionPreset(_) => {
                let v = self.view.as_mut().context("Load an outfit first")?;
                let female = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?
                    .gender
                    == "female";
                let (label, saved, fallback) = if let FittingPose(pose) = action {
                    let saved = if pose.idle() || pose.upper_body() {
                        None
                    } else {
                        motion_slots::location(female, pose).ok()
                        .map(|path| motion_slots::Source::recall(&path, female))
                        .transpose().with_context(|| format!(
                            "Cannot load {pose:?}. Use Reset {pose:?} shortcut in quick commands."
                        ))?.flatten()
                    };
                    (format!("{pose:?}"), saved, Some(pose))
                } else {
                    let path = if let RecallMotionPreset(i) = action {
                        t.motion_presets
                            .get(i)
                            .context("Refresh the preset list")?
                            .path
                            .clone()
                    } else {
                        let Some(path) = dialog
                            .set_title("Open motion preset")
                            .set_directory(motion_slots::directory(female)?)
                            .add_filter("Motion preset", &["vmotion"])
                            .pick_file()
                        else {
                            return Ok(());
                        };
                        path
                    };
                    let saved = motion_slots::Source::open_preset(&path, female)?;
                    (
                        crate::asset_leaf(&path.to_string_lossy()),
                        Some(saved),
                        None,
                    )
                };
                let (library, index, phase, source) = if let Some(saved) = saved {
                    let clip = &saved.library.clips()[saved.index];
                    ensure!(
                        if clip.fitting_pose().is_some() {
                            v.supports_fitting_pose()
                        } else {
                            v.animation_matches(clip) > 0
                        },
                        "Saved clip needs a compatible character skeleton."
                    );
                    self.message = format!(
                        "{label} · {} at {:.2} s",
                        clip.name(),
                        saved.phase * clip.duration()
                    );
                    (saved.library, saved.index, saved.phase, Some(saved.source))
                } else {
                    ensure!(
                        v.supports_fitting_pose(),
                        "Load a weighted freemode character for this pose."
                    );
                    (
                        preview::animation::AnimationLibrary::pose(
                            fallback.context("Missing pose")?,
                        ),
                        0,
                        0.,
                        None,
                    )
                };
                for material in v.uv_materials() {
                    v.set_animation_uv_binding(material, None)?;
                }
                t.uv_material = 0;
                t.playing = None;
                t.run_female = None;
                t.motion_source = source;
                t.face = FaceSession::default();
                t.frames.clear();
                t.frame = 0;
                t.clip = index;
                t.phase = Some(phase);
                v.pose_phase = t.phase;
                v.animation = Some(library.clips()[index].clone());
                t.library = Some(library);
                self.queue_preview();
                return Ok(());
            }
            Skeleton | Pose | Playback => {
                let v = self.view.as_mut().context("No mesh loaded")?;
                let stats = v.rig_stats();
                match action {
                    Skeleton => {
                        ensure!(
                            stats.bones > 0,
                            "This outfit contains no embedded skeleton."
                        );
                        t.skeleton = !t.skeleton;
                        v.show_skeleton = t.skeleton;
                    }
                    Pose => {
                        ensure!(
                            stats.posed_vertices > 0,
                            "No vertices are bound to an embedded rig."
                        );
                        t.playing = None;
                        t.phase = if t.phase.is_some() { None } else { Some(0.25) };
                        v.pose_phase = t.phase;
                    }
                    _ => {
                        ensure!(
                            !t.frames.is_empty()
                                || stats.posed_vertices > 0
                                || v.animation
                                    .as_ref()
                                    .is_some_and(|clip| v.animation_uv_matches(clip)),
                            "Load a frame sequence or a garment with an embedded rig."
                        );
                        if let Some(clip) = &v.animation {
                            ensure!(
                                (clip.fitting_pose().is_some() && v.supports_fitting_pose())
                                    || v.animation_matches(clip) > 0
                                    || v.animation_uv_matches(clip),
                                "Choose a clip with matching bones or UV materials."
                            );
                        }
                        if t.playing.take().is_none() {
                            t.phase_start = t.phase.unwrap_or_default();
                            t.playing = Some(std::time::Instant::now());
                        }
                    }
                }
                self.queue_preview();
                return Ok(());
            }
            UvMaterialStep | UvTargetStep => {
                let v = self.view.as_mut().context("Load a model first")?;
                let materials = v.uv_materials();
                ensure!(!materials.is_empty(), "No animated UV materials.");
                let targets = v
                    .animation
                    .as_ref()
                    .context("Load a clip first")?
                    .uv_targets();
                ensure!(targets.len() > 1, "A single UV target binds automatically.");
                if matches!(action, UvMaterialStep) {
                    t.uv_material = (t.uv_material + 1) % materials.len();
                } else {
                    let material = materials[t.uv_material % materials.len()];
                    let next = v
                        .animation_uv_binding(material)
                        .and_then(|id| targets.iter().position(|&x| x == id))
                        .map_or(0, |i| i + 1);
                    v.set_animation_uv_binding(material, targets.get(next).copied())?;
                    self.queue_preview();
                }
                return Ok(());
            }
            MeshStep(delta) => {
                let v = self.view.as_mut().context("Load a garment first")?;
                let total = v.section_count();
                ensure!(total > 0, "No meshes in this preview");
                v.selected_section =
                    (v.selected_section as i64 + delta as i64).rem_euclid(total as i64) as usize;
                if let Some((label, hidden)) = v.section_info() {
                    self.message = if hidden { format!("{label} · Hidden") } else { label };
                }
                return Ok(());
            }
            MeshVisibility(mode) => {
                let v = self.view.as_mut().context("Load a garment first")?;
                v.visibility(mode);
                self.queue_preview();
                return Ok(());
            }
            SkinLight(mode) => {
                let view = self.view.as_mut().context("Choose a garment first")?;
                t.lighting.skin_highlights = mode;
                view.lighting.skin_highlights = mode;
                if t.lighting.preset == preview::lighting::LightingPreset::Game
                    && t.lighting.panorama.is_none()
                {
                    self.message = "Skin shine saved for studio lighting. Game preview uses original highlights.".into();
                } else if t.flat_maps || t.render_mode != preview::RenderMode::Lit {
                    self.message =
                        "Skin shine saved. Use Lit with surface maps enabled to see the effect."
                            .into();
                }
                self.queue_preview();
                return Ok(());
            }
            LightNext | Light(_) | LightHour(_) | LightHdr | LightClear => {
                use preview::lighting::{HdrPanorama, LightingPreset};
                let view = self.view.as_mut().context("Choose a garment first")?;
                match action {
                    LightHdr => {
                        let Some(path) = dialog
                            .set_title("Choose a 2:1 environment panorama")
                            .add_filter("Radiance HDR or OpenEXR", &["hdr", "exr"])
                            .pick_file()
                        else {
                            return Ok(());
                        };
                        t.lighting.panorama = Some(Arc::new(HdrPanorama::open(&path)?));
                        self.message = format!(
                            "Lighting from {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        );
                    }
                    Light(preset) => {
                        t.lighting.preset = preset;
                        t.lighting.panorama = None;
                    }
                    LightHour(step) => {
                        let hour = match t.lighting.preset {
                            LightingPreset::Hour(h) => h,
                            _ => 12,
                        };
                        t.lighting.preset = LightingPreset::Hour(
                            (i16::from(hour) + i16::from(step)).rem_euclid(24) as u8,
                        );
                        t.lighting.panorama = None;
                    }
                    LightClear => {
                        t.lighting.panorama = None;
                    }
                    _ => {
                        let presets = LightingPreset::ALL;
                        let index = presets
                            .iter()
                            .position(|&p| p == t.lighting.preset)
                            .unwrap_or(presets.len() - 1);
                        t.lighting.preset = presets[(index + 1) % presets.len()];
                        t.lighting.panorama = None;
                    }
                }
                if t.lighting.preset == LightingPreset::Game && t.lighting.panorama.is_none() {
                    t.flat_maps = false;
                    t.render_mode = preview::RenderMode::Lit;
                    view.mode = t.render_mode;
                    view.material_maps_enabled = true;
                }
                view.lighting = t.lighting.clone();
                if !matches!(action, LightHdr) {
                    self.message = format!("{} lighting", t.lighting.preset.description());
                }
                self.queue_preview();
                return Ok(());
            }
            RootMotion => {
                let v = self.view.as_mut().context("Select a model first")?;
                t.root_motion = !t.root_motion;
                v.animation_root_motion = t.root_motion;
                self.queue_preview();
                return Ok(());
            }
            AttachShared(marked) => {
                let indices = if marked {
                    t.selected.clone()
                } else {
                    [self.index].into()
                };
                let tmp = tempfile::tempdir()?;
                let edits = t
                    .shared_maps
                    .as_ref()
                    .context("Choose a shared YTD folder first")?
                    .refreshed()?
                    .matched_variations(&self.p.items, &indices, tmp.path())?;
                let count = edits.len();
                if rfd::MessageDialog::new().set_title("Attach shared textures?").set_description(format!("Copy whole YTDs into {count} of {} garments? Existing textures stay unchanged.",indices.len())).set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{return Ok(())}
                crate::progress::begin_commit()?;
                self.edit();
                self.generated_variations.push(tmp);
                for (i, item) in edits {
                    self.p.items[i] = item;
                }
                self.load();
                self.message = format!("Attached textures to {count} garments");
                return Ok(());
            }
            SharedMaps(load) => {
                let next = if load {
                    let Some(folder) = dialog.set_title("Choose a shared YTD folder").pick_folder()
                    else {
                        return Ok(());
                    };
                    Some(preview::MapLibrary::scan(&folder)?)
                } else {
                    None
                };
                t.layer_cache.invalidate();
                t.shared_maps = next.map(Arc::new);
                self.load();
                return Ok(());
            }
            HighlightMissing => {
                let v = self.view.as_mut().context("Choose a garment")?;
                t.highlight_missing =
                    !(t.highlight_missing && t.render_mode == preview::RenderMode::Lit);
                t.render_mode = preview::RenderMode::Lit;
                v.mode = t.render_mode;
                v.highlight_missing = t.highlight_missing;
                self.queue_preview();
                return Ok(());
            }
            SurfaceMaps => {
                let v = self.view.as_mut().context("Select a model first")?;
                t.flat_maps = !t.flat_maps;
                v.material_maps_enabled = !t.flat_maps;
                self.queue_preview();
                return Ok(());
            }
            RenderMode(mode) => {
                let view = self.view.as_mut().context("Select a model first")?;
                ensure!(view.has_geometry(), "Choose a 3D garment first.");
                t.render_mode = mode;
                view.mode = mode;
                self.queue_preview();
                return Ok(());
            }
            OnlyActive => {
                let view = self.view.as_mut().context("Select a 3D garment first.")?;
                ensure!(
                    t.only_active || view.has_outfit_layers(),
                    "Add a body or mark another garment first."
                );
                t.only_active = !t.only_active;
                view.only_active = t.only_active;
                self.queue_preview();
                return Ok(());
            }
            ViewStats => {
                t.show_stats = !t.show_stats;
                return Ok(());
            }
            FitSelection => {
                t.fit_selection = !t.fit_selection;
                t.garment_focus = t.fit_selection;
                if let Some(view) = &mut self.view {
                    view.focus_garment(t.fit_selection);
                }
                self.camera[2] = 1.;
                self.pan = [0.; 2];
                self.message = if t.fit_selection {
                    "Fit on selection · Zoom and pan reset on the next garment."
                } else {
                    "Keep camera · Zoom and pan stay fixed across garments."
                }
                .into();
                self.queue_preview();
                return Ok(());
            }
            CharacterMode(mode) => {
                if mode == 0 {
                    ensure!(
                        default_ped_dir(self.p.items[self.index].gender == "female").is_some(),
                        "Default character missing. Add body meshes in Layers."
                    );
                }
                if mode == 1 {
                    ensure!(!t.base.is_empty(), "Add body meshes in Layers first.");
                    if t.visible_bodies() == 0 {
                        t.hidden_bodies.remove(&0);
                    }
                } else if mode == 0 {
                    t.hidden_bodies = (0..t.base.len()).collect();
                }
                t.only_active = mode == 2;
                t.hide_default_ped = mode != 0;
                self.load();
                return Ok(());
            }

            TogglePedSlot(slot) => {
                if !self.tools.hidden_ped_slots.insert(slot) {
                    self.tools.hidden_ped_slots.remove(slot);
                }
                self.tools.hide_default_ped = false;
            }
            CyclePedSlot(slot, delta) => {
                let female = self
                    .p
                    .items
                    .get(self.index)
                    .is_some_and(|item| item.gender == "female");
                if let Some(dir) = default_ped_dir(female)
                    && let Some(variants) = ped_models(&dir).get(slot)
                {
                    let current = self
                        .tools
                        .ped_slot_variant
                        .get(slot)
                        .copied()
                        .unwrap_or_else(|| default_ped_variant_index(slot, variants));
                    let len = variants.len() as isize;
                    let next = (current as isize + delta as isize).rem_euclid(len) as usize;
                    self.tools.ped_slot_variant.insert(slot, next);
                    self.tools.hidden_ped_slots.remove(slot);
                    self.tools.hide_default_ped = false;
                }
            }
            ResetPedSlots => {
                self.tools.hidden_ped_slots.clear();
                self.tools.ped_slot_variant.clear();
                self.tools.hide_default_ped = false;
                self.message = "Reset MP ped body parts to defaults.".into();
            }
            Wire => {
                t.wire = !t.wire;
                if let Some(view) = &mut self.view {
                    view.wireframe = t.wire;
                    self.queue_preview();
                }
                return Ok(());
            }
            Heel => t.heel = !t.heel,
            FullTimeline => return self.restore_timeline(),
            ScanClipping(_) | RefineClipping => anyhow::bail!("Start the scan from the viewport"),
            ClippingLayer(step) => return self.change_clipping_layer(step),
            ClippingPairs => return self.change_clipping_layer(0),
            ClippingStep(step) => return self.jump_clipping(step, None),
            FrameCrossings => return self.frame_crossings(),
            ClippingSample(frame) => return self.jump_clipping(0, Some(frame)),
            ClearScan => {
                self.clear_scan();
                return Ok(());
            }
            BetweenGarments => t.between_garments = !t.between_garments,
            DetectClipping => t.detect_clipping = !t.detect_clipping,
            ReduceClipping => t.reduce_clipping = !t.reduce_clipping,
            Hair => t.hair = !t.hair,
            Tint => t.tint = !t.tint,
            PreviewRules => {
                ensure!(!t.bulk_only, "Enable marked layers to preview switches.");
                t.preview_rules = !t.preview_rules;
                t.alt = 0;
                if t.preview_rules {
                    t.frames.clear();
                    t.frame = 0
                }
            }
            FirstPersonAlt(choice) => {
                let item = &self.p.items[self.index];
                ensure!(
                    choice.is_none_or(|n| usize::from(n) <= item.alternates.len()),
                    "Selected alternate no longer exists."
                );
                if item.first_person_alt == choice {
                    return Ok(());
                }
                self.edit();
                self.p.items[self.index].first_person_alt = choice;
                self.message = format!(
                    "First person model: {}",
                    self.p.items[self.index].first_person_index()
                );
                return Ok(());
            }
            DetachAlt => {
                let alt = u8::try_from(t.alt)?;
                ensure!(alt > 0, "Select a numbered alternate first.");
                let mut items = self.p.items.clone();
                let detached = pack::remove_alternate(&mut items, self.index, alt)?;
                self.edit();
                self.p.items = items;
                self.tools.preview_rules = false;
                self.tools.alt = 0;
                self.load();
                self.message = format!("Detached {}. Source file kept.", filename(&detached));
                return Ok(());
            }
            Alt => {
                t.preview_rules = false;
                t.alt = (t.alt + 1) % (self.p.items[self.index].alternates.len() + 1)
            }
            Base => {
                let Some(files) = dialog
                    .add_filter("Ped or fitted mesh", &["ydd", "obj"])
                    .pick_files()
                else {
                    return Ok(());
                };
                t.add_bodies(files)?;
            }
            BodyFolder => {
                let Some(folder) = dialog
                    .set_title("Choose a body component folder")
                    .pick_folder()
                else {
                    return Ok(());
                };
                self.message = t.add_body_folder(&folder, &self.p.items[self.index].gender)?;
            }
            BodyList => {
                t.body_list = !t.body_list;
                return Ok(());
            }
            SaveBodyDefault(_) | ClearSlotDefault(_) | SaveVisibleDefaults | ClearBodyDefaults => {
                let gender = &self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?
                    .gender;
                if let ClearSlotDefault(idx) = action {
                    self.message = t.clear_slot_default(idx, gender)?;
                    return Ok(());
                }
                if let SaveBodyDefault(idx) = action {
                    self.message = t.save_body_default(idx, gender)?;
                    return Ok(());
                }
                let saving = matches!(action, SaveVisibleDefaults);
                let (title, description) = if saving {
                    ensure!(
                        !t.only_active,
                        "Restore the outfit before saving visible defaults."
                    );
                    (
                        format!("Replace {gender} ped defaults?"),
                        format!(
                            "Save visible {gender} body meshes and textures as defaults? This replaces all previous defaults for {gender}, including hidden slots."
                        ),
                    )
                } else {
                    (
                        format!("Clear {gender} ped defaults?"),
                        format!(
                            "Remove saved defaults for {gender} only? The current outfit stays unchanged."
                        ),
                    )
                };
                if rfd::MessageDialog::new()
                    .set_title(title)
                    .set_description(description)
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes
                {
                    self.message = if saving {
                        t.save_visible_defaults(gender)?
                    } else {
                        t.clear_body_defaults(gender)?
                    };
                }
                return Ok(());
            }
            RestoreBodyDefaults => {
                self.message = t.restore_body_defaults(&self.p.items, self.index)?;
            }
            CycleBody(idx, step) => {
                let key = body_slot(t.base.get(idx).context("Missing body mesh")?)
                    .context("Choose a numbered body component.")?;
                let variants: Vec<_> = t
                    .base
                    .iter()
                    .enumerate()
                    .filter_map(|(j, path)| (body_slot(path) == Some(key)).then_some(j))
                    .collect();
                let current = variants.iter().position(|&j| !t.hidden_bodies.contains(&j));
                let next = current
                    .map(|n| {
                        (n as i32 + i32::from(step)).rem_euclid(variants.len() as i32) as usize
                    })
                    .unwrap_or(if step < 0 { variants.len() - 1 } else { 0 });
                t.hidden_bodies.extend(variants.iter().copied());
                t.hidden_bodies.remove(&variants[next]);
                t.only_active = false;
            }
            LayerTexture(idx, step) => {
                ensure!(
                    idx != self.index
                        && (t.preview_pins.contains(&idx)
                            || (!t.bulk_only && t.selected.contains(&idx)))
                        && !t.hidden_layers.contains(&idx),
                    "Select a visible outfit layer."
                );
                let count = self
                    .p
                    .items
                    .get(idx)
                    .context("Missing outfit layer")?
                    .textures
                    .len();
                ensure!(count > 1, "This layer has no other textures.");
                let next = (t.preview_variation(&self.p.items, idx) as i64 + i64::from(step))
                    .rem_euclid(count as i64) as usize;
                t.remember(idx, next);
                t.only_active = false;
                if t.preview_pins.contains(&idx) {
                    self.edit();
                    self.p.items[idx].keep_preview = Some(next);
                }
            }
            BodyTextures(idx) => {
                let Some(files) = dialog
                    .set_title("Choose body texture variations")
                    .add_filter("Texture variations", &["ytd", "png", "jpg", "jpeg", "dds"])
                    .pick_files()
                else {
                    return Ok(());
                };
                t.set_body_textures(idx, files)?;
            }
            CycleSkin(idx, step) => {
                let count = t.body_textures.get(&idx).map_or(0, Vec::len);
                ensure!(count > 0, "Choose body textures first");
                let n = t.body_choices.entry(idx).or_default();
                *n = (*n as i64 + i64::from(step)).rem_euclid(count as i64) as usize;
                t.only_active = false;
            }
            ClearSkin(idx) => {
                t.body_textures.remove(&idx);
                t.body_choices.remove(&idx);
            }
            ToggleBody(idx) => {
                ensure!(idx < t.base.len(), "Body mesh no longer available");
                if !t.hidden_bodies.insert(idx) {
                    t.hidden_bodies.remove(&idx);
                }
            }
            RemoveBody(idx) => {
                ensure!(idx < t.base.len(), "Body mesh no longer available");
                t.base.remove(idx);
                fn compact<T>(map: &mut BTreeMap<usize, T>, idx: usize) {
                    map.remove(&idx);
                    let tail = map.split_off(&(idx + 1));
                    map.extend(tail.into_iter().map(|(i, v)| (i - 1, v)));
                }
                compact(&mut t.body_textures, idx);
                compact(&mut t.body_choices, idx);
                t.hidden_bodies = t
                    .hidden_bodies
                    .iter()
                    .copied()
                    .filter(|&i| i != idx)
                    .map(|i| if i > idx { i - 1 } else { i })
                    .collect();
            }
            Frames => {
                if t.frames.is_empty() {
                    let Some(dir) = dialog
                        .set_title("Select a Blender OBJ frame sequence")
                        .pick_folder()
                    else {
                        return Ok(());
                    };
                    let mut files = std::fs::read_dir(dir)?
                        .map(|e| e.map(|e| e.path()))
                        .collect::<std::io::Result<Vec<_>>>()?;
                    files.retain(|p| {
                        p.is_file()
                            && p.file_name().is_some_and(|n| {
                                n.to_string_lossy()
                                    .get(..6)
                                    .is_some_and(|s| s.eq_ignore_ascii_case("frame_"))
                            })
                            && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("obj"))
                    });
                    ensure!(!files.is_empty(), "No frame_*.obj files in that folder.");
                    sort_sequence(&mut files);
                    t.run_female = None;
                    t.motion_source = None;
                    t.library = None;
                    t.face = FaceSession::default();
                    t.phase = None;
                    t.frames = files;
                } else {
                    t.frames.clear()
                }
                t.frame = 0;
            }
            Step(delta) => {
                ensure!(!t.frames.is_empty(), "Load pose or cloth frames first.");
                t.frame =
                    (t.frame as i64 + delta as i64).rem_euclid(t.frames.len() as i64) as usize;
                self.load();
                return Ok(());
            }
            Obj => {
                if let Some(path) = dialog.add_filter("Wavefront OBJ", &["obj"]).save_file() {
                    self.view
                        .as_ref()
                        .context("Load a preview first")?
                        .export_obj(&path)?;
                    self.message = "Exported OBJ and materials.".into();
                }
                return Ok(());
            }
            SourceOriginals(format) => {
                use texture_export::Format;
                let label = match format {
                    Format::All => "source files",
                    Format::Ydd => "YDD models",
                    Format::Ytd => "YTD files",
                    Format::Dds => "DDS images",
                    Format::Png => "PNG images",
                };
                let current = BTreeSet::from([self.index]);
                let (selection, scope) = if self.tools.selected.is_empty() {
                    (&current, "current garment".to_owned())
                } else {
                    (
                        &self.tools.selected,
                        format!("{} marked", self.tools.selected.len()),
                    )
                };
                texture_export::check_selection(&self.p.items, selection, format)?;
                let Some(dest) = dialog
                    .set_title(format!("Choose a new folder for {label} · {scope}"))
                    .set_file_name(match format {
                        Format::All => "garment_sources",
                        Format::Ydd => "models_ydd",
                        Format::Ytd => "textures_ytd",
                        Format::Dds => "textures_dds",
                        Format::Png => "textures_png",
                    })
                    .save_file()
                else {
                    return Ok(());
                };
                let count = texture_export::export(&self.p.items, selection, &dest, format)?;
                self.tools.record_output(dest);
                self.message = format!("Exported {label} · {count} total plus index · {scope}.");
                return Ok(());
            }
            ThumbnailAlternates => {
                t.thumbnail_alternates = !t.thumbnail_alternates;
                return Ok(());
            }
            VariationThumbs => {
                let Some(dest) = dialog
                    .set_title("Choose a new folder for variation thumbnails")
                    .set_file_name("thumbnails")
                    .save_file()
                else {
                    return Ok(());
                };
                let count = self.variation_thumbnails(&dest)?;
                self.tools.record_output(dest);
                self.message = format!("Saved {count} thumbnails and an index.");
                return Ok(());
            }
            Thumbs => {
                let Some(dir) = dialog
                    .set_title("Choose a new folder for thumbnails")
                    .set_file_name("thumbnails")
                    .save_file()
                else {
                    return Ok(());
                };
                let camera = self.viewport_camera();
                let count = export_first_textures(
                    &self.p,
                    &self.tools.selected,
                    self.tools.thumbnail_alternates,
                    &dir,
                    self.tools
                        .thumbnail_writer(&mut self.renderer, camera, self.transparent, 256),
                )?;
                self.tools.record_output(dir);
                self.message = format!("Saved {count} thumbnails.");
                return Ok(());
            }
            SortIssues(column) => {
                t.issue_indices.take();
                t.issue_sort = Some((column, t.issue_sort == Some((column, false))));
                t.check_page = 0;
                return Ok(());
            }
            ToggleIssueFilterMenu => {
                t.issue_filter_open = !t.issue_filter_open;
                return Ok(());
            }
            ToggleIssueFilter(cause) => {
                t.toggle_issue_filter(cause);
                return Ok(());
            }
            CheckPage(page) => {
                let total = t.issue_order().len();
                t.check_page = page.min(total.saturating_sub(1) / CHECK_ROWS);
                return Ok(());
            }
            StepIssue(previous) => {
                let order_len = t.issue_order().len();
                ensure!(order_len > 0, "Run checks first.");
                let position = match t
                    .issue_cursor
                    .and_then(|id| t.issue_order().iter().position(|&v| v == id))
                {
                    Some(0) | None if previous => order_len - 1,
                    Some(pos) if previous => pos - 1,
                    Some(pos) => (pos + 1) % order_len,
                    None => 0,
                };
                let id = t.issue_order()[position];
                t.check_page = position / CHECK_ROWS;
                t.issue_cursor = Some(id);
                self.expanded = false;
                if let Some(issue) = t.findings.get(id) {
                    if issue.linked_to(&self.p.items) {
                        return self.tool(ShowFinding(id));
                    }
                    if let Some(ReplaceMakeup(index)) = artwork_action(&self.p, issue) {
                        t.makeup_index = index;
                    }
                    self.message = issue.message();
                } else {
                    self.message = t.warnings[id - t.findings.len()].clone();
                }
                t.page = 2;
                return Ok(());
            }
            ReviewIssue(id) => {
                ensure!(id < t.findings.len() + t.warnings.len(), "Run checks again");
                t.issue_cursor = Some(id);
                t.check_page = t.issue_position(id) / CHECK_ROWS;
                t.folded.remove("Issue details");
                return Ok(());
            }
            EditIssue(id, _) | IssueRules(id) | IssueBehaviour(id) => {
                self.tool(ShowFinding(id))?;
                return match action {
                    IssueRules(_) => self.tool(OutfitSection(3)),
                    IssueBehaviour(_) => self.tool(BehaviorPanel(true)),
                    EditIssue(_, section) => {
                        self.item_section = None;
                        self.run(Action::ToggleSection(section))
                    }
                    _ => unreachable!(),
                };
            }
            ShowFinding(id) => {
                let issue = t.findings.get(id).context("Run checks again")?;
                ensure!(
                    issue.linked_to(&self.p.items),
                    "This issue applies to the project"
                );
                if t.reviewing_duplicates() {
                    t.restore_review_marks(&mut self.wardrobe.mode);
                }
                let issue = &t.findings[id];
                t.marked_rows = None;
                t.issue_cursor = Some(id);
                t.check_page = t.issue_position(id) / CHECK_ROWS;
                t.categories = false;
                t.behavior_panel = false;
                t.marked_behavior = None;
                self.expanded = false;
                self.index = issue.item;
                self.issues_only = false;
                self.search_input.clear();
                self.query = None;
                // Rules and frame sequences can override the requested drawable.
                t.preview_rules = false;
                t.frames.clear();
                t.frame = 0;
                t.alt = issue.alternate.as_ref().map_or(0, |a| a.number);
                self.texture = issue.variation.unwrap_or(0);
                t.page = 0;
                self.message = issue.detail.clone();
                self.load();
                return Ok(());
            }
            Unpin(idx) => {
                ensure!(
                    self.p
                        .items
                        .get(idx)
                        .is_some_and(|i| i.keep_preview.is_some()),
                    "Pin no longer exists"
                );
                self.edit();
                self.p.items[idx].keep_preview = None;
                self.message = "Preview pin removed".into();
            }
            KeepPreview => {
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?;
                ensure!(!item.reserved_drawable, "Choose a garment with a model");
                let pin = item.keep_preview.is_none();
                self.edit();
                self.p.items[self.index].keep_preview = pin.then_some(self.texture);
                self.tools.preset_layers = false;
                self.tools.only_active = false;
                self.message = if pin {
                    "Pinned in preview"
                } else {
                    "Preview pin removed"
                }
                .into();
            }
            ClearPins => {
                ensure!(
                    self.p.items.iter().any(|i| i.keep_preview.is_some()),
                    "No pinned garments"
                );
                self.edit();
                for item in &mut self.p.items {
                    item.keep_preview = None;
                }
                self.message = "Preview pins cleared".into();
            }
            ToggleTextureAdvice => {
                self.edit_preserving_review();
                let item = &mut self.p.items[self.index];
                item.hide_texture_advice = !item.hide_texture_advice;
                self.message = "Texture advice preference saved for this garment.".into();
            }
            Check | CheckDisk | Report => {
                t.page = 2;
                t.run_checks(&self.p)?;
                let resource = self.path.as_deref().and_then(Path::file_stem)
                    .unwrap_or_default().to_string_lossy();
                let conflicts = self.tab_conflicts(&resource);
                self.tools.findings.extend(conflicts);
                self.finish_check(true);
                self.expanded = false;
                let t = &self.tools;
                if matches!(action, Report)
                    && let Some(path) = dialog.add_filter("JSON", &["json"]).save_file()
                {
                    audit::write_report(&path, &t.findings, &t.warnings)?;
                    self.message = format!("Saved report to {}", path.display());
                }
                return Ok(());
            }
            Server => {
                if let Some(dir) = dialog.pick_folder() {
                    let name = self
                        .path
                        .as_ref()
                        .and_then(|p| p.file_stem())
                        .unwrap_or_default()
                        .to_string_lossy();
                    let source = t.enhanced_source.as_deref().filter(|_| t.enhanced);
                    let report =
                        audit::server(&dir, &self.p, t.enhanced, &name, source, false)?.report;
                    if let Some(out) = FileDialog::new()
                        .set_file_name("server-report.txt")
                        .save_file()
                    {
                        audit::write_text_report(&out, &report)?;
                    }
                    self.message = report.lines().next().unwrap_or_default().into();
                }
                return Ok(());
            }
            Edition => {
                t.enhanced = !t.enhanced;
                return Ok(());
            }
            Inspect => {
                t.inspector = !t.inspector;
                return Ok(());
            }
            ShaderStep(_) | Shine(_) | Falloff(_) | WriteMaterial => {
                ensure!(
                    !self.awaiting_selection_frame
                        && t.frames.is_empty()
                        && !self.p.items[self.index].reserved_drawable,
                    "Select an editable garment model first."
                );
                let v = self.view.as_mut().context("No preview")?;
                ensure!(
                    !v.shine_values.is_empty(),
                    "No editable specular parameters"
                );
                match action {
                    ShaderStep(step) => {
                        let next = (v.shine_selection.map_or(0, |i| i + 1) as isize + step)
                            .rem_euclid(v.shine_values.len() as isize + 1);
                        v.shine_selection = (next as usize).checked_sub(1);
                    }
                    Shine(delta) | Falloff(delta) => {
                        let field = usize::from(matches!(action, Falloff(_)));
                        let selection = v.shine_selection;
                        for (idx, pair) in v.shine_values.iter_mut().enumerate() {
                            if selection.is_none_or(|i| i == idx) {
                                pair[field] = (pair[field] + delta).max(0.);
                            }
                        }
                    }
                    _ => {
                        let Some(dest) = dialog
                            .add_filter("Drawable dictionary", &["ydd"])
                            .save_file()
                        else {
                            return Ok(());
                        };
                        return self.save_shader_copy(&dest);
                    }
                }
                self.queue_preview();
                return Ok(());
            }
            EmbeddedEntry(step) => {
                let model = t.lod_model.as_deref().context("Select a model first")?;
                if t.embedded_names.is_empty() {
                    t.embedded_names = texture::TextureEditor::entries(Path::new(model))?;
                }
                ensure!(
                    !t.embedded_names.is_empty(),
                    "No embedded textures in this model."
                );
                t.embedded_entry = (t.embedded_entry as i64 + i64::from(step))
                    .rem_euclid(t.embedded_names.len() as i64)
                    as usize;
                t.embedded_preview = None;
                let pixels = texture::comparison_image(Path::new(model), t.embedded_entry)?;
                let size = [pixels.width(), pixels.height()];
                let mut thumb = image::DynamicImage::ImageRgba8(pixels)
                    .thumbnail(320, 320)
                    .into_rgba8();
                for pixel in thumb.pixels_mut() {
                    pixel.0.swap(0, 2);
                }
                t.embedded_preview = Some((
                    t.embedded_entry,
                    size,
                    Arc::new(RenderImage::new(vec![image::Frame::new(thumb)])),
                ));
                self.message = format!(
                    "{} · {} × {} px",
                    t.embedded_names[t.embedded_entry], size[0], size[1]
                );
                return Ok(());
            }
            Dds(source) => {
                let Some(output) = dialog
                    .set_title("Export original DDS without layer edits")
                    .add_filter("DirectDraw Surface", &["dds"])
                    .save_file()
                else {
                    return Ok(());
                };
                let result = match source {
                    None => t
                        .editor
                        .as_ref()
                        .context("Select a texture first")?
                        .export_dds(&output)?,
                    Some(true) => texture::TextureEditor::export_entry_dds(
                        Path::new(t.lod_model.as_deref().context("Select a model first")?),
                        t.embedded_entry,
                        &output,
                    )?,
                    Some(false) => texture::TextureEditor::export_entry_dds(
                        Path::new(
                            self.p
                                .items
                                .get(self.index)
                                .and_then(|i| i.textures.get(self.texture))
                                .context("Attach a texture first")?,
                        ),
                        t.entry,
                        &output,
                    )?,
                };
                self.message = if result.mipmaps == result.source_mipmaps {
                    format!("Exported original DDS with {} mip levels.", result.mipmaps)
                } else {
                    format!(
                        "Exported {} of {} mip levels. Incomplete levels omitted.",
                        result.mipmaps, result.source_mipmaps
                    )
                };
                return Ok(());
            }
            Start | StartEmbedded => {
                let embedded = matches!(action, StartEmbedded);
                let (path, entry) = if embedded {
                    ensure!(
                        t.frames.is_empty(),
                        "Clear the frame sequence before editing a model."
                    );
                    let path = t.lod_model.as_deref().context("Select a model first")?;
                    ensure!(
                        Path::new(path)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("ydd")),
                        "Select a Legacy YDD model first."
                    );
                    if t.embedded_names.is_empty() {
                        t.embedded_names = texture::TextureEditor::entries(Path::new(path))?;
                    }
                    ensure!(
                        !t.embedded_names.is_empty(),
                        "No embedded textures in this model."
                    );
                    (path, t.embedded_entry)
                } else {
                    let path = self.p.items[self.index]
                        .textures
                        .get(self.texture)
                        .context("Attach a texture first")?;
                    (path.as_str(), t.entry)
                };
                let editor = texture::TextureEditor::open_entry(Path::new(path), entry)?;
                t.end_texture_edit();
                if embedded {
                    let view = self.view.as_mut().context("No model preview")?;
                    if !view.set_texture_entry(entry, true, editor.original()) {
                        self.message =
                            "This entry is not mapped to the visible mesh. PNG editing is available."
                                .into();
                    }
                }
                t.editor = Some(editor);
                t.page = 3;
                if let Some(v) = &mut self.view {
                    if !matches!(
                        v.mode,
                        preview::RenderMode::Lit | preview::RenderMode::Unlit
                    ) {
                        v.mode = preview::RenderMode::Unlit;
                    }
                    self.queue_preview();
                }
                return Ok(());
            }
            WatchLinks => {
                if t.link_watch.take().is_some() {
                    self.message = "Automatic image reload off.".into();
                } else {
                    ensure!(
                        t.editor.as_ref().is_some_and(|ed| ed.linked_count() > 0),
                        "Link an image first"
                    );
                    t.link_watch = Some(Arc::new(()));
                    self.message =
                        "Watching linked images. Paused while painting or comparing.".into();
                }
                return Ok(());
            }
            Cancel | Layer(LayerAction::Discard) => {
                if matches!(action, Layer(LayerAction::Discard))
                    && rfd::MessageDialog::new()
                        .set_title("Discard texture layers?")
                        .set_description("This closes the editor and removes the layer history. Unsaved edits cannot be recovered. Choose Cancel to keep editing.")
                        .set_buttons(rfd::MessageButtons::OkCancel)
                        .show() != rfd::MessageDialogResult::Ok
                {
                    return Ok(());
                }
                t.end_texture_edit();
                self.message.clear();
            }
            Layer(_) | Compare | Paint | RestoreBrush | Color | PickColor | BrushPreset(_)
            | UndoPaint | Optimize | Png | Replace | SaveStack | LoadStack | LinkPng
            | OpenLinked | Apply => {
                if t.rename.is_some() {
                    if matches!(action, Layer(LayerAction::Rename)) {
                        self.rename_layer();
                        return Ok(());
                    }
                    // Switching or removing a layer would retarget the pending name.
                    ensure!(
                        matches!(action, Compare | Png | OpenLinked),
                        "Finish the layer name with Enter or cancel with Esc first."
                    );
                }
                let ed = t.editor.as_mut().context("Open a texture first")?;
                if !matches!(action, PickColor) {
                    t.sampling = false;
                }
                if !matches!(action, Color) {
                    t.hex = None;
                }
                match action {
                    Compare => {
                        t.original = !t.original;
                        if t.painting {
                            self.message =
                                "Painting paused for comparison. Choose a brush to resume.".into();
                        }
                        t.painting = false;
                        if let Some(v) = &mut self.view {
                            let embedded = ed.is_embedded();
                            let entry = if embedded { t.embedded_entry } else { t.entry };
                            v.set_texture_entry(
                                entry,
                                embedded,
                                if t.original {
                                    ed.original()
                                } else {
                                    ed.image()
                                },
                            );
                            self.queue_preview();
                        }
                        return Ok(());
                    }
                    Paint | RestoreBrush => {
                        let restore = matches!(action, RestoreBrush);
                        t.painting = !t.painting || t.restoring != restore;
                        t.restoring = restore && t.painting;
                        t.stroke_active = false;
                    }
                    Color => {
                        t.rename = None;
                        if t.hex.take().is_none() {
                            t.hex = Some(String::new());
                        }
                        return Ok(());
                    }
                    BrushPreset(index) => {
                        t.restoring = false;
                        t.brush = Some(*COLORS.get(index).context("Unknown brush colour")?);
                        t.stroke_active = false;
                        return Ok(());
                    }
                    PickColor => {
                        t.sampling = !t.sampling;
                        t.painting = false;
                        t.stroke_active = false;
                        t.rename = None;
                        return Ok(());
                    }
                    Layer(command) => {
                        use LayerAction::*;
                        let k = t.layer.min(ed.layers().len().saturating_sub(1));
                        let n = ed.layers().len();
                        match command {
                            Radius(delta) => {
                                t.brush_size =
                                    Some((t.brush_size.unwrap_or(12) as i32 + delta).clamp(1, 128)
                                        as u32);
                                return Ok(());
                            }
                            Redo => ed.redo(),
                            Rename => {
                                t.painting = false;
                                t.stroke_active = false;
                                t.rename = ed.layers().get(k).map(|layer| selected_name(&layer.name));
                                return Ok(());
                            }
                            Reload => {
                                let changed = ed.refresh_links()?;
                                self.message = format!("Updated {changed} linked image layers.");
                                if changed == 0 {
                                    return Ok(());
                                }
                            }
                            _ if n == 0 => return Ok(()),
                            Next | Prev => {
                                t.layer = if matches!(command, Next) { (k + 1) % n } else { (k + n - 1) % n };
                                self.message = format!("Layer {} of {n} · {}", t.layer + 1, ed.layers()[t.layer].name);
                                return Ok(());
                            }
                            Up if k + 1 < n => {
                                if ed.move_layer(k, k + 1) {
                                    t.layer = k + 1
                                }
                            }
                            Down if k > 0 => {
                                if ed.move_layer(k, k - 1) {
                                    t.layer = k - 1
                                }
                            }
                            Remove => {
                                ed.remove_layer(k);
                                t.layer = k.saturating_sub(1)
                            }
                            Toggle => {
                                ed.set_layer_visible(k, !ed.layers()[k].visible);
                            }
                            Opacity(delta) => {
                                let value =
                                    (ed.layers()[k].opacity as i16 + delta).clamp(0, 255) as u8;
                                ed.set_layer_opacity(k, value);
                            }
                            _ => {}
                        }
                    }
                    UndoPaint => ed.undo(),
                    Optimize => {
                        ensure!(
                            ed.optimize(),
                            "Cannot halve again. Check hidden resolution layers and texture dimensions."
                        );
                        t.layer = ed.layers().len() - 1;
                    }
                    Png => {
                        let entry = if ed.is_embedded() { t.embedded_entry } else { t.entry };
                        if let Some(path) = dialog
                            .set_title("Export texture with visible layers")
                            .set_file_name(format!("{}_{}.png", ed.source_stem(), entry + 1))
                            .add_filter("PNG", &["png"])
                            .save_file()
                        {
                            ed.export_png(&path)?;
                            self.message = format!("Exported PNG to {}", path.display());
                        }
                        return Ok(());
                    }
                    Replace => {
                        let (w, h) = ed.dimensions();
                        if let Some(path) = dialog
                            .set_title(format!("Link image · New layers require {w}×{h} pixels"))
                            .add_filter("PNG, JPEG or DDS", &["png", "jpg", "jpeg", "dds"])
                            .pick_file()
                        {
                            ed.reload_external_image(&path)?;
                            t.layer = ed.linked_index(&path).context("Missing linked layer")?;
                            self.message = format!(
                                "Linked image on layer {} · {}",
                                t.layer + 1,
                                path.display()
                            );
                        } else {
                            return Ok(());
                        }
                    }
                    SaveStack => {
                        if let Some(path) = dialog
                            .add_filter("Texture layers", &["vclayers"])
                            .set_file_name("texture.vclayers")
                            .save_file()
                        {
                            ensure!(
                                path.extension()
                                    .is_some_and(|e| e.eq_ignore_ascii_case("vclayers")),
                                "Choose a .vclayers file"
                            );
                            ed.save_stack(&path)?;
                            self.message = format!("Saved editable layers to {}", path.display());
                        }
                        return Ok(());
                    }
                    LoadStack => {
                        let Some(path) = dialog
                            .add_filter("Texture layers", &["vclayers"])
                            .pick_file()
                        else {
                            return Ok(());
                        };
                        ed.load_stack(&path)?;
                        t.layer = ed.layers().len().saturating_sub(1);
                        t.painting = false;
                        t.rename = None;
                        self.message =
                            "Loaded editable layers. Undo restores the previous stack.".into();
                    }
                    LinkPng => {
                        let Some(path) = dialog
                            .add_filter("Linked PNG", &["png"])
                            .set_file_name("texture.png")
                            .save_file()
                        else {
                            return Ok(());
                        };
                        t.layer = ed.export_linked_png(&path)?;
                        t.painting = false;
                        self.message="Linked a new PNG above existing layers. Hide it to see edits underneath.".into();
                    }
                    OpenLinked => {
                        let png = ed
                            .layers()
                            .get(t.layer)
                            .and_then(|l| l.linked_path())
                            .context("Select a linked image layer")?;
                        ensure!(png.is_file(), "Linked image is missing");
                        if let Some(program) = dialog
                            .set_title("Choose a trusted image editor to launch")
                            .add_filter("Image editor", &["exe"])
                            .pick_file()
                        {
                            texture::launch::launch(&program, png)?;
                            self.message="Save the image in your editor. Use Auto reload or Reload linked images.".into();
                        }
                        return Ok(());
                    }
                    Apply => {
                        let embedded = ed.is_embedded();
                        let (description, extension) = if embedded {
                            ("Drawable dictionary", "ydd")
                        } else {
                            ("Texture dictionary", "ytd")
                        };
                        let Some(path) = dialog.add_filter(description, &[extension]).save_file()
                        else {
                            return Ok(());
                        };
                        ensure!(
                            !path.try_exists()?
                                && path
                                    .extension()
                                    .is_some_and(|s| s.eq_ignore_ascii_case(extension)),
                            "Choose a new .{extension} file."
                        );
                        ed.save(&path)?;

                        let output = path.to_string_lossy().into_owned();
                        let alternate = t.alt;
                        if !embedded {
                            t.dictionary = Some(output.clone());
                            t.names.clear();
                        }
                        self.edit();
                        let item = &mut self.p.items[self.index];
                        if embedded {
                            *drawable_slot(item, alternate)? = output;
                        } else {
                            item.textures[self.texture] = output;
                            item.reserved_textures.remove(&self.texture);
                            item.texture_gaps.remove(&self.texture);
                        }
                        self.load();
                        self.message = if embedded {
                            "Assigned the painted YDD. Undo restores the original model."
                        } else {
                            "Assigned the painted YTD. Undo restores the original texture."
                        }
                        .into();
                        return Ok(());
                    }
                    _ => unreachable!(),
                }
                if ed.linked_count() == 0 {
                    t.link_watch = None;
                } else if matches!(action, UndoPaint | Layer(LayerAction::Redo) | LoadStack)
                    && t.link_watch.take().is_some()
                {
                    self.message =
                        "Automatic reload stopped to preserve your layer history.".into();
                }
                t.stroke_active = false;
                t.layer = t.layer.min(ed.layers().len().saturating_sub(1));
                if let Some(v) = &mut self.view {
                    t.original = false;
                    let embedded = ed.is_embedded();
                    let entry = if embedded { t.embedded_entry } else { t.entry };
                    v.set_texture_entry(entry, embedded, ed.image());
                    self.queue_preview();
                }
                return Ok(());
            }
        }
        if matches!(action, Pull | Files | Group) {
            self.texture = 0;
        }
        self.load();
        Ok(())
    }
}
impl Studio {
    pub fn start_link_watch(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.tools.link_watch.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let mut previous = None;
            let mut last_error = None;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(900))
                    .await;
                // The tab can be in a native dialog worker. Wait for it to return.
                let Ok(request) = this.update(cx, |s, _| {
                    if s.busy {
                        return Some(None);
                    }
                    if !s
                        .tools
                        .link_watch
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &token))
                    {
                        return None;
                    }
                    let ed = s.tools.editor.as_ref()?;
                    Some((!s.tools.painting && !s.tools.original).then(|| ed.link_snapshot()))
                }) else {
                    break;
                };
                let Some(request) = request else { break };
                let Some(snapshot) = request else { continue };
                let prior = previous.clone();
                let result = cx
                    .background_spawn(async move { snapshot.read(prior.as_ref()) })
                    .await;
                if this
                    .update(cx, |s, cx| {
                        let t = &mut s.tools;
                        if s.busy
                            || t.painting
                            || t.original
                            || !t
                                .link_watch
                                .as_ref()
                                .is_some_and(|active| Arc::ptr_eq(active, &token))
                        {
                            return;
                        }
                        let Some(ed) = t.editor.as_mut() else {
                            return;
                        };
                        let update =
                            result.and_then(|change| change.map(|c| c.apply(ed)).transpose());
                        match update {
                            Ok(value) => {
                                if last_error.take().is_some() {
                                    s.message = "Linked images are available again.".into();
                                    cx.notify();
                                }
                                let Some((stamps, count)) = value else { return };
                                previous = Some(stamps);
                                if count == 0 {
                                    return;
                                }
                                let embedded = ed.is_embedded();
                                let entry = if embedded { t.embedded_entry } else { t.entry };
                                if let Some(v) = &mut s.view {
                                    v.set_texture_entry(entry, embedded, ed.image());
                                    s.queue_preview();
                                }
                                s.message = format!(
                                    "Reloaded {count} linked image layers. Ctrl+Z to undo."
                                );
                                cx.notify();
                            }
                            Err(error) => {
                                let message = format!("Waiting for linked images. {error:#}");
                                if last_error.as_ref() != Some(&message) {
                                    last_error = Some(message.clone());
                                    s.message = message;
                                    cx.notify();
                                }
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub fn playback_tick(&mut self, start: std::time::Instant) -> bool {
        if self.busy || self.tools.playing != Some(start) {
            return false;
        }
        if self.tools.frames.is_empty() {
            let Some(v) = self.view.as_mut() else {
                self.tools.playing = None;
                return false;
            };
            let duration = v
                .animation
                .as_ref()
                .map_or(3.2, |clip| clip.duration())
                .max(0.001);
            let phase = Some(self.tools.motion_speed.phase(
                self.tools.phase_start,
                start.elapsed().as_secs_f32(),
                duration,
            ));
            self.tools.phase = phase;
            // A phase change preserves the bind mesh and GPU joint mapping.
            std::sync::Arc::make_mut(&mut v.0).pose_phase = phase;
            self.camera_dirty = true;
        }
        true
    }
    fn place_ink(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        let t = &mut self.tools;
        let bounds = *t.bounds.lock().unwrap();
        let side = bounds.size.width.min(bounds.size.height);
        if side <= px(0.) {
            return;
        }
        let xy = [
            (point.x - bounds.center().x) / side + 0.5,
            (point.y - bounds.center().y) / side + 0.5,
        ];
        if let Some((zone, hit)) = t.placement.hit(xy, t.tattoo.zone) {
            t.tattoo.set_zone(zone);
            t.tattoo.position = hit;
            t.placement.draw(&t.tattoo);
            cx.notify()
        }
    }
    pub fn tattoo_panel(
        &self,
        scroll: &ScrollHandle,
        designs: &UniformListScrollHandle,
        cx: &mut Context<Self>,
    ) -> Div {
        use Tool::*;
        let btn = |label, a| {
            let enabled = matches!(a, TattooOutput(output) if self.p.tattoo_outputs.0.contains(&output))
                || matches!(a, DesignOutput(None) if self.tools.tattoo.companion_formats.is_none())
                || matches!(a, DesignOutput(Some(output)) if self.tools.tattoo.companion_formats.as_ref().is_none_or(|set| set.0.contains(&output)));
            Self::button(label, Action::Tool(a), enabled || matches!(a, TattooAdd | TattooUpdate(_)), cx)
                .when(matches!(a, TattooOutput(_) | DesignOutput(_)), |d| d.accessible_checked(enabled))
        };
        let t = &self.tools;
        let spec = &t.tattoo;
        if let Some(value) = &t.tattoo_group {
            return col()
                .flex_1()
                .p_4()
                .child(div().text_2xl().child("Tattoo update group"))
                .child(note(
                    "Use letters, numbers and underscores. Ctrl+A clears the field.",
                ))
                .child(
                    div()
                        .accessible_name("Tattoo update group")
                        .accessible_value(value.clone())
                        .accessible_focused(true)
                        .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                            if let Some(group) = &mut s.tools.tattoo_group {
                                if text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                                    text.as_str().clone_into(group);
                                } else {
                                    s.message = "Use letters, numbers and underscores.".into();
                                }
                                cx.notify();
                            }
                        }))
                        .bg(rgb(0x121419))
                        .p_3()
                        .child(format!("{value}▏")),
                )
                .child(
                    row()
                        .child(btn("Apply   Enter", TattooGroupApply))
                        .child(btn("Zone default", TattooGroupReset))
                        .child(btn("Cancel   Esc", TattooGroupCancel)),
                )
                .child(note("Use Update on the saved design to keep this change."));
        }
        let editing = spec.saved_index(&self.p.tattoos);
        let has_art = t.placement.png().is_some();
        let mut panel = col()
            .w_full()
            .min_w_0()
            .child(div().text_2xl().child("Create tattoo overlay"))
            .child(note(
                "Choose a transparent PNG. For automatic YTD creation, use power-of-two dimensions from 4 to 4096 px. A matching texture dictionary (YTD) is optional.",
            ))
            .child(
                row()
                    .flex_wrap()
                    .child(btn("Choose PNG", TattooArt))
                    .child(crate::ui::kbd("P"))
                    .when(self.p.addon, |r| {
                        r.child(btn("Import folder", TattooFolder)).child(crate::ui::kbd("F"))
                    })
                    .child(btn("Select YTD", TattooTemplate))
                    .when(t.template.is_some(), |d| {
                        d.child(btn("Auto YTD", TattooAuto))
                    }),
            )
            .when(
                t.template
                    .as_ref()
                    .is_some_and(|(_, names, _)| names.len() > 1),
                |d| d.child(btn("Next texture", TattooNext)),
            )
            .when_some(t.template.as_ref(), |d, (path, names, i)| {
                d.child(note(format!(
                    "{} · {} / {} · {}",
                    path.display(),
                    i + 1,
                    names.len(),
                    names[*i]
                )))
            })
            .child(
                row()
                    .child(btn(
                        if spec.female { "Female" } else { "Male" },
                        TattooGender,
                    ))
                    .child(crate::ui::kbd("X"))
                    .child(btn("Change zone", TattooZone))
                    .child(crate::ui::kbd("Z"))
                    .child(spec.zone.label()),
            )
            .child(crate::ui::divider())
            .child(note("Arrows move · Ctrl+arrows resize · Q/E rotate · Shift for fine movement or rotation"));
        for (index, (title, value, less, more)) in [
            ("Horizontal", spec.position[0], "Left", "Right"),
            ("Vertical", spec.position[1], "Up", "Down"),
            ("Width", spec.scale[0], "Narrower", "Wider"),
            ("Height", spec.scale[1], "Shorter", "Taller"),
            ("Rotation", spec.rotation, "−15°", "+15°"),
        ]
        .into_iter()
        .enumerate()
        {
            let step = if index == 4 { 15. } else { 0.01 };
            panel = panel.child(
                row()
                    .child(div().flex_1().accessible_name(format!("{title} {value:.3}"))
                        .child(format!("{title}   {value:.3}")))
                    .child(btn(less, TattooAdjust(index, -step)))
                    .child(btn(more, TattooAdjust(index, step))),
            );
        }
        panel = panel
            .child(crate::ui::divider())
            .child(note("Appearance"))
            .child(
                row()
                    .child(btn(
                        if spec.badge {
                            "Type: Badge"
                        } else {
                            "Type: Tattoo"
                        },
                        TattooBadge,
                    ))
                    .child(btn(
                        if spec.uses_tint_color {
                            "Game tint on"
                        } else {
                            "Game tint off"
                        },
                        TattooTint,
                    )),
            )
            .when(!spec.badge, |panel| {
                panel
                    .child(crate::ui::divider())
                    .child(note("Shop settings"))
                    .child(
                        row()
                            .child(btn(
                                if spec.shop { "Shop on" } else { "Shop off" },
                                TattooShop,
                            ))
                            .child(format!("Cost {}", spec.cost))
                            .child(btn("−10", TattooCost(-10)))
                            .child(btn("+10", TattooCost(10)))
                            .child(btn("+100", TattooCost(100))),
                    )
            })
            .when(!spec.badge, |panel| {
                panel
                    .child(btn(
                        if spec.configs_only {
                            "Configs only · On"
                        } else {
                            "Configs only"
                        },
                        TattooConfigsOnly,
                    ))
                    .when(spec.configs_only, |p| p.child(note(
                        "Include this design in selected companion files only. It will stay out of the GTA shop."
                    )))
                    .child(
                        row().child(btn("Change facing   C", TattooFacing)).child(
                            spec.facing
                                .as_deref()
                                .unwrap_or("Zone default")
                                .trim_start_matches("TATTOO_")
                                .to_owned(),
                        ),
                    )
            })
            .when(!spec.badge, |panel| {
                panel.child(
                    row().child(btn("Update group   G", TattooGroup)).child(
                        div().flex_1().truncate().child(
                            spec.update_group
                                .as_deref()
                                .unwrap_or("Zone default")
                                .to_owned(),
                        ),
                    ),
                )
            })
            .when(
                spec.durty_facing.is_some() || spec.durty_update_group.is_some(),
                |panel| {
                    let code = |n: Option<u64>| n.map_or_else(|| "—".to_owned(), |n| n.to_string());
                    panel
                        .child(note(format!(
                            "Durty source · Facing {} · Group {}",
                            code(spec.durty_facing),
                            code(spec.durty_update_group)
                        )))
                        .when(
                            !spec.badge && spec.durty_facing.is_some() && spec.facing.is_some(),
                            |panel| {
                                panel.child(btn(
                                    "Fill unset facing for this code",
                                    TattooMatch(true),
                                ))
                            },
                        )
                        .when(
                            !spec.badge
                                && spec.durty_update_group.is_some()
                                && spec.update_group.is_some(),
                            |panel| {
                                panel.child(btn(
                                    "Fill unset groups for this code",
                                    TattooMatch(false),
                                ))
                            },
                        )
                },
            )
            .when(!self.p.tattoos.is_empty(), |d| {
                let count = self.p.tattoos.len();
                let list = uniform_list(
                    "saved-tattoos",
                    count,
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| {
                            let design = &s.p.tattoos[i].spec;
                            let label = format!("{} · {} · {} · {}", i + 1, design.name,
                                design.zone.label(), design.collection_name());
                            let button = |title, action| {
                                Self::button(title, Action::Tool(action), false, cx)
                                    .id((title, i))
                                    .accessible_name(format!("{title} tattoo {} {}", i + 1, design.name))
                            };
                            col().id(("tattoo", i)).gap_1().h(px(62.))
                                .child(div().truncate().child(label.clone()))
                                .tooltip(move |_, cx| cx.new(|_| AssetHint(label.clone())).into())
                                .child(row()
                                    .child(button(if editing == Some(i) { "Reload" } else { "Select" }, TattooPick(i)))
                                    .child(button("Details", TattooDetails(i)))
                                    .child(button("Build", BuildDesign(i)))
                                    .child(button("Remove", TattooRemove(i))))
                        }).collect()
                    }),
                ).track_scroll(designs).h(px(count.min(4) as f32 * 62.)).flex_none();
                d.child(crate::ui::divider())
                    .child(note(format!("Saved designs ({count}) · Keys 1–9 select the first nine")))
                    .child(list)
                    .when(count > 4, |d| d.child(list_pager("saved designs", designs, cx)))
                    .child(row().flex_wrap()
                        .child(btn("Export saved tattoos", TattooExport))
                        .child(btn("Export catalogue", Catalog(false)))
                        .child(btn("Import translations", Catalog(true))))
            });
        panel = panel.child(note("Project files · Companion formats for listed tattoos"));
        for chunk in tattoo::OUTPUTS.chunks(3) {
            let mut choices = row();
            for &(output, label) in chunk {
                choices = choices.child(btn(label, TattooOutput(output)));
            }
            panel = panel.child(choices);
        }
        if !spec.badge && (spec.shop || spec.configs_only) && !self.p.tattoo_outputs.0.is_empty() {
            panel = panel.child(
                row()
                    .child(note("This design"))
                    .child(btn("Follow project", DesignOutput(None))),
            );
            let mut choices = row().flex_wrap();
            for (i, (output, label)) in tattoo::OUTPUTS.into_iter().enumerate() {
                if self.p.tattoo_outputs.0.contains(&output) {
                    choices = choices
                        .child(btn(label, DesignOutput(Some(output))).id(("design-output", i)));
                }
            }
            panel = panel.child(choices);
        }
        let form = col()
            .gap_0()
            .w(px(400.))
            .flex_none()
            .h_full()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgb(crate::ui::BORDER_SUBTLE))
            .child(div().id("tattoo-form").flex_1().min_h_0().overflow_y_scroll().track_scroll(scroll).p_4().child(panel))
            .child(
                col().flex_none().gap_1().p_3().border_t_1().border_color(rgb(crate::ui::BORDER_SUBTLE))
                    .child(row()
                        .child(btn("Back to project", TattooPanel))
                        .child(crate::ui::kbd("Esc"))
                        .when(has_art, |r| r.child(btn("Build this design", TattooBuild))))
                    .when(has_art, |r| r.child(match editing {
                        Some(i) => row().child(btn("Update (U)", TattooUpdate(i)))
                            .child(note(format!("{} · {}", i + 1, spec.name)).truncate()),
                        None => row().child(btn("Add to project (A)", TattooAdd))
                            .child(note("Uses the PNG filename")),
                    })),
            );
        let zone_loaded = self
            .p
            .zone_meshes
            .iter()
            .any(|m| m.female == spec.female && m.zone == spec.zone);
        let load_set = row()
            .flex_wrap()
            .child(btn("Load zone set", TattooBody))
            .when(zone_loaded, |d| d.child(btn("Remove zone", TattooClear)));
        let controls = row()
            .flex_wrap()
            .child(btn("Zone mesh", TattooMesh))
            .child(btn(
                if t.placement.grid {
                    "Hide grid"
                } else {
                    "Show grid"
                },
                TattooGrid,
            ))
            .when(t.placement.has_mesh(), |d| {
                d.child(btn(
                    if t.placement.is_3d() {
                        "UV view"
                    } else {
                        "3D view"
                    },
                    TattooFlat,
                ))
                .child(btn("Reset view", TattooReset))
            });
        let controls = controls.when(t.placement.is_3d(), |d| {
            d.child(note(t.placement.status.clone()).truncate().flex_1())
        });
        let bounds = t.bounds.clone();
        let viewport = div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x141414))
            .child(
                canvas(move |b, _, _| *bounds.lock().unwrap() = b, |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .when_some(t.placement.frame.clone(), |d, f| {
                d.child(
                    img(f)
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| s.place_ink(e.position, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, e: &MouseDownEvent, _, _| s.orbit = Some(e.position)),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    s.place_ink(e.position, cx);
                    return;
                }
                if e.pressed_button != Some(MouseButton::Right) {
                    s.orbit = None;
                    return;
                }
                if let Some(prev) = s.orbit.replace(e.position)
                    && s.tools.placement.is_3d()
                {
                    let delta = e.position - prev;
                    let t = &mut s.tools;
                    t.placement.camera[0] += f32::from(delta.x) * 0.01;
                    t.placement.camera[1] =
                        (t.placement.camera[1] + f32::from(delta.y) * 0.01).clamp(-1.57, 1.57);
                    t.placement.orbit_changed();
                    cx.notify()
                }
            }))
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                let t = &mut s.tools;
                if t.placement.is_3d() {
                    let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                    t.placement.camera[2] =
                        (t.placement.camera[2] * (dy * 0.003).exp()).clamp(0.3, 6.);
                    t.placement.orbit_changed();
                    cx.notify()
                }
            }));
        let title = t
            .placement
            .png()
            .and_then(Path::file_name)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Choose artwork to start".to_owned());
        col().flex_1().min_h_0().child(div().flex().flex_1().min_h_0().child(col().flex_1().min_w_0().min_h_0().p_4()
            .child(div().text_lg().truncate().child(format!("{} · {title}",spec.zone.label())))
            .child(load_set.child(note(format!("{} / 6 zones · {}", self.p.zone_meshes.iter().filter(|m|m.female==spec.female).count(),if zone_loaded{"Assigned"}else{"Unassigned"}))))
.child(controls).child(viewport)
            .child(note(if t.placement.is_3d(){"Drag to place · Right-drag or Ctrl+Shift+arrows orbit · Scroll or +/− zoom"}else{"Drag to place. Load a matching YDD or OBJ zone mesh to check the design in 3D."}))).child(form))
    }
    fn name_list(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        use Tool::*;
        let t = &self.tools;
        t.catalog.as_ref().filter(|_| t.page == 5).map(|tags| {
            if tags.is_empty() {
                return note(if t.group_catalog {
                    "No garment groups yet."
                } else {
                    "No project tags yet."
                })
                .into_any_element();
            }
            let scroll = window
                .use_keyed_state(("catalogue-scroll", usize::from(t.group_catalog)), cx, |_, _| {
                    UniformListScrollHandle::default()
                })
                .read(cx)
                .clone();
            let list = uniform_list(
                "project-tags",
                tags.len(),
                cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|idx| {
                            let (name, count) = s.tools.catalog.as_ref()?.get(idx)?;
                            let button = |label, action, selected| {
                                Self::button(label, Action::Tool(action), selected, cx)
                                    .accessible_name(format!("{} {name}", label.trim_end_matches(" ✓")))
                            };
                            Some(
                                row()
                                    .id(("tag-row", idx))
                                    .py_1()
                                    .child(
                                        div()
                                            .id(("tag-filter", idx))
                                            .accessible_name(format!(
                                                "{} {name}, {count} garments",
                                                if s.p.items.is_empty() { "Rename" } else { "Filter by" }
                                            ))
                                            .flex_1()
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|d| d.bg(rgb(0x484848)))
                                            .child(format!("{name}  ({count})"))
                                            .on_click(cx.listener(move |s, _, _, cx| {
                                                s.act(
                                                    Action::Tool(if s.p.items.is_empty() {
                                                        RenameTag(idx)
                                                    } else {
                                                        FindTag(idx)
                                                    }),
                                                    cx,
                                                )
                                            })),
                                    )
                                    .when(!s.p.items.is_empty(), |d| {
                                        d.child(button("Use", UseName(idx), false))
                                    })
                                    .when(*count == 0, |d| {
                                        d.child(button("Remove", ForgetName(idx), false))
                                    })
                                    .when(s.p.addon && !s.tools.group_catalog, |d| {
                                        let remove = s.p.removes_tag_from_build(name);
                                        let keep = s.p.keeps_tag_as_empty_slot(name);
                                        d.child(button(
                                            if remove { "Skip build ✓" } else { "Skip build" },
                                            ToggleRemoveFromBuild(idx),
                                            remove,
                                        ).accessible_checked(remove))
                                        .child(button(
                                            if keep { "Keep slot ✓" } else { "Keep slot" },
                                            ToggleKeepEmptySlot(idx),
                                            keep,
                                        ).accessible_checked(keep))
                                        .child(button(
                                            "Metadata",
                                            SelectMetadataTag(idx),
                                            s.tools.metadata_tag.as_ref() == Some(name),
                                        ))
                                    })
                                    .child(button("Rename", RenameTag(idx), false)),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&scroll)
            .h(px(164.));
            let active = t
                .metadata_tag
                .as_ref()
                .and_then(|name| tags.iter().enumerate().find(|(_, (tag, _))| tag == name));
            col()
                .child(list)
                .when(tags.len() > 4 || scroll.is_scrollable(), |d| {
                    d.child(list_pager(if t.group_catalog { "groups" } else { "tags" }, &scroll, cx))
                })
                .when_some(
                    active.filter(|_| self.p.addon && !t.group_catalog),
                    |d, (idx, (name, _))| {
                        d.child(note(format!("Omit from build metadata for {name}")))
                            .child(row().flex_wrap().children(
                                crate::project::MetadataRule::ALL.into_iter().map(|rule| {
                                    let omit = self.p.omits_metadata_for_tag(rule, name);
                                    Self::button(rule.label(), Action::Tool(ToggleMetadataRule(idx, rule)), omit, cx)
                                        .accessible_name(format!("Omit {} metadata for {name}", rule.label()))
                                        .accessible_checked(omit)
                                }),
                            ))
                    },
                )
                .into_any_element()
        })
    }
    pub(super) fn empty_catalog_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use Tool::*;
        let t = &self.tools;
        let g = t.group_catalog;
        col().flex_1().items_center().justify_center().child(
            col()
                .w(px(500.))
                .gap_3()
                .child(
                    row()
                        .child(Self::button(
                            "Back",
                            Action::Tool(if g { GroupCatalog } else { TagCatalog }),
                            false,
                            cx,
                        ))
                        .child(Self::button(
                            if g { "Show tags" } else { "Show groups" },
                            Action::Tool(if g { TagCatalog } else { GroupCatalog }),
                            false,
                            cx,
                        )),
                )
                .child(if g { "Garment groups" } else { "Project tags" })
                .when_some(self.name_list(window, cx), |d, list| d.child(list))
                .child(if let Some(name) = &t.tag {
                    row()
                        .child(inline_field(name_field(name, cx), if g { "Group name" } else { "Tag name" }, &name.text, cx))
                        .child(Self::button(
                            if t.creating_name { "Create" } else { "Rename" },
                            Action::Tool(SubmitTag),
                            true,
                            cx,
                        ))
                        .child(note("Esc to cancel"))
                        .into_any_element()
                } else {
                    Self::button(
                        if g { "New group" } else { "New tag" },
                        Action::Tool(CreateName(g)),
                        true,
                        cx,
                    )
                    .into_any_element()
                }),
        )
    }
    pub(super) fn fold(&self, title: &'static str, body: Div, cx: &Context<Self>) -> Div {
        let default_open = title != "Fit & behaviour";
        let open = default_open != self.tools.folded.contains(title);
        col()
            .gap_0()
            .child(
                ui::accordion_header(title, title, open).on_click(cx.listener(
                    move |s, _, _, cx| {
                        if !s.tools.folded.remove(title) {
                            s.tools.folded.insert(title);
                        }
                        cx.notify();
                    },
                )),
            )
            .when(open, |d| d.child(body))
    }

    pub(super) fn motion_controls(&self, cx: &Context<Self>) -> Stateful<Div> {
        use Tool::*;
        let t = &self.tools;
        let btn = |label, a| Self::button(label, Action::Tool(a), false, cx);
        let fitting = t
            .library
            .as_ref()
            .and_then(|lib| lib.clips().get(t.clip))
            .is_some_and(|clip| clip.fitting_pose().is_some());
        col()
            .id("motion-settings")
            .accessible_scope()
            .occlude()
            .absolute()
            .right_1()
            .bottom(px(70.))
            .max_h(relative(0.70))
            .w(px(312.))
            .max_w_full()
            .overflow_y_scroll()
            .p_2()
            .gap_1()
            .text_xs()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(ui::BORDER_STRONG))
            .child(
                row()
                    .justify_between()
                    .child(ui::icon("\u{e768}"))
                    .child(div().flex_1().child("Motion"))
                    .child(btn("Close", OutfitSection(2))),
            )
            .child(self.scan_controls(cx))
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(btn("Find animation clip…", BrowseClips))
                    .child(btn("Find preset…", BrowseMotionPresets)),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(btn("Open preset…", OpenMotionPreset))
                    .when(
                        t.run_female.is_some() || t.motion_source.is_some() || fitting,
                        |r| r.child(btn("Save preset…", SaveMotionPreset)),
                    ),
            )
            .child(
                row().flex_wrap().gap_1().children(
                    crate::outfit::BUNDLED_MOTIONS
                        .iter()
                        .map(|&(label, name)| btn(label, LoadMotion(name))),
                ),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(btn(
                        "Crouch",
                        FittingPose(preview::animation::FittingPose::Crouch),
                    ))
                    .child(btn(
                        "Sit",
                        FittingPose(preview::animation::FittingPose::Sit),
                    ))
                    .child(btn(
                        "Crouched idle",
                        FittingPose(preview::animation::FittingPose::CrouchedIdle),
                    ))
                    .child(btn(
                        "Seated idle",
                        FittingPose(preview::animation::FittingPose::SeatedIdle),
                    )),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(btn(
                        "Forward reach",
                        FittingPose(preview::animation::FittingPose::ReachForward),
                    ))
                    .child(btn(
                        "Overhead reach",
                        FittingPose(preview::animation::FittingPose::ReachOverhead),
                    ))
                    .child(btn(
                        "Torso twist",
                        FittingPose(preview::animation::FittingPose::TorsoTwist),
                    )),
            )
            .when(t.motion_source.is_some() && !fitting, |d| {
                use preview::animation::FittingPose::{Crouch, Sit};
                d.child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .child(btn("Use for crouch", SaveMotion(Crouch)))
                        .child(btn("Use for sit", SaveMotion(Sit))),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .child(btn("Reset crouch", ResetMotion(Crouch)))
                        .child(btn("Reset sit", ResetMotion(Sit))),
                )
            })
            .when_some(
                t.library
                    .as_ref()
                    .and_then(|lib| lib.clips().get(t.clip))
                    .filter(|clip| clip.fitting_pose().is_some()),
                |d, clip| {
                    d.child(note(format!(
                        "{} · {:.2} / {:.2} s",
                        clip.name(),
                        t.phase.unwrap_or_default() * clip.duration(),
                        clip.duration()
                    )))
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1()
                            .child(btn(
                                if t.playing.is_some() {
                                    "Pause"
                                } else {
                                    "Play clip"
                                },
                                Playback,
                            ))
                            .child(btn("−5%", ClipSeek(-0.05)))
                            .child(btn("+5%", ClipSeek(0.05))),
                    )
                },
            )
            .child(btn(
                if t.show_transitions {
                    "Hide transitions"
                } else {
                    "Starts, stops and turns"
                },
                ToggleTransitions,
            ))
            .when(t.show_transitions, |d| {
                d.child(
                    row().flex_wrap().gap_1().children(
                        crate::outfit::MOTION_TRANSITIONS
                            .iter()
                            .map(|&(label, name)| btn(label, LoadMotion(name))),
                    ),
                )
            })
            .when_some(self.view.as_ref(), |d, v| {
                let rig = v.rig_stats();
                d.child(note(format!(
                    "{} bones · {} / {} vertices bound",
                    rig.bones, rig.posed_vertices, rig.weighted_vertices
                )))
                .when(rig.bones == 0 || rig.posed_vertices == 0, |d| {
                    d.child(note("No compatible rig"))
                })
                .when(rig.bones > 0, |d| {
                    d.child(note(v.bone_names().take(3).collect::<Vec<_>>().join(" · ")))
                        .child(btn(
                            if t.skeleton {
                                "Hide skeleton"
                            } else {
                                "Show skeleton"
                            },
                            Skeleton,
                        ))
                })
                .when(rig.posed_vertices > 0, |d| {
                    d.child(btn(
                        if t.phase.is_some() {
                            "Rest pose"
                        } else {
                            "Pose mesh"
                        },
                        if v.animation
                            .as_ref()
                            .is_some_and(|c| c.fitting_pose().is_some())
                        {
                            ClipClear
                        } else {
                            Pose
                        },
                    ))
                })
                .when(
                    rig.posed_vertices > 0
                        || !t.frames.is_empty()
                        || v.animation
                            .as_ref()
                            .is_some_and(|clip| v.animation_uv_matches(clip)),
                    |d| {
                        d.child(row().flex_wrap().child(btn(
                            t.motion_speed.label(),
                            PlaybackSpeed(t.motion_speed.next()),
                        )))
                    },
                )
            })
            .when(t.frames.is_empty(), |d| {
                d.child(btn("Load YCD or XML", Clips))
            })
            .when_some(
                t.library
                    .as_ref()
                    .filter(|lib| lib.clips()[t.clip].fitting_pose().is_none()),
                |d, lib| {
                    let clip = &lib.clips()[t.clip];
                    let matched = self.view.as_ref().map_or(0, |v| {
                        v.animation_matches(v.animation.as_ref().unwrap_or(clip))
                    });
                    d.child(note(format!(
                        "{} / {} · {} · {} bones",
                        t.clip + 1,
                        lib.clips().len(),
                        clip.name(),
                        matched
                    )))
                    .child(note(format!(
                        "{:.2} / {:.2} s",
                        t.phase.unwrap_or_default() * clip.duration(),
                        clip.duration()
                    )))
                    .when(clip.has_uv_tracks(), |d| {
                        d.when_some(self.view.as_ref(), |d, v| {
                            let targets = clip.uv_targets();
                            if !v.animation_uv_compatible(clip) {
                                return d.child(note("No matching UV material"));
                            }
                            if targets.len() == 1 {
                                return d.child(note("UV animation active"));
                            }
                            let materials = v.uv_materials();
                            let index = t.uv_material % materials.len().max(1);
                            let Some(&material) = materials.get(index) else {
                                return d;
                            };
                            let label = v
                                .animation_uv_binding(material)
                                .filter(|id| targets.contains(id))
                                .map_or_else(|| "Static".to_owned(), |id| format!("Target {id}"));
                            d.child(note(format!(
                                "UV {}/{} · Layer {} · Drawable {} · Shader {}",
                                index + 1,
                                materials.len(),
                                material.layer + 1,
                                material.drawable + 1,
                                material.shader + 1
                            )))
                            .child(note(label))
                            .child(
                                row()
                                    .flex_wrap()
                                    .child(btn("Material →", UvMaterialStep))
                                    .child(btn("Target →", UvTargetStep)),
                            )
                        })
                    })
                    .when(clip.has_root_motion(), |d| {
                        d.child(btn(
                            if t.root_motion {
                                "Lock root"
                            } else {
                                "Follow root motion"
                            },
                            RootMotion,
                        ))
                    })
                    .when(clip.has_facial_tracks(), |d| {
                        d.child(note(format!(
                            "{} facial tags · {}",
                            clip.facial_source_tags().len(),
                            if !t.face.choices.is_empty() {
                                "Mapped"
                            } else if t.face.source.is_some() {
                                "No match - direct tags"
                            } else {
                                "Direct tags"
                            }
                        )))
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn("Face template", FaceTemplate))
                                .child(btn("Load face map", FaceLoad)),
                        )
                        .when(t.face.choices.len() > 1, |d| {
                            d.child(
                                row()
                                    .flex_wrap()
                                    .child(btn("Prev", FaceStep(-1)))
                                    .child(format!(
                                        "Expression {} / {}",
                                        t.face.index + 1,
                                        t.face.choices.len()
                                    ))
                                    .child(btn("Next", FaceStep(1))),
                            )
                        })
                    })
                    .when(t.face.source.is_some(), |d| {
                        d.child(btn("Clear face map", FaceClear))
                    })
                    .child(
                        row()
                            .flex_wrap()
                            .child(btn("Prev clip", ClipStep(-1)))
                            .child(btn("Next clip", ClipStep(1))),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .child(btn("−5%", ClipSeek(-0.05)))
                            .child(btn("+5%", ClipSeek(0.05)))
                            .child(btn("Unload", ClipClear)),
                    )
                },
            )
            .child(btn(
                if t.frames.is_empty() {
                    "Load pose or cloth frames"
                } else {
                    "Close frame sequence"
                },
                Frames,
            ))
            .when(!t.frames.is_empty(), |d| {
                d.child(
                    row()
                        .flex_wrap()
                        .child(btn("Prev", Step(-1)))
                        .child(format!("{}/{}", t.frame + 1, t.frames.len()))
                        .child(btn("Next", Step(1))),
                )
            })
    }
    pub(super) fn view_controls(&self, cx: &Context<Self>) -> Stateful<Div> {
        use Tool::*;
        use preview::RenderMode as Mode3d;
        use preview::lighting::LightingPreset as LightMode;
        let t = &self.tools;
        let btn = |label, a| {
            Self::button(
                label,
                Action::Tool(a),
                matches!(a,RenderMode(mode) if mode==t.render_mode)
                    || matches!(a,SkinLight(mode) if mode==t.lighting.skin_highlights)
                    || matches!(a,Light(preset) if t.lighting.panorama.is_none() && preset==t.lighting.preset),
                cx,
            )
        };
        let camera_controls = col()
            .when(self.view.as_ref().is_some_and(|v| v.has_geometry()), |d| {
                d.when(
                    t.only_active || self.view.as_ref().is_some_and(|v| v.has_outfit_layers()),
                    |d| {
                        d.child(Self::button(
                            if t.only_active {
                                "Restore outfit"
                            } else {
                                "Only selected garment"
                            },
                            Action::Tool(OnlyActive),
                            t.only_active,
                            cx,
                        ))
                    },
                )
                .when(self.floor, |panel| {
                    panel
                        .child(Self::button(
                            if self.pinned_floor.is_some() {
                                "Release floor"
                            } else {
                                "Pin floor under garment"
                            },
                            Action::PinFloor,
                            self.pinned_floor.is_some(),
                            cx,
                        ))
                        .when_some(
                            self.clearance_mm.filter(|_| self.view.is_some()),
                            |d, mm| {
                                d.child(div().text_sm().child(match mm {
                                    0 => "Rest pose · On floor".into(),
                                    n if n < 0 => {
                                        format!("Rest pose · {} mm below floor", n.unsigned_abs())
                                    }
                                    n => format!("Rest pose · {n} mm above floor"),
                                }))
                            },
                        )
                })
            })
            .child(note(self.renderer.status.clone()))
            .child(Self::button(
                self.renderer.quality.label(),
                Action::TextureQuality,
                false,
                cx,
            ))
            .child(
                row()
                    .child(Self::button(
                        match self.renderer.samples {
                            2 => "MSAA 2×",
                            4 => "MSAA 4×",
                            _ => "MSAA off",
                        },
                        Action::Antialiasing,
                        false,
                        cx,
                    ))
                    .child(Self::button(
                        if self.renderer.auto_budget {
                            "GPU auto"
                        } else {
                            match self.renderer.budget_mib {
                                128 => "128 MiB",
                                256 => "256 MiB",
                                512 => "512 MiB",
                                _ => "1024 MiB",
                            }
                        },
                        Action::GpuBudget,
                        false,
                        cx,
                    )),
            )
            .child(Self::button(
                "Native motion resolution",
                Action::NativeMotion,
                self.renderer.native_motion,
                cx,
            ))
            .when_some(self.renderer.failure.as_ref(), |d, (e, _)| {
                d.child(note(format!("GPU fallback · {e}")))
            })
            .child(Self::button(
                if self.renderer.failure.is_some() {
                    "Retry GPU"
                } else if self.renderer.accelerated {
                    "Use CPU"
                } else {
                    "Use GPU"
                },
                Action::Renderer,
                false,
                cx,
            ))
            .when(self.view.as_ref().is_some_and(|v| v.has_geometry()), |d| {
                d.child(Self::button(
                    "Save four views PNG",
                    Action::FourViews,
                    false,
                    cx,
                ))
                .child(Self::button(
                    "Export turntable GIF",
                    Action::TurntableGif,
                    false,
                    cx,
                ))
            })
            .child(
                row()
                    .child(Self::button(
                        if self.uhd { "4K wide" } else { "1600 square" },
                        Action::Resolution,
                        false,
                        cx,
                    ))
                    .child(Self::button(
                        if self.transparent {
                            "Transparent"
                        } else {
                            "Opaque"
                        },
                        Action::Transparency,
                        false,
                        cx,
                    )),
            );
        col()
            .id("viewport-settings")
            .accessible_scope()
            .occlude()
            .absolute()
            .top(px(36.))
            .right_1()
            .bottom(px(84.))
            .w(px(294.))
            .max_w_full()
            .bg(rgb(PANEL))
            .overflow_y_scroll()
            .p_2()
            .gap_1()
            .text_xs()
            .border_1()
            .border_color(rgb(ui::BORDER_STRONG))
            .child(
                row()
                    .justify_between()
                    .child(ui::icon("\u{e722}"))
                    .child(div().flex_1().child("Camera and lighting"))
                    .child(btn("Close", OutfitSection(1))),
            )
            .child(note("Drag to orbit · Right-drag to pan · Scroll to zoom"))
            .child(note("Ctrl+arrows pan · Ctrl+Shift+arrows orbit · +/− zoom"))
            .child(
                row().flex_wrap().children(
                    [
                        ("View 1", "View 1 •", self.p.camera.is_some()),
                        ("View 2", "View 2 •", self.p.detail_views[0].is_some()),
                        ("View 3", "View 3 •", self.p.detail_views[1].is_some()),
                    ]
                        .into_iter()
                        .enumerate()
                        .map(|(slot, (empty, saved, occupied))| {
                            Self::button(
                                if occupied { saved } else { empty },
                                Action::CameraSlot(slot),
                                self.camera_slot == slot,
                                cx,
                            )
                        }),
                ),
            )
            .child(
                row()
                    .child(Self::button("Save camera", Action::SaveCamera, false, cx))
                    .when(self.selected_camera().is_some(), |r| {
                        r.child(Self::button("Recall", Action::RecallCamera, false, cx))
                    }),
            )
            .child(note(if t.lighting.panorama.is_some() {
                "HDR panorama".to_owned()
            } else {
                t.lighting.preset.description()
            }))
            .child(
                row()
                    .gap_1()
                    .child(btn("Studio", Light(LightMode::Studio)))
                    .child(btn("Soft", Light(LightMode::Soft)))
                    .child(btn("Rim", Light(LightMode::Rim))),
            )
            .child(
                row()
                    .child(btn("Neutral", Light(LightMode::Neutral)))
                    .child(btn("Overcast", Light(LightMode::Overcast)))
                    .child(btn("Game preview", Light(LightMode::Game))),
            )
            .child(
                row()
                    .child(btn("Contrast", Light(LightMode::Contrast)))
                    .child(btn("Load HDR", LightHdr)),
            )
            .when(t.lighting.panorama.is_some(), |d| {
                d.child(btn("Clear HDR", LightClear))
            })
            .child(
                row()
                    .gap_1()
                    .child(btn("Daylight", Light(LightMode::Hour(12))))
                    .child(btn("Golden hour", Light(LightMode::Hour(17))))
                    .child(btn("Night", Light(LightMode::Hour(0)))),
            )
            .child(
                row()
                    .child(btn("−1 hour", LightHour(-1)))
                    .child(btn("+1 hour", LightHour(1))),
            )
            .when(
                !t.flat_maps
                    && t.render_mode == Mode3d::Lit
                    && (t.lighting.panorama.is_some() || t.lighting.preset != LightMode::Game),
                |d| {
                    use preview::lighting::SkinHighlights;
                    d.child(
                        row()
                            .gap_1()
                            .flex_wrap()
                            .child(note("Skin shine".to_owned()))
                            .child(btn("Matte", SkinLight(SkinHighlights::Matte)))
                            .child(btn("Soft", SkinLight(SkinHighlights::Soft)))
                            .child(btn("Original", SkinLight(SkinHighlights::Original))),
                    )
                },
            )
            .child(
                row()
                    .gap_1()
                    .child(btn("Lit", RenderMode(Mode3d::Lit)))
                    .child(btn("Unlit", RenderMode(Mode3d::Unlit)))
                    .child(btn("Clay", RenderMode(Mode3d::Clay))),
            )
            .child(
                row()
                    .gap_1()
                    .child(btn("Normals", RenderMode(Mode3d::Normals)))
                    .child(btn("UV grid", RenderMode(Mode3d::Checker))),
            )
            .when(t.render_mode == Mode3d::Checker, |d| {
                d.child(note("Red marks missing UVs."))
            })
            .child(Self::button(
                "Ground shadow",
                Action::Tool(GroundShadow),
                t.ground_shadow,
                cx,
            ))
            .child(camera_controls)
            .when_some(
                self.view.as_ref().and_then(|v| v.section_info()),
                |d, (description, hidden)| {
                    use preview::Visibility;
                    d.child(note(description.clone()).accessible_name(description))
                        .when(!t.comparing && t.editor.is_none(), |d| {
                            d.child(btn("Inspect surface   M", MeshPick).accessible_checked(t.mesh_cursor.is_some()))
                        })
                        .child(
                            row()
                                .child(btn("Prev mesh", MeshStep(-1)))
                                .child(btn("Next mesh", MeshStep(1))),
                        )
                        .child(
                            row()
                                .child(btn(
                                    if hidden { "Show" } else { "Hide" },
                                    MeshVisibility(Visibility::Toggle),
                                ))
                                .child(btn("Solo", MeshVisibility(Visibility::Solo)))
                                .child(btn("Show all", MeshVisibility(Visibility::All))),
                        )
                },
            )
            .child(row().child(btn("Pin render", Pin)).child(btn(
                if t.side_by_side {
                    "Single view"
                } else {
                    "Side by side"
                },
                SideBySide,
            )))
            .child(btn("Pin 3D reference", PinScene))
            .child(btn("Compare game screenshot…", GameCapture))
            .when(t.pinned.is_some(), |d| {
                d.child(
                    row()
                        .child(btn(
                            if t.comparing {
                                "Show live"
                            } else {
                                "Show pinned"
                            },
                            ShowPinned,
                        ))
                        .child(btn(
                            if t.wipe.is_some() { "End wipe" } else { "Wipe" },
                            Wipe,
                        ))
                        .child(btn("Clear pin", ClearPin)),
                )
            })
            .when_some(self.view.as_ref(), |d, v| {
                let m: preview::MeshStats = v.mesh_stats();
                d.child(note(format!(
                    "{} vertices · {} triangles\nUVs: {} missing, {} collapsed, {} outside",
                    m.vertices,
                    m.triangles,
                    m.missing_uv_triangles,
                    m.degenerate_uv_triangles,
                    m.out_of_bounds_uv_triangles
                )))
                .child(btn("Export UV template", Template))
            })
            .when_some(self.view.as_ref(), |d, v| {
                let [diffuse, normal, specular] = v.material_map_counts();
                d.child(note(format!(
                    "Diffuse {diffuse} · Normal {normal} · Specular {specular}"
                )))
                .child(
                    row()
                        .child(btn("Shared YTDs", SharedMaps(true)))
                        .when(t.shared_maps.is_some(), |d| {
                            d.child(btn("Clear", SharedMaps(false)))
                        }),
                )
                .when_some(t.shared_maps.as_deref(), |d, m| {
                    d.child(note(format!("{} unique shared maps", m.count())))
                        .child(
                            row()
                                .child(btn("Attach YTD", AttachShared(false)))
                                .when(!t.selected.is_empty(), |d| {
                                    d.child(btn("To marked", AttachShared(true)))
                                }),
                        )
                })
                .child(btn(
                    if t.highlight_missing && t.render_mode == preview::RenderMode::Lit {
                        "Hide missing maps"
                    } else {
                        "Highlight missing maps"
                    },
                    HighlightMissing,
                ))
                .when(t.highlight_missing, |d| {
                    let missing = v.missing_maps();
                    d.child(note(format!("{} unresolved", missing.len())))
                        .children(missing.into_iter().map(|name| note(name.to_owned())))
                })
                .child(btn(
                    if t.flat_maps {
                        "Enable surface maps"
                    } else {
                        "Disable surface maps"
                    },
                    SurfaceMaps,
                ))
            })
            .child(
                row()
                    .child(btn("Change LOD", Lod))
                    .child(note(t.lod.map_or_else(
                        || {
                            self.view
                                .as_ref()
                                .map_or_else(|| "Auto".into(), |v| v.auto_detail_label())
                        },
                        |l| format!("Level {l}"),
                    ))),
            )
            .when(!t.lods.is_empty(), |d| {
                d.child(btn("Auto LOD", PickLod(None)))
                    .children(t.lods.iter().map(|r| {
                        row()
                            .child(btn(
                                ["LOD 0", "LOD 1", "LOD 2", "LOD 3"][r.level],
                                PickLod(Some(r.level)),
                            ))
                            .child(note(format!("{} tris · {} verts", r.triangles, r.vertices)))
                    }))
            })
            .child(btn("Export OBJ", Obj))
            .child(btn(
                if t.thumbnail_alternates {
                    "Include alternates · On"
                } else {
                    "Include alternates · Off"
                },
                ThumbnailAlternates,
            ))
            .child(btn(
                if t.selected.is_empty() {
                    "Export thumbnails"
                } else {
                    "Marked thumbnails"
                },
                Thumbs,
            ))
            .child(btn(
                if t.selected.is_empty() {
                    "All variation thumbnails"
                } else {
                    "Marked variation thumbnails"
                },
                VariationThumbs,
            ))
    }

    fn issue_table(&self, start: usize, cx: &Context<Self>) -> Div {
        use Tool::*;
        let t = &self.tools;
        let btn = |label, a| Self::button(label, Action::Tool(a), false, cx);
        let header = |label: &'static str, column| {
            let arrow = match t.issue_sort {
                Some((key, desc)) if key == column => {
                    if desc {
                        " ↓"
                    } else {
                        " ↑"
                    }
                }
                _ => "",
            };
            div()
                .id(label)
                .accessible_name(format!(
                    "Sort issues by {}{}",
                    if column == IssueColumn::Severity { "severity" } else { label },
                    match t.issue_sort {
                        Some((key, true)) if key == column => ", descending",
                        Some((key, false)) if key == column => ", ascending",
                        _ => "",
                    }
                ))
                .cursor_pointer()
                .truncate()
                .text_color(rgb(MUTED))
                .hover(|d| d.text_color(rgb(ui::TEXT_PRIMARY)))
                .child(format!("{label}{arrow}"))
                .on_click(
                    cx.listener(move |s, _, _, cx| s.act(Action::Tool(SortIssues(column)), cx)),
                )
        };
        let mut table = col().gap_0().child(
            row()
                .bg(rgb(ui::BG_CARD))
                .px_1()
                .py_1()
                .child(
                    header("!", IssueColumn::Severity)
                        .w(px(24.))
                        .tooltip(|_, cx| cx.new(|_| ButtonHint("Sort by severity".into())).into()),
                )
                .child(header("Asset ID", IssueColumn::Asset).flex_1())
                .child(header("Issue", IssueColumn::Cause).flex_1())
                .child(div().w(px(66.)).child("Fix"))
                .child(div().w(px(26.)).child("Go")),
        );
        for j in t.issue_order().iter().copied().skip(start).take(CHECK_ROWS) {
            let f = t.findings.get(j);
            let fatal = f.is_some_and(|f| f.fatal);
            let (file, cause, detail) = if let Some(f) = f {
                let file = asset_leaf(f.source_asset());
                let cause = issue_label(&f.detail).to_owned();
                (
                    if file.is_empty() {
                        "Project".into()
                    } else {
                        file
                    },
                    cause,
                    if f.linked_to(&self.p.items) {
                        format!(
                            "Row {} · ID {} · {}",
                            f.item + 1,
                            self.p.items[f.item].index,
                            f.message()
                        )
                    } else {
                        f.message()
                    },
                )
            } else {
                let warning = t.warnings[j - t.findings.len()].clone();
                ("Project".into(), warning.clone(), warning)
            };
            let hint = SharedString::from(format!(
                "{} · {detail}",
                if fatal { "Blocking" } else { "Warning" }
            ));
            let target = format!("{file}. {hint}");
            let linked = f.is_some_and(|f| f.linked_to(&self.p.items));
            let (label, action) = issue_fix(&self.p, j, f);
            let comparing = matches!(action, Action::Tool(DuplicateFor(index, peer))
                if t.reviewing_duplicates() && t.duplicate_groups[t.duplicate_index] == [peer, index]);
            table = table.child(
                row()
                    .id(("finding", j))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            s.open_context(crate::MenuTarget::Finding(j), e.position, cx);
                        }),
                    )
                    .px_1()
                    .h(px(26.))
                    .border_b_1()
                    .border_color(rgb(ui::BORDER_SUBTLE))
                    .hover(|d| d.bg(rgb(ui::BG_CONTROL)))
                    .when(t.issue_cursor == Some(j) || comparing, |d| {
                        d.bg(rgb(ui::ACCENT_SOFT))
                            .border_l_2()
                            .border_color(rgb(ui::ACCENT_BORDER))
                    })
                    .tooltip(move |_, cx| cx.new(|_| ButtonHint(hint.clone())).into())
                    .child(
                        div()
                            .w(px(24.))
                            .text_color(rgb(if fatal {
                                ui::DANGER_TEXT
                            } else {
                                ui::WARNING_TEXT
                            }))
                            .child(ui::icon(if fatal { "\u{ea39}" } else { "\u{e7ba}" })),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(file))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(MUTED))
                            .child(cause),
                    )
                    .child({
                        let label = if comparing {
                            if f.is_some_and(|issue| issue.item == self.index) { "Original" } else { "Copy" }
                        } else {
                            label
                        };
                        div()
                            .w(px(66.))
                            .child(
                                Self::button(label, action, false, cx)
                                    .accessible_name(format!("{label}. {target}")),
                            )
                    })
                    .child(
                        div()
                            .w(px(26.))
                            .when(linked, |d| {
                                d.child(btn("→", ShowFinding(j)).accessible_name(format!("Go to {target}")))
                            }),
                    ),
            );
        }
        table
    }

    fn batch_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use Tool::*;
        let t = &self.tools;
        let i = &self.p.items[self.index];
        let catalog = self.name_list(window, cx);
        let marked = t.selected.len();
        let btn = |label, action| {
            Self::button(label, Action::Tool(action), false, cx)
                .flex_1()
                .min_w_0()
                .justify_center()
        };
        let pair = |a: (&'static str, Tool), b: (&'static str, Tool)| {
            row().child(btn(a.0, a.1)).child(btn(b.0, b.1))
        };
        let selection = ui::section_card_plain()
            .child(
                row()
                    .child(
                        note(if marked == 0 {
                            "Current garment".to_owned()
                        } else {
                            format!("{marked} marked")
                        })
                        .flex_1(),
                    )
                    .flex_wrap()
                    .when(t.marked_rows.is_none(), |r| {
                        r.child(btn(
                            if self.query.is_some() || self.issues_only {
                                "Mark results"
                            } else {
                                "Mark all"
                            },
                            MarkMatches,
                        ))
                    })
                    .when(marked > 0, |r| r.child(btn("Unmark", Clear))),
            )
            .when(marked > 0, |d| {
                d.child(pair(
                    ("Rename marked", RenameMarked),
                    (
                        if t.bulk_only {
                            "Show layers"
                        } else {
                            "Hide layers"
                        },
                        LayerMarked,
                    ),
                ))
            })
            .child(pair(("Flip gender", Bulk), ("Set group", SetGroup)));
        let mut review = ui::section_card_plain();
        for scans in crate::wardrobe::SCANS.chunks_exact(2) {
            review = review.child(pair(
                (scans[0].0, AdvancedDuplicates(scans[0].1)),
                (scans[1].0, AdvancedDuplicates(scans[1].1)),
            ));
        }
        review = review
            .child(pair(
                ("Match current", MatchingModels),
                ("Review groups", DuplicateGroups),
            ))
            .when_some(t.duplicate_groups.get(t.duplicate_index), |d, group| {
                d.child(
                    row()
                        .child(
                            note(format!(
                                "Group {} / {} · {} models",
                                t.duplicate_index + 1,
                                t.duplicate_groups.len(),
                                group.len()
                            ))
                            .flex_1(),
                        )
                        .when(t.duplicate_groups.len() > 1, |r| {
                            r.child(Self::button(
                                "Previous",
                                Action::Tool(StepDuplicate(true)),
                                false,
                                cx,
                            ))
                            .child(Self::button(
                                "Next",
                                Action::Tool(StepDuplicate(false)),
                                false,
                                cx,
                            ))
                        }),
                )
                .when_some(t.duplicate_details.get(t.duplicate_index), |d, detail| {
                    d.child(note(detail.label.clone()))
                })
                .when(self.p.addon && t.selected.iter().eq(group.iter()), |d| {
                    d.child(row().child(btn("Remove exact copies in group…", CleanGroup)))
                })
            })
            .when(marked > 1 || self.p.addon, |d| {
                d.child(
                    row()
                        .when(marked > 1, |r| r.child(btn("Merge marked…", Merge)))
                        .when(self.p.addon, |r| {
                            r.child(btn("All exact copies…", Deduplicate))
                        }),
                )
            });
        let tags = ui::section_card_plain()
            .when_some(t.group_target, |d, (idx, _)| {
                d.child(note(format!("Garment {} only", idx + 1)))
            })
            .child(
                row()
                    .flex_wrap()
                    .child(btn(
                        if t.catalog.is_some() && !t.group_catalog {
                            "Hide tags"
                        } else {
                            "Browse tags"
                        },
                        TagCatalog,
                    ))
                    .child(btn(
                        if t.catalog.is_some() && t.group_catalog {
                            "Hide groups"
                        } else {
                            "Browse groups"
                        },
                        GroupCatalog,
                    )),
            )
            .when(!i.source_group.trim().is_empty(), |d| {
                d.child(note(format!("Group · {}", i.source_group)).truncate())
                    .child(
                        row()
                            .flex_wrap()
                            .child(btn("Rename group", RenameCurrentGroup))
                            .child(btn("Clear group", ClearCurrentGroup)),
                    )
            })
            .when_some(catalog, |d, list| {
                d.child(list).child(btn(
                    if t.group_catalog {
                        "New group"
                    } else {
                        "New tag"
                    },
                    CreateName(t.group_catalog),
                ))
            })
            .child(
                row()
                    .flex_wrap()
                    .child(btn("Add tag", Tag))
                    .child(btn("Remove tag", RemoveTag)),
            )
            .when_some(t.tag_prompt(cx), |d, prompt| d.child(prompt));
        let organisation = ui::section_card_plain()
            .child(
                row()
                    .child(btn("Mark over 26", MarkOverflow))
                    .when(self.p.addon, |r| {
                        r.child(btn("Split over 26", SplitTextures))
                    }),
            )
            .child(
                row()
                    .child(btn("Sort by group", Group))
                    .when(marked > 0, |r| {
                        r.child(
                            Self::button("Blank marked…", Action::ReserveMarked, false, cx)
                                .flex_1()
                                .min_w_0()
                                .justify_center(),
                        )
                    }),
            );
        use texture_export::Format;
        let export = ui::section_card_plain().child(
            row().children(
                [
                    ("All", Format::All),
                    ("YDD", Format::Ydd),
                    ("YTD", Format::Ytd),
                    ("PNG", Format::Png),
                    ("DDS", Format::Dds),
                ]
                .into_iter()
                .map(|(name, format)| btn(name, SourceOriginals(format))),
            ),
        );
        col()
            .gap_0()
            .child(self.fold("Selection", selection, cx))
            .child(self.fold("Duplicate review", review, cx))
            .child(self.fold("Tags and groups", tags, cx))
            .child(self.fold("Project order and IDs", organisation, cx))
            .child(self.fold("Export originals", export, cx))
    }

    pub fn inspector(
        &self,
        detail: Div,
        advanced: Div,
        texture_detail: Div,
        scroll: &ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        use Tool::*;
        let t = &self.tools;
        let i = &self.p.items[self.index];
        let (_, inspector_width) = self.sidebar_widths(window.viewport_size().width.into());
        let entry_lists = window.use_state(cx, |_, _| {
            std::array::from_fn::<_, 2, _>(|_| {
                (UniformListScrollHandle::default(), std::cell::Cell::new(None))
            })
        });
        let session = || col()
            .child(Self::button(
                "Project details",
                Action::ProjectDetails,
                false,
                cx,
            ))
            .child(Self::button(
                "Resource report",
                Action::Tool(ResourceReport),
                false,
                cx,
            ))
            .child(Self::button(
                "New from settings",
                Action::NewFromSettings,
                false,
                cx,
            ))
            .child(Self::button(
                "New from editor preset",
                Action::NewFromPreset,
                false,
                cx,
            ))
            .child(Self::button(
                "Export editor preset",
                Action::ExportEditorPreset,
                false,
                cx,
            ))
            .child(Self::button(
                "Save as   Ctrl+Shift+S",
                Action::SaveAs,
                false,
                cx,
            ))
            .child(Self::button(
                "Save snapshot",
                Action::SnapshotProject,
                false,
                cx,
            ))
            .child(Self::button(
                "Browse project backups",
                Action::BrowseVersions,
                false,
                cx,
            ))
            .child(Self::button(
                "Restore snapshot",
                Action::RestoreSnapshot,
                false,
                cx,
            ))
            .child(Self::button(
                "Compare with saved",
                Action::CompareSaved,
                false,
                cx,
            ))
            .child(Self::button(
                "Reload from disk",
                Action::ReloadProject,
                false,
                cx,
            ))
            .child(Self::button(
                if self.server.is_some() {
                    "Stop MCP"
                } else {
                    "Start MCP"
                },
                Action::Mcp,
                false,
                cx,
            ))
            .when(self.server.is_some(), |d| {
                d.child(Self::button(
                    "Copy MCP settings",
                    Action::CopyConnection,
                    false,
                    cx,
                ))
            });

        let entry_list = |embedded: bool, count: usize, selected: usize| {
            let id = if embedded { "ydd-entries" } else { "ytd-entries" };
            let (handle, previous) = &entry_lists.read(cx)[usize::from(embedded)];
            let current = Some((self.active, self.index, t.alt, self.texture, selected));
            if previous.replace(current) != current && selected < count {
                handle.scroll_to_item(selected, ScrollStrategy::Center);
            }
            uniform_list(
                id,
                count,
                cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                    let names = if embedded { &s.tools.embedded_names } else { &s.tools.names };
                    range.filter_map(|index| {
                        let name = names.get(index)?.clone();
                        let step = index as i32 - selected as i32;
                        let tool = if embedded { EmbeddedEntry(step) } else { Entry(step) };
                        let marker = if selected == index { "✓ " } else { "" };
                        Some(div()
                            .id((id, index))
                            .accessible_name(format!(
                                "{} texture {} of {count}, {name}{}",
                                if embedded { "YDD" } else { "YTD" }, index + 1,
                                if selected == index { ", selected" } else { "" }
                            ))
                            .h(px(28.))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .truncate()
                            .bg(rgb(if selected == index { ACTIVE } else { PANEL }))
                            .hover(|s| s.bg(rgb(0x454545)))
                            .child(format!("{marker}{}   {name}", index + 1))
                            .tooltip(move |_, cx| cx.new(|_| AssetHint(name.clone())).into())
                            .on_click(cx.listener(move |s, _, _, cx| s.act(Action::Tool(tool), cx))))
                    }).collect()
                }),
            )
            .track_scroll(handle)
            .h(px(count.min(5) as f32 * 28.))
            .flex_none()
        };
        // Primary 4-tab segmented bar for beginners; Project (4) and Batch (5) stay accessible
        // via Settings, Bulk Action Bar, Ctrl+5/6, and the Command Palette.
        let primary_tabs: [(u8, &str, &str); 4] = [
            (0, "Garment", "\u{e70f}"),
            (3, "Textures", "\u{e91b}"),
            (1, "Outfit", "\u{e77b}"),
            (2, "Issues", "\u{e73e}"),
        ];
        let (err_count, warn_count) = self.health_counts();
        let issue_total = err_count + warn_count;
        let mut tab_bar = row()
            .gap_0()
            .border_b_1()
            .border_color(rgb(ui::BORDER_SUBTLE));
        for (page, label, glyph) in primary_tabs {
            let active = t.page == page;
            let show_dot = page == 2 && issue_total > 0;
            tab_bar = tab_bar.child(
                row()
                    .id(("inspector-tab", page as usize))
                    .accessible_name(format!(
                        "{label} tab{}, Ctrl+{}{}",
                        if active { ", selected" } else { "" }, page + 1,
                        if show_dot { format!(", {err_count} blocking, {warn_count} warnings") } else { String::new() }
                    ))
                    .flex_1()
                    .justify_center()
                    .gap(px(3.))
                    .py(px(5.))
                    .border_b_2()
                    .border_color(rgb(if active { ui::ACCENT_BORDER } else { PANEL }))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(rgb(if active {
                        0xffffff
                    } else {
                        crate::ui::TEXT_MUTED
                    }))
                    .hover(|s| s.bg(rgb(ui::BG_CONTROL)))
                    .child(ui::icon(glyph))
                    .when(inspector_width >= 308., |d| d.child(label))
                    .tooltip(move |_, cx| cx.new(|_| ButtonHint(
                        format!("{label} · Ctrl+{} · Alt+PgUp/PgDn scrolls inspector", page + 1).into()
                    )).into())
                    .when(show_dot, |r| {
                        r.child(crate::ui::dot(if err_count > 0 {
                            crate::ui::Tone::Danger
                        } else {
                            crate::ui::Tone::Warning
                        }))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| s.act(Action::Tool(Page(page)), cx))),
            );
        }
        let tabs = col()
            .gap_2()
            .child(
                row()
                    .gap_1()
                    .child(div().flex_1().min_w_0().child(tab_bar))
                    .child(
                        crate::ui::styled_button("insp-collapse", "▸", crate::ui::BtnStyle::Ghost)
                            .accessible_name("Collapse inspector")
                            .on_click(
                                cx.listener(|s, _, _, cx| s.act(Action::ToggleSidebar(false), cx)),
                            ),
                    ),
            )
            .when(matches!(t.page, 4 | 5), |d| {
                d.child(
                    row()
                        .justify_between()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(rgb(ui::BORDER_SUBTLE))
                        .child(
                            row()
                                .child(ui::icon(if t.page == 4 { "\u{e8b7}" } else { "\u{e762}" }))
                                .child(if t.page == 4 { "Project" } else { "Batch edit" }),
                        )
                        .child(
                            crate::ui::styled_button(
                                "insp-back-garment",
                                "← Back to garment",
                                crate::ui::BtnStyle::Ghost,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.act(Action::Tool(Page(0)), cx))),
                        ),
                )
            });
        let recover_flags = i
            .durty_options
            .as_ref()
            .filter(|o| !o.reviewed)
            .map(|_| Self::button("Recover flags from FiveM", Action::RecoverFlags, false, cx));
        let recover_audio = i
            .behavior
            .pending_durty_audio
            .map(|_| Self::button("Recover from FiveM", Action::RecoverAudio, false, cx));
        let hide_hair_toggle = || {
            crate::ui::toggle_row("mask-hide-hair", "Hide hair under mask", "", i.hides_hair())
                .on_click(cx.listener(|s, _, _, cx| s.act(Action::Tool(HideHair), cx)))
        };
        let show_layers = t.page == 1 && t.outfit_section == 0;
        let saved_looks = self
            .path
            .as_deref()
            .filter(|_| show_layers && !t.folded.contains("Saved outfits"))
            .map_or_else(|| Ok(Vec::new()), crate::outfit::library::names);
        let saved_look_rows: Vec<_> = saved_looks
            .iter()
            .flatten()
            .enumerate()
            .map(|(idx, name)| {
                div()
                    .id(("saved-look-row", idx))
                    .accessible_name(format!("Wear saved outfit {name}"))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py(px(5.))
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(crate::ui::BG_PANEL))
                    .border_1()
                    .border_color(rgb(crate::ui::BORDER_SUBTLE))
                    .hover(|h| h.bg(rgb(crate::ui::BG_CONTROL_HOVER)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(crate::ui::TEXT_PRIMARY))
                            .truncate()
                            .child(name.clone()),
                    )
                    .child(crate::ui::badge("Wear", crate::ui::Tone::Accent))
                    .on_click(cx.listener(move |s, _, _, cx| s.act(Action::OpenLookNamed(idx), cx)))
            })
            .collect();
        let ped_dir = show_layers
            .then(|| default_ped_dir(i.gender == "female"))
            .flatten();
        let character_mode = if t.only_active {
            Some(2)
        } else if t.visible_bodies() > 0 {
            Some(1)
        } else if t.hide_default_ped {
            Some(2)
        } else {
            ped_dir.as_ref().map(|_| 0)
        };
        let layers_dir = ped_dir.as_ref().filter(|_| t.outfit_section == 0);
        let ped_parts_card =
            layers_dir.map(|ped_dir| {
                let models = ped_models(ped_dir);
                let rows = t.preview_rows();
                let layers = rows.iter().filter_map(|&idx| self.p.items.get(idx));
                let mut card = ui::section_card_plain();
                for (slot_idx, &(slot, label)) in PED_SLOTS.iter().enumerate() {
                    let Some(variants) = models.get(slot) else {
                        continue;
                    };
                    let replacement = ped_replacement(slot, i, layers.clone());
                    let hidden = t.hide_default_ped
                        || t.hidden_ped_slots.contains(slot)
                        || replacement.is_some();
                    let chosen = t
                        .ped_slot_variant
                        .get(slot)
                        .copied()
                        .unwrap_or_else(|| default_ped_variant_index(slot, variants))
                        % variants.len();
                    let stem = variants[chosen]
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    card =
                        card.child(
                            row()
                                .w_full()
                                .justify_between()
                                .gap_1()
                                .child(
                                    row()
                                        .id(("ped-part-toggle", slot_idx))
                                        .accessible_name(format!("{label}, {}", replacement.unwrap_or(&stem)))
                                        .accessible_checked(!hidden)
                                        .accessible_disabled(replacement.is_some())
                                        .flex_1()
                                        .min_w_0()
                                        .gap_2()
                                        .child(crate::ui::checkbox(!hidden))
                                        .child(
                                            row()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(rgb(if hidden {
                                                            crate::ui::TEXT_DIM
                                                        } else {
                                                            crate::ui::TEXT_PRIMARY
                                                        }))
                                                        .child(label),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(crate::ui::TEXT_DIM))
                                                        .truncate()
                                                        .child(replacement.map(str::to_owned).unwrap_or(stem)),
                                                ),
                                        )
                                        .when(replacement.is_none(), |r| {
                                            r.cursor_pointer().on_click(cx.listener(move |s, _, _, cx| {
                                                s.act(Action::Tool(TogglePedSlot(slot)), cx)
                                            }))
                                        }),
                                )
                                .when(variants.len() > 1 && replacement.is_none(), |r| {
                                    r.child(
                                        row()
                                            .gap(px(2.))
                                            .child(
                                                crate::ui::styled_button(
                                                    ("ped-prev", slot_idx),
                                                    "‹",
                                                    crate::ui::BtnStyle::Chip(false),
                                                )
                                                .accessible_name(format!("Previous {label} variant"))
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    s.act(Action::Tool(CyclePedSlot(slot, -1)), cx)
                                                })),
                                            )
                                            .child(
                                                crate::ui::styled_button(
                                                    ("ped-next", slot_idx),
                                                    "›",
                                                    crate::ui::BtnStyle::Chip(false),
                                                )
                                                .accessible_name(format!("Next {label} variant"))
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    s.act(Action::Tool(CyclePedSlot(slot, 1)), cx)
                                                })),
                                            ),
                                    )
                                }),
                        );
                }
                self.fold(
                    if i.gender == "female" {
                        "Female body parts"
                    } else {
                        "Male body parts"
                    },
                    card.child(
                        row().gap_1().child(
                            crate::ui::styled_button(
                                "ped-reset-all",
                                "Reset parts",
                                crate::ui::BtnStyle::Chip(false),
                            )
                            .on_click(
                                cx.listener(|s, _, _, cx| s.act(Action::Tool(ResetPedSlots), cx)),
                            ),
                        ),
                    ),
                    cx,
                )
            });
        let mut btn = |label, a| {
            let selected = matches!(a,PickColor if t.sampling)
                    || matches!(a,KeepPreview if i.keep_preview.is_some())
                    || matches!(a,CharacterMode(mode) if Some(mode)==character_mode)
                    || matches!(a,Paint if t.painting && !t.restoring)
                    || matches!(a,RestoreBrush if t.painting && t.restoring)
                    || matches!(a,MarkedBehavior(mode) if mode==t.marked_behavior)
                    || matches!(a,SoundChannel(second) if t.secondary_channel==second)
                    || matches!(a,SecondarySound(name) if t.marked_behavior.is_none() && i.behavior.secondary_audio==(name!="none").then(||pack::hash(name)))
                    || matches!(a,Sound(name) if t.marked_behavior.is_none() && i.behavior.pending_durty_audio.is_none() && name==i.behavior.sound())
                    || matches!(a,DrawableFlag(mask) if t.marked_behavior.is_none() && i.behavior.flags & mask!=0)
                    || matches!(a,PropRender(mode) if i.behavior.render==mode)
                    || matches!(a,Slot(slot) if !t.marked_categories && slot==i.slot)
                    || matches!(a,MarkedCategories if t.marked_categories)
                    || matches!(a,TextureLimit(n) if n==self.p.texture_limit.unwrap_or(1024))
                    || matches!(a,MapLimit(role,n) if self.p.map_limits[role]==n)
                    || matches!(a,ProjectSection(p) if t.project_section==p)
                    || matches!(a,OutfitSection(p) if t.outfit_section==p);
            let button = Self::button(label, Action::Tool(a), selected, cx);
            match a {
                ToggleSquareSnap => button
                    .accessible_name("Snap square to power of two")
                    .accessible_checked(!t.literal_halves),
                PickColor | KeepPreview | DrawableFlag(_) | Paint | RestoreBrush | MarkedCategories => {
                    button.accessible_checked(selected)
                }
                ProjectSection(_) | OutfitSection(_) | CharacterMode(_) | SoundChannel(_)
                | Sound(_) | SecondarySound(_) | PropRender(_) | Slot(_) | MarkedBehavior(_)
                    if selected => button.accessible_name(format!("{label}, selected")),
                ToggleLayer(index) | SelectLayer(index) | UnmarkLayer(index)
                | Unpin(index) | LayerTexture(index, _) => {
                    let layer = &self.p.items[index];
                    let model = asset_leaf(&layer.model);
                    if let LayerTexture(_, step) = a {
                        button.accessible_name(format!(
                            "{} texture for {model}, {} of {}",
                            if step < 0 { "Previous" } else { "Next" },
                            t.preview_variation(&self.p.items, index) + 1,
                            layer.textures.len()
                        ))
                    } else {
                        button.accessible_name(format!("{label} {model}"))
                    }
                }
                CycleSkin(index, _) | BodyTextures(index) | ClearSkin(index)
                | ToggleBody(index) | RemoveBody(index) | CycleBody(index, _)
                | SaveBodyDefault(index) | ClearSlotDefault(index) => {
                    let part = filename(&t.base[index].to_string_lossy());
                    let action = match a {
                        CycleSkin(_, step) if step < 0 => "Previous texture",
                        CycleSkin(..) => "Next texture",
                        ClearSkin(_) => "Clear textures",
                        BodyTextures(_) => "Choose textures",
                        _ => label,
                    };
                    button.accessible_name(format!("{action}, {part}"))
                }
                MakeupEdit(index, op) => {
                    let layer = &t.makeup_layers[index];
                    let action = match op {
                        extras::LayerEdit::Dim => "Decrease opacity",
                        extras::LayerEdit::Brighten => "Increase opacity",
                        _ => label,
                    };
                    button.accessible_name(format!(
                        "{action}, makeup layer {} of {}, {}, {}% opacity",
                        index + 1, t.makeup_layers.len(), layer.name, layer.opacity
                    ))
                }
                Fit(_) => button.accessible_name(format!(
                    "{} {label}", if i.slot == "feet" { "Heel height" } else { "Hair compression" }
                )),
                Shine(delta) | Falloff(delta) => {
                    let field = if matches!(a, Shine(_)) { "intensity" } else { "falloff" };
                    let direction = if delta < 0. { "Decrease" } else { "Increase" };
                    button.accessible_name(format!("{direction} {field} by {}", delta.abs()))
                }
                ShaderStep(step) => button.accessible_name(if step < 0 {
                    "Previous shader"
                } else {
                    "Next shader"
                }),
                _ => button,
            }
        };

        let panel = match t.page {
            3 if t.label.as_ref().is_some_and(|d| d.texture.is_some()) => {
                let draft = t.label.as_ref().unwrap();
                let index = draft.texture.unwrap();
                col()
                    .child(div().text_lg().child("Texture name"))
                    .child(div().truncate().child(filename(&i.textures[index])))
                    .child(
                        rename::label_field("Texture name", &draft.value, false, true, cx)
                            .p_2()
                            .rounded_md()
                            .bg(rgb(if draft.selected { ACTIVE } else { 0x393939 }))
                            .truncate()
                            .child(format!("{}▏", draft.value)),
                    )
                    .child(note("Enter saves · Esc cancels · Ctrl+V pastes"))
                    .child(
                        row()
                            .child(btn("Apply name", ApplyName(false)))
                            .child(btn("Cancel", CancelName)),
                    )
                    .when(i.texture_label(index).is_some(), |d| {
                        d.child(btn("Clear name", ApplyName(true)))
                    })
            }
            0 if t.label.is_some() => {
                let draft = t.label.as_ref().unwrap();
                let field = |label: &'static str, text: &str, code: bool| {
                    let active = draft.editing_code == code
                        && draft.series.as_ref().is_none_or(|series| series.jump.is_none());
                    rename::label_field(label, text, code, active, cx)
                        .p_2()
                        .rounded_md()
                        .bg(rgb(if active && draft.selected {
                            ACTIVE
                        } else {
                            0x393939
                        }))
                        .child(format!("{}{}", text, if active { "▏" } else { "" }))
                };
                col()
                    .child(div().text_lg().child(if draft.series.is_some() {
                        "Rename marked"
                    } else {
                        "Garment name"
                    }))
                    .child(div().truncate().child(if draft.series.is_some() {
                        format!("{} garments in project order", t.selected.len())
                    } else {
                        filename(&i.model)
                    }))
                    .child(btn("Language code", NameField(true)))
                    .child(field("Language code", &draft.language, true))
                    .child(note(if draft.series.is_some() || i.labels.is_empty() {
                        "Examples · en, fr, pt-br".to_owned()
                    } else {
                        format!(
                            "Saved · {}",
                            i.labels.keys().cloned().collect::<Vec<_>>().join(", ")
                        )
                    }))
                    .child(btn(
                        if draft.series.is_some() {
                            "Name prefix"
                        } else {
                            "Display name"
                        },
                        NameField(false),
                    ))
                    .child(field(
                        if draft.series.is_some() { "Name prefix" } else { "Display name" },
                        &draft.value,
                        false,
                    ))
                    .when_some(draft.series.as_ref(), |d, series| {
                        d.child(self.rename_review(draft, series, cx))
                    })
                    .child(note("Tab switches fields · Ctrl+V pastes"))
                    .child(
                        row()
                            .child(btn(
                                if draft.series.is_some() {
                                    "Apply to marked"
                                } else {
                                    "Apply name"
                                },
                                ApplyName(false),
                            ))
                            .child(btn("Cancel", CancelName)),
                    )
                    .when(
                        draft.series.is_none() && i.labels.contains_key(&draft.language),
                        |d| d.child(btn("Remove translation", ApplyName(true))),
                    )
            }
            0 if t.categories => {
                let mut choices = col()
                    .gap_1()
                    .child(
                        row()
                            .justify_between()
                            .child("Change category")
                            .child(btn("Cancel", Categories)),
                    )
                    .when(!t.selected.is_empty() || t.marked_categories, |d| {
                        d.child(
                            btn(
                                if t.marked_categories {
                                    "✓ Apply to marked"
                                } else {
                                    "Apply to marked"
                                },
                                MarkedCategories,
                            )
                            .child(format!(" ({})", t.selected.len()))
                            .w_full(),
                        )
                    })
                    .child(note("Updates export and shop category."));
                for (props, title) in [(false, "Clothing"), (true, "Props")] {
                    choices = choices.child(div().mt_2().text_lg().child(title));
                    for slot in pack::SLOTS
                        .into_iter()
                        .filter(|s| s.starts_with("p_") == props)
                    {
                        choices = choices.child(
                            btn(slot_name(slot), Slot(slot))
                                .w_full()
                                .justify_between()
                                .child(if !t.marked_categories && slot == i.slot {
                                    format!("✓  {slot}")
                                } else {
                                    slot.to_owned()
                                }),
                        );
                    }
                }
                choices
            }

            0 => detail
                .child(
                    self.fold(
                        "Organisation",
                        ui::section_card_plain()
                            .child(
                                ui::property("Subfolder")
                                    .child({
                                        let group =
                                            i.source_group.trim().trim_end_matches(['/', '\\']);
                                        let path = SharedString::from(if group.is_empty() {
                                            "None (root)".to_owned()
                                        } else {
                                            group.to_owned()
                                        });
                                        let name = path
                                            .rsplit(['/', '\\'])
                                            .next()
                                            .unwrap_or_default()
                                            .to_owned();
                                        div()
                                            .id("garment-subfolder")
                                            .accessible_name(format!("Subfolder, {path}"))
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_right()
                                            .truncate()
                                            .child(name)
                                            .tooltip(move |_, cx| {
                                                cx.new(|_| ButtonHint(path.clone())).into()
                                            })
                                    })
                                    .child(btn("Set", SetGroup)),
                            )
                            .when(self.p.addon, |d| {
                                let col_name = if !i.collection.is_empty() {
                                    i.collection.clone()
                                } else if !self.p.collection_name.is_empty() {
                                    format!("{} (pack)", self.p.collection_name)
                                } else {
                                    "Pack default".to_owned()
                                };
                                d.child(
                                    col().gap_1().child(note("Collection")).child(
                                        row()
                                            .child(
                                                div().flex_1().min_w_0().text_xs().child(col_name),
                                            )
                                            .child(btn(
                                                "Edit",
                                                CollectionName(CollectionTarget::Current),
                                            )),
                                    ),
                                )
                                .when(
                                    !t.selected.is_empty(),
                                    |d| {
                                        d.child(btn(
                                            "Apply collection to selected",
                                            CollectionName(CollectionTarget::Marked),
                                        ))
                                    },
                                )
                            })
                            .when_some(
                                t.collection_draft.as_ref().filter(|(kind, _)| {
                                    matches!(
                                        kind,
                                        CollectionTarget::Current | CollectionTarget::Marked
                                    )
                                }),
                                |d, (_, name)| d.child(inline_field(
                                    note(format!("{name}▏  Enter to apply")), "Collection name", name, cx
                                )),
                            )
                            .child(crate::ui::divider())
                            .child(
                                row()
                                    .flex_wrap()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(rgb(crate::ui::TEXT_DIM))
                                            .truncate()
                                            .child({
                                                let tags: Vec<_> = i
                                                    .tags
                                                    .iter()
                                                    .filter(|t| !bulk::reserved(t))
                                                    .cloned()
                                                    .collect();
                                                if tags.is_empty() {
                                                    "Tags: none".into()
                                                } else {
                                                    format!("Tags: {}", tags.join(", "))
                                                }
                                            }),
                                    )
                                    .child(btn("+ Tag", Tag)),
                            )
                            .when_some(t.tag_prompt(cx), |d, prompt| d.child(prompt)),
                        cx,
                    ),
                )
                .child(
                    self.fold(
                        "Fit & behaviour",
                        ui::section_card_plain()
                            .child(
                                ui::accordion_header(
                                    "sound-flags",
                                    "Sound & flags",
                                    t.behavior_panel,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.act(
                                            Action::Tool(BehaviorPanel(!s.tools.behavior_panel)),
                                            cx,
                                        )
                                    },
                                )),
                            )
                            .when(t.behavior_panel, |d| {
                                d.child({
                                    let prop = i.slot.starts_with("p_");
                                    let mut choices = col()
                                        .gap_1()
                                        .when(
                                            !t.selected.is_empty() || t.marked_behavior.is_some(),
                                            |d| {
                                                d.child(
                                                    row()
                                                        .flex_wrap()
                                                        .gap_1()
                                                        .child(btn("Current", MarkedBehavior(None)))
                                                        .child(
                                                            btn(
                                                                "Marked",
                                                                MarkedBehavior(Some(
                                                                    t.marked_behavior
                                                                        .unwrap_or(true),
                                                                )),
                                                            )
                                                            .child(format!(
                                                                " · {}",
                                                                t.selected.len()
                                                            )),
                                                        ),
                                                )
                                            },
                                        )
                                        .when(
                                            t.marked_behavior.is_some()
                                                || matches!(
                                                    i.slot.as_str(),
                                                    "p_head" | "hand" | "head"
                                                ),
                                            |d| d.child(btn("Preview GTA defaults", UsualFlags)),
                                        )
                                        .when(t.marked_behavior.is_none(), |d| {
                                            d.child(btn("Reset sound and flags", ResetBehavior))
                                        });
                                    if prop {
                                        choices = choices.child(note("Prop rendering")).child(
                                            row()
                                                .flex_wrap()
                                                .gap_1()
                                                .child(btn("Alpha", PropRender(0)))
                                                .child(btn("Decal", PropRender(1)))
                                                .child(btn("Cutout", PropRender(2))),
                                        );
                                    }
                                    let sounds = pack::audio::presets(&i.slot);
                                    if let Some(opts) = &i.durty_options {
                                        choices =
                                            choices.child(note("Durty settings · reference only"));
                                        for name in &opts.switches {
                                            choices = choices.child(note(name.clone()));
                                        }
                                        choices = choices
                                            .child(btn(
                                                "Mark matching settings",
                                                MarkMatchingOptions,
                                            ))
                                            .children(recover_flags);
                                        choices = if t.marked_behavior.is_some() {
                                            choices.child(btn(
                                                if opts.reviewed {
                                                    "Reopen marked reviews"
                                                } else {
                                                    "Review marked settings"
                                                },
                                                ReviewMarkedOptions(!opts.reviewed),
                                            ))
                                        } else {
                                            choices.child(btn(
                                                if opts.reviewed {
                                                    "Reopen review"
                                                } else {
                                                    "Mark reviewed"
                                                },
                                                ReviewOptions,
                                            ))
                                        };
                                    }
                                    if let Some(id) = i.behavior.pending_durty_audio {
                                        choices = choices
                                            .child(note(format!(
                                                "Durty preset {id} · Choose sound"
                                            )))
                                            .child(btn(
                                                "Mark same preset and category",
                                                MarkAudioPreset,
                                            ))
                                            .children(recover_audio);
                                    }
                                    if sounds.len() > 1
                                        || i.behavior.audio.is_some()
                                        || i.behavior.pending_durty_audio.is_some()
                                        || i.behavior.secondary_audio.is_some()
                                    {
                                        let second = !prop && t.secondary_channel;
                                        if !prop {
                                            choices = choices.child(
                                                row()
                                                    .flex_wrap()
                                                    .gap_1()
                                                    .child(btn(
                                                        "Primary sound",
                                                        SoundChannel(false),
                                                    ))
                                                    .child(btn("Second sound", SoundChannel(true))),
                                            );
                                        }
                                        let current = if second {
                                            i.behavior.secondary_sound()
                                        } else {
                                            i.behavior.sound().to_owned()
                                        };
                                        choices =
                                            choices.child(note(if t.marked_behavior.is_some() {
                                                "Set sound on marked garments".into()
                                            } else {
                                                format!("Sound · {}", current.replace('_', " "))
                                            }));
                                        for &sound in sounds {
                                            choices = choices.child(
                                                btn(
                                                    sound,
                                                    if second {
                                                        SecondarySound(sound)
                                                    } else {
                                                        Sound(sound)
                                                    },
                                                )
                                                .w_full(),
                                            );
                                        }
                                    }
                                    choices = choices.child(note("Drawable flags")).when(
                                        t.marked_behavior.is_some(),
                                        |d| {
                                            d.child(
                                                row()
                                                    .flex_wrap()
                                                    .gap_1()
                                                    .child(btn(
                                                        "Enable",
                                                        MarkedBehavior(Some(true)),
                                                    ))
                                                    .child(btn(
                                                        "Disable",
                                                        MarkedBehavior(Some(false)),
                                                    )),
                                            )
                                        },
                                    );
                                    for &(label, mask) in pack::flags::options() {
                                        choices = choices.child(
                                            btn(label, DrawableFlag(mask))
                                                .w_full()
                                                .justify_between()
                                                .child(
                                                    if t.marked_behavior.is_none()
                                                        && i.behavior.flags & mask != 0
                                                    {
                                                        "✓"
                                                    } else {
                                                        ""
                                                    },
                                                ),
                                        );
                                    }
                                    choices
                                })
                            })
                            .when(matches!(i.slot.as_str(), "feet" | "p_head"), |d| {
                                let field = numeric::Field::Fit(i.slot == "feet");
                                let original = i.heel_height().or(i.hair_scale());
                                let amount = t.pending(field).or(original);
                                let val = amount.unwrap_or_default();
                                let frac = if i.slot == "feet" {
                                    ((val + 3.0) / 6.0).clamp(0.0, 1.0)
                                } else {
                                    ((val + 1.0) / 2.0).clamp(0.0, 1.0)
                                };
                                let label = if i.slot == "feet" {
                                    "Heel height"
                                } else {
                                    "Hair compression"
                                };
                                let value = amount.map_or_else(|| "Off".into(), |n| format!("{n:.2}"));
                                let name = format!("{label} {value}");
                                d.child(numeric::bind(
                                    field,
                                    original.unwrap_or_default(),
                                    crate::ui::slider_bar(label, value, frac).accessible_name(name),
                                    cx,
                                ))
                                .when(i.slot == "feet", |d| {
                                    d.child(
                                        div().text_xs().text_color(rgb(crate::ui::TEXT_DIM)).child(
                                            format!(
                                                "Estimated lift · {:+.1} cm",
                                                val * 5. + if t.heel { 5. } else { 0. }
                                            ),
                                        ),
                                    )
                                })
                                .child(
                                    row()
                                        .flex_wrap()
                                        .gap_1()
                                        .child(btn("− 0.1", Fit(-10)))
                                        .child(btn("+ 0.1", Fit(10)))
                                        .child(btn("Off", Fit(0))),
                                )
                                .child(
                                    row()
                                        .flex_wrap()
                                        .gap_1()
                                        .child(btn("− 0.01", Fit(-1)))
                                        .child(btn("+ 0.01", Fit(1))),
                                )
                            })
                            .when(matches!(i.slot.as_str(), "berd" | "p_head"), |d| {
                                d.child(btn("Try with hair", TryHair))
                            })
                            .when(i.slot == "berd", |d| d.child(hide_hair_toggle()))
                            .when(
                                !t.selected.is_empty()
                                    && matches!(i.slot.as_str(), "feet" | "p_head" | "berd"),
                                |d| d.child(btn("Copy fit to selected", CopyFit)),
                            ),
                        cx,
                    ),
                )
                .child(advanced),
            5 => self.batch_panel(window, cx),
            1 => col()
                .gap_0()
                .child(
                    row()
                        .gap_0()
                        .children([(0, "Layers"), (3, "Rules")].into_iter().map(
                            |(section, label)| {
                                btn(label, OutfitSection(section))
                                    .flex_1()
                                    .justify_center()
                                    .rounded_none()
                                    .bg(rgb(PANEL))
                                    .border_0()
                                    .border_b_2()
                                    .border_color(rgb(if t.outfit_section == section {
                                        ui::ACCENT_BORDER
                                    } else {
                                        ui::BORDER_SUBTLE
                                    }))
                            },
                        )),
                )
                .child(match t.outfit_section {
                    3 => col()
                        .child(btn("Cycle alternate", Alt))
                        .when(t.alt > 0, |d| d.child(btn("Detach alternate", DetachAlt)))
                        .when(!i.alternates.is_empty(), |d| {
                            d.child(note(format!(
                                "First person model: {}",
                                if i.first_person_index() == 0 {
                                    "Off".to_owned()
                                } else {
                                    format!("Alternate {}", i.first_person_index())
                                }
                            )))
                            .child(
                                row()
                                    .flex_wrap()
                                    .child(btn("Automatic", FirstPersonAlt(None)))
                                    .child(btn("Off", FirstPersonAlt(Some(0)))),
                            )
                            .when(
                                t.alt > 0 && t.alt <= i.alternates.len() && t.alt <= 255,
                                |d| {
                                    d.child(btn(
                                        "Use shown alternate",
                                        FirstPersonAlt(Some(t.alt as u8)),
                                    ))
                                },
                            )
                        })
                        .when(i.supports_equip_effects(), |d| {
                            d.child(btn(
                                if i.equip_effects.is_some() {
                                    "Custom equip effects"
                                } else if i.equip_blink {
                                    "Equip blink on"
                                } else {
                                    "Equip blink off"
                                },
                                EquipBlink,
                            ))
                            .when(self.p.addon, |d| {
                                d.child(
                                    row()
                                        .flex_wrap()
                                        .child(btn("Put on", EditEquip(true)))
                                        .child(btn("Take off", EditEquip(false))),
                                )
                            })
                            .when_some(
                                t.equip_edit.as_ref(),
                                |mut d, (_, intro, fields, focus)| {
                                    d = d.child(note(if *intro {
                                        "Put on · Tab to advance"
                                    } else {
                                        "Take off · Tab to advance"
                                    }));
                                    for (n, label) in
                                        ["Effect", "Intensity", "Duration (s)", "Delay (s)"]
                                            .iter()
                                            .enumerate()
                                    {
                                        let field = note(format!(
                                            "{label}  {}{}",
                                            fields[n],
                                            if n == *focus { "▏" } else { "" }
                                        ));
                                        d = d.child(if n == *focus {
                                            inline_field(field, label, &fields[n], cx)
                                        } else {
                                            field.accessible_name(*label).accessible_value(fields[n].clone())
                                        });
                                    }
                                    d.child(
                                        row()
                                            .flex_wrap()
                                            .child(btn("Apply", ApplyEquip))
                                            .child(btn("Remove", ClearEquip)),
                                    )
                                },
                            )
                        })
                        .when(
                            i.supports_first_person_mask() || i.first_person_mask.is_some(),
                            |d| {
                                d.child(note("First-person mask model"))
                                    .child(
                                        row()
                                            .flex_wrap()
                                            .child(btn(
                                                if t.mask_list { "Close list" } else { "Presets" },
                                                MaskList,
                                            ))
                                            .child(btn("Name", MaskName))
                                            .child(btn("Import mask", MaskImport)),
                                    )
                                    .when(t.mask_list, |mut d| {
                                        for pair in pack::STOCK_MASKS.chunks(2) {
                                            let mut line = row().flex_wrap();
                                            for &(label, model) in pair {
                                                line = line.child(btn(label, MaskPreset(model)));
                                            }
                                            d = d.child(line);
                                        }
                                        d
                                    })
                                    .when_some(t.mask_name.clone(), |d, name| {
                                        d.child(inline_field(
                                            note(format!("{name}▏   Enter to set · Esc to cancel")),
                                            "First-person mask model", &name, cx,
                                        ))
                                    })
                                    .when_some(i.first_person_mask.as_ref(), |d, m| {
                                        let mut d = d.child(note(format!(
                                            "{} · {}",
                                            m.model,
                                            if m.custom.is_some() {
                                                "Custom"
                                            } else {
                                                "Stock"
                                            }
                                        )));
                                        for (axis, (label, minus, plus)) in [
                                            ("X", "X −", "X +"),
                                            ("Y", "Y −", "Y +"),
                                            ("Z", "Z −", "Z +"),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        {
                                            d = d.child(
                                                row()
                                                    .flex_wrap()
                                                    .child(div().flex_1().child(format!(
                                                        "{label} {:.2}",
                                                        m.offset[axis]
                                                    )))
                                                    .child(btn(minus, MaskOffset(axis, -0.01)))
                                                    .child(btn(plus, MaskOffset(axis, 0.01))),
                                            );
                                        }
                                        d.child(btn("Clear mask", MaskClear)).when(
                                            !t.selected.is_empty(),
                                            |d| {
                                                d.child(note(format!(
                                                    "Copy to {} marked",
                                                    t.selected.len()
                                                )))
                                                .child(
                                                    row()
                                                        .flex_wrap()
                                                        .child(btn(
                                                            "Model",
                                                            BatchMask(pack::MaskEdit::Model),
                                                        ))
                                                        .child(btn(
                                                            "Offset",
                                                            BatchMask(pack::MaskEdit::Offset),
                                                        ))
                                                        .child(btn(
                                                            "Both",
                                                            BatchMask(pack::MaskEdit::Both),
                                                        )),
                                                )
                                            },
                                        )
                                    })
                            },
                        )
                        .when(
                            i.supports_first_person_timecycle() && !i.textures.is_empty(),
                            |d| {
                                let desc = match i.first_person_timecycle(self.texture) {
                                    Ok(Some(v)) => format!("{} · {:.1}", v.name, v.intensity),
                                    Ok(None) => "Off".to_owned(),
                                    Err(err) => err.to_string(),
                                };
                                d.child(note(format!(
                                    "First person · variation {} · {desc}",
                                    self.texture + 1
                                )))
                                .child(
                                    row()
                                        .flex_wrap()
                                        .child(btn("Black", Timecycle(Some("glasses_black"), 0)))
                                        .child(btn("Blue", Timecycle(Some("glasses_blue"), 0)))
                                        .child(btn("Red", Timecycle(Some("glasses_red"), 0))),
                                )
                                .child(
                                    row()
                                        .flex_wrap()
                                        .child(btn("−0.1", Timecycle(None, -1)))
                                        .child(btn("+0.1", Timecycle(None, 1)))
                                        .child(btn("Clear", Timecycle(None, 0))),
                                )
                                .child(btn("Custom modifier", CustomCycle))
                                .when(i.textures.len() > 1, |d| {
                                    d.child(
                                        row()
                                            .flex_wrap()
                                            .child(btn("Copy to all colours", CopyLens(false)))
                                            .child(btn("Clear all", CopyLens(true))),
                                    )
                                })
                                .when_some(
                                    t.cycle_name.clone(),
                                    |d, name| {
                                        d.child(inline_field(
                                            note(format!("{name}▏  Enter to set · Esc to cancel")),
                                            "Timecycle modifier", &name, cx,
                                        ))
                                    },
                                )
                            },
                        )
                        .child(btn(
                            if t.preview_rules {
                                "Stop switch preview"
                            } else {
                                "Preview outfit switches"
                            },
                            PreviewRules,
                        ))
                        .child(note(format!(
                            "Alternate {} / {} · 0 is base",
                            t.alt,
                            i.alternates.len()
                        )))
                        .child(note(
                            "Mark one trigger, then select the garment with alternate 1.",
                        ))
                        .when(
                            i.tags.iter().any(|tag| tag.starts_with("conditional-on:")),
                            |d| {
                                d.child(note(match pack::conditional_switches(&self.p.items) {
                                    Ok(links) => format!(
                                        "Activated by {}",
                                        links
                                            .into_iter()
                                            .filter(|l| l.target == self.index)
                                            .map(|l| format!(
                                                "{} → {}",
                                                filename(&self.p.items[l.source].model),
                                                l.alternate
                                            ))
                                            .collect::<Vec<_>>()
                                            .join(", ")
                                    ),
                                    Err(e) => e.to_string(),
                                }))
                            },
                        )
                        .child(btn("Link alternate to marked", Conditional(true)))
                        .child(btn("Unlink marked trigger", Conditional(false))),
                    _ => {
                        let mut layers = ui::section_card_plain()
                            .child(note(if i.reserved_drawable {
                                format!("{} · Reserved slot", slot_name(&i.slot))
                            } else if i.textures.is_empty() {
                                format!("{} · No external texture", slot_name(&i.slot))
                            } else {
                                format!("{} · Texture {}", slot_name(&i.slot), self.texture + 1)
                            }))
                            .child(div().truncate().child(asset_leaf(&i.model)))
                            .child(
                                row()
                                    .when(!i.reserved_drawable, |r| {
                                        r.child(
                                            btn(
                                                if i.keep_preview.is_some() {
                                                    "Unpin garment"
                                                } else {
                                                    "Keep in preview"
                                                },
                                                KeepPreview,
                                            )
                                            .flex_1(),
                                        )
                                    })
                                    .child(
                                        btn(
                                            if t.selected.contains(&self.index) {
                                                "Unmark"
                                            } else {
                                                "Mark"
                                            },
                                            Mark,
                                        )
                                        .flex_1(),
                                    ),
                            )
                            .when_some(i.keep_preview, |d, v| {
                                d.child(note(if v < i.textures.len() {
                                    format!("Pinned · Texture {}", v + 1)
                                } else {
                                    "Pinned".into()
                                }))
                            })
                            .when(!t.selected.is_empty(), |d| {
                                d.child(
                                    row()
                                        .flex_wrap()
                                        .child(btn(
                                            if t.bulk_only {
                                                "Show marked layers"
                                            } else {
                                                "Hide marked layers"
                                            },
                                            LayerMarked,
                                        ))
                                        .child(btn("Clear marks", Clear)),
                                )
                            })
                            .child(
                                row()
                                    .child(btn("Default body", CharacterMode(0)).flex_1())
                                    .child(btn("Custom body", CharacterMode(1)).flex_1()),
                            )
                            .when(
                                !t.only_active
                                    && !t.hide_default_ped
                                    && t.visible_bodies() == 0
                                    && ped_dir.is_none(),
                                |d| d.child(note("Default body unavailable")),
                            );
                        if !t.bulk_only || !t.preview_pins.is_empty() {
                            if !t.hidden_layers.is_empty() {
                                layers = layers.child(btn("Show hidden garments", RestoreLayers));
                            }
                            let (page, pages, rows) = t.layer_window(self.index);
                            if pages > 1 {
                                let page_button = |label, name, target| {
                                    let button = if target == page {
                                        ui::styled_button_enabled(label, label, ui::BtnStyle::Secondary, false)
                                    } else {
                                        btn(label, LayerPage(target))
                                    };
                                    button.accessible_name(format!("{name} layer page, {} of {pages}", page + 1))
                                };
                                layers = layers.child(
                                    row()
                                        .id("outfit-pager")
                                        .flex_wrap()
                                        .gap_1()
                                        .child(page_button("First", "First", 0))
                                        .child(page_button("‹", "Previous", page.saturating_sub(1)))
                                        .child(
                                            note(format!("Layers {} / {}", page + 1, pages))
                                                .flex_1()
                                                .text_center(),
                                        )
                                        .child(page_button("›", "Next", (page + 1).min(pages - 1)))
                                        .child(page_button("Last", "Last", pages - 1)),
                                );
                            }
                            for idx in rows {
                                let Some(layer) = self.p.items.get(idx) else {
                                    continue;
                                };
                                let hidden = t.hidden_layers.contains(&idx);
                                layers = layers.child(
                                    col()
                                        .id(("outfit-layer", idx))
                                        .gap_1()
                                        .p_1()
                                        .border_b_1()
                                        .border_color(rgb(ui::BORDER_SUBTLE))
                                        .child(div().truncate().child(asset_leaf(&layer.model)))
                                        .child(note(if t.failed_pins.contains(&idx) {
                                            "Skipped pin".to_owned()
                                        } else if t.preview_pins.contains(&idx) {
                                            format!("Pinned · {}", slot_name(&layer.slot))
                                        } else {
                                            slot_name(&layer.slot).to_owned()
                                        }))
                                        .when(!hidden && layer.textures.len() > 1, |d| {
                                            d.child(
                                                row()
                                                    .flex_wrap()
                                                    .child(btn("‹", LayerTexture(idx, -1)))
                                                    .child(note(format!(
                                                        "Texture {} / {}",
                                                        t.preview_variation(&self.p.items, idx) + 1,
                                                        layer.textures.len()
                                                    )))
                                                    .child(btn("›", LayerTexture(idx, 1))),
                                            )
                                        })
                                        .child(
                                            row()
                                                .flex_wrap()
                                                .child(btn(
                                                    if hidden { "Show" } else { "Hide" },
                                                    ToggleLayer(idx),
                                                ))
                                                .child(btn("Select", SelectLayer(idx)))
                                                .child(if t.preview_pins.contains(&idx) {
                                                    btn("Unpin", Unpin(idx))
                                                } else {
                                                    btn("Unmark", UnmarkLayer(idx))
                                                }),
                                        ),
                                );
                            }
                        } else {
                            layers = layers.child(note(format!(
                                "{} marked garments hidden",
                                t.selected.len()
                            )));
                        }
                        layers = col()
                            .gap_0()
                            .child(self.fold("Active garment", layers, cx))
                            .when_some(ped_parts_card, |d, card| d.child(card));
                        let mut variants = BTreeMap::<_, Vec<usize>>::new();
                        for (idx, path) in t.base.iter().enumerate() {
                            if let Some(key) = body_slot(path) {
                                variants.entry(key).or_default().push(idx);
                            }
                        }
                        let mut body = ui::section_card_plain()
                            .child(
                                row()
                                    .flex_wrap()
                                    .child(btn("Add body meshes", Base))
                                    .child(btn("Add folder", BodyFolder)),
                            )
                            .when(variants.values().any(|group| group.len() > 1), |r| {
                                r.child(btn(
                                    if t.body_list {
                                        "Group variants"
                                    } else {
                                        "All meshes"
                                    },
                                    BodyList,
                                ))
                            });
                        if !t.base.is_empty() {
                            if !variants.is_empty() {
                                body = body
                                    .child(note(format!("Ped defaults · {}", i.gender)))
                                    .child(btn("Save visible defaults", SaveVisibleDefaults))
                                    .child(
                                        row()
                                            .flex_wrap()
                                            .child(btn("Restore ped defaults", RestoreBodyDefaults))
                                            .child(btn("Clear defaults", ClearBodyDefaults)),
                                    );
                            }
                            body = body.child(btn(
                                if t.reduce_clipping {
                                    "Reduce clipping · On"
                                } else {
                                    "Reduce clipping · Off"
                                },
                                ReduceClipping,
                            ));
                        }
                        for (idx, path) in t.base.iter().enumerate() {
                            if !t.body_list
                                && let Some((gender, slot)) = body_slot(path)
                                && let Some(group) =
                                    variants.get(&(gender, slot)).filter(|g| g.len() > 1)
                            {
                                if group[0] != idx {
                                    continue;
                                }
                                let shown = group
                                    .iter()
                                    .filter(|j| !t.hidden_bodies.contains(*j))
                                    .copied()
                                    .collect::<Vec<_>>();
                                let label = match shown.as_slice() {
                                    [] => "Hidden".to_owned(),
                                    [j] => filename(&t.base[*j].to_string_lossy()),
                                    _ => format!("{} visible", shown.len()),
                                };
                                body = body.child(
                                    col()
                                        .id(("body-component", idx))
                                        .gap_1()
                                        .p_1()
                                        .border_b_1()
                                        .border_color(rgb(ui::BORDER_SUBTLE))
                                        .child(
                                            format!(
                                                "{} {} · {}",
                                                gender,
                                                slot_name(slot),
                                                group.len()
                                            )
                                            .trim()
                                            .to_owned(),
                                        )
                                        .child(note(label).truncate())
                                        .when(shown.len() == 1, |d| {
                                            d.child(t.skin_controls(shown[0], &mut btn))
                                        })
                                        .child(
                                            row()
                                                .flex_wrap()
                                                .when(shown.len() == 1, |r| {
                                                    r.child(btn(
                                                        "Set slot default",
                                                        SaveBodyDefault(shown[0]),
                                                    ))
                                                })
                                                .child(btn(
                                                    "Clear slot default",
                                                    ClearSlotDefault(idx),
                                                )),
                                        )
                                        .child(
                                            row()
                                                .flex_wrap()
                                                .child(btn("Previous", CycleBody(idx, -1)))
                                                .child(btn("Next", CycleBody(idx, 1)))
                                                .when(shown.len() == 1, |r| {
                                                    r.child(btn("Hide", ToggleBody(shown[0])))
                                                }),
                                        ),
                                );
                                continue;
                            }
                            body = body.child(
                                col()
                                    .id(("body-mesh", idx))
                                    .gap_1()
                                    .p_1()
                                    .border_b_1()
                                    .border_color(rgb(ui::BORDER_SUBTLE))
                                    .child(
                                        div().truncate().child(filename(&path.to_string_lossy())),
                                    )
                                    .child(t.skin_controls(idx, &mut btn))
                                    .when(body_slot(path).is_some(), |d| {
                                        d.child(
                                            row()
                                                .flex_wrap()
                                                .when(!t.hidden_bodies.contains(&idx), |r| {
                                                    r.child(btn(
                                                        "Set slot default",
                                                        SaveBodyDefault(idx),
                                                    ))
                                                })
                                                .child(btn(
                                                    "Clear slot default",
                                                    ClearSlotDefault(idx),
                                                )),
                                        )
                                    })
                                    .child(
                                        row()
                                            .flex_wrap()
                                            .child(btn(
                                                if t.hidden_bodies.contains(&idx) {
                                                    "Show"
                                                } else {
                                                    "Hide"
                                                },
                                                ToggleBody(idx),
                                            ))
                                            .child(btn("Remove", RemoveBody(idx))),
                                    ),
                            );
                        }
                        let save_look = Self::button("Save look", Action::SaveLook, false, cx);
                        let open_look = Self::button("Open look", Action::OpenLook, false, cx);
                        let rename_look = Self::button("Rename look", Action::RenameLook, false, cx);
                        let delete_look = Self::button("Delete look", Action::DeleteLook, false, cx);
                        let remove_gap = Self::button("Remove gap", Action::RemoveLookGap, false, cx);
                        let looks_card = self.fold(
                            "Saved outfits",
                            ui::section_card_plain()
                                .when_some(saved_looks.err(), |card, error| {
                                    card.child(note(format!(
                                        "Could not list saved outfits. {error:#}"
                                    )))
                                })
                                .children(saved_look_rows)
                                .child(row().child(save_look.flex_1()).child(open_look.flex_1()))
                                .child(
                                    row()
                                        .child(rename_look)
                                        .child(delete_look)
                                        .child(remove_gap.flex_1()),
                                )
                                .child(
                                    row()
                                        .child(btn("Export file", PresetSave).flex_1())
                                        .child(btn("Import file", PresetLoad).flex_1()),
                                ),
                            cx,
                        );
                        layers
                            .child(self.fold("Body presets", body, cx))
                            .child(looks_card)
                            .child(
                                self.fold(
                                    "Preview adjustments",
                                    ui::section_card_plain()
                                        .child(btn(
                                            if t.heel {
                                                "Remove extra 5 cm"
                                            } else {
                                                "Preview +5 cm"
                                            },
                                            Heel,
                                        ))
                                        .child(btn(
                                            if t.hair {
                                                "Use hat settings"
                                            } else {
                                                "Test 50% hair compression"
                                            },
                                            Hair,
                                        ))
                                        .child(btn(
                                            if t.tint { "Clear tint" } else { "Preview tint" },
                                            Tint,
                                        )),
                                    cx,
                                ),
                            )
                    }
                }),
            2 => {
                let run_full_check_btn = Self::button("Run full check", Action::Tool(Check), true, cx);
                let fix_split_26_btn = Self::button("Split all over 26", Action::Tool(SplitAll), true, cx);
                let raw_total = t.findings.len() + t.warnings.len();
                let total = t.issue_order().len();
                let pages = total.div_ceil(CHECK_ROWS);
                let current = t.check_page.min(pages.saturating_sub(1));
                let start = current * CHECK_ROWS;
                let check_actions = || {
                    let elapsed = t.check_time.as_secs_f64();
                    let timing = if elapsed < 1.0 {
                        format!("{:.1} ms", elapsed * 1000.0)
                    } else {
                        format!("{elapsed:.2} s")
                    };
                    #[cfg(windows)]
                    let timing = match t.check_watch.partial_coverage() {
                        Some((active, total)) => {
                            format!("{timing} · Watching {active}/{total} folders")
                        }
                        None => timing,
                    };
                    row()
                        .flex_wrap()
                        .gap_2()
                        .child(btn("Recheck", Check))
                        .child(btn("JSON report", Report))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(crate::ui::TEXT_MUTED))
                                .child(timing),
                        )
                };
                let health_banner = match t.check_counts() {
                    // Keep the limit controls stationary during background refresh.
                    _ if t.check_job.is_some() => ui::section_card_plain().min_h(px(66.)).child(
                        row()
                            .justify_between()
                            .child(note("Checking project…"))
                            .child(btn("Cancel", CancelCheck)),
                    ),
                    None => ui::section_card_plain()
                        .child(note(if t.stale_check {
                            "Changes since last check"
                        } else {
                            "Full check pending"
                        }))
                        .child(
                            row()
                                .flex_wrap()
                                .gap_2()
                                .child(run_full_check_btn)
                                .child(btn("JSON report", Report)),
                        ),
                    Some((0, 0)) => ui::section_card_plain()
                        .child(
                            row()
                                .flex_wrap()
                                .gap_2()
                                .child(crate::ui::badge(
                                    "✓ Ready to build",
                                    crate::ui::Tone::Success,
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(crate::ui::TEXT_MUTED))
                                        .child("No issues found."),
                                ),
                        )
                        .child(check_actions()),
                    Some((n, recommendations)) => ui::section_card_plain()
                        .child(
                            row()
                                .flex_wrap()
                                .gap_2()
                                .when(n == 0, |r| {
                                    r.child(crate::ui::badge(
                                        "Ready · 0 blockers",
                                        crate::ui::Tone::Success,
                                    ))
                                })
                                .when(n > 0, |r| {
                                    r.child(crate::ui::badge(
                                        format!("{n} blocking"),
                                        crate::ui::Tone::Danger,
                                    ))
                                })
                                .when(recommendations > 0, |r| {
                                    r.child(crate::ui::badge(
                                        format!(
                                            "{} recommendation{}",
                                            recommendations,
                                            if recommendations == 1 { "" } else { "s" }
                                        ),
                                        crate::ui::Tone::Warning,
                                    ))
                                }),
                        )
                        .child(check_actions())
                        .when(n > 0 && self.library_health().has_blocked_garments, |d| {
                            d.child(btn("Select blocked garments", MarkBlocking))
                        }),
                };
                let mut checks = col()
                    .gap_1()
                    .child(self.fold("Pack health", health_banner, cx))
                    .child(
                        ui::accordion_header(
                            "texture-warning-limits",
                            "Texture warning limits",
                            t.show_map_limits,
                        )
                        .on_click(
                            cx.listener(|s, _, _, cx| s.act(Action::Tool(ShowMapLimits), cx)),
                        ),
                    )
                    .when(t.show_map_limits, |mut d| {
                        d = d
                            .child(
                                row()
                                    .flex_wrap()
                                    .child(btn(
                                        if self.p.mute_ytd_advice {
                                            "YTD tips off"
                                        } else {
                                            "YTD tips on"
                                        },
                                        ToggleYtdAdvice,
                                    ))
                                    .child(btn(
                                        if self.p.mute_embedded_advice {
                                            "Embedded tips off"
                                        } else {
                                            "Embedded tips on"
                                        },
                                        ToggleEmbeddedAdvice,
                                    )),
                            )
                            .child(btn(
                                if i.hide_texture_advice {
                                    "Show tips for this garment"
                                } else {
                                    "Mute tips for this garment"
                                },
                                ToggleTextureAdvice,
                            ));
                        for (role, name) in
                            ["Diffuse", "Normal", "Specular"].into_iter().enumerate()
                        {
                            let limit = |label, value| {
                                btn(label, MapLimit(role, value)).accessible_name(format!(
                                    "{name} warning limit, {label}{}",
                                    if self.p.map_limits[role] == value { ", selected" } else { "" }
                                ))
                            };
                            d = d
                                .child(note(format!(
                                    "{name} · {} px",
                                    self.p.check_limits().0[role]
                                )))
                                .child(
                                    row()
                                        .flex_wrap()
                                        .id(("map-warning-limit", role))
                                        .child(limit("Auto", None))
                                        .child(limit("512", Some(512)))
                                        .child(limit("1K", Some(1024)))
                                        .child(limit("2K", Some(2048)))
                                        .child(limit("4K", Some(4096))),
                                );
                        }
                        d.child(note(if !t.selected.is_empty() {
                            format!("Export · {} marked garments", t.selected.len())
                        } else if let Some([a, b, c]) = i.build_map_limits {
                            format!("Export · {a} / {b} / {c} px")
                        } else {
                            "Export · No map limits".to_string()
                        }))
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn(
                                    if t.selected.is_empty() {
                                        "Preview export limits"
                                    } else {
                                        "Preview marked limits"
                                    },
                                    ApplyMapLimits(true),
                                ))
                                .child(btn("Clear limits", ApplyMapLimits(false))),
                        )
                        .child(btn("Mark over limits", MarkMapLimits))
                    });
                if t.findings.iter().any(|f| duplicate_finding(&f.detail)) {
                    let fixes = row()
                        .flex_wrap()
                        .when(self.p.addon, |r| {
                            r.child(btn("Remove all duplicates…", CleanAll))
                        })
                        .child(btn("Review groups", DuplicateGroups))
                        .when(t.reviewing_duplicates(), |r| {
                            r.child(btn("Batch edit", Page(5)))
                        });
                    checks = checks.child(self.fold(
                        "Quick fixes",
                        ui::section_card_plain().child(fixes),
                        cx,
                    ));
                }
                if self.p.addon && t.expansion.overflow_garments > 0 {
                    let extra_mb = t.expansion.extra_model_bytes as f64 / (1024.0 * 1024.0);
                    let size_note = if extra_mb >= 1024.0 {
                        format!("{:.2} GiB extra models", extra_mb / 1024.0)
                    } else {
                        format!("{:.1} MiB extra models", extra_mb)
                    };
                    checks = checks.child(
                        crate::ui::section_card("Quick fix · Over 26 textures")
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(crate::ui::WARNING_TEXT))
                                    .child(format!(
                                        "{} garments have more than 26 textures ({size_note})",
                                        t.expansion.overflow_garments
                                    )),
                            )
                            .child(fix_split_26_btn),
                    );
                }
                if raw_total > 0 {
                    let filter_label = if t.issue_filter.is_empty() {
                        "Filter by issue".to_owned()
                    } else if t.issue_filter.len() == 1 {
                        let only = *t.issue_filter.iter().next().unwrap();
                        format!("Issue: {}", issue_filter_label(only))
                    } else {
                        format!("Issues ({})", t.issue_filter.len())
                    };
                    let filter_btn = ui::styled_button(
                        "checks-issue-filter-toggle",
                        "",
                        ui::BtnStyle::Chip(!t.issue_filter.is_empty() || t.issue_filter_open),
                    )
                    .accessible_name(format!(
                        "{filter_label}, {}",
                        if t.issue_filter_open { "expanded" } else { "collapsed" }
                    ))
                    .w_full()
                    .justify_between()
                    .child(
                        row()
                            .gap_1()
                            .min_w_0()
                            .child(ui::icon("\u{e71c}"))
                            .child(div().truncate().child(filter_label)),
                    )
                    .child(ui::icon(if t.issue_filter_open {
                        "\u{e70e}"
                    } else {
                        "\u{e70d}"
                    }))
                    .on_click(
                        cx.listener(|s, _, _, cx| s.act(Action::Tool(ToggleIssueFilterMenu), cx)),
                    );
                    checks = checks.child(filter_btn);

                    if t.issue_filter_open {
                        let counts = t.issue_cause_counts();
                        let checkbox_row =
                            |id: ElementId, label: String, checked: bool, action: Tool| {
                                div()
                                    .id(id)
                                    .accessible_name(label.clone())
                                    .accessible_checked(checked)
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py(px(4.))
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .text_xs()
                                    .border_1()
                                    .border_color(rgb(if checked {
                                        ui::ACCENT_BORDER
                                    } else {
                                        ui::BG_CARD
                                    }))
                                    .when(checked, |r| {
                                        r.bg(rgb(ui::ACCENT_SOFT))
                                            .text_color(rgb(ui::TEXT_PRIMARY))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(!checked, |r| {
                                        r.text_color(rgb(ui::TEXT_MUTED)).hover(|h| {
                                            h.bg(rgb(ui::BG_CONTROL))
                                                .text_color(rgb(ui::TEXT_PRIMARY))
                                        })
                                    })
                                    .child(
                                        div()
                                            .w(px(14.))
                                            .h(px(14.))
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(rgb(if checked {
                                                ui::ACCENT_BORDER
                                            } else {
                                                ui::BORDER_STRONG
                                            }))
                                            .bg(rgb(if checked {
                                                ui::ACCENT
                                            } else {
                                                ui::BG_INPUT
                                            }))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(checked, |c| c.text_color(ui::on_accent()).child(ui::icon("\u{e73e}"))),
                                    )
                                    .child(div().flex_1().truncate().child(label))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.act(Action::Tool(action), cx)
                                    }))
                            };
                        let mut menu = div()
                            .id("checks-issue-filter-dropdown")
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .p_1()
                            .rounded_md()
                            .bg(rgb(ui::BG_CARD))
                            .border_1()
                            .border_color(rgb(ui::BORDER_STRONG));
                        menu = menu.child(checkbox_row(
                            ElementId::Name("issue-flt-all".into()),
                            format!("All issues ({raw_total})"),
                            t.issue_filter.is_empty(),
                            ToggleIssueFilter(None),
                        ));
                        for (idx, (cause, count)) in counts.into_iter().enumerate() {
                            let checked = t.issue_filter.contains(cause);
                            menu = menu.child(checkbox_row(
                                ("issue-flt", idx).into(),
                                format!("{} ({count})", issue_filter_label(cause)),
                                checked,
                                ToggleIssueFilter(Some(cause)),
                            ));
                        }
                        checks = checks.child(menu);
                    }
                }
                if pages > 1 {
                    checks = checks.child(
                        row()
                            .flex_wrap()
                            .when(current > 0, |r| {
                                r.child(btn("Previous", CheckPage(current - 1)))
                            })
                            .child(format!("Page {} / {pages}", current + 1))
                            .when(current + 1 < pages, |r| {
                                r.child(btn("Next", CheckPage(current + 1)))
                            }),
                    );
                }
                if total > 0 {
                    if let Some(id) = t.issue_cursor.filter(|&id| {
                        t.issue_order()
                            .get(start..)
                            .is_some_and(|page| page.iter().take(CHECK_ROWS).any(|&v| v == id))
                    }) {
                        let detail = t
                            .findings
                            .get(id)
                            .map(|f| f.detail.clone())
                            .or_else(|| t.warnings.get(id - t.findings.len()).cloned());
                        checks = checks.when_some(detail, |d, text| {
                            d.child(self.fold(
                                "Issue details",
                                ui::section_card_plain().child(note(text)),
                                cx,
                            ))
                        });
                    }
                    checks = checks.child(self.issue_table(start, cx));
                }
                checks.child(
                    self.fold(
                        "External resource checks",
                        ui::section_card_plain()
                            .child(btn(
                                if t.enhanced {
                                    "Edition · Enhanced"
                                } else {
                                    "Edition · Legacy"
                                },
                                Edition,
                            ))
                            .child(
                                row()
                                    .flex_wrap()
                                    .gap_1()
                                    .child(btn("Scan server folder", Server))
                                    .child(btn("Verify resource", Verify)),
                            )
                            .when_some(t.verification.as_ref(), |d, v| {
                                d.child(note(v.lines().take(20).collect::<Vec<_>>().join("\n")))
                            }),
                        cx,
                    ),
                )
            }
            3 => {
                if let Some(ed) = &t.editor {
                    let (kind, entry) = if ed.is_embedded() {
                        ("YDD", t.embedded_entry)
                    } else {
                        ("YTD", t.entry)
                    };
                    col()
                        .when(ed.layers().is_empty(), |d| {
                            d.child(btn("Back to textures · Esc", Cancel))
                        })
                        .when(!ed.layers().is_empty(), |d| {
                            d.child(
                                row()
                                    .flex_wrap()
                                    .child(btn(
                                        if ed.is_embedded() {
                                            "Apply to new YDD"
                                        } else {
                                            "Apply to new YTD"
                                        },
                                        Apply,
                                    ))
                                    .child(btn("Discard layers…", Layer(LayerAction::Discard))),
                            )
                        })
                        .child(
                            note(format!("{kind} · Entry {} · {}", entry + 1, ed.source_stem()))
                                .truncate(),
                        )
                        .child(note(ed.summary()))
                        .when_some(ed.channel_hint(), |d, hint| d.child(note(hint)))
                        .child(row().flex_wrap().child(btn(
                            if t.original {
                                "Return to edits"
                            } else {
                                "Show original"
                            },
                            Compare,
                        )))
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn("Export PNG", Png))
                                .child(btn("Link image", Replace)),
                        )
                        .child(btn("Export original DDS", Dds(None)))
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn(
                                    if t.painting && !t.restoring {
                                        "Stop painting"
                                    } else {
                                        "Paint on model"
                                    },
                                    Paint,
                                ))
                                .child(btn(
                                    if t.painting && t.restoring {
                                        "Stop restoring"
                                    } else {
                                        "Restore brush"
                                    },
                                    RestoreBrush,
                                )),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn("Smaller", Layer(LayerAction::Radius(-4))))
                                .child(format!("{} px", t.brush_size.unwrap_or(12)))
                                .child(btn("Larger", Layer(LayerAction::Radius(4)))),
                        )
                        .child({
                            let [r, g, b, _] = t.brush_color();
                            let mut colors = row().flex_wrap().gap_1();
                            for (i, label) in
                                ["Rose", "White", "Black", "Blue"].into_iter().enumerate()
                            {
                                let [r, g, b, _] = COLORS[i];
                                colors = colors.child(
                                    btn(label, BrushPreset(i))
                                        .px_2()
                                        .border_b_4()
                                        .border_color(gpui::rgb(u32::from_be_bytes([0, r, g, b]))),
                                );
                            }
                            col()
                                .gap_1()
                                .child(colors)
                                .child(
                                    row()
                                        .flex_wrap()
                                        .child(
                                            div()
                                                .size_5()
                                                .rounded_sm()
                                                .border_1()
                                                .border_color(rgb(MUTED))
                                                .bg(gpui::rgb(u32::from_be_bytes([0, r, g, b]))),
                                        )
                                        .child(format!("#{r:02X}{g:02X}{b:02X}"))
                                        .child(btn("Hex", Color))
                                        .child(btn(
                                            if t.sampling { "Cancel pick" } else { "Pick" },
                                            PickColor,
                                        )),
                                )
                                .when_some(t.hex.as_ref(), |d, code| {
                                    d.child(note(format!("#{code} · Enter to apply")))
                                })
                                .when(t.sampling, |d| {
                                    d.child(note("Click a colour on the garment."))
                                })
                        })
                        // Keep each target in place when the first stroke is added or undone.
                        .child(
                            row().flex_wrap().children(
                                [
                                    ("Undo layer", UndoPaint, ed.can_undo()),
                                    ("Redo layer", Layer(LayerAction::Redo), ed.can_redo()),
                                ]
                                .map(|(label, action, enabled)| {
                                    if enabled {
                                        btn(label, action)
                                    } else {
                                        crate::ui::styled_button_enabled(
                                            label,
                                            label,
                                            crate::ui::BtnStyle::Secondary,
                                            false,
                                        )
                                    }
                                }),
                            ),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn("Save layers", SaveStack))
                                .child(btn("Load layers", LoadStack)),
                        )
                        .child(btn("Export and link PNG", LinkPng))
                        .when(t.original, |d| {
                            d.child(note(
                                "Painting paused. Return to edits and choose a brush to resume.",
                            ))
                        })
                        .when(!ed.layers().is_empty(), |d| {
                            d.child(note(
                                "Apply writes a new file. Save layers keeps the edits separate.",
                            ))
                        })
                        .when(ed.linked_count() > 0, |d| {
                            d.child(btn("Reload linked images", Layer(LayerAction::Reload)))
                                .child(btn(
                                    if t.link_watch.is_some() {
                                        if t.painting || t.original {
                                            "Auto reload · Paused"
                                        } else {
                                            "Auto reload · On"
                                        }
                                    } else {
                                        "Auto reload · Off"
                                    },
                                    WatchLinks,
                                ))
                        })
                        .when_some(
                            ed.layers().get(t.layer).and_then(|l| l.linked_path()),
                            |d, path| {
                                d.child(note(format!("Linked · {}", path.display())))
                                    .child(btn("Open in editor…", OpenLinked))
                            },
                        )
                        .when_some(
                            ed.layers()
                                .get(t.layer.min(ed.layers().len().saturating_sub(1))),
                            |d, l| {
                                use LayerAction::*;
                                d.child(note(format!(
                                    "Active layer {} of {} · {} · {}%",
                                    t.layer + 1,
                                    ed.layers().len(),
                                    l.name,
                                    l.opacity as u16 * 100 / 255
                                )))
                                .child(btn(if t.rename.is_some() { "Apply name" } else { "Rename layer" }, Layer(Rename)))
                                .child(note("PgUp/PgDn select · Shift reorders · F2 renames · V toggles visibility · O compares"))
                                .when_some(t.rename.as_ref(), |d, name| {
                                    d.child(name_prompt(name, "Layer name", cx, false))
                                })
                                .child(
                                    row()
                                        .flex_wrap()
                                        .child(btn("Previous", Layer(Prev)))
                                        .child(btn("Next", Layer(Next)))
                                        .child(btn(
                                            if l.visible { "Hide" } else { "Show" },
                                            Layer(Toggle),
                                        )),
                                )
                                .child(
                                    row()
                                        .flex_wrap()
                                        .child(btn("Raise", Layer(Up)))
                                        .child(btn("Lower", Layer(Down)))
                                        .child(btn("Delete", Layer(Remove))),
                                )
                                .when(
                                    l.supports_opacity(),
                                    |d| {
                                        d.child(
                                            row()
                                                .flex_wrap()
                                                .child(btn("Opacity −", Layer(Opacity(-25))))
                                                .child(btn("Opacity +", Layer(Opacity(25)))),
                                        )
                                    },
                                )
                            },
                        )
                        .child(btn("Halve resolution", Optimize))
                } else {
                    let external_list = (t.dictionary.is_some()
                        && !t.folded.contains("External texture · YTD")
                        && !t.names.is_empty())
                    .then(|| entry_list(false, t.names.len(), t.entry));
                    let embedded_list = (!t.folded.contains("Embedded textures · YDD")
                        && !t.embedded_names.is_empty())
                    .then(|| entry_list(true, t.embedded_names.len(), t.embedded_entry));
                    let repack_uv = Self::button("Repack UVs", Action::RepackUv, false, cx);
                    let repack_optimized = Self::button("UVs + auto DXT", Action::RepackUvOptimized, false, cx);
                    let fit_to_body = Self::button(
                        if self.fit.open {
                            "Close Fit to Body"
                        } else {
                            "Fit to Body"
                        },
                        Action::Fit(crate::FitAction::TogglePanel),
                        self.fit.open,
                        cx,
                    );
                    let auto_dxt_toggle =
                        crate::ui::toggle_row("tex-auto-dxt", "DXT compression", "", i.auto_compress).on_click(
                            cx.listener(|s, _, _, cx| {
                                let next = !s.p.items[s.index].auto_compress;
                                s.act(Action::Tool(AutoCompress(next)), cx);
                            }),
                        );
                    let adv_tex_header = crate::ui::accordion_header(
                        "adv-tex-toggle",
                        "Encoding, UVs and specular",
                        self.advanced_texture || t.encoding_panel == Some(false),
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.act(Action::ToggleAdvanced(1), cx)));
                    let edit_paint_btn = Self::button("Edit / paint", Action::Tool(Start), false, cx);
                    let optimize_btn = Self::button(
                        if t.selected.is_empty() {
                            "Optimise garment"
                        } else {
                            "Optimise marked"
                        },
                        Action::Tool(BatchResources),
                        false,
                        cx,
                    );
                    col().gap_0()
                        .when(self.fit.open || self.fit.garment_path.is_some(), |d| {
                            d.child(row().px_2().py_1().child(fit_to_body))
                        })
                        .when(self.fit.open, |d| d.child(self.fit_body_panel(cx)))
                        .child(texture_detail)
.child(
        self.fold("Embedded textures · YDD", ui::section_card_plain()
                .when(!i.alternates.is_empty(),|d|d.child(row().flex_wrap()
                    .child(note(if t.alt==0 {"Base model".to_owned()} else {format!("Alternate {} / {}",t.alt,i.alternates.len())}))
                    .child(btn(if t.alt==i.alternates.len() {"Show base"} else {"Next alternate"},Alt))))
                .when_some(t.lod_model.as_ref(),|d,path|d.child(note(filename(path)).truncate()))
                .when(t.embedded_names.is_empty(),|d|d.child(btn("View YDD textures",ListTextures(true))))
                .when_some(embedded_list,|d,list|d.child(list)
                    .when(encoding_model(i,t.alt).is_some_and(|model| t.lod_model.as_ref()==Some(model)),|d|d.when_some(t.embedded_names.get(t.embedded_entry),|d,name|{
                        let current=if t.alt==0 {i.build_embedded_limits.get(name)} else {i.build_alternate_limits.get(&(t.alt-1)).and_then(|v|v.entries.get(name))};
                        d.when_some(t.embedded_preview.as_ref().filter(|p|p.0==t.embedded_entry),|d,(_,size,thumb)|{
                            let encoding=embedded_encoding(i,t.alt,name).copied().unwrap_or_default();
                            let steps=resolution_steps(*size,!t.literal_halves);
                            let [w,h]=encoding.dimensions.unwrap_or(*size);
                            let mut stops=row().flex_wrap().gap_1();
                            for (idx,[x,y]) in steps.iter().copied().enumerate(){
                                let dimensions=(idx!=0).then_some([x,y]);
                                stops=stops.child(ui::styled_button(("resolution-step",idx),if idx==0{"Use default".into()}else{format!("{x}×{y}")},ui::BtnStyle::Chip(encoding.dimensions==dimensions))
                                    .on_click(cx.listener(move |s,_,_,cx|s.act(Action::Tool(Encode(true,pack::Encoding{dimensions,..encoding})),cx))));
                            }
                            d.child(img(thumb.clone()).w_full().h(px(108.)).object_fit(ObjectFit::Contain))
                             .child(note(format!("Source {}×{} · {}",size[0],size[1],if encoding.dimensions.is_some(){format!("Export {w}×{h}")}else{"Default limits".into()})))
                             .when(size[0]==size[1] && !size[0].is_power_of_two(),|d|d.child(btn(if t.literal_halves{"☐ Snap square to power of two"}else{"☑ Snap square to power of two"},ToggleSquareSnap)))
                             .child(stops).child(note("Legacy export · Selected map only. Original YDD stays intact."))
                        }).child(row().flex_wrap().child(btn("Apply pack size limit",BuildEmbeddedLimit(true)))
                        .when_some(current,|r,limit|r.child(note(format!("{limit} px"))).child(btn("Use default",BuildEmbeddedLimit(false)))))
                        .when(t.lod_model.as_ref().and_then(|m|Path::new(m).extension()).is_some_and(|e|e.eq_ignore_ascii_case("ydd")),|d|d.child(encoding_controls(!t.selected.is_empty(),true,t.encoding_panel,t,embedded_encoding(i,t.alt,name).copied().unwrap_or_default() ,cx,&mut btn)))
                    }))
                    .when(!i.reserved_drawable,|d|d.child(row().flex_wrap().child(btn("Replace this map",ReplaceEmbedded(false))).child(btn("Match by name",ReplaceEmbedded(true)))))
                    .when(!i.reserved_drawable,|d|d.child(btn(if t.embedded_draft.is_some() {"Save renamed copy"} else {"Rename embedded texture"},RenameEmbedded))
                    .when_some(t.embedded_draft.as_ref(),|d,v|d.child(inline_field(note(format!("New name  {v}▏")), "Embedded texture name", v, cx))))
                    .child(btn("Edit embedded texture",StartEmbedded)).child(btn("Export embedded DDS",Dds(Some(true))))
        ),cx))
.child(
        self.fold("External texture · YTD",ui::section_card_plain()
        .when(t.dictionary.is_none(),|d|d.child(div().text_xs().text_color(rgb(crate::ui::WARNING_TEXT)).child("No YTD attached")))
        .when_some(t.dictionary.as_ref(),|d,path|d
            .child(div().text_xs().text_color(rgb(crate::ui::TEXT_PRIMARY)).truncate().child(asset_leaf(path)))
            .child(row().flex_wrap().gap_1().child(edit_paint_btn).child(btn("Export DDS",Dds(Some(false)))))
            .child(row().flex_wrap().gap_1()
                .child(btn(if t.reference.is_some(){"Update reference"}else{"Set comparison reference"},PinTexture))
                .when(t.reference.is_some(),|r|r.child(btn("Compare",CompareTextures))))
            .when(t.names.is_empty(),|d|d.child(btn("View YTD textures",ListTextures(false))))
            .when_some(external_list,|d,list|d.child(list)))
        ,cx))
.child(
        self.fold("Optimise for FiveM",ui::section_card_plain()
        .child(ui::property("Max res").justify_between().child(btn("512",TextureLimit(512))).child(btn("1024",TextureLimit(1024))).child(btn("2048",TextureLimit(2048))))
        .child(auto_dxt_toggle)
        .child(optimize_btn)
        .child(btn("Optimise entire pack…",OptimisePack))
        .child(
            row().flex_wrap()
                .gap_1()
                .child(btn("Optimise YDD", Embedded(true)))
                .child(btn("Extract PNGs", Embedded(false))),
        )
        .when(!t.selected.is_empty() || i.textures.iter().any(|path| Path::new(path).extension().is_some_and(|ext|ext.eq_ignore_ascii_case("ytd"))),|d|d.child(btn(if t.selected.is_empty(){"Optimise YTDs only"}else{"Optimise selected YTDs"},Batch)))
        .when(!t.selected.is_empty(),|d|d.child(btn("Optimise selected YDDs",BatchModels)))
        ,cx))
.child(adv_tex_header)
.when(self.advanced_texture || t.encoding_panel==Some(false), |d| {
    d.child(
        crate::ui::section_card_plain()
            .child(div().text_xs().text_color(rgb(crate::ui::TEXT_MUTED)).child("UV repack · New Legacy project copy"))
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(repack_uv)
                    .child(repack_optimized),
            )
            .when(self.texture<i.textures.len(),|d|{
                let current=i.build_ytd_limits.get(&self.texture).copied();
                d.child(note(format!("Legacy export · Colour {} · {}",self.texture+1,current.map_or_else(||"Original".to_owned(),|limit|format!("Max {limit} px")))))
                 .child(row().flex_wrap().child(btn("Limit on export",BuildYtdLimit(true))).when(current.is_some(),|r|r.child(btn("Reset size",BuildYtdLimit(false)))))
                 .when(Path::new(&i.textures[self.texture]).extension().is_some_and(|e|e.eq_ignore_ascii_case("ytd")),|d|d.child(encoding_controls(!t.selected.is_empty(),false,t.encoding_panel,t,i.build_ytd_encoding.get(&self.texture).copied().unwrap_or_default() ,cx,&mut btn)))
            })
            .when(encoding_model(i,t.alt).is_some_and(|m|t.lod_model.as_ref()==Some(m)),|d| {
                let (model_limit,count)=if t.alt==0 {(i.build_ydd_limit,i.build_embedded_limits.len())} else {i.build_alternate_limits.get(&(t.alt-1)).map_or((None,0),|v|(v.model,v.entries.len()))};
                d.child(row().flex_wrap().child(btn("Limit selected model",BuildYddLimit(true)))
                    .when_some(model_limit,|r,limit|r.child(note(format!("{limit} px"))))
                    .when(model_limit.is_some()||count>0,|r|r.child(btn("Reset sizes",BuildYddLimit(false)))))
                .when(count>0,|d|d.child(note(format!("{count} embedded overrides"))))
            })
            .when(!t.selected.is_empty() || !i.build_embedded_encoding.is_empty() || !i.build_embedded_limits.is_empty() || !i.build_alternate_limits.is_empty() || !i.build_alternate_encoding.is_empty(),|d|d.child(btn(if t.selected.is_empty(){"Repair texture overrides"}else{"Repair marked overrides"},RepairOverrides)))
            .child(div().text_xs().text_color(rgb(crate::ui::TEXT_MUTED)).child("Select oversized garments"))
            .child(row().flex_wrap().gap_1().child(btn("YTD textures",MarkOversized(false))).child(btn("YDD models",MarkOversized(true))))
            .when_some(self.view.as_ref().filter(|v|!self.awaiting_selection_frame && t.frames.is_empty() && !i.reserved_drawable && !v.shine_values.is_empty()),|d,v|{
                let pair = v.shine_values[v.shine_selection.unwrap_or(0)];
                let intensity = t.pending(numeric::Field::Shine).unwrap_or(pair[0]);
                let falloff = t.pending(numeric::Field::Falloff).unwrap_or(pair[1]);
                d.child(crate::ui::divider())
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(rgb(crate::ui::TEXT_MUTED)).child(if t.alt==0 {"Specular highlight".to_string()} else {format!("Specular · Alternate {}",t.alt)}))
                .when(v.shine_values.len()>1,|d|d.child(row().flex_wrap().justify_between()
                    .child(btn("‹", ShaderStep(-1)))
                    .child(v.shine_selection.map_or_else(||"All shaders".to_string(),|i|format!("Shader {} / {}",i+1,v.shine_values.len())))
                    .child(btn("›", ShaderStep(1)))))
                .child(numeric::bind(numeric::Field::Shine, pair[0], crate::ui::slider_bar("Intensity", format!("{intensity:.2}"), intensity / 2.0).accessible_name(format!("Intensity {intensity:.2}")), cx))
                .child(row().flex_wrap().gap_1()
                    .child(btn("− 0.1", Shine(-0.1)))
                    .child(btn("− 0.01", Shine(-0.01)))
                    .child(btn("+ 0.01", Shine(0.01)))
                    .child(btn("+ 0.1", Shine(0.1))))
                .child(numeric::bind(numeric::Field::Falloff, pair[1], crate::ui::slider_bar("Falloff", format!("{falloff:.1}"), falloff / 100.0).accessible_name(format!("Falloff {falloff:.1}")), cx))
                .child(row().flex_wrap().gap_1()
                    .child(btn("− 1", Falloff(-1.)))
                    .child(btn("− 0.5", Falloff(-0.5)))
                    .child(btn("+ 0.5", Falloff(0.5)))
                    .child(btn("+ 1", Falloff(1.))))
                .child(btn("Apply to new YDD",WriteMaterial))
            })
    )
})
                }
            }
            _ => col()
                .child(
                    row()
                        .flex_wrap()
                        .child(btn("Build", ProjectSection(0)))
                        .child(btn("Project", ProjectSection(1)))
                        .child(btn("Tools", ProjectSection(2)))
                        .child(btn("Build history", ProjectSection(3))),
                )
                .child(match t.project_section {
                    3 => col()
                        .when(t.profiles.is_empty(), |d| {
                            d.child(note("Build a resource to save its export settings here."))
                        })
                        .when_some(t.profiles.get(t.profile), |d, p| {
                            d.child(div().text_lg().child(format!(
                                "Managed resource  {} / {}",
                                t.profile + 1,
                                t.profiles.len()
                            )))
                            .child(note(p.target.display().to_string()))
                            .child(note(format!(
                                "{} · {} · Inspector {}",
                                if p.addon { "Add-on" } else { "Replacement" },
                                if p.enhanced.is_some() {
                                    "Legacy + Enhanced"
                                } else {
                                    "Legacy"
                                },
                                if p.inspector { "on" } else { "off" }
                            )))
                            .when(t.profiles.len() > 1, |d| {
                                d.child(btn("Next profile", ProfileNext))
                            })
                            .child(btn("Build copy elsewhere", ProfileCopy))
                            .child(btn("Update resource", Managed(false)))
                            .when(p.can_rollback(), |d| {
                                d.child(btn("Roll back export", Managed(true)))
                            })
                            .when(p.can_redo(), |d| d.child(btn("Redo export", RedoExport)))
                        }),
                    1 => col()
                        .child(div().text_lg().child("Local project copies"))
                        .child(btn("Package project", Archive(false)))
                        .when(!t.selected.is_empty(), |d| {
                            d.child(btn("Package marked", Archive(true)))
                        })
                        .child(div().mt_3().text_lg().child("Shared revisions"))
                        .child(
                            row()
                                .child(btn("Publish revision", Publish))
                                .child(btn("Pull latest", Pull)),
                        )
                        .child(session())
                        .child(btn("Open numbered revision", CheckoutRevision))
                        .child(note("Paired revisions open in a new folder.")),
                    2 => col()
                        .child(div().text_lg().child("Import"))
                        .child(btn("Import loose files", Files))
                        .child(btn("Port for grzy", PortGrzy))
                        .child(btn(
                            "Migrate merged and optimised IDs",
                            MigrateIds(crate::port_view::MigrationMode::Combined),
                        ))
                        .child(btn("Verify migration backup", MigrationBackup(false)))
                        .child(btn("Restore migration backup", MigrationBackup(true)))
                        .child(btn(
                            "Migrate clothing IDs",
                            MigrateIds(crate::port_view::MigrationMode::Plain),
                        ))
                        .child(btn(
                            "Migrate optimised clothing IDs",
                            MigrateIds(crate::port_view::MigrationMode::Optimised),
                        ))
                        .child(btn(
                            "Migrate merged clothing IDs",
                            MigrateIds(crate::port_view::MigrationMode::Merged),
                        ))
                        .child(div().mt_3().text_lg().child("Catalogue"))
                        .child(btn("Export catalogue", Catalog(false)))
                        .child(btn("Import translations", Catalog(true)))
                        .child(div().mt_3().text_lg().child("Peds and overlays"))
                        .child(btn("Preview makeup layer", MakeupTry(true)))
                        .child(btn("Open makeup stack", MakeupStack(false)))
                        .when(!t.makeup_layers.is_empty(), |mut d| {
                            use extras::LayerEdit::*;
                            let active = self.p.items.get(self.index).is_some_and(|item| {
                                t.makeup_active(item, item.textures.get(self.texture).map(Path::new))
                            });
                            let visible = t.makeup_layers.iter()
                                .filter(|l| l.visible && l.opacity > 0).count();
                            d = d
                                .child(note(if t.makeup_dirty {
                                    "Unsaved makeup · Save the stack separately."
                                } else {
                                    "Makeup stack saved separately from the project."
                                }))
                                .child(btn("Save makeup stack", MakeupStack(true)))
                                .child(note(format!("{visible} of {} layers visible · top first", t.makeup_layers.len())))
                                .when(visible > 0, |d| {
                                    d.child(row()
                                        .gap_1()
                                        .child(btn("Save PNG", MakeupExport(false)))
                                        .child(btn("Build makeup", MakeupExport(true))))
                                });
                            if !active && let Some((model, skin, entry)) = &t.makeup_target {
                                return d.child(note(format!(
                                    "Preview paused. Return to {} · {} · entry {} to edit.",
                                    asset_leaf(model), asset_leaf(skin), entry + 1
                                )));
                            }
                            for (index, layer) in t.makeup_layers.iter().enumerate().rev() {
                                let edit = |op| MakeupEdit(index, op);
                                d = d.child(
                                    col()
                                        .id(("makeup", index))
                                        .gap_1()
                                        .child(div().truncate().child(layer.name.clone()))
                                        .child(
                                            row()
                                                .gap_1()
                                                .child(btn(
                                                    if layer.visible { "Hide" } else { "Show" },
                                                    edit(Toggle),
                                                ))
                                                .when(layer.opacity > 0, |r| r.child(btn("−", edit(Dim))))
                                                .child(note(format!("{}%", layer.opacity)))
                                                .when(layer.opacity < 100, |r| r.child(btn("+", edit(Brighten)))),
                                        )
                                        .child(
                                            row()
                                                .gap_1()
                                                .when(index + 1 < t.makeup_layers.len(), |r| {
                                                    r.child(btn("Up", edit(Up)))
                                                })
                                                .when(index > 0, |r| {
                                                    r.child(btn("Down", edit(Down)))
                                                })
                                                .child(btn("Remove", edit(Remove))),
                                        ),
                                );
                            }
                            d
                        })
                        .child(
                            row()
                                .child(btn("Assign file", AssignMakeup))
                                .child(btn("Add folder", AttachMakeup)),
                        )
                        .when(!self.p.makeup.is_empty(), |d| {
                            let n = self.p.makeup.len();
                            let k = t.makeup_index.min(n - 1);
                            let file = self.p.makeup.keys().nth(k).unwrap();
                            d.child(note(file.clone()))
                                .child(btn("Replace YTD", ReplaceMakeup(k)).accessible_name(format!("Replace YTD {file}")))
                                .child(
                                    row()
                                        .child(btn("‹", MakeupIndex((k + n - 1) % n)).accessible_name("Previous makeup file"))
                                        .child(format!("{} / {n}", k + 1))
                                        .child(btn("›", MakeupIndex((k + 1) % n)).accessible_name("Next makeup file"))
                                        .child(btn("Build", BuildMakeup(k)).accessible_name(format!("Build makeup {file}")))
                                        .child(btn("Remove", RemoveMakeup(k)).accessible_name(format!("Remove makeup {file}"))),
                                )
                        })
                        .child(btn("PNG/DDS folder to YTD", MakeupPngs))
                        .child(btn("Extract makeup", MakeupFolder(true)))
                        .child(btn("Build makeup folder", MakeupFolder(false)))
                        .child(btn("Inspect ped or makeup", ExtraCheck))
                        .child(btn("Build ped or makeup", ExtraBuild)),
                    _ => col()
                        .child(div().text_lg().child("FiveM"))
                        .when(self.p.addon, |mut d| {
                            for (female, label, value, default) in [
                                (
                                    CollectionTarget::Shared,
                                    "Collection",
                                    &self.p.collection_name,
                                    "Resource name",
                                ),
                                (
                                    CollectionTarget::Female,
                                    "Female",
                                    &self.p.female_collection_name,
                                    "Same collection",
                                ),
                            ] {
                                let field = div().flex_1().overflow_hidden();
                                let field = if let Some((_, draft)) =
                                    t.collection_draft.as_ref().filter(|(f, _)| *f == female)
                                {
                                    inline_field(field.child(format!("{draft}▏")), label, draft, cx)
                                } else {
                                    field.child(if value.is_empty() { default.to_owned() } else { value.clone() })
                                };
                                d = d.child(
                                    row()
                                        .justify_between()
                                        .child(btn(label, CollectionName(female)))
                                        .child(field),
                                );
                            }
                            d.when(t.collection_draft.is_some(), |d| {
                                d.child(note("Enter to save · Clear to reset"))
                            })
                        })
                        .child(btn(
                            if t.dual {
                                "Legacy + Enhanced"
                            } else {
                                "Legacy only"
                            },
                            Dual,
                        ))
                        .when(t.dual, |d| {
                            d.child(btn(
                                if t.enhanced_source.is_some() {
                                    "Change Enhanced folder"
                                } else {
                                    "Choose Enhanced folder"
                                },
                                ChooseEnhanced,
                            ))
                        })
                        .child(btn(
                            if t.inspector {
                                "Inspector enabled"
                            } else {
                                "Inspector disabled"
                            },
                            Inspect,
                        ))
                        .when(!t.selected.is_empty(), |d| {
                            d.child(btn("Build marked", BuildMarked))
                        })
                        .when(self.p.addon && !self.p.items.is_empty(), |d| {
                            d.child(btn("Build separate collections", BuildCollections))
                        })
                        .child(btn("Export resource ZIP", ExportZip))
                        .when(!t.selected.is_empty(), |d| {
                            d.child(btn("Export marked ZIP", MarkedZip))
                        })
                        .child(div().mt_3().text_lg().child("Other formats"))
                        .when(self.p.addon, |d| {
                            d.child(btn("Build alt:V resource", AltV))
                                .child(btn(
                                    "Build single-player DLC",
                                    Dlc(dlc::Target::SinglePlayer),
                                ))
                                .child(
                                    row()
                                        .justify_between()
                                        .child(btn("Load order", LoadOrder))
                                        .child(if let Some(value) = &t.order_draft {
                                            inline_field(
                                                div().child(format!("{value}▏")), "Load order", value, cx,
                                            )
                                        } else {
                                            div().child(self.p.single_player_order.unwrap_or(100).to_string())
                                        }),
                                )
                                .when(t.order_draft.is_some(), |d| {
                                    d.child(note("Enter to save · Empty resets to 100"))
                                })
                                .child(btn("Build RAGE MP DLC", Dlc(dlc::Target::RageMp)))
                        })
                        .when(!self.p.addon, |d| {
                            d.child(btn("Export OpenIV package", Oiv))
                        }),
                }),
        };
        col()
            .w(px(inspector_width))
            .flex_none()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgb(crate::ui::BORDER_SUBTLE))
            .text_xs()
            .gap_0()
            .child(tabs)
            .child(
                div()
                    .id(("inspector", t.page as usize))
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .flex_1()
                    .min_h_0()
                    .debug_selector(|| "inspector-window".to_owned())
                    .child(panel.flex_none().debug_selector(|| "inspector-body".to_owned())),
            )
    }
}

#[cfg(test)]
mod rule_tests {
    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn accessible_catalogue_pages_reveal_more_tag_actions(cx: &mut gpui::TestAppContext) {
        use super::*;
        let (_, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("tags.vcloth".into());
            s.tools.page = 5;
            s.tools.catalog = Some((0..40).map(|n| (format!("test-tag-{n}"), 0)).collect());
            s
        });
        view.simulate_resize(gpui::size(px(1280.), px(900.)));
        view.run_until_parked();
        let before = view.update(|window, _| window.accessible_controls());
        assert!(before.iter().any(|c| c.name.as_str() == "Remove test-tag-0"));
        view.simulate_event(gpui::AccessibleRequest {
            selection: None,
            id: before.iter().find(|c| c.name.as_str() == "Next tags").unwrap().id,
            focus: false,
            value: None,
        });
        let after = view.update(|window, _| window.accessible_controls());
        assert!(after.iter().any(|c| c.name.as_str() == "Previous tags" && c.invokable));
        assert!(after.iter().any(|c| {
            c.name.starts_with("Remove test-tag-") && !before.iter().any(|old| old.name == c.name)
        }));
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn accessible_label_replacement_validates_before_changing_the_draft(cx: &mut gpui::TestAppContext) {
        use super::*;
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("labels.vcloth".into());
            let item = pack::Item {
                model: "coat.ydd".into(),
                slot: "jbib".into(),
                gender: "female".into(),
                ..Default::default()
            };
            s.tools.label = Some(catalog::LabelDraft::new(&item.labels));
            s.p.items.push(item);
            s
        });
        view.simulate_resize(gpui::size(px(1280.), px(900.)));
        view.run_until_parked();
        let controls = view.update(|window, _| window.accessible_controls());
        let request = |field: &str, value: &'static str| gpui::AccessibleRequest {
            selection: None,
            id: controls.iter().find(|c| c.name.as_str() == field && c.writable).unwrap().id,
            focus: false,
            value: Some(value.into()),
        };
        view.simulate_event(request("Display name", "Café coat"));
        view.simulate_event(request("Language code", "invalid code"));
        view.simulate_event(request("Display name", "multi\nline"));
        editor.update(view, |s, _| {
            let draft = s.tools.label.as_ref().unwrap();
            assert_eq!(draft.value, "Café coat");
            assert_eq!(draft.language, "en");
            assert!(!draft.editing_code);
            assert!(s.p.items[0].labels.is_empty());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn inspector_paging_keeps_selection_and_returns_to_top(cx: &mut gpui::TestAppContext) {
        use super::*;
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("inspector.vcloth".into());
            s.tools.folded.insert("Fit & behaviour");
            s.p.items = vec![pack::Item {
                model: "coat.ydd".into(),
                slot: "jbib".into(),
                gender: "female".into(),
                ..Default::default()
            }; 2];
            s
        });
        view.simulate_resize(gpui::size(px(1024.), px(320.)));
        view.run_until_parked();
        let controls = view.update(|window, _| window.accessible_controls());
        for tab in ["Garment tab, selected", "Textures tab", "Outfit tab", "Issues tab"] {
            assert!(controls.iter().any(|c| c.invokable && c.name.starts_with(tab)), "{tab}");
        }
        let viewport = view.debug_bounds("inspector-window").unwrap();
        let content = view.debug_bounds("inspector-body").unwrap();
        assert!(content.size.height > viewport.size.height, "{content:?} in {viewport:?}");
        let top = content.top();
        view.simulate_keystrokes("alt-pagedown");
        let page = view.debug_bounds("inspector-body").unwrap().top();
        assert!(page < top, "page {page:?}, original {content:?} in {viewport:?}");
        view.simulate_keystrokes("alt-end");
        let end = view.debug_bounds("inspector-body").unwrap().top();
        assert!(end <= page);
        view.simulate_keystrokes("alt-pageup");
        assert!(view.debug_bounds("inspector-body").unwrap().top() > end);
        view.simulate_keystrokes("alt-home");
        assert_eq!(view.debug_bounds("inspector-body").unwrap().top(), top);
        editor.update(view, |s, _| assert_eq!((s.index, s.tools.page), (0, 0)));
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn warning_edits_keep_duplicate_review_until_exit(cx: &mut gpui::TestAppContext) {
        use super::*;
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.p.items = vec![pack::Item {
                model: "shirt.ydd".into(),
                textures: vec!["a.ytd".into(), "b.ytd".into()],
                ..Default::default()
            }; 3];
            let start_review = |s: &mut Studio| {
                let t = &mut s.tools;
                t.before_review = Some(ReviewSelection {
                    selected: [2].into(),
                    variations: [(2, 1)].into(),
                    hidden: Default::default(),
                    anchor: Some(2),
                    bulk_only: false,
                    rules: true,
                    layout: wardrobe::Mode::Catalogue,
                });
                t.duplicate_groups = vec![vec![0, 2], vec![0, 1]];
                t.duplicate_details = vec![String::from("first").into(), String::from("second").into()];
                t.duplicate_index = 1;
                t.selected = [0, 1].into();
                t.marked_rows = Some(Arc::new(vec![0, 1]));
                t.bulk_only = true;
                s.wardrobe.mode = wardrobe::Mode::List;
            };
            start_review(&mut s);
            s.tools.error_count = Some(0);
            s.p.map_limits[0] = None;
            s.p.texture_limit = None;
            for action in [
                Tool::MapLimit(0, Some(512)),
                Tool::TextureLimit(2048),
                Tool::ToggleYtdAdvice,
                Tool::ToggleEmbeddedAdvice,
                Tool::ToggleTextureAdvice,
            ] {
                s.tool(action).unwrap();
                assert!(s.tools.reviewing_duplicates());
                assert_eq!(s.tools.duplicate_details[1].label, "second");
            }
            assert!(s.tools.error_count.is_none());
            s.exit_duplicate_review();
            assert!(s.tools.marked_rows.is_none());
            assert_eq!(s.tools.selected, BTreeSet::from([2]));
            assert_eq!(s.tools.variations.get(&2), Some(&1));
            assert_eq!(s.tools.last_clicked_row, Some(2));
            assert!(s.wardrobe.mode == wardrobe::Mode::Catalogue);

            start_review(&mut s);
            s.edit();
            s.p.items.remove(0);
            assert!(s.tools.before_review.is_none());
            assert!(s.tools.duplicate_groups.is_empty());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn batch_review_cancel_and_changed_proposals_leave_export_limits_untouched(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::*;
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.p.items = (0..12).map(|n| pack::Item {
                model: format!("shirt_{n}.ydd"),
                ..Default::default()
            }).collect();
            s.p.items[10].model = "summer/shirt.ydd".into();
            s.p.items[11].model = "winter/shirt.ydd".into();
            s.tools.selected.insert(10);
            let original = s.p.items.clone();
            s.tool(Tool::ApplyMapLimits(true)).unwrap();
            s.tools.selected = [11].into();
            s.finish_batch_review(true).unwrap();
            assert!(s.batch_review.as_ref().unwrap().refreshed);
            assert!(s.undo.is_empty() && s.p.items == original);
            s.finish_batch_review(false).unwrap();
            s.tools.selected.extend(0..12);
            s.tool(Tool::ApplyMapLimits(true)).unwrap();
            let rows = |s: &mut Studio| {
                let review = s.batch_review.as_mut().unwrap();
                let crate::batch_review::BatchContent::Tool(_, rows) = &mut review.content else {
                    panic!("Expected export review")
                };
                rows.len()
            };
            assert_eq!(rows(&mut s), 12);
            s.finish_batch_review(false).unwrap();
            assert!(s.batch_review.is_none() && s.undo.is_empty());
            assert_eq!(s.p.items, original);

            s.tool(Tool::ApplyMapLimits(true)).unwrap();
            let crate::batch_review::BatchContent::Tool(_, rows) = &mut s.batch_review.as_mut().unwrap().content else { panic!() };
            rows[11].push_str(" stale");
            s.finish_batch_review(true).unwrap();
            assert_eq!(s.p.items, original);
            let refreshed = s.batch_review.as_mut().unwrap();
            assert!(refreshed.refreshed);
            refreshed.summary.push_str(" stale");
            s.finish_batch_review(true).unwrap();
            assert!(s.undo.is_empty() && s.batch_review.is_some());
            assert_eq!(s.p.items, original);
            s.finish_batch_review(true).unwrap();
            assert!(s.batch_review.is_none());
            assert_eq!(s.undo.len(), 1);
            let expected = Some(s.p.check_limits().0);
            assert!(s.p.items.iter().all(|item| item.build_map_limits == expected));
            s.tool(Tool::ApplyMapLimits(true)).unwrap();
            assert!(s.message.starts_with("No changes.") && s.undo.len() == 1);
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn clip_search_preserves_bundled_gender_and_custom_dictionary(cx: &mut gpui::TestAppContext) {
        use super::*;
        use crate::preview::animation::AnimationLibrary;
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            let mut item = pack::Item {
                gender: "female".into(),
                ..Default::default()
            };
            s.p.items.push(item.clone());
            s.view = Some(preview::Preview::default().into());
            let choices = s.commands("Clips > RUN UP");
            assert!(matches!(
                choices[0],
                ("run_up", Action::Tool(Tool::LoadMotion("run_up")))
            ));
            assert!(s.clip_detail(choices[0].1).unwrap().starts_with("Female"));
            assert!(s.commands("Clips > no such movement").is_empty());
            let (library, index) = AnimationLibrary::bundled_motion(true, "run_up").unwrap();
            s.tools.library = Some(library);
            s.tools.run_female = Some(true);
            s.tools.clip = index;
            s.tool(Tool::ClipStep(1)).unwrap();
            s.tool(Tool::ClipStep(-1)).unwrap();
            assert_eq!(s.tools.run_female, Some(true));
            item.gender = "male".into();
            s.tools.sync_asset(&item, 0);
            assert_eq!(s.tools.run_female, Some(false));
            let (male, idx) = AnimationLibrary::bundled_motion(false, "run_up").unwrap();
            let actual = &s.tools.library.as_ref().unwrap().clips()[s.tools.clip];
            assert!(std::ptr::eq(actual.name(), male.clips()[idx].name()));
            s.tools.run_female = None;
            let (name, action) = s.commands("Clips > sprint turn l")[0];
            assert_eq!(name, "sprint_turn_l");
            assert!(s.clip_detail(action).unwrap().starts_with("Loaded"));
            let Action::Tool(action) = action else {
                panic!()
            };
            s.tool(action).unwrap();
            assert_eq!(
                s.view.as_ref().unwrap().animation.as_ref().unwrap().name(),
                "sprint_turn_l"
            );
            assert!(s.tools.playing.is_none());
            item.gender = "female".into();
            s.tools.sync_asset(&item, 0);
            assert_eq!(s.tools.run_female, None);
        });
    }

    #[test]
    fn broken_mask_and_timecycle_open_their_rules() -> anyhow::Result<()> {
        use super::*;
        let dir = tempfile::tempdir()?;
        let missing = |file: &str| dir.path().join(file).display().to_string();
        let p = Project {
            addon: true,
            items: vec![pack::Item {
                slot: "p_eyes".into(),
                model: missing("glasses.ydd"),
                first_person_mask: Some(pack::FirstPersonMask {
                    model: "visor".into(),
                    offset: [0.; 3],
                    custom: Some(pack::FirstPersonMaskAssets {
                        drawable: missing("visor.ydr"),
                        archetypes: missing("visor.ytyp"),
                        texture: None,
                    }),
                }),
                tags: vec!["first-person-timecycle:2:night:1".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let (findings, _) = audit::check_project(&p)?;
        for needle in ["Opening mask asset", "Missing texture variation"] {
            let (id, finding) = findings
                .iter()
                .enumerate()
                .find(|(_, f)| f.detail.contains(needle))
                .context(needle)?;
            assert!(
                matches!(issue_tool(&p, id, Some(finding)), ("Rules", Tool::IssueRules(n)) if n == id)
            );
        }
        Ok(())
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn alternate_issue_selects_only_the_reported_drawable(cx: &mut gpui::TestAppContext) {
        use super::*;
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let missing = |file: &str| dir.path().join(file).display().to_string();
            let mut s = Studio::blank(cx.focus_handle());
            s.set_project(dir.path().join("alternates.vcloth"), true)
                .unwrap();
            s.p.items.push(pack::Item {
                slot: "jbib".into(),
                model: missing("base.ydd"),
                alternates: vec![missing("one.ydd"), missing("two.ydd")],
                ..Default::default()
            });
            s.tools.findings = audit::check_project(&s.p).unwrap().0;
            let id = s
                .tools
                .findings
                .iter()
                .position(|f| f.source_asset() == missing("two.ydd"))
                .unwrap();
            let (label, action) = issue_fix(&s.p, id, s.tools.findings.get(id));
            assert_eq!(label, "Files");
            assert_eq!(issue_label(&s.tools.findings[id].detail), "File error");
            s.tools.preview_rules = true;
            s.tools.frames.push("sequence.ydd".into());
            s.run(action).unwrap();
            assert!(matches!(s.item_section, Some(ItemSection::Files)));
            assert!(!s.tools.preview_rules && s.tools.frames.is_empty());
            assert_eq!(s.tools.alt, 2);
            assert_eq!(s.tools.lod_model.as_ref(), Some(&missing("two.ydd")));
            let base = s
                .tools
                .findings
                .iter()
                .position(|f| f.detail.contains("base.ydd") && f.alternate.is_none())
                .unwrap();
            s.tool(Tool::ShowFinding(base)).unwrap();
            assert_eq!(s.tools.alt, 0);
            s.p.items[0].alternates.swap(0, 1);
            assert!(s.tool(Tool::ShowFinding(id)).is_err());
            assert_eq!(s.tools.alt, 0);
            assert_eq!(s.p.items[0].model, missing("base.ydd"));
        });
    }

    #[test]
    fn issue_fixes_use_the_linked_item_and_preserve_warning_ids() {
        use super::*;
        let mut p = Project {
            addon: true,
            ..Default::default()
        };
        p.items.resize_with(3, pack::Item::default);
        p.items[0].gender = "female".into();
        p.items[1].gender = "male".into();
        p.items[2].gender = "female".into();
        p.items[2].model = "model.ydd".into();
        let fix = |detail: &str| {
            issue_tool(
                &p,
                17,
                Some(&audit::Finding {
                    item: 2,
                    project_level: false,
                    alternate: None,
                    asset: "model.ydd".into(),
                    variation: None,
                    fatal: false,
                    detail: detail.into(),
                }),
            )
            .1
        };
        assert!(matches!(
            fix("Identical model and textures to #1"),
            Tool::DuplicateFor(2, 0)
        ));
        assert!(matches!(
            fix("Same model as #1 with different textures"),
            Tool::DuplicateFor(2, 0)
        ));
        assert!(matches!(
            fix("Same model as #2 with different textures"),
            Tool::ReviewIssue(17)
        ));
        assert!(!current_duplicate_group(&p.items, &[0, 1, 2]));
        assert!(!current_duplicate_group(&p.items, &[0, 3]));
        assert!(matches!(
            fix("Add-on export automatically splits textures"),
            Tool::SplitOne(2)
        ));
        assert!(matches!(fix("Diffuse over 1024px"), Tool::ResizeIssue(2)));
        assert!(matches!(
            fix("Repair texture overrides"),
            Tool::RepairOne(2)
        ));
        assert!(matches!(
            fix("Replacement conflicts with #3"),
            Tool::EditIssue(17, ItemSection::Identifiers)
        ));
        let conflict = "Open tab conflict · male wardrobe · Other project · Durty 512px.vcloth";
        assert_eq!(issue_label(conflict), "Tab conflicts");
        assert!(matches!(
            fix(conflict),
            Tool::EditIssue(17, ItemSection::Identifiers)
        ));
        assert!(matches!(
            fix("Alternate 1 has no trigger"),
            Tool::IssueRules(17)
        ));
        assert!(matches!(
            fix("No textures"),
            Tool::EditIssue(17, ItemSection::Texture)
        ));
        assert!(matches!(issue_tool(&p, 27, None).1, Tool::ReviewIssue(27)));
        p.addon = false;
        for (project_level, detail) in [
            (true, "Conditional switches require add-on mode."),
            (false, "First-person modifiers require add-on mode."),
        ] {
            let finding = audit::Finding {
                item: 2,
                project_level,
                alternate: None,
                asset: "model.ydd".into(),
                variation: None,
                fatal: true,
                detail: detail.into(),
            };
            assert!(matches!(
                issue_fix(&p, 17, Some(&finding)),
                ("Mode", Action::OpenBuildWizard)
            ));
        }
    }

    #[test]
    fn issue_sort_uses_short_names_and_preserves_jump_ids() {
        use super::{IssueColumn, State};
        let mut state = State::default();
        for asset in ["mp_a^z.ydd", "mp_z^a.ydd"] {
            state.findings.push(crate::audit::Finding {
                item: 0,
                project_level: false,
                alternate: None,
                asset: asset.into(),
                variation: None,
                fatal: false,
                detail: "Duplicate".into(),
            });
        }
        state.warnings.push("Unlinked".into());
        state.issue_sort = Some((IssueColumn::Asset, false));
        assert_eq!(state.issue_order(), [1, 2, 0]);
        assert_eq!(state.issue_position(0), 2);
        assert_eq!(state.findings[0].asset, "mp_a^z.ydd");
        state.findings[1].fatal = true;
        state.issue_indices.take();
        state.issue_sort = Some((IssueColumn::Severity, false));
        assert_eq!(state.issue_order(), [1, 0, 2]);
        state.issue_indices.take();
        state.issue_sort = Some((IssueColumn::Cause, true));
        assert_eq!(state.issue_order(), [2, 1, 0]);
    }

    #[test]
    fn check_snapshot_resumes_across_cached_and_new_rows() {
        use super::{copy_check_slice, pack};
        use std::time::Duration;

        let mut rows = vec![pack::Item {
            model: "shirt.ydd".into(),
            textures: vec!["blue.ytd".into()],
            ..Default::default()
        }; 150];
        let mut snapshot = rows[..79].to_vec();
        let reused = snapshot[0].textures[0].as_ptr();
        rows[65].tags.push("changed".into());
        rows[78].textures[0] = "red.ytd".into();
        rows[149].model = "last.ydd".into();
        let mut next = 0;
        let mut unchanged = true;
        while next < rows.len() {
            let end = copy_check_slice(&rows, &mut snapshot, next, Duration::ZERO, &mut unchanged);
            assert!(end > next && end - next <= 64);
            assert_eq!(snapshot[..end], rows[..end]);
            next = end;
        }
        assert_eq!(snapshot, rows);
        assert_eq!(snapshot[0].textures[0].as_ptr(), reused);
        assert!(!unchanged);
        unchanged = true;
        assert_eq!(copy_check_slice(&rows, &mut snapshot, 0, Duration::MAX, &mut unchanged), rows.len());
        assert!(unchanged);
        rows[149].hide_texture_advice = true;
        copy_check_slice(&rows, &mut snapshot, 0, Duration::MAX, &mut unchanged);
        assert!(!unchanged);
    }

    #[test]
    fn cancelling_a_recheck_clears_unmonitored_results() {
        let mut state = super::State::default();
        state.error_count = Some(0);
        state.cancel_check();
        assert_eq!(state.error_count, Some(0));
        let job = std::sync::Arc::new(crate::progress::Cancellation::default());
        state.check_job = Some(job.clone());
        state.cancel_check();
        assert!(job.is_cancelled());
        assert!(state.check_job.is_none() && state.error_count.is_none());
        assert!(state.stale_check);
    }

    #[test]
    fn check_snapshot_retention_limits_rows_and_paths() {
        use super::{pack, retain_check_items};
        let mut rows = vec![pack::Item {
            textures: vec![String::new(); 28],
            ..Default::default()
        }; 1470];
        assert!(retain_check_items(&rows));
        rows[0].alternates.resize(25_000, String::new());
        assert!(!retain_check_items(&rows));
        rows[0].alternates.clear();
        rows.resize(2049, pack::Item::default());
        assert!(!retain_check_items(&rows));
    }

    #[test]
    fn recheck_keeps_valid_issue_filters_and_reveals_remaining_blockers() {
        let mut state = super::State::default();
        let duplicate = crate::audit::Finding {
            project_level: false,
            alternate: None,
            item: 1,
            variation: None,
            asset: "copy.ydd".into(),
            fatal: false,
            detail: "Same model as #1 with different textures".into(),
        };
        let blocker = crate::audit::Finding {
            fatal: true,
            detail: "Missing model".into(),
            ..duplicate.clone()
        };
        let results = |findings| super::CheckResults {
            known_assets: None,
            elapsed: Default::default(),
            findings,
            totals: Default::default(),
            expansion: Default::default(),
        };
        state.issue_filter.insert("Duplicate models");
        state.apply_checks(results(vec![blocker.clone(), duplicate]));
        assert_eq!(state.issue_order(), [1]);
        assert_eq!(state.check_counts(), Some((1, 1)));
        state.invalidate_checks();
        state.apply_checks(results(vec![blocker]));
        assert!(state.issue_filter.is_empty());
        assert_eq!(state.error_count, Some(1));
        assert_eq!(state.issue_order(), [0]);
    }

    #[test]
    fn issue_filter_narrows_order_and_counts_by_cause() {
        let mut state = super::State::default();
        state.findings.push(crate::audit::Finding {
            project_level: false,
            alternate: None,
            item: 0,
            variation: None,
            asset: "a.ydd".into(),
            fatal: false,
            detail: "Identical model to b.ydd".into(),
        });
        state.findings.push(crate::audit::Finding {
            project_level: false,
            alternate: None,
            item: 1,
            variation: None,
            asset: "c.ytd".into(),
            fatal: false,
            detail: "4096 px diffuse exceeds limit".into(),
        });
        state.warnings.push("Unlinked".into());

        assert_eq!(state.issue_order(), [0, 1, 2]);
        let counts = state.issue_cause_counts();
        assert!(counts.contains(&("Duplicate models", 1)));
        assert!(counts.contains(&("Texture size and mipmaps", 1)));
        assert!(counts.contains(&("Project warnings", 1)));

        state.issue_cursor = Some(1);
        state.toggle_issue_filter(Some("Duplicate models"));
        assert_eq!(state.issue_cursor, None);
        assert_eq!(state.visible_issue_count(), 1);
        assert_eq!(state.issue_order(), [0]);

        state.issue_cursor = Some(0);
        state.toggle_issue_filter(Some("Project warnings"));
        assert_eq!(state.issue_cursor, Some(0));
        assert_eq!(state.visible_issue_count(), 2);
        assert_eq!(state.issue_order(), [0, 2]);

        state.toggle_issue_filter(None);
        assert_eq!(state.visible_issue_count(), 3);
        assert_eq!(state.issue_order(), [0, 1, 2]);
    }

    use super::{BTreeMap, BTreeSet, Result, matching_hair, pack, switched_items};
    #[test]
    fn layer_pages_keep_hidden_rows_and_deduplicate_marks() {
        let mut state = super::State::default();
        state.preview_pins.extend(0..34);
        state.selected.extend([8, 34, 35]);
        state.hidden_layers.insert(15);
        let mut rows = Vec::new();
        for page in 0..5 {
            state.layer_page = page;
            let (at, pages, visible) = state.layer_window(4);
            assert_eq!((at, pages), (page, 5));
            rows.extend(visible);
        }
        assert_eq!(rows, (0..36).filter(|&n| n != 4).collect::<Vec<_>>());
        state.preview_pins.retain(|&n| n < 4);
        assert_eq!(state.layer_window(35), (0, 1, vec![0, 1, 2, 3, 8, 34]));
        state.bulk_only = true;
        assert_eq!(state.layer_window(4), (0, 1, vec![0, 1, 2, 3]));
    }

    #[test]
    fn oversized_outfit_prepares_all_available_layers_on_worker() -> Result<()> {
        use super::*;
        let dir = tempfile::tempdir()?;
        let mut assets = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let path = dir.path().join("jbib_015_u.ydd");
        std::io::copy(
            &mut assets.by_name("mp_f_freemode_01/jbib_015_u.ydd")?,
            &mut std::fs::File::create(&path)?,
        )?;
        let mut state = State::default();
        let mut items = vec![
            pack::Item {
                gender: "female".into(),
                slot: "jbib".into(),
                model: path.to_string_lossy().into_owned(),
                keep_preview: Some(0),
                ..Default::default()
            };
            47
        ];
        items[2].model = dir
            .path()
            .join("missing.ydd")
            .to_string_lossy()
            .into_owned();
        state.sync_switches(&items, 46, 0);
        state.hidden_layers.insert(7);
        let prepared = std::thread::spawn(state.selection_job(&items, 46, path, None, 1.))
            .join()
            .unwrap()?;
        assert_eq!(prepared.view.clipping_names.len(), 32);
        assert_eq!(prepared.view.clipping_names[0], "#47 · jbib_015_u.ydd");
        assert_eq!(prepared.view.clipping_names[31], "#33 · jbib_015_u.ydd");
        let mut expected = BTreeSet::from([2]);
        expected.extend(33..46);
        assert_eq!(prepared.skipped, expected);
        assert!(prepared.still.is_none());
        assert_eq!(state.preview_pins.len(), 47);
        assert!(items.iter().all(|item| item.keep_preview == Some(0)));
        Ok(())
    }

    #[test]
    fn selection_worker_resolves_visible_rules_and_composites_makeup() -> Result<()> {
        use super::*;
        let dir = tempfile::tempdir()?;
        let mut assets = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let mut extract = |name: &str| -> Result<String> {
            let path = dir.path().join(name);
            std::io::copy(
                &mut assets.by_name(&format!("mp_f_freemode_01/{name}"))?,
                &mut std::fs::File::create(&path)?,
            )?;
            Ok(path.to_string_lossy().into_owned())
        };
        let mut items = vec![pack::Item::default(); 10];
        let texture = extract("head_diff_000_a_whi.ytd")?;
        items[8] = pack::Item {
            gender: "female".into(),
            slot: "head".into(),
            model: extract("head_000_r.ydd")?,
            textures: vec![texture.clone()],
            ..Default::default()
        };
        items[5] = pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: extract("jbib_000_u.ydd")?,
            alternates: vec![extract("jbib_014_u.ydd")?],
            ..Default::default()
        };
        pack::set_conditional_alternation(&mut items, 8, 5, true)?;
        items[0].tags.push("conditional-on:broken".into());
        let mut state = State::default();
        state.preview_rules = true;
        state.preview_pins.insert(5);
        let select = |state: &State, index: usize| -> Result<SelectionResult> {
            let item = &items[index];
            let model = state.selection_model(item).unwrap().to_owned();
            let tex = item.textures.first().map(PathBuf::from);
            let job = state.selection_job(&items, index, model, tex, 1.);
            std::thread::spawn(job).join().unwrap()
        };
        let clean = select(&state, 8)?;
        assert_eq!(clean.skipped, BTreeSet::new());
        assert_eq!(
            clean.view.clipping_names,
            ["#9 · head_000_r.ydd", "#6 · jbib_014_u.ydd"]
        );
        assert!(clean.still.is_none());
        state.makeup_target = Some((items[8].model.clone(), texture.clone(), 0));
        state.makeup_layers.push(extras::MakeupLayer::new(
            "Colour".into(),
            image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])),
        ));
        let painted = select(&state, 8)?;
        assert!(painted.still.is_none());
        let reference = state.compose(&items, 8, &items[8], Some(Path::new(&texture)), 1., None)?;
        let render = |view: &preview::Preview| view.render(0., 0., 1., 256, 256);
        assert!(render(&painted.view) == render(&reference));
        assert!(render(&clean.view) != render(&painted.view));
        state.makeup_layers.clear();
        assert!(render(&select(&state, 8)?.view) == render(&clean.view));
        state.hidden_layers.insert(5);
        assert_eq!(
            select(&state, 8)?.view.clipping_names,
            ["#9 · head_000_r.ydd"]
        );
        state.preview_pins = BTreeSet::from([8]);
        state.alt = switched_items(&items, &state.preview_rows(), 5)?[&5];
        let switched = select(&state, 5)?;
        assert_eq!(
            switched.view.clipping_names,
            ["#6 · jbib_014_u.ydd", "#9 · head_000_r.ydd"]
        );
        state.preview_pins.insert(7);
        assert_eq!(select(&state, 5)?.skipped, BTreeSet::from([7]));
        // The previously visible trigger disappears between project open and selection.
        std::fs::remove_file(&items[8].model)?;
        let recovered = select(&state, 5)?;
        assert_eq!(recovered.skipped, BTreeSet::from([7, 8]));
        assert_eq!(recovered.resolved_alt, 0);
        assert_eq!(recovered.view.clipping_names, ["#6 · jbib_000_u.ydd"]);
        state.hidden_layers.insert(8);
        state.alt = 0;
        assert!(render(&recovered.view) == render(&select(&state, 5)?.view));
        Ok(())
    }

    #[test]
    fn animated_selection_preserves_project_rows_and_current_phase() -> Result<()> {
        use super::*;
        let dir = tempfile::tempdir()?;
        let mut assets = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let mut state = State::default();
        let mut items = Vec::new();
        for _ in 0..9 {
            items.push(pack::Item::default());
        }
        for (row, slot, name) in [(7, "head", "head_000_r.ydd"), (3, "jbib", "jbib_000_u.ydd")] {
            let path = dir.path().join(name);
            std::io::copy(
                &mut assets.by_name(&format!("mp_f_freemode_01/{name}"))?,
                &mut std::fs::File::create(&path)?,
            )?;
            items[row] = pack::Item {
                gender: "female".into(),
                slot: slot.into(),
                model: path.to_string_lossy().into_owned(),
                ..Default::default()
            };
        }
        state.preview_pins.insert(3);
        let (library, clip) = preview::animation::AnimationLibrary::bundled_motion(true, "run_up")?;
        state.library = Some(library);
        state.clip = clip;
        state.phase = Some(0.125);
        let job = state.selection_job(&items, 7, items[7].model.clone().into(), None, 1.);
        state.phase = Some(0.625);
        let prepared = std::thread::spawn(job).join().unwrap()?;
        assert_eq!(prepared.skipped, BTreeSet::new());
        assert!(prepared.still.is_none());
        let mut view = prepared.view;
        state.apply_playback(&mut view)?;
        assert_eq!(
            view.clipping_names,
            ["#8 · head_000_r.ydd", "#4 · jbib_000_u.ydd"]
        );
        assert_eq!(view.pose_phase, Some(0.625));
        assert_eq!(view.animation.as_ref().unwrap().name(), "run_up");
        let reference = state.compose(&items, 7, &items[7], None, 1., None)?;
        assert!(view.render(0., 0., 1., 192, 192) == reference.render(0., 0., 1., 192, 192));
        Ok(())
    }

    #[test]
    #[ignore = "Requires VCLOTH_SAMPLE with distinct YTD variations"]
    fn background_variation_selection() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var("VCLOTH_SAMPLE")?);
        let (items, _) = pack::scan_paths(&[root], "female")?;
        let index = items
            .iter()
            .position(|i| i.index == 0 && i.textures.len() > 1)
            .unwrap();
        let item = &items[index];
        let state = super::State::default();
        let render = |variation: usize| -> Result<Vec<u8>> {
            let job = state.selection_job(
                &items,
                index,
                item.model.clone().into(),
                Some(item.textures[variation].clone().into()),
                1.,
            );
            let decoded = std::thread::spawn(job).join().unwrap()?;
            Ok(decoded.view.render(0., 0., 1., 256, 256))
        };
        let original = render(0)?;
        assert!(
            original != render(1)?,
            "Switching YTD did not change the rendered garment"
        );
        assert!(original == render(0)?);
        Ok(())
    }

    #[test]
    fn body_folder_skips_other_gender_and_preserves_outfit_on_failure() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut t = super::State::default();
        t.add_bodies(vec![dir.path().join("existing.obj")])?;
        let foreign = dir.path().join("mp_m_freemode_01^uppr_000_u.ydd");
        std::fs::write(&foreign, b"broken")?;
        assert!(
            t.add_body_folder(dir.path(), "female")
                .unwrap_err()
                .to_string()
                .contains("No new female")
        );
        assert!(t.add_body_folder(dir.path(), "male").is_err());
        assert_eq!(t.base, vec![dir.path().join("existing.obj")]);
        assert!(t.hidden_bodies.is_empty() && t.body_textures.is_empty());
        Ok(())
    }

    #[test]
    fn body_texture_variants_change_render_and_reject_broken_sets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mesh = dir.path().join("body.obj");
        std::fs::write(
            &mesh,
            "v -1 0 -1\nv 1 0 -1\nv 0 0 1\nvt 0.25 0.25\nf -3/1 -2/1 -1/1",
        )?;
        let red = dir.path().join("red.png");
        let green = dir.path().join("green.png");
        for (path, color) in [(&red, [255, 0, 0, 255]), (&green, [0, 255, 0, 255])] {
            image::RgbaImage::from_pixel(4, 4, image::Rgba(color)).save(path)?;
        }
        let mut t = super::State::default();
        t.add_bodies(vec![mesh])?;
        t.set_body_textures(0, vec![red.clone(), green])?;
        let frame = t.body_layer(0, 1.)?.render(0., 0., 1., 64, 64);
        t.body_choices.insert(0, 1);
        let changed = t.body_layer(0, 1.)?.render(0., 0., 1., 64, 64);
        assert!(frame != changed);
        assert!(
            t.set_body_textures(0, vec![red, dir.path().join("missing.ytd")])
                .is_err()
        );
        assert_eq!(t.body_choices[&0], 1);
        assert!(changed == t.body_layer(0, 1.)?.render(0., 0., 1., 64, 64));
        Ok(())
    }
    #[test]
    fn compatible_hair_respects_gender_marks_and_alternates() -> Result<()> {
        let item = |slot: &str, gender: &str| pack::Item {
            slot: slot.into(),
            gender: gender.into(),
            ..Default::default()
        };
        let mut rows = vec![
            item("berd", "female"),
            item("hair", "male"),
            item("hair", "female"),
            item("p_head", "female"),
        ];
        rows[1].alternates.push("male.ydd".into());
        let marked = BTreeSet::from([1, 2]);
        assert!(matching_hair(&rows, &marked, &BTreeSet::new(), 0).is_err());
        assert_eq!(matching_hair(&rows, &marked, &BTreeSet::new(), 3)?, 2);
        rows[2].alternates.push("female.ydd".into());
        rows.push(rows[2].clone());
        let both = BTreeSet::from([2, 4]);
        assert_eq!(matching_hair(&rows, &both, &BTreeSet::from([2]), 0)?, 4);
        assert_eq!(matching_hair(&rows, &both, &both, 0)?, 2);
        assert_eq!(
            matching_hair(&rows, &BTreeSet::new(), &BTreeSet::new(), 0)?,
            2
        );
        assert_eq!(
            matching_hair(&rows, &BTreeSet::from([4]), &BTreeSet::new(), 0)?,
            4
        );
        Ok(())
    }
    #[test]
    fn preview_switches_only_visible_matching_garments() -> Result<()> {
        let make = |slot: &str, gender: &str| pack::Item {
            gender: gender.into(),
            slot: slot.into(),
            model: format!("{slot}_000_u.ydd"),
            alternates: vec![format!("{slot}_000_u_1.ydd")],
            ..Default::default()
        };
        let mut items = vec![
            make("berd", "male"),
            make("hair", "male"),
            make("hair", "female"),
            make("jbib", "male"),
            make("uppr", "male"),
        ];
        items[0].set_hides_hair(true);
        pack::set_conditional_alternation(&mut items, 3, 4, true)?;
        assert_eq!(
            switched_items(&items, &BTreeSet::from([0, 1, 2, 3]), 4)?,
            BTreeMap::from([(1, 1), (4, 1)])
        );
        assert!(switched_items(&items, &BTreeSet::from([1, 2]), 4)?.is_empty());
        assert_eq!(
            switched_items(&items, &BTreeSet::from([0]), 1)?,
            BTreeMap::from([(1, 1)])
        );
        items[1].alternates.push("hair_000_u_2.ydd".into());
        pack::set_conditional_switch(&mut items, 0, 1, 2, true)?;
        assert_eq!(switched_items(&items, &BTreeSet::from([0]), 1)?[&1], 2);
        pack::set_conditional_switch(&mut items, 3, 1, 1, true)?;
        assert!(switched_items(&items, &BTreeSet::from([0, 3]), 1).is_err());
        items[2].tags.push("conditional-on:broken".into());
        assert!(pack::conditional_switches(&items).is_err());
        assert_eq!(switched_items(&items, &BTreeSet::from([0, 1]), 1)?[&1], 2);
        assert!(switched_items(&items, &BTreeSet::from([1]), 1)?.is_empty());
        assert!(switched_items(&items, &BTreeSet::from([2]), 1).is_err());
        Ok(())
    }
}

pub(crate) const PED_SLOTS: [(&str, &str); 6] = [
    ("head", "Head"),
    ("hair", "Hair"),
    ("uppr", "Upper / arms"),
    ("lowr", "Lower / legs"),
    ("feet", "Feet / shoes"),
    ("jbib", "Top / shirt"),
];

fn covers_body_part(item: &pack::Item, slot: &str, gender: &str) -> bool {
    !item.reserved_drawable
        && item.gender.eq_ignore_ascii_case(gender)
        && (item.slot == slot
            || (slot == "jbib" && matches!(item.slot.as_str(), "uppr" | "accs" | "task")))
}

fn ped_replacement<'a>(
    slot: &str,
    active: &pack::Item,
    mut layers: impl Iterator<Item = &'a pack::Item>,
) -> Option<&'static str> {
    if covers_body_part(active, slot, &active.gender) {
        Some("Active garment")
    } else if layers.any(|item| covers_body_part(item, slot, &active.gender)) {
        Some("Outfit layer")
    } else {
        None
    }
}

fn ped_meshes(dir: &Path) -> impl Iterator<Item = (&'static str, PathBuf)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.extension()?.eq_ignore_ascii_case("ydd") {
                return None;
            }
            let (slot, _) = path.file_name()?.to_str()?.split_once('_')?;
            let &(name, _) = PED_SLOTS
                .iter()
                .find(|(name, _)| slot.eq_ignore_ascii_case(name))?;
            let kind = entry.file_type().ok()?;
            (kind.is_file() || (kind.is_symlink() && path.is_file())).then_some((name, path))
        })
}

fn ped_models(dir: &Path) -> BTreeMap<String, Vec<PathBuf>> {
    let mut models = BTreeMap::<String, Vec<PathBuf>>::new();
    for (slot, path) in ped_meshes(dir) {
        models.entry(slot.to_owned()).or_default().push(path);
    }
    for variants in models.values_mut() {
        variants.sort();
    }
    models
}

fn ped_texture(dir: &Path, slot: &str, mesh: &Path) -> Option<PathBuf> {
    let num = mesh
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.split_once('_'))
        .filter(|(prefix, _)| prefix.eq_ignore_ascii_case(slot))
        .map(|(_, rest)| rest)
        .and_then(|s| s.split('_').next())
        .unwrap_or("000");
    [
        format!("{slot}_diff_{num}_a_whi.ytd"),
        format!("{slot}_diff_{num}_a_uni.ytd"),
    ]
    .into_iter()
    .map(|name| dir.join(name))
    .find(|p| p.is_file())
}

// Catalogue previews use the default variants. Include even the covered
// slots so changing a garment's category cannot reuse a different body.
pub(super) fn catalogue_sources(female: bool) -> Option<Vec<PathBuf>> {
    let dir = default_ped_dir(female)?;
    let mut paths = Vec::new();
    for (slot, mut variants) in ped_models(&dir) {
        let index = default_ped_variant_index(&slot, &variants);
        let mesh = variants.swap_remove(index);
        let texture = ped_texture(&dir, &slot, &mesh);
        paths.push(mesh);
        paths.extend(texture);
    }
    (!paths.is_empty()).then_some(paths)
}

fn default_ped_variant_index(slot: &str, variants: &[PathBuf]) -> usize {
    let preferred: &[&str] = match slot {
        "head" => &["head_045_", "head_000_"],
        "hair" => &["hair_011_", "hair_000_"],
        "uppr" => &["uppr_015_", "uppr_000_"],
        "lowr" => &["lowr_015_", "lowr_014_", "lowr_000_"],
        "feet" => &["feet_005_", "feet_034_", "feet_000_"],
        "jbib" => &["jbib_015_", "jbib_000_"],
        _ => &[],
    };
    for pref in preferred {
        if let Some(pos) = variants.iter().position(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().starts_with(pref))
        }) {
            return pos;
        }
    }
    0
}

static BUNDLED_PEDS: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

// Avoid directory scans on every viewport frame unless preparing the bundle failed.
pub(crate) fn character_available(female: bool) -> bool {
    !matches!(BUNDLED_PEDS.get(), Some(None)) || default_ped_dir(female).is_some()
}

fn custom_ped_dir(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.into_iter()
        .find(|dir| dir.is_dir() && ped_meshes(dir).next().is_some())
}

pub(crate) fn default_ped_dir(female: bool) -> Option<PathBuf> {
    let name = if female {
        "mp_f_freemode_01"
    } else {
        "mp_m_freemode_01"
    };
    let local = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("peds").join(name)));
    let profile = std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("vClothTool/peds").join(name));
    if let Some(dir) = custom_ped_dir(local.into_iter().chain(profile)) {
        return Some(dir);
    }
    BUNDLED_PEDS
        .get_or_init(|| {
            let base = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            unpack_peds(&base.join("vClothTool/cache/freemode"))
                .map_err(|err| {
                    eprintln!("Could not prepare bundled characters: {err:#}");
                })
                .ok()
        })
        .as_ref()
        .map(|root| root.join(name))
}

// The preview and fit tools require real paths. Publish complete files only,
// and leave the user's custom ped folders untouched.
fn unpack_peds(root: &Path) -> Result<PathBuf> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let path = root.join(
            entry
                .enclosed_name()
                .context("Invalid bundled character path")?,
        );
        let parent = path.parent().context("Invalid character folder")?;
        std::fs::create_dir_all(parent)?;
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut data)?;
        if std::fs::read(&path).is_ok_and(|existing| existing == data) {
            continue;
        }
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        std::io::Write::write_all(&mut file, &data)?;
        file.persist(path)?;
    }
    Ok(root.to_owned())
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn empty_overrides_do_not_hide_the_next_character_source() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let local = temp.path().join("local");
    let profile = temp.path().join("profile");
    std::fs::create_dir(&local)?;
    std::fs::create_dir(&profile)?;
    let pick = || custom_ped_dir([local.clone(), profile.clone()]);
    assert_eq!(pick(), None);
    std::fs::write(local.join("hair_diff_011_a_uni.ytd"), [])?;
    std::fs::write(local.join("unknown_000_u.ydd"), [])?;
    std::fs::create_dir(local.join("head_000_r.ydd"))?;
    assert_eq!(pick(), None);
    std::fs::write(profile.join("HAIR_011_U.YDD"), [])?;
    assert_eq!(pick().as_ref(), Some(&profile));
    std::fs::write(local.join("head_045_r.ydd"), [])?;
    assert_eq!(pick().as_ref(), Some(&local));
    Ok(())
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn bundled_peds_work_without_custom_assets() -> Result<()> {
    let root = tempfile::tempdir()?;
    unpack_peds(root.path())?;
    for gender in ["f", "m"] {
        let dir = root.path().join(format!("mp_{gender}_freemode_01"));
        let models = ped_models(&dir);
        for (slot, _) in PED_SLOTS {
            let variants = &models[slot];
            let mesh = &variants[default_ped_variant_index(slot, variants)];
            let tex = ped_texture(&dir, slot, mesh);
            let _ = preview::Preview::load(mesh, tex.as_deref())?;
        }
    }
    let head = root.path().join("mp_f_freemode_01/head_000_r.ydd");
    std::fs::write(&head, b"damaged")?;
    unpack_peds(root.path())?;
    preview::Preview::load(&head, None)?;
    Ok(())
}

pub(crate) fn default_freemode_zone_meshes() -> Vec<crate::placement::ZoneMesh> {
    use crate::tattoo::TattooZone;
    let mut out = Vec::new();
    for female in [false, true] {
        let Some(dir) = default_ped_dir(female) else {
            continue;
        };
        let pick = |names: &[&str]| -> Option<String> {
            names
                .iter()
                .map(|n| dir.join(n))
                .find(|p| p.is_file())
                .map(|p| p.to_string_lossy().into_owned())
        };
        let head = pick(&["head_000_r.ydd"]);
        let upper = pick(&["uppr_015_r.ydd", "uppr_000_r.ydd"]);
        let lower = pick(&["lowr_015_r.ydd", "lowr_014_r.ydd", "lowr_000_r.ydd"]);
        for (zone, mesh) in [
            (TattooZone::Head, head),
            (TattooZone::Torso, upper.clone()),
            (TattooZone::LeftArm, upper.clone()),
            (TattooZone::RightArm, upper),
            (TattooZone::LeftLeg, lower.clone()),
            (TattooZone::RightLeg, lower),
        ] {
            if let Some(path) = mesh {
                out.push(crate::placement::ZoneMesh { female, zone, path });
            }
        }
    }
    out
}

pub(crate) const INSPECTOR_TABS: [(&str, &str, &str); 6] = [
    ("Item", "\u{e70f}", "Edit item   Ctrl+1"),
    ("Outfit", "\u{e77b}", "Outfit preview   Ctrl+2"),
    ("Checks", "\u{e73e}", "Show checks   Ctrl+3"),
    ("Texture", "\u{e91b}", "Texture tools   Ctrl+4"),
    ("Project", "\u{e713}", "Project settings   Ctrl+5"),
    ("Batch", "\u{e762}", "Batch edit garments   Ctrl+6"),
];

impl crate::Studio {
    fn fit_body_panel(&self, cx: &Context<Self>) -> Div {
        use crate::{Action::Fit, FitAction::*};
        let f = &self.fit;
        let short_name = |p: &Option<PathBuf>| -> String {
            p.as_deref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Not selected")
                .to_owned()
        };
        let region_labels = [
            "Pelvis", "L Thigh", "R Thigh", "L Calf", "R Calf", "Torso", "L Arm", "R Arm",
        ];
        let fit_note = |text: String| {
            let text = SharedString::from(text);
            note(text.clone()).accessible_name(text)
        };
        let visible = self.tools.fit_body();
        let ready = f.source_body.is_some()
            && f.target_body.is_some()
            && f.settings.active_regions.iter().any(|&active| active);
        let can_fit = ready && !f.running && f.garment_path.is_some();
        let verdict_text = match f.last_report.as_ref() {
            Some(rep) => format!(
                "{:?} · {} · {} ms · {} warning(s)",
                rep.verdict,
                rep.correspondence_mode,
                rep.elapsed_ms,
                rep.warnings.len()
            ),
            None if f.running => "Fitting in background…".to_owned(),
            None if f.garment_path.is_none() => "Select a Legacy YDD garment.".to_owned(),
            None if f.source_body.is_none() => "Choose the body the garment fits now.".to_owned(),
            None if f.target_body.is_none() => "Choose the body you want it to fit.".to_owned(),
            None if !ready => "Choose at least one body region in Advanced.".to_owned(),
            None => "Fit previews a copy. Your original stays unchanged.".to_owned(),
        };
        let needs_ack = f
            .last_report
            .as_ref()
            .is_some_and(|r| r.verdict == crate::fit::quality::Verdict::Review)
            && f.warning_acknowledged_digest.is_none();

        crate::ui::section_card_plain()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(crate::ui::TEXT_PRIMARY))
                    .accessible_name(format!("Legacy YDD · {}", short_name(&f.garment_path)))
                    .child(format!("Legacy YDD · {}", short_name(&f.garment_path)))
                    .truncate(),
            )
            .when(!self.p.items[self.index].alternates.is_empty(), |d| {
                d.child(note("YDD export includes this model only. Project copies fit all alternates."))
            })
            .child(fit_note(format!("Source body · {}", short_name(&f.source_body))).truncate())
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(Self::button("Source YDD…", Fit(PickSourceBody), false, cx))
                    .when(visible.is_some(), |r| {
                        r.child(Self::button("Use as source", Fit(UseVisibleSource), false, cx))
                    }),
            )
            .child(fit_note(format!("Target body · {}", short_name(&f.target_body))).truncate())
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(Self::button("Target YDD…", Fit(PickTargetBody), false, cx))
                    .when(visible.is_some(), |r| {
                        r.child(Self::button("Use as target", Fit(UseVisibleTarget), false, cx))
                    }),
            )
            .when_some(visible, |d, path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                d.child(fit_note(format!("Visible body · {name}")).truncate())
            })
            .when_some(f.map_path.as_ref(), |d, _| {
                d.child(row().child(fit_note(format!("Map · {}", short_name(&f.map_path))).truncate())
                    .child(Self::button("Clear map", Fit(ClearMap), false, cx)))
            })
            .child(fit_note(verdict_text))
            .when_some(f.last_error.clone(), |d, err| {
                d.child(fit_note(err).text_xs().text_color(rgb(crate::ui::DANGER_TEXT)))
            })
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(if can_fit {
                        Self::button("Fit", Fit(RunFit), true, cx)
                    } else {
                        crate::ui::styled_button_enabled("fit-run", "Fit", crate::ui::BtnStyle::Primary, false)
                    })
                    .when(f.running, |r| {
                        r.child(Self::button("Cancel", Fit(CancelFit), false, cx))
                    })
                    .when(f.scratch_ydd.is_some(), |r| {
                        r.child(Self::button(
                            if f.show_after {
                                "Show before"
                            } else {
                                "Show after"
                            },
                            Fit(ToggleBeforeAfter),
                            f.show_after,
                            cx,
                        ))
                    })
                    .child(Self::button("Reset fit", Fit(Reset), false, cx)),
            )
            .child(fit_note(format!(
                "Strength: {:.0}% · Clearance: {:.1} mm",
                f.settings.strength * 100.0,
                f.settings.clearance_mm
            )))
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(Self::button("Strength −10%", Fit(StrengthDelta(-1)), false, cx))
                    .child(Self::button("Strength +10%", Fit(StrengthDelta(1)), false, cx))
                    .child(Self::button("Clearance −1 mm", Fit(ClearanceDelta(-1)), false, cx))
                    .child(Self::button("Clearance +1 mm", Fit(ClearanceDelta(1)), false, cx))
                    .when(f.can_undo(), |r| {
                        r.child(Self::button("Undo", Fit(Undo), false, cx))
                    })
                    .when(f.can_redo(), |r| {
                        r.child(Self::button("Redo", Fit(Redo), false, cx))
                    }),
            )
            .when(needs_ack, |d| {
                d.child(Self::button(
                    "Review fit warnings…",
                    Fit(AcknowledgeWarnings),
                    false,
                    cx,
                ))
            })
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .when(f.can_export_now(), |r| {
                        r.child(Self::button("Export fitted YDD…", Fit(ExportYdd), true, cx))
                    })
                    .child(Self::button(
                        if f.advanced {
                            "Hide advanced"
                        } else {
                            "Advanced…"
                        },
                        Fit(ToggleAdvanced),
                        f.advanced,
                        cx,
                    )),
            )
            .when(f.advanced, |d| {
                let mut reg_row = row().flex_wrap().gap_1();
                for (ri, label) in region_labels.iter().enumerate() {
                    reg_row = reg_row.child(Self::button(
                        label,
                        Fit(ToggleRegion(ri)),
                        f.settings.active_regions[ri],
                        cx,
                    )
                    .accessible_name(format!("Fit region {}", label.replace("L ", "Left ").replace("R ", "Right ")))
                    .accessible_checked(f.settings.active_regions[ri]));
                }
                d.child(note("Active regions (25 mm feathered):"))
                    .child(reg_row)
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1()
                            .child(Self::button(
                                if f.settings.enhanced_contact {
                                    "Enhanced Contact: On"
                                } else {
                                    "Enhanced Contact: Off"
                                },
                                Fit(ToggleEnhancedContact),
                                f.settings.enhanced_contact,
                                cx,
                            ).accessible_checked(f.settings.enhanced_contact))
                            .child(Self::button("Load Map…", Fit(PickMap), false, cx))
                            .when(can_fit, |r| {
                                r.child(Self::button("Save fitted project copy…", Fit(ExportProjectCopy), false, cx))
                            })
                            .when(ready && !f.running && !self.tools.selected.is_empty(), |r| {
                                r.child(Self::button("Fit marked garments…", Fit(BatchFitSelected), false, cx))
                            }),
                    )
            })
    }
}

#[cfg(test)]
impl crate::Studio {
    pub(super) fn check_embedded_override(&mut self) {
        use crate::Action;
        self.tools
            .sync_asset(&self.p.items[self.index], self.texture);
        self.tools.embedded_names = vec!["detail".into(), "mask".into()];
        self.tools.embedded_entry = 1;
        self.run(Action::Tool(Tool::BuildEmbeddedLimit(true)))
            .unwrap();
        assert_eq!(self.p.items[self.index].build_embedded_limits["mask"], 1024);
        self.run(Action::Undo).unwrap();
        assert!(self.p.items[self.index].build_embedded_limits.is_empty());
        let value = pack::Encoding {
            compression: Some(pack::Compression::Dxt5),
            mip_levels: Some(4),
            dimensions: Some([527, 313]),
        };
        self.tools.embedded_names = vec!["mask".into(), "MASK".into()];
        self.tools.embedded_entry = 0;
        assert!(self.run(Action::Tool(Tool::Encode(true, value))).is_err());
        self.tools.embedded_names.pop();
        self.run(Action::Tool(Tool::Encode(true, value))).unwrap();
        assert!(self.p.items[self.index].build_embedded_encoding["mask"] == value);
        self.run(Action::Undo).unwrap();
        assert!(self.p.items[self.index].build_embedded_encoding.is_empty());
        self.tools.embedded_names.clear();
        self.tools.embedded_entry = 0;
        let idx = self.texture;
        self.run(Action::Tool(Tool::ExactSize(
            false,
            pack::Encoding {
                dimensions: None,
                ..value
            },
        )))
        .unwrap();
        for key in "527t4097".chars() {
            self.run(Action::Tool(Tool::SizeKey(key))).unwrap();
        }
        assert!(self.run(Action::Tool(Tool::SizeKey('e'))).is_err());
        assert!(self.p.items[self.index].build_ytd_encoding.is_empty());
        for key in "bbbb313e".chars() {
            self.run(Action::Tool(Tool::SizeKey(key))).unwrap();
        }
        assert!(self.tools.size_draft.is_none());
        assert!(self.p.items[self.index].build_ytd_encoding[&idx] == value);
        self.run(Action::Tool(Tool::Encode(false, Default::default())))
            .unwrap();
        assert!(self.p.items[self.index].build_ytd_encoding.is_empty());
        self.run(Action::Undo).unwrap();
        self.run(Action::Undo).unwrap();
        assert!(self.p.items[self.index].build_ytd_encoding.is_empty());
    }
}

#[cfg(test)]
mod garment_tests {
    use super::{Arc, BTreeMap, BTreeSet, State};

    #[test]
    fn default_parts_follow_visible_pins_and_marks_when_focus_changes() {
        let mut items = ["jbib", "lowr", "feet", "hair", "head", "uppr", "task", "accs"]
            .map(|slot| crate::pack::Item {
                slot: slot.into(),
                gender: "female".into(),
                ..Default::default()
            });
        for item in &mut items[1..4] {
            item.keep_preview = Some(0);
        }
        let mut state = State::default();
        state.sync_switches(&items, 0, 1);
        let cover = |state: &State, active: usize, slot: &str| {
            let rows = state.preview_rows();
            super::ped_replacement(slot, &items[active], rows.iter().map(|&idx| &items[idx]))
        };
        assert_eq!(cover(&state, 0, "jbib"), Some("Active garment"));
        for slot in ["lowr", "feet", "hair"] {
            assert_eq!(cover(&state, 0, slot), Some("Outfit layer"));
        }
        assert_eq!(cover(&state, 1, "lowr"), Some("Active garment"));
        assert_eq!(cover(&state, 1, "jbib"), None);
        assert_eq!(cover(&state, 0, "head"), None);
        state.toggle_mark(4);
        assert_eq!(cover(&state, 0, "head"), Some("Outfit layer"));
        state.toggle_mark(4);
        assert_eq!(cover(&state, 0, "head"), None);
        state.hidden_layers.insert(3);
        assert_eq!(cover(&state, 0, "hair"), None);
        state.failed_pins.insert(1);
        assert_eq!(cover(&state, 0, "lowr"), None);
        for idx in 5..8 {
            state.toggle_mark(idx);
            assert_eq!(cover(&state, 1, "jbib"), Some("Outfit layer"));
            state.toggle_mark(idx);
            assert_eq!(cover(&state, 1, "jbib"), None);
        }
    }

    #[test]
    fn failed_pin_restores_only_a_part_it_can_replace() {
        let mut items = ["jbib", "feet"].map(|slot| crate::pack::Item {
            slot: slot.into(),
            gender: "female".into(),
            ..Default::default()
        });
        let mut state = State::default();
        let failed = BTreeSet::from([1]);
        let retry = |state: &State, items: &[crate::pack::Item]| {
            state.needs_pin_rebuild(items, &items[0], &failed)
        };
        assert!(retry(&state, &items));
        state.hidden_ped_slots.insert("feet");
        assert!(!retry(&state, &items));
        state.hidden_ped_slots.clear();
        state.hide_default_ped = true;
        assert!(!retry(&state, &items));
        state.hide_default_ped = false;
        for (gender, reserved) in [("male", false), ("female", true)] {
            items[1].gender = gender.into();
            items[1].reserved_drawable = reserved;
            assert_eq!(super::ped_replacement("feet", &items[0], items[1..].iter()), None);
            assert!(!retry(&state, &items));
        }
        items[1].reserved_drawable = false;
        items[1].slot = "jbib".into();
        assert!(!retry(&state, &items));
        state.preview_rules = true;
        assert!(retry(&state, &items));
    }

    #[test]
    fn toggling_marks_resets_layer_state_and_enforces_the_preview_limit() {
        let mut state = State {
            selected: BTreeSet::from([7]),
            variations: BTreeMap::from([(7, 3)]),
            hidden_layers: BTreeSet::from([7]),
            bulk_only: true,
            ..Default::default()
        };
        state.toggle_mark(7);
        assert!(state.selected.is_empty() && state.hidden_layers.is_empty());
        assert!(state.variations.is_empty() && !state.bulk_only);
        state.selected.extend(0..32);
        state.preview_rules = true;
        state.alt = 1;
        assert!(state.toggle_mark(32));
        assert!(state.bulk_only && !state.preview_rules);
        assert_eq!(state.alt, 0);
    }

    #[test]
    fn local_hat_stays_at_its_anchor_when_focus_changes() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("triangle.obj");
        std::fs::write(
            &model,
            "v -0.1 0 -0.1\nv 0.1 0 -0.1\nv 0 0 0.1\nvt 0.25 0.25\nf 1/1 2/1 3/1",
        )?;
        let items = ["p_head", "jbib"].map(|slot| crate::pack::Item {
            slot: slot.into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        });
        let state = State {
            selected: BTreeSet::from([0, 1]),
            hide_default_ped: true,
            ..Default::default()
        };
        let hat = state.compose(&items, 0, &items[0], None, 1., None)?;
        let shirt = state.compose(&items, 1, &items[1], None, 1., None)?;
        assert!(hat.fitting_base().unwrap() > 0.5);
        assert_eq!(
            hat.render(0., 0., 1., 128, 128),
            shirt.render(0., 0., 1., 128, 128)
        );
        Ok(())
    }

    #[test]
    fn ped_catalog_preserves_order_and_resolves_only_selected_textures() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        for name in [
            "head_045_r.ydd",
            "head_000_r.ydd",
            "HAIR_011_u.YDD",
            "hair_diff_011_a_uni.ytd",
            "hair_diff_000_a_uni.ytd",
            "head_045_r.obj",
            "other_000_u.ydd",
            "head_diff_045_a_uni.ytd",
            "head_diff_045_a_whi.ytd",
        ] {
            std::fs::write(dir.join(name), []).unwrap();
        }
        std::fs::create_dir(dir.join("head_002_u.ydd")).unwrap();
        let models = super::ped_models(dir);
        assert_eq!(models.len(), 2);
        assert_eq!(models["hair"], [dir.join("HAIR_011_u.YDD")]);
        assert_eq!(
            super::ped_texture(dir, "hair", &models["hair"][0]),
            Some(dir.join("hair_diff_011_a_uni.ytd"))
        );
        let heads = &models["head"];
        assert_eq!(
            heads,
            &[dir.join("head_000_r.ydd"), dir.join("head_045_r.ydd")]
        );
        let mesh = &heads[super::default_ped_variant_index("head", heads)];
        let white = dir.join("head_diff_045_a_whi.ytd");
        assert_eq!(super::ped_texture(dir, "head", mesh).as_ref(), Some(&white));
        std::fs::remove_file(white).unwrap();
        assert_eq!(
            super::ped_texture(dir, "head", mesh),
            Some(dir.join("head_diff_045_a_uni.ytd"))
        );
        assert_eq!(super::ped_texture(dir, "head", &heads[0]), None);
    }

    #[test]
    fn sparse_preview_respects_explicit_blank_and_pin() {
        let mut items = [crate::pack::Item {
            textures: vec!["blank".into(), "b".into(), "blank".into(), "d".into()],
            reserved_textures: BTreeSet::from([0, 2]),
            ..Default::default()
        }];
        let mut state = State::default();
        assert_eq!(items[0].preview_texture().unwrap(), "b");
        assert_eq!(state.preview_variation(&items, 0), 1);
        items[0].keep_preview = Some(3);
        assert_eq!(state.preview_variation(&items, 0), 3);
        state.variations.insert(0, 0);
        assert_eq!(state.preview_variation(&items, 0), 0);
    }
    #[test]
    fn pins_follow_texture_moves_and_stay_out_of_bulk_selection() {
        let mut item = crate::pack::Item {
            textures: vec!["a.ytd".into(), "b.ytd".into(), "c.ytd".into()],
            keep_preview: Some(1),
            ..Default::default()
        };
        item.move_texture(1, 2).unwrap();
        assert_eq!(item.keep_preview, Some(2));
        item.remove_texture(0).unwrap();
        let items: Vec<crate::pack::Item> =
            serde_json::from_slice(&serde_json::to_vec(&[item]).unwrap()).unwrap();
        let mut state = State::default();
        state.sync_switches(&items, 0, 0);
        assert_eq!(state.preview_variation(&items, 0), 1);
        assert_eq!(state.preview_rows(), BTreeSet::from([0]));
        assert!(state.selected.is_empty());
        state.selected.insert(0);
        assert_eq!(state.preview_rows().len(), 1);
        state.hidden_layers.insert(0);
        assert!(state.preview_rows().is_empty());
        state.reset_selection();
        state.sync_switches(&items, 0, 0);
        assert_eq!(state.preview_rows(), BTreeSet::from([0]));
        state.preset_layers = true;
        state.sync_switches(&items, 0, 0);
        assert!(state.preview_rows().is_empty());
        state.preset_layers = false;
        state.sync_switches(&items, 0, 0);
        assert_eq!(state.preview_rows(), BTreeSet::from([0]));
        let mut edited = items;
        edited[0].keep_preview = None;
        state.sync_switches(&edited, 0, 1);
        assert!(state.preview_rows().is_empty());
    }
    #[test]
    fn garment_move_keeps_marks_and_variations() {
        let mut state = State {
            selected: BTreeSet::from([0, 2, 4]),
            hidden_layers: BTreeSet::from([0, 4]),
            marked_rows: Some(Arc::new(vec![0, 2, 4])),
            variations: BTreeMap::from([(0, 5), (1, 2), (3, 7)]),
            ..Default::default()
        };
        state.moved_garment(0, 3);
        assert_eq!(state.hidden_layers, BTreeSet::from([3, 4]));
        assert_eq!(state.selected, BTreeSet::from([1, 3, 4]));
        assert_eq!(state.marked_rows.as_ref().unwrap().as_slice(), &[1, 3, 4]);
        assert_eq!(state.variations, BTreeMap::from([(3, 5), (0, 2), (2, 7)]));
        state.moved_garment(3, 0);
        assert_eq!(state.selected, BTreeSet::from([0, 2, 4]));
        assert_eq!(state.variations, BTreeMap::from([(0, 5), (1, 2), (3, 7)]));
        assert_eq!(state.visible_marks(), BTreeSet::from([2]));
        state.sync_switches(&[], 0, 0);
        assert_eq!(state.visible_marks(), BTreeSet::from([0, 2]));
        state.reset_selection();
        assert!(state.hidden_layers.is_empty());
    }
}
