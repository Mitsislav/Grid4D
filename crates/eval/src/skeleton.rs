//! The skeleton as viewers see it (`docs/reference/object-joint.md`): every
//! visible joint where animation, tags and a simulation put it, with the
//! joint its bone comes from. Joints have no mesh and no pick shape: the
//! viewport draws and picks them on the screen, over the 3D view.

use glam::Vec3;
use grid4d_scene::{Joint, Node, NodeId, ObjectKind, Scene};

use crate::EvaluatedNode;

/// A visible joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluatedJoint {
    pub id: NodeId,
    /// Its place in the world.
    pub place: Vec3,
    /// Its X axis in the world (the flat sides of its bones follow it).
    pub side: Vec3,
    /// The visible joint directly above it (Nulls between them are passed
    /// through), by its index in the same list: a bone goes from there to
    /// here.
    pub above: Option<usize>,
    /// Whether a joint hangs directly below it.
    pub has_bones: bool,
    pub settings: Joint,
    /// Its display colour (linear).
    pub color: [f32; 3],
}

/// The joint directly above `id`, Nulls passed through; hidden ones too.
#[must_use]
pub fn joint_above(scene: &Scene, id: NodeId) -> Option<NodeId> {
    let mut at = scene.get(id).and_then(Node::parent);
    while let Some(parent) = at {
        let node = scene.get(parent)?;
        match node.data.kind {
            ObjectKind::Joint(_) => return Some(parent),
            ObjectKind::Null => at = node.parent(),
            _ => return None,
        }
    }
    None
}

/// Lists the joints among `nodes` (in pre-order) into `joints`, reusing it.
pub(crate) fn joints(scene: &Scene, nodes: &[EvaluatedNode], joints: &mut Vec<EvaluatedJoint>) {
    joints.clear();
    for node in nodes {
        let Some(data) = scene.get(node.id).map(|n| &n.data) else {
            continue;
        };
        let ObjectKind::Joint(settings) = data.kind else {
            continue;
        };
        // The joint above was listed before it, usually just before.
        let above = joint_above(scene, node.id).and_then(|above| joints.iter().rposition(|j| j.id == above));
        if let Some(above) = above.and_then(|i| joints.get_mut(i)) {
            above.has_bones = true;
        }
        joints.push(EvaluatedJoint {
            id: node.id,
            place: node.world.w_axis.truncate(),
            side: node.world.x_axis.truncate(),
            above,
            has_bones: false,
            settings,
            color: data.display_color,
        });
    }
}

#[cfg(test)]
mod tests {
    use grid4d_scene::{Document, NodeData, ObjectKindTag};

    use super::*;
    use crate::EvaluatedScene;

    fn add(doc: &mut Document, parent: Option<NodeId>, name: &str, tag: ObjectKindTag, y: f32) -> NodeId {
        let mut data = NodeData::new(name, tag.default_kind());
        data.transform.position = Vec3::Y * y;
        let node = Node::from_data(data);
        match parent {
            Some(parent) => doc.scene.insert_child(parent, node).unwrap(),
            None => doc.scene.insert(node),
        }
    }

    #[test]
    fn bones_join_joints_through_nulls_but_not_through_anything_else() {
        let mut doc = Document::new("skeleton");
        let hip = add(&mut doc, None, "Hip", ObjectKindTag::Joint, 100.0);
        let null = add(&mut doc, Some(hip), "Null", ObjectKindTag::Null, -20.0);
        let knee = add(&mut doc, Some(null), "Knee", ObjectKindTag::Joint, -30.0);
        let cube = add(&mut doc, Some(knee), "Cube", ObjectKindTag::Cube, 0.0);
        let apart = add(&mut doc, Some(cube), "Apart", ObjectKindTag::Joint, -10.0);
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let joints = eval.joints();
        let ids: Vec<NodeId> = joints.iter().map(|j| j.id).collect();
        assert_eq!(ids, [hip, knee, apart]);
        let above: Vec<Option<usize>> = joints.iter().map(|j| j.above).collect();
        assert_eq!(above, [None, Some(0), None]);
        assert_eq!(
            joints.iter().map(|j| j.has_bones).collect::<Vec<_>>(),
            [true, false, false]
        );
        assert_eq!(joints[1].place, Vec3::Y * 50.0);
        // A joint draws and picks nothing of its own as an object.
        let node = eval.nodes().iter().find(|n| n.id == hip).unwrap();
        assert!(node.drawable.is_none() && node.bounds.is_none());
        assert_eq!(node.pick, crate::PickShape::None);
        assert_eq!(joint_above(&doc.scene, knee), Some(hip));
        assert_eq!(joint_above(&doc.scene, apart), None);
    }

    #[test]
    fn a_hidden_joint_and_what_is_below_it_draw_no_bones() {
        let mut doc = Document::new("skeleton");
        let hip = add(&mut doc, None, "Hip", ObjectKindTag::Joint, 100.0);
        let knee = add(&mut doc, Some(hip), "Knee", ObjectKindTag::Joint, -50.0);
        let foot = add(&mut doc, Some(knee), "Foot", ObjectKindTag::Joint, -50.0);
        doc.scene.get_mut(knee).unwrap().data.visible_in_editor = false;
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let shown: Vec<_> = eval.joints().iter().map(|j| (j.id, j.above)).collect();
        assert_eq!(shown, [(hip, None)]);
        // Two chains side by side keep to themselves.
        doc.scene.get_mut(knee).unwrap().data.visible_in_editor = true;
        let other = add(&mut doc, Some(hip), "Other", ObjectKindTag::Joint, 50.0);
        eval.update(&doc.scene);
        let shown: Vec<_> = eval.joints().iter().map(|j| (j.id, j.above)).collect();
        assert_eq!(shown, [(hip, None), (knee, Some(0)), (foot, Some(1)), (other, Some(0))]);
    }
}
