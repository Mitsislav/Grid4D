//! Attribute Manager: parameters of the active object, organised in C4D's
//! Basic / Coord. / Object tabs. With nothing selected it shows the project
//! settings, like Cinema 4D does. In Tool mode it shows the active tool's
//! options instead; choosing a selection tool switches to Tool mode, changing
//! the object selection switches back.
//!
//! Fields write to the document live; each finished interaction (a drag, a
//! typed value, a click) is recorded as one undo step through [`LiveEdit`].

use egui::{Button, DragValue, Grid, Margin, RichText, ScrollArea, Sense, TextEdit, Ui, Vec2};
use grid4d_eval::GeneratorNote;
use grid4d_geom::cloner::{CloneOrder, Cloner, Distribution, Form, Layout, OffsetDirection, Spread, StepMode};
use grid4d_geom::deform::{Bend, BendOrigin, DeformerMode, Ffd, Shape};
use grid4d_geom::deformers::{
    AxisDirection, Displace, DisplaceDirection, DisplaceMapping, DisplaceSource, Explode, FollowSpline, PathFit,
    ProjectMode, Smooth, Wrap, WrapShape,
};
use grid4d_geom::effector::Effector;
use grid4d_geom::field::{
    Blend, Contour, Field, FieldKind, FormulaField, Interpolation as FieldInterpolation, LayerSource, Modifier,
    NoiseField, NoiseSpace, NoiseType, PictureProjection, RandomField, Remap, Shape as FieldShape, ShapeField,
};
use grid4d_geom::loops::WalkOptions;
use grid4d_geom::primitives::MAX_SEGMENTS;
use grid4d_geom::skin::Method;
use grid4d_geom::soft::{Falloff as SoftFalloff, SoftDistance, SoftSelection};
use grid4d_geom::spline::{
    ArcType, Interpolation, SplinePlane, SplinePrimitive, SplineShape, SplineType, Text, TextAlign,
};
use grid4d_geom::spline_boolean::{SplineBoolean, SplineBooleanMode};
use grid4d_geom::surface::{CapType, ExtrudeDirection, Extrusion, Lathe, Loft, Sweep};
use grid4d_geom::symmetry::{MirrorPlane, Symmetry};
use grid4d_scene::{
    AreaShape, Axis, Body, Boolean, BooleanMode, Channel, CollisionShape, Document, EffectorType, Environment, Falloff,
    Inherit, Join, KeyState, Lens, LightDetails, LightShadow, LightType, LinkMode, Linking, MassMode, Material,
    MaterialId, MaterialTag, Motion, NodeData, NodeId, ObjectKind, ObjectParam, Param, Placement, Projection, Reduce,
    Scene, SceneEdit, ShutterPosition, SimulationSettings, Sky, Sound, SplineHandle, SunPlacement, Tag, TagKind,
    TextureSlot, TimeSettings, Weights,
};

use crate::i18n::{key, tr, trf};
use crate::{
    CommandQueue, EditorCommand, EditorState, PaintKind, Tool,
    commands::tag_color,
    icons::{self, Icon},
    keys::Keying,
    live_edit::{LiveEdit, interaction_ongoing},
    sound::{Player, Status},
    theme::palette as p,
    widgets::{self, attr_label, section_heading},
};

const LABEL_WIDTH: f32 = 128.0;
const FIELD_WIDTH: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tab {
    Basic,
    #[default]
    Coord,
    Object,
    /// An effector's field list.
    Fields,
}

impl Tab {
    /// Undo label for edits made on this tab.
    const fn edit_label(self) -> &'static str {
        match self {
            Self::Basic => key("Edit Basic Properties"),
            Self::Coord => key("Edit Coordinates"),
            Self::Object => key("Edit Object Properties"),
            Self::Fields => key("Edit Fields"),
        }
    }
}

/// What the Attribute Manager shows (its Mode menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum View {
    #[default]
    Objects,
    Tool,
}

#[derive(Debug, Default)]
pub struct AttributesPanel {
    view: View,
    /// The tool and active object last frame, to switch views when they change.
    seen_tool: Option<Tool>,
    seen_active: Option<NodeId>,
    seen_tag: Option<crate::TagRef>,
    tab: Tab,
    node_edit: LiveEdit<NodeId, NodeData>,
    material_edit: LiveEdit<MaterialId, Material>,
    name_edit: LiveEdit<(), String>,
    time_edit: LiveEdit<(), TimeSettings>,
    simulation_edit: LiveEdit<(), SimulationSettings>,
    sound_edit: LiveEdit<(), Option<Sound>>,
}

impl AttributesPanel {
    pub fn show(&mut self, ui: &mut Ui, doc: &mut Document, editor: &mut EditorState) {
        // Like C4D: picking a selection tool shows its options, selecting objects shows them.
        if self.seen_tool != Some(editor.tool) {
            if self.seen_tool.is_some() {
                self.view = if editor.tool.shows_options() {
                    View::Tool
                } else {
                    View::Objects
                };
            }
            self.seen_tool = Some(editor.tool);
            editor.materials.shown = false;
        }
        if self.seen_active != editor.selection.active()
            || (self.seen_tag != editor.tag_selection && editor.tag_selection.is_some())
        {
            self.view = View::Objects;
            self.seen_active = editor.selection.active();
            editor.materials.shown = false;
        }
        self.seen_tag = editor.tag_selection;

        if std::mem::take(&mut editor.brushes.show_options) && matches!(editor.tool, Tool::Sculpt | Tool::Paint) {
            self.view = View::Tool;
            editor.materials.shown = false;
        }

        egui::Frame::new().inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(tr("Mode"), |ui| {
                    for (view, label) in [(View::Objects, key("Objects")), (View::Tool, key("Tool"))] {
                        if ui.add(Button::new(tr(label)).selected(self.view == view)).clicked() {
                            self.view = view;
                            ui.close();
                        }
                    }
                    ui.add_enabled(false, Button::new(tr("Tags")));
                    ui.add_enabled(false, Button::new(tr("Materials")));
                });
                ui.menu_button(tr("Edit"), |ui| {
                    ui.add_enabled(false, Button::new(tr("Copy")));
                    ui.add_enabled(false, Button::new(tr("Paste")));
                });
                ui.menu_button(tr("User Data"), |ui| {
                    ui.add_enabled(false, Button::new(tr("Add User Data…")));
                });
            });
        });

        ScrollArea::vertical()
            .id_salt("grid4d.attributes.scroll")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                    // A material picked in the Material Manager comes first.
                    if editor.materials.shown
                        && let Some(id) = editor.materials.selected.filter(|&m| doc.scene.materials().contains(m))
                    {
                        self.material_ui(ui, doc, id, &mut editor.previews, &mut editor.commands);
                        return;
                    }
                    match (self.view, editor.selection.active()) {
                        (View::Tool, _) => tool_ui(ui, doc, editor),
                        (View::Objects, Some(id)) => {
                            let shown = Shown {
                                tag: editor.selected_tag(doc).map(|(tag, index)| (tag.kind, index)),
                                selection_len: editor.selection.len(),
                                keying: Keying::of(doc, editor),
                                note: editor
                                    .generator_notes
                                    .iter()
                                    .find(|(node, _)| *node == id)
                                    .map(|&(_, note)| note),
                                preview: editor.field_preview,
                                joint: editor.joint_paint.joint,
                            };
                            self.node_ui(ui, doc, id, shown, &mut editor.commands);
                        }
                        (View::Objects, None) => self.project_ui(ui, doc, &editor.sound, &mut editor.commands),
                    }
                });
            });
    }

    /// A material's settings, edited live; one undo step per interaction.
    fn material_ui(
        &mut self,
        ui: &mut Ui,
        doc: &mut Document,
        id: MaterialId,
        previews: &mut crate::previews::MaterialPreviews,
        commands: &mut CommandQueue,
    ) {
        let Some(mut material) = doc.scene.materials().get(id).cloned() else {
            return;
        };
        self.material_edit.begin(id, &material);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
            previews.paint(ui.painter(), rect, id, &material);
            ui.label(
                RichText::new(trf("Material [{0}]", &[&material.name]))
                    .strong()
                    .color(p().text_strong),
            );
        });
        let textures = doc.scene.textures();
        let mut load = None;
        section_heading(ui, "Material");
        material_grid(ui, "grid4d.attr.material", |ui| {
            attr_label(ui, "Name", LABEL_WIDTH);
            let field = ui.add(TextEdit::singleline(&mut material.name).desired_width(f32::INFINITY));
            name_field(ui, &field, "Name");
            ui.end_row();
            check_row(ui, "Two-Sided", &mut material.two_sided);
        });
        section_heading(ui, "Base");
        material_grid(ui, "grid4d.attr.material.base", |ui| {
            attr_label(ui, "Base Color", LABEL_WIDTH);
            let field = widgets::colour_button(ui, &mut material.color);
            name_field(ui, &field, "Base Color");
            ui.end_row();
            attr_label(ui, "Vertex Colour", LABEL_WIDTH);
            let field = ui.text_edit_singleline(&mut material.vertex_colour);
            name_field(ui, &field, "Vertex Colour");
            ui.end_row();
            load = load.or(texture_rows(ui, &mut material, Channel::BaseColor, textures));
        });
        section_heading(ui, "Reflection");
        material_grid(ui, "grid4d.attr.material.reflection", |ui| {
            for (channel, label) in [
                (Channel::Metallic, key("Metallic")),
                (Channel::Roughness, key("Roughness")),
                (Channel::Specular, key("Specular")),
            ] {
                let value = match channel {
                    Channel::Metallic => &mut material.metallic,
                    Channel::Roughness => &mut material.roughness,
                    _ => &mut material.specular,
                };
                fraction_row(ui, label, value);
                load = load.or(texture_rows(ui, &mut material, channel, textures));
            }
        });
        section_heading(ui, "Normal and Bump");
        material_grid(ui, "grid4d.attr.material.relief", |ui| {
            load = load.or(texture_rows(ui, &mut material, Channel::Normal, textures));
            attr_label(ui, "Normal Strength", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut material.normal_strength)
                    .speed(0.01)
                    .range(0.0..=2.0),
            );
            name_field(ui, &field, "Normal Strength");
            ui.end_row();
            load = load.or(texture_rows(ui, &mut material, Channel::Bump, textures));
            attr_label(ui, "Bump Height", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                widgets::length(ui, &mut material.bump_height)
                    .speed(0.01)
                    .range(0.0..=100.0),
            );
            name_field(ui, &field, "Bump Height");
            ui.end_row();
            check_row(ui, "Displace in Renders", &mut material.displace);
            if material.displace {
                fraction_row(ui, key("Mid Level"), &mut material.displacement_mid);
                attr_label(ui, "Subdivision", LABEL_WIDTH);
                let field = ui
                    .add_sized(
                        [FIELD_WIDTH, 19.0],
                        DragValue::new(&mut material.displacement_level).range(0..=Material::MAX_DISPLACEMENT_LEVEL),
                    )
                    .on_hover_text(tr("Each level splits every triangle in four before moving it"));
                name_field(ui, &field, "Subdivision");
                ui.end_row();
            }
        });
        section_heading(ui, "Emission");
        material_grid(ui, "grid4d.attr.material.emission", |ui| {
            attr_label(ui, "Emission", LABEL_WIDTH);
            let field = widgets::colour_button(ui, &mut material.emission);
            name_field(ui, &field, "Emission");
            ui.end_row();
            attr_label(ui, "Emission Strength", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut material.emission_strength)
                    .speed(0.05)
                    .range(0.0..=1000.0),
            );
            name_field(ui, &field, "Emission Strength");
            ui.end_row();
            load = load.or(texture_rows(ui, &mut material, Channel::Emission, textures));
        });
        section_heading(ui, "Opacity");
        material_grid(ui, "grid4d.attr.material.opacity", |ui| {
            fraction_row(ui, key("Opacity"), &mut material.opacity);
            fraction_row(ui, key("Threshold"), &mut material.opacity_threshold);
            load = load.or(texture_rows(ui, &mut material, Channel::Opacity, textures));
        });
        section_heading(ui, "Transmission");
        material_grid(ui, "grid4d.attr.material.transmission", |ui| {
            fraction_row(ui, key("Transmission"), &mut material.transmission);
            attr_label(ui, "IOR", LABEL_WIDTH);
            let (low, high) = Material::IOR_RANGE;
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut material.ior).speed(0.005).range(low..=high),
            );
            name_field(ui, &field, "IOR");
            ui.end_row();
            load = load.or(texture_rows(ui, &mut material, Channel::Transmission, textures));
        });
        section_heading(ui, "Subsurface");
        material_grid(ui, "grid4d.attr.material.subsurface", |ui| {
            fraction_row(ui, key("Subsurface"), &mut material.subsurface);
            let mut base = material.subsurface_color.is_none();
            check_row(ui, "Use Base Color", &mut base);
            material.subsurface_color = match (base, material.subsurface_color) {
                (true, _) => None,
                (false, None) => Some(material.color),
                (false, colour) => colour,
            };
            if let Some(colour) = &mut material.subsurface_color {
                attr_label(ui, "Subsurface Color", LABEL_WIDTH);
                let field = widgets::colour_button(ui, colour);
                name_field(ui, &field, "Subsurface Color");
                ui.end_row();
            }
            for (index, label) in [key("Radius Red"), key("Radius Green"), key("Radius Blue")]
                .into_iter()
                .enumerate()
            {
                attr_label(ui, label, LABEL_WIDTH);
                let field = ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    widgets::length(ui, &mut material.subsurface_radius[index])
                        .speed(0.01)
                        .range(0.0..=Material::MAX_SUBSURFACE_RADIUS),
                );
                name_field(ui, &field, label);
                ui.end_row();
            }
            attr_label(ui, "Radius Scale", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut material.subsurface_scale)
                    .speed(0.01)
                    .range(0.0..=Material::MAX_SUBSURFACE_RADIUS)
                    .suffix(" ×"),
            );
            name_field(ui, &field, "Radius Scale");
            ui.end_row();
        });
        section_heading(ui, "Coat");
        material_grid(ui, "grid4d.attr.material.coat", |ui| {
            fraction_row(ui, key("Clearcoat"), &mut material.clearcoat);
            fraction_row(ui, key("Coat Roughness"), &mut material.clearcoat_roughness);
            load = load.or(texture_rows(ui, &mut material, Channel::Clearcoat, textures));
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(
                "The viewport shows the base colour, roughness, metallic and emission; textures, opacity, transmission and the coat follow in the next steps of Grid4D 1.1.",
            ))
            .color(p().text_dim),
        );
        if let Some(channel) = load {
            commands.push(EditorCommand::LoadChannelTexture { material: id, channel });
        }
        if doc.scene.materials().get(id).is_some_and(|m| *m != material)
            && let Some(m) = doc.scene.materials_mut().get_mut(id)
        {
            m.clone_from(&material);
        }
        if let Some((id, before)) = self.material_edit.end(id, &material, interaction_ongoing(ui)) {
            let mut table = doc.scene.materials().clone();
            if let Some(m) = table.get_mut(id) {
                *m = before;
            }
            commands.push(EditorCommand::CommitLive {
                inverse: SceneEdit::SetMaterials(table),
                label: "Edit Material",
            });
        }
    }

    /// The active object's attributes, or those of its selected tag.
    fn node_ui(&mut self, ui: &mut Ui, doc: &mut Document, id: NodeId, shown: Shown, commands: &mut CommandQueue) {
        let Shown {
            tag,
            selection_len,
            keying,
            note,
            preview,
            joint,
        } = shown;
        // Widgets edit a copy; the scene is only written (and its revision only
        // bumped) when a value actually changed, so idle frames stay idle.
        let Some(mut data) = doc.scene.get(id).map(|node| node.data.clone()) else {
            return;
        };
        self.node_edit.begin(id, &data);

        if let Some((kind, index)) = tag {
            // Title: "Phong Tag [Cube]"
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                icons::paint(ui.painter(), rect, Icon::Tag(kind), p().tag);
                ui.label(
                    RichText::new(trf("{0} Tag [{1}]", &[&tr(kind.label()), &data.name]))
                        .strong()
                        .color(p().text_strong),
                );
            });
            ui.add_space(4.0);
            let mut label = key("Edit Tag");
            if kind == TagKind::AlongPath {
                label = along_path_page(ui, &mut data, &doc.scene, id, keying).unwrap_or(label);
            } else if let Some(tag) = data.tags.get_mut(index) {
                tag_ui(ui, tag, &doc.scene, id);
            }
            // A Material tag's projection, written into a polygon object's UVs.
            if let Some(Tag::Material(material_tag)) = data.tags.get(index)
                && material_tag.projection.has_shape()
            {
                ui.add_space(4.0);
                let polygon = matches!(data.kind, ObjectKind::Polygon { .. });
                if ui
                    .add_enabled(polygon, Button::new(tr("Bake to UVs")))
                    .on_hover_text(tr(
                        "Writes this projection into the object's UVs and switches the tag to UV (one undo step)",
                    ))
                    .on_disabled_hover_text(tr("Only a polygon object keeps UVs: make it editable first"))
                    .clicked()
                    && let Some(tag) = crate::TagRef::at(id, &data.tags, index)
                {
                    commands.push(EditorCommand::BakeMaterialTag(tag));
                }
            }
            // A Sculpt tag's levels and layers.
            if let Some(Tag::Sculpt(sculpt)) = data.tags.get(index)
                && matches!(data.kind, ObjectKind::Polygon { .. })
            {
                ui.add_space(4.0);
                if ui.button(tr("Bake Sculpt Maps…")).clicked() {
                    commands.push(EditorCommand::BakeSculpt(id));
                }
                sculpt_buttons(ui, id, sculpt, &data.tags, commands);
            }
            // A Weights tag's joints and the pose of binding.
            if let Some(Tag::Weights(weights)) = data.tags.get(index) {
                weights_page(ui, id, weights, &doc.scene, joint, commands);
            }
            self.finish_node_edit(ui, doc, id, &data, label, commands);
            return;
        }

        // Title: "Cube Object [Cube]"
        ui.horizontal(|ui| {
            let tag = data.kind.tag();
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            icons::paint(ui.painter(), rect, Icon::Object(tag), tag_color(tag));
            ui.label(
                RichText::new(trf("{0} Object [{1}]", &[&tr(kind_label(&data.kind)), &data.name]))
                    .strong()
                    .color(p().text_strong),
            );
            if selection_len > 1 {
                ui.label(RichText::new(trf("+{0} more", &[&(selection_len - 1)])).color(p().text_dim));
            }
        });
        ui.add_space(4.0);

        // Tab buttons (Fields only for an object with a field list).
        let has_fields = data.kind.fields().is_some() || grid4d_eval::is_deformer(&data.kind);
        if self.tab == Tab::Fields && !has_fields {
            self.tab = Tab::Object;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let tabs = [
                (Tab::Basic, key("Basic")),
                (Tab::Coord, key("Coord.")),
                (Tab::Object, key("Object")),
                (Tab::Fields, key("Fields")),
            ];
            for (tab, label) in tabs.into_iter().filter(|(t, _)| *t != Tab::Fields || has_fields) {
                let button = Button::new(tr(label))
                    .selected(self.tab == tab)
                    .min_size(Vec2::new(64.0, 20.0));
                if ui.add(button).clicked() {
                    self.tab = tab;
                }
            }
        });

        let mut label = self.tab.edit_label();
        match self.tab {
            Tab::Basic => basic_tab(ui, &mut data, doc.scene.layers()),
            Tab::Coord => label = coord_tab(ui, &mut data, keying).unwrap_or(label),
            Tab::Object => {
                let mut fit = false;
                label = object_tab_at(ui, &mut data, keying, &mut fit, Some((&doc.scene, id)), note).unwrap_or(label);
                if fit {
                    commands.push(EditorCommand::FitToParent(id));
                }
            }
            Tab::Fields => {
                label = fields_tab(ui, &mut data, keying, &doc.scene, id, preview, commands).unwrap_or(label);
            }
        }
        self.finish_node_edit(ui, doc, id, &data, label, commands);
    }

    /// Writes the edited copy back when it changed, and records one undo step when
    /// the interaction ends.
    fn finish_node_edit(
        &mut self,
        ui: &Ui,
        doc: &mut Document,
        id: NodeId,
        data: &NodeData,
        label: &'static str,
        commands: &mut CommandQueue,
    ) {
        if doc.scene.get(id).is_some_and(|node| node.data != *data)
            && let Some(node) = doc.scene.get_mut(id)
        {
            node.data.clone_from(data);
        }
        if let Some((id, before)) = self.node_edit.end(id, data, interaction_ongoing(ui)) {
            commands.push(EditorCommand::CommitLive {
                inverse: SceneEdit::SetData { id, data: before },
                label,
            });
        }
    }

    fn project_ui(&mut self, ui: &mut Ui, doc: &mut Document, player: &Player, commands: &mut CommandQueue) {
        self.name_edit.begin((), &doc.name);
        self.time_edit.begin((), &doc.time.settings());
        self.simulation_edit.begin((), &doc.simulation);
        self.sound_edit.begin((), &doc.sound);
        project_settings(ui, doc, player, commands);

        let ongoing = interaction_ongoing(ui);
        if let Some(((), before)) = self.name_edit.end((), &doc.name, ongoing) {
            commands.push(EditorCommand::CommitLive {
                inverse: SceneEdit::SetName(before),
                label: "Rename Project",
            });
        }
        if let Some(((), before)) = self.time_edit.end((), &doc.time.settings(), ongoing) {
            commands.push(EditorCommand::CommitLive {
                inverse: SceneEdit::SetTime(before),
                label: "Project Settings",
            });
        }
        if let Some(((), before)) = self.simulation_edit.end((), &doc.simulation, ongoing) {
            commands.push(EditorCommand::CommitLive {
                inverse: SceneEdit::SetSimulation(before),
                label: "Simulation Settings",
            });
        }
        if let Some(((), before)) = self.sound_edit.end((), &doc.sound, ongoing) {
            commands.push(EditorCommand::CommitLive {
                inverse: SceneEdit::SetSound(before),
                label: "Sound Settings",
            });
        }
    }
}

fn basic_tab(ui: &mut Ui, data: &mut NodeData, layers: &grid4d_scene::Layers) {
    section_heading(ui, "Basic Properties");
    Grid::new("grid4d.attr.basic")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            attr_label(ui, "Name", LABEL_WIDTH);
            ui.add(TextEdit::singleline(&mut data.name).desired_width(f32::INFINITY));
            ui.end_row();

            attr_label(ui, "Visible in Editor", LABEL_WIDTH);
            ui.checkbox(&mut data.visible_in_editor, "");
            ui.end_row();

            attr_label(ui, "Visible in Renderer", LABEL_WIDTH);
            ui.checkbox(&mut data.visible_in_render, "");
            ui.end_row();

            attr_label(ui, "Display Color", LABEL_WIDTH);
            widgets::colour_button(ui, &mut data.display_color);
            ui.end_row();

            attr_label(ui, "Enabled", LABEL_WIDTH);
            ui.checkbox(&mut data.enabled, "");
            ui.end_row();

            // Its own layer (none: its parent's).
            attr_label(ui, "Layer", LABEL_WIDTH);
            let current = data
                .layer
                .and_then(|l| layers.get(l))
                .map_or(key("None"), |l| l.name.as_str());
            egui::ComboBox::from_id_salt("grid4d.attr.layer")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(data.layer.is_none(), tr("None")).clicked() {
                        data.layer = None;
                    }
                    for (id, layer) in layers.iter() {
                        if ui.selectable_label(data.layer == Some(id), &layer.name).clicked() {
                            data.layer = Some(id);
                        }
                    }
                })
                .response
                .on_hover_text(tr("The layer this object is on; None: its parent's"));
            ui.end_row();
        });
}

/// The Coordinates fields show and edit the values at the current frame
/// (`keying`); the circle before each is its key button. Returns an undo label
/// when a key button was used.
fn coord_tab(ui: &mut Ui, data: &mut NodeData, keying: Keying) -> Option<&'static str> {
    section_heading(ui, "Coordinates");
    const ROWS: [[&str; 3]; 3] = [
        ["P . X", "S . X", "R . H"],
        ["P . Y", "S . Y", "R . P"],
        ["P . Z", "S . Z", "R . B"],
    ];
    // A Protection tag makes its channels read-only.
    let protection = grid4d_scene::Tags::protection(data.tags.as_slice());
    let frame = keying.frame;
    let before = data.transform_at(frame);
    let mut shown = before;
    let t = &mut shown;
    let mut clicked: Option<(Param, KeyClick)> = None;
    Grid::new("grid4d.attr.coord")
        .num_columns(6)
        .spacing([4.0, 4.0])
        .show(ui, |ui| {
            for (axis, [pl, sl, rl]) in ROWS.into_iter().enumerate() {
                let axis_id = Axis::ALL[axis];
                // Each field is named by its label (screen readers, tests).
                let mut label = |ui: &mut Ui, param: Param, text: &str| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if let Some(click) = key_button(ui, data.key_state(param, frame)) {
                            clicked = Some((param, click));
                        }
                        small_label(ui, text).id
                    })
                    .inner
                };
                let named = label(ui, Param::Position(axis_id), pl);
                ui.add_enabled_ui(!protection.position, |ui| {
                    ui.add_sized(
                        [64.0, 19.0],
                        widgets::length(ui, &mut t.position[axis]).speed(1.0).max_decimals(2),
                    )
                    .labelled_by(named)
                });
                let named = label(ui, Param::Scale(axis_id), sl);
                ui.add_enabled_ui(!protection.scale, |ui| {
                    ui.add_sized(
                        [48.0, 19.0],
                        DragValue::new(&mut t.scale[axis])
                            .speed(0.01)
                            .range(0.001..=10_000.0)
                            .max_decimals(3),
                    )
                    .labelled_by(named)
                });
                let named = label(ui, Param::Rotation(axis_id), rl);
                let mut degrees = t.rotation[axis].to_degrees();
                let rotated = ui
                    .add_enabled_ui(!protection.rotation, |ui| {
                        ui.add_sized(
                            [56.0, 19.0],
                            DragValue::new(&mut degrees).speed(0.5).suffix("°").max_decimals(2),
                        )
                        .labelled_by(named)
                    })
                    .inner
                    .changed();
                if rotated {
                    t.rotation[axis] = degrees.to_radians();
                }
                ui.end_row();
            }
        });
    ui.add_space(6.0);
    let unprotected = !(protection.position || protection.scale || protection.rotation);
    if ui
        .add_enabled(unprotected, Button::new(tr("Reset Transform")))
        .on_disabled_hover_text(tr("A Protection tag guards this object's transform"))
        .clicked()
    {
        *t = grid4d_scene::Transform::IDENTITY;
    }
    if shown != before {
        data.set_transform_at(&shown, frame, keying.autokey);
    }
    let (param, click) = clicked?;
    Some(match click {
        KeyClick::Toggle => {
            data.toggle_key(param, frame);
            key("Set Key")
        }
        KeyClick::DeleteTrack => {
            data.delete_track(param, frame);
            key("Delete Track")
        }
    })
}

