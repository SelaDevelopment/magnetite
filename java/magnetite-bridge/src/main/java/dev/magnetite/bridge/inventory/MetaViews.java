package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.set.RegistryKeySet;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Function;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.JukeboxSong;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.Tag;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.meta.components.CustomModelDataComponent;
import org.bukkit.inventory.meta.components.EquippableComponent;
import org.bukkit.inventory.meta.components.FoodComponent;
import org.bukkit.inventory.meta.components.JukeboxPlayableComponent;
import org.bukkit.inventory.meta.components.ToolComponent;
import org.bukkit.inventory.meta.components.UseCooldownComponent;
import org.jspecify.annotations.Nullable;

/** The editable item components of the item meta API, each a snapshot over its saved form. */
final class MetaViews {

    private static final String DEFAULT_SONG = "minecraft:13";

    private MetaViews() {
    }

    /** Copies a saved value, so changes to one side never reach the other. */
    static Map<String, Object> copy(@Nullable Object saved) {
        return ComponentAdapters.map(Nbt.decode(Nbt.encode(ComponentAdapters.map(saved))));
    }

    /** Returns the saved form of a component made here. */
    static Object saved(Object component) {
        Preconditions.checkArgument(component instanceof View, "Unknown item component %s", component);
        return ((View) component).saved();
    }

    // Registered values of a saved set, with tags resolved.
    private static <K extends Keyed, T extends Keyed> Set<T> members(RegistryKey<K> registry, @Nullable Object saved,
            Registry<T> values) {
        Set<T> out = new LinkedHashSet<>();
        RegistryKeySet<K> set = ComponentAdapters.keySet(registry, saved);
        if (set != null) {
            for (TypedKey<K> key : set.values()) {
                T value = values.get(key.key());
                if (value != null) {
                    out.add(value);
                }
            }
        }
        return out;
    }

    // Names of some values, or the one name alone.
    private static Object names(Collection<? extends Keyed> values) {
        List<Object> names = new ArrayList<>();
        values.forEach(v -> names.add(v.getKey().toString()));
        return names.size() == 1 ? names.getFirst() : names;
    }

    // A tag the server knows by its name, any other tag as the names of its members.
    private static <T extends Keyed> Object tagNames(String registry, Tag<T> tag, Class<T> type) {
        return Bukkit.getTag(registry, tag.getKey(), type) == null ? names(tag.getValues()) : "#" + tag.getKey();
    }

    private static Object blockNames(Collection<Material> blocks) {
        for (Material block : blocks) {
            Preconditions.checkArgument(block.isBlock(), "%s is not a block", block.getKey());
        }
        return names(blocks);
    }

    private static void put(Map<String, Object> nbt, String field, @Nullable Object value) {
        if (value == null) {
            nbt.remove(field);
        } else {
            nbt.put(field, value);
        }
    }

    private static @Nullable NamespacedKey key(Map<String, Object> nbt, String field) {
        return MetaComponents.key(nbt.get(field));
    }

    /** The saved form a component edits. */
    abstract static class View {

        final Map<String, Object> nbt;

        View(Map<String, Object> nbt) {
            this.nbt = nbt;
        }

        /** Returns a copy of the saved form. */
        Object saved() {
            return copy(nbt);
        }

        /** Lists the saved fields. */
        public Map<String, Object> serialize() {
            return copy(nbt);
        }

        @Override
        public boolean equals(@Nullable Object other) {
            return other instanceof View view && view.getClass() == getClass() && view.nbt.equals(nbt);
        }

        @Override
        public int hashCode() {
            return nbt.hashCode();
        }

        @Override
        public String toString() {
            return getClass().getSimpleName() + nbt;
        }
    }

    /** Custom model data. */
    static final class CustomModelDataView extends View implements CustomModelDataComponent {

        CustomModelDataView(@Nullable Object saved) {
            super(copy(saved));
        }

        private <T> List<T> read(String field, Function<Object, @Nullable T> reader) {
            List<T> out = new ArrayList<>();
            for (Object value : ComponentAdapters.list(nbt.get(field))) {
                T read = reader.apply(value);
                if (read != null) {
                    out.add(read);
                }
            }
            return Collections.unmodifiableList(out);
        }

