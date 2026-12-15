//! Format version 7 (Grid4D 1.4), frozen. Only the JSON changes on the
//! way to version 8. The two v7 fixtures must never be regenerated.
//!
//! As Phase 19 lands, list each new optional field in ADDED (1.4 ignored
//! it), and each new variant in NEW_VALUES (1.4 rejected it). Step 19.2 adds the Sculpt tag.

use serde_json::Value;

use crate::{
    IoError,
    upgrade::{Added, NewValue, Place, additions},
};

pub(crate) const VERSION: u32 = 7;

const ADDED: &[Added] = &[Added {
    place: Place::Material,
    fields: &["vertex_colour"],
}];
const NEW_VALUES: &[NewValue] = &[
    NewValue {
        field: "type",
        value: "sculpt",
    },
    NewValue {
        field: "type",
        value: "vertex_colour",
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
    fn vertex_colour_data_is_only_interpreted_in_version_eight() -> Result<(), IoError> {
        let file = json!({"version":7,"document":{"materials":[{"vertex_colour":"Paint"}],"objects":[]}});
        let upgraded = upgrade(file)?;
        assert_eq!(upgraded["document"]["materials"][0], json!({}));
        let file = json!({"version":7,"document":{"objects":[{"tags":[{"type":"vertex_colour","entry":0}]}]}});
        assert!(upgrade(file).is_err());
        Ok(())
    }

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
