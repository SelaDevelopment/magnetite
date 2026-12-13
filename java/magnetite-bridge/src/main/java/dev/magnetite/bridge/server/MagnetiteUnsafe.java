package dev.magnetite.bridge.server;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractUnsafeValues;
import dev.magnetite.bridge.entity.EntityBytes;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.ItemOps;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import io.papermc.paper.entity.EntitySerializationFlag;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Logger;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.event.DataComponentValue;
import net.kyori.adventure.text.event.HoverEvent;
import org.bukkit.Bukkit;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.advancement.Advancement;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.material.MaterialData;
import org.bukkit.plugin.InvalidPluginException;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;
import org.jspecify.annotations.Nullable;

/** Unsafe values behind Bukkit getUnsafe, with legacy conversion mapping by name only. */
@SuppressWarnings({"deprecation", "removal"})
public class MagnetiteUnsafe extends AbstractUnsafeValues {

    /** World data version of the Minecraft release this build speaks. */
    public static final int DATA_VERSION = MinecraftVersion.DATA;

    /** Protocol version of the Minecraft release this build speaks. */
    public static final int PROTOCOL_VERSION = MinecraftVersion.PROTOCOL;

    // Version 1 fallback ids for plugin made fake entities, far above the ids Rust hands out.
    private static final AtomicInteger FAKE_ENTITY_IDS = new AtomicInteger(0x40000000);

    /** Creates the values. */
    protected MagnetiteUnsafe() {
    }

    @Override
    public int getDataVersion() {
        return DATA_VERSION;
    }

    @Override
    public int getProtocolVersion() {
        return PROTOCOL_VERSION;
    }

    @Override
    public String getMainLevelName() {
        return System.getProperty("magnetite.level-name", "world");
    }

    @Override
    public int nextEntityId(World world) {
        int id = Native.nextEntityId();
        return id >= 0 ? id : FAKE_ENTITY_IDS.getAndIncrement();
    }

    @Override
    public boolean isSupportedApiVersion(String apiVersion) {
        return apiVersion != null && apiOrder(apiVersion) <= apiOrder(MagnetiteBuildInfo.MINECRAFT_VERSION);
    }

    @Override
    public void checkSupported(PluginDescriptionFile pdf) throws InvalidPluginException {
        String api = pdf.getAPIVersion();
        if (api != null && !isSupportedApiVersion(api)) {
            throw new InvalidPluginException("Unsupported API version " + api);
        }
    }

    // Orders versions like 1.13, 1.21.4 and 26.3 so that newer sorts higher.
    private static long apiOrder(String version) {
        String[] parts = version.trim().split("[.-]");
        long order = 0;
        for (int i = 0; i < 3; i++) {
            long part = 0;
            if (i < parts.length) {
                try {
                    part = Long.parseLong(parts[i]);
                } catch (NumberFormatException e) {
                    part = 0;
                }
            }
            order = order * 10_000 + Math.min(part, 9_999);
        }
        return order;
    }

    @Override
    public byte[] processClass(PluginDescriptionFile pdf, String path, byte[] clazz) {
        return clazz;
    }

    @Override
    public Material toLegacy(Material material) {
        if (material == null || material.isLegacy()) {
            return material;
        }
        Material legacy = Material.getMaterial(Material.LEGACY_PREFIX + material.name());
        return legacy != null ? legacy : material;
    }

    @Override
    public Material fromLegacy(Material material) {
        if (material == null || !material.isLegacy()) {
            return material;
        }
        Material modern = Material.getMaterial(material.name().substring(Material.LEGACY_PREFIX.length()));
        return modern != null ? modern : Material.AIR;
    }

    @Override
    public Material fromLegacy(MaterialData material) {
        return fromLegacy(material.getItemType());
    }

    @Override
    public Material fromLegacy(MaterialData material, boolean itemPriority) {
        return fromLegacy(material.getItemType());
    }

    @Override
    public @Nullable Material getMaterial(String material, int version) {
        return Material.getMaterial(material.toUpperCase(Locale.ROOT));
    }

    @Override
    public String get(Class<?> aClass, String value) {
        return value;
    }

    @Override
    public <B extends Keyed> @Nullable B get(RegistryKey<B> registry, NamespacedKey key) {
        return RegistryAccess.registryAccess().getRegistry(registry).get(key);
    }

    // Items in their JSON and saved forms, through the Rust item code.

    @Override
    public JsonObject serializeItemAsJson(ItemStack itemStack) {
        if (itemStack.isEmpty()) {
            throw new IllegalArgumentException("Cannot serialize empty ItemStack");
        }
        String json = ItemOps.toJson(itemStack);
        if (json == null) {
            throw new IllegalStateException("Could not serialize " + itemStack);
        }
        return JsonParser.parseString(json).getAsJsonObject();
    }

    @Override
    public ItemStack deserializeItemFromJson(JsonObject data) {
        ItemStack stack = ItemOps.fromJson(data.toString());
        if (stack == null) {
            throw new IllegalArgumentException("Invalid item JSON " + data);
        }
        return stack;
    }

    @Override
    public ItemStack modifyItemStack(ItemStack stack, String arguments) {
        // Like Paper, the component argument patches the stack in place.
        ItemStack changed = ItemOps.modify(stack, arguments);
        if (changed == null) {
            Logger.getLogger("Magnetite").warning("Could not parse item arguments " + arguments);
            return stack;
        }
        if (stack instanceof MagnetiteItemStack own
                && changed instanceof MagnetiteItemStack fresh) {
            own.adopt(fresh);
        } else {
            stack.setItemMeta(changed.getItemMeta());
        }
        return stack;
    }

