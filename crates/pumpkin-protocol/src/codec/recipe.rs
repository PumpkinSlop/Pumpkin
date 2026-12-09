use pumpkin_data::recipes::RecipeCategoryTypes;

use pumpkin_data::item::Item;
use pumpkin_data::tag::Taggable;

#[derive(Clone, Debug)]
pub enum OwnedRecipeIngredient {
    Simple(String),
    Tagged(String),
    OneOf(Vec<String>),
}

impl OwnedRecipeIngredient {
    #[must_use]
    pub fn match_item(&self, item: &Item) -> bool {
        match self {
            Self::Simple(id) => same_item_key(id, item),
            Self::Tagged(tag) => item.is_tagged_with(tag).unwrap_or(false),
            Self::OneOf(ids) => ids.iter().any(|id| same_item_key(id, item)),
        }
    }
}

/// `id` names `item`. Vanilla ids may omit `minecraft:`; plugin items keep their own
/// namespace in `registry_key` (e.g. `jos:silicon`).
fn same_item_key(id: &str, item: &Item) -> bool {
    id.strip_prefix("minecraft:").unwrap_or(id) == item.registry_key
}

/// Whether `id` is an item key outside the vanilla registry (a plugin item).
#[must_use]
pub fn is_plugin_item_key(id: &str) -> bool {
    let key = id.strip_prefix("minecraft:").unwrap_or(id);
    key.contains(':')
}

impl OwnedRecipeIngredient {
    /// Whether this ingredient names a plugin item (tags are treated as vanilla).
    #[must_use]
    pub fn references_plugin_item(&self) -> bool {
        match self {
            Self::Simple(id) => is_plugin_item_key(id),
            Self::Tagged(_) => false,
            Self::OneOf(ids) => ids.iter().any(|id| is_plugin_item_key(id)),
        }
    }
}

#[derive(Clone, Debug)]
pub struct OwnedRecipeResult {
    pub item_id: String,
    pub count: u8,
    // TODO: Add components/enchantments if needed for the display result
}

#[derive(Clone, Debug)]
pub enum OwnedCraftingRecipe {
    Shaped {
        recipe_id: Option<String>,
        category: RecipeCategoryTypes,
        group: Option<String>,
        show_notification: bool,
        key: Vec<(char, OwnedRecipeIngredient)>,
        pattern: Vec<String>,
        result: OwnedRecipeResult,
    },
    Shapeless {
        recipe_id: Option<String>,
        category: RecipeCategoryTypes,
        group: Option<String>,
        ingredients: Vec<OwnedRecipeIngredient>,
        result: OwnedRecipeResult,
    },
}

#[derive(Clone, Debug)]
pub struct OwnedCookingRecipe {
    pub recipe_id: String,
    pub category: RecipeCategoryTypes,
    pub group: Option<String>,
    pub ingredient: OwnedRecipeIngredient,
    pub cooking_time: i32,
    pub experience: f32,
    pub result: OwnedRecipeResult,
}

#[derive(Clone, Debug)]
pub enum OwnedCookingRecipeType {
    Blasting(OwnedCookingRecipe),
    Smelting(OwnedCookingRecipe),
    Smoking(OwnedCookingRecipe),
    CampfireCooking(OwnedCookingRecipe),
}

