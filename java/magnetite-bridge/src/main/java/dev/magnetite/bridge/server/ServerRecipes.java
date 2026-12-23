package dev.magnetite.bridge.server;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.plugin.MagnetitePluginManager;
import dev.magnetite.bridge.registry.GameData;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HexFormat;
import java.util.IdentityHashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.kyori.adventure.key.Key;
import org.bukkit.Bukkit;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.inventory.BlastingRecipe;
import org.bukkit.inventory.BrewingRecipe;
import org.bukkit.inventory.CampfireRecipe;
import org.bukkit.inventory.ComplexRecipe;
import org.bukkit.inventory.CookingRecipe;
import org.bukkit.inventory.CraftingRecipe;
import org.bukkit.inventory.FurnaceRecipe;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.Recipe;
import org.bukkit.inventory.RecipeChoice;
import org.bukkit.inventory.ShapedRecipe;
import org.bukkit.inventory.ShapelessRecipe;
import org.bukkit.inventory.SmithingTransformRecipe;
import org.bukkit.inventory.SmithingTrimRecipe;
import org.bukkit.inventory.SmokingRecipe;
import org.bukkit.inventory.StonecuttingRecipe;
import org.bukkit.inventory.TransmuteRecipe;
import org.bukkit.inventory.meta.trim.TrimPattern;
import org.bukkit.inventory.recipe.CookingBookCategory;
import org.bukkit.inventory.recipe.CraftingBookCategory;
import org.jspecify.annotations.Nullable;

/** Server recipes through the recipe host call. */
@SuppressWarnings({"deprecation", "removal"})
public final class ServerRecipes {

    static final int ADD = 0;
    static final int REMOVE = 1;
    static final int GET = 2;
    static final int LIST = 3;
    static final int CLEAR = 4;
    static final int RESET = 5;
    static final int CHANGES = 6;

    private static final int SHAPED = 0;
    private static final int SHAPELESS = 1;
    private static final int COOKING = 2;
    private static final int STONECUTTING = 3;
    private static final int SMITH_TRANSFORM = 4;
    private static final int TRANSMUTE = 5;
    private static final int SMITH_TRIM = 6;
    private static final int SPECIAL = 7;
    private static final int BREWING = 8;

    /** Key of the ingredient object that lists exact stacks. */
    public static final String EXACT = "magnetite:exact";
    /** Key of the result field that holds the exact stack. */
    public static final String ITEM = "magnetite:item";
    /** Key of the ingredient object that names a predicate choice. */
    static final String PREDICATE = "magnetite:predicate";
    /** Key of the recipe flag that turns off copying the smithing base components. */
    static final String COPY = "magnetite:copy_components";

    // Field that names a special recipe Rust knows.
    private static final String KNOWN = "magnetite:known";

    // Ingredient count that marks a choice of an item tag in recipe descriptions.
    private static final int TAG_MARK = Integer.MIN_VALUE + 1;

    // Ingredient count that marks a predicate choice in recipe descriptions.
    private static final int PREDICATE_MARK = Integer.MIN_VALUE;

    // Predicate choices by the id Rust asks about.
    private static final Map<Integer, RecipeChoice.PredicateChoice> PREDICATES =
            new ConcurrentHashMap<>();
    private static final Map<RecipeChoice.PredicateChoice, Integer> PREDICATE_IDS =
            Collections.synchronizedMap(new IdentityHashMap<>());
    private static final AtomicInteger NEXT_PREDICATE =
            new AtomicInteger(1);

    private ServerRecipes() {
    }

    private static HostCall.Result call(Wire.Writer w) {
        return HostCall.call(HostCall.RECIPE, 0, w.toBytes());
    }

    /** A recipe that differs from the game or no text for a removed one. */
    public record Change(String id, @Nullable String json) {
    }

    /** The recipes data packs and plugins changed. */
    public record Changes(long generation, boolean cleared, List<Change> recipes) {
    }

    /** Reads the changed recipes or null when nothing changed since a generation. */
    public static @Nullable Changes changes(long since) {
        HostCall.Result r = call(new Wire.Writer().i32(CHANGES).i64(since));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        long generation = in.i64();
        if (generation == since) {
            return null;
        }
        boolean cleared = in.i32() != 0;
        int count = in.i32();
        List<Change> out = new ArrayList<>(count);
        for (int i = 0; i < count; i++) {
            String id = in.text();
            String json = in.text();
            out.add(new Change(id, json.isEmpty() ? null : json));
        }
        return new Changes(generation, cleared, out);
    }

