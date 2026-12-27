//! The pages of the tags that pose their object (Attribute Manager, Mode ▸
//! Tags): Along Path, Target, IK and Constraint. Their numbers animate: each
//! has a key button, and is written back at the frame shown.

use egui::{Button, DragValue, Grid, RichText, Ui};
use glam::Mat4;
use grid4d_eval::{Poses, ik_chain};
use grid4d_geom::effector::placement_parts;
use grid4d_scene::{
    AlongPath, Constraint, ConstraintMode, ConstraintTarget, Ik, NodeData, NodeId, ObjectKind, Param, Scene, Tag,
    Target,
};

use super::attributes::{
    FIELD_WIDTH, KeyClick, LABEL_WIDTH, axis_field, check_row, choice_row, key_button, name_field, object_combo,
};
use crate::{
    i18n::{key, tr, trf},
    keys::Keying,
    theme::palette as p,
    widgets::{attr_label, section_heading},
};

/// The tag a page is of.
#[derive(Clone, Copy)]
pub(super) struct Tagged<'a> {
    pub scene: &'a Scene,
    pub owner: NodeId,
    /// Its place among the object's tags.
    pub index: usize,
    pub keying: Keying,
    /// A take is active: tracks are every take's, so none are deleted with
    /// what they animate.
    pub in_take: bool,
}

/// What a page's buttons did besides changing the tag.
#[derive(Default)]
struct Pressed {
    key: Option<(Param, KeyClick)>,
    label: Option<&'static str>,
    /// The number of a Constraint's target that was removed.
    removed: Option<u8>,
}

/// Whether [`page`] shows this tag.
pub(super) const fn has_page(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::AlongPath(_) | Tag::Target(_) | Tag::Ik(_) | Tag::Constraint(_)
    )
}

