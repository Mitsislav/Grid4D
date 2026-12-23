//! Format version 8 (Grid4D 1.5), frozen. Only the JSON changes on the way
//! to version 9. The two v8 fixtures must never be regenerated.
//!
//! As Phase 20 lands, list each new optional field in ADDED (1.5 ignored it)
//! and each new variant in NEW_VALUES (1.5 rejected it). Step 20.2 adds the
//! movie formats and their quality, step 20.4 the Along Path tag, step 20.5
//! the document's sound.

use serde_json::Value;

use crate::{
    IoError,
    upgrade::{Added, NewValue, Place, additions},
};

pub(crate) const VERSION: u32 = 8;

const ADDED: &[Added] = &[
    // Step 20.2.
    Added {
        place: Place::Render,
        fields: &["movie_quality"],
    },
    // Step 20.5.
    Added {
        place: Place::Document,
        fields: &["sound"],
    },
];
const NEW_VALUES: &[NewValue] = &[
    // Step 20.2: Render Settings ▸ Save ▸ Format.
    NewValue {
        field: "format",
        value: "mp4",
    },
    NewValue {
        field: "format",
        value: "mov",
    },
    // Step 20.4: the Along Path tag and its animated Position.
    NewValue {
        field: "type",
        value: "along_path",
    },
    NewValue {
        field: "param",
        value: "path_position",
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
    fn movies_are_only_understood_from_version_nine() -> Result<(), IoError> {
        let file = |render: Value| json!({"version": 8, "document": {"render": render, "objects": []}});
        let upgraded = upgrade(file(json!({"format": "exr", "movie_quality": 40})))?;
        assert_eq!(upgraded["version"], json!(9));
        assert_eq!(upgraded["document"]["render"], json!({"format": "exr"}));
        for format in ["mp4", "mov"] {
            assert!(upgrade(file(json!({ "format": format }))).is_err(), "{format}");
            // A take's own render settings are searched too.
            let take = json!({"version": 8, "document": {"takes": {"takes": [
                {"render": {"settings": {"format": format}}}
            ]}}});
            assert!(upgrade(take).is_err(), "{format} in a take");
        }
        Ok(())
    }

    #[test]
    fn along_path_tags_are_only_understood_from_version_nine() {
        for object in [
            json!({"tags": [{"type": "along_path", "axis": "plus_z"}]}),
            json!({"tracks": [{"param": "path_position", "keys": []}]}),
        ] {
            let file = json!({"version": 8, "document": {"objects": [object]}});
            assert!(upgrade(file).is_err(), "{object}");
            let take = json!({"version": 8, "document": {"takes": {"takes": [{"overrides": [object]}]}}});
            assert!(upgrade(take).is_err(), "{object} in a take");
        }
    }

    #[test]
    fn upgrading_preserves_v8_data_and_unknown_fields() -> Result<(), IoError> {
        let mut file = json!({
            "version": 8,
            "document": {
                "materials": [{"vertex_colour": "Paint"}],
                "objects": [{"tags": [{"type": "sculpt", "sculpt": 0}]}],
                "custom": {"version": 8}
            }
        });
        let upgraded = upgrade(file.clone())?;
        file["version"] = json!(9);
        assert_eq!(upgraded, file);
        assert!(matches!(upgrade(json!([])), Err(IoError::NotADocument)));
        Ok(())
    }
}
