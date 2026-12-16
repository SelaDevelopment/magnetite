package dev.magnetite.bridge.inventory;

import com.destroystokyo.paper.inventory.meta.ArmorStandMeta;
import dev.magnetite.bridge.ShapeClass;
import dev.magnetite.bridge.entity.Authlib;
import dev.magnetite.bridge.entity.AuthlibProfiles;
import java.lang.reflect.InvocationHandler;
import java.util.List;
import org.bukkit.Material;
import org.bukkit.craftbukkit.inventory.CraftMetaItem;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.ArmorMeta;
import org.bukkit.inventory.meta.AxolotlBucketMeta;
import org.bukkit.inventory.meta.BannerMeta;
import org.bukkit.inventory.meta.BlockStateMeta;
import org.bukkit.inventory.meta.BookMeta;
import org.bukkit.inventory.meta.BundleMeta;
import org.bukkit.inventory.meta.ColorableArmorMeta;
import org.bukkit.inventory.meta.CompassMeta;
import org.bukkit.inventory.meta.CrossbowMeta;
import org.bukkit.inventory.meta.EnchantmentStorageMeta;
import org.bukkit.inventory.meta.FireworkEffectMeta;
import org.bukkit.inventory.meta.FireworkMeta;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.inventory.meta.KnowledgeBookMeta;
import org.bukkit.inventory.meta.LeatherArmorMeta;
import org.bukkit.inventory.meta.MapMeta;
import org.bukkit.inventory.meta.MusicInstrumentMeta;
import org.bukkit.inventory.meta.OminousBottleMeta;
import org.bukkit.inventory.meta.PotionMeta;
import org.bukkit.inventory.meta.ShieldMeta;
import org.bukkit.inventory.meta.SkullMeta;
import org.bukkit.inventory.meta.SpawnEggMeta;
import org.bukkit.inventory.meta.SuspiciousStewMeta;
import org.bukkit.inventory.meta.TropicalFishBucketMeta;
import org.jspecify.annotations.Nullable;

/** The kinds of item meta with the components only they show. */
enum MetaKind {
    UNSPECIFIC("", ItemMeta.class),
    ARMOR("Armor", ArmorMeta.class, "trim"),
    COLORABLE_ARMOR("ColorableArmor", ColorableArmorMeta.class, "trim", "dyed_color"),
    LEATHER_ARMOR("LeatherArmor", LeatherArmorMeta.class, "dyed_color"),
    ARMOR_STAND("ArmorStand", ArmorStandMeta.class, "entity_data"),
    AXOLOTL_BUCKET("AxolotlBucket", AxolotlBucketMeta.class, "axolotl/variant"),
    BANNER("Banner", BannerMeta.class, "banner_patterns"),
    SHIELD("Shield", BlockShieldMeta.class, "banner_patterns", "base_color"),
    TILE_ENTITY("BlockState", BlockStateMeta.class, "block_entity_data", "container", "container_loot", "lock",
            "bees", "pot_decorations", "sign_text_front", "sign_text_back", "waxed"),
    BOOK("Book", BookMeta.class, "writable_book_content"),
    BOOK_SIGNED("BookSigned", BookMeta.class, "written_book_content"),
    SKULL("Skull$Plain", SkullMeta.class, "profile", "note_block_sound"),
    MAP("Map", MapMeta.class, "map_id", "map_post_processing"),
    POTION("Potion", PotionMeta.class, "potion_contents"),
    SPAWN_EGG("SpawnEgg", SpawnEggMeta.class, "entity_data"),
    ENCHANTED("EnchantedBook", EnchantmentStorageMeta.class, "stored_enchantments"),
    FIREWORK("Firework", FireworkMeta.class, "fireworks"),
    FIREWORK_EFFECT("Charge", FireworkEffectMeta.class, "firework_explosion"),
    KNOWLEDGE_BOOK("KnowledgeBook", KnowledgeBookMeta.class, "recipes"),
    CROSSBOW("Crossbow", CrossbowMeta.class, "charged_projectiles"),
    SUSPICIOUS_STEW("SuspiciousStew", SuspiciousStewMeta.class, "suspicious_stew_effects"),
    TROPICAL_FISH_BUCKET("TropicalFishBucket", TropicalFishBucketMeta.class, "tropical_fish/pattern",
            "tropical_fish/base_color", "tropical_fish/pattern_color"),
    COMPASS("Compass", CompassMeta.class, "lodestone_tracker"),
    BUNDLE("Bundle", BundleMeta.class, "bundle_contents"),
    MUSIC_INSTRUMENT("MusicInstrument", MusicInstrumentMeta.class, "instrument"),
    OMINOUS_BOTTLE("OminousBottle", OminousBottleMeta.class, "ominous_bottle_amplifier"),
    ENTITY_TAG("EntityTag", ItemMeta.class, "entity_data");

    private final String className;
    private final Class<? extends ItemMeta> shape;
    private final List<String> components;
    private volatile @Nullable ShapeClass<CraftMetaItem> made;

    MetaKind(String name, Class<? extends ItemMeta> shape, String... components) {
        this.className = CraftMetaItem.class.getPackageName() + ".CraftMeta" + (name.isEmpty() ? "Item$Plain" : name);
        this.shape = shape;
        this.components = List.of(components);
    }

    /** Finds the kind of an item. */
    static MetaKind of(@Nullable Material material) {
        if (material == null || material.isLegacy() || material.isAir()) {
            return UNSPECIFIC;
        }
        switch (material) {
            case WRITTEN_BOOK -> {
                return BOOK_SIGNED;
            }
            case ITEM_FRAME, GLOW_ITEM_FRAME, PAINTING, COD_BUCKET, PUFFERFISH_BUCKET, SALMON_BUCKET,
                    SULFUR_CUBE_BUCKET, TADPOLE_BUCKET -> {
                return ENTITY_TAG;
            }
            default -> {
                ItemType type = material.asItemType();
                return type == null || material.isAir() ? UNSPECIFIC : of(type.getItemMetaClass());
            }
        }
    }

    /** Finds the kind of a meta interface. */
    static MetaKind of(Class<? extends ItemMeta> type) {
        if (type == ShieldMeta.class) {
            return SHIELD;
        }
        for (MetaKind kind : values()) {
            if (kind.shape == type) {
                return kind;
            }
        }
        return UNSPECIFIC;
    }

    /** Finds a kind by its saved name. */
    static @Nullable MetaKind named(@Nullable Object name) {
        for (MetaKind kind : values()) {
            if (kind.name().equals(name)) {
                return kind;
            }
        }
        return null;
    }

    /** Returns the meta interface. */
    Class<? extends ItemMeta> shape() {
        return shape;
    }

    /** Returns the components other kinds do not show. */
    List<String> components() {
        return components;
    }

    /** Tells whether a meta of this kind also fits items of another kind. */
    boolean fits(MetaKind other) {
        return this == UNSPECIFIC || this == other || shape != ItemMeta.class && shape.isAssignableFrom(other.shape);
    }

    /** Makes the meta object of a handler. */
    ItemMeta make(InvocationHandler handler) {
        // Skull meta is the class whose profile field plugins reflect on.
        if (this == SKULL && Authlib.present()) {
            return AuthlibProfiles.skullMeta(handler);
        }
        ShapeClass<CraftMetaItem> type = made;
        if (type == null) {
            synchronized (this) {
                type = made;
                if (type == null) {
                    type = ShapeClass.of(CraftMetaItem.class, className, shape);
                    made = type;
                }
            }
        }
        return type.make(handler);
    }
}