/// The settings of a tag that poses its object, at the frame shown. Returns an
/// undo label when one of its buttons was used.
pub(super) fn page(ui: &mut Ui, data: &mut NodeData, at: Tagged<'_>) -> Option<&'static str> {
    let frame = at.keying.frame;
    let shown = data.tag_at(at.index, frame)?;
    let poses = Poses::at(at.scene, frame);
    let mut tag = shown.clone();
    let mut pressed = Pressed::default();
    section_heading(ui, "Tag Properties");
    Grid::new("grid4d.attr.pose_tag")
        .num_columns(3)
        .spacing([6.0, 4.0])
        .show(ui, |ui| match &mut tag {
            Tag::AlongPath(path) => along_path_rows(ui, path, at, data, &mut pressed),
            Tag::Target(target) => target_rows(ui, target, at, data, &mut pressed),
            Tag::Ik(ik) => ik_rows(ui, ik, at, data, &mut pressed),
            Tag::Constraint(constraint) => constraint_rows(ui, constraint, at, data, &poses, &mut pressed),
            _ => {}
        });
    if let Tag::Constraint(constraint) = &mut tag {
        ui.add_space(2.0);
        let id = constraint.free_target();
        let add = ui
            .add_enabled(id.is_some(), Button::new(tr("Add Target")))
            .on_hover_text(tr("Another object to follow; the weights say how much each counts"));
        if let Some(id) = id.filter(|_| add.clicked()) {
            constraint.targets.push(ConstraintTarget::new(id, None));
            pressed.label = Some(key("Add Target"));
        }
    }
    let (text, warns) = notice(&tag, at, poses.is_waiting(at.owner, at.index));
    ui.add_space(4.0);
    let color = if warns { p().warning } else { p().text_dim };
    ui.label(RichText::new(tr(text)).color(color));

    if tag != shown {
        data.set_tag_at(at.index, tag.clone(), frame, at.keying.autokey);
    }
    if let (Tag::Constraint(constraint), Some(target), false) = (&tag, pressed.removed, at.in_take) {
        data.delete_track(Param::ConstraintWeight(constraint.id, target), frame);
    }
    match pressed.key {
        Some((param, KeyClick::Toggle)) => {
            data.toggle_key(param, frame);
            Some(key("Set Key"))
        }
        Some((param, KeyClick::DeleteTrack)) => {
            data.delete_track(param, frame);
            Some(key("Delete Track"))
        }
        None => pressed.label,
    }
}

/// What the tag does, or why it does nothing (`true`).
fn notice(tag: &Tag, at: Tagged<'_>, waiting: bool) -> (&'static str, bool) {
    if waiting {
        return (
            key(
                "What the tag refers to moves with this object, or waits for it in a circle: until that changes the tag does nothing",
            ),
            true,
        );
    }
    let there = |id: Option<NodeId>| id.and_then(|id| at.scene.get(id));
    match tag {
        Tag::AlongPath(path) => {
            // Trails are drawn once everything has its place: no path.
            let has_curve = there(path.spline)
                .is_none_or(|n| n.data.kind.is_spline() || matches!(n.data.kind, ObjectKind::SplineBoolean(_)));
            if has_curve {
                (
                    key(
                        "The object rides the spline: 0 % is its start, 100 % its end; a closed one goes round. Offset keeps objects with the same Position keys apart. A Target tag still turns it",
                    ),
                    false,
                )
            } else {
                (key("The linked object has no curve: link a spline"), true)
            }
        }
        Tag::Ik(ik) => match (there(ik.end).and(ik.end), there(ik.goal)) {
            (Some(end), _) if ik_chain(at.scene, at.owner, end).is_empty() => (
                key("End is not inside this object any more: choose a joint below it"),
                true,
            ),
            (Some(_), Some(_)) => (
                key(
                    "The joints from this one to End bend so that End stays on Goal; the middle ones point to Pole. The joints' own rotations are kept",
                ),
                false,
            ),
            _ => (
                key("Choose the last joint of the chain as End, and the object it should stay on as Goal"),
                false,
            ),
        },
        Tag::Constraint(_) => (
            key(
                "The object follows its targets, wherever it is in the Object Manager. Its own place is kept: Strength 0 % shows it again",
            ),
            false,
        ),
        _ => (
            key(
                "The object turns the chosen axis towards the target: −Z for cameras and lights, +Z for joints. Pitch off keeps it level",
            ),
            false,
        ),
    }
}

/// `param`'s key button, at the end of its row.
fn key_of(ui: &mut Ui, data: &NodeData, at: Tagged<'_>, param: Param, pressed: &mut Pressed) {
    if let Some(click) = key_button(ui, data.key_state(param, at.keying.frame)) {
        pressed.key = Some((param, click));
    }
}

/// A row of an object to link.
fn link_row(ui: &mut Ui, label: &str, value: &mut Option<NodeId>, at: Tagged<'_>) {
    attr_label(ui, label, LABEL_WIDTH);
    let combo = object_combo(ui, label, value, at.scene, |id| id != at.owner);
    name_field(ui, &combo, label);
    ui.end_row();
}

/// A share of 0 – 100 % with its key button.
fn share_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    param: Param,
    data: &NodeData,
    at: Tagged<'_>,
    pressed: &mut Pressed,
) {
    attr_label(ui, label, LABEL_WIDTH);
    let mut percent = *value * 100.0;
    let field = ui.add_sized(
        [FIELD_WIDTH, 19.0],
        DragValue::new(&mut percent)
            .speed(0.5)
            .range(0.0..=100.0)
            .max_decimals(1)
            .suffix(" %"),
    );
    if field.changed() {
        *value = percent / 100.0;
    }
    name_field(ui, &field, label);
    key_of(ui, data, at, param, pressed);
    ui.end_row();
}

