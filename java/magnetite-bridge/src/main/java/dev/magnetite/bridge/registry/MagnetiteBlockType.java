package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.base.AbstractBlockType;
import dev.magnetite.bridge.world.LevelCalls;
import dev.magnetite.bridge.world.StateBlockData;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Collection;
import java.util.Set;
import java.util.function.Consumer;
import net.kyori.adventure.key.Key;
import org.bukkit.Instrument;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.block.BlockType;
import org.bukkit.block.data.BlockData;
import org.bukkit.inventory.ItemType;
import org.jspecify.annotations.Nullable;

/** Block registry entry. */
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
        LevelCalls.Facts f = facts();
        return f != null && !f.translationKey().isEmpty() ? f.translationKey()
                : "block." + key.getNamespace() + "." + key.getKey();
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
        return StateBlockData.ofMaterial(asMaterial());
    }

    @Override
    public BlockData createBlockData(Consumer<? super BlockData> consumer) {
        BlockData data = createBlockData();
        consumer.accept(data);
        return data;
    }

    @Override
    public BlockData createBlockData(String data) {
        return StateBlockData.parse(asMaterial(), data);
    }

    @Override
    public Collection<BlockData> createBlockDataStates() {
        return StateBlockData.allStates(asMaterial());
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
        return item() != null;
    }

    @Override
    public ItemType getItemType() {
        ItemType item = item();
        if (item == null) {
            throw new IllegalArgumentException("The block type " + key + " has no corresponding item type");
        }
        return item;
    }

    private @Nullable ItemType item() {
        if (key.getKey().equals("air")) {
            return Registry.ITEM.get(key);
        }
        LevelCalls.Facts f = facts();
        NamespacedKey name = f == null ? key : f.item();
        return name == null ? null : Registry.ITEM.get(name);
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

    // Facts of the block from Rust.
    private LevelCalls.@Nullable Facts facts() {
        return LevelCalls.facts(key);
    }

    private boolean fact(int bit, boolean fallback) {
        LevelCalls.Facts f = facts();
        return f != null ? f.has(bit) : fallback;
    }

    @Override
    public boolean hasCollision() {
        return fact(LevelCalls.COLLISION, isSolid());
    }

    // A block occludes when its default state conducts redstone like a full block.
    @Override
    public boolean isOccluding() {
        return fact(LevelCalls.OCCLUDING,
                isSolid() && !key.getKey().contains("glass") && !key.getKey().contains("leaves"));
    }

    @Override
    public boolean hasGravity() {
        String path = key.getKey();
        return fact(LevelCalls.GRAVITY, path.equals("sand") || path.equals("red_sand")
                || path.equals("gravel") || path.endsWith("concrete_powder") || path.endsWith("anvil")
                || path.equals("dragon_egg") || path.equals("suspicious_sand") || path.equals("suspicious_gravel"));
    }

    @Override
    public boolean isFlammable() {
        return fact(LevelCalls.FLAMMABLE, false);
    }

    @Override
    public boolean isBurnable() {
        return fact(LevelCalls.BURNABLE, false);
    }

    @Override
    public boolean isInteractable() {
        return fact(LevelCalls.INTERACTABLE, false);
    }

    @Override
    public float getHardness() {
        LevelCalls.Facts f = facts();
        return f != null ? f.hardness() : 0;
    }

    @Override
    public float getBlastResistance() {
        LevelCalls.Facts f = facts();
        return f != null ? f.resistance() : 0;
    }

    @Override
    public float getSlipperiness() {
        LevelCalls.Facts f = facts();
        return f != null ? f.friction() : 0.6f;
    }

    // The note block instrument by its vanilla name.
    @Override
    public Instrument getInstrument() {
        LevelCalls.Facts f = facts();
        return switch (f == null ? "harp" : f.instrument()) {
            case "basedrum" -> Instrument.BASS_DRUM;
            case "snare" -> Instrument.SNARE_DRUM;
            case "hat" -> Instrument.STICKS;
            case "bass" -> Instrument.BASS_GUITAR;
            case "flute" -> Instrument.FLUTE;
            case "bell" -> Instrument.BELL;
            case "guitar" -> Instrument.GUITAR;
            case "chime" -> Instrument.CHIME;
            case "xylophone" -> Instrument.XYLOPHONE;
            case "iron_xylophone" -> Instrument.IRON_XYLOPHONE;
            case "cow_bell" -> Instrument.COW_BELL;
            case "didgeridoo" -> Instrument.DIDGERIDOO;
            case "bit" -> Instrument.BIT;
            case "banjo" -> Instrument.BANJO;
            case "pling" -> Instrument.PLING;
            case "zombie" -> Instrument.ZOMBIE;
            case "skeleton" -> Instrument.SKELETON;
            case "creeper" -> Instrument.CREEPER;
            case "dragon" -> Instrument.DRAGON;
            case "wither_skeleton" -> Instrument.WITHER_SKELETON;
            case "piglin" -> Instrument.PIGLIN;
            case "custom_head" -> Instrument.CUSTOM_HEAD;
            case "trumpet" -> Instrument.TRUMPET;
            case "trumpet_exposed" -> Instrument.TRUMPET_EXPOSED;
            case "trumpet_oxidized" -> Instrument.TRUMPET_OXIDIZED;
            case "trumpet_weathered" -> Instrument.TRUMPET_WEATHERED;
            default -> Instrument.PIANO;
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
