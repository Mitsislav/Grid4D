//! Format version 7 (Grid4D 1.4), frozen. Only the JSON changes on the
//! way to version 8. The two v7 fixtures must never be regenerated.
//!
//! As Phase 19 lands, list each new optional field in ADDED (1.4 ignored
//! it), and each new variant in NEW_VALUES (1.4 rejected it). Step 19.2 adds the Sculpt tag.

use serde_json::Value;

use crate::{
    IoError,
    upgrade::{Added, NewValue, additions},
};

pub(crate) const VERSION: u32 = 7;

const ADDED: &[Added] = &[];
const NEW_VALUES: &[NewValue] = &[NewValue {
    field: "type",
    value: "sculpt",
}];

pub(crate) fn upgrade(json: Value) -> Result<Value, IoError> {
    additions(json, VERSION, ADDED, NEW_VALUES)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn upgrading_preserves_v7_data_and_unknown_fields() -> Result<(), IoError> {
        let mut file = json!({
            "version": 7,
            "document": {
                "objects": [{"kind": {"type": "trails"}, "tags": [
                    {"type": "vertex_map", "name": "Jaw", "weights": [0.25, 1.0]}
                ]}],
                "custom": {"version": 7}
            }
        });
        let upgraded = upgrade(file.clone())?;
        file["version"] = json!(8);
        assert_eq!(upgraded, file);
        assert!(matches!(upgrade(json!([])), Err(IoError::NotADocument)));
        Ok(())
    }
}
