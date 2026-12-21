package dev.magnetite.bridge.inventory;

import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.gson.JsonObject;
import dev.magnetite.bridge.nbt.JsonNbt;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.registry.InlineEntry;
import dev.magnetite.bridge.registry.InlineInstrument;
import dev.magnetite.bridge.registry.InlineMaterial;
import dev.magnetite.bridge.registry.InlinePattern;
import dev.magnetite.bridge.registry.InlineSound;
import io.papermc.paper.block.BlockPredicate;
import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.datacomponent.item.AttackRange;
import io.papermc.paper.datacomponent.item.BannerPatternLayers;
import io.papermc.paper.datacomponent.item.BlockItemDataProperties;
import io.papermc.paper.datacomponent.item.BlocksAttacks;
import io.papermc.paper.datacomponent.item.BundleContents;
import io.papermc.paper.datacomponent.item.ChargedProjectiles;
import io.papermc.paper.datacomponent.item.Consumable;
import io.papermc.paper.datacomponent.item.CustomModelData;
import io.papermc.paper.datacomponent.item.DamageResistant;
import io.papermc.paper.datacomponent.item.DeathProtection;
import io.papermc.paper.datacomponent.item.DyedItemColor;
import io.papermc.paper.datacomponent.item.Enchantable;
import io.papermc.paper.datacomponent.item.Equippable;
import io.papermc.paper.datacomponent.item.Fireworks;
import io.papermc.paper.datacomponent.item.FoodProperties;
import io.papermc.paper.datacomponent.item.ItemAdventurePredicate;
import io.papermc.paper.datacomponent.item.ItemArmorTrim;
import io.papermc.paper.datacomponent.item.ItemAttributeModifiers;
import io.papermc.paper.datacomponent.item.ItemContainerContents;
import io.papermc.paper.datacomponent.item.ItemEnchantments;
import io.papermc.paper.datacomponent.item.ItemLore;
import io.papermc.paper.datacomponent.item.JukeboxPlayable;
import io.papermc.paper.datacomponent.item.KineticWeapon;
import io.papermc.paper.datacomponent.item.LodestoneTracker;
import io.papermc.paper.datacomponent.item.MagnetiteItemComponentTypes;
import io.papermc.paper.datacomponent.item.MapDecorations;
import io.papermc.paper.datacomponent.item.MapId;
import io.papermc.paper.datacomponent.item.MobVisibility;
import io.papermc.paper.datacomponent.item.OminousBottleAmplifier;
import io.papermc.paper.datacomponent.item.PiercingWeapon;
import io.papermc.paper.datacomponent.item.PotDecorations;
import io.papermc.paper.datacomponent.item.PotionContents;
import io.papermc.paper.datacomponent.item.Repairable;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import io.papermc.paper.datacomponent.item.SeededContainerLoot;
import io.papermc.paper.datacomponent.item.SignText;
import io.papermc.paper.datacomponent.item.SulfurCubeContent;
import io.papermc.paper.datacomponent.item.SuspiciousStewEffects;
import io.papermc.paper.datacomponent.item.SwingAnimation;
import io.papermc.paper.datacomponent.item.Tool;
import io.papermc.paper.datacomponent.item.TooltipDisplay;
import io.papermc.paper.datacomponent.item.UseCooldown;
import io.papermc.paper.datacomponent.item.UseEffects;
import io.papermc.paper.datacomponent.item.UseRemainder;
import io.papermc.paper.datacomponent.item.VillagerFood;
import io.papermc.paper.datacomponent.item.Weapon;
import io.papermc.paper.datacomponent.item.WritableBookContent;
import io.papermc.paper.datacomponent.item.WrittenBookContent;
import io.papermc.paper.datacomponent.item.attribute.AttributeModifierDisplay;
import io.papermc.paper.datacomponent.item.blocksattacks.DamageReduction;
import io.papermc.paper.datacomponent.item.blocksattacks.ItemDamageFunction;
import io.papermc.paper.datacomponent.item.consumable.ConsumeEffect;
import io.papermc.paper.datacomponent.item.consumable.ItemUseAnimation;
import io.papermc.paper.item.MapPostProcessing;
import io.papermc.paper.potion.SuspiciousEffectEntry;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import io.papermc.paper.text.Filtered;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.function.Function;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import net.kyori.adventure.util.TriState;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.FireworkEffect;
import org.bukkit.JukeboxSong;
import org.bukkit.Keyed;
import org.bukkit.Location;
import org.bukkit.MusicInstrument;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.block.BlockType;
import org.bukkit.block.banner.Pattern;
import org.bukkit.block.banner.PatternType;
import org.bukkit.damage.DamageType;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.Axolotl;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Fox;
import org.bukkit.entity.Horse;
import org.bukkit.entity.Llama;
import org.bukkit.entity.MushroomCow;
import org.bukkit.entity.Parrot;
import org.bukkit.entity.Rabbit;
import org.bukkit.entity.Salmon;
import org.bukkit.entity.TropicalFish;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.trim.ArmorTrim;
import org.bukkit.inventory.meta.trim.TrimMaterial;
import org.bukkit.inventory.meta.trim.TrimPattern;
import org.bukkit.map.MapCursor;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;
import org.bukkit.profile.PlayerTextures;
import org.jspecify.annotations.Nullable;

/** Converts each Paper data component value to and from the saved NBT of the vanilla one. */
@SuppressWarnings({"deprecation", "removal"})
final class ComponentAdapters {

    /** Converts one component type. */
    interface Adapter<T> {
        /** Reads a value. */
        @Nullable T read(Object nbt);

        /** Writes a value. */
        Object write(T value);
    }

    /** Paper types without a value. */
    static final Set<String> NON_VALUED = Set.of("minecraft:unbreakable", "minecraft:intangible_projectile",
            "minecraft:glider", "minecraft:waxed");

    /** Vanilla types with no saved form. */
    static final Set<String> TRANSIENT = Set.of("minecraft:creative_slot_lock", "minecraft:additional_trade_cost",
            "minecraft:map_post_processing");

    private static final Map<String, Adapter<?>> VALUED = new HashMap<>();

    private ComponentAdapters() {
    }

    /** The adapter of a Paper valued type. */
    static @Nullable Adapter<?> valued(String name) {
        return VALUED.get(name);
    }

    /** Every type Paper gives a value. */
    static Set<String> valuedNames() {
        return VALUED.keySet();
    }

    private static <T> void put(String name, Adapter<T> adapter) {
        VALUED.put("minecraft:" + name, adapter);
    }

    // Plain reads of saved values.

    static Map<String, Object> map(@Nullable Object nbt) {
        if (nbt instanceof Map<?, ?> m) {
            Map<String, Object> out = new LinkedHashMap<>();
            m.forEach((k, v) -> out.put(String.valueOf(k), v));
            return out;
        }
        return new LinkedHashMap<>();
    }

    static List<Object> list(@Nullable Object nbt) {
        List<Object> out = new ArrayList<>();
        if (nbt instanceof List<?> l) {
            out.addAll(l);
        } else if (nbt instanceof int[] a) {
            for (int v : a) {
                out.add(v);
            }
        } else if (nbt instanceof byte[] a) {
            for (byte v : a) {
                out.add(v);
            }
        } else if (nbt instanceof long[] a) {
            for (long v : a) {
                out.add(v);
            }
        }
        return out;
    }

    static int i(@Nullable Object nbt, int fallback) {
        return nbt instanceof Number n ? n.intValue() : fallback;
    }

    static float f(@Nullable Object nbt, float fallback) {
        return nbt instanceof Number n ? n.floatValue() : fallback;
    }

    static double d(@Nullable Object nbt, double fallback) {
        return nbt instanceof Number n ? n.doubleValue() : fallback;
    }

    static boolean b(@Nullable Object nbt, boolean fallback) {
        if (nbt instanceof Boolean v) {
            return v;
        }
        return nbt instanceof Number n ? n.intValue() != 0 : fallback;
    }

    static Byte flag(boolean value) {
        return (byte) (value ? 1 : 0);
    }

    static @Nullable String s(@Nullable Object nbt) {
        return nbt instanceof String v ? v : null;
    }

    static @Nullable Key key(@Nullable Object nbt) {
        if (nbt instanceof String v) {
            try {
                return Key.key(v);
            } catch (RuntimeException invalid) {
                return null;
            }
        }
        return null;
    }

    // A sound event holder.
    static @Nullable Sound sound(@Nullable Object nbt) {
        if (nbt instanceof Map<?, ?> m) {
            Key id = key(m.get("sound_id"));
            return id == null ? null : new InlineSound(id, m.get("range") instanceof Number n ? n.floatValue() : null);
        }
        Key k = key(nbt);
        if (k == null) {
            return null;
        }
        Sound registered = entry(RegistryKey.SOUND_EVENT, nbt);
        return registered != null ? registered : new InlineSound(k, null);
    }

    // A registered sound by its name.
    static Object soundNbt(Sound sound) {
        if (!(sound instanceof InlineSound inline)) {
            return sound.location().asString();
        }
        Map<String, Object> m = Nbt.compound();
        m.put("sound_id", inline.location().asString());
        if (inline.fixedRange() != null) {
            m.put("range", inline.fixedRange());
        }
        return m;
    }

    static Component text(@Nullable Object nbt) {
        return MetaComponents.nbtToComponent(nbt);
    }

    static Object textNbt(Component component) {
        return MetaComponents.componentToNbt(component);
    }