/// What a click on a key button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyClick {
    /// Plain click: set a key, or remove the one shown.
    Toggle,
    /// Shift+Ctrl+click: remove the whole track.
    DeleteTrack,
}

/// A parameter's key button: grey ring (not animated), red ring (animated),
/// red disc (a key here), yellow (a temporary value).
fn key_button(ui: &mut Ui, state: KeyState) -> Option<KeyClick> {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::click());
    let (color, filled) = match state {
        KeyState::Unanimated => (p().text_faint, false),
        KeyState::Track => (p().record, false),
        KeyState::Key => (p().record, true),
        KeyState::Changed { key } => (p().key_changed, key),
    };
    let color = if response.hovered() {
        color.gamma_multiply(1.4)
    } else {
        color
    };
    let (center, radius) = (rect.center(), 4.0);
    if filled {
        ui.painter().circle_filled(center, radius, color);
    } else {
        ui.painter()
            .circle_stroke(center, radius - 0.6, egui::Stroke::new(1.3, color));
    }
    let tip = match state {
        KeyState::Unanimated => key("Click: set a key at the current frame"),
        KeyState::Track => key("Animated · click: set a key here · Shift+Ctrl+click: delete the track"),
        KeyState::Key => key("Key at this frame · click: remove it · Shift+Ctrl+click: delete the track"),
        KeyState::Changed { .. } => key(
            "Changed but not recorded: dropped when the frame changes · click: set a key · Shift+Ctrl+click: delete the track",
        ),
    };
    if !response.on_hover_text(tr(tip)).clicked() {
        return None;
    }
    let m = ui.input(|i| i.modifiers);
    Some(if m.shift && m.command {
        KeyClick::DeleteTrack
    } else {
        KeyClick::Toggle
    })
}

/// What the Attribute Manager shows for the active object.
#[derive(Clone, Copy, Debug)]
struct Shown {
    /// The selected tag: its kind and index in the object's tags.
    tag: Option<(TagKind, usize)>,
    selection_len: usize,
    keying: Keying,
    /// What the object's generator has to say about its result.
    note: Option<GeneratorNote>,
    /// The effector whose field values the viewport shows.
    preview: Option<NodeId>,
    /// The joint the Paint tool paints.
    joint: Option<NodeId>,
}

/// The Object tab at the current frame (`keying`): the parameters as they are
/// there, edits written back as keys, temporary values or base values (like
/// the Coordinates fields), and the key buttons. Returns an undo label when a
/// key button was used.
fn object_tab_at(
    ui: &mut Ui,
    data: &mut NodeData,
    keying: Keying,
    fit: &mut bool,
    links: Option<(&Scene, NodeId)>,
    note: Option<GeneratorNote>,
) -> Option<&'static str> {
    let frame = keying.frame;
    let shown = data.kind_at(frame).into_owned();
    let mut edited = shown.clone();
    let mut keys = KeyRows::new(data, &shown, frame);
    object_tab(ui, &mut edited, &mut keys, links, note);
    *fit = keys.fit_to_parent;
    if edited != shown {
        data.set_kind_at(&edited, frame, keying.autokey);
    }
    let (param, click) = keys.clicked?;
    let param = Param::Object(param);
    Some(match click {
        KeyClick::Toggle => {
            data.toggle_key(param, frame);
            key("Set Key")
        }
        KeyClick::DeleteTrack => {
            data.delete_track(param, frame);
            key("Delete Track")
        }
    })
}

/// The key buttons of the Object tab: which of the shown object's parameters a
/// row edits (found by the row's label), their states, the buttons drawn and
/// the one clicked. Off (`default`) on other tabs.
#[derive(Debug, Default)]
struct KeyRows {
    states: Vec<(ObjectParam, KeyState)>,
    drawn: Vec<ObjectParam>,
    clicked: Option<(ObjectParam, KeyClick)>,
    /// A deformer's Fit to Parent button was clicked.
    fit_to_parent: bool,
}

impl KeyRows {
    fn new(data: &NodeData, shown: &ObjectKind, frame: f64) -> Self {
        Self {
            states: shown
                .params()
                .into_iter()
                .map(|p| (p, data.key_state(Param::Object(p), frame)))
                .collect(),
            ..Self::default()
        }
    }

    /// The key button of the row labelled `label`, after its field; nothing
    /// for rows that are not an animatable parameter.
    fn button(&mut self, ui: &mut Ui, label: &str) {
        let Some(&(param, _)) = self.states.iter().find(|(p, _)| p.label() == label) else {
            return;
        };
        self.button_of(ui, param);
    }

    /// The key button of `param` (a plugin's rows name theirs directly);
    /// nothing if the shown object cannot animate it.
    fn button_of(&mut self, ui: &mut Ui, param: ObjectParam) {
        let Some(&(param, state)) = self.states.iter().find(|&&(p, _)| p == param) else {
            return;
        };
        self.drawn.push(param);
        if let Some(click) = key_button(ui, state) {
            self.clicked = Some((param, click));
        }
    }
}

/// `links`: the document and the object shown, for rows that link another
/// object (none: such rows are left out). `note`: what its generator has to
/// say about its result.
fn object_tab(
    ui: &mut Ui,
    kind: &mut ObjectKind,
    k: &mut KeyRows,
    links: Option<(&Scene, NodeId)>,
    note: Option<GeneratorNote>,
) {
    section_heading(ui, "Object Properties");
    Grid::new("grid4d.attr.object")
        .num_columns(3)
        .spacing([6.0, 4.0])
        .show(ui, |ui| match kind {
            ObjectKind::Plugin(object) => plugin_rows(ui, k, object),
            ObjectKind::Null => {
                ui.label(
                    RichText::new(tr("A Null groups objects. Drag objects onto it in the Object Manager."))
                        .color(p().text_dim),
                );
                ui.end_row();
            }
            ObjectKind::Joint(joint) => joint_rows(ui, k, joint),
            ObjectKind::Cube { size, segments } => {
                for (axis, label) in ["Size . X", "Size . Y", "Size . Z"].into_iter().enumerate() {
                    length_row(ui, k, label, &mut size[axis]);
                }
                for (axis, label) in [key("Segments X"), key("Segments Y"), key("Segments Z")]
                    .into_iter()
                    .enumerate()
                {
                    segments_row(ui, label, &mut segments[axis], 1);
                }
            }
            ObjectKind::Sphere { radius, segments } => {
                length_row(ui, k, "Radius", radius);
                segments_row(ui, "Segments", segments, 3);
            }
            ObjectKind::Cylinder {
                radius,
                height,
                rotation_segments,
                height_segments,
            } => {
                length_row(ui, k, "Radius", radius);
                length_row(ui, k, "Height", height);
                segments_row(ui, "Height Segments", height_segments, 1);
                segments_row(ui, "Rotation Segments", rotation_segments, 3);
            }
            ObjectKind::Plane {
                width,
                depth,
                width_segments,
                depth_segments,
            } => {
                length_row(ui, k, "Width", width);
                length_row(ui, k, "Height", depth);
                segments_row(ui, "Width Segments", width_segments, 1);
                segments_row(ui, "Height Segments", depth_segments, 1);
            }
            ObjectKind::Cone {
                bottom_radius,
                top_radius,
                height,
                rotation_segments,
                height_segments,
            } => {
                length_row(ui, k, "Top Radius", top_radius);
                length_row(ui, k, "Bottom Radius", bottom_radius);
                length_row(ui, k, "Height", height);
                segments_row(ui, "Height Segments", height_segments, 1);
                segments_row(ui, "Rotation Segments", rotation_segments, 3);
            }
            ObjectKind::Torus {
                ring_radius,
                pipe_radius,
                ring_segments,
                pipe_segments,
            } => {
                length_row(ui, k, "Ring Radius", ring_radius);
                segments_row(ui, "Ring Segments", ring_segments, 3);
                length_row(ui, k, "Pipe Radius", pipe_radius);
                segments_row(ui, "Pipe Segments", pipe_segments, 3);
            }
            ObjectKind::Disc {
                inner_radius,
                outer_radius,
                rotation_segments,
                disc_segments,
            } => {
                length_row(ui, k, "Inner Radius", inner_radius);
                length_row(ui, k, "Outer Radius", outer_radius);
                segments_row(ui, "Disc Segments", disc_segments, 1);
                segments_row(ui, "Rotation Segments", rotation_segments, 3);
            }
            ObjectKind::Capsule {
                radius,
                height,
                rotation_segments,
                height_segments,
                cap_segments,
            } => {
                length_row(ui, k, "Radius", radius);
                length_row(ui, k, "Height", height);
                segments_row(ui, "Height Segments", height_segments, 1);
                segments_row(ui, "Cap Segments", cap_segments, 1);
                segments_row(ui, "Rotation Segments", rotation_segments, 3);
            }
            ObjectKind::Camera { fov_y_deg, lens } => {
                attr_label(ui, "Field of View (Vertical)", LABEL_WIDTH);
                ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    DragValue::new(fov_y_deg).speed(0.25).range(1.0..=170.0).suffix("°"),
                );
                k.button(ui, "Field of View (Vertical)");
                ui.end_row();
                lens_rows(ui, k, lens, *fov_y_deg, links);
            }
            ObjectKind::Light {
                color,
                intensity,
                light_type,
                details,
                shadow,
                linking,
                group,
            } => {
                attr_label(ui, "Color", LABEL_WIDTH);
                widgets::colour_button(ui, color);
                ui.end_row();
                attr_label(ui, "Intensity", LABEL_WIDTH);
                let mut percent = *intensity * 100.0;
                if ui
                    .add_sized(
                        [FIELD_WIDTH, 19.0],
                        DragValue::new(&mut percent)
                            .speed(1.0)
                            .range(0.0..=10_000.0)
                            .suffix(" %"),
                    )
                    .changed()
                {
                    *intensity = percent / 100.0;
                }
                k.button(ui, "Intensity");
                ui.end_row();
                attr_label(ui, "Type", LABEL_WIDTH);
                egui::ComboBox::from_id_salt("grid4d.attr.light.type")
                    .selected_text(tr(light_type.label()))
                    .show_ui(ui, |ui| {
                        for option in LightType::ALL {
                            ui.selectable_value(light_type, option, tr(option.label()));
                        }
                    });
                ui.end_row();
                attr_label(ui, "Shadow", LABEL_WIDTH);
                egui::ComboBox::from_id_salt("grid4d.attr.light.shadow")
                    .selected_text(tr(shadow.label()))
                    .show_ui(ui, |ui| {
                        for option in LightShadow::ALL {
                            ui.selectable_value(shadow, option, tr(option.label()));
                        }
                    });
                ui.end_row();
                light_details(ui, k, *light_type, details);
                if let Some((scene, owner)) = links {
                    linking_rows(ui, linking, scene, owner);
                }
                group_row(ui, group);
            }
            ObjectKind::SubdivisionSurface {
                viewport_levels,
                render_levels,
                linear_pre,
                boundary,
            } => {
                attr_label(ui, "Type", LABEL_WIDTH);
                ui.label(tr("Catmull-Clark (N-Gons)"));
                ui.end_row();
                for (label, value) in [
                    (key("Subdivision Viewport"), viewport_levels),
                    (key("Subdivision Renderer"), render_levels),
                    (key("Linear Pre-Subdivision"), linear_pre),
                ] {
                    attr_label(ui, label, LABEL_WIDTH);
                    ui.add_sized(
                        [FIELD_WIDTH, 19.0],
                        DragValue::new(value)
                            .speed(0.05)
                            .range(0..=grid4d_geom::subdivision::MAX_LEVEL),
                    );
                    ui.end_row();
                }
                attr_label(ui, "Boundary Interpolation", LABEL_WIDTH);
                egui::ComboBox::from_id_salt("grid4d.attr.sds.boundary")
                    .selected_text(match boundary {
                        grid4d_geom::subdivision::Boundary::Edge => "Edge",
                        grid4d_geom::subdivision::Boundary::EdgeAndCorner => "Edge and Corner",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(boundary, grid4d_geom::subdivision::Boundary::Edge, tr("Edge"));
                        ui.selectable_value(
                            boundary,
                            grid4d_geom::subdivision::Boundary::EdgeAndCorner,
                            tr("Edge and Corner"),
                        );
                    });
                ui.end_row();
                ui.label("");
                ui.label(RichText::new(tr("Smooths its first child (the cage)")).color(p().text_dim));
                ui.end_row();
            }
            ObjectKind::Extrude {
                extrusion,
                hierarchical,
            } => extrude_rows(ui, k, extrusion, hierarchical),
            ObjectKind::Lathe(lathe) => lathe_rows(ui, k, lathe),
            ObjectKind::Bend(bend) => bend_rows(ui, k, bend),
            ObjectKind::Ffd {
                ffd,
                lattice,
                components,
            } => ffd_rows(ui, k, ffd, lattice, components),
            ObjectKind::Twist(twist) => {
                box_rows(ui, k, &mut twist.size, &mut twist.mode);
                angle_row(ui, k, "Angle", &mut twist.angle, -36_000.0..=36_000.0);
                fit_row(ui, k, "Twists its parent's subtree");
            }
            ObjectKind::Taper(taper) => {
                box_rows(ui, k, &mut taper.size, &mut taper.mode);
                strength_row(ui, k, &mut taper.strength);
                shape_rows(ui, k, &mut taper.shape);
                fit_row(ui, k, "Tapers its parent's subtree");
            }
            ObjectKind::Bulge(bulge) => {
                box_rows(ui, k, &mut bulge.size, &mut bulge.mode);
                strength_row(ui, k, &mut bulge.strength);
                shape_rows(ui, k, &mut bulge.shape);
                fit_row(ui, k, "Bulges its parent's subtree");
            }
            ObjectKind::Wrap(wrap) => wrap_rows(ui, k, wrap),
            ObjectKind::FollowSpline { follow, spline } => {
                if let Some((scene, owner)) = links {
                    object_row(ui, "Spline", spline, scene, owner);
                }
                follow_spline_rows(ui, k, follow);
            }
            ObjectKind::Displace { displace, texture } => {
                displace_rows(ui, k, displace, texture, links.map(|(scene, _)| scene));
            }
            ObjectKind::ProjectToSurface { project, target } => {
                if let Some((scene, owner)) = links {
                    object_row(ui, "Target", target, scene, owner);
                }
                choice_row(ui, "Mode", &mut project.mode, &ProjectMode::ALL, |m| tr(m.label()));
                offset_row(ui, k, "Offset", &mut project.offset);
                percent_row(ui, k, "Strength", &mut project.strength);
                hint_row(ui, "Pulls its parent's subtree onto the target");
            }
            ObjectKind::Smooth(smooth) => {
                bounded_count_row(ui, "Iterations", &mut smooth.iterations, 1, Smooth::MAX_ITERATIONS);
                check_row(ui, "Keep Volume", &mut smooth.keep_volume);
                check_row(ui, "Keep Borders", &mut smooth.keep_borders);
                percent_row(ui, k, "Strength", &mut smooth.strength);
                hint_row(ui, "Smooths its parent's subtree");
            }
            ObjectKind::Explode(explode) => explode_rows(ui, k, explode),
            ObjectKind::Skin(skin) => {
                choice_row(ui, "Method", &mut skin.method, &Method::ALL, |m| {
                    tr(match m {
                        Method::Linear => key("Linear"),
                        Method::Volume => key("Volume"),
                    })
                });
                hint_row(
                    ui,
                    match skin.method {
                        Method::Linear => key("Mixes where the joints put a point: as in games and glTF"),
                        Method::Volume => key("Mixes how the joints turn: a twisted arm stays round"),
                    },
                );
                hint_row(
                    ui,
                    "Bends the meshes with a Weights tag in its parent's subtree (Character › Bind to Joints…)",
                );
            }
            ObjectKind::PointOffsets(settings) => {
                strength_row(ui, k, &mut settings.strength);
                let moved = settings.offsets.iter().filter(|o| **o != glam::Vec3::ZERO).count();
                attr_label(ui, "Moved Points", LABEL_WIDTH);
                ui.label(trf("{0} of {1}", &[&moved, &settings.offsets.len()]));
                ui.end_row();
                ui.label("");
                if ui
                    .add_enabled(moved > 0, Button::new(tr("Reset Offsets")))
                    .on_hover_text(tr("Every point back to where the deformers before it put it"))
                    .clicked()
                {
                    settings.offsets = std::sync::Arc::from([]);
                }
                ui.end_row();
                hint_row(
                    ui,
                    "Put it under a polygon object, after its other deformers; in Points mode, moving the object's points then writes them here",
                );
            }
            ObjectKind::Sweep(sweep) => sweep_rows(ui, k, sweep),
            ObjectKind::Loft(loft) => loft_rows(ui, loft),
            ObjectKind::Boolean(boolean) => boolean_rows(ui, boolean, note),
            ObjectKind::Symmetry(symmetry) => symmetry_rows(ui, symmetry),
            ObjectKind::Join(join) => join_rows(ui, join),
            ObjectKind::SplineBoolean(settings) => spline_boolean_rows(ui, settings),
            ObjectKind::Reduce(reduce) => reduce_rows(ui, k, reduce),
            ObjectKind::Instance { reference } => {
                if let Some((scene, owner)) = links {
                    object_row(ui, "Reference Object", reference, scene, owner);
                }
                ui.label("");
                ui.label(RichText::new(tr("Shows its reference object again, without a copy")).color(p().text_dim));
                ui.end_row();
            }
            ObjectKind::Cloner {
                cloner,
                object,
                effectors,
            } => {
                cloner_rows(ui, k, cloner, object, links, key("Clones repeat its children"));
                if let Some((scene, _)) = links {
                    effector_list_rows(ui, effectors, scene);
                }
            }
            ObjectKind::Matrix {
                cloner,
                object,
                effectors,
                show,
                size,
            } => {
                cloner_rows(
                    ui,
                    k,
                    cloner,
                    object,
                    links,
                    key("Placements without shapes: link it from a Cloner's Object mode or a Copy From effector"),
                );
                choice_row(ui, "Show", show, &grid4d_scene::MatrixShow::ALL, |s| tr(s.label()));
                plain_length_row(ui, "Size", size, 0.0);
                if let Some((scene, _)) = links {
                    effector_list_rows(ui, effectors, scene);
                }
            }
            ObjectKind::Trails(trails) => {
                if let Some((scene, _)) = links {
                    traced_rows(ui, &mut trails.objects, scene);
                }
                trails_rows(ui, trails);
            }
            ObjectKind::Fracture {
                fracture,
                source,
                inner,
                effectors,
            } => {
                fracture_rows(ui, fracture, source, inner, links);
                if let Some((scene, _)) = links {
                    effector_list_rows(ui, effectors, scene);
                }
            }
            ObjectKind::TextClones { clones, effectors } => {
                text_rows(ui, k, &mut clones.text);
                choice_row(ui, "Clones", &mut clones.pieces, &grid4d_scene::TextPieces::ALL, |p| {
                    tr(p.label())
                });
                extrusion_rows(ui, k, &mut clones.extrusion);
                if let Some((scene, _)) = links {
                    effector_list_rows(ui, effectors, scene);
                }
                hint_row(ui, "Each letter, word or line is a clone that its effectors move");
            }
            ObjectKind::PlainEffector { effector, .. } => effector_rows(ui, k, effector, (false, true)),
            ObjectKind::RandomEffector { effector, .. } => effector_rows(ui, k, effector, (true, true)),
            ObjectKind::Effector { effector, effect, .. } => {
                effect_rows(ui, effect, links);
                effector_rows(ui, k, effector, (false, effect_moves(effect)));
            }
            ObjectKind::Field { field, texture } => {
                if let (FieldKind::Picture(_), Some((scene, _))) = (&field.kind, links) {
                    texture_row(
                        ui,
                        texture,
                        scene,
                        "Its brightness is the value; add one in the Texture Manager",
                    );
                }
                field_rows(ui, k, field, true);
                hint_row(ui, "Add it to an effector's or a deformer's Fields");
            }
            ObjectKind::SplinePrimitive(primitive) => spline_rows(ui, k, primitive),
            ObjectKind::Text(text) => text_rows(ui, k, text),
            ObjectKind::Sky(sky) => {
                unused_surround_note(ui, links);
                sky_rows(ui, k, sky);
                group_row(ui, &mut sky.group);
            }
            ObjectKind::Environment(environment) => {
                unused_surround_note(ui, links);
                environment_rows(ui, k, environment, links.map(|(scene, _)| scene));
                group_row(ui, &mut environment.group);
            }
            ObjectKind::Spline {
                spline, interpolation, ..
            } => editable_spline_rows(ui, spline, interpolation),
            ObjectKind::Polygon { mesh, .. } => {
                // The geometry is edited in the viewport (Points / Edges / Polygons).
                let mesh = mesh.mesh();
                for (label, count) in [("Points", mesh.point_count()), ("Polygons", mesh.face_count())] {
                    attr_label(ui, label, LABEL_WIDTH);
                    ui.label(count.to_string());
                    ui.end_row();
                }
            }
        });
}