    @Override
    public ItemStack deserializeStack(Map<String, Object> args) {
        Object id = args.get("id");
        if (!(id instanceof String key) || key.isEmpty() || key.equals("minecraft:air")) {
            return ItemStack.empty();
        }
        int count = args.get("count") instanceof Number n ? n.intValue() : 1;
        Wire.Writer w = new Wire.Writer().i32(7).text(key).i32(count);
        Map<?, ?> components = args.get("components") instanceof Map<?, ?> m ? m : Map.of();
        w.i32(components.size());
        for (Map.Entry<?, ?> e : components.entrySet()) {
            w.text(String.valueOf(e.getKey())).text(String.valueOf(e.getValue()));
        }
        HostCall.Result r = HostCall.call(HostCall.ITEM,
                0, w.toBytes());
        ItemStack stack = r.ok()
                ? ItemCodec.decode(r.reader().bytes()) : null;
        if (stack == null) {
            throw new IllegalArgumentException("Could not deserialize item " + args);
        }
        return stack;
    }

    @Override
    public ItemStack deserializeItemHover(HoverEvent.ShowItem item) {
        Map<String, Object> args = new LinkedHashMap<>();
        args.put("id", item.item().asString());
        args.put("count", item.count());
        Map<String, String> components = new LinkedHashMap<>();
        for (Map.Entry<Key, DataComponentValue> e
                : item.dataComponents().entrySet()) {
            if (e.getValue() instanceof DataComponentValue.TagSerializable tag) {
                components.put(e.getKey().asString(), tag.asBinaryTag().string());
            }
        }
        args.put("components", components);
        return deserializeStack(args);
    }

    @Override
    public BlockData fromLegacy(Material material, byte data) {
        return fromLegacy(new MaterialData(material, data)).createBlockData();
    }

    @Override
    public PotionType.InternalPotionData getInternalPotionData(NamespacedKey key) {
        HostCall.Result r = HostCall.call(HostCall.ITEM,
                0, new Wire.Writer().i32(8).text(key.toString()).toBytes());
        List<PotionEffect> effects = new ArrayList<>();
        boolean upgradeable = false;
        boolean extendable = false;
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                NamespacedKey effect = NamespacedKey.fromString(in.text());
                int amplifier = in.i32();
                int duration = in.i32();
                PotionEffectType type = effect == null ? null : Registry.EFFECT.get(effect);
                if (type != null) {
                    effects.add(new PotionEffect(type, duration, amplifier));
                }
            }
            upgradeable = in.i32() != 0;
            extendable = in.i32() != 0;
        }
        return new PotionData(List.copyOf(effects), upgradeable, extendable);
    }

    /** The facts of a vanilla potion type, like CraftPotionType. */
    private record PotionData(List<PotionEffect> effects, boolean upgradeable,
            boolean extendable) implements PotionType.InternalPotionData {

        @Override
        public @Nullable PotionEffectType getEffectType() {
            return effects.isEmpty() ? null : effects.get(0).getType();
        }

        @Override
        public List<PotionEffect> getPotionEffects() {
            return effects;
        }

        @Override
        public boolean isInstant() {
            for (PotionEffect e : effects) {
                if (e.getType().isInstant()) {
                    return true;
                }
            }
            return false;
        }

        @Override
        public boolean isUpgradeable() {
            return upgradeable;
        }

        @Override
        public boolean isExtendable() {
            return extendable;
        }

        @Override
        public int getMaxLevel() {
            return upgradeable ? 2 : 1;
        }
    }

    // Advancements plugins load, kept in the bukkit data pack when persisted.

    @Override
    public @Nullable Advancement loadAdvancement(Key key,
            String advancement, boolean persist) {
        List<Advancement> loaded = loadAdvancements(Map.of(key, advancement),
                persist);
        return loaded.isEmpty() ? null : loaded.get(0);
    }

    @Override
    public List<Advancement> loadAdvancements(
            Map<Key, String> advancements, boolean persist) {
        Wire.Writer w = new Wire.Writer().i32(3).i32(persist ? 1 : 0)
                .i32(advancements.size());
        for (Map.Entry<Key, String> e : advancements.entrySet()) {
            w.text(e.getKey().asString()).text(e.getValue());
        }
        HostCall.Result r = HostCall.call(
                HostCall.SERVER, 0, w.toBytes());
        List<Advancement> out = new ArrayList<>();
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            Advancement a = key == null ? null : Bukkit.getAdvancement(key);
            if (a != null) {
                out.add(a);
            }
        }
        return out;
    }

    @Override
    public byte[] serializeEntity(Entity entity,
            EntitySerializationFlag... serializationFlags) {
        return EntityBytes.serialize(entity, serializationFlags, getDataVersion());
    }

    @Override
    public Entity deserializeEntity(byte[] data, World world, boolean preserveUUID,
            boolean preservePassengers) {
        return EntityBytes.deserialize(data, world, preserveUUID, preservePassengers);
    }

    @Override
    public boolean removeAdvancement(NamespacedKey key) {
        HostCall.Result r = HostCall.call(HostCall.SERVER,
                0, new Wire.Writer().i32(4).text(key.toString()).toBytes());
        return r.ok() && r.reader().i32() != 0;
    }
}
