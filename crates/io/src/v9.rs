//! Format version 9 (Grid4D 1.6 and 1.7), frozen. Only the JSON changes on the
//! way to version 10. The two v9 fixtures must never be regenerated.
//!
//! As Phase 22 lands, list each new optional field in ADDED (1.7 ignored it)
//! and each new variant in NEW_VALUES (1.7 rejected it).

use serde_json::Value;

use crate::{
    IoError,
    upgrade::{Added, NewValue, additions},
};

pub(crate) const VERSION: u32 = 9;

const ADDED: &[Added] = &[];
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
        ] {
            let file = json!({"version": 9, "document": {"name": "Scene", "objects": [object]}});
            assert!(upgrade(file).is_err(), "{object}");
        }
    }

    #[test]
    fn a_version_nine_file_only_changes_its_number() -> Result<(), IoError> {
        let document = json!({"name": "Scene", "objects": [{"name": "Cube", "kind": {"type": "cube"}}]});
        let upgraded = upgrade(json!({"version": 9, "document": document}))?;
        assert_eq!(upgraded, json!({"version": 10, "document": document}));
        Ok(())
    }
}
