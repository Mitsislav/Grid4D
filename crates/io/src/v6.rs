//! Format version 6 (Grid4D 1.3), frozen: read only, through version 7.
//!
//! Version 7 keeps version 6's layout and only adds to it, so a version 6
//! `document.json` is read by turning it into a version 7 one ([`upgrade`], a
//! change of the JSON itself; the mechanism is [`crate::upgrade`]) and then
//! through version 7's types. This module is the whole difference between the
//! two, and it keeps version 6's meaning fixed while version 7 grows:
//!
//! * every field version 7 adds is listed in [`ADDED`] and **removed** from a
//!   version 6 file (Grid4D 1.3 ignored fields it did not know);
//! * every value version 7 adds to a closed set (a new kind of object, a new
//!   effector, a new tag) is listed in [`NEW_VALUES`] and stays an **error**
//!   in a version 6 file, as it was for 1.3;
//! * where version 7 gives an old field a new form (an effector's falloff
//!   becoming a field list with one inline layer, step 18.2), the conversion
//!   is written here, from the version 6 form.
//!
//! Each step of Phase 18 that adds data lists it here and in
//! `docs/FILE_FORMAT.md`. The fixtures `demo_v6.g4d` and `full_v6.g4d` (every
//! thing version 6 holds) pin what a version 6 file means; they are never
//! regenerated. Versions 3, 4 and 5 are first upgraded to version 6
//! ([`crate::v3::upgrade`], [`crate::v4::upgrade`], [`crate::v5::upgrade`]),
//! then through here.

use serde_json::Value;

use crate::{
    IoError,
    upgrade::{Added, NewValue, additions},
};

pub(crate) const VERSION: u32 = 6;

/// Everything version 7 adds as fields, by step of Phase 18 (nothing yet in
/// 18.1).
const ADDED: &[Added] = &[];

/// Every value version 7 adds to a closed set, by step of Phase 18 (nothing
/// yet in 18.1).
const NEW_VALUES: &[NewValue] = &[];

/// A version 6 `document.json`, already parsed, as version 7 (see the module
/// documentation).
pub(crate) fn upgrade(json: Value) -> Result<Value, IoError> {
    additions(json, VERSION, ADDED, NEW_VALUES)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use serde_json::json;

    use super::*;

    #[test]
    fn upgrading_names_version_7_and_keeps_the_document() {
        let v6 = json!({
            "format": "grid4d",
            "version": 6,
            "document": {
                "name": "Shot",
                "objects": [
                    { "name": "Cut", "kind": { "type": "boolean" } },
                    { "name": "Box", "kind": { "type": "polygon", "mesh": 0, "hard": { "edges": [[0, 3]] } } }
                ],
                "render": { "samples": 64 }
            },
            "meshes": []
        });
        let v7 = upgrade(v6.clone()).unwrap();
        assert_eq!(v7["version"], 7);
        assert_eq!(v7["document"], v6["document"], "nothing version 7 adds is in it");
        assert_eq!(v7["format"], "grid4d");
        assert_eq!(v7["meshes"], v6["meshes"]);
    }

    #[test]
    fn what_is_not_an_object_is_not_a_document() {
        assert!(matches!(upgrade(json!([6])), Err(IoError::NotADocument)));
    }
}
