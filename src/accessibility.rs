use super::{
    Action, SetupChoice, Studio, category_options, garment_title, modals::ModalScroll, slot_name,
    start, tools::Tool as T, ui,
};

impl Studio {
    pub(super) fn accessible_status(
        &self,
        scroll: Option<&ModalScroll>,
        commands: &[(&str, Action)],
    ) -> String {
        if self.busy {
            return format!(
                "Working. {}. {}",
                self.message,
                self.cancellation
                    .as_ref()
                    .and_then(|token| token.status())
                    .unwrap_or("")
            );
        }
        if let Some(palette) = &self.palette {
            let index = palette.selected.min(commands.len().saturating_sub(1));
            return match commands.get(index) {
                Some((name, _)) => {
                    format!("Commands. {name}. {} of {}.", index + 1, commands.len())
                }
                None => "Commands. No matching commands.".into(),
            };
        }
        if let Some(imports) = self.file_menu {
            let rows = self.file_rows(imports);
            if let Some((label, _)) = rows.get(self.file_cursor) {
                return format!(
                    "{} menu. {label}. {} of {}.",
                    if imports { "Import" } else { "File" },
                    self.file_cursor + 1,
                    rows.len()
                );
            }
        }
        if let Some(status) = self
            .modal_accessibility(scroll)
            .or_else(|| self.review_accessibility())
        {
            return status;
        }
        if let Some([x, y]) = self.tools.mesh_cursor {
            return format!(
                "Mesh target {:.2}%, {:.2}%. Enter inspects. Escape closes. {}",
                x * 100., y * 100., self.message
            );
        }
        if let Some(quick) = &self.quick {
            if quick.inspected
                && let Some((mesh, hidden)) = quick.view.section_info()
            {
                return format!(
                    "{}. {mesh}. {}",
                    quick.label,
                    if hidden { "Hidden" } else { "Visible" }
                );
            }
            if !quick.view.has_geometry() {
                return format!("Quick preview. {}. Plus and minus zoom. Escape closes.", quick.label);
            }
            return format!(
                "Quick preview. {}. Tab selects a mesh. M inspects a surface. Escape closes.",
                quick.label
            );
        }
        if let Some(field) = &self.tools.rename {
            return format!("Layer name. {}", field.text);
        }
        if let Some(field) = &self.tools.tag {
            return format!("Tag or group. {}", field.text);
        }
        if let Some(field) = &self.tools.label {
            return format!("Garment label. {}. {}", field.language, field.value);
        }
        if let Some(hex) = &self.tools.hex {
            return format!("Brush colour. Enter six hexadecimal digits. {hex}");
        }
        if let Some(ed) = &self.tools.editor {
            let mode = if self.tools.sampling {
                "Eyedropper"
            } else if self.tools.painting {
                if self.tools.restoring {
                    "Restore brush"
                } else {
                    "Brush"
                }
            } else {
                "Texture editor"
            };
            let pos = self
                .tools
                .brush_cursor
                .map(|[x, y]| format!(" Cursor {:.0}%, {:.0}%.", x * 100., y * 100.))
                .unwrap_or_default();
            let [r, g, b, _] = self.tools.brush_color();
            let radius = self.tools.brush_size.unwrap_or(12);
            let layer = ed
                .layers()
                .get(self.tools.layer)
                .map(|l| {
                    format!(
                        " {}. {}.",
                        l.name,
                        if l.visible { "Visible" } else { "Hidden" }
                    )
                })
                .unwrap_or_default();
            return format!(
                "{mode}. {}. {} layers.{layer} Radius {radius}. Colour {r:02X}{g:02X}{b:02X}.{pos} {}",
                ed.source_stem(),
                ed.layers().len(),
                self.message
            );
        }
        if self.tools.tattoo_open {
            let spec = &self.tools.tattoo;
            let [x, y] = spec.position;
            let [w, h] = spec.scale;
            let camera = if self.tools.placement.is_3d() {
                let [yaw, pitch, zoom] = self.tools.placement.camera;
                format!(" 3D view. Yaw {:.0} degrees, pitch {:.0} degrees, zoom {:.0}%.",
                    yaw.to_degrees(), pitch.to_degrees(), zoom * 100.)
            } else {
                String::new()
            };
            return format!(
                "Tattoo editor. {} {}. Position {x:.3}, {y:.3}. Size {w:.3} by {h:.3}. Rotation {:.0} degrees.{camera} X changes gender. Z changes zone. Arrows move. Control and arrows resize. Q and E rotate. Shift for fine movement or rotation. {}",
                if spec.female { "Female" } else { "Male" }, spec.zone.label(), spec.rotation, self.message
            );
        }
        if self.slot_picker_open {
            let option = category_options().nth(self.slot_cursor).flatten();
            let selected = self.query.as_ref().and_then(|q| q.slot) == option;
            return format!(
                "Category. {}. {}",
                option.map_or("All categories", slot_name),
                if selected {
                    "Selected"
                } else {
                    "Enter to select"
                }
            );
        }
        if let Some((region, index)) = self.keyboard_region {
            let (title, actions) = self.region_actions(region);
            return format!("{title}. {} button. Enter to run.", actions[index].0);
        }
        if let Some(query) = self.query.as_ref().filter(|q| q.editing) {
            if query.text.is_empty() {
                return "Search garments. Type a name or tag. Escape exits search.".into();
            }
            return format!("Search garments. {}. Escape clears the filter.", query.text);
        }
        let Some(item) = self.p.items.get(self.index) else {
            return self.accessible_start();
        };
        let issue = match self.item_health(self.index) {
            Some(ui::Tone::Danger) => "Build blocked. F8 for issues.",
            Some(ui::Tone::Warning) => "Warning. F8 for issues.",
            _ => "",
        };
        let mark = if self.tools.selected.contains(&self.index) {
            "Marked."
        } else {
            ""
        };
        let variation = if item.textures.is_empty() {
            "No external textures.".into()
        } else {
            format!("Texture {} of {}.", self.texture + 1, item.textures.len())
        };
        let notice = if self.notice.1 {
            self.notice.0.as_str()
        } else {
            ""
        };
        let mut status = format!(
            "{}. {} {}. ID {}. {variation}",
            garment_title(item),
            item.gender,
            slot_name(&item.slot),
            item.index
        );
        for detail in [mark, issue, notice] {
            if !detail.is_empty() {
                status.push(' ');
                status.push_str(detail);
            }
        }
        status
    }

