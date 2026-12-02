use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use pumpkin_data::item::Item;

const MAX_NAME_LEN: usize = 128;
const MAX_ITEMS: usize = 4096;

/// One plugin-allocated item, networked as its vanilla base.
/// Vanilla clients see `vanilla-base`; the companion keys off `item-model`.
#[derive(Clone, Debug)]
pub struct PluginItem {
    pub name: String,
    pub vanilla_base: String,
    pub vanilla_base_id: u16,
    pub item_model: String,
    pub item: &'static Item,
}

/// Process-wide plugin items.
pub struct PluginItemRegistry {
    by_name: HashMap<String, PluginItem>,
}

static PLUGIN_ITEMS: OnceLock<Mutex<PluginItemRegistry>> = OnceLock::new();

/// Process-wide plugin item registry.
pub fn with_plugin_items<R>(f: impl FnOnce(&mut PluginItemRegistry) -> R) -> R {
    let mut registry = PLUGIN_ITEMS
        .get_or_init(|| Mutex::new(PluginItemRegistry::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    f(&mut registry)
}

/// Vanilla item, or a registered plugin item.
#[must_use]
pub fn resolve_item(name: &str) -> Option<&'static Item> {
    let vanilla = name.strip_prefix("minecraft:").unwrap_or(name);
    Item::from_registry_key(vanilla)
        .or_else(|| with_plugin_items(|registry| registry.get_item(name)))
}

/// `minecraft:item_model` to apply when creating a stack of a plugin item.
#[must_use]
pub fn plugin_item_model(registry_key: &str) -> Option<String> {
    with_plugin_items(|registry| {
        registry
            .get(registry_key)
            .map(|item| item.item_model.clone())
    })
}

impl PluginItemRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            by_name: HashMap::new(),
        }
    }

    /// Registers `name`. Same name, base, and model reuse the first entry.
    pub fn register_item(
        &mut self,
        name: String,
        vanilla_base: &str,
        item_model: Option<String>,
    ) -> Result<PluginItem, String> {
        validate_type_name(&name)?;
        let base_key = vanilla_base
            .strip_prefix("minecraft:")
            .unwrap_or(vanilla_base);
        let Some(base) = Item::from_registry_key(base_key) else {
            return Err(format!("unknown vanilla base item '{vanilla_base}'"));
        };
        let item_model = item_model.unwrap_or_else(|| name.clone());
        if item_model.len() > MAX_NAME_LEN {
            return Err("item-model is too long".into());
        }
        if let Some(existing) = self.by_name.get(&name) {
            if existing.vanilla_base_id != base.id || existing.item_model != item_model {
                return Err(
                    "item is already registered with a different vanilla base or item-model".into(),
                );
            }
            return Ok(existing.clone());
        }
        if self.by_name.len() >= MAX_ITEMS {
            return Err("plugin item limit reached".into());
        }
        let leaked_name: &'static str = Box::leak(name.clone().into_boxed_str());
        let item: &'static Item = Box::leak(Box::new(Item {
            id: base.id,
            registry_key: leaked_name,
            crafting_remainder: base.crafting_remainder,
            components: base.components,
        }));
        let plugin_item = PluginItem {
            name: name.clone(),
            vanilla_base: format!("minecraft:{base_key}"),
            vanilla_base_id: base.id,
            item_model,
            item,
        };
        self.by_name.insert(name, plugin_item.clone());
        Ok(plugin_item)
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&PluginItem> {
        self.by_name.get(name)
    }

    #[must_use]
    pub fn get_item(&self, name: &str) -> Option<&'static Item> {
        self.by_name.get(name).map(|item| item.item)
    }
}

impl Default for PluginItemRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_type_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err("item name is empty or too long".into());
    }
    let Some((namespace, path)) = name.split_once(':') else {
        return Err("item name must be namespaced, e.g. 'plugin:silicon'".into());
    };
    if namespace.is_empty() || path.is_empty() {
        return Err("item name namespace and path must be non-empty".into());
    }
    if path.contains("..") {
        return Err("item name must not contain '..'".into());
    }
    if !namespace
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.'))
        || !path.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'/')
        })
    {
        return Err(
            "item name must use [a-z0-9_.-] for the namespace and [a-z0-9_./-] for the path".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_must_be_namespaced() {
        let mut registry = PluginItemRegistry::new();
        assert!(
            registry
                .register_item("silicon".into(), "minecraft:paper", None)
                .is_err()
        );
        assert!(
            registry
                .register_item("test:silicon".into(), "minecraft:paper", None)
                .is_ok()
        );
    }

    #[test]
    fn unknown_vanilla_base_is_rejected() {
        let mut registry = PluginItemRegistry::new();
        assert!(
            registry
                .register_item("test:nope".into(), "minecraft:not-an-item", None)
                .is_err()
        );
    }

    #[test]
    fn uses_vanilla_base_id_and_defaults_item_model() {
        let mut registry = PluginItemRegistry::new();
        let item = registry
            .register_item("test:silicon".into(), "paper", None)
            .unwrap();
        assert_eq!(item.vanilla_base_id, Item::PAPER.id);
        assert_eq!(item.item.id, Item::PAPER.id);
        assert_eq!(item.item.registry_key, "test:silicon");
        assert_eq!(item.item_model, "test:silicon");
        assert_eq!(item.vanilla_base, "minecraft:paper");
    }

    #[test]
    fn reregister_same_definition_returns_same_item() {
        let mut registry = PluginItemRegistry::new();
        let first = registry
            .register_item(
                "test:reregister".into(),
                "minecraft:paper",
                Some("jos:reregister".into()),
            )
            .unwrap();
        let second = registry
            .register_item(
                "test:reregister".into(),
                "paper",
                Some("jos:reregister".into()),
            )
            .unwrap();
        assert!(std::ptr::eq(first.item, second.item));
        assert_eq!(first.item_model, second.item_model);
    }

    #[test]
    fn resolve_item_finds_plugin_items() {
        with_plugin_items(|registry| {
            registry
                .register_item("test:resolve-item".into(), "minecraft:paper", None)
                .unwrap();
        });
        let item = resolve_item("test:resolve-item").unwrap();
        assert_eq!(item.registry_key, "test:resolve-item");
        assert_eq!(item.id, Item::PAPER.id);
        assert_eq!(
            plugin_item_model("test:resolve-item").as_deref(),
            Some("test:resolve-item")
        );
    }

    #[test]
    fn reregister_different_model_is_rejected() {
        let mut registry = PluginItemRegistry::new();
        registry
            .register_item(
                "test:mismatch".into(),
                "minecraft:paper",
                Some("a:model".into()),
            )
            .unwrap();
        assert!(
            registry
                .register_item(
                    "test:mismatch".into(),
                    "minecraft:paper",
                    Some("b:model".into()),
                )
                .is_err()
        );
    }
}
