//! Format version 6 (Grid4D 1.3), frozen. Read only, upgraded to version 7.
//!
//! Version 7 keeps version 6's layout and only adds to it, so a version 6
//! `document.json` is read by turning it into a version 7 one ([`upgrade`], a
//! change of the JSON itself; the mechanism is [`crate::upgrade`]) and then
//! upgraded further by version 7. This module is the whole difference between the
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

use serde_json::{Map, Value, json};

use crate::{
    IoError,
    upgrade::{Added, NewValue, Place, additions, rewrite_kinds},
};

pub(crate) const VERSION: u32 = 6;

/// Everything version 7 adds as fields, by step of Phase 18.
const ADDED: &[Added] = &[
    // Step 18.2: effectors' field lists (a version 6 effector gets one from
    // its falloff, below).
    // Step 18.4: their weight and visibility.
    Added {
        place: Place::Kind("plain_effector"),
        fields: &["fields", "weight", "visibility"],
    },
    Added {
        place: Place::Kind("random_effector"),
        fields: &["fields", "weight", "visibility"],
    },
    // Step 18.3: a deformer's field list (on the object).
    Added {
        place: Place::Object,
        fields: &["fields"],
    },
];

/// Every value version 7 adds to a closed set, by step of Phase 18.
const NEW_VALUES: &[NewValue] = &[
    // Step 18.2: field objects.
    NewValue {
        field: "type",
        value: "field",
    },
    // Step 18.3: the Vertex Map tag and the Point Offsets deformer.
    NewValue {
        field: "type",
        value: "vertex_map",
    },
    NewValue {
        field: "type",
        value: "point_offsets",
    },
    // Step 18.4: the Cloner's new layouts and scattering, the Clone
    // Selection tag.
    NewValue {
        field: "mode",
        value: "along_spline",
    },
    NewValue {
        field: "mode",
        value: "honeycomb",
    },
    NewValue {
        field: "distribution",
        value: "surface",
    },
    NewValue {
        field: "type",
        value: "clone_selection",
    },
    // Step 18.8: the Delay effector, Trails, Delay and Decay layers.
    NewValue {
        field: "type",
        value: "delay_effector",
    },
    NewValue {
        field: "type",
        value: "trails",
    },
    NewValue {
        field: "type",
        value: "delay",
    },
    NewValue {
        field: "type",
        value: "decay",
    },
    // Step 18.7: the Fracture.
    NewValue {
        field: "type",
        value: "fracture",
    },
    // Step 18.6: the Matrix and Text Clones.
    NewValue {
        field: "type",
        value: "matrix",
    },
    NewValue {
        field: "type",
        value: "text_clones",
    },
    // Step 18.5: the nine new effectors.
    NewValue {
        field: "type",
        value: "picture_effector",
    },
    NewValue {
        field: "type",
        value: "formula_effector",
    },
    NewValue {
        field: "type",
        value: "step_effector",
    },
    NewValue {
        field: "type",
        value: "time_effector",
    },
    NewValue {
        field: "type",
        value: "look_at_effector",
    },
    NewValue {
        field: "type",
        value: "spacing_effector",
    },
    NewValue {
        field: "type",
        value: "volume_effector",
    },
    NewValue {
        field: "type",
        value: "along_spline_effector",
    },
    NewValue {
        field: "type",
        value: "copy_from_effector",
    },
];

/// A version 6 `document.json`, already parsed, as version 7 (see the module
/// documentation).
pub(crate) fn upgrade(json: Value) -> Result<Value, IoError> {
    let mut json = additions(json, VERSION, ADDED, NEW_VALUES)?;
    if let Some(document) = json.get_mut("document") {
        for kind in ["plain_effector", "random_effector"] {
            for place in ["objects", "takes"] {
                if let Some(value) = document.get_mut(place) {
                    rewrite_kinds(value, kind, &mut falloff_to_fields);
                }
            }
        }
    }
    Ok(json)
}

