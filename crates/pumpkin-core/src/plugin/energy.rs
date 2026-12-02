use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use pumpkin_util::math::position::BlockPos;
use uuid::Uuid;

const MAX_STORAGES: usize = 65_536;

/// Pumpkin Flux stored at one plugin block-entity position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Storage {
    pub stored: i64,
    pub capacity: i64,
    pub max_insert: i64,
    pub max_extract: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct EnergyKey {
    world: Uuid,
    pos: BlockPos,
}

/// Process-wide Pumpkin Flux storage keyed by world uuid and block position.
pub struct EnergyRegistry {
    storages: HashMap<EnergyKey, Storage>,
}

static ENERGY: OnceLock<Mutex<EnergyRegistry>> = OnceLock::new();

/// Process-wide energy registry.
pub fn with_energy<R>(f: impl FnOnce(&mut EnergyRegistry) -> R) -> R {
    let mut registry = ENERGY
        .get_or_init(|| Mutex::new(EnergyRegistry::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    f(&mut registry)
}

/// Energy APIs that mutate storage require a plugin block entity at `pos`.
pub fn require_plugin_block_entity(
    world: &crate::world::World,
    pos: BlockPos,
) -> Result<(), String> {
    if world.get_plugin_block_entity_type(&pos).is_none() {
        return Err("no plugin block entity at that position".into());
    }
    Ok(())
}

impl EnergyRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            storages: HashMap::new(),
        }
    }

    /// Create or replace storage. Replacing keeps stored PF, clamped to the new capacity.
    pub fn set_storage(
        &mut self,
        world: Uuid,
        pos: BlockPos,
        capacity: i64,
        max_insert: i64,
        max_extract: i64,
    ) -> Result<Storage, String> {
        validate_non_negative("capacity", capacity)?;
        validate_non_negative("max-insert", max_insert)?;
        validate_non_negative("max-extract", max_extract)?;
        let key = EnergyKey { world, pos };
        if let Some(existing) = self.storages.get_mut(&key) {
            existing.capacity = capacity;
            existing.max_insert = max_insert;
            existing.max_extract = max_extract;
            existing.stored = existing.stored.min(capacity);
            return Ok(*existing);
        }
        if self.storages.len() >= MAX_STORAGES {
            return Err("energy storage limit reached".into());
        }
        let storage = Storage {
            stored: 0,
            capacity,
            max_insert,
            max_extract,
        };
        self.storages.insert(key, storage);
        Ok(storage)
    }

    #[must_use]
    pub fn get(&self, world: Uuid, pos: BlockPos) -> Option<Storage> {
        self.storages.get(&EnergyKey { world, pos }).copied()
    }

    /// Insert up to `amount` PF. Returns accepted amount.
    pub fn insert(&mut self, world: Uuid, pos: BlockPos, amount: i64) -> Result<i64, String> {
        validate_non_negative("amount", amount)?;
        let storage = self
            .storages
            .get_mut(&EnergyKey { world, pos })
            .ok_or_else(|| "no energy storage at that position".to_string())?;
        let room = storage.capacity.saturating_sub(storage.stored);
        let accepted = amount.min(storage.max_insert).min(room);
        storage.stored += accepted;
        Ok(accepted)
    }

    /// Extract up to `amount` PF. Returns extracted amount.
    pub fn extract(&mut self, world: Uuid, pos: BlockPos, amount: i64) -> Result<i64, String> {
        validate_non_negative("amount", amount)?;
        let storage = self
            .storages
            .get_mut(&EnergyKey { world, pos })
            .ok_or_else(|| "no energy storage at that position".to_string())?;
        let taken = amount.min(storage.max_extract).min(storage.stored);
        storage.stored -= taken;
        Ok(taken)
    }

    /// Move PF from `from` to `to`. Leftover extract is refunded to `from`.
    pub fn transfer(
        &mut self,
        world: Uuid,
        from: BlockPos,
        to: BlockPos,
        amount: i64,
    ) -> Result<i64, String> {
        validate_non_negative("amount", amount)?;
        if from == to {
            return Ok(0);
        }
        let extracted = self.extract(world, from, amount)?;
        match self.insert(world, to, extracted) {
            Ok(accepted) => {
                let leftover = extracted - accepted;
                if leftover > 0 {
                    let source = self
                        .storages
                        .get_mut(&EnergyKey { world, pos: from })
                        .ok_or_else(|| "no energy storage at that position".to_string())?;
                    source.stored = source.stored.saturating_add(leftover).min(source.capacity);
                }
                Ok(accepted)
            }
            Err(err) => {
                if extracted > 0 {
                    let source = self
                        .storages
                        .get_mut(&EnergyKey { world, pos: from })
                        .ok_or_else(|| "no energy storage at that position".to_string())?;
                    source.stored = source.stored.saturating_add(extracted).min(source.capacity);
                }
                Err(err)
            }
        }
    }

    pub fn remove(&mut self, world: Uuid, pos: BlockPos) {
        self.storages.remove(&EnergyKey { world, pos });
    }
}

