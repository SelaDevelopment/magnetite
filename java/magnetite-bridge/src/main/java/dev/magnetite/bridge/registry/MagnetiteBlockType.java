package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.base.AbstractBlockType;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Collection;
import java.util.Set;
import java.util.function.Consumer;
import net.kyori.adventure.key.Key;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.block.BlockType;
import org.bukkit.block.data.BlockData;
import org.bukkit.inventory.ItemType;
import org.jspecify.annotations.Nullable;

/** Block registry entry, with air, solidity and block facts from Rust and name rule fallback. */
@SuppressWarnings({"deprecation", "removal", "unchecked"})
final class MagnetiteBlockType extends AbstractBlockType implements BlockType.Typed<BlockData> {

    private static final Set<String> AIR = Set.of("air", "cave_air", "void_air");
    private static final Set<String> NOT_SOLID_PARTS = Set.of("water", "lava", "fire", "torch", "sign", "button",
            "pressure_plate", "rail", "carpet", "flower", "sapling", "grass", "fern", "vine", "mushroom", "lever",
            "tripwire", "redstone_wire", "banner", "light", "kelp", "seagrass", "dead_bush", "crop", "wheat",
            "carrots", "potatoes", "beetroots", "sugar_cane", "cobweb", "snow", "lichen", "roots", "dripleaf");

    private final NamespacedKey key;
    private final Class<? extends BlockData> dataClass;