        private void write(String field, List<Object> values) {
            put(nbt, field, values.isEmpty() ? null : values);
        }

        @Override
        public List<Float> getFloats() {
            return read("floats", v -> ComponentAdapters.f(v, 0));
        }

        @Override
        public void setFloats(List<Float> floats) {
            write("floats", new ArrayList<>(floats));
        }

        @Override
        public List<Boolean> getFlags() {
            return read("flags", v -> ComponentAdapters.b(v, false));
        }

        @Override
        public void setFlags(List<Boolean> flags) {
            List<Object> out = new ArrayList<>();
            flags.forEach(flag -> out.add(ComponentAdapters.flag(flag)));
            write("flags", out);
        }

        @Override
        public List<String> getStrings() {
            return read("strings", String::valueOf);
        }

        @Override
        public void setStrings(List<String> strings) {
            write("strings", new ArrayList<>(strings));
        }

        @Override
        public List<Color> getColors() {
            return read("colors", ComponentAdapters::color);
        }

        @Override
        public void setColors(List<Color> colors) {
            write("colors", MetaComponents.rgbs(colors));
        }
    }

    /** Food values. */
    static final class FoodView extends View implements FoodComponent {

        FoodView(@Nullable Object saved) {
            super(copy(saved));
            nbt.putIfAbsent("nutrition", 0);
            nbt.putIfAbsent("saturation", 0F);
        }

        @Override
        public int getNutrition() {
            return ComponentAdapters.i(nbt.get("nutrition"), 0);
        }

        @Override
        public void setNutrition(int nutrition) {
            Preconditions.checkArgument(nutrition >= 0, "Nutrition cannot be negative");
            nbt.put("nutrition", nutrition);
        }

        @Override
        public float getSaturation() {
            return ComponentAdapters.f(nbt.get("saturation"), 0);
        }

        @Override
        public void setSaturation(float saturation) {
            nbt.put("saturation", saturation);
        }

        @Override
        public boolean canAlwaysEat() {
            return ComponentAdapters.b(nbt.get("can_always_eat"), false);
        }

        @Override
        public void setCanAlwaysEat(boolean canAlwaysEat) {
            nbt.put("can_always_eat", ComponentAdapters.flag(canAlwaysEat));
        }
    }

    /** The cooldown an item starts when used. */
    static final class UseCooldownView extends View implements UseCooldownComponent {

        UseCooldownView(@Nullable Object saved) {
            super(copy(saved));
            nbt.putIfAbsent("seconds", 1F);
        }

        @Override
        public float getCooldownSeconds() {
            return ComponentAdapters.f(nbt.get("seconds"), 1);
        }

        @Override
        public void setCooldownSeconds(float cooldown) {
            Preconditions.checkArgument(cooldown > 0, "Cooldown must be above 0");
            nbt.put("seconds", cooldown);
        }

        @Override
        public @Nullable NamespacedKey getCooldownGroup() {
            return key(nbt, "cooldown_group");
        }

        @Override
        public void setCooldownGroup(@Nullable NamespacedKey group) {
            put(nbt, "cooldown_group", group == null ? null : group.toString());
        }
    }

    /** The song a jukebox plays for an item, saved as its name alone. */
    static final class JukeboxView extends View implements JukeboxPlayableComponent {

        JukeboxView(@Nullable Object saved) {
            super(new LinkedHashMap<>(Map.of("song", saved instanceof String name ? name : DEFAULT_SONG)));
        }

        @Override
        Object saved() {
            return getSongKey().toString();
        }

        @Override
        public @Nullable JukeboxSong getSong() {
            return ComponentAdapters.entry(RegistryKey.JUKEBOX_SONG, nbt.get("song"));
        }

        @Override
        public NamespacedKey getSongKey() {
            NamespacedKey song = key(nbt, "song");
            return song == null ? NamespacedKey.minecraft("13") : song;
        }

        @Override
        public void setSong(JukeboxSong song) {
            setSongKey(song.getKey());
        }

        @Override
        public void setSongKey(NamespacedKey song) {
            nbt.put("song", song.toString());
        }
    }

