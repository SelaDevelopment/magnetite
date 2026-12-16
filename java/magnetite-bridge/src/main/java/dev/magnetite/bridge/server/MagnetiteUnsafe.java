package dev.magnetite.bridge.server;

import com.google.common.base.Preconditions;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractUnsafeValues;
import dev.magnetite.bridge.entity.EntityBytes;
import dev.magnetite.bridge.inventory.HoverComponents;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.ItemOps;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import dev.magnetite.bridge.registry.OldNames;
import dev.magnetite.bridge.world.LegacyData;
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
import java.util.regex.Pattern;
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
import org.bukkit.attribute.Attribute;
import org.bukkit.block.data.BlockData;
import org.bukkit.configuration.ConfigurationSection;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.Entity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.material.MaterialData;
import org.bukkit.plugin.InvalidPluginException;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;
import org.jspecify.annotations.Nullable;

/** Unsafe values behind Bukkit getUnsafe. */
@SuppressWarnings({"deprecation", "removal"})
public class MagnetiteUnsafe extends AbstractUnsafeValues {

    private static final Pattern API_VERSION = Pattern.compile("\\d+\\.\\d+(\\.\\d+)?");

    /** World data version of the Minecraft release this build speaks. */
    public static final int DATA_VERSION = MinecraftVersion.DATA;

    /** Protocol version of the Minecraft release this build speaks. */
    public static final int PROTOCOL_VERSION = MinecraftVersion.PROTOCOL;

    // Far above the ids Rust hands out.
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
        if (apiVersion == null) {
            return false;
        }
        Preconditions.checkArgument(API_VERSION.matcher(apiVersion).matches(), "API version string should be of format "
                + "\"major.minor.patch\" or \"major.minor\", where \"major\", \"minor\" and \"patch\" are numbers. "
                + "For example \"1.18.2\" or \"1.13\", but found '%s'", apiVersion);
        return known(apiVersion);
    }

    @Override
    public void checkSupported(PluginDescriptionFile pdf) throws InvalidPluginException {
        String api = pdf.getAPIVersion();
        if (api != null && !known(api)) {
            throw new InvalidPluginException("Unsupported API version " + api);
        }
    }

    private static boolean known(String api) {
        return apiOrder(api) <= apiOrder(MagnetiteBuildInfo.MINECRAFT_VERSION);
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
        return LegacyData.legacyOf(material);
    }

    @Override
    public Material fromLegacy(Material material) {
        if (material == null || !material.isLegacy()) {
            return material;
        }
        return fromLegacy(new MaterialData(material));
    }

    @Override
    public Material fromLegacy(MaterialData material) {
        return fromLegacy(material, false);
    }

    @Override
    public Material fromLegacy(MaterialData material, boolean itemPriority) {
        return material.getItemType().isLegacy() ? LegacyData.modern(material, itemPriority) : material.getItemType();
    }

    @Override
    public @Nullable Material getMaterial(String material, int version) {
        Preconditions.checkArgument(version <= DATA_VERSION,
                "Newer version! Server downgrades are not supported!");
        String key = "minecraft:" + material.toLowerCase(Locale.ROOT);
        return Material.matchMaterial(OldNames.item(key, version));
    }

    @Override
    public String get(Class<?> type, String name) {
        return type == Enchantment.class ? OldNames.enchantment(name)
                : type == Attribute.class ? OldNames.attribute(name) : name;
    }

    @Override
    public <B extends Keyed> @Nullable B get(RegistryKey<B> registry, NamespacedKey key) {
        return RegistryAccess.registryAccess().getRegistry(registry).get(key);
    }

    // Items in their JSON and saved forms.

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
        // The component argument patches the stack in place.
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
        Map<?, ?> components = switch (args.get("components")) {
            case Map<?, ?> m -> m;
            case ConfigurationSection s -> s.getValues(false);
            case null, default -> Map.of();
        };
        ItemStack stack = ItemOps.fromSaved(key, count, components);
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
            String text = HoverComponents.text(e.getValue());
            if (text != null) {
                boolean removed = e.getValue() instanceof DataComponentValue.Removed;
                components.put((removed ? "!" : "") + e.getKey().asString(), text);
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
                    effects.add(new PotionEffect(type, duration, amplifier, false));
                }
            }
            upgradeable = in.i32() != 0;
            extendable = in.i32() != 0;
        }
        return new PotionData(List.copyOf(effects), upgradeable, extendable);
    }

    /** The facts of a vanilla potion type. */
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

    // Advancements plugins load.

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
