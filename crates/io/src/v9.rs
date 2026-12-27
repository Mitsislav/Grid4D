//! Format version 9 (Grid4D 1.6 and 1.7), frozen. Only the JSON changes on the
//! way to version 10. The two v9 fixtures must never be regenerated.
//!
//! As Phase 22 lands, list each new optional field in ADDED (1.7 ignored it)
//! and each new variant in NEW_VALUES (1.7 rejected it).

use serde_json::Value;

use crate::{
    IoError,
    upgrade::{Added, NewValue, Place, additions},
};

pub(crate) const VERSION: u32 = 9;

const ADDED: &[Added] = &[
    // Step 22.5: any axis can face the target, and part of the way.
    Added {
        place: Place::Tag("target"),
        fields: &["axis", "strength"],
    },
];
const NEW_VALUES: &[NewValue] = &[
    // Step 22.2: joints.
    NewValue {
        field: "type",
        value: "joint",
    },
    // Step 22.3: the Skin deformer and the Weights tag.
    NewValue {
        field: "type",
        value: "skin",
    },
    NewValue {
        field: "type",
        value: "weights",
    },
    // Step 22.5: the tags that pose joints, and their animated numbers.
    NewValue {
        field: "type",
        value: "ik",
    },
    NewValue {
        field: "type",
        value: "constraint",
    },
    NewValue {
        field: "param",
        value: "target_strength",
    },
    NewValue {
        field: "param",
        value: "ik_strength",
    },
    NewValue {
        field: "param",
        value: "constraint_strength",
    },
    NewValue {
        field: "param",
        value: "constraint_weight",
    },
];

pub(crate) fn upgrade(json: Value) -> Result<Value, IoError> {
    additions(json, VERSION, ADDED, NEW_VALUES)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_version_nine_file_cannot_name_what_characters_need() {
        for object in [
            json!({"name": "Hip", "kind": {"type": "joint"}}),
            json!({"name": "Skin", "kind": {"type": "skin"}}),
            json!({"name": "Body", "kind": {"type": "null"}, "tags": [{"type": "weights"}]}),
            json!({"name": "Thigh", "kind": {"type": "null"}, "tags": [{"type": "ik"}]}),
            json!({"name": "Cup", "kind": {"type": "null"}, "tags": [{"type": "constraint", "mode": "parent"}]}),
            json!({"name": "Eye", "kind": {"type": "null"}, "tracks": [{"param": "target_strength", "keys": []}]}),
            json!({"name": "Leg", "kind": {"type": "null"}, "tracks": [{"param": "ik_strength", "keys": []}]}),
            json!({"name": "Cup", "kind": {"type": "null"}, "tracks": [{"param": {"constraint_strength": 0}, "keys": []}]}),
            json!({"name": "Cup", "kind": {"type": "null"}, "tracks": [{"param": {"constraint_weight": [0, 1]}, "keys": []}]}),
        ] {
            let file = json!({"version": 9, "document": {"name": "Scene", "objects": [object]}});
            assert!(upgrade(file).is_err(), "{object}");
        }
    }

    #[test]
    fn a_version_nine_target_tag_faces_with_minus_z_whatever_it_says() -> Result<(), IoError> {
        let tag = |more: Value| {
            let mut tag = json!({"type": "target", "target": 0, "pitch": true});
            if let (Some(tag), Some(more)) = (tag.as_object_mut(), more.as_object()) {
                tag.extend(more.clone());
            }
            let object = json!({"name": "Eye", "kind": {"type": "null"}, "tags": [tag]});
            json!({"version": 9, "document": {"name": "Scene", "objects": [object]}})
        };
        let plain = upgrade(tag(json!({})))?;
        assert_eq!(upgrade(tag(json!({"axis": "plus_z", "strength": 0.5})))?, plain);
        Ok(())
    }

    #[test]
    fn a_version_nine_file_only_changes_its_number() -> Result<(), IoError> {
        let document = json!({"name": "Scene", "objects": [{"name": "Cube", "kind": {"type": "cube"}}]});
        let upgraded = upgrade(json!({"version": 9, "document": document}))?;
        assert_eq!(upgraded, json!({"version": 10, "document": document}));
        Ok(())
    }
}