#[derive(Clone, Debug)]
pub struct OwnedBrewingRecipe {
    pub recipe_id: String,
    pub input_item: String,
    pub input_potion: Option<String>,
    pub reagent: String,
    pub output_item: String,
    pub output_potion: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OwnedStonecutterRecipe {
    pub recipe_id: String,
    pub group: Option<String>,
    pub ingredient: OwnedRecipeIngredient,
    pub result: OwnedRecipeResult,
}

#[derive(Clone, Debug)]
pub struct OwnedSmithingTransformRecipe {
    pub recipe_id: String,
    pub template: OwnedRecipeIngredient,
    pub base: OwnedRecipeIngredient,
    pub addition: OwnedRecipeIngredient,
    pub result: OwnedRecipeResult,
}

#[derive(Clone, Debug)]
pub struct OwnedSmithingTrimRecipe {
    pub recipe_id: String,
    pub template: OwnedRecipeIngredient,
    pub base: OwnedRecipeIngredient,
    pub addition: OwnedRecipeIngredient,
    pub pattern: String,
}

#[derive(Clone, Debug)]
pub struct OwnedSpecialCraftingRecipe {
    pub recipe_id: String,
    pub category: RecipeCategoryTypes,
}

#[derive(Clone, Debug)]
pub enum DynamicRecipe {
    Crafting(OwnedCraftingRecipe),
    Cooking(OwnedCookingRecipeType),
    Brewing(OwnedBrewingRecipe),
    Stonecutting(OwnedStonecutterRecipe),
    SmithingTransform(OwnedSmithingTransformRecipe),
    SmithingTrim(OwnedSmithingTrimRecipe),
    SpecialCrafting(OwnedSpecialCraftingRecipe),
}

impl DynamicRecipe {
    /// Whether the recipe's result or a crafting/cooking ingredient is a plugin item.
    /// Such recipes are matched by crafting tables and furnaces but kept out of the
    /// vanilla recipe book, whose displays only carry vanilla item ids safely.
    #[must_use]
    pub fn references_plugin_items(&self) -> bool {
        match self {
            Self::Crafting(OwnedCraftingRecipe::Shaped { key, result, .. }) => {
                is_plugin_item_key(&result.item_id)
                    || key.iter().any(|(_, i)| i.references_plugin_item())
            }
            Self::Crafting(OwnedCraftingRecipe::Shapeless {
                ingredients,
                result,
                ..
            }) => {
                is_plugin_item_key(&result.item_id)
                    || ingredients
                        .iter()
                        .any(OwnedRecipeIngredient::references_plugin_item)
            }
            Self::Cooking(
                OwnedCookingRecipeType::Blasting(r)
                | OwnedCookingRecipeType::Smelting(r)
                | OwnedCookingRecipeType::Smoking(r)
                | OwnedCookingRecipeType::CampfireCooking(r),
            ) => is_plugin_item_key(&r.result.item_id) || r.ingredient.references_plugin_item(),
            _ => false,
        }
    }

    #[must_use]
    pub fn recipe_id(&self) -> Option<&str> {
        match self {
            Self::Crafting(
                OwnedCraftingRecipe::Shaped { recipe_id, .. }
                | OwnedCraftingRecipe::Shapeless { recipe_id, .. },
            ) => recipe_id.as_deref(),
            Self::Cooking(
                OwnedCookingRecipeType::Blasting(r)
                | OwnedCookingRecipeType::Smelting(r)
                | OwnedCookingRecipeType::Smoking(r)
                | OwnedCookingRecipeType::CampfireCooking(r),
            ) => Some(&r.recipe_id),
            Self::Brewing(r) => Some(&r.recipe_id),
            Self::Stonecutting(r) => Some(&r.recipe_id),
            Self::SmithingTransform(r) => Some(&r.recipe_id),
            Self::SmithingTrim(r) => Some(&r.recipe_id),
            Self::SpecialCrafting(r) => Some(&r.recipe_id),
        }
    }
}

#[cfg(test)]
mod plugin_recipe_tests {
    use super::*;

    #[test]
    fn plugin_item_keys_are_detected() {
        assert!(is_plugin_item_key("jos:silicon"));
        assert!(!is_plugin_item_key("minecraft:quartz"));
        assert!(!is_plugin_item_key("quartz"));
        let smelt = DynamicRecipe::Cooking(OwnedCookingRecipeType::Smelting(OwnedCookingRecipe {
            recipe_id: "jos:silicon".into(),
            category: RecipeCategoryTypes::Misc,
            group: None,
            ingredient: OwnedRecipeIngredient::Simple("minecraft:quartz".into()),
            cooking_time: 200,
            experience: 0.5,
            result: OwnedRecipeResult {
                item_id: "jos:silicon".into(),
                count: 1,
            },
        }));
        assert!(smelt.references_plugin_items());
    }

    #[test]
    fn vanilla_ingredient_matches_with_or_without_namespace() {
        assert!(OwnedRecipeIngredient::Simple("minecraft:quartz".into()).match_item(&Item::QUARTZ));
        assert!(OwnedRecipeIngredient::Simple("quartz".into()).match_item(&Item::QUARTZ));
        assert!(!OwnedRecipeIngredient::Simple("jos:quartz".into()).match_item(&Item::QUARTZ));
    }
}
