use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use pumpkin_data::{Block, BlockStateId};

const MAX_NAME_LEN: usize = 128;
const MAX_STATES_PER_REGISTER: usize = 4096;
const MAX_PROPERTIES: usize = 32;
const MAX_PROPERTY_LEN: usize = 64;

/// Vanilla client appearance for a plugin block state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackKind {
    /// Unique unused `note_block` states.
    FullBlock,
    /// Unique unused `chorus_plant` states. Cables always use this.
    Cable,
}

/// One plugin-allocated state above [`BlockStateId::COUNT`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginBlockState {
    pub id: u16,
    pub fallback_id: u16,
    pub name: String,
    pub properties: Vec<(String, String)>,
}

/// Allocates plugin state ids and unique vanilla fallbacks.
pub struct PluginBlockRegistry {
    next_id: u16,
    note_block_fallbacks: Vec<u16>,
    chorus_plant_fallbacks: Vec<u16>,
    by_id: HashMap<u16, PluginBlockState>,
    by_name: HashMap<String, Vec<u16>>,
}

static PLUGIN_BLOCKS: OnceLock<Mutex<PluginBlockRegistry>> = OnceLock::new();

/// Process-wide plugin block registry.
pub fn with_plugin_blocks<R>(f: impl FnOnce(&mut PluginBlockRegistry) -> R) -> R {
    let mut registry = PLUGIN_BLOCKS
        .get_or_init(|| Mutex::new(PluginBlockRegistry::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    f(&mut registry)
}

impl PluginBlockRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_id: BlockStateId::COUNT,
            note_block_fallbacks: Block::NOTE_BLOCK
                .states
                .iter()
                .map(|state| state.id.as_u16())
                .rev()
                .collect(),
            chorus_plant_fallbacks: Block::CHORUS_PLANT
                .states
                .iter()
                .map(|state| state.id.as_u16())
                .rev()
                .collect(),
            by_id: HashMap::new(),
            by_name: HashMap::new(),
        }
    }

    /// Allocates ids starting at [`BlockStateId::COUNT`]. Same name and properties reuse the first ids.
    pub fn register_block(
        &mut self,
        name: String,
        states: Vec<Vec<(String, String)>>,
        kind: FallbackKind,
    ) -> Result<Vec<PluginBlockState>, String> {
        validate_block_name(&name)?;
        if states.is_empty() {
            return Err("register-block requires at least one state".into());
        }
        if states.len() > MAX_STATES_PER_REGISTER {
            return Err("too many states in this register-block call".into());
        }
        for properties in &states {
            validate_properties(properties)?;
        }

        if let Some(existing_ids) = self.by_name.get(&name) {
            let existing: Vec<PluginBlockState> = existing_ids
                .iter()
                .filter_map(|id| self.by_id.get(id).cloned())
                .collect();
            if existing.len() == states.len()
                && existing
                    .iter()
                    .zip(&states)
                    .all(|(entry, properties)| entry.properties == *properties)
            {
                return Ok(existing);
            }
            return Err(format!(
                "block {name} is already registered with different states"
            ));
        }

        let needed = u16::try_from(states.len()).map_err(|_| "too many states".to_string())?;
        let remaining_ids = u16::MAX.saturating_sub(self.next_id).saturating_add(1);
        if needed > remaining_ids {
            return Err("no plugin block state ids remaining".into());
        }

        let fallbacks = match kind {
            FallbackKind::FullBlock => &mut self.note_block_fallbacks,
            FallbackKind::Cable => &mut self.chorus_plant_fallbacks,
        };
        if fallbacks.len() < states.len() {
            let kind_name = match kind {
                FallbackKind::FullBlock => "note_block",
                FallbackKind::Cable => "chorus_plant",
            };
            return Err(format!(
                "not enough unused {kind_name} states for this registration"
            ));
        }

        let mut registered = Vec::with_capacity(states.len());
        let mut ids = Vec::with_capacity(states.len());
        for properties in states {
            let id = self.next_id;
            let next_id = self
                .next_id
                .checked_add(1)
                .ok_or_else(|| "no plugin block state ids remaining".to_string())?;
            let fallback_id = fallbacks
                .pop()
                .ok_or_else(|| "fallback pool empty".to_string())?;
            self.next_id = next_id;
            let entry = PluginBlockState {
                id,
                fallback_id,
                name: name.clone(),
                properties,
            };
            self.by_id.insert(id, entry.clone());
            ids.push(id);
            registered.push(entry);
        }
        self.by_name.insert(name, ids);
        Ok(registered)
    }

    #[must_use]
    pub fn get_by_id(&self, id: u16) -> Option<PluginBlockState> {
        self.by_id.get(&id).cloned()
    }

    #[must_use]
    pub fn get_by_name(&self, name: &str) -> Vec<PluginBlockState> {
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|id| self.by_id.get(id).cloned())
            .collect()
    }

    /// Vanilla fallback, or `state_id` when it is already a vanilla id.
    #[must_use]
    pub fn fallback_id(&self, state_id: u16) -> u16 {
        self.by_id
            .get(&state_id)
            .map_or(state_id, |entry| entry.fallback_id)
    }

    #[must_use]
    pub fn is_plugin_state(&self, state_id: u16) -> bool {
        self.by_id.contains_key(&state_id)
    }
}