impl Default for EnergyRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_non_negative(name: &str, value: i64) -> Result<(), String> {
    if value < 0 {
        return Err(format!("{name} must not be negative"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_uuid(tag: u128) -> Uuid {
        Uuid::from_u128(0x000E_1E46_0000_0000_0000_0000_0000_0000 | tag)
    }

    fn pos(x: i32) -> BlockPos {
        BlockPos::new(x, 64, 0)
    }

    #[test]
    fn set_then_get_round_trips() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(1);
        let storage = registry
            .set_storage(world, pos(0), 10_000, 100, 50)
            .unwrap();
        assert_eq!(storage.stored, 0);
        assert_eq!(storage.capacity, 10_000);
        assert_eq!(storage.max_insert, 100);
        assert_eq!(storage.max_extract, 50);
        assert_eq!(registry.get(world, pos(0)), Some(storage));
    }

    #[test]
    fn insert_is_limited_by_rate_and_capacity() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(2);
        registry.set_storage(world, pos(0), 150, 100, 100).unwrap();
        assert_eq!(registry.insert(world, pos(0), 80).unwrap(), 80);
        assert_eq!(registry.insert(world, pos(0), 80).unwrap(), 70);
        assert_eq!(registry.get(world, pos(0)).unwrap().stored, 150);
        assert_eq!(registry.insert(world, pos(0), 10).unwrap(), 0);
    }

    #[test]
    fn extract_is_limited_by_rate_and_stored() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(3);
        registry
            .set_storage(world, pos(0), 1_000, 1_000, 40)
            .unwrap();
        registry.insert(world, pos(0), 100).unwrap();
        assert_eq!(registry.extract(world, pos(0), 80).unwrap(), 40);
        assert_eq!(registry.extract(world, pos(0), 80).unwrap(), 40);
        assert_eq!(registry.extract(world, pos(0), 80).unwrap(), 20);
        assert_eq!(registry.get(world, pos(0)).unwrap().stored, 0);
    }

    #[test]
    fn transfer_refunds_when_destination_is_full() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(4);
        registry
            .set_storage(world, pos(0), 1_000, 1_000, 1_000)
            .unwrap();
        registry.set_storage(world, pos(1), 30, 20, 1_000).unwrap();
        registry.insert(world, pos(0), 100).unwrap();
        assert_eq!(registry.transfer(world, pos(0), pos(1), 50).unwrap(), 20);
        assert_eq!(registry.get(world, pos(0)).unwrap().stored, 80);
        assert_eq!(registry.get(world, pos(1)).unwrap().stored, 20);
    }

    #[test]
    fn transfer_same_position_is_zero() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(5);
        registry.set_storage(world, pos(0), 100, 100, 100).unwrap();
        registry.insert(world, pos(0), 40).unwrap();
        assert_eq!(registry.transfer(world, pos(0), pos(0), 10).unwrap(), 0);
        assert_eq!(registry.get(world, pos(0)).unwrap().stored, 40);
    }

    #[test]
    fn replace_clamps_stored_to_new_capacity() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(6);
        registry.set_storage(world, pos(0), 200, 200, 200).unwrap();
        registry.insert(world, pos(0), 150).unwrap();
        let storage = registry.set_storage(world, pos(0), 80, 10, 10).unwrap();
        assert_eq!(storage.stored, 80);
        assert_eq!(storage.capacity, 80);
        assert_eq!(storage.max_insert, 10);
    }

    #[test]
    fn negative_values_are_rejected() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(7);
        assert!(registry.set_storage(world, pos(0), -1, 0, 0).is_err());
        registry.set_storage(world, pos(0), 10, 10, 10).unwrap();
        assert!(registry.insert(world, pos(0), -1).is_err());
        assert!(registry.extract(world, pos(0), -1).is_err());
    }

    #[test]
    fn missing_storage_is_rejected() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(8);
        assert!(registry.insert(world, pos(0), 1).is_err());
        assert!(registry.extract(world, pos(0), 1).is_err());
        assert!(registry.transfer(world, pos(0), pos(1), 1).is_err());
    }

    #[test]
    fn remove_drops_storage() {
        let mut registry = EnergyRegistry::new();
        let world = unique_uuid(9);
        registry.set_storage(world, pos(0), 10, 10, 10).unwrap();
        registry.remove(world, pos(0));
        assert_eq!(registry.get(world, pos(0)), None);
    }

    #[test]
    fn process_wide_get_sees_insert() {
        let world = unique_uuid(10);
        with_energy(|registry| {
            registry.set_storage(world, pos(0), 50, 50, 50).unwrap();
            registry.insert(world, pos(0), 12).unwrap();
        });
        assert_eq!(
            with_energy(|registry| registry.get(world, pos(0)))
                .unwrap()
                .stored,
            12
        );
        with_energy(|registry| registry.remove(world, pos(0)));
    }
}