    fn accessible_start(&self) -> String {
        use Action::*;
        let Some(i) = self.start_focus else {
            return if self.path.is_none() {
                "Welcome. Tab to start a new clothing pack or open a project.".into()
            } else {
                "Project setup. Tab to choose options and import garments.".into()
            };
        };
        if self.path.is_none()
            && let Some((label, _)) = start::START.get(i)
        {
            return format!("{label} button.");
        }
        let actions = self.start_actions();
        let Some(&action) = actions.get(i) else {
            return "Project setup".into();
        };
        let label = match action {
            Setup(choice) => {
                let name = match choice {
                    SetupChoice::Addon => "Add-on",
                    SetupChoice::Stable => "Stable IDs",
                    SetupChoice::Replacement => "Replacement",
                };
                return format!(
                    "{name}. {}",
                    if choice.selected(&self.p) {
                        "Selected"
                    } else {
                        "Enter to select"
                    }
                );
            }
            Gender(female) => {
                return format!(
                    "Import as {}. {}",
                    if female { "female" } else { "male" },
                    if female == self.p.female {
                        "Selected"
                    } else {
                        "Enter to select"
                    }
                );
            }
            Recent(k) => return format!("Recent project. {}", self.recents[k].display()),
            Resume => "Resume last project",
            Commands => "Commands",
            OpenSettings => "Settings",
            CheckUpdate => "Check for updates",
            Import => "Import folder",
            ReviewImport => "Review folder before import",
            Tool(T::Files) => "Choose files",
            Tool(T::MakeupIndex(k)) => return format!("Select makeup slot {}", k + 1),
            Tool(T::ReplaceMakeup(_)) => "Replace makeup",
            Tool(T::BuildMakeup(_)) => "Build makeup",
            Tool(T::RemoveMakeup(_)) => "Remove makeup",
            Build => "Build resource",
            Tool(T::Archive(_)) => "Project ZIP",
            Tool(T::ExportZip) => "FiveM ZIP",
            Tool(T::TagCatalog) => start::SETUP_TOOLS[0].0,
            Tool(T::AssignMakeup) => start::SETUP_TOOLS[1].0,
            Tool(T::TattooPanel) => start::SETUP_TOOLS[2].0,
            SettingsSection(_) => start::SETUP_TOOLS[3].0,
            _ => "Project setup",
        };
        format!("{label} button.")
    }
}