    /** Where an item is worn and how it behaves there. */
    static final class EquippableView extends View implements EquippableComponent {

        EquippableView(@Nullable Object saved) {
            super(copy(saved));
            nbt.putIfAbsent("slot", "head");
        }

        private boolean flag(String field, boolean fallback) {
            return ComponentAdapters.b(nbt.get(field), fallback);
        }

        private void setFlag(String field, boolean value) {
            nbt.put(field, ComponentAdapters.flag(value));
        }

        private void setSound(String field, @Nullable Sound sound) {
            put(nbt, field, sound == null ? null : ComponentAdapters.soundNbt(sound));
        }

        private void setKey(String field, @Nullable NamespacedKey value) {
            put(nbt, field, value == null ? null : value.toString());
        }

        @Override
        public EquipmentSlot getSlot() {
            EquipmentSlot slot = ComponentAdapters.slot(nbt.get("slot"));
            return slot == null ? EquipmentSlot.HEAD : slot;
        }

        @Override
        public void setSlot(EquipmentSlot slot) {
            nbt.put("slot", ComponentAdapters.slotName(slot));
        }

        @Override
        public @Nullable Sound getEquipSound() {
            Sound sound = ComponentAdapters.sound(nbt.get("equip_sound"));
            return sound == null ? Sound.ITEM_ARMOR_EQUIP_GENERIC : sound;
        }

        @Override
        public void setEquipSound(@Nullable Sound sound) {
            setSound("equip_sound", sound);
        }

        @Override
        public @Nullable NamespacedKey getModel() {
            return key(nbt, "asset_id");
        }

        @Override
        public void setModel(@Nullable NamespacedKey key) {
            setKey("asset_id", key);
        }

        @Override
        public @Nullable NamespacedKey getCameraOverlay() {
            return key(nbt, "camera_overlay");
        }

        @Override
        public void setCameraOverlay(@Nullable NamespacedKey key) {
            setKey("camera_overlay", key);
        }

        @Override
        public @Nullable Collection<EntityType> getAllowedEntities() {
            Object saved = nbt.get("allowed_entities");
            return saved == null ? null : members(RegistryKey.ENTITY_TYPE, saved, Registry.ENTITY_TYPE);
        }

        @Override
        public void setAllowedEntities(@Nullable EntityType entities) {
            put(nbt, "allowed_entities", entities == null ? null : names(List.of(entities)));
        }

        @Override
        public void setAllowedEntities(@Nullable Collection<EntityType> entities) {
            put(nbt, "allowed_entities", entities == null ? null : names(entities));
        }

        @Override
        public void setAllowedEntities(@Nullable Tag<EntityType> tag) {
            put(nbt, "allowed_entities",
                    tag == null ? null : tagNames(Tag.REGISTRY_ENTITY_TYPES, tag, EntityType.class));
        }

        @Override
        public boolean isDispensable() {
            return flag("dispensable", true);
        }

        @Override
        public void setDispensable(boolean dispensable) {
            setFlag("dispensable", dispensable);
        }

        @Override
        public boolean isSwappable() {
            return flag("swappable", true);
        }

        @Override
        public void setSwappable(boolean swappable) {
            setFlag("swappable", swappable);
        }

        @Override
        public boolean isDamageOnHurt() {
            return flag("damage_on_hurt", true);
        }

        @Override
        public void setDamageOnHurt(boolean damage) {
            setFlag("damage_on_hurt", damage);
        }

        @Override
        public boolean isEquipOnInteract() {
            return flag("equip_on_interact", false);
        }

        @Override
        public void setEquipOnInteract(boolean equip) {
            setFlag("equip_on_interact", equip);
        }

        @Override
        public boolean canBeSheared() {
            return flag("can_be_sheared", false);
        }

        @Override
        public void setCanBeSheared(boolean sheared) {
            setFlag("can_be_sheared", sheared);
        }

        @Override
        public @Nullable Sound getShearingSound() {
            Sound sound = ComponentAdapters.sound(nbt.get("shearing_sound"));
            return sound == null ? Sound.ITEM_SHEARS_SNIP : sound;
        }

        @Override
        public void setShearingSound(@Nullable Sound sound) {
            setSound("shearing_sound", sound);
        }
    }

