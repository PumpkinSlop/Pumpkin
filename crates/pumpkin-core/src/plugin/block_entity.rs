use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;

use crate::block::entities::BlockEntity;

const MAX_NAME_LEN: usize = 128;
const MAX_TYPES: usize = 4096;

/// Registered plugin block-entity type. `name` is leaked so [`BlockEntity::resource_location`] can return `&'static str`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginBlockEntityKind {
    pub name: &'static str,
    pub ticking: bool,
}

/// Process-wide plugin block-entity types.
pub struct PluginBlockEntityRegistry {
    by_name: HashMap<String, PluginBlockEntityKind>,
}

static PLUGIN_BLOCK_ENTITIES: OnceLock<Mutex<PluginBlockEntityRegistry>> = OnceLock::new();

/// Process-wide plugin block-entity registry.
pub fn with_plugin_block_entities<R>(f: impl FnOnce(&mut PluginBlockEntityRegistry) -> R) -> R {
    let mut registry = PLUGIN_BLOCK_ENTITIES
        .get_or_init(|| Mutex::new(PluginBlockEntityRegistry::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    f(&mut registry)
}

impl PluginBlockEntityRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            by_name: HashMap::new(),
        }
    }

    /// Registers `name`. Same name updates `ticking` and reuses the leaked id.
    pub fn register_type(
        &mut self,
        name: String,
        ticking: bool,
    ) -> Result<PluginBlockEntityKind, String> {
        validate_type_name(&name)?;
        if let Some(existing) = self.by_name.get_mut(&name) {
            existing.ticking = ticking;
            return Ok(*existing);
        }
        if self.by_name.len() >= MAX_TYPES {
            return Err("plugin block-entity type limit reached".into());
        }
        let leaked: &'static str = Box::leak(name.clone().into_boxed_str());
        let kind = PluginBlockEntityKind {
            name: leaked,
            ticking,
        };
        self.by_name.insert(name, kind);
        Ok(kind)
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<PluginBlockEntityKind> {
        self.by_name.get(name).copied()
    }

    #[must_use]
    pub fn is_registered(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }
}

impl Default for PluginBlockEntityRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// NBT-backed plugin block entity. Vanilla clients are not sent a block-entity packet.
pub struct PluginBlockEntity {
    pub type_name: &'static str,
    pub position: BlockPos,
    nbt: Mutex<NbtCompound>,
    pub ticking: bool,
}

impl PluginBlockEntity {
    #[must_use]
    pub const fn new(kind: PluginBlockEntityKind, position: BlockPos, nbt: NbtCompound) -> Self {
        Self {
            type_name: kind.name,
            position,
            nbt: Mutex::new(nbt),
            ticking: kind.ticking,
        }
    }
}

/// Creates an empty plugin block entity of a registered type.
pub fn create(type_name: &str, position: BlockPos) -> Result<Arc<dyn BlockEntity>, String> {
    with_plugin_block_entities(|registry| {
        let kind = registry
            .get(type_name)
            .ok_or_else(|| format!("unknown plugin block-entity type '{type_name}'"))?;
        Ok(
            Arc::new(PluginBlockEntity::new(kind, position, NbtCompound::new()))
                as Arc<dyn BlockEntity>,
        )
    })
}

/// Reconstructs a plugin block entity from saved NBT when `id` is registered.
#[must_use]
pub fn from_nbt(nbt: &NbtCompound, position: BlockPos) -> Option<Arc<dyn BlockEntity>> {
    let id = nbt.get_string("id")?;
    with_plugin_block_entities(|registry| {
        let kind = registry.get(id)?;
        Some(Arc::new(PluginBlockEntity::new(
            kind,
            position,
            payload_from_nbt(nbt),
        )) as Arc<dyn BlockEntity>)
    })
}

fn payload_from_nbt(nbt: &NbtCompound) -> NbtCompound {
    let mut payload = NbtCompound::new();
    for (key, value) in &nbt.child_tags {
        if matches!(key.as_ref(), "id" | "x" | "y" | "z") {
            continue;
        }
        payload.put(key, value.clone());
    }
    payload
}

