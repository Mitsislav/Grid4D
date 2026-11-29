//! Format version 5 (Grid4D 1.2), frozen: read only, through version 6
//! (and from there through version 7, `v6.rs`).
//!
//! Version 6 keeps version 5's layout and only adds to it, so a version 5
//! `document.json` is read by turning it into a version 6 one ([`upgrade`], a
//! change of the JSON itself; the mechanism is [`crate::upgrade`]) and then
//! through version 6's types. This module is the whole difference between the
//! two, and it keeps version 5's meaning fixed while version 6 grows:
//!
//! * every field version 6 adds is listed in [`ADDED`] and **removed** from a
//!   version 5 file (Grid4D 1.2 ignored fields it did not know);
//! * every value version 6 adds to a closed set (a new kind of object, a new
//!   deformer) is listed in [`NEW_VALUES`] and stays an **error** in a version
//!   5 file, as it was for 1.2;
//! * where version 6 gives an old field a new form, the conversion is written
//!   here, from the version 5 form.
//!
//! Each step of Phase 17 that adds data lists it here and in
//! `docs/FILE_FORMAT.md`. The fixtures `demo_v5.g4d` and `full_v5.g4d` (every
//! thing version 5 holds) pin what a version 5 file means; they are never
//! regenerated. Versions 3 and 4 are first upgraded to version 5
//! ([`crate::v3::upgrade`], [`crate::v4::upgrade`]), then through here.

use serde_json::Value;

use crate::{
    IoError,
    upgrade::{Added, NewValue, Place, additions},
};

pub(crate) const VERSION: u32 = 5;

/// Everything version 6 adds as fields, by step of Phase 17.
const ADDED: &[Added] = &[
    // Step 17.8: edge creases and hard edges on polygon objects, weighted
    // normals on the Phong tag.
    Added {
        place: Place::Kind("polygon"),
        fields: &["creases", "hard"],
    },
    Added {
        place: Place::Tag("phong"),
        fields: &["weighted"],
    },
];

/// Every value version 6 adds to a closed set, by step of Phase 17.
const NEW_VALUES: &[NewValue] = &[
    // Step 17.3: the Boolean generator.
    NewValue {
        field: "type",
        value: "boolean",
    },
    // Step 17.4: the Symmetry, Instance and Join objects.
    NewValue {
        field: "type",
        value: "symmetry",
    },
    NewValue {
        field: "type",
        value: "instance",
    },
    NewValue {
        field: "type",
        value: "join",
    },
    // Step 17.5: the Spline Boolean and Reduce objects, and the Reduce's
    // Keep as an animated parameter.
    NewValue {
        field: "type",
        value: "spline_boolean",
    },
    NewValue {
        field: "type",
        value: "reduce",
    },
    NewValue {
        field: "param",
        value: "keep",
    },
    // Step 17.9: the deformers, and a Follow Spline's Path Offset as an
    // animated parameter.
    NewValue {
        field: "type",
        value: "wrap",
    },
    NewValue {
        field: "type",
        value: "follow_spline",
    },
    NewValue {
        field: "type",
        value: "displace",
    },
    NewValue {
        field: "type",
        value: "project_to_surface",
    },
    NewValue {
        field: "type",
        value: "smooth",
    },
    NewValue {
        field: "type",
        value: "explode",
    },
    NewValue {
        field: "param",
        value: "path_offset",
    },
];

/// A version 5 `document.json`, already parsed, as version 6 (see the module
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
    fn upgrading_names_version_6_and_keeps_the_document() {
        let v5 = json!({
            "format": "grid4d",
            "version": 5,
            "document": {
                "name": "Shot",
                "objects": [{ "name": "Sky", "kind": { "type": "sky" } }],
                "render": { "samples": 64, "adaptive": true }
            },
            "meshes": []
        });
        let v6 = upgrade(v5.clone()).unwrap();
        assert_eq!(v6["version"], 6);
        assert_eq!(v6["document"], v5["document"], "nothing version 6 adds is in it");
        assert_eq!(v6["format"], "grid4d");
        assert_eq!(v6["meshes"], v5["meshes"]);
    }

    #[test]
    fn version_6_objects_and_parameters_are_refused() {
        let with = |object: Value| {
            json!({
                "format": "grid4d",
                "version": 5,
                "document": { "name": "Shot", "objects": [object] },
                "meshes": []
            })
        };
        for kind in [
            "boolean",
            "symmetry",
            "instance",
            "join",
            "spline_boolean",
            "reduce",
            "wrap",
            "follow_spline",
            "displace",
            "project_to_surface",
            "smooth",
            "explode",
        ] {
            let file = with(json!({ "name": "New", "kind": { "type": kind } }));
            assert!(upgrade(file).is_err(), "{kind}");
        }
        let keyed = with(json!({
            "name": "Ball",
            "kind": { "type": "sphere" },
            "tracks": [{ "param": "keep", "keys": [] }]
        }));
        assert!(upgrade(keyed).is_err(), "a Reduce's Keep");
        let offset = with(json!({
            "name": "Ball",
            "kind": { "type": "sphere" },
            "tracks": [{ "param": "path_offset", "keys": [] }]
        }));
        assert!(upgrade(offset).is_err(), "a Follow Spline's Path Offset");
    }

    #[test]
    fn creases_hard_edges_and_weighted_normals_are_dropped_from_a_version_5_file() {
        let v5 = json!({
            "format": "grid4d",
            "version": 5,
            "document": {
                "name": "Shot",
                "objects": [{
                    "name": "Box",
                    "kind": {
                        "type": "polygon",
                        "mesh": 0,
                        "creases": [{ "edges": [[0, 1]], "percent": 50 }],
                        "hard": { "edges": [[0, 3]] }
                    },
                    "tags": [{ "type": "phong", "angle_limit": true, "angle": 1.0, "weighted": true }]
                }]
            },
            "meshes": []
        });
        let v6 = upgrade(v5).unwrap();
        let object = &v6["document"]["objects"][0];
        assert!(object["kind"].get("creases").is_none() && object["kind"].get("hard").is_none());
        assert!(object["tags"][0].get("weighted").is_none());
        assert_eq!(object["tags"][0]["angle"], 1.0);
    }

    #[test]
    fn what_is_not_an_object_is_not_a_document() {
        assert!(matches!(upgrade(json!([5])), Err(IoError::NotADocument)));
    }
}