    /** How an item mines. */
    static final class ToolView extends View implements ToolComponent {

        private final List<Object> rules = new ArrayList<>();

        ToolView(@Nullable Object saved) {
            super(copy(saved));
            ComponentAdapters.list(nbt.get("rules")).forEach(rule -> rules.add(copy(rule)));
            nbt.put("rules", rules);
        }

        @Override
        public float getDefaultMiningSpeed() {
            return ComponentAdapters.f(nbt.get("default_mining_speed"), 1);
        }

        @Override
        public void setDefaultMiningSpeed(float speed) {
            nbt.put("default_mining_speed", speed);
        }

        @Override
        public int getDamagePerBlock() {
            return ComponentAdapters.i(nbt.get("damage_per_block"), 1);
        }

        @Override
        public void setDamagePerBlock(int damage) {
            Preconditions.checkArgument(damage >= 0, "Damage cannot be negative");
            nbt.put("damage_per_block", damage);
        }

        @Override
        public List<ToolRule> getRules() {
            List<ToolRule> out = new ArrayList<>();
            rules.forEach(rule -> out.add(new RuleView(MetaComponents.castMap((Map<?, ?>) rule))));
            return out;
        }

        @Override
        public void setRules(List<ToolRule> next) {
            List<Object> copies = new ArrayList<>();
            next.forEach(rule -> copies.add(MetaViews.saved(rule)));
            rules.clear();
            rules.addAll(copies);
        }

        private ToolRule add(Object blocks, @Nullable Float speed, @Nullable Boolean correctForDrops) {
            RuleView rule = new RuleView(new LinkedHashMap<>());
            rule.nbt.put("blocks", blocks);
            rule.setSpeed(speed);
            rule.setCorrectForDrops(correctForDrops);
            rules.add(rule.nbt);
            return rule;
        }

        @Override
        public ToolRule addRule(Material block, @Nullable Float speed, @Nullable Boolean correctForDrops) {
            return add(blockNames(List.of(block)), speed, correctForDrops);
        }

        @Override
        public ToolRule addRule(Collection<Material> blocks, @Nullable Float speed,
                @Nullable Boolean correctForDrops) {
            return add(blockNames(blocks), speed, correctForDrops);
        }

        @Override
        public ToolRule addRule(Tag<Material> tag, @Nullable Float speed, @Nullable Boolean correctForDrops) {
            return add(tagNames(Tag.REGISTRY_BLOCKS, tag, Material.class), speed, correctForDrops);
        }

        @Override
        public boolean removeRule(ToolRule rule) {
            return rule instanceof RuleView view && rules.remove(view.nbt);
        }
    }

    /** One mining rule, editing the tool it came from. */
    static final class RuleView extends View implements ToolComponent.ToolRule {

        RuleView(Map<String, Object> nbt) {
            super(nbt);
        }

        @Override
        public Collection<Material> getBlocks() {
            return members(RegistryKey.BLOCK, nbt.get("blocks"), Registry.MATERIAL);
        }

        @Override
        public void setBlocks(Material block) {
            nbt.put("blocks", blockNames(List.of(block)));
        }

        @Override
        public void setBlocks(Collection<Material> blocks) {
            nbt.put("blocks", blockNames(blocks));
        }

        @Override
        public void setBlocks(Tag<Material> tag) {
            nbt.put("blocks", tagNames(Tag.REGISTRY_BLOCKS, tag, Material.class));
        }

        @Override
        public @Nullable Float getSpeed() {
            return nbt.get("speed") instanceof Number speed ? speed.floatValue() : null;
        }

        @Override
        public void setSpeed(@Nullable Float speed) {
            Preconditions.checkArgument(speed == null || speed > 0, "Speed must be above 0");
            put(nbt, "speed", speed);
        }

        @Override
        public @Nullable Boolean isCorrectForDrops() {
            Object saved = nbt.get("correct_for_drops");
            return saved == null ? null : ComponentAdapters.b(saved, false);
        }

        @Override
        public void setCorrectForDrops(@Nullable Boolean correct) {
            put(nbt, "correct_for_drops", correct == null ? null : ComponentAdapters.flag(correct));
        }
    }
}