fn along_path_rows(ui: &mut Ui, path: &mut AlongPath, at: Tagged<'_>, data: &NodeData, pressed: &mut Pressed) {
    link_row(ui, "Spline", &mut path.spline, at);
    path_percent(ui, "Position", &mut path.position);
    key_of(ui, data, at, Param::PathPosition, pressed);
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

fn target_rows(ui: &mut Ui, target: &mut Target, at: Tagged<'_>, data: &NodeData, pressed: &mut Pressed) {
    link_row(ui, "Target Object", &mut target.target, at);
    link_row(ui, "Up Vector", &mut target.up, at);
    attr_label(ui, "Axis", LABEL_WIDTH);
    axis_field(ui, "Axis", true, &mut target.axis);
    ui.end_row();
    check_row(ui, "Pitch", &mut target.pitch);
    let strength = &mut target.strength;
    share_row(ui, "Strength", strength, Param::TargetStrength, data, at, pressed);
}

fn ik_rows(ui: &mut Ui, ik: &mut Ik, at: Tagged<'_>, data: &NodeData, pressed: &mut Pressed) {
    // The chain ends somewhere below: only what is there can be chosen.
    attr_label(ui, "End", LABEL_WIDTH);
    let below = |id| at.scene.is_ancestor_of(at.owner, id);
    let combo = object_combo(ui, "End", &mut ik.end, at.scene, below);
    name_field(ui, &combo, "End");
    ui.end_row();
    link_row(ui, "Goal", &mut ik.goal, at);
    link_row(ui, "Pole", &mut ik.pole, at);
    check_row(ui, "Turn End", &mut ik.turn_end);
    share_row(ui, "Strength", &mut ik.strength, Param::IkStrength, data, at, pressed);
}

fn constraint_rows(
    ui: &mut Ui,
    constraint: &mut Constraint,
    at: Tagged<'_>,
    data: &NodeData,
    poses: &Poses,
    pressed: &mut Pressed,
) {
    let before = constraint.mode;
    choice_row(ui, "Follow", &mut constraint.mode, &ConstraintMode::ALL, |m| {
        tr(m.label())
    });
    let mode = constraint.mode;
    if mode != before {
        // What the tag still decides stays as it is.
        for target in &mut constraint.targets {
            if let Some(there) = place_of(target, at, poses) {
                let own = held(target, before, there, poses.world(at.scene, at.owner));
                target.keep(mode, own, there);
            }
        }
    }
    let strength = Param::ConstraintStrength(constraint.id);
    share_row(ui, "Strength", &mut constraint.strength, strength, data, at, pressed);
    let mut removed = None;
    for (row, target) in constraint.targets.iter_mut().enumerate() {
        let name = trf("Target {0}", &[&(row + 1)]);
        attr_label(ui, &name, LABEL_WIDTH);
        ui.horizontal(|ui| {
            let old = *target;
            let combo = object_combo(ui, &name, &mut target.object, at.scene, |id| id != at.owner);
            name_field(ui, &combo, &name);
            if target.object != old.object
                && let Some(there) = place_of(target, at, poses)
            {
                // Choosing a target moves nothing.
                let shown = poses.world(at.scene, at.owner);
                let own = match place_of(&old, at, poses) {
                    Some(was) => held(&old, mode, was, shown),
                    None => {
                        let (place, turn) = poses.followed(at.scene, at.owner, at.index);
                        with(shown, place, turn)
                    }
                };
                target.keep(mode, own, there);
            }
            let remove = ui
                .small_button("×")
                .on_hover_text(tr("Removes this target and its keys"));
            name_field(ui, &remove, "Remove Target");
            if remove.clicked() {
                removed = Some(target.id);
            }
        });
        ui.end_row();
        let weight = Param::ConstraintWeight(constraint.id, target.id);
        share_row(ui, "Weight", &mut target.weight, weight, data, at, pressed);
        ui.label("");
        ui.horizontal(|ui| {
            let there = place_of(target, at, poses);
            let snap = ui
                .add_enabled(
                    there.is_some() && !target.is_snapped(),
                    Button::new(tr("Snap to Target")),
                )
                .on_hover_text(tr("Puts the object right on the target, turned like it"));
            if snap.clicked() {
                target.snap();
                pressed.label = Some(key("Snap to Target"));
            }
            let keep = ui
                .add_enabled(there.is_some(), Button::new(tr("Keep in Place")))
                .on_hover_text(tr(
                    "Where the object is now becomes the distance it keeps from the target",
                ));
            if let Some(there) = there.filter(|_| keep.clicked()) {
                target.keep(mode, poses.world(at.scene, at.owner), there);
                pressed.label = Some(key("Keep in Place"));
            }
        });
        ui.end_row();
    }
    if let Some(id) = removed {
        constraint.targets.retain(|t| t.id != id);
        pressed.removed = removed;
        pressed.label = Some(key("Remove Target"));
    }
}

/// Where a target's object is shown.
fn place_of(target: &ConstraintTarget, at: Tagged<'_>, poses: &Poses) -> Option<Mat4> {
    let object = target.object.filter(|&id| at.scene.contains(id))?;
    Some(poses.world(at.scene, object))
}

/// Where a target at `there` has an object shown at `shown` that follows it
/// by `mode`.
fn held(target: &ConstraintTarget, mode: ConstraintMode, there: Mat4, shown: Mat4) -> Mat4 {
    let place = mode.places().then(|| target.place(mode, there));
    let turn = if mode.turns() { target.turn(there) } else { None };
    with(shown, place, turn)
}

/// `world` with another place or turn, where they are given.
fn with(world: Mat4, place: Option<glam::Vec3>, turn: Option<glam::Quat>) -> Mat4 {
    let (scale, own, at) = placement_parts(world);
    Mat4::from_scale_rotation_translation(scale, turn.or(own).unwrap_or_default(), place.unwrap_or(at))
}