/// The active tool's options (editor state: no undo, not saved).
fn tool_ui(ui: &mut Ui, doc: &Document, editor: &mut EditorState) {
    let k = &mut KeyRows::default();
    let tool = editor.tool;
    ui.label(
        RichText::new(trf("{0} [Tool]", &[&tr(tool.label())]))
            .strong()
            .color(p().text_strong),
    );
    section_heading(ui, "Options");
    let mut paints = editor.paints(doc);
    let target = if tool == Tool::Paint {
        let before = paints;
        ui.horizontal(|ui| {
            for kind in PaintKind::ALL {
                ui.selectable_value(&mut paints, kind, tr(kind.label()));
            }
        });
        if paints != before {
            editor.tag_selection = None;
            editor.paint_kind = paints;
        }
        crate::painting::Target::find(doc, editor)
    } else {
        None
    };
    if tool == Tool::Paint && paints == PaintKind::Joints {
        ui.add_space(4.0);
        if let (Some(owner), Some((weights, chosen))) =
            (editor.selection.active(), target.as_ref().and_then(|t| t.joints()))
        {
            joint_list(ui, owner, weights, &doc.scene, Some(chosen), &mut editor.commands);
        } else {
            ui.label(RichText::new(tr("Select a mesh that is bound to joints")).color(p().text_dim));
        }
        ui.add_space(4.0);
    }
    let s = &mut editor.selection_settings;
    Grid::new("grid4d.attr.tool")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| match tool {
            Tool::LiveSelection => {
                attr_label(ui, "Radius", LABEL_WIDTH);
                ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    DragValue::new(&mut s.radius)
                        .speed(0.5)
                        .range(1.0..=1000.0)
                        .suffix(" px"),
                )
                .on_hover_text(tr("Middle-drag in the viewport changes it too"));
                ui.end_row();
                check_row(ui, "Only Select Visible Elements", &mut s.live_visible_only);
                check_row(ui, "Tolerant Selection", &mut s.live_tolerant);
            }
            Tool::RectangleSelection => {
                check_row(ui, "Only Select Visible Elements", &mut s.rectangle_visible_only);
                check_row(ui, "Tolerant Selection", &mut s.rectangle_tolerant);
            }
            Tool::LoopSelection => walk_rows(ui, &mut s.loop_options),
            Tool::RingSelection => walk_rows(ui, &mut s.ring_options),
            Tool::Move => {
                check_row(ui, "Tweak Mode", &mut editor.transform_settings.tweak);
                ui.label("");
                // Wrapped: a long label in a grid would widen the whole panel.
                ui.add(
                    egui::Label::new(
                        RichText::new(tr(
                            "With nothing selected, drag a point, edge or polygon to move just it",
                        ))
                        .color(p().text_dim),
                    )
                    .wrap(),
                );
                ui.end_row();
            }
            // Their options are soft selection's (below).
            Tool::Scale | Tool::Rotate => {}
            Tool::Extrude => {
                let m = &mut editor.modeling_settings;
                offset_row(ui, k, "Offset", &mut m.extrude.offset);
                count_row(ui, "Subdivision", &mut m.extrude.subdivision, 0);
                check_row(ui, "Create N-gons", &mut m.extrude.create_ngons);
                check_row(ui, "Create Caps", &mut m.extrude.create_caps);
                check_row(ui, "Preserve Groups", &mut m.extrude.preserve_groups);
                angle_row(ui, k, "Maximum Angle", &mut m.extrude.max_angle, 0.0..=180.0);
                angle_row(ui, k, "Rotation (Edges)", &mut m.edge_rotation, -180.0..=180.0);
            }
            Tool::Inset => {
                let m = &mut editor.modeling_settings;
                offset_row(ui, k, "Offset", &mut m.inset.offset);
                count_row(ui, "Subdivision", &mut m.inset.subdivision, 1);
                check_row(ui, "Create N-gons", &mut m.inset.create_ngons);
                check_row(ui, "Preserve Groups", &mut m.inset.preserve_groups);
                angle_row(ui, k, "Maximum Angle", &mut m.inset.max_angle, 0.0..=180.0);
            }
            Tool::LoopCut => {
                let m = &mut editor.modeling_settings.loop_cut;
                attr_label(ui, "Offset", LABEL_WIDTH);
                let mut percent = m.offset * 100.0;
                if ui
                    .add_sized(
                        [FIELD_WIDTH, 19.0],
                        DragValue::new(&mut percent).speed(0.5).range(1.0..=99.0).suffix(" %"),
                    )
                    .on_hover_text(tr("A click sets it from where the cursor is on the edge"))
                    .changed()
                {
                    m.offset = percent / 100.0;
                }
                ui.end_row();
                count_row(ui, "Number of Cuts", &mut m.cuts, 1);
                check_row(ui, "Select Cuts", &mut m.select_cuts);
            }
            Tool::Bevel => {
                let m = &mut editor.modeling_settings.bevel;
                offset_row(ui, k, "Offset", &mut m.offset);
                count_row(ui, "Subdivision", &mut m.subdivision, 0);
                attr_label(ui, "Depth", LABEL_WIDTH);
                let mut percent = m.depth * 100.0;
                if ui
                    .add_sized(
                        [FIELD_WIDTH, 19.0],
                        DragValue::new(&mut percent)
                            .speed(1.0)
                            .range(-100.0..=100.0)
                            .suffix(" %"),
                    )
                    .changed()
                {
                    m.depth = percent / 100.0;
                }
                ui.end_row();
                check_row(ui, "Limit", &mut m.limit);
                bevel_profile_rows(ui, m);
            }
            Tool::Bridge => {
                let m = &mut editor.modeling_settings.bridge;
                count_row(ui, "Subdivision", &mut m.subdivision, 0);
                attr_label(ui, "Spin Steps", LABEL_WIDTH);
                ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    DragValue::new(&mut m.spin).speed(0.05).range(-64..=64),
                );
                ui.end_row();
                check_row(ui, "Delete Original Polygons", &mut m.delete_originals);
            }
            Tool::Weld => {
                ui.label(RichText::new(tr("No options")).color(p().text_dim));
                ui.end_row();
            }
            Tool::Pen => {
                attr_label(ui, "Type", LABEL_WIDTH);
                let kind = &mut editor.pen.kind;
                egui::ComboBox::from_id_salt("grid4d.attr.pen.type")
                    .selected_text(tr(kind.label()))
                    .show_ui(ui, |ui| {
                        for option in SplineType::ALL {
                            ui.selectable_value(kind, option, tr(option.label()));
                        }
                    })
                    .response
                    .on_hover_text(tr("The type of a new spline; points added to a spline keep its type"));
                ui.end_row();
            }
            Tool::Slide => {
                let m = &mut editor.modeling_settings.slide;
                attr_label(ui, "Offset", LABEL_WIDTH);
                let limit = if m.clamp { 100.0 } else { 1000.0 };
                let mut percent = m.offset * 100.0;
                if ui
                    .add_sized(
                        [FIELD_WIDTH, 19.0],
                        DragValue::new(&mut percent)
                            .speed(0.5)
                            .range(-limit..=limit)
                            .suffix(" %"),
                    )
                    .on_hover_text(tr("A drag in the viewport sets it"))
                    .changed()
                {
                    m.offset = percent / 100.0;
                }
                ui.end_row();
                check_row(ui, "Clamp", &mut m.clamp);
                check_row(ui, "Keep Curvature", &mut m.keep_curvature);
                check_row(ui, "Duplicate", &mut m.duplicate);
            }
            Tool::PlaneCut => {
                let m = &mut editor.modeling_settings.plane_cut;
                plane_row(ui, "grid4d.attr.plane_cut.plane", &mut m.plane);
                attr_label(ui, "Offset", LABEL_WIDTH);
                ui.add_sized([FIELD_WIDTH, 19.0], widgets::length(ui, &mut m.offset).speed(0.5))
                    .on_hover_text(tr("A drag in the viewport sets it"));
                ui.end_row();
                count_row(ui, "Cuts", &mut m.cuts, 1);
                attr_label(ui, "Spacing", LABEL_WIDTH);
                ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    widgets::length(ui, &mut m.spacing).speed(0.5).range(0.0..=100_000.0),
                );
                ui.end_row();
                check_row(ui, "Selected Only", &mut m.selected_only);
                check_row(ui, "Split", &mut m.split);
            }
            Tool::Joint => {
                let m = &mut editor.joint_settings;
                check_row(ui, "Place in the Middle", &mut m.middle);
                check_row(ui, "Align", &mut m.align);
                check_row(ui, "Move Children", &mut m.move_children);
            }
            Tool::PolygonPen => {
                attr_label(ui, "Snap Distance", LABEL_WIDTH);
                ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    DragValue::new(&mut editor.modeling_settings.pen_snap)
                        .speed(0.5)
                        .range(1.0..=100.0)
                        .suffix(" px"),
                );
                ui.end_row();
            }
            Tool::ExtrudeAlongSpline => {
                let owner = editor.selection.active().unwrap_or_default();
                let m = &mut editor.modeling_settings;
                object_row(ui, "Spline", &mut m.along_spline, &doc.scene, owner);
                big_count_row(
                    ui,
                    "Steps",
                    &mut m.along.steps,
                    1,
                    grid4d_geom::ops::AlongSpline::MAX_STEPS,
                );
                angle_row(ui, k, "Twist", &mut m.along.twist, -36_000.0..=36_000.0);
                scale_percent_row(ui, "End Scale", &mut m.along.end_scale);
                check_row(ui, "Follow Path", &mut m.along.follow);
            }
            Tool::Mirror => {
                let m = &mut editor.modeling_settings.mirror;
                plane_row(ui, "grid4d.attr.mirror.plane", &mut m.plane);
                check_row(ui, "Duplicate", &mut m.duplicate);
                check_row(ui, "Weld", &mut m.weld);
                attr_label(ui, "Tolerance", LABEL_WIDTH);
                ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    widgets::length(ui, &mut m.tolerance)
                        .speed(0.01)
                        .range(0.0..=100.0)
                        .max_decimals(3),
                );
                ui.end_row();
            }
            Tool::Sculpt | Tool::Paint => {
                use grid4d_geom::{sculpt::Brush, soft::Falloff};
                let mut selected = editor.sculpt.brush;
                if editor.tool == Tool::Paint {
                    use grid4d_geom::sculpt::WeightMode;
                    if paints == PaintKind::Joints {
                        choice_row(ui, "Show", &mut editor.joint_paint.show_all, &[false, true], |all| {
                            if all { tr("All Joints") } else { tr("This Joint") }
                        });
                        choice_row(ui, "Mode", &mut editor.weight.mode, &WeightMode::ALL, |v| tr(v.label()));
                        fraction_row(ui, "Weight", &mut editor.weight.weight);
                    } else if paints == PaintKind::Map {
                        attr_label(ui, "Vertex Map", LABEL_WIDTH);
                        ui.label(target.as_ref().map_or_else(
                            || tr("Field maps are read only. Select a stored map or add one."),
                            crate::painting::Target::name,
                        ));
                        ui.end_row();
                        if target.is_none()
                            && editor.selection.active().is_some_and(|id| {
                                !doc.scene.is_locked(id)
                                    && doc
                                        .scene
                                        .get(id)
                                        .is_some_and(|n| matches!(n.data.kind, ObjectKind::Polygon { .. }))
                            })
                        {
                            ui.label("");
                            if ui.button(tr("Add Stored Map")).clicked() {
                                editor
                                    .commands
                                    .push(EditorCommand::AddTag(TagKind::VertexMap.default_tag()));
                            }
                            ui.end_row();
                        }
                        choice_row(ui, "Mode", &mut editor.weight.mode, &WeightMode::ALL, |v| tr(v.label()));
                        fraction_row(ui, "Weight", &mut editor.weight.weight);
                    } else {
                        use grid4d_geom::sculpt::PaintMode;
                        attr_label(ui, "Vertex Colour", LABEL_WIDTH);
                        ui.label(target.as_ref().map_or_else(
                            || tr("Select a polygon object and a Vertex Colour tag"),
                            crate::painting::Target::name,
                        ));
                        ui.end_row();
                        choice_row(ui, "Mode", &mut editor.paint.mode, &PaintMode::ALL, |v| tr(v.label()));
                        attr_label(ui, "Colour", LABEL_WIDTH);
                        let [r, g, b, a] = editor.paint.rgba;
                        let mut rgb = [r, g, b];
                        if widgets::colour_button(ui, &mut rgb).changed() {
                            editor.paint.rgba = [rgb[0], rgb[1], rgb[2], a];
                        }
                        ui.end_row();
                        fraction_row(ui, "Alpha", &mut editor.paint.rgba[3]);
                    }
                    ui.label("");
                    if ui
                        .add_enabled(target.is_some(), Button::new(tr("Fill")))
                        .on_hover_text(tr("The selected points at once, or all when none is selected"))
                        .clicked()
                    {
                        editor.commands.push(match paints {
                            PaintKind::Colour => EditorCommand::FillVertexColours,
                            PaintKind::Map => EditorCommand::FillVertexWeights,
                            PaintKind::Joints => EditorCommand::FillJointWeights,
                        });
                    }
                    ui.end_row();
                } else {
                    choice_row(ui, "Brush", &mut selected, &Brush::ALL, |v| tr(v.label()));
                }
                if selected != editor.sculpt.brush {
                    editor.brushes.select(&mut editor.sculpt, selected);
                }
                let settings = &mut editor.sculpt;
                check_row(ui, "World Units", &mut settings.world_units);
                attr_label(ui, "Radius", LABEL_WIDTH);
                let field = ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    DragValue::new(&mut settings.radius)
                        .speed(0.5)
                        .range(0.01..=10000.)
                        .suffix(if settings.world_units { " cm" } else { " px" }),
                );
                name_field(ui, &field, "Radius");
                ui.end_row();
                fraction_row(ui, "Strength", &mut settings.strength);
                fraction_row(ui, "Spacing", &mut settings.spacing);
                settings.spacing = settings.spacing.max(0.01);
                let mut custom = settings.curve.is_some();
                check_row(ui, "Custom Falloff", &mut custom);
                if custom {
                    let [a, b, c] = settings
                        .curve
                        .get_or_insert_with(|| [0.25, 0.5, 0.75].map(|t| settings.falloff.weight(t)));
                    fraction_row(ui, "At 25%", a);
                    fraction_row(ui, "At 50%", b);
                    fraction_row(ui, "At 75%", c);
                    *b = b.min(*a);
                    *c = c.min(*b);
                } else {
                    settings.curve = None;
                    choice_row(ui, "Falloff", &mut settings.falloff, &Falloff::ALL, |v| tr(v.label()));
                }
                for (i, label) in [key("Mirror X"), key("Mirror Y"), key("Mirror Z")]
                    .into_iter()
                    .enumerate()
                {
                    check_row(ui, label, &mut editor.brushes.mirror[i]);
                }
                check_row(ui, "Front faces only", &mut editor.brushes.front_only);
                check_row(ui, "Lazy Stroke", &mut settings.lazy);
                check_row(ui, "Accumulate", &mut settings.accumulate);
                attr_label(ui, "Stamp", LABEL_WIDTH);
                let textures = doc.scene.textures();
                let mut chosen = editor.brushes.stamp(selected).cloned();
                ui.horizontal(|ui| {
                    let shown = chosen.as_ref().map_or_else(|| tr("None"), |s| s.name.as_str());
                    egui::ComboBox::from_id_salt("sculpt.stamp")
                        .selected_text(shown)
                        .width(FIELD_WIDTH)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut chosen, None, tr("None"));
                            for (id, tex) in textures.iter() {
                                if ui
                                    .selectable_label(
                                        chosen.as_ref().and_then(|k| k.find(textures)) == Some(id),
                                        &tex.name,
                                    )
                                    .clicked()
                                {
                                    chosen = crate::brushes::StampKey::of(textures, id);
                                }
                            }
                        });
                    if ui.small_button(tr("Add…")).clicked() {
                        editor.commands.push(EditorCommand::AddTextures);
                    }
                });
                ui.end_row();
                if let Some(key) = &chosen
                    && !key.find(textures).is_some_and(|id| {
                        textures.get(id).is_some_and(|texture| {
                            matches!(
                                editor.textures.status(id, texture),
                                crate::textures::Status::Ready { .. }
                            )
                        })
                    })
                {
                    ui.label("");
                    ui.colored_label(p().warning, tr("Stamp unavailable"));
                    ui.end_row();
                }
                editor.brushes.set_stamp(selected, chosen);
                check_row(ui, "Pressure Strength", &mut settings.pressure_strength);
                check_row(ui, "Pressure Radius", &mut settings.pressure_radius);
            }
            Tool::Crease => {
                let m = &mut editor.modeling_settings;
                attr_label(ui, "Crease", LABEL_WIDTH);
                let mut percent = m.crease * 100.0;
                if ui
                    .add_sized(
                        [FIELD_WIDTH, 19.0],
                        DragValue::new(&mut percent).speed(0.5).range(0.0..=100.0).suffix(" %"),
                    )
                    .on_hover_text(tr("A drag in the viewport sets it"))
                    .changed()
                {
                    m.crease = percent / 100.0;
                }
                ui.end_row();
            }
            Tool::Array => {
                let m = &mut editor.modeling_settings.array;
                big_count_row(ui, "Copies", &mut m.copies, 1, grid4d_geom::ops::Array::MAX_COPIES);
                for (axis, label) in ["Offset . X", "Offset . Y", "Offset . Z"].into_iter().enumerate() {
                    attr_label(ui, label, LABEL_WIDTH);
                    ui.add_sized([FIELD_WIDTH, 19.0], widgets::length(ui, &mut m.offset[axis]).speed(0.5));
                    ui.end_row();
                }
                for (axis, label) in [(1, "Rotation . H"), (0, "Rotation . P"), (2, "Rotation . B")] {
                    angle_row(ui, k, label, &mut m.rotation[axis], -36_000.0..=36_000.0);
                }
                scale_percent_row(ui, "Scale", &mut m.scale);
                check_row(ui, "Weld", &mut m.weld);
            }
            Tool::LineCut => {
                let m = &mut editor.modeling_settings.line_cut;
                check_row(ui, "Visible Only", &mut m.visible_only);
                check_row(ui, "Infinite Cut", &mut m.infinite);
                check_row(ui, "Connect Cut Edges", &mut m.connect);
                check_row(ui, "Select Cuts", &mut m.select_cuts);
            }
        });
    if tool.has_gizmo() {
        soft_section(ui, &mut editor.transform_settings.soft);
    }
    if tool == Tool::Move {
        snap_section(ui, &mut editor.snap);
    }
    if tool == Tool::Bridge {
        ui.add_space(6.0);
        let target = crate::commands::component_target(doc, editor)
            .is_some_and(|(_, c)| matches!(c, grid4d_geom::Component::Polygon | grid4d_geom::Component::Edge));
        if ui
            .add_enabled(target, Button::new(tr("Apply")))
            .on_hover_text(tr("Bridge the two selected polygons or border edges"))
            .on_disabled_hover_text(tr(tool.hint()))
            .clicked()
        {
            editor.commands.push(EditorCommand::BridgeSelected);
        }
        ui.label(RichText::new(tr("Or drag from one polygon or border edge to another")).color(p().text_dim));
    }
    if tool == Tool::Weld {
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr(
                "Click one of the selected points to weld onto it, anywhere else for their centre",
            ))
            .color(p().text_dim),
        );
    }
    if tool.is_cut_tool() {
        ui.add_space(6.0);
        let how = match tool {
            Tool::LoopCut => key("Hover an edge to see the loop, click to cut it"),
            _ => key("Drag a line across the object; release cuts, Esc cancels"),
        };
        ui.label(RichText::new(how).color(p().text_dim));
    }
    if tool.is_mesh_tool() {
        ui.add_space(6.0);
        let target = crate::commands::component_target(doc, editor)
            .is_some_and(|(_, component)| crate::modeling::works_in(tool, component));
        if ui
            .add_enabled(target, Button::new(tr("Apply")))
            .on_hover_text(tr(
                "Run the tool once with these options on the selection (or on everything)",
            ))
            .on_disabled_hover_text(tr(tool.hint()))
            .clicked()
        {
            editor.commands.push(EditorCommand::ApplyMeshTool);
        }
        ui.label(
            RichText::new(tr("Or drag left/right in the viewport: every drag is a new operation")).color(p().text_dim),
        );
    }
}

/// A modelling tool's plane (object or world axis plane).
fn plane_row(ui: &mut Ui, id: &str, plane: &mut crate::ToolPlane) {
    attr_label(ui, "Plane", LABEL_WIDTH);
    let combo = egui::ComboBox::from_id_salt(id)
        .selected_text(tr(plane.label()))
        .show_ui(ui, |ui| {
            for option in crate::ToolPlane::ALL {
                ui.selectable_value(plane, option, tr(option.label()));
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_label(tr("Plane")));
    ui.end_row();
}

/// A whole number from `min` to `max`.
fn big_count_row(ui: &mut Ui, label: &str, value: &mut u32, min: u32, max: u32) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(value).speed(0.2).range(min..=max));
    ui.end_row();
}

/// A factor shown in percent (0 – 1000 %).
fn scale_percent_row(ui: &mut Ui, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    if ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut percent).speed(0.5).range(0.0..=1000.0).suffix(" %"),
        )
        .changed()
    {
        *value = percent / 100.0;
    }
    ui.end_row();
}

/// Bevel's profile (Round or Custom, its points and presets) and mitres.
fn bevel_profile_rows(ui: &mut Ui, m: &mut grid4d_geom::ops::BevelOptions) {
    use grid4d_geom::ops::{BevelProfile, BevelShape, Mitres, ProfilePreset};
    attr_label(ui, "Profile", LABEL_WIDTH);
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.bevel.shape")
        .selected_text(tr(m.shape.label()))
        .show_ui(ui, |ui| {
            for shape in BevelShape::ALL {
                ui.selectable_value(&mut m.shape, shape, tr(shape.label()));
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_label(tr("Profile")));
    ui.end_row();
    if m.shape == BevelShape::Custom {
        attr_label(ui, "Preset", LABEL_WIDTH);
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("grid4d.attr.bevel.preset")
            .selected_text(tr("Choose…"))
            .show_ui(ui, |ui| {
                for preset in ProfilePreset::ALL {
                    if ui.selectable_label(false, tr(preset.label())).clicked() {
                        picked = Some(preset);
                    }
                }
            })
            .response;
        ui.ctx()
            .accesskit_node_builder(combo.id, |node| node.set_label(tr("Preset")));
        ui.end_row();
        if let Some(preset) = picked {
            m.profile = BevelProfile::preset(preset);
        }
        // The points, from the first face's side (1, 0) to the second's (0, 1).
        let mut points = m.profile.points().to_vec();
        let mut changed = false;
        let mut remove = None;
        let count = points.len();
        for (i, point) in points.iter_mut().enumerate() {
            attr_label(ui, &trf("Point {0}", &[&(i + 1).to_string()]), LABEL_WIDTH);
            ui.horizontal(|ui| {
                for value in [&mut point.x, &mut point.y] {
                    let field = ui.add_sized([46.0, 19.0], DragValue::new(value).speed(0.01).range(-1.0..=2.0));
                    changed |= field.changed();
                }
                if count > 2 && ui.small_button("×").on_hover_text(tr("Remove this point")).clicked() {
                    remove = Some(i);
                }
            });
            ui.end_row();
        }
        if let Some(i) = remove {
            points.remove(i);
            changed = true;
        }
        ui.label("");
        if points.len() < BevelProfile::MAX && ui.button(tr("Add Point")).clicked() {
            // Halfway between the last two.
            let n = points.len();
            points.insert(n - 1, (points[n - 2] + points[n - 1]) * 0.5);
            changed = true;
        }
        ui.end_row();
        if changed {
            m.profile = BevelProfile::new(&points);
        }
    }
    attr_label(ui, "Mitres", LABEL_WIDTH);
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.bevel.mitres")
        .selected_text(tr(m.mitres.label()))
        .show_ui(ui, |ui| {
            for mitres in Mitres::ALL {
                ui.selectable_value(&mut m.mitres, mitres, tr(mitres.label()));
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_label(tr("Mitres")));
    ui.end_row();
}

/// Soft selection (`docs/reference/modeling-soft-selection.md`): shown with
/// the transform tools, used in component modes.
fn soft_section(ui: &mut Ui, soft: &mut SoftSelection) {
    section_heading(ui, "Soft Selection");
    Grid::new("grid4d.attr.soft")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            check_row(ui, "Soft Selection", &mut soft.enabled);
            attr_label(ui, "Radius", LABEL_WIDTH);
            ui.add_enabled_ui(soft.enabled, |ui| {
                ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    widgets::length(ui, &mut soft.radius)
                        .speed(0.5)
                        .range(SoftSelection::MIN_RADIUS..=100_000.0),
                );
            });
            ui.end_row();
            attr_label(ui, "Falloff", LABEL_WIDTH);
            let combo = ui
                .add_enabled_ui(soft.enabled, |ui| {
                    egui::ComboBox::from_id_salt("grid4d.attr.soft.falloff")
                        .selected_text(tr(soft.falloff.label()))
                        .show_ui(ui, |ui| {
                            for falloff in SoftFalloff::ALL {
                                ui.selectable_value(&mut soft.falloff, falloff, tr(falloff.label()));
                            }
                        })
                        .response
                })
                .inner;
            ui.ctx()
                .accesskit_node_builder(combo.id, |node| node.set_label(tr("Falloff")));
            ui.end_row();
            attr_label(ui, "Distance", LABEL_WIDTH);
            let combo = ui
                .add_enabled_ui(soft.enabled, |ui| {
                    egui::ComboBox::from_id_salt("grid4d.attr.soft.distance")
                        .selected_text(tr(soft.distance.label()))
                        .show_ui(ui, |ui| {
                            for distance in SoftDistance::ALL {
                                ui.selectable_value(&mut soft.distance, distance, tr(distance.label()));
                            }
                        })
                        .response
                })
                .inner;
            ui.ctx()
                .accesskit_node_builder(combo.id, |node| node.set_label(tr("Distance")));
            ui.end_row();
            ui.label("");
            ui.add(
                egui::Label::new(
                    RichText::new(tr(
                        "In component modes, the points around the selection follow it less the farther they are",
                    ))
                    .color(p().text_dim),
                )
                .wrap(),
            );
            ui.end_row();
        });
}

/// A tag's settings (Attribute Manager, Mode ▸ Tags); `owner` is the tagged object.
fn tag_ui(ui: &mut Ui, tag: &mut Tag, scene: &Scene, owner: NodeId) {
    let k = &mut KeyRows::default();
    section_heading(ui, "Tag Properties");
    Grid::new("grid4d.attr.tag")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| match tag {
            Tag::Phong {
                angle_limit,
                angle,
                weighted,
            } => {
                check_row(ui, "Angle Limit", angle_limit);
                if *angle_limit {
                    angle_row(ui, k, "Phong Angle", angle, 0.0..=180.0);
                } else {
                    attr_label(ui, "Phong Angle", LABEL_WIDTH);
                    ui.label(RichText::new(tr("no limit (180°)")).color(p().text_dim));
                    ui.end_row();
                }
                check_row(ui, "Weighted Normals", weighted);
            }
            Tag::Protection {
                position,
                scale,
                rotation,
            } => {
                check_row(ui, "Position", position);
                check_row(ui, "Scale", scale);
                check_row(ui, "Rotation", rotation);
            }
            Tag::Target { target, up, pitch } => {
                object_row(ui, "Target Object", target, scene, owner);
                object_row(ui, "Up Vector", up, scene, owner);
                check_row(ui, "Pitch", pitch);
            }
            // A page of its own ([`along_path_page`]).
            Tag::AlongPath(_) => {}
            // Its joints are listed below ([`weights_page`]).
            Tag::Weights(weights) => {
                attr_label(ui, "Joints", LABEL_WIDTH);
                ui.label(crate::binding::summary(scene, weights));
                ui.end_row();
            }
            Tag::Material(tag) => material_tag_rows(ui, k, tag, scene, owner),
            Tag::Dynamics(body) => body_rows(ui, body),
            Tag::VertexColour(layer) => {
                attr_label(ui, "Name", LABEL_WIDTH);
                ui.text_edit_singleline(&mut layer.name);
                ui.end_row();
            }
            Tag::VertexMap(map) => vertex_map_rows(ui, map),
            Tag::Sculpt(sculpt) => sculpt_rows(ui, sculpt),
            Tag::CloneSelection(selection) => clone_selection_rows(ui, selection),
        });
    // A map made by fields: its list.
    if let Tag::VertexMap(grid4d_scene::VertexMap {
        source: grid4d_scene::MapSource::Fields(list),
        ..
    }) = tag
    {
        section_heading(ui, "Fields");
        let selected_id = ui.make_persistent_id(("grid4d.attr.map.selected", owner));
        let mut selected: usize = ui.data(|d| d.get_temp(selected_id)).unwrap_or(usize::MAX);
        field_list_rows(ui, list, scene, (&mut KeyRows::default(), &mut selected), None);
        ui.data_mut(|d| d.insert_temp(selected_id, selected));
    }
    let hint = match tag {
        Tag::Phong { .. } => key("Edges sharper than the angle stay hard; with Angle Limit off everything is smooth"),
        Tag::Protection { .. } => key("Protected channels cannot be changed with the gizmo or the Coordinates fields"),
        Tag::Target { .. } => {
            key("The object turns its forward axis (−Z) towards the target; Pitch off keeps it level")
        }
        Tag::AlongPath(_) => return,
        Tag::Weights(_) => key(
            "What each joint moves. A Skin on the mesh or above it bends it; without weights a point stays with its object",
        ),
        Tag::VertexColour(_) => {
            key("Use Paint to edit the point colours. Enter this name in the material's Vertex Colour field.")
        }
        Tag::VertexMap(_) => key(
            "A weight per point: deformers with a Vertex Map layer of this name act only as much as it says (Mesh › Vertex Map for its commands)",
        ),
        Tag::Sculpt(_) => key(
            "The Sculpt tool works at the Edit level on the active layer; the viewport shows the View level, renders and exports the Render level. The base mesh's faces are locked while the tag is there.",
        ),
        Tag::CloneSelection(_) => key(
            "A set of the Cloner's clones: while the tag is selected, clicks and Rectangle Selection pick clones (Shift adds, Ctrl removes); effectors with a Clone Selection layer of this name act only on them",
        ),
        Tag::Material(_) => key(
            "The object and its children without a Material tag of their own show this material; later Material tags lie over earlier ones. Drag a material onto an object to assign it (Shift: as a new layer)",
        ),
        Tag::Dynamics(body) => match body.motion {
            Motion::Dynamic => key("A rigid body: it falls, collides and bounces from the start frame on"),
            Motion::Collider => key("A collider: rigid bodies hit it; it moves only by its own animation"),
        },
    };
    ui.add_space(4.0);
    ui.label(RichText::new(tr(hint)).color(p().text_dim));
}

/// The joints of a Weights tag — each with its colour, how many points it moves
/// and its lock. A click chooses the one to paint.
fn joint_list(
    ui: &mut Ui,
    owner: NodeId,
    weights: &Weights,
    scene: &Scene,
    chosen: Option<usize>,
    commands: &mut CommandQueue,
) {
    let influences = weights.influences();
    ScrollArea::vertical()
        .id_salt(("grid4d.attr.weights", owner))
        .max_height(220.0)
        .show_rows(ui, 18.0, influences.len(), |ui, rows| {
            for i in rows {
                let influence = &influences[i];
                ui.horizontal(|ui| {
                    ui.set_height(18.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 12.0), Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, crate::theme::joint_color(i));
                    let joint = influence.object.and_then(|id| Some((id, scene.get(id)?)));
                    let name = joint.map_or_else(|| tr("(missing)"), |(_, node)| node.data.name.as_str());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, lock) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                        lock.widget_info(|| {
                            let text = trf("Lock {0}", &[&name]);
                            egui::WidgetInfo::selected(egui::Role::CheckBox, true, influence.locked, text)
                        });
                        let color = if influence.locked || lock.hovered() {
                            p().text_strong
                        } else {
                            p().text_dim.gamma_multiply(0.4)
                        };
                        icons::paint(ui.painter(), rect.shrink(1.0), Icon::Tag(TagKind::Protection), color);
                        let lock = lock.on_hover_text(tr(
                            "Locked: painting and the commands leave its weights alone. Ctrl+click: all the others",
                        ));
                        if lock.clicked() {
                            commands.push(EditorCommand::LockJoint {
                                node: owner,
                                joint: i,
                                others: ui.input(|i| i.modifiers.command),
                            });
                        }
                        ui.label(RichText::new(trf("{0} points", &[&weights.points_of(i)])).color(p().text_dim));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| match joint {
                            Some((id, _)) => {
                                let row = Button::new(name).truncate().frame_when_inactive(false);
                                if ui.add(row.selected(chosen == Some(i))).clicked() {
                                    commands.push(EditorCommand::ChooseJoint(id));
                                }
                            }
                            None => {
                                ui.add(egui::Label::new(RichText::new(name).color(p().warning)).truncate());
                            }
                        });
                    });
                });
            }
        });
}

