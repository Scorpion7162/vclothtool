use super::{Mode, Studio};
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};

#[derive(Clone, Copy)]
pub(crate) enum Slot {
    Browse,
    Textures,
    Issues,
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Recall(Slot),
    Store(Slot),
    Reset(Slot),
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Layout {
    widths: [f32; 2],
    folded: [bool; 2],
    mode: Mode,
    size: u8,
    folders: bool,
    page: u8,
    rules: bool,
    advanced: [bool; 3],
    expanded: bool,
}

pub(crate) fn library_width(w: f32) -> f32 {
    w.clamp(220., 560.)
}
pub(crate) fn inspector_width(w: f32) -> f32 {
    w.clamp(260., 580.)
}

impl Studio {
    // Leave 340 logical pixels for the canvas and 6 for each divider.
    // Shrink only the displayed widths so restoring a window restores its layout.
    pub(crate) fn sidebar_widths(&self, width: f32) -> (f32, f32) {
        let (left, right) = (self.library_width, self.inspector_width);
        if self.library_collapsed || self.inspector_collapsed || left + right <= width - 352. {
            return (left, right);
        }
        let spare = (width - 352. - 220. - 260.).max(0.);
        let scale = spare / (left + right - 220. - 260.).max(1.);
        let library = ((left - 220.) * scale).round();
        (220. + library, 260. + spare - library)
    }
}

impl Slot {
    fn name(self) -> &'static str {
        match self {
            Self::Browse => "browse",
            Self::Textures => "textures",
            Self::Issues => "issues",
        }
    }
    fn factory(self) -> Layout {
        let (widths, folded, mode, page) = match self {
            Self::Browse => ([414., 356.], [false, true], Mode::Grid, 0),
            Self::Textures => ([240., 408.], [false, false], Mode::List, 3),
            Self::Issues => ([256., 448.], [false, false], Mode::List, 2),
        };
        Layout {
            widths,
            folded,
            mode,
            page,
            size: 0,
            folders: true,
            rules: false,
            advanced: [false; 3],
            expanded: false,
        }
    }
}

impl Layout {
    pub(super) fn capture(s: &Studio) -> Self {
        Self {
            widths: [s.library_width, s.inspector_width],
            folded: [s.library_collapsed, s.inspector_collapsed],
            mode: s.wardrobe.mode,
            size: s.wardrobe.size,
            folders: s.group_by_category,
            page: if s.tools.page <= 3 { s.tools.page } else { 0 },
            rules: s.tools.outfit_section == 3,
            advanced: [s.advanced_item, s.advanced_texture, s.advanced_outfit],
            expanded: s.expanded,
        }
    }

    fn save(self, path: &Path) -> Result<()> {
        let parent = path.parent().context("Missing layout folder")?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(&mut file, &self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    fn read(path: &Path, slot: Slot) -> Result<Self> {
        match fs::read(path) {
            Ok(bytes) => {
                let layout: Self = serde_json::from_slice(&bytes)?;
                ensure!(
                    layout.page <= 3 && layout.size <= 2,
                    "Invalid workspace layout"
                );
                Ok(layout)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(slot.factory()),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn apply(self, s: &mut Studio) {
        s.library_width = library_width(self.widths[0]);
        s.inspector_width = inspector_width(self.widths[1]);
        [s.library_collapsed, s.inspector_collapsed] = self.folded;
        [s.advanced_item, s.advanced_texture, s.advanced_outfit] = self.advanced;
        s.group_by_category = self.folders;
        s.wardrobe.mode = if self.mode == Mode::Compare && s.tools.selected.is_empty() {
            Mode::Grid
        } else {
            self.mode
        };
        s.wardrobe.size = self.size.min(2);
        s.wardrobe.cache = None;
        s.tools.library_layout = None;
        s.tools.page = if self.page <= 3 { self.page } else { 0 };
        s.tools.outfit_section = if self.rules { 3 } else { 0 };
        s.expanded = self.expanded;
        s.resizing_sidebar = None;
        s.keyboard_region = None;
    }
}

pub(crate) fn run(s: &mut Studio, command: Command) -> Result<()> {
    use Command::*;
    let (Recall(slot) | Store(slot) | Reset(slot)) = command;
    let name = slot.name();
    let path = crate::session_file()
        .context("Local settings unavailable")?
        .with_file_name(format!("layout-{name}.json"));
    if matches!(command, Store(_)) {
        Layout::capture(s).save(&path)?;
        s.message = format!("Saved {name} layout");
        return Ok(());
    }
    let layout = if matches!(command, Reset(_)) {
        let layout = slot.factory();
        layout.save(&path)?;
        layout
    } else {
        Layout::read(&path, slot)
            .with_context(|| format!("Cannot read {name} layout. Reset it in quick commands."))?
    };
    s.tool(crate::tools::Tool::Page(layout.page))?;
    layout.apply(s);
    s.save_workspace();
    s.message = format!("Applied {name} layout");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_round_trip_and_reject_invalid_layouts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for slot in [Slot::Browse, Slot::Textures, Slot::Issues] {
            let file = dir.path().join(slot.name());
            let mut layout = Layout::read(&file, slot)?;
            assert_eq!(layout.page, slot.factory().page);
            layout.widths = [322., 272.];
            layout.advanced = [true, false, true];
            layout.save(&file)?;
            let restored = Layout::read(&file, slot)?;
            assert_eq!(restored.widths, layout.widths);
            assert_eq!(restored.advanced, layout.advanced);
            assert_eq!(inspector_width(restored.widths[1]), 272.);
            layout.page = 250;
            layout.save(&file)?;
            assert!(Layout::read(&file, slot).is_err());
        }
        Ok(())
    }
}