    MagnetiteBlockType(NamespacedKey key) {
        this.key = key;
        Class<?> declared = ApiConstants.typeArgument(BlockType.class, KeyedProxy.enumName(key));
        this.dataClass = declared != null && BlockData.class.isAssignableFrom(declared)
                ? declared.asSubclass(BlockData.class) : BlockData.class;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean is(TypedKey<BlockType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(Key type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(TagKey<BlockType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public String translationKey() {
        return "block." + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public String getTranslationKey() {
        return translationKey();
    }

    @Override
    public Typed<BlockData> typed() {
        return this;
    }

    @Override
    public <B extends BlockData> Typed<B> typed(Class<B> blockDataType) {
        return (Typed<B>) (Typed<?>) this;
    }

    @Override
    public Class<BlockData> getBlockDataClass() {
        return (Class<BlockData>) dataClass;
    }

    @Override
    public BlockData createBlockData() {
        return dev.magnetite.bridge.world.StateBlockData.ofMaterial(asMaterial());
    }

    @Override
    public BlockData createBlockData(Consumer<? super BlockData> consumer) {
        BlockData data = createBlockData();
        consumer.accept(data);
        return data;
    }

    @Override
    public BlockData createBlockData(String data) {
        return dev.magnetite.bridge.world.StateBlockData.parse(asMaterial(), data);
    }

    @Override
    public Collection<BlockData> createBlockDataStates() {
        return dev.magnetite.bridge.world.StateBlockData.allStates(asMaterial());
    }

    @Override
    public Material asMaterial() {
        Material material = Material.getMaterial(KeyedProxy.enumName(key));
        if (material == null) {
            throw new IllegalStateException("No material for block " + key);
        }
        return material;
    }

    @Override
    public boolean hasItemType() {
        return Registry.ITEM.get(key) != null;
    }

    @Override
    public ItemType getItemType() {
        ItemType item = Registry.ITEM.get(key);
        if (item == null) {
            throw new IllegalStateException(key + " has no item");
        }
        return item;
    }

    @Override
    public boolean isAir() {
        int flags = GameData.get().blockFlags(key);
        return flags >= 0 ? (flags & GameData.AIR) != 0 : AIR.contains(key.getKey());
    }

    @Override
    public boolean isSolid() {
        int flags = GameData.get().blockFlags(key);
        if (flags >= 0) {
            return (flags & GameData.SOLID) != 0;
        }
        if (isAir()) {
            return false;
        }
        for (String part : NOT_SOLID_PARTS) {
            if (key.getKey().contains(part)) {
                return false;
            }
        }
        return true;
    }

    // Facts of the block from Rust, null on a table without them.
    private dev.magnetite.bridge.world.LevelCalls.@Nullable Facts facts() {
        return dev.magnetite.bridge.world.LevelCalls.facts(key);
    }

    private boolean fact(int bit, boolean fallback) {
        dev.magnetite.bridge.world.LevelCalls.Facts f = facts();
        return f != null ? f.has(bit) : fallback;
    }

    @Override
    public boolean hasCollision() {
        return fact(dev.magnetite.bridge.world.LevelCalls.COLLISION, isSolid());
    }

    // Like Paper, a block occludes when its default state conducts redstone like a full block.
    @Override
    public boolean isOccluding() {
        return fact(dev.magnetite.bridge.world.LevelCalls.OCCLUDING,
                isSolid() && !key.getKey().contains("glass") && !key.getKey().contains("leaves"));
    }

    @Override
    public boolean hasGravity() {
        String path = key.getKey();
        return fact(dev.magnetite.bridge.world.LevelCalls.GRAVITY, path.equals("sand") || path.equals("red_sand")
                || path.equals("gravel") || path.endsWith("concrete_powder") || path.endsWith("anvil")
                || path.equals("dragon_egg") || path.equals("suspicious_sand") || path.equals("suspicious_gravel"));
    }

    @Override
    public boolean isFlammable() {
        return fact(dev.magnetite.bridge.world.LevelCalls.FLAMMABLE, false);
    }

    @Override
    public boolean isBurnable() {
        return fact(dev.magnetite.bridge.world.LevelCalls.BURNABLE, false);
    }

    @Override
    public boolean isInteractable() {
        return fact(dev.magnetite.bridge.world.LevelCalls.INTERACTABLE, false);
    }

    @Override
    public float getHardness() {
        dev.magnetite.bridge.world.LevelCalls.Facts f = facts();
        return f != null ? f.hardness() : 0;
    }

    @Override
    public float getBlastResistance() {
        dev.magnetite.bridge.world.LevelCalls.Facts f = facts();
        return f != null ? f.resistance() : 0;
    }

    @Override
    public float getSlipperiness() {
        dev.magnetite.bridge.world.LevelCalls.Facts f = facts();
        return f != null ? f.friction() : 0.6f;
    }

    // The note block instrument by its vanilla name.
    @Override
    public org.bukkit.Instrument getInstrument() {
        dev.magnetite.bridge.world.LevelCalls.Facts f = facts();
        return switch (f == null ? "harp" : f.instrument()) {
            case "basedrum" -> org.bukkit.Instrument.BASS_DRUM;
            case "snare" -> org.bukkit.Instrument.SNARE_DRUM;
            case "hat" -> org.bukkit.Instrument.STICKS;
            case "bass" -> org.bukkit.Instrument.BASS_GUITAR;
            case "flute" -> org.bukkit.Instrument.FLUTE;
            case "bell" -> org.bukkit.Instrument.BELL;
            case "guitar" -> org.bukkit.Instrument.GUITAR;
            case "chime" -> org.bukkit.Instrument.CHIME;
            case "xylophone" -> org.bukkit.Instrument.XYLOPHONE;
            case "iron_xylophone" -> org.bukkit.Instrument.IRON_XYLOPHONE;
            case "cow_bell" -> org.bukkit.Instrument.COW_BELL;
            case "didgeridoo" -> org.bukkit.Instrument.DIDGERIDOO;
            case "bit" -> org.bukkit.Instrument.BIT;
            case "banjo" -> org.bukkit.Instrument.BANJO;
            case "pling" -> org.bukkit.Instrument.PLING;
            case "zombie" -> org.bukkit.Instrument.ZOMBIE;
            case "skeleton" -> org.bukkit.Instrument.SKELETON;
            case "creeper" -> org.bukkit.Instrument.CREEPER;
            case "dragon" -> org.bukkit.Instrument.DRAGON;
            case "wither_skeleton" -> org.bukkit.Instrument.WITHER_SKELETON;
            case "piglin" -> org.bukkit.Instrument.PIGLIN;
            case "custom_head" -> org.bukkit.Instrument.CUSTOM_HEAD;
            case "trumpet" -> org.bukkit.Instrument.TRUMPET;
            case "trumpet_exposed" -> org.bukkit.Instrument.TRUMPET_EXPOSED;
            case "trumpet_oxidized" -> org.bukkit.Instrument.TRUMPET_OXIDIZED;
            case "trumpet_weathered" -> org.bukkit.Instrument.TRUMPET_WEATHERED;
            default -> org.bukkit.Instrument.PIANO;
        };
    }

    @Override
    public boolean isEnabledByFeature(World world) {
        return true;
    }

    @Override
    public boolean equals(Object obj) {
        return obj == this;
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    @Override
    public String toString() {
        return "BlockType[" + key + "]";
    }
}