/// Step 18.2: a version 6 effector's `falloff` (`shape`, `size`, `soft`;
/// absent: Infinite) as version 7's `fields` — nothing for Infinite (an empty
/// list works everywhere), else one inline shape whose value is exactly the
/// falloff's weight (`fade` = the soft edge, a smooth fall).
fn falloff_to_fields(kind: &mut Map<String, Value>) {
    let Some(falloff) = kind.remove("falloff") else {
        return;
    };
    let shape = falloff.get("shape").and_then(Value::as_str).unwrap_or("infinite");
    if !matches!(shape, "sphere" | "box" | "linear") {
        return;
    }
    let mut field = Map::new();
    field.insert("type".to_owned(), Value::from(shape));
    if let Some(size) = falloff.get("size") {
        field.insert("size".to_owned(), size.clone());
    }
    if let Some(soft) = falloff.get("soft") {
        field.insert("fade".to_owned(), soft.clone());
    }
    field.insert("interpolation".to_owned(), Value::from("smooth"));
    kind.insert("fields".to_owned(), json!([{ "field": field }]));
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
    fn falloffs_become_field_lists_and_new_values_are_refused() {
        let effector = |falloff: Option<Value>| {
            let mut kind = json!({ "type": "plain_effector", "strength": 1.0, "seed": 1 });
            if let Some(falloff) = falloff {
                kind["falloff"] = falloff;
            }
            json!({
                "format": "grid4d",
                "version": 6,
                "document": {
                    "name": "Shot",
                    "objects": [{ "name": "E", "kind": kind.clone() }],
                    "takes": { "takes": [{ "name": "T", "objects": [{ "object": 0, "parameters": kind }] }] }
                },
                "meshes": []
            })
        };
        let v7 = upgrade(effector(Some(
            json!({ "shape": "box", "size": [1.0, 2.0, 3.0], "soft": 0.25 }),
        )))
        .unwrap();
        let want =
            json!([{ "field": { "type": "box", "size": [1.0, 2.0, 3.0], "fade": 0.25, "interpolation": "smooth" } }]);
        let kind = &v7["document"]["objects"][0]["kind"];
        assert_eq!(kind["fields"], want);
        assert!(kind.get("falloff").is_none());
        assert_eq!(
            v7["document"]["takes"]["takes"][0]["objects"][0]["parameters"]["fields"], want,
            "in takes too"
        );
        for infinite in [
            None,
            Some(json!({ "shape": "infinite", "size": [9.0, 9.0, 9.0], "soft": 0.1 })),
        ] {
            let v7 = upgrade(effector(infinite)).unwrap();
            let kind = &v7["document"]["objects"][0]["kind"];
            assert!(kind.get("fields").is_none() && kind.get("falloff").is_none());
        }
        // A list a version 6 file should not have is dropped.
        let mut odd = effector(None);
        odd["document"]["objects"][0]["kind"]["fields"] = json!([{ "modifier": { "type": "invert" } }]);
        odd["document"]["objects"][0]["fields"] = json!([{ "modifier": { "type": "invert" } }]);
        let odd = upgrade(odd).unwrap();
        assert!(odd["document"]["objects"][0]["kind"].get("fields").is_none());
        assert!(
            odd["document"]["objects"][0].get("fields").is_none(),
            "a deformer's too"
        );
        let mut field = effector(None);
        field["document"]["objects"][0]["kind"] = json!({ "type": "field", "field": { "type": "sphere" } });
        assert!(upgrade(field).is_err(), "field objects are version 7's");
        // Step 18.4: an effector's weight and visibility are dropped; the new
        // layouts are refused.
        let mut weighted = effector(None);
        weighted["document"]["objects"][0]["kind"]["weight"] = json!(0.5);
        weighted["document"]["objects"][0]["kind"]["visibility"] = json!("hide");
        let weighted = upgrade(weighted).unwrap();
        let kind = &weighted["document"]["objects"][0]["kind"];
        assert!(kind.get("weight").is_none() && kind.get("visibility").is_none());
        for layout in [
            json!({ "mode": "honeycomb", "columns": 2, "rows": 2, "width": 1.0, "height": 1.0, "offset": 0.5 }),
            json!({ "mode": "object", "distribution": "surface", "align": true }),
        ] {
            let mut cloner = effector(None);
            cloner["document"]["objects"][0]["kind"] = json!({ "type": "cloner", "layout": layout });
            assert!(upgrade(cloner).is_err(), "{layout}");
        }
        // Step 18.5: the new effectors are refused.
        let mut time = effector(None);
        time["document"]["objects"][0]["kind"] =
            json!({ "type": "time_effector", "effector": { "strength": 1.0, "seed": 1 } });
        assert!(upgrade(time).is_err());
    }

    #[test]
    fn what_is_not_an_object_is_not_a_document() {
        assert!(matches!(upgrade(json!([6])), Err(IoError::NotADocument)));
    }
}