/// A Weights tag's joints and what can be done with them.
fn weights_page(
    ui: &mut Ui,
    owner: NodeId,
    weights: &Weights,
    scene: &Scene,
    joint: Option<NodeId>,
    commands: &mut CommandQueue,
) {
    ui.add_space(4.0);
    section_heading(ui, "Joints");
    let chosen = crate::joint_weights::chosen(scene, weights, joint);
    joint_list(ui, owner, weights, scene, chosen, commands);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        use crate::joint_weights::Dialog;
        for (label, hint, command) in [
            (
                key("Paint Weights"),
                key("The Paint tool on how much each joint moves the points of the selected mesh"),
                EditorCommand::PaintWeights(owner),
            ),
            (
                key("Mirror Weights…"),
                key("Makes one side of the selected mesh's weights like the other"),
                EditorCommand::OpenWeights(Dialog::Mirror),
            ),
            (
                key("Clear Small Weights…"),
                key("Drops the weights that hardly move anything"),
                EditorCommand::OpenWeights(Dialog::ClearSmall),
            ),
        ] {
            if ui.button(tr(label)).on_hover_text(tr(hint)).clicked() {
                commands.push(command);
            }
        }
    });
    ui.add_space(4.0);
    let there = crate::binding::missing(scene, weights) < weights.influences().len();
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(there, Button::new(tr("Set Bind Pose")))
            .on_hover_text(tr(
                "The joints' present places become those the mesh was bound in: it shows its own shape again",
            ))
            .clicked()
        {
            commands.push(EditorCommand::SetBindPose(owner));
        }
        if ui
            .add_enabled(there, Button::new(tr("Go to Bind Pose")))
            .on_hover_text(tr("Puts the joints back where they were when the mesh was bound"))
            .clicked()
        {
            commands.push(EditorCommand::GoToBindPose(owner));
        }
        if ui
            .add_enabled(there, Button::new(tr("Calculate…")))
            .on_hover_text(tr("Finds the weights of these joints again"))
            .clicked()
        {
            commands.push(EditorCommand::OpenCalculateWeights(owner));
        }
    });
}

/// An Along Path tag's settings at the current frame: Position is animatable,
/// written back as a key, a temporary value or for all frames like any other
/// parameter. Returns an undo label when its key button was used.
fn along_path_page(
    ui: &mut Ui,
    data: &mut NodeData,
    scene: &Scene,
    owner: NodeId,
    keying: Keying,
) -> Option<&'static str> {
    let frame = keying.frame;
    let shown = data.along_path_at(frame)?;
    let mut path = shown;
    let mut clicked = None;
    section_heading(ui, "Tag Properties");
    Grid::new("grid4d.attr.along_path")
        .num_columns(3)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            object_row(ui, "Spline", &mut path.spline, scene, owner);
            path_percent(ui, "Position", &mut path.position);
            clicked = key_button(ui, data.key_state(Param::PathPosition, frame));
            ui.end_row();
            path_percent(ui, "Offset", &mut path.offset);
            ui.end_row();
            check_row(ui, "Tangential", &mut path.tangential);
            ui.add_enabled_ui(path.tangential, |ui| attr_label(ui, "Axis", LABEL_WIDTH));
            axis_field(ui, "Axis", path.tangential, &mut path.axis);
            ui.end_row();
            ui.add_enabled_ui(path.tangential, |ui| attr_label(ui, "Up", LABEL_WIDTH));
            axis_field(ui, "Up", path.tangential, &mut path.up);
            ui.end_row();
        });
    let has_curve = path.spline.and_then(|id| scene.get(id)).is_none_or(|n| {
        n.data.kind.is_spline() || matches!(n.data.kind, ObjectKind::SplineBoolean(_) | ObjectKind::Trails(_))
    });
    ui.add_space(4.0);
    let hint = if has_curve {
        key(
            "The object rides the spline: 0 % is its start, 100 % its end; a closed one goes round. Offset keeps objects with the same Position keys apart. A Target tag still turns it",
        )
    } else {
        key("The linked object has no curve: link a spline")
    };
    let color = if has_curve { p().text_dim } else { p().warning };
    ui.label(RichText::new(tr(hint)).color(color));
    if path != shown {
        data.set_along_path_at(path, frame, keying.autokey);
    }
    clicked.map(|click| match click {
        KeyClick::Toggle => {
            data.toggle_key(Param::PathPosition, frame);
            key("Set Key")
        }
        KeyClick::DeleteTrack => {
            data.delete_track(Param::PathPosition, frame);
            key("Delete Track")
        }
    })
}

/// A share of a path in percent, beyond 0 – 100 % too (the row's label and
/// field).
fn path_percent(ui: &mut Ui, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut percent)
            .speed(0.25)
            .range(-100_000.0..=100_000.0)
            .max_decimals(2)
            .suffix(" %"),
    );
    if field.changed() {
        *value = percent / 100.0;
    }
    name_field(ui, &field, label);
}

/// A choice of the six axis directions, named `label`.
fn axis_field(ui: &mut Ui, label: &str, enabled: bool, value: &mut AxisDirection) {
    let combo = ui
        .add_enabled_ui(enabled, |ui| {
            egui::ComboBox::from_id_salt(("grid4d.attr.axis", label))
                .selected_text(value.label())
                .show_ui(ui, |ui| {
                    for axis in AxisDirection::ALL {
                        ui.selectable_value(value, axis, axis.label());
                    }
                })
                .response
        })
        .inner;
    name_field(ui, &combo, label);
}

/// A Dynamics tag: how the body moves, its shape, its surface and mass, its
/// start velocity.
fn body_rows(ui: &mut Ui, body: &mut Body) {
    check_row(ui, "Enabled", &mut body.enabled);
    choice_row(ui, "Dynamic", &mut body.motion, &Motion::ALL, Motion::label);
    choice_row(ui, "Inherit Tag", &mut body.inherit, &Inherit::ALL, Inherit::label);
    choice_row(
        ui,
        "Shape",
        &mut body.shape,
        &CollisionShape::ALL,
        CollisionShape::label,
    );
    unbounded_percent_row(ui, "Bounce", &mut body.bounce, 0.0);
    unbounded_percent_row(ui, "Friction", &mut body.friction, 0.0);
    if body.motion == Motion::Collider {
        return;
    }
    choice_row(ui, "Mass", &mut body.mass_mode, &MassMode::ALL, MassMode::label);
    match body.mass_mode {
        MassMode::GlobalDensity => {}
        MassMode::CustomDensity => amount_row(ui, "Density", &mut body.density, ""),
        MassMode::CustomMass => amount_row(ui, "Mass", &mut body.mass, " kg"),
    }
    unbounded_percent_row(
        ui,
        "Rotational Mass",
        &mut body.rotational_mass,
        Body::MIN_ROTATIONAL_MASS,
    );
    unbounded_percent_row(ui, "Linear Damping", &mut body.linear_damping, 0.0);
    unbounded_percent_row(ui, "Angular Damping", &mut body.angular_damping, 0.0);
    for (axis, label) in [key("Velocity . X"), key("Velocity . Y"), key("Velocity . Z")]
        .into_iter()
        .enumerate()
    {
        attr_label(ui, label, LABEL_WIDTH);
        ui.add_sized(
            [FIELD_WIDTH, 19.0],
            widgets::length_per(ui, &mut body.initial_velocity[axis], "/s").speed(1.0),
        );
        ui.end_row();
    }
    for (axis, label) in [key("Spin . X"), key("Spin . Y"), key("Spin . Z")]
        .into_iter()
        .enumerate()
    {
        attr_label(ui, label, LABEL_WIDTH);
        let mut degrees = body.initial_spin[axis].to_degrees();
        if ui
            .add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut degrees).speed(1.0).suffix(" °/s"),
            )
            .changed()
        {
            body.initial_spin[axis] = degrees.to_radians();
        }
        ui.end_row();
    }
    *body = body.validated();
}

/// A choice among `options`, shown by `label`.
fn choice_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    options: &[T],
    label: fn(T) -> &'static str,
) {
    attr_label(ui, name, LABEL_WIDTH);
    egui::ComboBox::from_id_salt(("grid4d.attr.choice", name))
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for &option in options {
                ui.selectable_value(value, option, label(option));
            }
        });
    ui.end_row();
}

/// A fraction shown in percent, from `min` up (no upper limit).
fn unbounded_percent_row(ui: &mut Ui, label: &str, value: &mut f32, min: f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    if ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut percent)
                .speed(0.5)
                .range(min * 100.0..=1_000_000.0)
                .suffix(" %"),
        )
        .changed()
    {
        *value = percent / 100.0;
    }
    ui.end_row();
}

/// A non-negative amount with a unit.
fn amount_row(ui: &mut Ui, label: &str, value: &mut f32, unit: &str) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(value).speed(0.01).range(0.0..=1_000_000.0).suffix(unit),
    );
    ui.end_row();
}

/// A two-column grid of a material's settings.
fn material_grid(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui)) {
    Grid::new(id).num_columns(2).spacing([6.0, 4.0]).show(ui, rows);
}

/// A 0 – 1 value shown and typed as 0 – 100 %.
fn fraction_row(ui: &mut Ui, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut percent).speed(0.5).range(0.0..=100.0).suffix(" %"),
    );
    name_field(ui, &field, label);
    if field.changed() {
        *value = percent / 100.0;
    }
    ui.end_row();
}

/// A channel's texture: a list of the document's textures (`None` first) and
/// Load… for a new picture; when one is set, its tiling, offset, range
/// (scalar channels) and strength. Returns the channel when Load… was clicked.
fn texture_rows(
    ui: &mut Ui,
    material: &mut Material,
    channel: Channel,
    textures: &grid4d_scene::Textures,
) -> Option<Channel> {
    let label = match channel {
        Channel::BaseColor => key("Base Color Texture"),
        Channel::Metallic => key("Metallic Texture"),
        Channel::Roughness => key("Roughness Texture"),
        Channel::Specular => key("Specular Texture"),
        Channel::Normal => key("Normal Texture"),
        Channel::Bump => key("Bump Texture"),
        Channel::Emission => key("Emission Texture"),
        Channel::Opacity => key("Opacity Texture"),
        Channel::Transmission => key("Transmission Texture"),
        Channel::Clearcoat => key("Clearcoat Texture"),
    };
    attr_label(ui, label, LABEL_WIDTH);
    let slot = material.map_mut(channel);
    let mut chosen = slot.map(|s| s.texture).filter(|&t| textures.contains(t));
    let shown = chosen
        .and_then(|t| textures.get(t))
        .map_or_else(|| tr("None").to_owned(), |t| t.name.clone());
    let mut load = false;
    ui.horizontal(|ui| {
        let combo = egui::ComboBox::from_id_salt(("grid4d.attr.material.texture", channel))
            .selected_text(shown)
            .width(FIELD_WIDTH + 40.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, None, tr("None"));
                for (id, texture) in textures.iter() {
                    ui.selectable_value(&mut chosen, Some(id), &texture.name);
                }
            })
            .response;
        ui.ctx()
            .accesskit_node_builder(combo.id, |node| node.set_label(tr(label)));
        load = ui
            .small_button(tr("Load…"))
            .on_hover_text(tr("Choose a picture for this channel"))
            .clicked();
    });
    ui.end_row();
    let before = slot.map(|s| s.texture).filter(|&t| textures.contains(t));
    if chosen != before {
        *slot = chosen.map(|texture| match slot {
            Some(old) => TextureSlot { texture, ..*old },
            None => TextureSlot::new(texture),
        });
    }
    if let Some(slot) = slot.as_mut().filter(|s| textures.contains(s.texture)) {
        pair_row(ui, key("Tiling"), &mut slot.tiling, 0.01, 0.01..=1000.0);
        pair_row(ui, key("Offset"), &mut slot.offset, 0.01, -1000.0..=1000.0);
        if !matches!(channel, Channel::BaseColor | Channel::Emission | Channel::Normal) {
            pair_row(ui, key("Range"), &mut slot.range, 0.01, -10.0..=10.0);
            // Which of the picture's channels this number reads.
            attr_label(ui, key("Picture Channel"), LABEL_WIDTH);
            let combo = egui::ComboBox::from_id_salt(("grid4d.attr.material.source", channel))
                .selected_text(tr(slot.source.label()))
                .width(FIELD_WIDTH)
                .show_ui(ui, |ui| {
                    for source in grid4d_scene::PictureChannel::ALL {
                        ui.selectable_value(&mut slot.source, source, tr(source.label()));
                    }
                })
                .response;
            ui.ctx()
                .accesskit_node_builder(combo.id, |node| node.set_label(tr("Picture Channel")));
            ui.end_row();
        }
        fraction_row(ui, key("Texture Strength"), &mut slot.strength);
    }
    load.then_some(channel)
}

/// Two numbers side by side (U and V, or from and to).
fn pair_row(ui: &mut Ui, label: &str, value: &mut [f32; 2], speed: f64, range: std::ops::RangeInclusive<f32>) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.horizontal(|ui| {
        for v in value.iter_mut() {
            let field = ui.add_sized([56.0, 19.0], DragValue::new(v).speed(speed).range(range.clone()));
            name_field(ui, &field, label);
        }
    });
    ui.end_row();
}

/// A Material tag's link: a list of the document's materials, `None` first.
fn material_row(ui: &mut Ui, value: &mut Option<MaterialId>, scene: &Scene) {
    attr_label(ui, "Material", LABEL_WIDTH);
    let materials = scene.materials();
    let name = value
        .and_then(|id| materials.get(id))
        .map_or(key("None"), |m| m.name.as_str());
    egui::ComboBox::from_id_salt("grid4d.attr.tag.material")
        .selected_text(name)
        .width(FIELD_WIDTH + 40.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, tr("None"));
            for (id, material) in materials.iter() {
                ui.selectable_value(value, Some(id), &material.name);
            }
        });
    ui.end_row();
}

/// A Material tag: its material, projection and how the picture lies.
fn material_tag_rows(ui: &mut Ui, k: &mut KeyRows, tag: &mut MaterialTag, scene: &Scene, owner: NodeId) {
    material_row(ui, &mut tag.material, scene);
    attr_label(ui, "Projection", LABEL_WIDTH);
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.tag.projection")
        .selected_text(tr(tag.projection.label()))
        .show_ui(ui, |ui| {
            for projection in Projection::ALL {
                ui.selectable_value(&mut tag.projection, projection, tr(projection.label()));
            }
        });
    name_field(ui, &combo.response, "Projection");
    ui.end_row();
    pair_row(ui, "Offset", &mut tag.offset, 0.01, -1000.0..=1000.0);
    pair_row(ui, "Tiling", &mut tag.tiling, 0.01, -1000.0..=1000.0);
    angle_row(ui, k, "Rotation", &mut tag.rotation, -360.0..=360.0);
    if tag.projection == Projection::Camera {
        camera_row(ui, &mut tag.camera, scene);
    }
    if tag.projection.has_shape() {
        let mut fitted = tag.placement.is_none();
        check_row(ui, "Fit to Object", &mut fitted);
        if fitted {
            tag.placement = None;
        } else {
            let placement = tag.placement.get_or_insert_with(|| {
                let bounds = scene.get(owner).and_then(|n| n.data.kind.local_bounds());
                bounds.filter(|b| !b.is_empty()).map_or(
                    Placement::fitted(glam::Vec3::splat(-100.0), glam::Vec3::splat(100.0)),
                    |b| Placement::fitted(b.min, b.max),
                )
            });
            vec3_length_row(ui, "Projection Position", &mut placement.position);
            attr_label(ui, "Projection Rotation", LABEL_WIDTH);
            ui.horizontal(|ui| {
                for v in placement.rotation.as_mut() {
                    let mut degrees = v.to_degrees();
                    let field = ui.add_sized([56.0, 19.0], DragValue::new(&mut degrees).speed(0.5).suffix(" °"));
                    name_field(ui, &field, "Projection Rotation");
                    if field.changed() {
                        *v = degrees.to_radians();
                    }
                }
            });
            ui.end_row();
            vec3_length_row(ui, "Projection Size", &mut placement.size);
        }
    }
    *tag = tag.validated();
}

/// Three lengths in a row (X, Y, Z).
fn vec3_length_row(ui: &mut Ui, label: &str, value: &mut glam::Vec3) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.horizontal(|ui| {
        for v in value.as_mut() {
            let field = ui.add_sized([56.0, 19.0], widgets::length(ui, v).speed(0.5));
            name_field(ui, &field, label);
        }
    });
    ui.end_row();
}

/// A Camera projection's camera: the document's camera objects, the view's
/// camera (`None`) first.
fn camera_row(ui: &mut Ui, value: &mut Option<NodeId>, scene: &Scene) {
    attr_label(ui, "Camera", LABEL_WIDTH);
    let name = value
        .and_then(|id| scene.get(id))
        .map_or(tr("The View's Camera"), |n| n.data.name.as_str());
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.tag.camera")
        .selected_text(name)
        .width(FIELD_WIDTH + 40.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, tr("The View's Camera"));
            for (id, node) in scene.iter() {
                if matches!(node.data.kind, ObjectKind::Camera { .. }) {
                    ui.selectable_value(value, Some(id), &node.data.name);
                }
            }
        });
    name_field(ui, &combo.response, "Camera");
    ui.end_row();
}

/// A camera's lens and shutter (`docs/reference/render-lens.md`): depth of
/// field (focus, aperture, blades) and how long the shutter stays open.
fn lens_rows(ui: &mut Ui, k: &mut KeyRows, lens: &mut Lens, fov_y_deg: f32, links: Option<(&Scene, NodeId)>) {
    attr_label(ui, "Focal Length", LABEL_WIDTH);
    ui.label(trf(
        "{0} mm",
        &[&format!("{:.1}", Lens::focal_length_mm(fov_y_deg.to_radians()))],
    ))
    .on_hover_text(tr("On a 36 × 24 mm sensor, from the field of view"));
    ui.end_row();
    check_row(ui, "Depth of Field", &mut lens.depth_of_field);
    if lens.depth_of_field {
        if let Some((scene, owner)) = links {
            object_row(ui, "Focus Object", &mut lens.focus_object, scene, owner);
        }
        if lens.focus_object.is_none() {
            attr_label(ui, "Focus Distance", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                widgets::length(ui, &mut lens.focus_distance)
                    .speed(1.0)
                    .range(Lens::MIN_FOCUS_DISTANCE..=Lens::MAX_FOCUS_DISTANCE)
                    .max_decimals(1),
            );
            name_field(ui, &field, "Focus Distance");
            k.button(ui, "Focus Distance");
            ui.end_row();
        }
        attr_label(ui, "F-Stop", LABEL_WIDTH);
        let field = ui
            .add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut lens.f_stop)
                    .speed(0.05)
                    .range(Lens::MIN_F_STOP..=Lens::MAX_F_STOP)
                    .prefix("f/")
                    .max_decimals(1),
            )
            .on_hover_text(tr("Smaller numbers open the aperture: a shallower depth of field"));
        name_field(ui, &field, "F-Stop");
        k.button(ui, "F-Stop");
        ui.end_row();
        attr_label(ui, "Blades", LABEL_WIDTH);
        let field = ui
            .add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut lens.blades).range(0..=Lens::MAX_BLADES),
            )
            .on_hover_text(tr(
                "The aperture's shape: 0 round, else a polygon (out-of-focus highlights take it)",
            ));
        name_field(ui, &field, "Blades");
        ui.end_row();
        if lens.blades >= 3 {
            angle_row(ui, k, "Blade Rotation", &mut lens.blade_rotation, -360.0..=360.0);
        }
    }
    attr_label(ui, "Shutter", LABEL_WIDTH);
    let field = ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut lens.shutter)
                .speed(0.01)
                .range(0.0..=Lens::MAX_SHUTTER)
                .suffix(tr(" frames"))
                .max_decimals(2),
        )
        .on_hover_text(tr(
            "How long the shutter stays open (0.5: a 180° shutter); with Motion Blur on in the Render Settings",
        ));
    name_field(ui, &field, "Shutter");
    ui.end_row();
    attr_label(ui, "Shutter Position", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.camera.shutter")
        .selected_text(tr(lens.shutter_position.label()))
        .show_ui(ui, |ui| {
            for option in ShutterPosition::ALL {
                ui.selectable_value(&mut lens.shutter_position, option, tr(option.label()));
            }
        });
    ui.end_row();
}

/// A link to another object: a list of the document's objects, `None` first.
fn object_row(ui: &mut Ui, label: &str, value: &mut Option<NodeId>, scene: &Scene, owner: NodeId) {
    attr_label(ui, label, LABEL_WIDTH);
    let name = value
        .and_then(|id| scene.get(id))
        .map_or(tr("None"), |n| n.data.name.as_str());
    egui::ComboBox::from_id_salt(("grid4d.attr.tag.link", label))
        .selected_text(name)
        .width(FIELD_WIDTH + 40.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, tr("None"));
            // Built only while the list is open.
            scene.walk(&mut Vec::new(), |id, node, _, depth| {
                if id != owner {
                    let indent = "   ".repeat(usize::try_from(depth).unwrap_or(0));
                    ui.selectable_value(value, Some(id), format!("{indent}{}", node.data.name));
                }
                true
            });
        });
    ui.end_row();
}

/// Snapping options (Move tool; the same settings as the snap button's menu).
fn snap_section(ui: &mut Ui, snap: &mut crate::SnapSettings) {
    section_heading(ui, "Snap");
    Grid::new("grid4d.attr.snap")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            check_row(ui, "Enable Snapping", &mut snap.enabled);
            attr_label(ui, "Type", LABEL_WIDTH);
            egui::ComboBox::from_id_salt("grid4d.attr.snap.type")
                .selected_text(tr(snap.kind.label()))
                .show_ui(ui, |ui| {
                    for kind in crate::SnapType::ALL {
                        ui.selectable_value(&mut snap.kind, kind, tr(kind.label()));
                    }
                });
            ui.end_row();
            attr_label(ui, "Snap Radius", LABEL_WIDTH);
            ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut snap.radius)
                    .speed(0.2)
                    .range(0.1..=100.0)
                    .suffix(" px"),
            );
            ui.end_row();
            for kind in grid4d_render::SnapKind::ALL {
                check_row(ui, kind.label(), snap.targets.flag_mut(kind));
            }
        });
    ui.label(
        RichText::new(tr(
            "The gizmo's centre (or the tweaked element) snaps while you move it",
        ))
        .color(p().text_dim),
    );
}

/// A length that may be negative (a tool's offset).
fn offset_row(ui: &mut Ui, k: &mut KeyRows, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        widgets::length(ui, value).speed(0.5).max_decimals(2),
    );
    k.button(ui, label);
    ui.end_row();
}

fn count_row(ui: &mut Ui, label: &str, value: &mut u32, min: u32) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(value).speed(0.05).range(min..=64));
    ui.end_row();
}

/// An angle stored in radians, edited in degrees.
fn angle_row(ui: &mut Ui, k: &mut KeyRows, label: &str, radians: &mut f32, degrees: std::ops::RangeInclusive<f32>) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut value = radians.to_degrees();
    if ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut value).speed(0.5).range(degrees).suffix("°"),
        )
        .changed()
    {
        *radians = value.to_radians();
    }
    k.button(ui, label);
    ui.end_row();
}

/// A spline primitive's shape, then its plane, direction and intermediate points.
fn spline_rows(ui: &mut Ui, k: &mut KeyRows, primitive: &mut SplinePrimitive) {
    match &mut primitive.shape {
        SplineShape::Circle { radius, ellipse, ring } => {
            length_row(ui, k, "Radius", radius);
            let r = *radius;
            optional_length_row(ui, k, "Ellipse", "Radius Y", ellipse, r);
            optional_length_row(ui, k, "Ring", "Inner Radius", ring, r * 0.5);
        }
        SplineShape::Rectangle {
            width,
            height,
            rounding,
        } => {
            length_row(ui, k, "Width", width);
            length_row(ui, k, "Height", height);
            optional_length_row(ui, k, "Rounding", "Rounding Radius", rounding, 50.0);
        }
        SplineShape::Arc {
            kind,
            radius,
            inner_radius,
            start,
            end,
        } => {
            attr_label(ui, "Type", LABEL_WIDTH);
            egui::ComboBox::from_id_salt("grid4d.attr.arc.type")
                .selected_text(tr(kind.label()))
                .show_ui(ui, |ui| {
                    for option in ArcType::ALL {
                        ui.selectable_value(kind, option, tr(option.label()));
                    }
                });
            ui.end_row();
            length_row(ui, k, "Radius", radius);
            if *kind == ArcType::Ring {
                length_row(ui, k, "Inner Radius", inner_radius);
            }
            angle_row(ui, k, "Start Angle", start, -360.0..=360.0);
            angle_row(ui, k, "End Angle", end, -360.0..=360.0);
        }
        SplineShape::NSide {
            radius,
            sides,
            rounding,
        } => {
            length_row(ui, k, "Radius", radius);
            bounded_count_row(ui, "Sides", sides, 3, SplineShape::MAX_SIDES);
            optional_length_row(ui, k, "Rounding", "Rounding Radius", rounding, 50.0);
        }
        SplineShape::Star {
            inner_radius,
            outer_radius,
            twist,
            points,
        } => {
            length_row(ui, k, "Inner Radius", inner_radius);
            length_row(ui, k, "Outer Radius", outer_radius);
            angle_row(ui, k, "Twist", twist, -360.0..=360.0);
            bounded_count_row(ui, "Points", points, 3, SplineShape::MAX_SIDES);
        }
        SplineShape::Helix {
            start_radius,
            start_angle,
            end_radius,
            end_angle,
            radial_bias,
            height,
            height_bias,
            subdivision,
        } => {
            length_row(ui, k, "Start Radius", start_radius);
            angle_row(ui, k, "Start Angle", start_angle, -36_000.0..=36_000.0);
            length_row(ui, k, "End Radius", end_radius);
            angle_row(ui, k, "End Angle", end_angle, -36_000.0..=36_000.0);
            percent_row(ui, k, "Radial Bias", radial_bias);
            length_row(ui, k, "Height", height);
            percent_row(ui, k, "Height Bias", height_bias);
            bounded_count_row(ui, "Subdivision", subdivision, 3, SplineShape::MAX_SUBDIVISION);
        }
        SplineShape::Flower {
            inner_radius,
            outer_radius,
            petals,
        } => {
            length_row(ui, k, "Inner Radius", inner_radius);
            length_row(ui, k, "Outer Radius", outer_radius);
            bounded_count_row(ui, "Petals", petals, 1, SplineShape::MAX_SIDES);
        }
    }
    placement_rows(
        ui,
        &mut primitive.plane,
        &mut primitive.reverse,
        &mut primitive.interpolation,
    );
}