    // Text as a compound.
    static Object textCompound(Component component) {
        Object nbt = textNbt(component);
        if (nbt instanceof Map<?, ?>) {
            return nbt;
        }
        Map<String, Object> m = Nbt.compound();
        m.put("text", String.valueOf(nbt));
        return m;
    }

    static <T extends Keyed> @Nullable T entry(RegistryKey<T> registry, @Nullable Object nbt) {
        Key k = key(nbt);
        if (k == null) {
            return null;
        }
        try {
            return RegistryAccess.registryAccess().getRegistry(registry).get(k);
        } catch (RuntimeException unknown) {
            return null;
        }
    }

    static String keyName(Keyed value) {
        return value.getKey().toString();
    }

    // The name of an entry or its fields when it is written in place.
    private static Object entryNbt(Keyed value) {
        if (!(value instanceof InlineEntry inline)) {
            return keyName(value);
        }
        Map<String, Object> out = map(JsonNbt.of(inline.data()));
        out.put("description", textNbt(inline.shown()));
        return out;
    }

    // Reads an entry that is named or written in place.
    private static <T extends Keyed> @Nullable T anyEntry(RegistryKey<T> registry, @Nullable Object nbt,
            Function<JsonObject, T> inline) {
        if (!(nbt instanceof Map<?, ?> fields)) {
            return entry(registry, nbt);
        }
        JsonObject data = JsonNbt.back(fields).getAsJsonObject();
        data.add("description", GsonComponentSerializer.gson().serializeToTree(text(fields.get("description"))));
        return inline.apply(data);
    }

    // A tag Java has no members for.
    private record UnresolvedTag<T extends Keyed>(TagKey<T> tagKey) implements Tag<T> {
        @Override
        public RegistryKey<T> registryKey() {
            return tagKey.registryKey();
        }

        @Override
        public Collection<TypedKey<T>> values() {
            return List.of();
        }

        @Override
        public Collection<T> resolve() {
            return List.of();
        }

        @Override
        public boolean contains(TypedKey<T> valueKey) {
            return false;
        }
    }

    // A holder set.
    static <T extends Keyed> @Nullable RegistryKeySet<T> keySet(RegistryKey<T> registry, @Nullable Object nbt) {
        if (nbt instanceof String v && v.startsWith("#")) {
            TagKey<T> tag = TagKey.create(registry, Key.key(v.substring(1)));
            try {
                Registry<T> r = RegistryAccess.registryAccess().getRegistry(registry);
                if (r.hasTag(tag)) {
                    return r.getTag(tag);
                }
            } catch (RuntimeException missing) {
                // Registries without tags keep the tag key alone.
            }
            return new UnresolvedTag<>(tag);
        }
        List<TypedKey<T>> keys = new ArrayList<>();
        List<Object> names = nbt instanceof String ? List.of(nbt) : list(nbt);
        for (Object o : names) {
            Key k = key(o);
            if (k != null) {
                keys.add(TypedKey.create(registry, k));
            }
        }
        return nbt == null ? null : RegistrySet.keySet(registry, keys);
    }

    static Object keySetNbt(RegistryKeySet<?> set) {
        if (set instanceof Tag<?> tag) {
            return "#" + tag.tagKey().key().asString();
        }
        List<Object> names = new ArrayList<>();
        for (TypedKey<?> k : set.values()) {
            names.add(k.key().asString());
        }
        return names.size() == 1 ? names.getFirst() : names;
    }

    static ItemStack stack(@Nullable Object nbt) {
        if (nbt == null) {
            return ItemStack.empty();
        }
        ItemStack s = ComponentStore.fromNbt(List.of(nbt)).getFirst();
        return s == null ? ItemStack.empty() : s;
    }

    static List<ItemStack> stacks(List<Object> tags) {
        List<ItemStack> out = new ArrayList<>();
        for (ItemStack s : ComponentStore.fromNbt(tags)) {
            out.add(s == null ? ItemStack.empty() : s);
        }
        return out;
    }

    static Object stackNbt(ItemStack stack) {
        Object nbt = ComponentStore.templates(List.of(stack)).getFirst();
        if (nbt == null) {
            throw new IllegalArgumentException("Item stack cannot be empty");
        }
        return nbt;
    }

    static List<Object> stacksNbt(List<ItemStack> stacks) {
        List<Object> out = new ArrayList<>();
        for (Object nbt : ComponentStore.templates(stacks)) {
            if (nbt != null) {
                out.add(nbt);
            }
        }
        return out;
    }

    // A color.
    static @Nullable Color color(@Nullable Object nbt) {
        if (nbt instanceof Number n) {
            return Color.fromRGB(n.intValue() & 0xFFFFFF);
        }
        List<Object> parts = list(nbt);
        if (parts.size() == 3) {
            int r = Math.round(f(parts.get(0), 0) * 255);
            int g = Math.round(f(parts.get(1), 0) * 255);
            int bl = Math.round(f(parts.get(2), 0) * 255);
            return Color.fromRGB(Math.clamp(r, 0, 255), Math.clamp(g, 0, 255), Math.clamp(bl, 0, 255));
        }
        return null;
    }

    static <E extends Enum<E>> @Nullable E byName(Class<E> type, @Nullable Object nbt) {
        String name = s(nbt);
        if (name == null) {
            return null;
        }
        try {
            return Enum.valueOf(type, name.toUpperCase(Locale.ROOT));
        } catch (IllegalArgumentException unknown) {
            return null;
        }
    }

    static String lower(Enum<?> value) {
        return value.name().toLowerCase(Locale.ROOT);
    }

    // Values of common shapes.

    private static final Adapter<Integer> INT = new Adapter<>() {
        @Override
        public @Nullable Integer read(Object nbt) {
            return nbt instanceof Number n ? n.intValue() : null;
        }

        @Override
        public Object write(Integer value) {
            return value;
        }
    };

    private static final Adapter<Float> FLOAT = new Adapter<>() {
        @Override
        public @Nullable Float read(Object nbt) {
            return nbt instanceof Number n ? n.floatValue() : null;
        }

        @Override
        public Object write(Float value) {
            return value;
        }
    };

    private static final Adapter<Boolean> BOOL = new Adapter<>() {
        @Override
        public Boolean read(Object nbt) {
            return b(nbt, false);
        }

        @Override
        public Object write(Boolean value) {
            return flag(value);
        }
    };

    private static final Adapter<Component> TEXT = new Adapter<>() {
        @Override
        public Component read(Object nbt) {
            return text(nbt);
        }

        @Override
        public Object write(Component value) {
            return textNbt(value);
        }
    };

    private static final Adapter<Key> KEY = new Adapter<>() {
        @Override
        public @Nullable Key read(Object nbt) {
            return key(nbt);
        }

        @Override
        public Object write(Key value) {
            return value.asString();
        }
    };

    private static final Adapter<Sound> SOUND = new Adapter<>() {
        @Override
        public @Nullable Sound read(Object nbt) {
            return sound(nbt);
        }

        @Override
        public Object write(Sound value) {
            return soundNbt(value);
        }
    };

    private static final Adapter<DyeColor> DYE = new Adapter<>() {
        @Override
        public @Nullable DyeColor read(Object nbt) {
            return byName(DyeColor.class, nbt);
        }

        @Override
        public Object write(DyeColor value) {
            return lower(value);
        }
    };

    private static <T extends Keyed> Adapter<T> registry(RegistryKey<T> registry) {
        return new Adapter<>() {
            @Override
            public @Nullable T read(Object nbt) {
                return entry(registry, nbt);
            }

            @Override
            public Object write(T value) {
                return keyName(value);
            }
        };
    }

    private static <T extends Keyed> Adapter<RegistryKeySet<T>> holderSet(RegistryKey<T> registry) {
        return new Adapter<>() {
            @Override
            public @Nullable RegistryKeySet<T> read(Object nbt) {
                return keySet(registry, nbt);
            }

            @Override
            public Object write(RegistryKeySet<T> value) {
                return keySetNbt(value);
            }
        };
    }

    // An enum saved by name.
    private static <E extends Enum<E>> Adapter<E> named(Class<E> type, String... names) {
        E[] all = type.getEnumConstants();
        return new Adapter<>() {
            @Override
            public @Nullable E read(Object nbt) {
                for (int i = 0; i < names.length && i < all.length; i++) {
                    if (names[i].equals(nbt)) {
                        return all[i];
                    }
                }
                return null;
            }

            @Override
            public Object write(E value) {
                return value.ordinal() < names.length ? names[value.ordinal()] : lower(value);
            }
        };
    }

    // Potion effects and consume effects.

    static List<PotionEffect> effects(@Nullable Object nbt) {
        List<PotionEffect> out = new ArrayList<>();
        for (Object o : list(nbt)) {
            PotionEffect e = MetaComponents.readEffect(o);
            if (e != null) {
                out.add(e);
            }
        }
        return out;
    }

    static List<Object> effectsNbt(List<PotionEffect> effects) {
        List<Object> out = new ArrayList<>();
        effects.forEach(e -> out.add(MetaComponents.writeEffect(e)));
        return out;
    }

