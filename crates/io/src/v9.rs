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
];

pub(crate) fn upgrade(json: Value) -> Result<Value, IoError> {
    additions(json, VERSION, ADDED, NEW_VALUES)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_version_nine_file_cannot_name_a_joint() {
        let object = json!({"name": "Hip", "kind": {"type": "joint"}});
        let file = json!({"version": 9, "document": {"name": "Scene", "objects": [object]}});
        assert!(upgrade(file).is_err());
    }

    #[test]
    fn a_version_nine_file_only_changes_its_number() -> Result<(), IoError> {
        let document = json!({"name": "Scene", "objects": [{"name": "Cube", "kind": {"type": "cube"}}]});
        let upgraded = upgrade(json!({"version": 9, "document": document}))?;
        assert_eq!(upgraded, json!({"version": 10, "document": document}));
        Ok(())
    }
}
