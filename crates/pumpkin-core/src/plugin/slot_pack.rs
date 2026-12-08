//! Companion v2: blockstate files for the client's placeholder slot blocks.
//!
//! The companion client registers one single-state block `pumpkinslop:slot/NNNN` per plugin block
//! state (`NNNN = state id - vanilla state count`). For every plugin block whose blockstate file
//! (`assets/<ns>/blockstates/<path>.json`) is in a plugin pack, this writes
//! `assets/pumpkinslop/blockstates/slot/NNNN.json` with the variant or multipart parts that apply to
//! that state, so the models and textures of the plugin pack are used unchanged.

use std::collections::BTreeMap;

use pumpkin_data::{Block, BlockStateId};
use serde_json::{Map, Value, json};

/// Path of the slot blockstate file for `state_id`.
#[must_use]
pub fn slot_blockstate_path(state_id: u16) -> String {
    format!(
        "assets/pumpkinslop/blockstates/slot/{:04}.json",
        state_id - BlockStateId::COUNT
    )
}

/// Adds slot blockstate files for plugin blocks whose blockstates are in `assets`.
pub fn add_slot_blockstates(assets: &mut BTreeMap<String, Vec<u8>>) {
    let mut generated = Vec::new();
    for block in Block::dynamic_blocks() {
        let Some(info) = block.dynamic_info() else {
            continue;
        };
        let Some((namespace, path)) = block.name.split_once(':') else {
            continue;
        };
        let key = format!("assets/{namespace}/blockstates/{path}.json");
        let Some(source) = assets
            .get(&key)
            .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        else {
            continue;
        };
        for (index, state) in block.states.iter().enumerate() {
            let props = info.to_props(index as u16);
            if let Some(slot) = state_blockstate(&source, &props) {
                generated.push((slot_blockstate_path(state.id.as_u16()), slot));
            }
        }
    }
    for (path, value) in generated {
        if let Ok(bytes) = serde_json::to_vec(&value) {
            assets.insert(path, bytes);
        }
    }
}

/// A single-state blockstate file for one state of `source`.
#[must_use]
pub fn state_blockstate(source: &Value, props: &[(&str, &str)]) -> Option<Value> {
    if let Some(variants) = source.get("variants").and_then(Value::as_object) {
        let model = variants
            .iter()
            .find(|(key, _)| variant_matches(key, props))
            .map(|(_, model)| model.clone())?;
        let mut out = Map::new();
        out.insert(String::new(), model);
        return Some(json!({ "variants": out }));
    }
    let parts = source.get("multipart").and_then(Value::as_array)?;
    let applied: Vec<Value> = parts
        .iter()
        .filter(|part| {
            part.get("when")
                .is_none_or(|when| condition_matches(when, props))
        })
        .filter_map(|part| part.get("apply").map(|apply| json!({ "apply": apply })))
        .collect();
    Some(json!({ "multipart": applied }))
}

fn prop<'a>(props: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
    props.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn variant_matches(key: &str, props: &[(&str, &str)]) -> bool {
    key.split(',').filter(|pair| !pair.is_empty()).all(|pair| {
        pair.split_once('=')
            .is_some_and(|(name, value)| prop(props, name) == Some(value))
    })
}

fn condition_matches(when: &Value, props: &[(&str, &str)]) -> bool {
    let Some(object) = when.as_object() else {
        return false;
    };
    if let Some(any) = object.get("OR").and_then(Value::as_array) {
        return any.iter().any(|c| condition_matches(c, props));
    }
    if let Some(all) = object.get("AND").and_then(Value::as_array) {
        return all.iter().all(|c| condition_matches(c, props));
    }
    object.iter().all(|(name, expected)| {
        let expected = match expected {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let actual = prop(props, name);
        let (negate, list) = expected
            .strip_prefix('!')
            .map_or((false, expected.as_str()), |rest| (true, rest));
        let hit = actual.is_some_and(|actual| list.split('|').any(|v| v == actual));
        hit != negate
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_pick_matching_key() {
        let source = json!({ "variants": {
            "lit=false": { "model": "t:block/off" },
            "lit=true": { "model": "t:block/on" }
        }});
        let out = state_blockstate(&source, &[("lit", "true")]).unwrap();
        assert_eq!(
            out,
            json!({ "variants": { "": { "model": "t:block/on" } } })
        );
        let empty = json!({ "variants": { "": { "model": "t:block/x" } } });
        assert_eq!(
            state_blockstate(&empty, &[]).unwrap(),
            json!({ "variants": { "": { "model": "t:block/x" } } })
        );
    }

    #[test]
    fn multipart_keeps_matching_parts_unconditionally() {
        let source = json!({ "multipart": [
            { "apply": { "model": "t:block/core" } },
            { "when": { "north": "true" }, "apply": { "model": "t:block/ext", "y": 0 } },
            { "when": { "east": "true" }, "apply": { "model": "t:block/ext", "y": 90 } },
            { "when": { "OR": [{ "up": "true" }, { "down": "true" }] }, "apply": { "model": "t:block/v" } }
        ]});
        let out = state_blockstate(
            &source,
            &[
                ("north", "true"),
                ("east", "false"),
                ("up", "false"),
                ("down", "true"),
            ],
        )
        .unwrap();
        assert_eq!(
            out,
            json!({ "multipart": [
                { "apply": { "model": "t:block/core" } },
                { "apply": { "model": "t:block/ext", "y": 0 } },
                { "apply": { "model": "t:block/v" } }
            ]})
        );
    }

    #[test]
    fn condition_alternatives_and_bools() {
        assert!(condition_matches(
            &json!({ "facing": "north|south" }),
            &[("facing", "south")]
        ));
        assert!(!condition_matches(
            &json!({ "facing": "north|south" }),
            &[("facing", "east")]
        ));
        assert!(condition_matches(
            &json!({ "lit": true }),
            &[("lit", "true")]
        ));
    }
}