/// A Text spline's parameters: the text itself (several lines), its size,
/// alignment and spacing, then plane, direction and sampling.
fn text_rows(ui: &mut Ui, k: &mut KeyRows, text: &mut Text) {
    attr_label(ui, "Text", LABEL_WIDTH);
    let mut written = text.text.to_string();
    if ui
        .add(
            TextEdit::multiline(&mut written)
                .id_salt("grid4d.attr.text.text")
                .desired_rows(2)
                .desired_width(FIELD_WIDTH + 40.0),
        )
        .changed()
    {
        text.text = written.chars().take(Text::MAX_CHARS).collect::<String>().into();
    }
    ui.end_row();
    attr_label(ui, "Font", LABEL_WIDTH);
    ui.label(grid4d_text::FONT_NAME);
    ui.end_row();
    attr_label(ui, "Align", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.text.align")
        .selected_text(tr(text.align.label()))
        .show_ui(ui, |ui| {
            for align in TextAlign::ALL {
                ui.selectable_value(&mut text.align, align, tr(align.label()));
            }
        });
    ui.end_row();
    length_row(ui, k, "Height", &mut text.height);
    offset_row(ui, k, "Horizontal Spacing", &mut text.horizontal_spacing);
    offset_row(ui, k, "Vertical Spacing", &mut text.vertical_spacing);
    placement_rows(ui, &mut text.plane, &mut text.reverse, &mut text.interpolation);
}

/// Plane, Reverse and the intermediate points of a spline primitive or text.
fn placement_rows(ui: &mut Ui, plane: &mut SplinePlane, reverse: &mut bool, interpolation: &mut Interpolation) {
    attr_label(ui, "Plane", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.spline.plane")
        .selected_text(tr(plane.label()))
        .show_ui(ui, |ui| {
            for option in SplinePlane::ALL {
                ui.selectable_value(plane, option, tr(option.label()));
            }
        });
    ui.end_row();
    check_row(ui, "Reverse", reverse);
    interpolation_rows(ui, interpolation);
}

/// An editable spline: its type, closing and sampling; the points themselves are
/// edited in the viewport (Points mode).
fn editable_spline_rows(ui: &mut Ui, spline: &mut SplineHandle, interpolation: &mut Interpolation) {
    let current = spline.spline().kind;
    attr_label(ui, "Type", LABEL_WIDTH);
    let mut kind = current;
    egui::ComboBox::from_id_salt("grid4d.attr.spline.type")
        .selected_text(tr(kind.label()))
        .show_ui(ui, |ui| {
            for option in SplineType::ALL {
                ui.selectable_value(&mut kind, option, tr(option.label()));
            }
        });
    ui.end_row();
    if kind != current {
        *spline = spline.edited(|s| {
            s.kind = kind;
            // A spline turned into Bezier gets smooth handles where it has none.
            if kind == SplineType::Bezier {
                s.smooth_tangents();
            }
        });
    }
    let segments = &spline.spline().segments;
    let all_closed = !segments.is_empty() && segments.iter().all(|s| s.closed);
    let mut closed = all_closed;
    attr_label(ui, "Close Spline", LABEL_WIDTH);
    if ui.checkbox(&mut closed, "").changed() {
        *spline = spline.edited(|s| {
            for segment in &mut s.segments {
                segment.closed = closed;
            }
        });
    }
    ui.end_row();
    interpolation_rows(ui, interpolation);
    let s = spline.spline();
    for (label, count) in [("Points", s.points.len()), ("Segments", s.segments.len())] {
        attr_label(ui, label, LABEL_WIDTH);
        ui.label(count.to_string());
        ui.end_row();
    }
}

/// Intermediate Points and the value its mode uses.
fn interpolation_rows(ui: &mut Ui, interpolation: &mut Interpolation) {
    // Sampling settings are not animatable: no key buttons.
    let k = &mut KeyRows::default();
    const MODES: [&str; 5] = [
        key("None"),
        key("Natural"),
        key("Uniform"),
        key("Adaptive"),
        key("Subdivided"),
    ];
    let current = match interpolation {
        Interpolation::None => 0,
        Interpolation::Natural { .. } => 1,
        Interpolation::Uniform { .. } => 2,
        Interpolation::Adaptive { .. } => 3,
        Interpolation::Subdivided { .. } => 4,
    };
    let (number, angle, length) = match *interpolation {
        Interpolation::Natural { number } | Interpolation::Uniform { number } => (number, 5f32.to_radians(), 5.0),
        Interpolation::Adaptive { angle } => (8, angle, 5.0),
        Interpolation::Subdivided { angle, max_length } => (8, angle, max_length),
        Interpolation::None => (8, 5f32.to_radians(), 5.0),
    };
    attr_label(ui, "Intermediate Points", LABEL_WIDTH);
    let mut chosen = current;
    egui::ComboBox::from_id_salt("grid4d.attr.spline.points")
        .selected_text(MODES[current])
        .show_ui(ui, |ui| {
            for (index, label) in MODES.into_iter().enumerate() {
                ui.selectable_value(&mut chosen, index, label);
            }
        });
    ui.end_row();
    if chosen != current {
        *interpolation = match chosen {
            0 => Interpolation::None,
            1 => Interpolation::Natural { number },
            2 => Interpolation::Uniform { number },
            3 => Interpolation::Adaptive { angle },
            _ => Interpolation::Subdivided {
                angle,
                max_length: length,
            },
        };
    }
    match interpolation {
        Interpolation::None => {}
        Interpolation::Natural { number } | Interpolation::Uniform { number } => {
            bounded_count_row(ui, "Number", number, 0, Interpolation::MAX_NUMBER);
        }
        Interpolation::Adaptive { angle } => angle_row(ui, k, "Angle", angle, 0.1..=90.0),
        Interpolation::Subdivided { angle, max_length } => {
            angle_row(ui, k, "Angle", angle, 0.1..=90.0);
            attr_label(ui, "Maximum Length", LABEL_WIDTH);
            ui.add_sized(
                [FIELD_WIDTH, 19.0],
                widgets::length(ui, max_length)
                    .speed(0.5)
                    .range(Interpolation::MIN_LENGTH..=1_000_000.0)
                    .max_decimals(2),
            );
            ui.end_row();
        }
    }
}

/// A checkbox turning an optional length on (at `fallback`) or off, and the
/// length's own row while on.
fn optional_length_row(
    ui: &mut Ui,
    k: &mut KeyRows,
    label: &str,
    length_label: &str,
    value: &mut Option<f32>,
    fallback: f32,
) {
    let mut on = value.is_some();
    attr_label(ui, label, LABEL_WIDTH);
    if ui.checkbox(&mut on, "").changed() {
        *value = on.then_some(fallback);
    }
    ui.end_row();
    if let Some(length) = value {
        length_row(ui, k, length_label, length);
    }
}

fn bounded_count_row(ui: &mut Ui, label: &str, value: &mut u32, min: u32, max: u32) {
    attr_label(ui, label, LABEL_WIDTH);
    let field = ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(value).speed(0.1).range(min..=max));
    name_field(ui, &field, label);
    ui.end_row();
}

/// Names a field for screen readers (and the interface tests) after the
/// label beside it, which `attr_label` draws as plain text.
fn name_field(ui: &Ui, field: &egui::Response, label: &str) {
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label(tr(label)));
}

/// A 0…1 value shown as 0…100 %.
fn percent_row(ui: &mut Ui, k: &mut KeyRows, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    if ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut percent).speed(0.5).range(0.0..=100.0).suffix(" %"),
        )
        .changed()
    {
        *value = percent / 100.0;
    }
    k.button(ui, label);
    ui.end_row();
}

/// The Extrude generator's Object and Caps parameters.
fn extrude_rows(ui: &mut Ui, k: &mut KeyRows, extrusion: &mut Extrusion, hierarchical: &mut bool) {
    check_row(ui, "Hierarchical", hierarchical);
    extrusion_rows(ui, k, extrusion);
    ui.label("");
    ui.label(RichText::new(tr("Extrudes its first child spline")).color(p().text_dim));
    ui.end_row();
}

/// An extrusion's direction, length, subdivision and caps (the Extrude's,
/// Text Clones').
fn extrusion_rows(ui: &mut Ui, k: &mut KeyRows, extrusion: &mut Extrusion) {
    attr_label(ui, "Direction", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.extrude.direction")
        .selected_text(tr(extrusion.direction.label()))
        .show_ui(ui, |ui| {
            for option in ExtrudeDirection::ALL {
                ui.selectable_value(&mut extrusion.direction, option, tr(option.label()));
            }
        });
    ui.end_row();
    if extrusion.direction != ExtrudeDirection::Absolute {
        offset_row(ui, k, "Offset", &mut extrusion.offset);
    }
    if matches!(
        extrusion.direction,
        ExtrudeDirection::Custom | ExtrudeDirection::Absolute
    ) {
        for (axis, label) in ["Movement . X", "Movement . Y", "Movement . Z"].into_iter().enumerate() {
            offset_row(ui, k, label, &mut extrusion.movement[axis]);
        }
    }
    attr_label(ui, "Subdivision", LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut extrusion.subdivision)
            .speed(0.1)
            .range(1..=Extrusion::MAX_SUBDIVISION),
    );
    ui.end_row();
    check_row(ui, "Reverse Normals", &mut extrusion.reverse_normals);
    ui.label("");
    ui.label(RichText::new(tr("Caps")).strong());
    ui.end_row();
    cap_rows(
        ui,
        &mut extrusion.start_cap,
        &mut extrusion.end_cap,
        &mut extrusion.cap_type,
    );
}

/// The Lathe generator's Object and Caps parameters.
fn lathe_rows(ui: &mut Ui, k: &mut KeyRows, lathe: &mut Lathe) {
    angle_row(ui, k, "Angle", &mut lathe.angle, -36_000.0..=36_000.0);
    attr_label(ui, "Subdivision", LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut lathe.subdivision)
            .speed(0.1)
            .range(Lathe::MIN_SUBDIVISION..=Lathe::MAX_SUBDIVISION),
    );
    ui.end_row();
    offset_row(ui, k, "Movement", &mut lathe.movement);
    scale_row(ui, k, "Scaling", &mut lathe.scaling);
    check_row(ui, "Reverse Normals", &mut lathe.reverse_normals);
    ui.label("");
    ui.label(RichText::new(tr("Caps")).strong());
    ui.end_row();
    cap_rows(ui, &mut lathe.start_cap, &mut lathe.end_cap, &mut lathe.cap_type);
    ui.label("");
    ui.label(RichText::new(tr("Turns its first child spline around Y")).color(p().text_dim));
    ui.end_row();
}

/// The Sweep generator's Object and Caps parameters.
fn sweep_rows(ui: &mut Ui, k: &mut KeyRows, sweep: &mut Sweep) {
    scale_row(ui, k, "End Scale", &mut sweep.end_scale);
    angle_row(ui, k, "End Rotation", &mut sweep.end_rotation, -36_000.0..=36_000.0);
    percent_row(ui, k, "Start Growth", &mut sweep.start_growth);
    percent_row(ui, k, "End Growth", &mut sweep.end_growth);
    check_row(ui, "Parallel Movement", &mut sweep.parallel_movement);
    check_row(ui, "Constant Cross Section", &mut sweep.constant_cross_section);
    check_row(ui, "Banking", &mut sweep.banking);
    check_row(ui, "Reverse Normals", &mut sweep.reverse_normals);
    ui.label("");
    ui.label(RichText::new(tr("Caps")).strong());
    ui.end_row();
    cap_rows(ui, &mut sweep.start_cap, &mut sweep.end_cap, &mut sweep.cap_type);
    ui.label("");
    ui.label(RichText::new(tr("Child 1: profile; child 2: path")).color(p().text_dim));
    ui.end_row();
}

/// A Cloner's mode and its layout's values, which child each clone repeats and
/// Reset Coordinates.
fn cloner_rows(
    ui: &mut Ui,
    k: &mut KeyRows,
    cloner: &mut Cloner,
    object: &mut Option<NodeId>,
    links: Option<(&Scene, NodeId)>,
    hint: &str,
) {
    attr_label(ui, "Mode", LABEL_WIDTH);
    let mut index = cloner.layout.index();
    egui::ComboBox::from_id_salt("grid4d.attr.cloner.mode")
        .selected_text(tr(cloner.layout.label()))
        .show_ui(ui, |ui| {
            for (i, label) in Layout::LABELS.into_iter().enumerate() {
                ui.selectable_value(&mut index, i, tr(label));
            }
        });
    ui.end_row();
    if index != cloner.layout.index() {
        cloner.layout = Layout::of_index(index);
    }
    attr_label(ui, "Clones", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.cloner.clones")
        .selected_text(tr(cloner.clones.label()))
        .show_ui(ui, |ui| {
            for option in CloneOrder::ALL {
                ui.selectable_value(&mut cloner.clones, option, tr(option.label()));
            }
        });
    ui.end_row();
    if cloner.clones == CloneOrder::Random {
        bounded_count_row(ui, "Seed", &mut cloner.seed, 0, 9_999_999);
    }
    check_row(ui, "Reset Coordinates", &mut cloner.reset_coordinates);
    let max = Cloner::MAX_COUNT;
    match &mut cloner.layout {
        Layout::Linear(linear) => {
            bounded_count_row(ui, "Count", &mut linear.count, 0, max);
            bounded_count_row(ui, "Offset", &mut linear.offset, 0, max);
            step_mode_row(ui, &mut linear.mode);
            for (axis, label) in ["P . X", "P . Y", "P . Z"].into_iter().enumerate() {
                offset_row(ui, k, label, &mut linear.position[axis]);
            }
            for (axis, label) in ["S . X", "S . Y", "S . Z"].into_iter().enumerate() {
                scale_row(ui, k, label, &mut linear.scale[axis]);
            }
            for (axis, label) in ["R . H", "R . P", "R . B"].into_iter().enumerate() {
                angle_row(ui, k, label, &mut linear.rotation[axis], -36_000.0..=36_000.0);
            }
        }
        Layout::Radial(radial) => {
            bounded_count_row(ui, "Count", &mut radial.count, 0, max);
            length_row(ui, k, "Radius", &mut radial.radius);
            attr_label(ui, "Plane", LABEL_WIDTH);
            egui::ComboBox::from_id_salt("grid4d.attr.cloner.plane")
                .selected_text(tr(radial.plane.label()))
                .show_ui(ui, |ui| {
                    for option in SplinePlane::ALL {
                        ui.selectable_value(&mut radial.plane, option, tr(option.label()));
                    }
                });
            ui.end_row();
            check_row(ui, "Align", &mut radial.align);
            angle_row(ui, k, "Start Angle", &mut radial.start_angle, -36_000.0..=36_000.0);
            angle_row(ui, k, "End Angle", &mut radial.end_angle, -36_000.0..=36_000.0);
            angle_row(ui, k, "Offset", &mut radial.offset, -36_000.0..=36_000.0);
        }
        Layout::Grid(grid) => {
            for (axis, label) in [key("Count . X"), key("Count . Y"), key("Count . Z")]
                .into_iter()
                .enumerate()
            {
                bounded_count_row(ui, label, &mut grid.count[axis], 1, max);
            }
            step_mode_row(ui, &mut grid.mode);
            for (axis, label) in ["Size . X", "Size . Y", "Size . Z"].into_iter().enumerate() {
                length_row(ui, k, label, &mut grid.size[axis]);
            }
        }
        Layout::Object(surface) => {
            if let Some((scene, owner)) = links {
                object_row(ui, key("Object"), object, scene, owner);
            }
            attr_label(ui, "Distribution", LABEL_WIDTH);
            egui::ComboBox::from_id_salt("grid4d.attr.cloner.distribution")
                .selected_text(tr(surface.distribution.label()))
                .show_ui(ui, |ui| {
                    for option in Distribution::ALL {
                        ui.selectable_value(&mut surface.distribution, option, tr(option.label()));
                    }
                });
            ui.end_row();
            if surface.distribution == Distribution::Surface {
                bounded_count_row(ui, "Count", &mut surface.count, 0, max);
                bounded_count_row(ui, "Seed", &mut surface.seed, 0, 9_999_999);
            }
            check_row(ui, "Align Clone", &mut surface.align);
        }
        Layout::AlongSpline(along) => {
            if let Some((scene, owner)) = links {
                object_row(ui, "Spline", object, scene, owner);
            }
            choice_row(ui, "Distribution", &mut along.spread, &Spread::ALL, |s| tr(s.label()));
            match along.spread {
                Spread::Count | Spread::Even => bounded_count_row(ui, "Count", &mut along.count, 0, max),
                Spread::Step => {
                    attr_label(ui, "Step", LABEL_WIDTH);
                    let field = ui.add_sized(
                        [FIELD_WIDTH, 19.0],
                        widgets::length(ui, &mut along.step)
                            .speed(0.5)
                            .range(0.01..=1.0e6)
                            .max_decimals(2),
                    );
                    name_field(ui, &field, "Step");
                    ui.end_row();
                }
            }
            unbounded_key_percent_row(ui, k, "Path Offset", &mut along.offset);
            fraction_row(ui, "Start", &mut along.start);
            fraction_row(ui, "End", &mut along.end);
            check_row(ui, "Align", &mut along.align);
        }
        Layout::Honeycomb(honeycomb) => {
            choice_row(ui, "Form", &mut honeycomb.form, &Form::ALL, |f| tr(f.label()));
            bounded_count_row(ui, "Columns", &mut honeycomb.columns, 1, max);
            bounded_count_row(ui, "Rows", &mut honeycomb.rows, 1, max);
            length_row(ui, k, "Width", &mut honeycomb.width);
            length_row(ui, k, "Height", &mut honeycomb.height);
            choice_row(
                ui,
                "Offset Direction",
                &mut honeycomb.direction,
                &OffsetDirection::ALL,
                |d| tr(d.label()),
            );
            fraction_row(ui, "Offset", &mut honeycomb.offset);
        }
    }
    ui.label("");
    ui.label(RichText::new(tr(hint)).color(p().text_dim));
    ui.end_row();
}

/// A Cloner's Effectors: the linked ones (each with a remove button) and a
/// list of the document's other effectors to add.
fn effector_list_rows(ui: &mut Ui, effectors: &mut Vec<NodeId>, scene: &Scene) {
    let mut remove = None;
    for (index, &id) in effectors.iter().enumerate() {
        attr_label(ui, if index == 0 { "Effectors" } else { "" }, LABEL_WIDTH);
        let name = scene.get(id).map_or("(deleted)", |n| n.data.name.as_str());
        ui.horizontal(|ui| {
            ui.label(name);
            if ui
                .small_button(tr("×"))
                .on_hover_text(tr("Remove from the list"))
                .clicked()
            {
                remove = Some(index);
            }
        });
        ui.end_row();
    }
    if let Some(index) = remove {
        effectors.remove(index);
    }
    attr_label(ui, if effectors.is_empty() { "Effectors" } else { "" }, LABEL_WIDTH);
    let mut added = None;
    egui::ComboBox::from_id_salt("grid4d.attr.cloner.add_effector")
        .selected_text(tr("Add…"))
        .width(FIELD_WIDTH + 40.0)
        .show_ui(ui, |ui| {
            // Built only while the list is open.
            scene.walk(&mut Vec::new(), |id, node, _, _| {
                if node.data.kind.is_effector() && !effectors.contains(&id) && ui.button(&node.data.name).clicked() {
                    added = Some(id);
                }
                true
            });
        });
    ui.end_row();
    if let Some(id) = added {
        effectors.push(id);
    }
}

/// Which objects a light lights: Exclude or Include, and the objects (each
/// with its children), removed with × and added from a list.
fn linking_rows(ui: &mut Ui, linking: &mut Linking, scene: &Scene, owner: NodeId) {
    attr_label(ui, "Linking", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.light.linking")
        .selected_text(tr(linking.mode.label()))
        .show_ui(ui, |ui| {
            for option in LinkMode::ALL {
                ui.selectable_value(&mut linking.mode, option, tr(option.label()));
            }
        })
        .response
        .on_hover_text(tr(match linking.mode {
            LinkMode::Exclude => key("It lights everything but the objects listed (with their children)"),
            LinkMode::Include => key("It lights only the objects listed (with their children)"),
        }));
    ui.end_row();
    let mut remove = None;
    for (index, &id) in linking.objects.iter().enumerate() {
        attr_label(ui, if index == 0 { "Objects" } else { "" }, LABEL_WIDTH);
        let name = scene.get(id).map_or(tr("(deleted)"), |n| n.data.name.as_str());
        ui.horizontal(|ui| {
            ui.label(name);
            if ui
                .small_button(tr("×"))
                .on_hover_text(tr("Remove from the list"))
                .clicked()
            {
                remove = Some(index);
            }
        });
        ui.end_row();
    }
    if let Some(index) = remove {
        linking.objects.remove(index);
    }
    attr_label(ui, if linking.objects.is_empty() { "Objects" } else { "" }, LABEL_WIDTH);
    let mut added = None;
    egui::ComboBox::from_id_salt("grid4d.attr.light.add_object")
        .selected_text(tr("Add…"))
        .width(FIELD_WIDTH + 40.0)
        .show_ui(ui, |ui| {
            // Built only while the list is open; indented by depth.
            scene.walk(&mut Vec::new(), |id, node, _, depth| {
                if id != owner && !linking.objects.contains(&id) {
                    let indent = "   ".repeat(usize::try_from(depth).unwrap_or(0));
                    if ui.button(format!("{indent}{}", node.data.name)).clicked() {
                        added = Some(id);
                    }
                }
                true
            });
        });
    ui.end_row();
    if let Some(id) = added {
        linking.objects.push(id);
    }
}

/// A light's (or Sky's, Environment's) light group: a name.
fn group_row(ui: &mut Ui, group: &mut String) {
    attr_label(ui, "Light Group", LABEL_WIDTH);
    let field = ui
        .add_sized([FIELD_WIDTH + 40.0, 19.0], TextEdit::singleline(group))
        .on_hover_text(tr(
            "Lights with the same group name make one group (its own render pass)",
        ));
    name_field(ui, &field, "Light Group");
    ui.end_row();
}

/// A Plain or Random effector: Strength, the changes it makes, its colour
/// (where it works is its Fields tab).
/// A Fracture's rows (step 18.7): what its pieces are, the cells' centres,
/// the inner faces' material and selection, the gap.
fn fracture_rows(
    ui: &mut Ui,
    fracture: &mut grid4d_scene::Fracture,
    source: &mut Option<NodeId>,
    inner: &mut Option<MaterialId>,
    links: Option<(&Scene, NodeId)>,
) {
    use grid4d_scene::{CellPoints, FractureMode};
    choice_row(ui, "Mode", &mut fracture.mode, &FractureMode::ALL, |m| tr(m.label()));
    if fracture.mode == FractureMode::Cells {
        choice_row(ui, "Points", &mut fracture.points, &CellPoints::ALL, |p| tr(p.label()));
        match fracture.points {
            CellPoints::Random => {
                let max = u32::try_from(grid4d_geom::fracture::MAX_CELLS).unwrap_or(u32::MAX);
                bounded_count_row(ui, "Count", &mut fracture.count, 1, max);
                bounded_count_row(ui, "Seed", &mut fracture.seed, 0, 9_999_999);
            }
            CellPoints::ObjectPoints => {
                if let Some((scene, owner)) = links {
                    object_row(ui, "Source", source, scene, owner);
                }
            }
        }
        plain_length_row(ui, "Gap", &mut fracture.gap, 0.0);
        if let Some((scene, _)) = links {
            attr_label(ui, "Inner Material", LABEL_WIDTH);
            let materials = scene.materials();
            let name = inner
                .and_then(|id| materials.get(id))
                .map_or(tr("None"), |m| m.name.as_str());
            let combo = egui::ComboBox::from_id_salt("grid4d.attr.fracture.inner")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    ui.selectable_value(inner, None, tr("None"));
                    for (id, material) in materials.iter() {
                        ui.selectable_value(inner, Some(id), &material.name);
                    }
                });
            name_field(ui, &combo.response, "Inner Material");
            ui.end_row();
        }
        check_row(ui, "Select Inner Faces", &mut fracture.select_inner);
    }
    hint_row(
        ui,
        "Its children become pieces: each child, each part no edge joins, or Voronoi cells cut from them; effectors move the pieces",
    );
}

/// Whether an effector of step 18.5 moves, turns and scales clones by its
/// Position, Scale and Rotation (Look At, Spacing, Along Spline and Copy
/// From place them their own way).
const fn effect_moves(effect: &EffectorType) -> bool {
    match effect {
        EffectorType::Picture { .. }
        | EffectorType::Formula(_)
        | EffectorType::Step(_)
        | EffectorType::Time
        | EffectorType::Volume { .. } => true,
        // Its switches say which parts are delayed.
        EffectorType::Delay(_) => true,
        EffectorType::LookAt { .. }
        | EffectorType::Spacing(_)
        | EffectorType::AlongSpline { .. }
        | EffectorType::CopyFrom { .. } => false,
    }
}