    /** Adds a recipe. */
    public static boolean add(@Nullable Recipe recipe) {
        if (!(recipe instanceof Keyed keyed)) {
            return false;
        }
        JsonObject json = toJson(recipe);
        if (json == null) {
            return false;
        }
        HostCall.Result r = call(new Wire.Writer().i32(ADD).text(keyed.getKey().toString()).text(json.toString()));
        if (!r.ok()) {
            return false;
        }
        if (r.reader().i32() == 0) {
            throw new IllegalStateException("Duplicate recipe ignored with ID ResourceKey[minecraft:recipe / "
                    + keyed.getKey() + "]");
        }
        // Rust asks Java about predicate choices once the event flag is on.
        if (hasPredicates()
                && Bukkit.getPluginManager() instanceof MagnetitePluginManager m) {
            m.updateEventFlags();
        }
        return true;
    }

    /** Tells whether a plugin recipe ever used a predicate choice. */
    public static boolean hasPredicates() {
        return !PREDICATES.isEmpty();
    }

    /** Tests a stack against a predicate choice. */
    public static boolean testPredicate(int id, ItemStack stack) {
        RecipeChoice.PredicateChoice choice = PREDICATES.get(id);
        if (choice == null || stack.isEmpty()) {
            return false;
        }
        try {
            return choice.test(stack);
        } catch (RuntimeException e) {
            Logger.getLogger("Magnetite").log(Level.WARNING,
                    "A recipe predicate choice failed", e);
            return false;
        }
    }

    static int predicateId(RecipeChoice.PredicateChoice choice) {
        synchronized (PREDICATE_IDS) {
            Integer known = PREDICATE_IDS.get(choice);
            if (known != null) {
                return known;
            }
            int id = NEXT_PREDICATE.getAndIncrement();
            PREDICATE_IDS.put(choice, id);
            PREDICATES.put(id, choice);
            return id;
        }
    }

    /** Removes a recipe. */
    public static boolean remove(NamespacedKey key) {
        HostCall.Result r = call(new Wire.Writer().i32(REMOVE).text(key.toString()));
        return r.ok() && r.reader().i32() == 1;
    }

    /** Finds a recipe. */
    public static @Nullable Recipe get(NamespacedKey key) {
        HostCall.Result r = call(new Wire.Writer().i32(GET).text(key.toString()));
        return r.ok() ? safeRead(key, r.reader()) : null;
    }

    // A recipe Bukkit cannot build.
    private static @Nullable Recipe safeRead(NamespacedKey key, Wire.Reader in) {
        try {
            return read(key, in);
        } catch (RuntimeException e) {
            return null;
        }
    }