    static @Nullable ConsumeEffect consumeEffect(@Nullable Object nbt) {
        Map<String, Object> m = map(nbt);
        Key type = key(m.get("type"));
        if (type == null) {
            return null;
        }
        return switch (type.value()) {
            case "apply_effects" -> ConsumeEffect.applyStatusEffects(effects(m.get("effects")),
                    f(m.get("probability"), 1.0F));
            case "remove_effects" -> {
                RegistryKeySet<PotionEffectType> set = keySet(RegistryKey.MOB_EFFECT, m.get("effects"));
                yield set == null ? null : ConsumeEffect.removeEffects(set);
            }
            case "clear_all_effects" -> ConsumeEffect.clearAllStatusEffects();
            case "teleport_randomly" -> ConsumeEffect.teleportRandomlyEffect(f(m.get("diameter"), 16.0F),
                    b(m.get("directional_particles"), true));
            case "play_sound" -> {
                Sound snd = sound(m.get("sound"));
                yield snd == null ? null : ConsumeEffect.playSoundConsumeEffect(snd);
            }
            default -> null;
        };
    }

    static Object consumeEffectNbt(ConsumeEffect effect) {
        Map<String, Object> m = Nbt.compound();
        switch (effect) {
            case ConsumeEffect.ApplyStatusEffects a -> {
                m.put("type", "minecraft:apply_effects");
                m.put("effects", effectsNbt(a.effects()));
                m.put("probability", a.probability());
            }
            case ConsumeEffect.RemoveStatusEffects r -> {
                m.put("type", "minecraft:remove_effects");
                m.put("effects", keySetNbt(r.removeEffects()));
            }
            case ConsumeEffect.TeleportRandomly t -> {
                m.put("type", "minecraft:teleport_randomly");
                m.put("diameter", t.diameter());
                m.put("directional_particles", flag(t.directionalParticles()));
            }
            case ConsumeEffect.PlaySound p -> {
                m.put("type", "minecraft:play_sound");
                m.put("sound", soundNbt(p.sound()));
            }
            default -> m.put("type", "minecraft:clear_all_effects");
        }
        return m;
    }

    static List<ConsumeEffect> consumeEffects(@Nullable Object nbt) {
        List<ConsumeEffect> out = new ArrayList<>();
        for (Object o : list(nbt)) {
            ConsumeEffect e = consumeEffect(o);
            if (e != null) {
                out.add(e);
            }
        }
        return out;
    }

    static List<Object> consumeEffectsNbt(List<ConsumeEffect> effects) {
        List<Object> out = new ArrayList<>();
        effects.forEach(e -> out.add(consumeEffectNbt(e)));
        return out;
    }

    // Filterable text.

    static Filtered<String> filteredString(@Nullable Object nbt) {
        if (nbt instanceof Map<?, ?> m) {
            String raw = s(m.get("raw"));
            return Filtered.of(raw == null ? "" : raw, s(m.get("filtered")));
        }
        String raw = s(nbt);
        return Filtered.of(raw == null ? "" : raw, null);
    }

    static Object filteredStringNbt(Filtered<String> value) {
        if (value.filtered() == null) {
            return value.raw();
        }
        Map<String, Object> m = Nbt.compound();
        m.put("raw", value.raw());
        m.put("filtered", value.filtered());
        return m;
    }

    static Filtered<Component> filteredText(@Nullable Object nbt) {
        if (nbt instanceof Map<?, ?> m && m.containsKey("raw")) {
            Object filtered = m.get("filtered");
            return Filtered.of(text(m.get("raw")), filtered == null ? null : text(filtered));
        }
        return Filtered.of(text(nbt), null);
    }

    static Object filteredTextNbt(Filtered<Component> value) {
        Component filtered = value.filtered();
        if (filtered == null) {
            return textCompound(value.raw());
        }
        Map<String, Object> m = Nbt.compound();
        m.put("raw", textNbt(value.raw()));
        m.put("filtered", textNbt(filtered));
        return m;
    }

    // Equipment slots by their vanilla names.

    static @Nullable EquipmentSlot slot(@Nullable Object nbt) {
        return switch (String.valueOf(nbt)) {
            case "mainhand" -> EquipmentSlot.HAND;
            case "offhand" -> EquipmentSlot.OFF_HAND;
            case "feet" -> EquipmentSlot.FEET;
            case "legs" -> EquipmentSlot.LEGS;
            case "chest" -> EquipmentSlot.CHEST;
            case "head" -> EquipmentSlot.HEAD;
            case "body" -> EquipmentSlot.BODY;
            case "saddle" -> EquipmentSlot.SADDLE;
            default -> null;
        };
    }