/// A step 18.5 effector's own rows (before the shared ones); rows that link
/// objects or textures only with `links`.
fn effect_rows(ui: &mut Ui, effect: &mut EffectorType, links: Option<(&Scene, NodeId)>) {
    use grid4d_geom::effector as e;
    let link = |ui: &mut Ui, label: &str, value: &mut Option<NodeId>| {
        if let Some((scene, owner)) = links {
            object_row(ui, label, value, scene, owner);
        }
    };
    match effect {
        EffectorType::Picture { picture, texture } => {
            if let Some((scene, _)) = links {
                texture_row(ui, texture, scene, "The picture whose brightness scales the change");
            }
            choice_row(ui, "Mapping", &mut picture.mapping, &e::PictureMapping::ALL, |m| {
                tr(m.label())
            });
            if picture.mapping == e::PictureMapping::Flat {
                plain_length_row(ui, "Width", &mut picture.size.x, 0.0);
                plain_length_row(ui, "Height", &mut picture.size.y, 0.0);
            }
            choice_row(ui, "Channel", &mut picture.channel, &e::PictureChannel::ALL, |c| {
                tr(c.label())
            });
            check_row(ui, "Picture Color", &mut picture.use_picture_color);
            hint_row(
                ui,
                "UV: each clone reads the picture at its place in the Cloner's layout; Flat: straight down the effector's Z",
            );
        }
        EffectorType::Formula(formula) => {
            formula_rows(ui, formula);
            hint_row(
                ui,
                "The formula's value (0 – 1) scales the change; x, y, z are in the effector's space",
            );
        }
        EffectorType::Step(step) => {
            choice_row(
                ui,
                "Curve",
                &mut step.curve,
                &FieldInterpolation::ALL,
                |c| tr(c.label()),
            );
            check_row(ui, "Reverse", &mut step.reverse);
            hint_row(ui, "Nothing on the first clone, the full change on the last");
        }
        EffectorType::Time => hint_row(
            ui,
            "The change applies once per second of the animation: a rotation of 90° turns the clones a quarter each second",
        ),
        EffectorType::LookAt { look, target } => {
            link(ui, "Target", target);
            choice_row(ui, "Up", &mut look.up, &e::LookUp::ALL, |u| tr(u.label()));
            check_row(ui, "Reverse", &mut look.reverse);
            hint_row(
                ui,
                "Turns each clone's Z towards the target (none: the effector itself)",
            );
        }
        EffectorType::Spacing(spacing) => {
            choice_row(ui, "Mode", &mut spacing.mode, &e::SpacingMode::ALL, |m| tr(m.label()));
            plain_length_row(ui, "Radius", &mut spacing.radius, 0.0);
            if spacing.mode == e::SpacingMode::Push {
                bounded_count_row(ui, "Iterations", &mut spacing.iterations, 1, e::Spacing::MAX_ITERATIONS);
            }
            hint_row(
                ui,
                "Clones closer than twice the radius are pushed apart, shrunk or hidden",
            );
        }
        EffectorType::Volume { volume, object } => {
            link(ui, "Object", object);
            check_row(ui, "Outside", &mut volume.outside);
            hint_row(
                ui,
                "Works on the clones inside the object's surface (it should be closed: holes let the outside in)",
            );
        }
        EffectorType::AlongSpline { along, spline } => {
            link(ui, "Spline", spline);
            choice_row(ui, "Mode", &mut along.mode, &e::AlongMode::ALL, |m| tr(m.label()));
            fraction_row(ui, "Start", &mut along.start);
            fraction_row(ui, "End", &mut along.end);
            check_row(ui, "Align", &mut along.align);
            hint_row(
                ui,
                "By Index spreads the clones along the spline; By Value puts each where its fields' value says",
            );
        }
        EffectorType::Delay(follow) => {
            follow_rows(ui, follow, true);
            hint_row(
                ui,
                "Put it last: the clones follow where the effectors before it put them, late; Position, Scale and Rotation say which parts",
            );
        }
        EffectorType::CopyFrom { copy, source } => {
            link(ui, "Source", source);
            choice_row(ui, "Mode", &mut copy.mode, &e::CopyMode::ALL, |m| tr(m.label()));
            attr_label(ui, "Offset", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut copy.offset).speed(0.1).range(-10_000..=10_000),
            );
            name_field(ui, &field, "Offset");
            ui.end_row();
            hint_row(
                ui,
                "Clone i takes the source Cloner's clone i + Offset; the source must come before it in the Object Manager",
            );
        }
    }
}

/// How something follows its target (a Delay effector's, a Delay layer's;
/// Average only for the effector).
fn follow_rows(ui: &mut Ui, follow: &mut grid4d_geom::follow::Follow, average: bool) {
    use grid4d_geom::follow::{Follow, FollowMode};
    let modes: &[FollowMode] = if average {
        &FollowMode::ALL
    } else {
        &[FollowMode::Blend, FollowMode::Spring]
    };
    choice_row(ui, "Mode", &mut follow.mode, modes, |m| tr(m.label()));
    fraction_row(ui, "Strength", &mut follow.strength);
    match follow.mode {
        FollowMode::Spring => fraction_row(ui, "Damping", &mut follow.damping),
        FollowMode::Average => bounded_count_row(ui, "Frames", &mut follow.frames, 1, Follow::MAX_FRAMES),
        FollowMode::Blend => {}
    }
}

/// The objects a Trails object traces (each with a remove button) and a
/// list of the document's other objects to add.
fn traced_rows(ui: &mut Ui, objects: &mut Vec<NodeId>, scene: &Scene) {
    let mut remove = None;
    for (index, &id) in objects.iter().enumerate() {
        attr_label(ui, if index == 0 { "Objects" } else { "" }, LABEL_WIDTH);
        let name = scene.get(id).map_or("(deleted)", |n| n.data.name.as_str());
        ui.horizontal(|ui| {
            ui.label(name);
            if ui
                .small_button(tr("×"))
                .on_hover_text(tr("Remove from the list"))
                .clicked()
            {
                remove = Some(index);
            }
        });
        ui.end_row();
    }
    if let Some(index) = remove {
        objects.remove(index);
    }
    attr_label(ui, if objects.is_empty() { "Objects" } else { "" }, LABEL_WIDTH);
    let mut added = None;
    egui::ComboBox::from_id_salt("grid4d.attr.trails.add")
        .selected_text(tr("Add…"))
        .width(FIELD_WIDTH + 40.0)
        .show_ui(ui, |ui| {
            // Built only while the list is open.
            scene.walk(&mut Vec::new(), |id, node, _, _| {
                if !objects.contains(&id) && ui.button(&node.data.name).clicked() {
                    added = Some(id);
                }
                true
            });
        });
    ui.end_row();
    if let Some(id) = added {
        objects.push(id);
    }
}

/// A Trails object's settings.
fn trails_rows(ui: &mut Ui, trails: &mut grid4d_scene::Trails) {
    use grid4d_scene::{TrailMode, Trails};
    choice_row(ui, "Mode", &mut trails.mode, &TrailMode::ALL, |m| tr(m.label()));
    match trails.mode {
        TrailMode::Paths => {
            check_row(ui, "Last Frames Only", &mut trails.last_frames);
            if trails.last_frames {
                bounded_count_row(ui, "Frames", &mut trails.frames, 1, Trails::MAX_FRAMES);
            }
            bounded_count_row(ui, "Step", &mut trails.step, 1, Trails::MAX_STEP);
        }
        TrailMode::Connect => check_row(ui, "Close", &mut trails.close),
    }
    check_row(ui, "Smooth", &mut trails.smooth);
    hint_row(
        ui,
        "Paths: where each object or clone has been (from the start frame on); Connect: one curve through them now",
    );
}

/// An effector's shared rows; `(random, moves)`: a Random effector's Seed,
/// and the Position, Scale and Rotation rows of effectors that use them.
fn effector_rows(ui: &mut Ui, k: &mut KeyRows, effector: &mut Effector, (random, moves): (bool, bool)) {
    strength_row(ui, k, &mut effector.strength);
    if random {
        bounded_count_row(ui, "Seed", &mut effector.seed, 0, 9_999_999);
    }
    if moves {
        effector_move_rows(ui, k, effector);
    }
    effector_colour_rows(ui, effector, random);
}

/// An effector's Position, Scale and Rotation.
fn effector_move_rows(ui: &mut Ui, k: &mut KeyRows, effector: &mut Effector) {
    check_row(ui, "Position", &mut effector.use_position);
    if effector.use_position {
        for (axis, label) in ["P . X", "P . Y", "P . Z"].into_iter().enumerate() {
            offset_row(ui, k, label, &mut effector.position[axis]);
        }
    }
    check_row(ui, "Scale", &mut effector.use_scale);
    if effector.use_scale {
        check_row(ui, "Uniform Scale", &mut effector.uniform_scale);
        let axes: &[(usize, &str)] = if effector.uniform_scale {
            &[(0, "Scale")]
        } else {
            &[(0, "S . X"), (1, "S . Y"), (2, "S . Z")]
        };
        for &(axis, label) in axes {
            signed_percent_row(ui, label, &mut effector.scale[axis]);
        }
    }
    check_row(ui, "Rotation", &mut effector.use_rotation);
    if effector.use_rotation {
        for (axis, label) in ["R . H", "R . P", "R . B"].into_iter().enumerate() {
            angle_row(ui, k, label, &mut effector.rotation[axis], -36_000.0..=36_000.0);
        }
    }
}

/// An effector's colour, weight and visibility, and where it works.
fn effector_colour_rows(ui: &mut Ui, effector: &mut Effector, random: bool) {
    check_row(ui, "Color", &mut effector.use_color);
    if effector.use_color && !random {
        attr_label(ui, "Effector Color", LABEL_WIDTH);
        widgets::colour_button(ui, &mut effector.color);
        ui.end_row();
    }
    signed_percent_row(ui, "Weight", &mut effector.weight);
    choice_row(
        ui,
        "Visibility",
        &mut effector.visibility,
        &grid4d_geom::effector::Visibility::ALL,
        |v| tr(v.label()),
    );
    hint_row(ui, "Where it works: its Fields tab (empty: everywhere)");
    ui.label("");
    ui.label(RichText::new(tr("Add it to a Cloner's Effectors")).color(p().text_dim));
    ui.end_row();
}

/// A field's settings (a field object's Object tab, or an inline layer's in
/// a Fields tab): its shape or source, then its remapping. `keyed_remap`:
/// the remap's Strength row gets its key button (a field object's own).
fn field_rows(ui: &mut Ui, k: &mut KeyRows, field: &mut Field, keyed_remap: bool) {
    match &mut field.kind {
        FieldKind::Shape(shape) => {
            let mut kind = shape.shape;
            choice_row(ui, "Shape", &mut kind, &FieldShape::ALL, |s| tr(s.label()));
            if kind != shape.shape {
                *shape = ShapeField { shape: kind, ..*shape };
            }
            if shape.shape != FieldShape::Radial {
                for (axis, label) in ["Size . X", "Size . Y", "Size . Z"].into_iter().enumerate() {
                    length_row(ui, k, label, &mut shape.size[axis]);
                }
            }
            match shape.shape {
                FieldShape::Torus => plain_length_row(ui, "Pipe Radius", &mut shape.pipe, 0.0),
                FieldShape::Radial => {
                    let mut none = KeyRows::default();
                    angle_row(ui, &mut none, "Start Angle", &mut shape.start, -36_000.0..=36_000.0);
                    angle_row(ui, &mut none, "End Angle", &mut shape.end, -36_000.0..=36_000.0);
                }
                FieldShape::Linear | FieldShape::Sphere | FieldShape::Box | FieldShape::Cylinder | FieldShape::Cone => {
                }
            }
            if !matches!(shape.shape, FieldShape::Linear | FieldShape::Radial) {
                percent_row(ui, &mut KeyRows::default(), "Fade", &mut shape.fade);
            }
            choice_row(
                ui,
                "Interpolation",
                &mut shape.interpolation,
                &FieldInterpolation::ALL,
                |i| tr(i.label()),
            );
        }
        FieldKind::Random(random) => bounded_count_row(ui, "Seed", &mut random.seed, 0, 9_999_999),
        FieldKind::Noise(noise) => {
            choice_row(ui, "Noise", &mut noise.noise, &NoiseType::ALL, |n| tr(n.label()));
            choice_row(ui, "Space", &mut noise.space, &NoiseSpace::ALL, |n| tr(n.label()));
            plain_length_row(ui, "Scale", &mut noise.scale, NoiseField::MIN_SCALE);
            for (axis, label) in [key("Relative X"), key("Relative Y"), key("Relative Z")]
                .into_iter()
                .enumerate()
            {
                unbounded_percent_row(ui, label, &mut noise.relative[axis], 0.01);
            }
            bounded_count_row(ui, "Octaves", &mut noise.octaves, 1, grid4d_geom::noise::MAX_OCTAVES);
            attr_label(ui, "Speed", LABEL_WIDTH);
            let field = ui
                .add_sized(
                    [FIELD_WIDTH, 19.0],
                    DragValue::new(&mut noise.speed).speed(0.01).range(-100.0..=100.0),
                )
                .on_hover_text(tr("Noise cells per second: the noise moves by itself"));
            name_field(ui, &field, "Speed");
            ui.end_row();
            bounded_count_row(ui, "Seed", &mut noise.seed, 0, 9_999_999);
        }
        FieldKind::Formula(formula) => formula_rows(ui, formula),
        FieldKind::Picture(picture) => {
            choice_row(
                ui,
                "Projection",
                &mut picture.projection,
                &PictureProjection::ALL,
                |p| tr(p.label()),
            );
            plain_length_row(ui, "Width", &mut picture.size.x, 0.0);
            plain_length_row(ui, "Height", &mut picture.size.y, 0.0);
            for (label, value) in [
                (key("Tiling U"), &mut picture.tiling.x),
                (key("Tiling V"), &mut picture.tiling.y),
                (key("Offset U"), &mut picture.offset.x),
                (key("Offset V"), &mut picture.offset.y),
            ] {
                attr_label(ui, label, LABEL_WIDTH);
                let field = ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(value).speed(0.01));
                name_field(ui, &field, label);
                ui.end_row();
            }
        }
    }
    remap_rows(ui, k, &mut field.remap, keyed_remap);
}

/// A texture of the document, or none.
fn texture_row(ui: &mut Ui, texture: &mut Option<grid4d_scene::TextureId>, scene: &Scene, hint: &str) {
    attr_label(ui, "Texture", LABEL_WIDTH);
    let textures = scene.textures();
    let name = texture
        .and_then(|id| textures.get(id))
        .map_or(tr("None"), |t| t.name.as_str());
    egui::ComboBox::from_id_salt("grid4d.attr.field.texture")
        .selected_text(name)
        .width(FIELD_WIDTH + 40.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(texture, None, tr("None"));
            for (id, picture) in textures.iter() {
                ui.selectable_value(texture, Some(id), &picture.name);
            }
        })
        .response
        .on_hover_text(tr(hint));
    ui.end_row();
}

/// The formula errors' messages as the interface translates them (the same
/// as `grid4d_geom::formula::ERROR_KEYS`; a test keeps them equal).
const FORMULA_ERRORS: [&str; 18] = [
    key("longer than {0} characters"),
    key("unexpected {0}"),
    key("`{0}` is not a number"),
    key("write `&&` for “and”"),
    key("write `||` for “or”"),
    key("write `==` to compare"),
    key("unexpected `{0}`"),
    key("expected `{0}`, found {1}"),
    key("nested too deeply"),
    key("the formula ends too soon"),
    key("`{0}` is a function: write `{0}(…)`"),
    key("unknown name `{0}`"),
    key("`{0}` takes one to three values, not {1}"),
    key("unknown function `{0}`"),
    key("`{0}` takes no values, not {1}"),
    key("`{0}` takes one value, not {1}"),
    key("`{0}` takes two values, not {1}"),
    key("`{0}` takes three values, not {1}"),
];

/// A Formula field's formula (checked as it is typed) and its Frequency.
fn formula_rows(ui: &mut Ui, formula: &mut FormulaField) {
    attr_label(ui, "Formula", LABEL_WIDTH);
    let mut text = formula.formula.source().to_owned();
    let field = ui
        .add_sized([FIELD_WIDTH * 1.8, 19.0], TextEdit::singleline(&mut text))
        .on_hover_text(tr(
            "Variables: x y z u v index count t frame value f pi; functions: sin cos min max clamp mix noise …",
        ));
    name_field(ui, &field, "Formula");
    if text != formula.formula.source() {
        *formula = FormulaField {
            frequency: formula.frequency,
            ..FormulaField::new(&text)
        };
    }
    ui.end_row();
    if let Some(error) = formula.formula.error() {
        let args: Vec<&dyn std::fmt::Display> = error.args.iter().map(|a| a as &dyn std::fmt::Display).collect();
        // Translated through the interface's own list of the messages.
        let text = FORMULA_ERRORS
            .iter()
            .find(|k| **k == error.key)
            .copied()
            .unwrap_or(error.key);
        let message = trf("Column {0}: {1}", &[&error.column, &trf(text, &args)]);
        ui.label("");
        ui.label(RichText::new(message).color(p().warning));
        ui.end_row();
    }
    attr_label(ui, "Frequency", LABEL_WIDTH);
    let field = ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(&mut formula.frequency).speed(0.01));
    name_field(ui, &field, "Frequency");
    ui.end_row();
}

/// A field's (or a Remap modifier's) remapping.
fn remap_rows(ui: &mut Ui, k: &mut KeyRows, remap: &mut Remap, keyed: bool) {
    check_row(ui, "Remap", &mut remap.enabled);
    if !remap.enabled {
        return;
    }
    let mut none = KeyRows::default();
    strength_row(ui, if keyed { k } else { &mut none }, &mut remap.strength);
    check_row(ui, "Invert", &mut remap.invert);
    percent_row(ui, &mut none, "Inner Offset", &mut remap.inner_offset);
    percent_row(ui, &mut none, "Outer Offset", &mut remap.outer_offset);
    signed_percent_row(ui, "Min", &mut remap.min);
    signed_percent_row(ui, "Max", &mut remap.max);
    check_row(ui, "Clamp Min", &mut remap.clamp_min);
    check_row(ui, "Clamp Max", &mut remap.clamp_max);
    let curve = matches!(remap.contour, Contour::Curve(_));
    let mut choice = match remap.contour {
        Contour::None => 0usize,
        Contour::Steps(_) => 1,
        Contour::Curve(_) => 2,
    };
    let options: &[usize] = if curve { &[0, 1, 2] } else { &[0, 1] };
    choice_row(ui, "Contour", &mut choice, options, |i| {
        tr(Contour::LABELS.get(i).copied().unwrap_or("None"))
    });
    remap.contour = match (choice, &remap.contour) {
        (1, Contour::Steps(n)) => Contour::Steps(*n),
        (1, _) => Contour::Steps(4),
        (2, contour) => contour.clone(),
        _ => Contour::None,
    };
    if let Contour::Steps(steps) = &mut remap.contour {
        bounded_count_row(ui, "Steps", steps, 2, 100);
    }
}

/// A modifier layer's settings.
fn modifier_rows(ui: &mut Ui, modifier: &mut Modifier) {
    match modifier {
        Modifier::Solid(value) => percent_row(ui, &mut KeyRows::default(), "Value", value),
        Modifier::Clamp { min, max } => {
            signed_percent_row(ui, "Min", min);
            signed_percent_row(ui, "Max", max);
        }
        Modifier::Remap(remap) => remap_rows(ui, &mut KeyRows::default(), remap, false),
        Modifier::Quantize(steps) => bounded_count_row(ui, "Steps", steps, 2, 100),
        Modifier::Invert => hint_row(ui, "1 − the value below"),
        Modifier::Delay(follow) => {
            follow_rows(ui, follow, false);
            hint_row(ui, "The value below, arriving late (effectors' lists)");
        }
        Modifier::Decay(rate) => {
            fraction_row(ui, "Rate", rate);
            hint_row(
                ui,
                "Jumps up with the value below and fades by the rate each second (effectors' lists)",
            );
        }
    }
}

/// A Vertex Map tag's rows: its name and where its weights come from.
fn vertex_map_rows(ui: &mut Ui, map: &mut grid4d_scene::VertexMap) {
    use grid4d_scene::MapSource;
    attr_label(ui, "Name", LABEL_WIDTH);
    let field = ui.add_sized([FIELD_WIDTH * 1.5, 19.0], TextEdit::singleline(&mut map.name));
    name_field(ui, &field, "Name");
    ui.end_row();
    let mut by_fields = matches!(map.source, MapSource::Fields(_));
    let was = by_fields;
    choice_row(ui, "Mode", &mut by_fields, &[false, true], |f| {
        if f { tr("Fields") } else { tr("Stored") }
    });
    if by_fields != was {
        map.source = if by_fields {
            MapSource::Fields(grid4d_scene::FieldList::default())
        } else {
            MapSource::Stored(None)
        };
    }
    if let MapSource::Stored(weights) = &map.source {
        let (count, set) = weights
            .as_ref()
            .map_or((0, 0), |w| (w.len(), w.iter().filter(|&&v| v > 0.0).count()));
        attr_label(ui, "Weights", LABEL_WIDTH);
        ui.label(trf("{0} points, {1} above 0", &[&count, &set]));
        ui.end_row();
    }
}

/// A Sculpt tag's rows: its switch, the levels each use shows and its
/// layers (the active one, switches, strengths, the active one's name). The
/// tag is copied only when something changed.
fn sculpt_rows(ui: &mut Ui, sculpt: &mut std::sync::Arc<grid4d_scene::Sculpt>) {
    let highest = u32::try_from(sculpt.highest()).unwrap_or(u32::MAX);
    let mut enabled = sculpt.enabled;
    let mut levels = [sculpt.edit, sculpt.view, sculpt.render].map(|l| u32::from(l).min(highest));
    let mut active = sculpt.active;
    let mut layers: Vec<(bool, f32)> = sculpt.layers.iter().map(|l| (l.enabled, l.strength)).collect();
    let mut name = sculpt.layers.get(active).map(|l| l.name.clone()).unwrap_or_default();

    check_row(ui, "Enabled", &mut enabled);
    attr_label(ui, "Levels", LABEL_WIDTH);
    ui.label(trf("{0} above the base mesh", &[&highest]));
    ui.end_row();
    for (label, value) in [key("Edit Level"), key("View Level"), key("Render Level")]
        .into_iter()
        .zip(&mut levels)
    {
        bounded_count_row(ui, label, value, 0, highest);
    }
    for (i, (layer, (on, strength))) in sculpt.layers.iter().zip(&mut layers).enumerate() {
        // The Base layer's name (`grid4d_scene::BASE_LAYER`) is shown translated.
        let shown = if i == 0 { tr("Base") } else { layer.name.as_str() };
        ui.radio_value(&mut active, i, shown);
        ui.horizontal(|ui| {
            let switch = ui.checkbox(on, "");
            name_field(ui, &switch, key("Layer Enabled"));
            let mut percent = *strength * 100.0;
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut percent).speed(0.5).range(0.0..=100.0).suffix(" %"),
            );
            name_field(ui, &field, "Strength");
            if field.changed() {
                *strength = percent / 100.0;
            }
        });
        ui.end_row();
    }
    if active > 0 {
        attr_label(ui, "Layer Name", LABEL_WIDTH);
        let field = ui.add_sized([FIELD_WIDTH * 1.5, 19.0], TextEdit::singleline(&mut name));
        name_field(ui, &field, "Layer Name");
        ui.end_row();
    }

    let [edit, view, render] = levels.map(|l| u8::try_from(l).unwrap_or(u8::MAX));
    let renamed = active > 0 && active == sculpt.active && sculpt.layers.get(active).is_some_and(|l| l.name != name);
    let changed = enabled != sculpt.enabled
        || [edit, view, render] != [sculpt.edit, sculpt.view, sculpt.render]
        || active != sculpt.active
        || renamed
        || sculpt
            .layers
            .iter()
            .zip(&layers)
            .any(|(l, &(on, s))| l.enabled != on || l.strength != s);
    if changed {
        let tag = std::sync::Arc::make_mut(sculpt);
        tag.enabled = enabled;
        tag.edit = edit;
        tag.view = view;
        tag.render = render;
        tag.active = active;
        for (layer, (on, strength)) in tag.layers.iter_mut().zip(layers) {
            layer.enabled = on;
            layer.strength = strength;
        }
        if renamed && let Some(layer) = tag.layers.get_mut(active) {
            layer.name = name;
        }
    }
}

/// A Sculpt tag's commands on object `id` (each one undo step).
fn sculpt_buttons(ui: &mut Ui, id: NodeId, sculpt: &grid4d_scene::Sculpt, tags: &[Tag], commands: &mut CommandQueue) {
    use crate::sculpting::SculptOp;
    use grid4d_geom::sculpt::MaskOp;
    let buttons: [(SculptOp, bool, &str); 6] = [
        (
            SculptOp::Subdivide,
            true,
            key("Adds a finer level above the highest; the Edit and View levels move to it"),
        ),
        (
            SculptOp::RemoveHighestLevel,
            sculpt.highest() > 0,
            key("Removes the highest level and the detail sculpted on it"),
        ),
        (
            SculptOp::ApplyToBase,
            true,
            key(
                "Moves the base mesh's points to where the layers' level-0 offsets put them; finer detail follows the surface",
            ),
        ),
        (
            SculptOp::BakeLevelToObject,
            true,
            key("Adds a polygon object holding the Edit level as it shows, without the tag"),
        ),
        (
            SculptOp::AddLayer,
            sculpt.layers.len() < grid4d_scene::MAX_SCULPT_LAYERS,
            key("Adds an empty layer and makes it the one the brushes change"),
        ),
        (
            SculptOp::RemoveLayer,
            sculpt.active > 0,
            key("Removes the active layer (the Base layer stays)"),
        ),
    ];
    ui.horizontal_wrapped(|ui| {
        for (op, enabled, hint) in buttons {
            if ui
                .add_enabled(enabled, Button::new(tr(op.label())))
                .on_hover_text(tr(hint))
                .clicked()
            {
                commands.push(EditorCommand::SculptCommand { node: id, op });
            }
        }
    });
    ui.separator();
    ui.label(tr("Mask"));
    ui.horizontal_wrapped(|ui| {
        let mut button = |ui: &mut Ui, op: SculptOp| {
            if ui.button(tr(op.label())).clicked() {
                commands.push(EditorCommand::SculptCommand { node: id, op });
            }
        };
        for op in [
            MaskOp::Invert,
            MaskOp::Clear,
            MaskOp::Grow,
            MaskOp::Shrink,
            MaskOp::Sharpen,
            MaskOp::Blur,
        ] {
            button(ui, SculptOp::Mask(op));
        }
        button(ui, SculptOp::FromSelection);
        button(ui, SculptOp::ToSelection);
        button(ui, SculptOp::ToMap(None));
        for (index, tag) in tags.iter().enumerate() {
            if let Tag::VertexMap(map) = tag
                && matches!(map.source, grid4d_scene::MapSource::Stored(_))
            {
                ui.push_id(index, |ui| {
                    ui.menu_button(&map.name, |ui| {
                        button(ui, SculptOp::FromMap(index));
                        button(ui, SculptOp::ToMap(Some(index)));
                    });
                });
            }
        }
    });
}

/// A Clone Selection tag's rows: its name and how many clones it holds.
fn clone_selection_rows(ui: &mut Ui, selection: &mut grid4d_scene::CloneSelection) {
    attr_label(ui, "Name", LABEL_WIDTH);
    let field = ui.add_sized([FIELD_WIDTH * 1.5, 19.0], TextEdit::singleline(&mut selection.name));
    name_field(ui, &field, "Name");
    ui.end_row();
    attr_label(ui, "Clones", LABEL_WIDTH);
    ui.horizontal(|ui| {
        ui.label(trf("{0} selected", &[&selection.clones.len()]));
        if !selection.clones.is_empty() && ui.small_button(tr("Clear")).clicked() {
            selection.clones = std::sync::Arc::new(grid4d_geom::BitSet::new());
        }
    });
    ui.end_row();
}

/// The name a layer shows in its list: its field object's, or its field's or
/// modifier's (translated); a map layer is an effector's Clone Selection.
fn layer_name(layer: &grid4d_scene::FieldLayer, scene: &Scene, effector: bool) -> String {
    match &layer.source {
        LayerSource::Object(id) => scene
            .get(*id)
            .map_or_else(|| tr("Missing object").to_owned(), |n| n.data.name.clone()),
        LayerSource::Map(name) if effector => trf("Clone Selection “{0}”", &[name]),
        LayerSource::Map(name) => trf("Vertex Map “{0}”", &[name]),
        LayerSource::Inline(_) | LayerSource::Modifier(_) => tr(layer.label().unwrap_or("Layer")).to_owned(),
    }
}