    /** Lists every recipe Bukkit can show in load order. */
    public static List<Recipe> all() {
        List<Recipe> out = new ArrayList<>();
        HostCall.Result r = call(new Wire.Writer().i32(LIST).i32(1));
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            Recipe recipe = safeRead(key == null ? NamespacedKey.minecraft("unknown") : key, in);
            if (key != null && recipe != null) {
                out.add(recipe);
            }
        }
        return out;
    }

    /** Iterates every recipe. */
    public static Iterator<Recipe> iterator() {
        Iterator<Recipe> it = all().iterator();
        return new Iterator<>() {
            private @Nullable Recipe last;

            @Override
            public boolean hasNext() {
                return it.hasNext();
            }

            @Override
            public Recipe next() {
                last = it.next();
                return last;
            }

            @Override
            public void remove() {
                if (last instanceof Keyed keyed) {
                    ServerRecipes.remove(keyed.getKey());
                }
                it.remove();
            }
        };
    }

    /** Removes every recipe. */
    public static void clear() {
        call(new Wire.Writer().i32(CLEAR));
    }

    /** Drops every plugin change and brings back the data pack recipes. */
    public static void reset() {
        call(new Wire.Writer().i32(RESET));
    }

    // Writing

    private static JsonElement item(Material material) {
        return new JsonPrimitive(material.getKey().toString());
    }

    /** Writes a choice as a vanilla ingredient. */
    static @Nullable JsonElement ingredient(@Nullable RecipeChoice choice) {
        if (choice instanceof RecipeChoice.ExactChoice e) {
            return exact(e);
        }
        if (choice instanceof RecipeChoice.PredicateChoice p) {
            return predicate(p);
        }
        if (choice instanceof RecipeChoice.ItemTypeChoice t
                && t.itemTypes() instanceof Tag<?> tag) {
            return new JsonPrimitive("#" + tag.tagKey().key().asString());
        }
        Set<Material> items = new LinkedHashSet<>();
        if (choice instanceof RecipeChoice.MaterialChoice m) {
            items.addAll(m.getChoices());
        }
        items.removeIf(m -> m.isAir() || !m.isItem());
        if (items.isEmpty()) {
            return null;
        }
        if (items.size() == 1) {
            return item(items.iterator().next());
        }
        JsonArray list = new JsonArray();
        for (Material m : items) {
            list.add(item(m));
        }
        return list;
    }

    // Each stack keeps its components.
    private static @Nullable JsonElement exact(RecipeChoice.ExactChoice choice) {
        JsonArray stacks = new JsonArray();
        for (ItemStack s : choice.getChoices()) {
            byte[] bytes = ItemCodec.encode(s);
            if (bytes.length > 0) {
                stacks.add(HexFormat.of().formatHex(bytes));
            }
        }
        if (stacks.isEmpty()) {
            return null;
        }
        JsonObject o = new JsonObject();
        o.add(EXACT, stacks);
        return o;
    }

    // The id of the choice.
    private static @Nullable JsonElement predicate(RecipeChoice.PredicateChoice choice) {
        byte[] bytes = ItemCodec.encode(choice.getItemStack());
        if (bytes.length == 0) {
            return null;
        }
        JsonArray example = new JsonArray();
        example.add(HexFormat.of().formatHex(bytes));
        JsonObject o = new JsonObject();
        o.addProperty(PREDICATE, predicateId(choice));
        o.add(EXACT, example);
        return o;
    }

    // The result keeps its exact stack as hex item codec bytes.
    private static JsonObject result(ItemStack stack) {
        JsonObject o = new JsonObject();
        o.addProperty("id", stack.getType().getKey().toString());
        o.addProperty("count", stack.getAmount());
        o.addProperty(ITEM, HexFormat.of().formatHex(ItemCodec.encode(stack)));
        return o;
    }

    private static boolean put(JsonObject o, String field, @Nullable RecipeChoice choice) {
        JsonElement e = ingredient(choice);
        if (e == null) {
            return false;
        }
        o.add(field, e);
        return true;
    }

    /** Writes a Bukkit recipe as vanilla recipe JSON. */
    public static @Nullable JsonObject toJson(Recipe recipe) {
        JsonObject o = new JsonObject();
        switch (recipe) {
            case ShapedRecipe s -> {
                o.addProperty("type", "minecraft:crafting_shaped");
                crafting(o, s);
                JsonObject keys = new JsonObject();
                for (Map.Entry<Character, RecipeChoice> e : s.getChoiceMap().entrySet()) {
                    JsonElement i = ingredient(e.getValue());
                    if (i != null) {
                        keys.add(String.valueOf(e.getKey()), i);
                    }
                }
                // Pattern cells whose key has no ingredient stay blank.
                JsonArray clean = new JsonArray();
                for (String row : s.getShape()) {
                    StringBuilder b = new StringBuilder();
                    for (char c : row.toCharArray()) {
                        b.append(keys.has(String.valueOf(c)) ? c : ' ');
                    }
                    clean.add(b.toString());
                }
                o.add("pattern", clean);
                o.add("key", keys);
            }
            case ShapelessRecipe s -> {
                o.addProperty("type", "minecraft:crafting_shapeless");
                crafting(o, s);
                JsonArray list = new JsonArray();
                for (RecipeChoice c : s.getChoiceList()) {
                    JsonElement i = ingredient(c);
                    if (i == null) {
                        return null;
                    }
                    list.add(i);
                }
                o.add("ingredients", list);
            }
            case TransmuteRecipe t -> {
                o.addProperty("type", "minecraft:crafting_transmute");
                crafting(o, t);
                if (!put(o, "input", t.getInput()) || !put(o, "material", t.getMaterial())) {
                    return null;
                }
            }
            case CookingRecipe<?> c -> {
                o.addProperty("type", switch (c) {
                    case BlastingRecipe b -> "minecraft:blasting";
                    case SmokingRecipe s -> "minecraft:smoking";
                    case CampfireRecipe f -> "minecraft:campfire_cooking";
                    default -> "minecraft:smelting";
                });
                o.addProperty("group", c.getGroup());
                o.addProperty("category", c.getCategory().name().toLowerCase(Locale.ROOT));
                if (!put(o, "ingredient", c.getInputChoice())) {
                    return null;
                }
                o.addProperty("experience", c.getExperience());
                o.addProperty("cookingtime", c.getCookingTime());
                o.add("result", result(c.getResult()));
            }
            case StonecuttingRecipe s -> {
                o.addProperty("type", "minecraft:stonecutting");
                o.addProperty("group", s.getGroup());
                if (!put(o, "ingredient", s.getInputChoice())) {
                    return null;
                }
                o.add("result", result(s.getResult()));
            }
            case SmithingTransformRecipe s -> {
                o.addProperty("type", "minecraft:smithing_transform");
                if (!put(o, "template", s.getTemplate()) || !put(o, "base", s.getBase())
                        || !put(o, "addition", s.getAddition())) {
                    return null;
                }
                o.add("result", result(s.getResult()));
                o.addProperty(COPY, s.willCopyDataComponents());
            }
            case SmithingTrimRecipe s -> {
                o.addProperty("type", "minecraft:smithing_trim");
                if (!put(o, "template", s.getTemplate()) || !put(o, "base", s.getBase())
                        || !put(o, "addition", s.getAddition())) {
                    return null;
                }
                if (s.getTrimPattern() != null) {
                    o.addProperty("pattern", s.getTrimPattern().getKey().toString());
                }
                o.add("result", result(s.getResult()));
                o.addProperty(COPY, s.willCopyDataComponents());
            }
            case BrewingRecipe b -> {
                // The choices go in the potion ingredient item field.
                o.addProperty("type", "minecraft:brewing");
                JsonObject input = new JsonObject();
                JsonObject reagent = new JsonObject();
                if (!put(input, "item", b.getInput()) || !put(reagent, "item", b.getIngredient())) {
                    return null;
                }
                o.add("input", input);
                o.add("reagent", reagent);
                o.add("output", result(b.getResult()));
            }
            case Special s -> o.addProperty(KNOWN, s.known.toString());
            default -> {
                return null;
            }
        }
        return o;
    }

    private static void crafting(JsonObject o, CraftingRecipe r) {
        o.addProperty("group", r.getGroup());
        o.addProperty("category", r.getCategory().name().toLowerCase(Locale.ROOT));
        o.add("result", result(r.getResult()));
    }

    // Reading

    // A negative count announces that many exact stacks.
    private static @Nullable RecipeChoice choice(Wire.Reader in) {
        int n = in.i32();
        if (n == PREDICATE_MARK) {
            RecipeChoice.PredicateChoice known = PREDICATES.get(in.i32());
            ItemStack example = ItemCodec.decode(in.bytes());
            if (known != null) {
                return known;
            }
            return example == null || example.isEmpty() ? null : RecipeChoice.exactChoice(example);
        }
        String tag = null;
        if (n == TAG_MARK) {
            tag = in.text();
            n = in.i32();
        }
        if (n < 0) {
            List<ItemStack> stacks = new ArrayList<>(-n);
            for (int i = 0; i < -n; i++) {
                ItemStack s = ItemCodec.decode(in.bytes());
                if (s != null) {
                    stacks.add(s);
                }
            }
            return stacks.isEmpty() ? null : RecipeChoice.exactChoice(stacks);
        }
        List<TypedKey<ItemType>> items = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            Material m = GameData.get().itemMaterial(in.i32());
            if (m != null && !m.isAir()) {
                items.add(TypedKey.create(RegistryKey.ITEM, m.key()));
            }
        }
        if (items.isEmpty()) {
            return null;
        }
        if (tag != null) {
            TagKey<ItemType> key = TagKey.create(RegistryKey.ITEM, Key.key(tag));
            if (Registry.ITEM.hasTag(key)) {
                return RecipeChoice.itemType(Registry.ITEM.getTag(key));
            }
        }
        return RecipeChoice.itemType(RegistrySet.keySet(RegistryKey.ITEM, items));
    }

    /** A special crafting recipe whose result depends on the grid. */
    private static final class Special extends CraftingRecipe implements ComplexRecipe {

        private final NamespacedKey known;

        private Special(NamespacedKey key, ItemStack result) {
            super(key, result);
            this.known = key;
        }
    }

    // The first item a choice takes.
    private static Material firstOf(RecipeChoice choice) {
        if (choice instanceof RecipeChoice.ItemTypeChoice types) {
            for (TypedKey<ItemType> item : types.itemTypes()) {
                Material m = Material.matchMaterial(item.key().asString());
                if (m != null) {
                    return m;
                }
            }
        }
        return Material.STONE;
    }

    private static RecipeChoice need(@Nullable RecipeChoice c) {
        return c == null ? RecipeChoice.empty() : c;
    }

    /** Reads one recipe the way the recipe host call describes it. */
    @SuppressWarnings("deprecation")
    public static @Nullable Recipe read(NamespacedKey key, Wire.Reader in) {
        int kind = in.i32();
        ItemStack decoded = ItemCodec.decode(in.bytes());
        ItemStack result = decoded == null ? ItemStack.empty() : decoded;
        String group = in.text();
        String category = in.text().toUpperCase(Locale.ROOT);
        switch (kind) {
            case SHAPED -> {
                int w = in.i32();
                int h = in.i32();
                char next = 'a';
                String[] rows = new String[h];
                Map<Character, RecipeChoice> keys = new LinkedHashMap<>();
                for (int y = 0; y < h; y++) {
                    StringBuilder row = new StringBuilder();
                    for (int x = 0; x < w; x++) {
                        RecipeChoice c = choice(in);
                        // An empty cell has a letter without an ingredient.
                        row.append(next);
                        if (c != null) {
                            keys.put(next, c);
                        }
                        next++;
                    }
                    rows[y] = row.toString();
                }
                // Everything is read before Bukkit checks the recipe.
                ShapedRecipe r = new ShapedRecipe(key, result);
                r.shape(rows);
                for (Map.Entry<Character, RecipeChoice> e : keys.entrySet()) {
                    r.setIngredient(e.getKey(), e.getValue());
                }
                craftingInfo(r, group, category);
                return r;
            }
            case SHAPELESS -> {
                int n = in.i32();
                List<RecipeChoice> inputs = new ArrayList<>(n);
                for (int i = 0; i < n; i++) {
                    RecipeChoice c = choice(in);
                    if (c != null) {
                        inputs.add(c);
                    }
                }
                ShapelessRecipe r = new ShapelessRecipe(key, result);
                for (RecipeChoice c : inputs) {
                    r.addIngredient(c);
                }
                craftingInfo(r, group, category);
                return r;
            }
            case COOKING -> {
                int station = in.i32();
                RecipeChoice input = need(choice(in));
                float xp = (float) Double.longBitsToDouble(in.i64());
                int time = in.i32();
                CookingRecipe<?> r = switch (station) {
                    case 1 -> new BlastingRecipe(key, result, input, xp, time);
                    case 2 -> new SmokingRecipe(key, result, input, xp, time);
                    case 3 -> new CampfireRecipe(key, result, input, xp, time);
                    default -> new FurnaceRecipe(key, result, input, xp, time);
                };
                r.setGroup(group);
                try {
                    r.setCategory(CookingBookCategory.valueOf(category));
                } catch (IllegalArgumentException e) {
                    // Unknown categories keep the default.
                }
                return r;
            }
            case STONECUTTING -> {
                StonecuttingRecipe r = new StonecuttingRecipe(key, result, need(choice(in)));
                r.setGroup(group);
                return r;
            }
            case SMITH_TRANSFORM -> {
                RecipeChoice template = need(choice(in));
                RecipeChoice base = need(choice(in));
                RecipeChoice addition = need(choice(in));
                boolean copy = in.i32() != 0;
                return new SmithingTransformRecipe(key, result, template, base, addition, copy);
            }
            case SMITH_TRIM -> {
                RecipeChoice template = need(choice(in));
                RecipeChoice base = need(choice(in));
                RecipeChoice addition = need(choice(in));
                NamespacedKey pattern = NamespacedKey.fromString(in.text());
                boolean copy = in.i32() != 0;
                TrimPattern trim = null;
                try {
                    trim = pattern == null ? null : Registry.TRIM_PATTERN.get(pattern);
                } catch (RuntimeException e) {
                    // A pattern registry Magnetite cannot list leaves the recipe without one.
                }
                return trim == null ? new SmithingTrimRecipe(key, template, base, addition, copy)
                        : new SmithingTrimRecipe(key, template, base, addition, trim, copy);
            }
            case BREWING -> {
                RecipeChoice input = need(choice(in));
                RecipeChoice reagent = need(choice(in));
                return new BrewingRecipe(key, result, input, reagent);
            }
            case TRANSMUTE -> {
                RecipeChoice input = need(choice(in));
                RecipeChoice material = need(choice(in));
                // A recipe without a result keeps the item of its input.
                Material out = result.getType().isAir() ? firstOf(input) : result.getType();
                TransmuteRecipe r = new TransmuteRecipe(key, out, input, material);
                craftingInfo(r, group, category);
                return r;
            }
            case SPECIAL -> {
                return new Special(key, result);
            }
            default -> {
                return null;
            }
        }
    }

    private static void craftingInfo(CraftingRecipe r, String group, String category) {
        r.setGroup(group);
        try {
            r.setCategory(CraftingBookCategory.valueOf(category));
        } catch (IllegalArgumentException e) {
            // Unknown categories keep the default.
        }
    }
}