/// Vanilla fallback for `state_id`, or `state_id` itself when it is vanilla.
#[must_use]
pub fn plugin_fallback_id(state_id: u16) -> u16 {
    with_plugin_blocks(|registry| registry.fallback_id(state_id))
}

/// Java packet id: plugin ids for companion clients, fallbacks otherwise.
#[must_use]
pub fn java_network_block_id(logical: u16, sees_plugin: bool) -> u16 {
    if sees_plugin {
        logical
    } else {
        plugin_fallback_id(logical)
    }
}

impl Default for PluginBlockRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_block_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err("block name is empty or too long".into());
    }
    let Some((namespace, path)) = name.split_once(':') else {
        return Err("block name must be namespaced, e.g. 'plugin:block'".into());
    };
    if namespace.is_empty() || path.is_empty() {
        return Err("block name namespace and path must be non-empty".into());
    }
    if path.contains("..") {
        return Err("block name must not contain '..'".into());
    }
    if !namespace
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.'))
        || !path.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'/')
        })
    {
        return Err(
            "block name must use [a-z0-9_.-] for the namespace and [a-z0-9_./-] for the path"
                .into(),
        );
    }
    Ok(())
}

fn validate_properties(properties: &[(String, String)]) -> Result<(), String> {
    if properties.len() > MAX_PROPERTIES {
        return Err("too many properties on a plugin block state".into());
    }
    for (key, value) in properties {
        if key.is_empty() || key.len() > MAX_PROPERTY_LEN || value.len() > MAX_PROPERTY_LEN {
            return Err("property key/value is empty or too long".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_block_ids_start_after_vanilla() {
        let mut registry = PluginBlockRegistry::new();
        let states = registry
            .register_block(
                "test:controller".into(),
                vec![Vec::new(), vec![("facing".into(), "north".into())]],
                FallbackKind::FullBlock,
            )
            .unwrap();
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].id, BlockStateId::COUNT);
        assert_eq!(states[1].id, BlockStateId::COUNT + 1);
        assert!(
            Block::NOTE_BLOCK
                .states
                .iter()
                .any(|state| state.id.as_u16() == states[0].fallback_id)
        );
        assert_ne!(states[0].fallback_id, states[1].fallback_id);
        assert_eq!(registry.fallback_id(states[0].id), states[0].fallback_id);
        assert_eq!(registry.fallback_id(0), 0);
    }

    #[test]
    fn cables_use_chorus_plant() {
        let mut registry = PluginBlockRegistry::new();
        let states = registry
            .register_block("test:cable".into(), vec![Vec::new()], FallbackKind::Cable)
            .unwrap();
        assert!(
            Block::CHORUS_PLANT
                .states
                .iter()
                .any(|state| state.id.as_u16() == states[0].fallback_id)
        );
    }

    #[test]
    fn reregister_returns_same_ids() {
        let mut registry = PluginBlockRegistry::new();
        let first = registry
            .register_block("test:a".into(), vec![Vec::new()], FallbackKind::FullBlock)
            .unwrap();
        let second = registry
            .register_block("test:a".into(), vec![Vec::new()], FallbackKind::FullBlock)
            .unwrap();
        assert_eq!(first, second);
        assert!(
            registry
                .register_block(
                    "test:a".into(),
                    vec![vec![("x".into(), "1".into())]],
                    FallbackKind::FullBlock,
                )
                .is_err()
        );
    }

    #[test]
    fn cable_pool_exhaustion_is_rejected() {
        let mut registry = PluginBlockRegistry::new();
        let too_many = vec![Vec::new(); Block::CHORUS_PLANT.states.len() + 1];
        assert!(
            registry
                .register_block("test:cables".into(), too_many, FallbackKind::Cable)
                .unwrap_err()
                .contains("chorus_plant")
        );
    }

    #[test]
    fn name_must_be_namespaced() {
        let mut registry = PluginBlockRegistry::new();
        assert!(
            registry
                .register_block(
                    "controller".into(),
                    vec![Vec::new()],
                    FallbackKind::FullBlock
                )
                .is_err()
        );
    }

    #[test]
    fn java_network_id_uses_fallback_until_companion_flag() {
        let states = with_plugin_blocks(|registry| {
            registry.register_block(
                "test:network-id".into(),
                vec![Vec::new()],
                FallbackKind::FullBlock,
            )
        })
        .unwrap();
        let logical = states[0].id;
        let fallback = states[0].fallback_id;
        assert_eq!(java_network_block_id(logical, false), fallback);
        assert_eq!(java_network_block_id(logical, true), logical);
        assert_eq!(java_network_block_id(0, false), 0);
        assert!(with_plugin_blocks(
            |registry| registry.is_plugin_state(logical)
        ));
        assert!(!with_plugin_blocks(|registry| registry.is_plugin_state(0)));
    }
}