/// A field list's rows (a Fields tab's, a Vertex Map's): its layers from the
/// top (the last applied) to the bottom, each switched, blended and faded;
/// menus to add fields, Vertex Maps and modifiers; the selected layer's
/// settings below. `keys`: the key buttons of its first inline shape's Size
/// (an effector's); `show_values`: an effector's Show Values button.
fn field_list_rows(
    ui: &mut Ui,
    list: &mut grid4d_scene::FieldList,
    scene: &Scene,
    (keys, selected_out): (&mut KeyRows, &mut usize),
    mut show_values: Option<(NodeId, Option<NodeId>, &mut CommandQueue)>,
) {
    let mut selected = *selected_out;
    // An effector's map layers name its Cloner's Clone Selections.
    let effector = show_values.is_some();
    if list.layers.is_empty() {
        wide_hint_row(ui, "No fields: it works everywhere, fully");
    }
    let count = list.layers.len();
    let mut action: Option<(usize, i32)> = None;
    Grid::new("grid4d.attr.fields.list")
        .num_columns(6)
        .spacing([4.0, 3.0])
        .show(ui, |ui| {
            for index in (0..count).rev() {
                let Some(layer) = list.layers.get_mut(index) else {
                    continue;
                };
                let name = layer_name(layer, scene, effector);
                let on = ui.checkbox(&mut layer.enabled, "");
                name_field(ui, &on, "Enabled");
                let row = ui.selectable_label(selected == index, &name);
                if row.clicked() {
                    selected = index;
                }
                egui::ComboBox::from_id_salt(("grid4d.attr.fields.blend", index))
                    .width(78.0)
                    .selected_text(tr(layer.blend.label()))
                    .show_ui(ui, |ui| {
                        for blend in Blend::ALL {
                            ui.selectable_value(&mut layer.blend, blend, tr(blend.label()));
                        }
                    });
                let mut percent = layer.opacity * 100.0;
                let opacity = ui.add_sized(
                    [52.0, 19.0],
                    DragValue::new(&mut percent).speed(0.5).range(0.0..=100.0).suffix(" %"),
                );
                name_field(ui, &opacity, "Opacity");
                if opacity.changed() {
                    layer.opacity = percent / 100.0;
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    if ui
                        .add_enabled(index + 1 < count, Button::new("+"))
                        .on_hover_text(tr("Move up (applied later)"))
                        .clicked()
                    {
                        action = Some((index, 1));
                    }
                    if ui
                        .add_enabled(index > 0, Button::new("−"))
                        .on_hover_text(tr("Move down (applied earlier)"))
                        .clicked()
                    {
                        action = Some((index, -1));
                    }
                    if ui.button("×").on_hover_text(tr("Remove the layer")).clicked() {
                        action = Some((index, 0));
                    }
                });
                ui.end_row();
            }
        });
    match action {
        Some((index, 0)) if index < list.layers.len() => {
            list.layers.remove(index);
            selected = usize::MAX;
        }
        Some((index, 1)) if index + 1 < list.layers.len() => {
            list.layers.swap(index, index + 1);
            selected = index + 1;
        }
        Some((index, -1)) if index > 0 && index < list.layers.len() => {
            list.layers.swap(index, index - 1);
            selected = index - 1;
        }
        _ => {}
    }
    ui.horizontal(|ui| {
        ui.menu_button(tr("Add Field"), |ui| {
            for (label, field) in [
                (key("Linear"), Field::shape(FieldShape::Linear)),
                (key("Sphere"), Field::shape(FieldShape::Sphere)),
                (key("Box"), Field::shape(FieldShape::Box)),
                (key("Cylinder"), Field::shape(FieldShape::Cylinder)),
                (key("Cone"), Field::shape(FieldShape::Cone)),
                (key("Torus"), Field::shape(FieldShape::Torus)),
                (key("Radial"), Field::shape(FieldShape::Radial)),
                (key("Random"), Field::new(FieldKind::Random(RandomField::default()))),
                (key("Noise"), Field::new(FieldKind::Noise(NoiseField::default()))),
                (key("Formula"), Field::new(FieldKind::Formula(FormulaField::default()))),
            ] {
                if ui.button(tr(label)).clicked() {
                    let blend = list.next_blend();
                    list.layers
                        .push(grid4d_scene::FieldLayer::new(LayerSource::Inline(field), blend));
                    selected = list.layers.len() - 1;
                    ui.close();
                }
            }
            ui.separator();
            ui.label(RichText::new(tr("Field objects")).color(p().text_dim));
            let mut any = false;
            for (field_id, node) in scene.iter().filter(|(_, n)| n.data.kind.is_field()) {
                any = true;
                if ui.button(&node.data.name).clicked() {
                    let blend = list.next_blend();
                    list.layers
                        .push(grid4d_scene::FieldLayer::new(LayerSource::Object(field_id), blend));
                    selected = list.layers.len() - 1;
                    ui.close();
                }
            }
            if !any {
                ui.label(RichText::new(tr("None in the scene (Create › Field)")).color(p().text_dim));
            }
        });
        let (add, tip, name) = if effector {
            (
                key("Add Clone Selection"),
                key("A layer of the Cloner's Clone Selection, by its name: 1 on its clones, 0 elsewhere"),
                grid4d_scene::CloneSelection::DEFAULT_NAME,
            )
        } else {
            (
                key("Add Vertex Map"),
                key("A layer of the deformed object's Vertex Map, by its name"),
                grid4d_scene::VertexMap::DEFAULT_NAME,
            )
        };
        if ui.button(tr(add)).on_hover_text(tr(tip)).clicked() {
            let blend = list.next_blend();
            list.layers
                .push(grid4d_scene::FieldLayer::new(LayerSource::Map(name.to_owned()), blend));
            selected = list.layers.len() - 1;
        }
        ui.menu_button(tr("Add Modifier"), |ui| {
            for modifier in Modifier::defaults() {
                if ui.button(tr(modifier.label())).clicked() {
                    list.layers.push(grid4d_scene::FieldLayer::new(
                        LayerSource::Modifier(modifier),
                        Blend::Normal,
                    ));
                    selected = list.layers.len() - 1;
                    ui.close();
                }
            }
        });
        if let Some((id, preview, commands)) = show_values.as_mut() {
            let showing = *preview == Some(*id);
            if ui
                .add(Button::new(tr("Show Values")).selected(showing))
                .on_hover_text(tr(
                    "Colours the clones by the fields' value in the view (blue 0, yellow 1)",
                ))
                .clicked()
            {
                commands.push(EditorCommand::PreviewFields((!showing).then_some(*id)));
            }
        }
    });
    // The selected layer's settings.
    let first_shape = list.layers.iter().position(|l| {
        matches!(
            l.source,
            LayerSource::Inline(Field {
                kind: FieldKind::Shape(_),
                ..
            })
        )
    });
    if let Some(layer) = list.layers.get_mut(selected) {
        section_heading(ui, "Layer");
        Grid::new("grid4d.attr.fields.layer")
            .num_columns(3)
            .spacing([6.0, 4.0])
            .show(ui, |ui| match &mut layer.source {
                LayerSource::Inline(field) => {
                    let mut none = KeyRows::default();
                    let k = if first_shape == Some(selected) { keys } else { &mut none };
                    field_rows(ui, k, field, false);
                }
                LayerSource::Modifier(modifier) => modifier_rows(ui, modifier),
                LayerSource::Map(name) if effector => {
                    attr_label(ui, "Clone Selection", LABEL_WIDTH);
                    let field = ui.add_sized([FIELD_WIDTH * 1.5, 19.0], TextEdit::singleline(name));
                    name_field(ui, &field, "Clone Selection");
                    ui.end_row();
                    hint_row(
                        ui,
                        "The Cloner's Clone Selection of this name; without one: every clone",
                    );
                }
                LayerSource::Map(name) => {
                    attr_label(ui, "Vertex Map", LABEL_WIDTH);
                    let field = ui.add_sized([FIELD_WIDTH * 1.5, 19.0], TextEdit::singleline(name));
                    name_field(ui, &field, "Vertex Map");
                    ui.end_row();
                    hint_row(
                        ui,
                        "The deformed object's Vertex Map of this name; without one: everywhere",
                    );
                }
                LayerSource::Object(object) => {
                    attr_label(ui, "Field Object", LABEL_WIDTH);
                    let current = scene
                        .get(*object)
                        .map_or(key("Missing object"), |n| n.data.name.as_str());
                    egui::ComboBox::from_id_salt("grid4d.attr.fields.object")
                        .selected_text(tr(current))
                        .show_ui(ui, |ui| {
                            for (field_id, node) in scene.iter().filter(|(_, n)| n.data.kind.is_field()) {
                                ui.selectable_value(object, field_id, &node.data.name);
                            }
                        });
                    ui.end_row();
                    hint_row(ui, "Select the field object to change its shape");
                }
            });
    }
    *selected_out = selected;
}

/// An effector's Fields tab: its layers from the top (the last applied) to
/// the bottom, each switched, blended and faded here; the selected layer's
/// settings below; menus to add fields and modifiers. Edits go through the
/// object at the current frame like the Object tab's (its first inline
/// shape's Size keyed, where a 1.3 falloff's size was).
fn fields_tab(
    ui: &mut Ui,
    data: &mut NodeData,
    keying: Keying,
    scene: &Scene,
    id: NodeId,
    preview: Option<NodeId>,
    commands: &mut CommandQueue,
) -> Option<&'static str> {
    let frame = keying.frame;
    let shown = data.kind_at(frame).into_owned();
    let mut edited = shown.clone();
    let mut keys = KeyRows::new(data, &shown, frame);
    let selected_id = ui.make_persistent_id(("grid4d.attr.fields.selected", id));
    let mut selected: usize = ui.data(|d| d.get_temp(selected_id)).unwrap_or(usize::MAX);
    section_heading(ui, "Fields");
    // An effector's list is in its kind (its first shape's size keyed); a
    // deformer's on its node.
    let effector = edited.fields().is_some();
    let mut own = data.fields.clone();
    {
        let list = match edited.fields_mut() {
            Some(list) => list,
            None => &mut own,
        };
        field_list_rows(
            ui,
            list,
            scene,
            (&mut keys, &mut selected),
            effector.then_some((id, preview, &mut *commands)),
        );
    }
    ui.data_mut(|d| d.insert_temp(selected_id, selected));
    if edited != shown {
        data.set_kind_at(&edited, frame, keying.autokey);
    }
    if !effector && own != data.fields {
        data.fields = own;
    }
    let (param, click) = keys.clicked?;
    let param = Param::Object(param);
    Some(match click {
        KeyClick::Toggle => {
            data.toggle_key(param, frame);
            key("Set Key")
        }
        KeyClick::DeleteTrack => {
            data.delete_track(param, frame);
            key("Delete Track")
        }
    })
}

/// A dimmed line of text across the panel (outside a grid).
fn wide_hint_row(ui: &mut Ui, hint: &str) {
    ui.add(egui::Label::new(RichText::new(tr(hint)).color(p().text_dim)).wrap());
}

/// A change in percent that may be negative (a scale change: −50 % halves).
fn signed_percent_row(ui: &mut Ui, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    if ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut percent)
                .speed(0.5)
                .range(-100.0..=10_000.0)
                .suffix(" %"),
        )
        .changed()
    {
        *value = percent / 100.0;
    }
    ui.end_row();
}

/// Whether Linear and Grid Array values count per step or to the end.
fn step_mode_row(ui: &mut Ui, mode: &mut StepMode) {
    attr_label(ui, "Spacing", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.cloner.step")
        .selected_text(tr(mode.label()))
        .show_ui(ui, |ui| {
            for option in StepMode::ALL {
                ui.selectable_value(mode, option, tr(option.label()));
            }
        });
    ui.end_row();
}

/// Every deformer's box: its Size and Mode.
fn box_rows(ui: &mut Ui, k: &mut KeyRows, size: &mut glam::Vec3, mode: &mut DeformerMode) {
    for (axis, label) in ["Size . X", "Size . Y", "Size . Z"].into_iter().enumerate() {
        length_row(ui, k, label, &mut size[axis]);
    }
    attr_label(ui, "Mode", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.deformer.mode")
        .selected_text(tr(mode.label()))
        .show_ui(ui, |ui| {
            for option in DeformerMode::ALL {
                ui.selectable_value(mode, option, tr(option.label()));
            }
        });
    ui.end_row();
}

/// A Taper's or Bulge's strength, in percent (negative values allowed).
fn strength_row(ui: &mut Ui, k: &mut KeyRows, value: &mut f32) {
    attr_label(ui, "Strength", LABEL_WIDTH);
    let mut shown = *value * 100.0;
    if ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut shown)
                .speed(0.5)
                .range(-10_000.0..=10_000.0)
                .suffix(" %"),
        )
        .changed()
    {
        *value = shown / 100.0;
    }
    k.button(ui, "Strength");
    ui.end_row();
}

/// A Taper's or Bulge's Curvature and Fillet.
fn shape_rows(ui: &mut Ui, k: &mut KeyRows, shape: &mut Shape) {
    scale_row(ui, k, "Curvature", &mut shape.curvature);
    check_row(ui, "Fillet", &mut shape.fillet);
}

/// The Fit to Parent button and a short hint.
fn fit_row(ui: &mut Ui, k: &mut KeyRows, hint: &str) {
    ui.label("");
    if ui
        .button(tr("Fit to Parent"))
        .on_hover_text(tr("Size the box to the parent and centre it there"))
        .clicked()
    {
        k.fit_to_parent = true;
    }
    ui.end_row();
    ui.label("");
    // Wrapped at a field's width or so: a long translation must not widen
    // the column and push the key buttons out of sight.
    ui.vertical(|ui| {
        ui.set_max_width(FIELD_WIDTH * 1.5);
        ui.add(egui::Label::new(RichText::new(tr(hint)).color(p().text_dim)).wrap());
    });
    ui.end_row();
}

/// A dim line of help under a deformer's rows.
fn hint_row(ui: &mut Ui, hint: &str) {
    ui.label("");
    ui.vertical(|ui| {
        ui.set_max_width(FIELD_WIDTH * 1.5);
        ui.add(egui::Label::new(RichText::new(tr(hint)).color(p().text_dim)).wrap());
    });
    ui.end_row();
}

/// A length that is not animated (no key button).
fn plain_length_row(ui: &mut Ui, label: &str, value: &mut f32, min: f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        widgets::length(ui, value)
            .speed(1.0)
            .range(min..=1_000_000.0)
            .max_decimals(2),
    );
    name_field(ui, &field, label);
    ui.end_row();
}

/// An angle that is not animated, stored in radians, edited in degrees.
fn plain_angle_row(ui: &mut Ui, label: &str, radians: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut value = radians.to_degrees();
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut value)
            .speed(0.5)
            .range(-36_000.0..=36_000.0)
            .suffix("°"),
    );
    if field.changed() {
        *radians = value.to_radians();
    }
    name_field(ui, &field, label);
    ui.end_row();
}

/// The Wrap deformer's rows.
fn wrap_rows(ui: &mut Ui, k: &mut KeyRows, wrap: &mut Wrap) {
    choice_row(ui, "Shape", &mut wrap.shape, &WrapShape::ALL, |s| tr(s.label()));
    plain_length_row(ui, "Width", &mut wrap.width, 0.01);
    plain_length_row(ui, "Height", &mut wrap.height, 0.0);
    length_row(ui, k, "Radius", &mut wrap.radius);
    angle_row(ui, k, "Start Angle", &mut wrap.start, -36_000.0..=36_000.0);
    angle_row(ui, k, "End Angle", &mut wrap.end, -36_000.0..=36_000.0);
    percent_row(ui, k, "Strength", &mut wrap.strength);
    hint_row(ui, "Wraps its parent's subtree round a cylinder or a sphere");
}

/// The Follow Spline deformer's rows (the Spline link is drawn before).
fn follow_spline_rows(ui: &mut Ui, k: &mut KeyRows, follow: &mut FollowSpline) {
    choice_row(ui, "Axis", &mut follow.axis, &AxisDirection::ALL, AxisDirection::label);
    choice_row(ui, "Fit", &mut follow.fit, &PathFit::ALL, |f| tr(f.label()));
    unbounded_key_percent_row(ui, k, "Path Offset", &mut follow.offset);
    percent_row(ui, k, "Strength", &mut follow.strength);
    hint_row(ui, "Lays its parent's subtree along the spline");
}

/// A fraction shown in percent, negative or above 100 % too, with a key button.
fn unbounded_key_percent_row(ui: &mut Ui, k: &mut KeyRows, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut percent)
            .speed(0.5)
            .range(-10_000.0..=10_000.0)
            .suffix(" %"),
    );
    if field.changed() {
        *value = percent / 100.0;
    }
    name_field(ui, &field, label);
    k.button(ui, label);
    ui.end_row();
}

/// The Displace deformer's rows.
fn displace_rows(
    ui: &mut Ui,
    k: &mut KeyRows,
    displace: &mut Displace,
    texture: &mut Option<grid4d_scene::TextureId>,
    scene: Option<&Scene>,
) {
    choice_row(ui, "Source", &mut displace.source, &DisplaceSource::ALL, |s| {
        tr(s.label())
    });
    match displace.source {
        DisplaceSource::Texture => {
            if let Some(scene) = scene {
                attr_label(ui, "Texture", LABEL_WIDTH);
                let textures = scene.textures();
                let name = texture
                    .and_then(|id| textures.get(id))
                    .map_or(tr("None"), |t| t.name.as_str());
                egui::ComboBox::from_id_salt("grid4d.attr.displace.texture")
                    .selected_text(name)
                    .width(FIELD_WIDTH + 40.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(texture, None, tr("None"));
                        for (id, picture) in textures.iter() {
                            ui.selectable_value(texture, Some(id), &picture.name);
                        }
                    })
                    .response
                    .on_hover_text(tr("Its brightness moves the points; add one in the Texture Manager"));
                ui.end_row();
            }
            choice_row(ui, "Mapping", &mut displace.mapping, &DisplaceMapping::ALL, |m| {
                tr(m.label())
            });
        }
        DisplaceSource::Noise => {
            plain_length_row(ui, "Noise Scale", &mut displace.noise_scale, Displace::MIN_NOISE_SCALE);
            bounded_count_row(ui, "Octaves", &mut displace.octaves, 1, Displace::MAX_OCTAVES);
            big_count_row(ui, "Seed", &mut displace.seed, 0, 99_999);
        }
    }
    length_row(ui, k, "Height", &mut displace.height);
    fraction_row(ui, "Mid Level", &mut displace.mid);
    choice_row(ui, "Direction", &mut displace.direction, &DisplaceDirection::ALL, |d| {
        tr(d.label())
    });
    percent_row(ui, k, "Strength", &mut displace.strength);
    hint_row(ui, "Moves its parent's subtree's points by noise or a picture");
}

/// The Explode deformer's rows.
fn explode_rows(ui: &mut Ui, k: &mut KeyRows, explode: &mut Explode) {
    percent_row(ui, k, "Strength", &mut explode.strength);
    plain_length_row(ui, "Distance", &mut explode.distance, 0.0);
    fraction_row(ui, "Variation", &mut explode.variation);
    plain_angle_row(ui, "Spin", &mut explode.spin);
    scale_percent_row(ui, "End Size", &mut explode.end_size);
    big_count_row(ui, "Seed", &mut explode.seed, 0, 99_999);
    hint_row(
        ui,
        "Flings its parent's subtree's polygons apart; animate Strength from 0 to 100 %",
    );
}

/// The FFD's box, grid and Reset Lattice: Size scales the lattice, a new grid
/// (or Reset) puts it back on its regular grid, its selection cleared.
fn ffd_rows(
    ui: &mut Ui,
    k: &mut KeyRows,
    ffd: &mut Ffd,
    lattice: &mut SplineHandle,
    components: &mut grid4d_scene::Components,
) {
    let (size, grid) = (ffd.size, ffd.grid);
    box_rows(ui, k, &mut ffd.size, &mut ffd.mode);
    for (axis, label) in [key("Grid Points X"), key("Grid Points Y"), key("Grid Points Z")]
        .into_iter()
        .enumerate()
    {
        bounded_count_row(ui, label, &mut ffd.grid[axis], Ffd::MIN_GRID, Ffd::MAX_GRID);
    }
    ui.label("");
    let reset = ui
        .button(tr("Reset Lattice"))
        .on_hover_text(tr("Put every lattice point back on its grid"))
        .clicked();
    ui.end_row();
    if reset || ffd.grid != grid {
        *lattice = SplineHandle::new(grid4d_geom::spline::Spline::new(
            SplineType::Linear,
            ffd.grid_points(),
            false,
        ));
        *components = grid4d_scene::Components::default();
    } else if ffd.size != size {
        let points = grid4d_geom::deform::scale_lattice(&lattice.spline().points, size, ffd.size);
        *lattice = lattice.edited(|s| s.points = points);
    }
    fit_row(ui, k, "Points mode edits the lattice");
}