impl BlockEntity for PluginBlockEntity {
    fn write_nbt(&self, nbt: &mut NbtCompound) {
        let payload = self.nbt.lock().unwrap_or_else(PoisonError::into_inner);
        for (key, value) in &payload.child_tags {
            if matches!(key.as_ref(), "id" | "x" | "y" | "z") {
                continue;
            }
            nbt.put(key, value.clone());
        }
    }

    fn from_nbt(nbt: &NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let kind = nbt
            .get_string("id")
            .and_then(|id| with_plugin_block_entities(|registry| registry.get(id)))
            .unwrap_or(PluginBlockEntityKind {
                name: "pumpkin:unknown",
                ticking: false,
            });
        Self::new(kind, position, payload_from_nbt(nbt))
    }

    fn resource_location(&self) -> &'static str {
        self.type_name
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn validate_type_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err("block-entity type name is empty or too long".into());
    }
    let Some((namespace, path)) = name.split_once(':') else {
        return Err("block-entity type name must be namespaced, e.g. 'plugin:controller'".into());
    };
    if namespace.is_empty() || path.is_empty() {
        return Err("block-entity type namespace and path must be non-empty".into());
    }
    if path.contains("..") {
        return Err("block-entity type name must not contain '..'".into());
    }
    if !namespace
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.'))
        || !path.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'/')
        })
    {
        return Err(
            "block-entity type name must use [a-z0-9_.-] for the namespace and [a-z0-9_./-] for the path"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_must_be_namespaced() {
        let mut registry = PluginBlockEntityRegistry::new();
        assert!(registry.register_type("controller".into(), false).is_err());
        assert!(
            registry
                .register_type("test:controller".into(), true)
                .is_ok()
        );
    }

    #[test]
    fn reregister_updates_ticking() {
        let mut registry = PluginBlockEntityRegistry::new();
        let first = registry
            .register_type("test:reregister".into(), false)
            .unwrap();
        let second = registry
            .register_type("test:reregister".into(), true)
            .unwrap();
        assert_eq!(first.name, second.name);
        assert!(second.ticking);
        assert!(registry.get("test:reregister").unwrap().ticking);
    }

    #[test]
    fn from_nbt_round_trips_payload() {
        with_plugin_block_entities(|registry| {
            registry
                .register_type("test:nbt-roundtrip".into(), false)
                .unwrap();
        });
        let mut nbt = NbtCompound::new();
        nbt.put_string("id", "test:nbt-roundtrip".into());
        nbt.put_int("x", 1);
        nbt.put_int("y", 2);
        nbt.put_int("z", 3);
        nbt.put_int("Energy", 42);
        let entity = from_nbt(&nbt, BlockPos::new(1, 2, 3)).expect("registered type");
        assert_eq!(entity.resource_location(), "test:nbt-roundtrip");
        let mut written = NbtCompound::new();
        entity.write_internal(&mut written);
        assert_eq!(written.get_string("id"), Some("test:nbt-roundtrip"));
        assert_eq!(written.get_int("x"), Some(1));
        assert_eq!(written.get_int("Energy"), Some(42));
    }

    #[test]
    fn unknown_type_from_nbt_is_none() {
        let mut nbt = NbtCompound::new();
        nbt.put_string("id", "test:does-not-exist".into());
        assert!(from_nbt(&nbt, BlockPos::new(0, 0, 0)).is_none());
    }

    #[test]
    fn block_entity_from_nbt_accepts_plugin_types() {
        with_plugin_block_entities(|registry| {
            registry
                .register_type("test:from-nbt-hook".into(), false)
                .unwrap();
        });
        let mut nbt = NbtCompound::new();
        nbt.put_string("id", "test:from-nbt-hook".into());
        nbt.put_int("x", 0);
        nbt.put_int("y", 0);
        nbt.put_int("z", 0);
        let entity = crate::block::entities::block_entity_from_nbt(&nbt).expect("plugin type");
        assert_eq!(entity.resource_location(), "test:from-nbt-hook");
    }
}