    static String slotName(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> "mainhand";
            case OFF_HAND -> "offhand";
            case FEET -> "feet";
            case LEGS -> "legs";
            case CHEST -> "chest";
            case HEAD -> "head";
            case BODY -> "body";
            case SADDLE -> "saddle";
        };
    }

    static void putKey(Map<String, Object> m, String field, @Nullable Key value) {
        if (value != null) {
            m.put(field, value.asString());
        }
    }

    static void putSound(Map<String, Object> m, String field, @Nullable Sound value) {
        if (value != null) {
            m.put(field, soundNbt(value));
        }
    }

    static <T extends Keyed> void putSet(Map<String, Object> m, String field, @Nullable RegistryKeySet<T> value) {
        if (value != null) {
            m.put(field, keySetNbt(value));
        }
    }

    static KineticWeapon.@Nullable Condition condition(@Nullable Object nbt) {
        if (!(nbt instanceof Map<?, ?>)) {
            return null;
        }
        Map<String, Object> m = map(nbt);
        return KineticWeapon.condition(Math.max(0, i(m.get("max_duration_ticks"), 0)), f(m.get("min_speed"), 0),
                f(m.get("min_relative_speed"), 0));
    }

    static @Nullable Object conditionNbt(KineticWeapon.@Nullable Condition c) {
        if (c == null) {
            return null;
        }
        Map<String, Object> m = Nbt.compound();
        m.put("max_duration_ticks", c.maxDurationTicks());
        m.put("min_speed", c.minSpeed());
        m.put("min_relative_speed", c.minRelativeSpeed());
        return m;
    }

    static void putIfPresent(Map<String, Object> m, String field, @Nullable Object value) {
        if (value != null) {
            m.put(field, value);
        }
    }

    // Profiles.

    static @Nullable ResolvableProfile profile(Object nbt) {
        ResolvableProfile.Builder b = ResolvableProfile.resolvableProfile();
        if (nbt instanceof String name) {
            return b.name(name).build();
        }
        Map<String, Object> m = map(nbt);
        String name = s(m.get("name"));
        UUID id = MetaComponents.intsToUuid(m.get("id"));
        if (name != null && name.matches("^[!-~]{0,16}$")) {
            b.name(name);
        }
        b.uuid(id);
        for (Object o : list(m.get("properties"))) {
            Map<String, Object> p = map(o);
            String pn = s(p.get("name"));
            String pv = s(p.get("value"));
            if (pn != null && pv != null) {
                b.addProperty(new ProfileProperty(pn, pv, s(p.get("signature"))));
            }
        }
        String model = s(m.get("model"));
        b.skinPatch(patch -> patch.body(key(m.get("texture"))).cape(key(m.get("cape"))).elytra(key(m.get("elytra")))
                .model(model == null ? null : model.equals("slim") ? PlayerTextures.SkinModel.SLIM
                        : PlayerTextures.SkinModel.CLASSIC));
        return b.build();
    }

    static Object profileNbt(ResolvableProfile value) {
        Map<String, Object> m = Nbt.compound();
        putIfPresent(m, "name", value.name());
        if (value.uuid() != null) {
            m.put("id", MetaComponents.uuidToInts(value.uuid()));
        }
        if (!value.properties().isEmpty()) {
            List<Object> props = new ArrayList<>();
            for (ProfileProperty p : value.properties()) {
                Map<String, Object> e = Nbt.compound();
                e.put("name", p.getName());
                e.put("value", p.getValue());
                putIfPresent(e, "signature", p.getSignature());
                props.add(e);
            }
            m.put("properties", props);
        }
        ResolvableProfile.SkinPatch skin = value.skinPatch();
        putKey(m, "texture", skin.body());
        putKey(m, "cape", skin.cape());
        putKey(m, "elytra", skin.elytra());
        if (skin.model() != null) {
            m.put("model", skin.model() == PlayerTextures.SkinModel.SLIM ? "slim" : "wide");
        }
        return m;
    }

    static @Nullable ItemType templateItem(@Nullable Object nbt) {
        Object id = nbt instanceof Map<?, ?> m ? m.get("id") : nbt;
        return entry(RegistryKey.ITEM, id);
    }

    static Object templateNbt(ItemType type) {
        Map<String, Object> m = Nbt.compound();
        m.put("id", keyName(type));
        return m;
    }

    static {
        put("max_stack_size", INT);
        put("max_damage", INT);
        put("damage", INT);
        put("repair_cost", INT);
        put("custom_name", TEXT);
        put("item_name", TEXT);
        put("minimum_attack_charge", FLOAT);
        put("potion_duration_scale", FLOAT);
        put("enchantment_glint_override", BOOL);
        put("item_model", KEY);
        put("tooltip_style", KEY);
        put("note_block_sound", KEY);
        put("break_sound", SOUND);
        put("damage_type", registry(RegistryKey.DAMAGE_TYPE));
        put("instrument", new Adapter<MusicInstrument>() {
            @Override
            public @Nullable MusicInstrument read(Object nbt) {
                return anyEntry(RegistryKey.INSTRUMENT, nbt, InlineInstrument::new);
            }

            @Override
            public Object write(MusicInstrument value) {
                return entryNbt(value);
            }
        });
        put("provides_trim_material", registry(RegistryKey.TRIM_MATERIAL));
        put("provides_pottery_pattern", registry(RegistryKey.DECORATED_POT_PATTERN));
        put("provides_banner_patterns", holderSet(RegistryKey.BANNER_PATTERN));
        put("villager/variant", registry(RegistryKey.VILLAGER_TYPE));
        put("wolf/variant", registry(RegistryKey.WOLF_VARIANT));
        put("wolf/sound_variant", registry(RegistryKey.WOLF_SOUND_VARIANT));
        put("pig/variant", registry(RegistryKey.PIG_VARIANT));
        put("pig/sound_variant", registry(RegistryKey.PIG_SOUND_VARIANT));
        put("cow/variant", registry(RegistryKey.COW_VARIANT));
        put("cow/sound_variant", registry(RegistryKey.COW_SOUND_VARIANT));
        put("chicken/variant", registry(RegistryKey.CHICKEN_VARIANT));
        put("chicken/sound_variant", registry(RegistryKey.CHICKEN_SOUND_VARIANT));
        put("frog/variant", registry(RegistryKey.FROG_VARIANT));
        put("cat/variant", registry(RegistryKey.CAT_VARIANT));
        put("cat/sound_variant", registry(RegistryKey.CAT_SOUND_VARIANT));
        put("zombie_nautilus/variant", registry(RegistryKey.ZOMBIE_NAUTILUS_VARIANT));
        put("painting/variant", registry(RegistryKey.PAINTING_VARIANT));
        for (String dye : List.of("dye", "base_color", "wolf/collar", "tropical_fish/base_color",
                "tropical_fish/pattern_color", "cat/collar", "sheep/color", "shulker/color", "cushion/color")) {
            put(dye, DYE);
        }
        put("fox/variant", named(Fox.Type.class, "red", "snow"));
        put("salmon/size", named(Salmon.Variant.class, "small", "medium", "large"));
        put("parrot/variant", named(Parrot.Variant.class, "red_blue", "blue", "green", "yellow_blue", "gray"));
        put("mooshroom/variant", named(MushroomCow.Variant.class, "red", "brown"));
        put("llama/variant", named(Llama.Color.class, "creamy", "white", "brown", "gray"));
        put("axolotl/variant", named(Axolotl.Variant.class, "lucy", "wild", "gold", "cyan", "blue"));
        put("horse/variant", named(Horse.Color.class, "white", "creamy", "chestnut", "brown", "black", "gray",
                "dark_brown"));
        put("tropical_fish/pattern", named(TropicalFish.Pattern.class, "kob", "sunstreak", "snooper", "dasher",
                "brinely", "spotty", "flopper", "stripey", "glitter", "blockfish", "betty", "clayfish"));
        put("rabbit/variant", named(Rabbit.Type.class, "brown", "white", "black", "white_splotched", "gold", "salt",
                "evil"));
        put("rarity", new Adapter<ItemRarity>() {
            @Override
            public @Nullable ItemRarity read(Object nbt) {
                return byName(ItemRarity.class, nbt);
            }

            @Override
            public Object write(ItemRarity value) {
                return lower(value);
            }
        });
        put("map_post_processing", new Adapter<MapPostProcessing>() {
            @Override
            public @Nullable MapPostProcessing read(Object nbt) {
                int id = i(nbt, -1);
                MapPostProcessing[] all = MapPostProcessing.values();
                return id >= 0 && id < all.length ? all[id] : null;
            }

            @Override
            public Object write(MapPostProcessing value) {
                return value.ordinal();
            }
        });
        put("recipes", new Adapter<List<Key>>() {
            @Override
            public List<Key> read(Object nbt) {
                List<Key> out = new ArrayList<>();
                for (Object o : list(nbt)) {
                    Key k = key(o);
                    if (k != null) {
                        out.add(k);
                    }
                }
                return List.copyOf(out);
            }

            @Override
            public Object write(List<Key> value) {
                List<Object> out = new ArrayList<>();
                value.forEach(k -> out.add(k.asString()));
                return out;
            }
        });
        put("lore", new Adapter<ItemLore>() {
            @Override
            public ItemLore read(Object nbt) {
                List<Component> lines = new ArrayList<>();
                list(nbt).forEach(o -> lines.add(text(o)));
                return ItemLore.lore(lines);
            }

            @Override
            public Object write(ItemLore value) {
                List<Object> out = new ArrayList<>();
                value.lines().forEach(c -> out.add(textCompound(c)));
                return out;
            }
        });
        Adapter<ItemEnchantments> enchantments = new Adapter<>() {
            @Override
            public ItemEnchantments read(Object nbt) {
                ItemEnchantments.Builder b = ItemEnchantments.itemEnchantments();
                map(nbt).forEach((k, v) -> {
                    Enchantment e = entry(RegistryKey.ENCHANTMENT, k);
                    int level = i(v, 0);
                    if (e != null && level >= 1 && level <= 255) {
                        b.add(e, level);
                    }
                });
                return b.build();
            }

            @Override
            public Object write(ItemEnchantments value) {
                Map<String, Object> m = Nbt.compound();
                value.enchantments().forEach((e, level) -> m.put(keyName(e), level));
                return m;
            }
        };
        put("enchantments", enchantments);
        put("stored_enchantments", enchantments);
        Adapter<ItemAdventurePredicate> adventure = new Adapter<>() {
            @Override
            public ItemAdventurePredicate read(Object nbt) {
                List<Object> all = nbt instanceof Map<?, ?> ? List.of(nbt) : list(nbt);
                ItemAdventurePredicate.Builder b = ItemAdventurePredicate.itemAdventurePredicate();
                for (Object o : all) {
                    Map<String, Object> m = map(o);
                    b.addPredicate(BlockPredicate.predicate().blocks(keySet(RegistryKey.BLOCK, m.get("blocks"))).build());
                }
                return b.build();
            }

            @Override
            public Object write(ItemAdventurePredicate value) {
                List<Object> out = new ArrayList<>();
                for (BlockPredicate p : value.predicates()) {
                    Map<String, Object> m = Nbt.compound();
                    putSet(m, "blocks", p.blocks());
                    out.add(m);
                }
                return out;
            }
        };
        put("can_place_on", adventure);
        put("can_break", adventure);
        put("attribute_modifiers", new Adapter<ItemAttributeModifiers>() {
            @Override
            public ItemAttributeModifiers read(Object nbt) {
                ItemAttributeModifiers.Builder b = ItemAttributeModifiers.itemAttributes();
                for (Object o : list(nbt)) {
                    Map<String, Object> m = map(o);
                    Attribute attribute = entry(RegistryKey.ATTRIBUTE, m.get("type"));
                    NamespacedKey id = MetaComponents.key(m.get("id"));
                    if (attribute == null || id == null) {
                        continue;
                    }
                    AttributeModifier.Operation op = switch (String.valueOf(m.get("operation"))) {
                        case "add_multiplied_base" -> AttributeModifier.Operation.ADD_SCALAR;
                        case "add_multiplied_total" -> AttributeModifier.Operation.MULTIPLY_SCALAR_1;
                        default -> AttributeModifier.Operation.ADD_NUMBER;
                    };
                    EquipmentSlotGroup group = m.get("slot") == null ? EquipmentSlotGroup.ANY
                            : EquipmentSlotGroup.getByName(String.valueOf(m.get("slot")));
                    if (group == null) {
                        group = EquipmentSlotGroup.ANY;
                    }
                    Map<String, Object> display = map(m.get("display"));
                    AttributeModifierDisplay shown = switch (String.valueOf(display.get("type"))) {
                        case "hidden" -> AttributeModifierDisplay.hidden();
                        case "override" -> AttributeModifierDisplay.override(text(display.get("value")));
                        default -> AttributeModifierDisplay.reset();
                    };
                    b.addModifier(attribute, new AttributeModifier(id, d(m.get("amount"), 0), op, group), group, shown);
                }
                return b.build();
            }

            @Override
            public Object write(ItemAttributeModifiers value) {
                List<Object> out = new ArrayList<>();
                for (ItemAttributeModifiers.Entry e : value.modifiers()) {
                    AttributeModifier mod = e.modifier();
                    Map<String, Object> m = Nbt.compound();
                    m.put("type", keyName(e.attribute()));
                    m.put("id", mod.getKey().toString());
                    m.put("amount", mod.getAmount());
                    m.put("operation", switch (mod.getOperation()) {
                        case ADD_NUMBER -> "add_value";
                        case ADD_SCALAR -> "add_multiplied_base";
                        case MULTIPLY_SCALAR_1 -> "add_multiplied_total";
                    });
                    m.put("slot", e.getGroup().toString());
                    if (e.display() instanceof AttributeModifierDisplay.Hidden) {
                        Map<String, Object> d = Nbt.compound();
                        d.put("type", "hidden");
                        m.put("display", d);
                    } else if (e.display() instanceof AttributeModifierDisplay.OverrideText t) {
                        Map<String, Object> d = Nbt.compound();
                        d.put("type", "override");
                        d.put("value", textNbt(t.text()));
                        m.put("display", d);
                    }
                    out.add(m);
                }
                return out;
            }
        });
        put("custom_model_data", new Adapter<CustomModelData>() {
            @Override
            public CustomModelData read(Object nbt) {
                Map<String, Object> m = map(nbt);
                CustomModelData.Builder b = CustomModelData.customModelData();
                list(m.get("floats")).forEach(o -> b.addFloat(f(o, 0)));
                list(m.get("flags")).forEach(o -> b.addFlag(b(o, false)));
                list(m.get("strings")).forEach(o -> b.addString(String.valueOf(o)));
                for (Object o : list(m.get("colors"))) {
                    Color c = color(o);
                    if (c != null) {
                        b.addColor(c);
                    }
                }
                return b.build();
            }

            @Override
            public Object write(CustomModelData value) {
                Map<String, Object> m = Nbt.compound();
                if (!value.floats().isEmpty()) {
                    m.put("floats", new ArrayList<Object>(value.floats()));
                }
                if (!value.flags().isEmpty()) {
                    List<Object> flags = new ArrayList<>();
                    value.flags().forEach(v -> flags.add(flag(v)));
                    m.put("flags", flags);
                }
                if (!value.strings().isEmpty()) {
                    m.put("strings", new ArrayList<Object>(value.strings()));
                }
                if (!value.colors().isEmpty()) {
                    m.put("colors", MetaComponents.rgbs(value.colors()));
                }
                return m;
            }
        });
        put("tooltip_display", new Adapter<TooltipDisplay>() {
            @Override
            public TooltipDisplay read(Object nbt) {
                Map<String, Object> m = map(nbt);
                Set<DataComponentType> hidden = new LinkedHashSet<>();
                for (Object o : list(m.get("hidden_components"))) {
                    Key k = key(o);
                    DataComponentType type = k == null ? null : ComponentRegistry.get().get(k);
                    if (type != null) {
                        hidden.add(type);
                    }
                }
                return TooltipDisplay.tooltipDisplay().splitLines(b(m.get("split_lines"), true))
                        .hideTooltip(b(m.get("hide_tooltip"), false)).hiddenComponents(hidden).build();
            }

            @Override
            public Object write(TooltipDisplay value) {
                Map<String, Object> m = Nbt.compound();
                if (!value.splitLines()) {
                    m.put("split_lines", flag(false));
                }
                if (value.hideTooltip()) {
                    m.put("hide_tooltip", flag(true));
                }
                if (!value.hiddenComponents().isEmpty()) {
                    List<Object> names = new ArrayList<>();
                    value.hiddenComponents().forEach(t -> names.add(t.getKey().toString()));
                    m.put("hidden_components", names);
                }
                return m;
            }
        });
        put("food", new Adapter<FoodProperties>() {
            @Override
            public FoodProperties read(Object nbt) {
                Map<String, Object> m = map(nbt);
                return FoodProperties.food().nutrition(Math.max(0, i(m.get("nutrition"), 0)))
                        .saturation(f(m.get("saturation"), 0)).canAlwaysEat(b(m.get("can_always_eat"), false)).build();
            }

            @Override
            public Object write(FoodProperties value) {
                Map<String, Object> m = Nbt.compound();
                m.put("nutrition", value.nutrition());
                m.put("saturation", value.saturation());
                m.put("can_always_eat", flag(value.canAlwaysEat()));
                return m;
            }
        });
        put("consumable", new Adapter<Consumable>() {
            @Override
            public Consumable read(Object nbt) {
                Map<String, Object> m = map(nbt);
                ItemUseAnimation animation = byName(ItemUseAnimation.class, m.get("animation"));
                return Consumable.consumable().consumeSeconds(Math.max(0, f(m.get("consume_seconds"), 1.6F)))
                        .animation(animation == null ? ItemUseAnimation.EAT : animation)
                        .sound(sound(m.get("sound")))
                        .hasConsumeParticles(b(m.get("has_consume_particles"), true))
                        .effects(consumeEffects(m.get("on_consume_effects"))).build();
            }

            @Override
            public Object write(Consumable value) {
                Map<String, Object> m = Nbt.compound();
                m.put("consume_seconds", value.consumeSeconds());
                m.put("animation", lower(value.animation()));
                putSound(m, "sound", value.sound());
                m.put("has_consume_particles", flag(value.hasConsumeParticles()));
                m.put("on_consume_effects", consumeEffectsNbt(value.consumeEffects()));
                return m;
            }
        });
        put("use_remainder", new Adapter<UseRemainder>() {
            @Override
            public @Nullable UseRemainder read(Object nbt) {
                ItemStack s = stack(nbt);
                return s.isEmpty() ? null : UseRemainder.useRemainder(s);
            }

            @Override
            public Object write(UseRemainder value) {
                return stackNbt(value.transformInto());
            }
        });
        put("use_cooldown", new Adapter<UseCooldown>() {
            @Override
            public UseCooldown read(Object nbt) {
                Map<String, Object> m = map(nbt);
                float seconds = f(m.get("seconds"), 1);
                return UseCooldown.useCooldown(seconds > 0 ? seconds : 1).cooldownGroup(key(m.get("cooldown_group")))
                        .build();
            }

            @Override
            public Object write(UseCooldown value) {
                Map<String, Object> m = Nbt.compound();
                m.put("seconds", value.seconds());
                putKey(m, "cooldown_group", value.cooldownGroup());
                return m;
            }
        });
        put("damage_resistant", new Adapter<DamageResistant>() {
            @Override
            public @Nullable DamageResistant read(Object nbt) {
                RegistryKeySet<DamageType> types = keySet(RegistryKey.DAMAGE_TYPE, map(nbt).get("types"));
                return types == null ? null : DamageResistant.damageResistant(types);
            }

            @Override
            public Object write(DamageResistant value) {
                Map<String, Object> m = Nbt.compound();
                m.put("types", keySetNbt(value.types()));
                return m;
            }
        });
        put("tool", new Adapter<Tool>() {
            @Override
            public Tool read(Object nbt) {
                Map<String, Object> m = map(nbt);
                Tool.Builder b = Tool.tool().defaultMiningSpeed(f(m.get("default_mining_speed"), 1))
                        .damagePerBlock(Math.max(0, i(m.get("damage_per_block"), 1)))
                        .canDestroyBlocksInCreative(b(m.get("can_destroy_blocks_in_creative"), true));
                for (Object o : list(m.get("rules"))) {
                    Map<String, Object> r = map(o);
                    RegistryKeySet<BlockType> blocks = keySet(RegistryKey.BLOCK, r.get("blocks"));
                    if (blocks == null) {
                        continue;
                    }
                    Float speed = r.get("speed") instanceof Number n && n.floatValue() > 0 ? n.floatValue() : null;
                    TriState drops = r.containsKey("correct_for_drops")
                            ? TriState.byBoolean(b(r.get("correct_for_drops"), false)) : TriState.NOT_SET;
                    b.addRule(Tool.rule(blocks, speed, drops));
                }
                return b.build();
            }

            @Override
            public Object write(Tool value) {
                Map<String, Object> m = Nbt.compound();
                List<Object> rules = new ArrayList<>();
                for (Tool.Rule rule : value.rules()) {
                    Map<String, Object> r = Nbt.compound();
                    r.put("blocks", keySetNbt(rule.blocks()));
                    putIfPresent(r, "speed", rule.speed());
                    Boolean drops = rule.correctForDrops().toBoolean();
                    if (drops != null) {
                        r.put("correct_for_drops", flag(drops));
                    }
                    rules.add(r);
                }
                m.put("rules", rules);
                m.put("default_mining_speed", value.defaultMiningSpeed());
                m.put("damage_per_block", value.damagePerBlock());
                m.put("can_destroy_blocks_in_creative", flag(value.canDestroyBlocksInCreative()));
                return m;
            }
        });
        put("weapon", new Adapter<Weapon>() {
            @Override
            public Weapon read(Object nbt) {
                Map<String, Object> m = map(nbt);
                return Weapon.weapon().itemDamagePerAttack(Math.max(0, i(m.get("item_damage_per_attack"), 1)))
                        .disableBlockingForSeconds(Math.max(0, f(m.get("disable_blocking_for_seconds"), 0))).build();
            }

            @Override
            public Object write(Weapon value) {
                Map<String, Object> m = Nbt.compound();
                m.put("item_damage_per_attack", value.itemDamagePerAttack());
                m.put("disable_blocking_for_seconds", value.disableBlockingForSeconds());
                return m;
            }
        });
        put("attack_range", new Adapter<AttackRange>() {
            @Override
            public AttackRange read(Object nbt) {
                Map<String, Object> m = map(nbt);
                return AttackRange.attackRange().minReach(f(m.get("min_reach"), 0)).maxReach(f(m.get("max_reach"), 3))
                        .minCreativeReach(f(m.get("min_creative_reach"), 0))
                        .maxCreativeReach(f(m.get("max_creative_reach"), 5))
                        .hitboxMargin(f(m.get("hitbox_margin"), 0.3F)).mobFactor(f(m.get("mob_factor"), 1)).build();
            }

            @Override
            public Object write(AttackRange value) {
                Map<String, Object> m = Nbt.compound();
                m.put("min_reach", value.minReach());
                m.put("max_reach", value.maxReach());
                m.put("min_creative_reach", value.minCreativeReach());
                m.put("max_creative_reach", value.maxCreativeReach());
                m.put("hitbox_margin", value.hitboxMargin());
                m.put("mob_factor", value.mobFactor());
                return m;
            }
        });
        put("enchantable", new Adapter<Enchantable>() {
            @Override
            public @Nullable Enchantable read(Object nbt) {
                int value = i(map(nbt).get("value"), 0);
                return value > 0 ? Enchantable.enchantable(value) : null;
            }

            @Override
            public Object write(Enchantable value) {
                Map<String, Object> m = Nbt.compound();
                m.put("value", value.value());
                return m;
            }
        });
        put("equippable", new Adapter<Equippable>() {
            @Override
            public @Nullable Equippable read(Object nbt) {
                Map<String, Object> m = map(nbt);
                EquipmentSlot slot = slot(m.get("slot"));
                if (slot == null) {
                    return null;
                }
                return Equippable.equippable(slot)
                        .equipSound(sound(m.get("equip_sound")))
                        .assetId(key(m.get("asset_id"))).cameraOverlay(key(m.get("camera_overlay")))
                        .allowedEntities(m.containsKey("allowed_entities")
                                ? keySet(RegistryKey.ENTITY_TYPE, m.get("allowed_entities")) : null)
                        .dispensable(b(m.get("dispensable"), true)).swappable(b(m.get("swappable"), true))
                        .damageOnHurt(b(m.get("damage_on_hurt"), true))
                        .equipOnInteract(b(m.get("equip_on_interact"), false))
                        .canBeSheared(b(m.get("can_be_sheared"), false))
                        .shearSound(sound(m.get("shearing_sound"))).build();
            }

            @Override
            public Object write(Equippable value) {
                Map<String, Object> m = Nbt.compound();
                m.put("slot", slotName(value.slot()));
                putSound(m, "equip_sound", value.equipSound());
                putKey(m, "asset_id", value.assetId());
                putKey(m, "camera_overlay", value.cameraOverlay());
                putSet(m, "allowed_entities", value.allowedEntities());
                m.put("dispensable", flag(value.dispensable()));
                m.put("swappable", flag(value.swappable()));
                m.put("damage_on_hurt", flag(value.damageOnHurt()));
                m.put("equip_on_interact", flag(value.equipOnInteract()));
                m.put("can_be_sheared", flag(value.canBeSheared()));
                putSound(m, "shearing_sound", value.shearSound());
                return m;
            }
        });
        put("repairable", new Adapter<Repairable>() {
            @Override
            public @Nullable Repairable read(Object nbt) {
                RegistryKeySet<ItemType> items = keySet(RegistryKey.ITEM, map(nbt).get("items"));
                return items == null ? null : Repairable.repairable(items);
            }

            @Override
            public Object write(Repairable value) {
                Map<String, Object> m = Nbt.compound();
                m.put("items", keySetNbt(value.types()));
                return m;
            }
        });
        put("death_protection", new Adapter<DeathProtection>() {
            @Override
            public DeathProtection read(Object nbt) {
                return DeathProtection.deathProtection(consumeEffects(map(nbt).get("death_effects")));
            }

            @Override
            public Object write(DeathProtection value) {
                Map<String, Object> m = Nbt.compound();
                m.put("death_effects", consumeEffectsNbt(value.deathEffects()));
                return m;
            }
        });
        put("blocks_attacks", new Adapter<BlocksAttacks>() {
            @Override
            public BlocksAttacks read(Object nbt) {
                Map<String, Object> m = map(nbt);
                List<DamageReduction> reductions = new ArrayList<>();
                List<Object> listed = m.containsKey("damage_reductions") ? list(m.get("damage_reductions"))
                        : List.of(Nbt.compound());
                for (Object o : listed) {
                    Map<String, Object> r = map(o);
                    DamageReduction.Builder rb = DamageReduction.damageReduction()
                            .horizontalBlockingAngle(Math.max(Float.MIN_VALUE, f(r.get("horizontal_blocking_angle"), 90)))
                            .base(f(r.get("base"), 0)).factor(f(r.get("factor"), 1));
                    RegistryKeySet<DamageType> type = keySet(RegistryKey.DAMAGE_TYPE, r.get("type"));
                    if (type != null) {
                        rb.type(type);
                    }
                    reductions.add(rb.build());
                }
                Map<String, Object> dmg = map(m.get("item_damage"));
                ItemDamageFunction function = ItemDamageFunction.itemDamageFunction()
                        .threshold(Math.max(0, f(dmg.get("threshold"), 1))).base(f(dmg.get("base"), 0))
                        .factor(f(dmg.get("factor"), 1)).build();
                return BlocksAttacks.blocksAttacks().blockDelaySeconds(Math.max(0, f(m.get("block_delay_seconds"), 0)))
                        .disableCooldownScale(Math.max(0, f(m.get("disable_cooldown_scale"), 1)))
                        .damageReductions(reductions).itemDamage(function)
                        .bypassedBy(keySet(RegistryKey.DAMAGE_TYPE, m.get("bypassed_by")))
                        .blockSound(sound(m.get("block_sound"))).disableSound(sound(m.get("disabled_sound"))).build();
            }

            @Override
            public Object write(BlocksAttacks value) {
                Map<String, Object> m = Nbt.compound();
                m.put("block_delay_seconds", value.blockDelaySeconds());
                m.put("disable_cooldown_scale", value.disableCooldownScale());
                List<Object> reductions = new ArrayList<>();
                for (DamageReduction r : value.damageReductions()) {
                    Map<String, Object> rm = Nbt.compound();
                    rm.put("horizontal_blocking_angle", r.horizontalBlockingAngle());
                    putSet(rm, "type", r.type());
                    rm.put("base", r.base());
                    rm.put("factor", r.factor());
                    reductions.add(rm);
                }
                m.put("damage_reductions", reductions);
                Map<String, Object> dmg = Nbt.compound();
                dmg.put("threshold", value.itemDamage().threshold());
                dmg.put("base", value.itemDamage().base());
                dmg.put("factor", value.itemDamage().factor());
                m.put("item_damage", dmg);
                putSet(m, "bypassed_by", value.bypassedBy());
                putSound(m, "block_sound", value.blockSound());
                putSound(m, "disabled_sound", value.disableSound());
                return m;
            }
        });
        put("piercing_weapon", new Adapter<PiercingWeapon>() {
            @Override
            public PiercingWeapon read(Object nbt) {
                Map<String, Object> m = map(nbt);
                return PiercingWeapon.piercingWeapon().dealsKnockback(b(m.get("deals_knockback"), true))
                        .dismounts(b(m.get("dismounts"), false)).sound(sound(m.get("sound")))
                        .hitSound(sound(m.get("hit_sound"))).build();
            }

            @Override
            public Object write(PiercingWeapon value) {
                Map<String, Object> m = Nbt.compound();
                m.put("deals_knockback", flag(value.dealsKnockback()));
                m.put("dismounts", flag(value.dismounts()));
                putSound(m, "sound", value.sound());
                putSound(m, "hit_sound", value.hitSound());
                return m;
            }
        });
        put("kinetic_weapon", new Adapter<KineticWeapon>() {
            @Override
            public KineticWeapon read(Object nbt) {
                Map<String, Object> m = map(nbt);
                return KineticWeapon.kineticWeapon()
                        .contactCooldownTicks(Math.max(0, i(m.get("contact_cooldown_ticks"), 10)))
                        .delayTicks(Math.max(0, i(m.get("delay_ticks"), 0)))
                        .dismountConditions(condition(m.get("dismount_conditions")))
                        .knockbackConditions(condition(m.get("knockback_conditions")))
                        .damageConditions(condition(m.get("damage_conditions")))
                        .forwardMovement(f(m.get("forward_movement"), 0)).damageMultiplier(f(m.get("damage_multiplier"), 1))
                        .sound(sound(m.get("sound"))).hitSound(sound(m.get("hit_sound"))).build();
            }

            @Override
            public Object write(KineticWeapon value) {
                Map<String, Object> m = Nbt.compound();
                m.put("contact_cooldown_ticks", value.contactCooldownTicks());
                m.put("delay_ticks", value.delayTicks());
                putIfPresent(m, "dismount_conditions", conditionNbt(value.dismountConditions()));
                putIfPresent(m, "knockback_conditions", conditionNbt(value.knockbackConditions()));
                putIfPresent(m, "damage_conditions", conditionNbt(value.damageConditions()));
                m.put("forward_movement", value.forwardMovement());
                m.put("damage_multiplier", value.damageMultiplier());
                putSound(m, "sound", value.sound());
                putSound(m, "hit_sound", value.hitSound());
                return m;
            }
        });
        Adapter<SwingAnimation> swing = new Adapter<>() {
            @Override
            public SwingAnimation read(Object nbt) {
                Map<String, Object> m = map(nbt);
                SwingAnimation.Animation type = byName(SwingAnimation.Animation.class, m.get("type"));
                return SwingAnimation.swingAnimation().type(type == null ? SwingAnimation.Animation.WHACK : type)
                        .duration(Math.max(0, i(m.get("duration"), 6))).build();
            }

            @Override
            public Object write(SwingAnimation value) {
                Map<String, Object> m = Nbt.compound();
                m.put("type", lower(value.type()));
                m.put("duration", value.duration());
                return m;
            }
        };
        put("attack_animation", swing);
        put("interact_animation", swing);
        put("use_effects", new Adapter<UseEffects>() {
            @Override
            public UseEffects read(Object nbt) {
                Map<String, Object> m = map(nbt);
                return UseEffects.useEffects().canSprint(b(m.get("can_sprint"), false))
                        .interactVibrations(b(m.get("interact_vibrations"), true))
                        .speedMultiplier(Math.clamp(f(m.get("speed_multiplier"), 0.2F), 0F, 1F)).build();
            }

            @Override
            public Object write(UseEffects value) {
                Map<String, Object> m = Nbt.compound();
                m.put("can_sprint", flag(value.canSprint()));
                m.put("interact_vibrations", flag(value.interactVibrations()));
                m.put("speed_multiplier", value.speedMultiplier());
                return m;
            }
        });
        put("villager_food", new Adapter<VillagerFood>() {
            @Override
            public @Nullable VillagerFood read(Object nbt) {
                int nutrition = i(map(nbt).get("nutrition"), 0);
                return nutrition > 0 ? VillagerFood.villagerFood(nutrition) : null;
            }

            @Override
            public Object write(VillagerFood value) {
                Map<String, Object> m = Nbt.compound();
                m.put("nutrition", value.nutrition());
                return m;
            }
        });
        put("dyed_color", new Adapter<DyedItemColor>() {
            @Override
            public @Nullable DyedItemColor read(Object nbt) {
                Color c = color(nbt instanceof Map<?, ?> m ? m.get("rgb") : nbt);
                return c == null ? null : DyedItemColor.dyedItemColor(c);
            }

            @Override
            public Object write(DyedItemColor value) {
                return value.color().asRGB();
            }
        });
        put("map_id", new Adapter<MapId>() {
            @Override
            public @Nullable MapId read(Object nbt) {
                return nbt instanceof Number n ? MapId.mapId(n.intValue()) : null;
            }

            @Override
            public Object write(MapId value) {
                return value.id();
            }
        });
        put("map_decorations", new Adapter<MapDecorations>() {
            @Override
            public MapDecorations read(Object nbt) {
                MapDecorations.Builder b = MapDecorations.mapDecorations();
                map(nbt).forEach((id, v) -> {
                    Map<String, Object> e = map(v);
                    MapCursor.Type type = entry(RegistryKey.MAP_DECORATION_TYPE, e.get("type"));
                    if (type != null) {
                        b.put(id, MapDecorations.decorationEntry(type, d(e.get("x"), 0), d(e.get("z"), 0),
                                f(e.get("rotation"), 0)));
                    }
                });
                return b.build();
            }

            @Override
            public Object write(MapDecorations value) {
                Map<String, Object> m = Nbt.compound();
                value.decorations().forEach((id, e) -> {
                    Map<String, Object> entry = Nbt.compound();
                    entry.put("type", keyName(e.type()));
                    entry.put("x", e.x());
                    entry.put("z", e.z());
                    entry.put("rotation", e.rotation());
                    m.put(id, entry);
                });
                return m;
            }
        });
        put("charged_projectiles", new Adapter<ChargedProjectiles>() {
            @Override
            public ChargedProjectiles read(Object nbt) {
                List<ItemStack> all = stacks(list(nbt));
                all.removeIf(ItemStack::isEmpty);
                return ChargedProjectiles.chargedProjectiles(all);
            }

            @Override
            public Object write(ChargedProjectiles value) {
                return stacksNbt(value.projectiles());
            }
        });
        put("bundle_contents", new Adapter<BundleContents>() {
            @Override
            public BundleContents read(Object nbt) {
                List<ItemStack> all = stacks(list(nbt));
                all.removeIf(ItemStack::isEmpty);
                return BundleContents.bundleContents(all);
            }

            @Override
            public Object write(BundleContents value) {
                return stacksNbt(value.contents());
            }
        });
        put("container", new Adapter<ItemContainerContents>() {
            @Override
            public ItemContainerContents read(Object nbt) {
                // Gaps between slots stay empty.
                List<Object> slots = list(nbt);
                List<Object> items = new ArrayList<>();
                int size = 0;
                for (Object o : slots) {
                    Map<String, Object> s = map(o);
                    size = Math.max(size, i(s.get("slot"), -1) + 1);
                    items.add(s.get("item"));
                }
                List<ItemStack> decoded = stacks(items);
                ItemStack[] out = new ItemStack[Math.min(size, 256)];
                Arrays.fill(out, ItemStack.empty());
                for (int n = 0; n < slots.size(); n++) {
                    int slot = i(map(slots.get(n)).get("slot"), -1);
                    if (slot >= 0 && slot < out.length) {
                        out[slot] = decoded.get(n);
                    }
                }
                return ItemContainerContents.containerContents(List.of(out));
            }

            @Override
            public Object write(ItemContainerContents value) {
                List<ItemStack> contents = value.contents();
                List<Object> nbt = ComponentStore.templates(contents);
                List<Object> out = new ArrayList<>();
                for (int n = 0; n < nbt.size(); n++) {
                    if (nbt.get(n) != null) {
                        Map<String, Object> s = Nbt.compound();
                        s.put("slot", n);
                        s.put("item", nbt.get(n));
                        out.add(s);
                    }
                }
                return out;
            }
        });
        put("potion_contents", new Adapter<PotionContents>() {
            @Override
            public PotionContents read(Object nbt) {
                PotionContents.Builder b = PotionContents.potionContents();
                if (nbt instanceof String) {
                    return b.potion(entry(RegistryKey.POTION, nbt)).build();
                }
                Map<String, Object> m = map(nbt);
                PotionType potion = entry(RegistryKey.POTION, m.get("potion"));
                // The custom color keeps its alpha bits.
                Color custom = m.get("custom_color") instanceof Number n ? Color.fromARGB(n.intValue()) : null;
                return b.potion(potion).customColor(custom)
                        .customName(s(m.get("custom_name"))).addCustomEffects(effects(m.get("custom_effects")))
                        .build();
            }

            @Override
            public Object write(PotionContents value) {
                Map<String, Object> m = Nbt.compound();
                if (value.potion() != null) {
                    m.put("potion", keyName(value.potion()));
                }
                if (value.customColor() != null) {
                    m.put("custom_color", value.customColor().asARGB());
                }
                if (!value.customEffects().isEmpty()) {
                    m.put("custom_effects", effectsNbt(value.customEffects()));
                }
                putIfPresent(m, "custom_name", value.customName());
                return m;
            }
        });
        put("suspicious_stew_effects", new Adapter<SuspiciousStewEffects>() {
            @Override
            public SuspiciousStewEffects read(Object nbt) {
                List<SuspiciousEffectEntry> out = new ArrayList<>();
                for (Object o : list(nbt)) {
                    Map<String, Object> m = map(o);
                    PotionEffectType type = entry(RegistryKey.MOB_EFFECT, m.get("id"));
                    if (type != null) {
                        out.add(SuspiciousEffectEntry.create(type, i(m.get("duration"), 160)));
                    }
                }
                return SuspiciousStewEffects.suspiciousStewEffects(out);
            }

            @Override
            public Object write(SuspiciousStewEffects value) {
                List<Object> out = new ArrayList<>();
                for (SuspiciousEffectEntry e : value.effects()) {
                    Map<String, Object> m = Nbt.compound();
                    m.put("id", keyName(e.effect()));
                    m.put("duration", e.duration());
                    out.add(m);
                }
                return out;
            }
        });
        put("writable_book_content", new Adapter<WritableBookContent>() {
            @Override
            public WritableBookContent read(Object nbt) {
                WritableBookContent.Builder b = WritableBookContent.writeableBookContent();
                list(map(nbt).get("pages")).forEach(o -> b.addFilteredPage(filteredString(o)));
                return b.build();
            }

            @Override
            public Object write(WritableBookContent value) {
                Map<String, Object> m = Nbt.compound();
                if (!value.pages().isEmpty()) {
                    // A list holds one tag type.
                    boolean full = value.pages().stream().anyMatch(p -> p.filtered() != null);
                    List<Object> pages = new ArrayList<>();
                    for (Filtered<String> p : value.pages()) {
                        if (full && p.filtered() == null) {
                            Map<String, Object> page = Nbt.compound();
                            page.put("raw", p.raw());
                            pages.add(page);
                        } else {
                            pages.add(filteredStringNbt(p));
                        }
                    }
                    m.put("pages", pages);
                }
                return m;
            }
        });
        put("written_book_content", new Adapter<WrittenBookContent>() {
            @Override
            public WrittenBookContent read(Object nbt) {
                Map<String, Object> m = map(nbt);
                String author = s(m.get("author"));
                WrittenBookContent.Builder b = WrittenBookContent.writtenBookContent(filteredString(m.get("title")),
                        author == null ? "" : author).generation(Math.clamp(i(m.get("generation"), 0), 0, 3))
                        .resolved(b(m.get("resolved"), false));
                list(m.get("pages")).forEach(o -> b.addFilteredPage(filteredText(o)));
                return b.build();
            }

            @Override
            public Object write(WrittenBookContent value) {
                Map<String, Object> m = Nbt.compound();
                m.put("title", filteredStringNbt(value.title()));
                m.put("author", value.author());
                if (value.generation() != 0) {
                    m.put("generation", value.generation());
                }
                if (!value.pages().isEmpty()) {
                    List<Object> pages = new ArrayList<>();
                    value.pages().forEach(p -> pages.add(filteredTextNbt(p)));
                    m.put("pages", pages);
                }
                if (value.resolved()) {
                    m.put("resolved", flag(true));
                }
                return m;
            }
        });
        put("trim", new Adapter<ItemArmorTrim>() {
            @Override
            public @Nullable ItemArmorTrim read(Object nbt) {
                Map<String, Object> m = map(nbt);
                TrimMaterial material = anyEntry(RegistryKey.TRIM_MATERIAL, m.get("material"), InlineMaterial::new);
                TrimPattern pattern = anyEntry(RegistryKey.TRIM_PATTERN, m.get("pattern"), InlinePattern::new);
                return material == null || pattern == null ? null
                        : ItemArmorTrim.itemArmorTrim(new ArmorTrim(material, pattern)).build();
            }

            @Override
            public Object write(ItemArmorTrim value) {
                Map<String, Object> m = Nbt.compound();
                m.put("material", entryNbt(value.armorTrim().getMaterial()));
                m.put("pattern", entryNbt(value.armorTrim().getPattern()));
                return m;
            }
        });
        put("ominous_bottle_amplifier", new Adapter<OminousBottleAmplifier>() {
            @Override
            public OminousBottleAmplifier read(Object nbt) {
                return OminousBottleAmplifier.amplifier(Math.clamp(i(nbt, 0), 0, 4));
            }

            @Override
            public Object write(OminousBottleAmplifier value) {
                return value.amplifier();
            }
        });
        put("jukebox_playable", new Adapter<JukeboxPlayable>() {
            @Override
            public @Nullable JukeboxPlayable read(Object nbt) {
                JukeboxSong song = entry(RegistryKey.JUKEBOX_SONG, nbt);
                return song == null ? null : JukeboxPlayable.jukeboxPlayable(song).build();
            }

            @Override
            public Object write(JukeboxPlayable value) {
                return keyName(value.jukeboxSong());
            }
        });
        put("lodestone_tracker", new Adapter<LodestoneTracker>() {
            @Override
            public LodestoneTracker read(Object nbt) {
                Map<String, Object> m = map(nbt);
                Location location = null;
                if (m.get("target") instanceof Map<?, ?> target) {
                    List<Object> pos = list(target.get("pos"));
                    NamespacedKey dim = MetaComponents.key(target.get("dimension"));
                    World world = dim == null ? null : Bukkit.getWorld(dim);
                    if (pos.size() == 3) {
                        location = new Location(world, i(pos.get(0), 0), i(pos.get(1), 0), i(pos.get(2), 0));
                    }
                }
                return LodestoneTracker.lodestoneTracker(location, b(m.get("tracked"), true));
            }

            @Override
            public Object write(LodestoneTracker value) {
                Map<String, Object> m = Nbt.compound();
                Location location = value.location();
                if (location != null && location.getWorld() != null) {
                    Map<String, Object> target = Nbt.compound();
                    target.put("dimension", location.getWorld().getKey().toString());
                    target.put("pos", new int[] {location.getBlockX(), location.getBlockY(), location.getBlockZ()});
                    m.put("target", target);
                }
                m.put("tracked", flag(value.tracked()));
                return m;
            }
        });
        put("firework_explosion", new Adapter<FireworkEffect>() {
            @Override
            public @Nullable FireworkEffect read(Object nbt) {
                return MetaComponents.readExplosion(nbt);
            }

            @Override
            public Object write(FireworkEffect value) {
                return MetaComponents.writeExplosion(value);
            }
        });
        put("fireworks", new Adapter<Fireworks>() {
            @Override
            public Fireworks read(Object nbt) {
                Map<String, Object> m = map(nbt);
                List<FireworkEffect> effects = new ArrayList<>();
                for (Object o : list(m.get("explosions"))) {
                    FireworkEffect e = MetaComponents.readExplosion(o);
                    if (e != null) {
                        effects.add(e);
                    }
                }
                return Fireworks.fireworks(effects, Math.clamp(i(m.get("flight_duration"), 0) & 0xFF, 0, 255));
            }

            @Override
            public Object write(Fireworks value) {
                Map<String, Object> m = Nbt.compound();
                m.put("flight_duration", (byte) value.flightDuration());
                List<Object> explosions = new ArrayList<>();
                value.effects().forEach(e -> explosions.add(MetaComponents.writeExplosion(e)));
                m.put("explosions", explosions);
                return m;
            }
        });
        put("profile", new Adapter<ResolvableProfile>() {
            @Override
            public @Nullable ResolvableProfile read(Object nbt) {
                return profile(nbt);
            }

            @Override
            public Object write(ResolvableProfile value) {
                return profileNbt(value);
            }
        });
        put("banner_patterns", new Adapter<BannerPatternLayers>() {
            @Override
            public BannerPatternLayers read(Object nbt) {
                List<Pattern> out = new ArrayList<>();
                for (Object o : list(nbt)) {
                    Map<String, Object> m = map(o);
                    PatternType type = entry(RegistryKey.BANNER_PATTERN, m.get("pattern"));
                    DyeColor color = byName(DyeColor.class, m.get("color"));
                    if (type != null && color != null) {
                        out.add(new Pattern(color, type));
                    }
                }
                return BannerPatternLayers.bannerPatternLayers(out);
            }

            @Override
            public Object write(BannerPatternLayers value) {
                List<Object> out = new ArrayList<>();
                for (Pattern p : value.patterns()) {
                    Map<String, Object> m = Nbt.compound();
                    m.put("pattern", keyName(p.getPattern()));
                    m.put("color", lower(p.getColor()));
                    out.add(m);
                }
                return out;
            }
        });
        put("pot_decorations", new Adapter<PotDecorations>() {
            @Override
            public PotDecorations read(Object nbt) {
                Map<String, Object> m = map(nbt);
                return PotDecorations.potDecorations(templateItem(m.get("back")), templateItem(m.get("left")),
                        templateItem(m.get("right")), templateItem(m.get("front")));
            }

            @Override
            public Object write(PotDecorations value) {
                Map<String, Object> m = Nbt.compound();
                if (value.back() != null) {
                    m.put("back", templateNbt(value.back()));
                }
                if (value.left() != null) {
                    m.put("left", templateNbt(value.left()));
                }
                if (value.right() != null) {
                    m.put("right", templateNbt(value.right()));
                }
                if (value.front() != null) {
                    m.put("front", templateNbt(value.front()));
                }
                return m;
            }
        });
        put("block_state", new Adapter<BlockItemDataProperties>() {
            @Override
            public BlockItemDataProperties read(Object nbt) {
                Map<String, String> props = new LinkedHashMap<>();
                map(nbt).forEach((k, v) -> props.put(k, String.valueOf(v)));
                return MagnetiteItemComponentTypes.blockState(props);
            }

            @Override
            public Object write(BlockItemDataProperties value) {
                Map<String, Object> m = Nbt.compound();
                m.putAll(MagnetiteItemComponentTypes.blockStateProperties(value));
                return m;
            }
        });
        put("sulfur_cube_content", new Adapter<SulfurCubeContent>() {
            @Override
            public @Nullable SulfurCubeContent read(Object nbt) {
                ItemStack s = stack(nbt);
                return s.isEmpty() ? null : SulfurCubeContent.sulfurCubeContent(s);
            }

            @Override
            public Object write(SulfurCubeContent value) {
                return stackNbt(value.absorbedItem());
            }
        });
        put("container_loot", new Adapter<SeededContainerLoot>() {
            @Override
            public @Nullable SeededContainerLoot read(Object nbt) {
                Map<String, Object> m = map(nbt);
                Key table = key(m.get("loot_table"));
                long seed = m.get("seed") instanceof Number n ? n.longValue() : 0L;
                return table == null ? null : SeededContainerLoot.seededContainerLoot(table, seed);
            }

            @Override
            public Object write(SeededContainerLoot value) {
                Map<String, Object> m = Nbt.compound();
                m.put("loot_table", value.lootTable().asString());
                if (value.seed() != 0) {
                    m.put("seed", value.seed());
                }
                return m;
            }
        });
        put("mob_visibility", new Adapter<MobVisibility>() {
            @Override
            public @Nullable MobVisibility read(Object nbt) {
                Map<String, Object> m = map(nbt);
                RegistryKeySet<EntityType> types = keySet(RegistryKey.ENTITY_TYPE,
                        m.get("targeting_entity_types"));
                return types == null ? null
                        : MobVisibility.mobVisibility(types, Math.clamp(f(m.get("visibility"), 1), 0F, 10F));
            }

            @Override
            public Object write(MobVisibility value) {
                Map<String, Object> m = Nbt.compound();
                m.put("targeting_entity_types", keySetNbt(value.targetingEntityTypes()));
                m.put("visibility", value.visibility());
                return m;
            }
        });
        Adapter<SignText> sign = new Adapter<>() {
            @Override
            public SignText read(Object nbt) {
                Map<String, Object> m = map(nbt);
                SignText.Builder b = SignText.signText();
                List<Object> lines = list(m.get("messages"));
                for (int n = 0; n < 4 && n < lines.size(); n++) {
                    b.line(n, text(lines.get(n)));
                }
                DyeColor color = byName(DyeColor.class, m.get("color"));
                return b.color(color == null ? DyeColor.BLACK : color)
                        .hasGlowingText(b(m.get("has_glowing_text"), false)).build();
            }

            @Override
            public Object write(SignText value) {
                Map<String, Object> m = Nbt.compound();
                List<Object> lines = new ArrayList<>();
                value.lines().forEach(c -> lines.add(textCompound(c)));
                m.put("messages", lines);
                m.put("color", lower(value.color()));
                m.put("has_glowing_text", flag(value.hasGlowingText()));
                return m;
            }
        };
        put("sign_text_front", sign);
        put("sign_text_back", sign);
    }
}
