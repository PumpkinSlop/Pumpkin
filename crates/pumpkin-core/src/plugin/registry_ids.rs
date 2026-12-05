//! Stable ids for runtime (plugin) blocks and items.
//!
//! Chunks in the Pump format and block ticks store raw state ids, so a plugin block has to get the
//! same ids on every start. The table at `<world>/data/pumpkinslop/registry_ids.dat` lists every
//! runtime block (key and state count) and item (key) in id order. Before plugins load, each entry
//! is reserved in that order; a plugin registering the same key claims its old ids, new keys follow
//! after the table. The table is written again once registration closes.

use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};

use pumpkin_data::item::Item;
use pumpkin_data::{Block, BlockId, BlockStateId};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::nbt_compress::{read_gzip_compound_tag, write_gzip_compound_tag};
use pumpkin_nbt::tag::NbtTag;
use tracing::{info, warn};

const VERSION: i32 = 1;

/// `<world>/data/pumpkinslop/registry_ids.dat`.
#[must_use]
pub fn table_path(world: &Path) -> PathBuf {
    world
        .join("data")
        .join("pumpkinslop")
        .join("registry_ids.dat")
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IdTable {
    /// `(key, state count)` in block id order.
    pub blocks: Vec<(String, u16)>,
    /// Keys in item id order.
    pub items: Vec<String>,
}

impl IdTable {
    /// The runtime blocks and items registered right now.
    #[must_use]
    pub fn current() -> Self {
        Self {
            blocks: Block::dynamic_id_table(),
            items: Item::dynamic_id_table(),
        }
    }

    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.put_int("version", VERSION);
        nbt.put_int("vanilla_block_count", i32::from(BlockId::COUNT));
        nbt.put_int("vanilla_state_count", i32::from(BlockStateId::COUNT));
        nbt.put_int("vanilla_item_count", i32::from(Item::vanilla_count()));
        let blocks = self
            .blocks
            .iter()
            .map(|(name, states)| {
                let mut entry = NbtCompound::new();
                entry.put_string("name", name.clone());
                entry.put_int("states", i32::from(*states));
                NbtTag::Compound(entry)
            })
            .collect();
        nbt.put_list("blocks", blocks);
        let items = self
            .items
            .iter()
            .map(|name| {
                let mut entry = NbtCompound::new();
                entry.put_string("name", name.clone());
                NbtTag::Compound(entry)
            })
            .collect();
        nbt.put_list("items", items);
        nbt
    }

    /// Reads a table. Fails for another version or vanilla counts (another Minecraft version):
    /// the plugin ids would no longer follow the vanilla range.
    pub fn from_nbt(nbt: &NbtCompound) -> Result<Self, String> {
        let version = nbt.get_int("version").unwrap_or(0);
        if version != VERSION {
            return Err(format!("unsupported version {version}"));
        }
        let expect = |key: &str, value: i32| match nbt.get_int(key) {
            Some(found) if found == value => Ok(()),
            found => Err(format!(
                "{key} is {found:?}, this server has {value}; plugin ids would shift"
            )),
        };
        expect("vanilla_block_count", i32::from(BlockId::COUNT))?;
        expect("vanilla_state_count", i32::from(BlockStateId::COUNT))?;
        expect("vanilla_item_count", i32::from(Item::vanilla_count()))?;

        let compounds = |key: &str| -> Vec<&NbtCompound> {
            nbt.get_list(key)
                .unwrap_or_default()
                .iter()
                .filter_map(|tag| match tag {
                    NbtTag::Compound(entry) => Some(entry),
                    _ => None,
                })
                .collect()
        };
        let mut blocks = Vec::new();
        for entry in compounds("blocks") {
            let name = entry.get_string("name").ok_or("block entry without name")?;
            let states = entry
                .get_int("states")
                .and_then(|states| u16::try_from(states).ok())
                .filter(|states| *states > 0)
                .ok_or_else(|| format!("block {name} has no valid state count"))?;
            blocks.push((name.to_string(), states));
        }
        let mut items = Vec::new();
        for entry in compounds("items") {
            let name = entry.get_string("name").ok_or("item entry without name")?;
            items.push(name.to_string());
        }
        Ok(Self { blocks, items })
    }

    /// `Ok(None)` when there is no table yet.
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        let nbt =
            read_gzip_compound_tag(BufReader::new(file)).map_err(|error| error.to_string())?;
        Self::from_nbt(&nbt).map(Some)
    }

    /// Writes atomically (temporary file, then rename).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("dat_tmp");
        {
            let file = File::create(&temporary)?;
            write_gzip_compound_tag(self.to_nbt(), file).map_err(io::Error::other)?;
        }
        std::fs::rename(&temporary, path)
    }

    /// Reserves every entry in id order. Returns the errors (a key that is already registered).
    pub fn reserve(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for (name, states) in &self.blocks {
            if let Err(error) = Block::reserve_dynamic(name, *states) {
                errors.push(format!("block {name}: {error}"));
            }
        }
        for name in &self.items {
            if let Err(error) = Item::reserve_dynamic(name) {
                errors.push(format!("item {name}: {error}"));
            }
        }
        errors
    }
}

/// Reserves the ids of the world's table. Call before plugins register content.
pub fn reserve_for_world(world: &Path) {
    let path = table_path(world);
    match IdTable::load(&path) {
        Ok(None) => {}
        Ok(Some(table)) => {
            for error in table.reserve() {
                warn!("Stable id table {}: {error}", path.display());
            }
            info!(
                "Reserved ids of {} plugin blocks and {} plugin items from {}",
                table.blocks.len(),
                table.items.len(),
                path.display()
            );
        }
        Err(error) => warn!(
            "Ignoring stable id table {}: {error}. Plugin blocks may get new ids.",
            path.display()
        ),
    }
}

/// Writes the world's table after registration closed and warns about unclaimed entries.
pub fn save_for_world(world: &Path) {
    let missing_blocks = Block::unclaimed_dynamic_reservations();
    let missing_items = Item::unclaimed_dynamic_reservations();
    if !missing_blocks.is_empty() || !missing_items.is_empty() {
        warn!(
            "No plugin registered these blocks {missing_blocks:?} / items {missing_items:?}; they keep their ids as placeholders"
        );
    }
    let table = IdTable::current();
    if table.blocks.is_empty() && table.items.is_empty() {
        return;
    }
    let path = table_path(world);
    if let Err(error) = table.save(&path) {
        warn!(
            "Could not write stable id table {}: {error}",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_round_trips_through_nbt_and_disk() {
        let table = IdTable {
            blocks: vec![("test_ids:cable".into(), 64), ("test_ids:grid".into(), 4)],
            items: vec!["test_ids:silicon".into()],
        };
        assert_eq!(IdTable::from_nbt(&table.to_nbt()).unwrap(), table);

        let dir = std::env::temp_dir().join(format!("pumpkin-ids-{}", std::process::id()));
        let path = table_path(&dir);
        assert_eq!(IdTable::load(&path).unwrap(), None);
        table.save(&path).unwrap();
        assert_eq!(IdTable::load(&path).unwrap(), Some(table));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_table_from_other_vanilla_counts_is_refused() {
        let mut nbt = IdTable::default().to_nbt();
        nbt.put_int("vanilla_state_count", 1);
        assert!(IdTable::from_nbt(&nbt).is_err());
    }
}