/// The Bend deformer's parameters and its Fit to Parent button.
fn bend_rows(ui: &mut Ui, k: &mut KeyRows, bend: &mut Bend) {
    box_rows(ui, k, &mut bend.size, &mut bend.mode);
    angle_row(ui, k, "Strength", &mut bend.strength, -36_000.0..=36_000.0);
    angle_row(ui, k, "Angle", &mut bend.angle, -36_000.0..=36_000.0);
    check_row(ui, "Keep Y-Axis Length", &mut bend.keep_length);
    attr_label(ui, "Origin", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.bend.origin")
        .selected_text(tr(bend.origin.label()))
        .show_ui(ui, |ui| {
            for origin in BendOrigin::ALL {
                ui.selectable_value(&mut bend.origin, origin, tr(origin.label()));
            }
        });
    ui.end_row();
    fit_row(ui, k, "Bends its parent's subtree");
}

/// The Loft generator's Object and Caps parameters.
fn loft_rows(ui: &mut Ui, loft: &mut Loft) {
    for (label, value) in [
        (key("Subdivision U"), &mut loft.subdivision_u),
        (key("Subdivision V"), &mut loft.subdivision_v),
    ] {
        bounded_count_row(ui, label, value, Loft::MIN_SUBDIVISION, Loft::MAX_SUBDIVISION);
    }
    check_row(ui, "Organic Form", &mut loft.organic);
    check_row(ui, "Per Segment", &mut loft.per_segment);
    check_row(ui, "Loop", &mut loft.looped);
    check_row(ui, "Linear Interpolation", &mut loft.linear);
    check_row(ui, "Reverse Normals", &mut loft.reverse_normals);
    ui.label("");
    ui.label(RichText::new(tr("Caps")).strong());
    ui.end_row();
    cap_rows(ui, &mut loft.start_cap, &mut loft.end_cap, &mut loft.cap_type);
    ui.label("");
    ui.label(RichText::new(tr("A skin over its child splines")).color(p().text_dim));
    ui.end_row();
}

/// The Symmetry's rows (`docs/reference/generator-symmetry-instance-join.md`).
fn symmetry_rows(ui: &mut Ui, symmetry: &mut Symmetry) {
    attr_label(ui, "Mirror Plane", LABEL_WIDTH);
    let label = |plane: MirrorPlane| match plane {
        MirrorPlane::Xy => "XY",
        MirrorPlane::Zy => "ZY",
        MirrorPlane::Xz => "XZ",
    };
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.symmetry.plane")
        .selected_text(label(symmetry.plane))
        .show_ui(ui, |ui| {
            for plane in MirrorPlane::ALL {
                ui.selectable_value(&mut symmetry.plane, plane, label(plane));
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_label(tr("Mirror Plane")));
    ui.end_row();
    check_row(ui, "Weld Points", &mut symmetry.weld);
    attr_label(ui, "Tolerance", LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        widgets::length(ui, &mut symmetry.tolerance)
            .speed(0.01)
            .range(0.0..=Symmetry::MAX_TOLERANCE)
            .max_decimals(3),
    );
    ui.end_row();
    check_row(ui, "Hold Points on Plane", &mut symmetry.hold);
    check_row(ui, "Flip", &mut symmetry.flip);
    ui.label("");
    ui.label(RichText::new(tr("Its children and their mirror image")).color(p().text_dim));
    ui.end_row();
}

/// The Join's rows (`docs/reference/generator-symmetry-instance-join.md`).
fn join_rows(ui: &mut Ui, join: &mut Join) {
    check_row(ui, "Weld", &mut join.weld);
    attr_label(ui, "Tolerance", LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        widgets::length(ui, &mut join.tolerance)
            .speed(0.01)
            .range(0.0..=Join::MAX_TOLERANCE)
            .max_decimals(3),
    );
    ui.end_row();
    ui.label("");
    ui.label(RichText::new(tr("Its children as one mesh")).color(p().text_dim));
    ui.end_row();
}

/// The Spline Boolean's rows (`docs/reference/generator-spline-boolean.md`).
fn spline_boolean_rows(ui: &mut Ui, settings: &mut SplineBoolean) {
    attr_label(ui, "Mode", LABEL_WIDTH);
    let label = |mode: SplineBooleanMode| match mode {
        SplineBooleanMode::Union => key("Union"),
        SplineBooleanMode::Subtract => key("Subtract"),
        SplineBooleanMode::Intersect => key("Intersect"),
        SplineBooleanMode::Exclusive => key("Exclusive"),
    };
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.spline_boolean.mode")
        .selected_text(tr(label(settings.mode)))
        .show_ui(ui, |ui| {
            for mode in SplineBooleanMode::ALL {
                ui.selectable_value(&mut settings.mode, mode, tr(label(mode)));
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_label(tr("Mode")));
    ui.end_row();
    attr_label(ui, "Plane", LABEL_WIDTH);
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.spline_boolean.plane")
        .selected_text(settings.plane.label())
        .show_ui(ui, |ui| {
            for plane in SplinePlane::ALL {
                ui.selectable_value(&mut settings.plane, plane, plane.label());
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_label(tr("Plane")));
    ui.end_row();
    ui.label("");
    ui.label(RichText::new(tr("Combines its child splines as flat shapes")).color(p().text_dim));
    ui.end_row();
}

/// The Reduce's rows (`docs/reference/generator-reduce.md`).
fn reduce_rows(ui: &mut Ui, k: &mut KeyRows, reduce: &mut Reduce) {
    percent_row(ui, k, "Keep", &mut reduce.keep);
    check_row(ui, "Keep Borders", &mut reduce.keep_borders);
    check_row(ui, "Keep UV Seams", &mut reduce.keep_seams);
    check_row(ui, "Keep Hard Edges", &mut reduce.keep_hard);
    check_row(ui, "Children Together", &mut reduce.together);
    ui.label("");
    ui.label(RichText::new(tr("Its children with fewer polygons")).color(p().text_dim));
    ui.end_row();
}

/// The Boolean's rows (`docs/reference/generator-boolean.md`), and what it
/// has to say about its result.
fn boolean_rows(ui: &mut Ui, boolean: &mut Boolean, note: Option<GeneratorNote>) {
    attr_label(ui, "Mode", LABEL_WIDTH);
    let label = |mode: BooleanMode| match mode {
        BooleanMode::Union => key("Union"),
        BooleanMode::Subtract => key("Subtract"),
        BooleanMode::Intersect => key("Intersect"),
        BooleanMode::Without => key("Without"),
    };
    let combo = egui::ComboBox::from_id_salt("grid4d.attr.boolean.mode")
        .selected_text(tr(label(boolean.mode)))
        .show_ui(ui, |ui| {
            for mode in BooleanMode::ALL {
                ui.selectable_value(&mut boolean.mode, mode, tr(label(mode)));
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_label(tr("Mode")));
    ui.end_row();
    check_row(ui, "Merge Faces", &mut boolean.merge_faces);
    check_row(ui, "Select Cut Edges", &mut boolean.select_cut_edges);
    check_row(ui, "Hard Cut Edges", &mut boolean.hard_cut_edges);
    attr_label(ui, "Weld", LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        widgets::length(ui, &mut boolean.weld)
            .speed(0.01)
            .range(0.0..=Boolean::MAX_WELD)
            .max_decimals(3),
    );
    ui.end_row();
    ui.label("");
    let (text, colour) = match note {
        None => (tr("Combines its first two children as solids"), p().text_dim),
        Some(GeneratorNote::MissingInput) => (
            tr("Needs two children with surfaces: the first is shown as it is"),
            p().warning,
        ),
        Some(GeneratorNote::NotANumber) => (
            tr("A child has a point that is not a number: the first is shown as it is"),
            p().warning,
        ),
        Some(GeneratorNote::TooLarge) => (
            tr("The result would be too large: the first child is shown as it is"),
            p().warning,
        ),
    };
    // Wrapped like the deformers' hints: a long note must not widen the column.
    ui.vertical(|ui| {
        ui.set_max_width(FIELD_WIDTH * 1.5);
        ui.add(egui::Label::new(RichText::new(text).color(colour)).wrap());
    });
    ui.end_row();
}

/// A scale factor (1.0 = 100 %, never negative) edited in percent.
fn scale_row(ui: &mut Ui, k: &mut KeyRows, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut shown = *value * 100.0;
    if ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut shown)
                .speed(0.5)
                .range(0.0..=100_000.0)
                .suffix(" %"),
        )
        .changed()
    {
        *value = shown / 100.0;
    }
    k.button(ui, label);
    ui.end_row();
}

/// Start / End Cap and Caps Type (Extrude, Lathe, Sweep, Loft).
fn cap_rows(ui: &mut Ui, start: &mut bool, end: &mut bool, cap_type: &mut CapType) {
    check_row(ui, "Start Cap", start);
    check_row(ui, "End Cap", end);
    attr_label(ui, "Caps Type", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.caps.type")
        .selected_text(tr(cap_type.label()))
        .show_ui(ui, |ui| {
            for option in CapType::ALL {
                ui.selectable_value(cap_type, option, tr(option.label()));
            }
        });
    ui.end_row();
}

/// A note when another Sky or Environment surrounds the scene instead of the
/// one shown (the first visible one in the Object Manager does).
fn unused_surround_note(ui: &mut Ui, links: Option<(&Scene, NodeId)>) {
    let Some((scene, id)) = links else {
        return;
    };
    let mut used = None;
    let mut stack = Vec::new();
    scene.walk(&mut stack, |node_id, node, _, _| {
        if used.is_some() || !node.data.visible_in_editor || !node.data.enabled {
            return false;
        }
        if node.data.kind.is_surround() {
            used = Some(node_id);
            return false;
        }
        true
    });
    if used.is_some_and(|used| used != id) {
        ui.label(RichText::new(tr("Not used: another sky or environment is above it.")).color(p().text_dim));
        ui.end_row();
    }
}

/// An intensity in percent (0 – 10 000 %) with its key button.
fn intensity_row(ui: &mut Ui, k: &mut KeyRows, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut percent)
            .speed(1.0)
            .range(0.0..=Sky::MAX_INTENSITY * 100.0)
            .suffix(" %"),
    );
    name_field(ui, &field, label);
    if field.changed() {
        *value = percent / 100.0;
    }
    k.button(ui, label);
    ui.end_row();
}

/// A Sky's settings (`docs/reference/render-environment.md`).
fn sky_rows(ui: &mut Ui, k: &mut KeyRows, sky: &mut Sky) {
    attr_label(ui, "Sun Direction", LABEL_WIDTH);
    egui::ComboBox::from_id_salt("grid4d.attr.sky.placement")
        .selected_text(tr(sky.placement.label()))
        .show_ui(ui, |ui| {
            for option in SunPlacement::ALL {
                ui.selectable_value(&mut sky.placement, option, tr(option.label()));
            }
        });
    ui.end_row();
    if sky.placement == SunPlacement::Angles {
        angle_row(ui, k, "Elevation", &mut sky.elevation, -10.0..=90.0);
        angle_row(ui, k, "Azimuth", &mut sky.azimuth, 0.0..=360.0);
    }
    attr_label(ui, "Turbidity", LABEL_WIDTH);
    let field = ui
        .add_sized(
            [FIELD_WIDTH, 19.0],
            DragValue::new(&mut sky.turbidity)
                .speed(0.05)
                .range(Sky::MIN_TURBIDITY..=Sky::MAX_TURBIDITY)
                .max_decimals(2),
        )
        .on_hover_text(tr("Haze: 2 a clear mountain sky, 3 a clear day, 6 – 10 hazy"));
    name_field(ui, &field, "Turbidity");
    k.button(ui, "Turbidity");
    ui.end_row();
    intensity_row(ui, k, "Intensity", &mut sky.intensity);
    check_row(ui, "Sun", &mut sky.sun);
    if sky.sun {
        attr_label(ui, "Sun Size", LABEL_WIDTH);
        let field = ui
            .add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut sky.sun_size)
                    .speed(0.05)
                    .range(Sky::MIN_SUN_SIZE..=Sky::MAX_SUN_SIZE)
                    .suffix(" ×"),
            )
            .on_hover_text(tr("Relative to the real sun: larger gives softer shadows"));
        name_field(ui, &field, "Sun Size");
        ui.end_row();
        intensity_row(ui, k, "Sun Intensity", &mut sky.sun_intensity);
    }
    check_row(ui, "Visible to Camera", &mut sky.visible);
}

/// An Environment's settings: its picture (one of the document's textures),
/// intensity, turn and visibility.
fn environment_rows(ui: &mut Ui, k: &mut KeyRows, environment: &mut Environment, scene: Option<&Scene>) {
    if let Some(scene) = scene {
        attr_label(ui, "Texture", LABEL_WIDTH);
        let textures = scene.textures();
        let name = environment
            .texture
            .and_then(|id| textures.get(id))
            .map_or(tr("None"), |t| t.name.as_str());
        let combo = egui::ComboBox::from_id_salt("grid4d.attr.environment.texture")
            .selected_text(name)
            .width(FIELD_WIDTH + 40.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut environment.texture, None, tr("None"));
                for (id, texture) in textures.iter() {
                    ui.selectable_value(&mut environment.texture, Some(id), &texture.name);
                }
            });
        combo.response.on_hover_text(tr(
            "An equirectangular picture (2 : 1), best an HDR or EXR; add one in the Texture Manager",
        ));
        ui.end_row();
    }
    intensity_row(ui, k, "Intensity", &mut environment.intensity);
    angle_row(ui, k, "Rotation", &mut environment.rotation, -360.0..=360.0);
    check_row(ui, "Visible to Camera", &mut environment.visible);
}

fn check_row(ui: &mut Ui, label: &str, value: &mut bool) {
    attr_label(ui, label, LABEL_WIDTH);
    let field = ui.checkbox(value, "");
    name_field(ui, &field, label);
    ui.end_row();
}

/// A joint: how the bones to the joints below it are drawn.
fn joint_rows(ui: &mut Ui, k: &mut KeyRows, joint: &mut grid4d_scene::Joint) {
    use grid4d_scene::{BoneStyle, Joint};
    choice_row(ui, "Bone", &mut joint.bone, &BoneStyle::ALL, |b| tr(b.label()));
    if joint.bone == BoneStyle::Filled {
        let mut automatic = joint.thickness.is_none();
        check_row(ui, "Automatic Thickness", &mut automatic);
        if automatic {
            joint.thickness = None;
        } else {
            let thickness = joint.thickness.get_or_insert(5.0);
            length_row(ui, k, "Thickness", thickness);
            *thickness = thickness.clamp(0.0, Joint::MAX_THICKNESS);
        }
    }
}

fn walk_rows(ui: &mut Ui, options: &mut WalkOptions) {
    check_row(ui, "Stop at Selections", &mut options.stop_at_selections);
    check_row(ui, "Stop at Non-Quads", &mut options.stop_at_non_quads);
    check_row(ui, "Stop at Poles", &mut options.stop_at_poles);
}

/// The document's sound on the project page (see
/// `docs/reference/animation-sound.md`).
fn sound_settings(ui: &mut Ui, doc: &mut Document, player: &Player, commands: &mut CommandQueue) {
    section_heading(ui, "Sound");
    let Some(sound) = &mut doc.sound else {
        if ui
            .button(tr("Add Sound…"))
            .on_hover_text(tr("Time the animation to a sound: WAV, AIFF, MP3, FLAC or Ogg Vorbis"))
            .clicked()
        {
            commands.push(EditorCommand::AddSound);
        }
        return;
    };
    let status = player.status();
    Grid::new("grid4d.attr.sound")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            attr_label(ui, "File", LABEL_WIDTH);
            let name = ui.add(egui::Label::new(sound.source.file_name()).truncate());
            match Player::file(sound) {
                Some(path) => name.on_hover_text(path.display().to_string()),
                None => name.on_hover_text(tr("Kept inside the document")),
            };
            ui.end_row();

            attr_label(ui, "Start", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut sound.start)
                    .speed(0.25)
                    .range(-Sound::MAX_START..=Sound::MAX_START)
                    .suffix(" F"),
            );
            name_field(ui, &field, "Start");
            ui.end_row();
            attr_label(ui, "Sound Volume", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut sound.volume)
                    .speed(0.5)
                    .range(0..=Sound::MAX_VOLUME)
                    .suffix(" %"),
            );
            name_field(ui, &field, "Sound Volume");
            ui.end_row();

            attr_label(ui, "Length", LABEL_WIDTH);
            match status {
                Status::Ready(data) => {
                    let seconds = data.seconds();
                    let frames = (seconds * f64::from(doc.time.fps())).ceil();
                    ui.label(trf("{0} s · {1} frames", &[&format!("{seconds:.2}"), &frames]));
                }
                Status::None | Status::Loading => {
                    ui.label(RichText::new(tr("Loading the sound…")).color(p().text_dim));
                }
                Status::Missing => {
                    ui.label(RichText::new(tr("The file is missing")).color(p().record));
                }
                Status::Failed(why) => {
                    ui.label(RichText::new(why).color(p().record));
                }
            }
            ui.end_row();
        });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Replace…")).clicked() {
            commands.push(EditorCommand::AddSound);
        }
        if Player::file(sound).is_some() {
            if ui
                .button(tr("Embed"))
                .on_hover_text(tr("Keep the sound inside the document"))
                .clicked()
            {
                commands.push(EditorCommand::EmbedSound);
            }
        } else if ui
            .button(tr("Unembed…"))
            .on_hover_text(tr("Write the sound to a file and link it"))
            .clicked()
        {
            commands.push(EditorCommand::UnembedSound);
        }
        if ui.button(tr("Remove")).clicked() {
            commands.push(EditorCommand::RemoveSound);
        }
        if ui
            .add_enabled(
                matches!(status, Status::Ready(_)),
                Button::new(tr("Fit Range to Sound")),
            )
            .on_hover_text(tr("End the document's range where the sound ends"))
            .clicked()
        {
            commands.push(EditorCommand::FitRangeToSound);
        }
    });
}

fn project_settings(ui: &mut Ui, doc: &mut Document, player: &Player, commands: &mut CommandQueue) {
    ui.label(
        RichText::new(trf("Project [{0}]", &[&doc.name]))
            .strong()
            .color(p().text_strong),
    );
    section_heading(ui, "Project Settings");
    let time = &mut doc.time;
    Grid::new("grid4d.attr.project")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            attr_label(ui, "Name", LABEL_WIDTH);
            let field = ui.add(TextEdit::singleline(&mut doc.name).desired_width(f32::INFINITY));
            name_field(ui, &field, "Name");
            ui.end_row();

            attr_label(ui, "FPS", LABEL_WIDTH);
            let mut fps = time.fps();
            let field = ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(&mut fps).range(1..=240));
            name_field(ui, &field, "FPS");
            if field.changed() {
                time.set_fps(fps);
            }
            ui.end_row();

            let (mut start, mut end) = (time.start(), time.end());
            attr_label(ui, "Minimum Time", LABEL_WIDTH);
            let field = ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(&mut start).suffix(" F"));
            name_field(ui, &field, "Minimum Time");
            let changed_start = field.changed();
            ui.end_row();
            attr_label(ui, "Maximum Time", LABEL_WIDTH);
            let field = ui.add_sized([FIELD_WIDTH, 19.0], DragValue::new(&mut end).suffix(" F"));
            name_field(ui, &field, "Maximum Time");
            let changed_end = field.changed();
            ui.end_row();
            if changed_start || changed_end {
                time.set_range(start, end);
            }

            check_row(ui, "Loop Playback", &mut time.looping);

            attr_label(ui, key("Objects"), LABEL_WIDTH);
            ui.label(doc.scene.len().to_string());
            ui.end_row();
        });
    sound_settings(ui, doc, player, commands);
    section_heading(ui, "Simulation");
    let simulation = &mut doc.simulation;
    Grid::new("grid4d.attr.simulation")
        .num_columns(2)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            check_row(ui, "Enabled", &mut simulation.enabled);
            for (axis, label) in [key("Gravity . X"), key("Gravity . Y"), key("Gravity . Z")]
                .into_iter()
                .enumerate()
            {
                attr_label(ui, label, LABEL_WIDTH);
                let field = ui.add_sized(
                    [FIELD_WIDTH, 19.0],
                    widgets::length_per(ui, &mut simulation.gravity[axis], "/s²").speed(1.0),
                );
                name_field(ui, &field, label);
                ui.end_row();
            }
            bounded_count_row(
                ui,
                "Steps per Frame",
                &mut simulation.steps_per_frame,
                1,
                SimulationSettings::MAX_STEPS,
            );
            bounded_count_row(
                ui,
                "Solver Iterations",
                &mut simulation.solver_iterations,
                1,
                SimulationSettings::MAX_ITERATIONS,
            );
            attr_label(ui, "Time Scale", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut simulation.time_scale)
                    .speed(0.01)
                    .range(SimulationSettings::MIN_TIME_SCALE..=SimulationSettings::MAX_TIME_SCALE),
            );
            name_field(ui, &field, "Time Scale");
            ui.end_row();
            attr_label(ui, "Cache Memory", LABEL_WIDTH);
            let field = ui.add_sized(
                [FIELD_WIDTH, 19.0],
                DragValue::new(&mut simulation.memory_limit_mb)
                    .speed(1.0)
                    .range(1..=SimulationSettings::MAX_MEMORY_MB)
                    .suffix(" MB"),
            );
            name_field(ui, &field, "Cache Memory");
            ui.end_row();
        });
    ui.add_space(8.0);
    ui.label(RichText::new(tr("Select an object to edit its attributes.")).color(p().text_dim));
}

/// A light's Details: the cone of a spot, the falloff of a light with a position.
fn light_details(ui: &mut Ui, k: &mut KeyRows, light_type: LightType, details: &mut LightDetails) {
    if light_type == LightType::Spot {
        attr_label(ui, "Use Inner", LABEL_WIDTH);
        ui.checkbox(&mut details.use_inner, "");
        ui.end_row();
        let use_inner = details.use_inner;
        for (label, value, enabled) in [
            ("Inner Angle", &mut details.inner_angle_deg, use_inner),
            ("Outer Angle", &mut details.outer_angle_deg, true),
        ] {
            attr_label(ui, label, LABEL_WIDTH);
            ui.add_enabled(
                enabled,
                DragValue::new(value)
                    .speed(0.25)
                    .range(0.0..=LightDetails::MAX_ANGLE_DEG)
                    .suffix("°"),
            );
            k.button(ui, label);
            ui.end_row();
        }
    }
    if light_type == LightType::Area {
        attr_label(ui, "Shape", LABEL_WIDTH);
        egui::ComboBox::from_id_salt("grid4d.attr.light.area_shape")
            .selected_text(tr(details.area_shape.label()))
            .show_ui(ui, |ui| {
                for option in AreaShape::ALL {
                    ui.selectable_value(&mut details.area_shape, option, tr(option.label()));
                }
            });
        ui.end_row();
        let [size_x, size_y] = &mut details.area_size;
        area_size_row(ui, k, "Size . X", size_x);
        if details.area_shape.uses_height() {
            area_size_row(ui, k, "Size . Y", size_y);
        }
        check_row(ui, "Visible in Render", &mut details.area_visible);
        if details.area_shape.is_flat() {
            check_row(ui, "Two-Sided", &mut details.two_sided);
        }
    }
    if light_type.has_falloff() {
        attr_label(ui, "Falloff", LABEL_WIDTH);
        egui::ComboBox::from_id_salt("grid4d.attr.light.falloff")
            .selected_text(tr(details.falloff.label()))
            .show_ui(ui, |ui| {
                for option in Falloff::ALL {
                    ui.selectable_value(&mut details.falloff, option, tr(option.label()));
                }
            });
        ui.end_row();
        if details.falloff != Falloff::None {
            attr_label(ui, "Radius/Decay", LABEL_WIDTH);
            ui.add_sized(
                [FIELD_WIDTH, 19.0],
                widgets::length(ui, &mut details.radius)
                    .speed(1.0)
                    .range(LightDetails::MIN_RADIUS..=1_000_000.0),
            );
            k.button(ui, "Radius/Decay");
            ui.end_row();
        }
    }
}

fn segments_row(ui: &mut Ui, label: &str, value: &mut u32, min: u32) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(value).speed(0.1).range(min..=MAX_SEGMENTS),
    );
    ui.end_row();
}

fn length_row(ui: &mut Ui, k: &mut KeyRows, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    ui.add_sized(
        [FIELD_WIDTH, 19.0],
        widgets::length(ui, value)
            .speed(1.0)
            .range(0.0..=1_000_000.0)
            .max_decimals(2),
    );
    k.button(ui, label);
    ui.end_row();
}

/// An area light's Size X or Y, kept within its range.
fn area_size_row(ui: &mut Ui, k: &mut KeyRows, label: &str, value: &mut f32) {
    attr_label(ui, label, LABEL_WIDTH);
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        widgets::length(ui, value)
            .speed(1.0)
            .range(LightDetails::MIN_AREA_SIZE..=LightDetails::MAX_AREA_SIZE)
            .max_decimals(2),
    );
    name_field(ui, &field, label);
    k.button(ui, label);
    ui.end_row();
}

/// What the object is: its kind's name, or its plugin's.
fn kind_label(kind: &ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Plugin(object) => grid4d_plugin::registry()
            .plugin(&object.type_id)
            .map_or(kind.label(), |plugin| plugin.name()),
        _ => kind.label(),
    }
}

/// A plugin object's parameters, laid out from its plugin's description (a
/// value is written only when it is changed), numbers with their key buttons;
/// a deformer's Fit to Parent. A missing plugin's values are listed as they
/// are kept.
fn plugin_rows(ui: &mut Ui, k: &mut KeyRows, object: &mut grid4d_scene::PluginObject) {
    use grid4d_plugin::Values;
    use grid4d_scene::PluginValue;
    let registry = grid4d_plugin::registry();
    let Some(plugin) = registry.plugin(&object.type_id) else {
        attr_label(ui, "Missing Plugin", LABEL_WIDTH);
        ui.label(RichText::new(&object.type_id).color(p().warning))
            .on_hover_text(trf(
                "The plugin “{0}” is not installed: this object keeps its values and saves them unchanged.",
                &[&object.type_id],
            ));
        ui.end_row();
        for (name, value) in &object.values {
            attr_label(ui, name, LABEL_WIDTH);
            let text = match *value {
                PluginValue::Float(v) => format!("{v}"),
                PluginValue::Int(v) => format!("{v}"),
                PluginValue::Bool(v) => tr(if v { key("On") } else { key("Off") }).to_owned(),
                PluginValue::Choice(v) => format!("#{v}"),
                PluginValue::Vector(v) => format!("{} {} {}", v.x, v.y, v.z),
                PluginValue::Color(c) => format!("{} {} {}", c[0], c[1], c[2]),
            };
            ui.label(RichText::new(text).color(p().text_dim));
            ui.end_row();
        }
        return;
    };
    for spec in plugin.params() {
        let current = Values::new(plugin.params(), object)
            .get(spec.name)
            .unwrap_or(spec.default);
        let mut value = current;
        attr_label(ui, spec.name, LABEL_WIDTH);
        let response = widgets::plugin_value(ui, spec, &mut value, FIELD_WIDTH);
        if !spec.hint.is_empty() {
            response.on_hover_text(tr(spec.hint));
        }
        // A number's key button: the value's place in the object's list.
        if let Some(index) = object
            .values
            .iter()
            .position(|(name, _)| name == spec.name)
            .and_then(|i| u8::try_from(i).ok())
        {
            k.button_of(ui, ObjectParam::Plugin(index));
        }
        ui.end_row();
        if value != current {
            object.set(spec.name, value);
        }
    }
    if registry.deformer(&object.type_id).is_some() {
        fit_row(ui, k, "Reshapes its parent's subtree");
    }
}

fn small_label(ui: &mut Ui, text: &str) -> egui::Response {
    ui.label(RichText::new(tr(text)).color(p().text_dim).size(11.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_formula_error_is_translated() {
        assert_eq!(FORMULA_ERRORS, grid4d_geom::formula::ERROR_KEYS);
    }

    /// Showing an object's parameters must not change them.
    #[test]
    fn showing_light_parameters_changes_nothing() {
        let ctx = egui::Context::default();
        for light_type in LightType::ALL {
            for falloff in Falloff::ALL {
                let mut data = NodeData::new(
                    "Light",
                    ObjectKind::Light {
                        color: [1.0, 0.9, 0.75],
                        intensity: 1.6,
                        light_type,
                        details: LightDetails {
                            inner_angle_deg: 20.0,
                            outer_angle_deg: 70.0,
                            falloff,
                            ..LightDetails::default()
                        },
                        shadow: LightShadow::ShadowMaps,
                        linking: Linking::default(),
                        group: String::new(),
                    },
                );
                let before = data.clone();
                for _ in 0..3 {
                    ctx.run_ui(egui::RawInput::default(), |ui| {
                        object_tab(ui, &mut data.kind, &mut KeyRows::default(), None, None);
                    })
                    .drop_without_applying_deltas();
                }
                assert_eq!(data, before, "{light_type:?} with {falloff:?}");
            }
        }
    }

    #[test]
    fn showing_a_colour_keeps_it_exactly() {
        let ctx = egui::Context::default();
        let mut colour = [0.9, 0.62, 0.64];
        for _ in 0..3 {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                widgets::colour_button(ui, &mut colour);
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(colour, [0.9, 0.62, 0.64]);
    }

    /// Every animatable parameter of every object has exactly one key button
    /// on the Object tab (labels map rows to parameters, so this guards them).
    #[test]
    fn every_animatable_parameter_has_one_key_button() {
        use grid4d_geom::spline::SplineShape;
        let mut kinds: Vec<ObjectKind> = grid4d_scene::ObjectKindTag::ALL
            .into_iter()
            .map(grid4d_scene::ObjectKindTag::default_kind)
            .collect();
        // Optional values switched on, and a spot light's cone.
        for shape in [
            SplineShape::Circle {
                radius: 100.0,
                ellipse: Some(50.0),
                ring: Some(20.0),
            },
            SplineShape::Rectangle {
                width: 100.0,
                height: 50.0,
                rounding: Some(10.0),
            },
            SplineShape::NSide {
                radius: 100.0,
                sides: 6,
                rounding: Some(10.0),
            },
        ] {
            kinds.push(ObjectKind::SplinePrimitive(SplinePrimitive::new(shape)));
        }
        if let ObjectKind::Light { light_type, .. } = kinds
            .iter_mut()
            .find(|k| matches!(k, ObjectKind::Light { .. }))
            .unwrap()
        {
            *light_type = LightType::Spot;
        }
        // An area light of every shape (Size Y only where the shape has one).
        for shape in AreaShape::ALL {
            let mut area = grid4d_scene::ObjectKindTag::Light.default_kind();
            if let ObjectKind::Light {
                light_type, details, ..
            } = &mut area
            {
                *light_type = LightType::Area;
                details.area_shape = shape;
            }
            kinds.push(area);
        }
        // Plugins' objects: a generator's and a deformer's.
        crate::test_plugins();
        for plugin in grid4d_plugin::registry().plugins() {
            kinds.push(ObjectKind::Plugin(grid4d_plugin::Registry::new_object(plugin)));
        }
        let ctx = egui::Context::default();
        for kind in kinds {
            let data = NodeData::new("o", kind.clone());
            let mut keys = KeyRows::new(&data, &kind, 0.0);
            let mut shown = kind.clone();
            ctx.run_ui(egui::RawInput::default(), |ui| {
                object_tab(ui, &mut shown, &mut keys, None, None)
            })
            .drop_without_applying_deltas();
            let mut drawn = keys.drawn;
            drawn.sort_by_key(|p| p.index());
            let mut wanted = kind.params();
            wanted.sort_by_key(|p| p.index());
            assert_eq!(drawn, wanted, "{:?}", kind.tag());
            assert_eq!(shown, kind, "showing changes nothing");
        }
    }

    #[test]
    fn the_object_tab_shows_animated_values_and_idles_without_writing() {
        use grid4d_scene::{Key, ObjectParam, Track};
        let mut data = NodeData::new("s", grid4d_scene::ObjectKindTag::Sphere.default_kind());
        data.tracks.push(Track {
            param: Param::Object(ObjectParam::Radius),
            curve: grid4d_scene::Curve::from_keys([Key::new(0.0, 10.0), Key::new(10.0, 30.0)]),
        });
        let before = data.clone();
        let ctx = egui::Context::default();
        let keying = Keying {
            frame: 10.0,
            autokey: false,
        };
        for _ in 0..3 {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                assert_eq!(object_tab_at(ui, &mut data, keying, &mut false, None, None), None);
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(data, before);
    }
}
