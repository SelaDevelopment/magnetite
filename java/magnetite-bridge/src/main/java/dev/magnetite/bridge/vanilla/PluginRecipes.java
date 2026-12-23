package dev.magnetite.bridge.vanilla;

import com.google.common.collect.MapMaker;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import net.minecraft.core.HolderSet;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.ItemStackTemplate;
import net.minecraft.world.item.crafting.AbstractCookingRecipe;
import net.minecraft.world.item.crafting.BlastingRecipe;
import net.minecraft.world.item.crafting.CampfireCookingRecipe;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.crafting.ShapedRecipe;
import net.minecraft.world.item.crafting.ShapelessRecipe;
import net.minecraft.world.item.crafting.SingleItemRecipe;
import net.minecraft.world.item.crafting.SmeltingRecipe;
import net.minecraft.world.item.crafting.SmithingTransformRecipe;
import net.minecraft.world.item.crafting.SmokingRecipe;
import net.minecraft.world.item.crafting.StonecutterRecipe;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.craftbukkit.inventory.CraftItemStack;
import org.bukkit.craftbukkit.util.CraftMagicNumbers;
import org.bukkit.craftbukkit.util.CraftNamespacedKey;
import org.bukkit.inventory.RecipeChoice;

/** Adds the recipes plugins make with Minecraft's own classes to the server. */
public final class PluginRecipes {

    private static final char FIRST_SYMBOL = 'a';

    // The stacks of the ingredients that take only equal ones.
    private static final Map<Ingredient, List<ItemStack>> EXACT = new MapMaker().weakKeys().makeMap();

    private PluginRecipes() {
    }

    /** Makes an ingredient that takes only stacks equal to these. */
    public static Ingredient exact(List<ItemStack> stacks) {
        Ingredient made = Ingredient.of(stacks.stream().map(ItemStack::getItem));
        EXACT.put(made, List.copyOf(stacks));
        return made;
    }

    /** Adds a recipe to the server. */
    public static void add(RecipeHolder<?> holder) {
        Bukkit.addRecipe(convert(CraftNamespacedKey.fromMinecraft(holder.id().identifier()), holder.value()));
    }

    private static RecipeChoice choice(Ingredient ingredient) {
        List<ItemStack> exact = EXACT.get(ingredient);
        if (exact != null) {
            return RecipeChoice.exactChoice(exact.stream().map(CraftItemStack::asBukkitCopy).toList());
        }
        List<Material> materials = new ArrayList<>();
        @SuppressWarnings("unchecked")
        HolderSet<Item> items = (HolderSet<Item>) WorldLevel.get(Ingredient.class, "values", ingredient);
        items.forEach(item -> materials.add(CraftMagicNumbers.getMaterial(item.value())));
        return new RecipeChoice.MaterialChoice(materials);
    }

    private static RecipeChoice choice(Optional<Ingredient> ingredient) {
        return ingredient.map(PluginRecipes::choice).orElseGet(RecipeChoice::empty);
    }

    private static org.bukkit.inventory.ItemStack result(Class<?> type, Recipe<?> recipe) {
        ItemStackTemplate made = (ItemStackTemplate) WorldLevel.get(type, "result", recipe);
        return CraftItemStack.asBukkitCopy(made.create());
    }

    private static org.bukkit.inventory.Recipe convert(NamespacedKey key, Recipe<?> recipe) {
        return switch (recipe) {
            case ShapedRecipe shaped -> shaped(key, shaped);
            case ShapelessRecipe shapeless -> shapeless(key, shapeless);
            case SmithingTransformRecipe smithing -> new org.bukkit.inventory.SmithingTransformRecipe(key,
                    result(SmithingTransformRecipe.class, smithing), choice(smithing.templateIngredient()),
                    choice(smithing.baseIngredient()), choice(smithing.additionIngredient()));
            case StonecutterRecipe cutting -> new org.bukkit.inventory.StonecuttingRecipe(key,
                    result(SingleItemRecipe.class, cutting), choice(cutting.input()));
            case AbstractCookingRecipe cooking -> cooking(key, cooking);
            default -> throw new IllegalArgumentException("Recipes of the class " + recipe.getClass().getName()
                    + " cannot be added");
        };
    }

    private static org.bukkit.inventory.Recipe shaped(NamespacedKey key, ShapedRecipe recipe) {
        var out = new org.bukkit.inventory.ShapedRecipe(key, result(ShapedRecipe.class, recipe));
        String[] rows = new String[recipe.getHeight()];
        List<Optional<Ingredient>> ingredients = recipe.getIngredients();
        for (int y = 0; y < rows.length; y++) {
            StringBuilder row = new StringBuilder();
            for (int x = 0; x < recipe.getWidth(); x++) {
                int at = y * recipe.getWidth() + x;
                row.append(ingredients.get(at).isPresent() ? (char) (FIRST_SYMBOL + at) : ' ');
            }
            rows[y] = row.toString();
        }
        out.shape(rows);
        for (int i = 0; i < ingredients.size(); i++) {
            if (ingredients.get(i).isPresent()) {
                out.setIngredient((char) (FIRST_SYMBOL + i), choice(ingredients.get(i).get()));
            }
        }
        out.setGroup(recipe.group());
        return out;
    }

    private static org.bukkit.inventory.Recipe shapeless(NamespacedKey key, ShapelessRecipe recipe) {
        var out = new org.bukkit.inventory.ShapelessRecipe(key, result(ShapelessRecipe.class, recipe));
        @SuppressWarnings("unchecked")
        List<Ingredient> ingredients = (List<Ingredient>) WorldLevel.get(ShapelessRecipe.class, "ingredients", recipe);
        ingredients.forEach(ingredient -> out.addIngredient(choice(ingredient)));
        out.setGroup(recipe.group());
        return out;
    }

    private static org.bukkit.inventory.Recipe cooking(NamespacedKey key, AbstractCookingRecipe recipe) {
        org.bukkit.inventory.ItemStack result = result(SingleItemRecipe.class, recipe);
        RecipeChoice input = choice(recipe.input());
        float experience = recipe.experience();
        int time = recipe.cookingTime();
        return switch (recipe) {
            case SmeltingRecipe r -> new org.bukkit.inventory.FurnaceRecipe(key, result, input, experience, time);
            case BlastingRecipe r -> new org.bukkit.inventory.BlastingRecipe(key, result, input, experience, time);
            case SmokingRecipe r -> new org.bukkit.inventory.SmokingRecipe(key, result, input, experience, time);
            case CampfireCookingRecipe r ->
                    new org.bukkit.inventory.CampfireRecipe(key, result, input, experience, time);
            default -> throw new IllegalArgumentException("Recipes of the class " + recipe.getClass().getName()
                    + " cannot be added");
        };
    }
}
