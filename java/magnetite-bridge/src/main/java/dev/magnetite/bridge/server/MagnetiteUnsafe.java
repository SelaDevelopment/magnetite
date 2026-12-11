package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.base.AbstractUnsafeValues;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.material.MaterialData;
import org.bukkit.plugin.InvalidPluginException;
import org.bukkit.plugin.PluginDescriptionFile;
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
    public com.google.gson.JsonObject serializeItemAsJson(org.bukkit.inventory.ItemStack itemStack) {
        if (itemStack.isEmpty()) {
            throw new IllegalArgumentException("Cannot serialize empty ItemStack");
        }
        String json = dev.magnetite.bridge.inventory.ItemOps.toJson(itemStack);
        if (json == null) {
            throw new IllegalStateException("Could not serialize " + itemStack);
        }
        return com.google.gson.JsonParser.parseString(json).getAsJsonObject();
    }

    @Override
    public org.bukkit.inventory.ItemStack deserializeItemFromJson(com.google.gson.JsonObject data) {
        org.bukkit.inventory.ItemStack stack = dev.magnetite.bridge.inventory.ItemOps.fromJson(data.toString());
        if (stack == null) {
            throw new IllegalArgumentException("Invalid item JSON " + data);
        }
        return stack;
    }

    @Override
    public org.bukkit.inventory.ItemStack modifyItemStack(org.bukkit.inventory.ItemStack stack, String arguments) {
        // Like Paper, the component argument patches the stack in place.
        org.bukkit.inventory.ItemStack changed = dev.magnetite.bridge.inventory.ItemOps.modify(stack, arguments);
        if (changed == null) {
            java.util.logging.Logger.getLogger("Magnetite").warning("Could not parse item arguments " + arguments);
            return stack;
        }
        if (stack instanceof dev.magnetite.bridge.inventory.MagnetiteItemStack own
                && changed instanceof dev.magnetite.bridge.inventory.MagnetiteItemStack fresh) {
            own.adopt(fresh);
        } else {
            stack.setItemMeta(changed.getItemMeta());
        }
        return stack;
    }

    @Override
    public org.bukkit.inventory.ItemStack deserializeStack(java.util.Map<String, Object> args) {
        Object id = args.get("id");
        if (!(id instanceof String key) || key.isEmpty() || key.equals("minecraft:air")) {
            return org.bukkit.inventory.ItemStack.empty();
        }
        int count = args.get("count") instanceof Number n ? n.intValue() : 1;
        dev.magnetite.bridge.Wire.Writer w = new dev.magnetite.bridge.Wire.Writer().i32(7).text(key).i32(count);
        java.util.Map<?, ?> components = args.get("components") instanceof java.util.Map<?, ?> m ? m : java.util.Map.of();
        w.i32(components.size());
        for (java.util.Map.Entry<?, ?> e : components.entrySet()) {
            w.text(String.valueOf(e.getKey())).text(String.valueOf(e.getValue()));
        }
        dev.magnetite.bridge.HostCall.Result r = dev.magnetite.bridge.HostCall.call(dev.magnetite.bridge.HostCall.ITEM,
                0, w.toBytes());
        org.bukkit.inventory.ItemStack stack = r.ok()
                ? dev.magnetite.bridge.inventory.ItemCodec.decode(r.reader().bytes()) : null;
        if (stack == null) {
            throw new IllegalArgumentException("Could not deserialize item " + args);
        }
        return stack;
    }

    @Override
    public org.bukkit.inventory.ItemStack deserializeItemHover(net.kyori.adventure.text.event.HoverEvent.ShowItem item) {
        java.util.Map<String, Object> args = new java.util.LinkedHashMap<>();
        args.put("id", item.item().asString());
        args.put("count", item.count());
        java.util.Map<String, String> components = new java.util.LinkedHashMap<>();
        for (java.util.Map.Entry<net.kyori.adventure.key.Key, net.kyori.adventure.text.event.DataComponentValue> e
                : item.dataComponents().entrySet()) {
            if (e.getValue() instanceof net.kyori.adventure.text.event.DataComponentValue.TagSerializable tag) {
                components.put(e.getKey().asString(), tag.asBinaryTag().string());
            }
        }
        args.put("components", components);
        return deserializeStack(args);
    }

    @Override
    public org.bukkit.block.data.BlockData fromLegacy(Material material, byte data) {
        return fromLegacy(new MaterialData(material, data)).createBlockData();
    }

    @Override
    public org.bukkit.potion.PotionType.InternalPotionData getInternalPotionData(NamespacedKey key) {
        dev.magnetite.bridge.HostCall.Result r = dev.magnetite.bridge.HostCall.call(dev.magnetite.bridge.HostCall.ITEM,
                0, new dev.magnetite.bridge.Wire.Writer().i32(8).text(key.toString()).toBytes());
        java.util.List<org.bukkit.potion.PotionEffect> effects = new java.util.ArrayList<>();
        boolean upgradeable = false;
        boolean extendable = false;
        if (r.ok()) {
            dev.magnetite.bridge.Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                NamespacedKey effect = NamespacedKey.fromString(in.text());
                int amplifier = in.i32();
                int duration = in.i32();
                org.bukkit.potion.PotionEffectType type = effect == null ? null : org.bukkit.Registry.EFFECT.get(effect);
                if (type != null) {
                    effects.add(new org.bukkit.potion.PotionEffect(type, duration, amplifier));
                }
            }
            upgradeable = in.i32() != 0;
            extendable = in.i32() != 0;
        }
        return new PotionData(java.util.List.copyOf(effects), upgradeable, extendable);
    }

    /** The facts of a vanilla potion type, like CraftPotionType. */
    private record PotionData(java.util.List<org.bukkit.potion.PotionEffect> effects, boolean upgradeable,
            boolean extendable) implements org.bukkit.potion.PotionType.InternalPotionData {

        @Override
        public org.bukkit.potion.@Nullable PotionEffectType getEffectType() {
            return effects.isEmpty() ? null : effects.get(0).getType();
        }

        @Override
        public java.util.List<org.bukkit.potion.PotionEffect> getPotionEffects() {
            return effects;
        }

        @Override
        public boolean isInstant() {
            for (org.bukkit.potion.PotionEffect e : effects) {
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
    public org.bukkit.advancement.@Nullable Advancement loadAdvancement(net.kyori.adventure.key.Key key,
            String advancement, boolean persist) {
        java.util.List<org.bukkit.advancement.Advancement> loaded = loadAdvancements(java.util.Map.of(key, advancement),
                persist);
        return loaded.isEmpty() ? null : loaded.get(0);
    }

    @Override
    public java.util.List<org.bukkit.advancement.Advancement> loadAdvancements(
            java.util.Map<net.kyori.adventure.key.Key, String> advancements, boolean persist) {
        dev.magnetite.bridge.Wire.Writer w = new dev.magnetite.bridge.Wire.Writer().i32(3).i32(persist ? 1 : 0)
                .i32(advancements.size());
        for (java.util.Map.Entry<net.kyori.adventure.key.Key, String> e : advancements.entrySet()) {
            w.text(e.getKey().asString()).text(e.getValue());
        }
        dev.magnetite.bridge.HostCall.Result r = dev.magnetite.bridge.HostCall.call(
                dev.magnetite.bridge.HostCall.SERVER, 0, w.toBytes());
        java.util.List<org.bukkit.advancement.Advancement> out = new java.util.ArrayList<>();
        if (!r.ok()) {
            return out;
        }
        dev.magnetite.bridge.Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            org.bukkit.advancement.Advancement a = key == null ? null : org.bukkit.Bukkit.getAdvancement(key);
            if (a != null) {
                out.add(a);
            }
        }
        return out;
    }

    @Override
    public byte[] serializeEntity(org.bukkit.entity.Entity entity,
            io.papermc.paper.entity.EntitySerializationFlag... serializationFlags) {
        return dev.magnetite.bridge.entity.EntityBytes.serialize(entity, serializationFlags, getDataVersion());
    }

    @Override
    public org.bukkit.entity.Entity deserializeEntity(byte[] data, World world, boolean preserveUUID,
            boolean preservePassengers) {
        return dev.magnetite.bridge.entity.EntityBytes.deserialize(data, world, preserveUUID, preservePassengers);
    }

    @Override
    public boolean removeAdvancement(NamespacedKey key) {
        dev.magnetite.bridge.HostCall.Result r = dev.magnetite.bridge.HostCall.call(dev.magnetite.bridge.HostCall.SERVER,
                0, new dev.magnetite.bridge.Wire.Writer().i32(4).text(key.toString()).toBytes());
        return r.ok() && r.reader().i32() != 0;
    }
}
