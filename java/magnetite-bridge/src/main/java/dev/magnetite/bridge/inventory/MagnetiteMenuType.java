package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.PluginMerchant;
import dev.magnetite.bridge.registry.RegistryElements;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Set;
import java.util.function.Predicate;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import org.bukkit.FeatureFlag;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Nameable;
import org.bukkit.NamespacedKey;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.type.Chest;
import org.bukkit.entity.Entity;
import org.bukkit.entity.HumanEntity;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.MenuType;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.view.AnvilView;
import org.bukkit.inventory.view.BeaconView;
import org.bukkit.inventory.view.BrewingStandView;
import org.bukkit.inventory.view.CrafterView;
import org.bukkit.inventory.view.EnchantmentView;
import org.bukkit.inventory.view.FurnaceView;
import org.bukkit.inventory.view.JukeboxView;
import org.bukkit.inventory.view.LecternView;
import org.bukkit.inventory.view.LoomView;
import org.bukkit.inventory.view.MerchantView;
import org.bukkit.inventory.view.StonecutterView;
import org.bukkit.inventory.view.builder.InventoryViewBuilder;
import org.bukkit.inventory.view.builder.LocationInventoryViewBuilder;
import org.bukkit.inventory.view.builder.MerchantInventoryViewBuilder;
import org.jspecify.annotations.Nullable;

/** Menu type registry entry with its view builder, like CraftMenuType and CraftMenus. */
@SuppressWarnings({"rawtypes", "unchecked", "deprecation"})
public final class MagnetiteMenuType implements MenuType.Typed<InventoryView, InventoryViewBuilder<InventoryView>> {

    /** How the builder of a menu type finds its menu, like the Paper builder classes. */
    enum Kind {
        /** A plain menu, like CraftStandardInventoryViewBuilder. */
        STANDARD,
        /** The block entity at the location or a detached one, like CraftBlockEntityInventoryViewBuilder. */
        BLOCK_ENTITY,
        /** The double chest at the location or a plain menu, like CraftDoubleChestInventoryViewBuilder. */
        DOUBLE_CHEST,
        /** The menu a block gives at a place, like CraftAccessLocationInventoryViewBuilder. */
        ACCESS,
        /** A trading menu, like CraftMerchantInventoryViewBuilder. */
        MERCHANT
    }

    private final NamespacedKey key;
    private final int code;
    private final Kind kind;
    private final Class<? extends InventoryView> viewClass;
    private final String titleKey;
    private final int station;

    /** Creates the entry of a menu key. */
    public MagnetiteMenuType(NamespacedKey key) {
        this.key = key;
        String name = key.getKey();
        int found = 0;
        for (int c : new int[] {1, 2, 3, 4, 5, 6, 100, 101, 102, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120,
                121, 122, 123, 124, 125, MenuViews.MERCHANT_CODE}) {
            if (name.equals(MenuViews.menuName(c))) {
                found = c;
            }
        }
        this.code = found;
        this.kind = switch (found) {
            case 1, 2, 4, 5 -> Kind.STANDARD;
            case 6 -> Kind.DOUBLE_CHEST;
            case 113, 114, 115, 118, 119, 120, 121, 122 -> Kind.ACCESS;
            case MenuViews.MERCHANT_CODE -> Kind.MERCHANT;
            case 0 -> Kind.STANDARD;
            default -> Kind.BLOCK_ENTITY;
        };
        this.viewClass = switch (found) {
            case 110, 111, 112 -> FurnaceView.class;
            case 114 -> AnvilView.class;
            case 115 -> EnchantmentView.class;
            case 116 -> BrewingStandView.class;
            case 117 -> BeaconView.class;
            case 119 -> LoomView.class;
            case 122 -> StonecutterView.class;
            case 123 -> LecternView.class;
            case 124 -> CrafterView.class;
            case 125 -> JukeboxView.class;
            case MenuViews.MERCHANT_CODE -> MerchantView.class;
            default -> InventoryView.class;
        };
        this.titleKey = switch (found) {
            case 6 -> "container.chestDouble";
            case 100 -> "container.dispenser";
            case 101 -> "container.hopper";
            case 102 -> "container.shulkerBox";
            case 110 -> "container.furnace";
            case 111 -> "container.blast_furnace";
            case 112 -> "container.smoker";
            case 113 -> "container.crafting";
            case 114 -> "container.repair";
            case 115 -> "container.enchant";
            case 116 -> "container.brewing";
            case 117 -> "container.beacon";
            case 118 -> "container.grindstone_title";
            case 119 -> "container.loom";
            case 120 -> "container.cartography_table";
            case 121 -> "container.upgrade";
            case 122 -> "container.stonecutter";
            case 123 -> "container.lectern";
            case 124 -> "container.crafter";
            default -> "container.chest";
        };
        this.station = switch (found) {
            case 113 -> 200;
            case 114 -> 201;
            case 115 -> 202;
            case 118 -> 203;
            case 119 -> 204;
            case 120 -> 205;
            case 121 -> 206;
            case 122 -> 207;
            default -> 0;
        };
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean is(TypedKey<MenuType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(Key type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(TagKey<MenuType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public Set<FeatureFlag> requiredFeatures() {
        return Set.of();
    }

    @Override
    public InventoryView create(HumanEntity player, @Nullable String title) {
        return builder().title(title != null ? LegacyComponentSerializer.legacySection().deserialize(title) : null)
                .build(player);
    }

    @Override
    public InventoryView create(HumanEntity player, @Nullable Component title) {
        return builder().title(title).build(player);
    }

    @Override
    public InventoryViewBuilder<InventoryView> builder() {
        return switch (kind) {
            case STANDARD -> (InventoryViewBuilder) new Standard(this);
            case MERCHANT -> (InventoryViewBuilder) new Trading(this);
            default -> (InventoryViewBuilder) new AtLocation(this);
        };
    }

    @Override
    public MenuType.Typed<InventoryView, InventoryViewBuilder<InventoryView>> typed() {
        return typed(InventoryView.class);
    }

    @Override
    public <V extends InventoryView, B extends InventoryViewBuilder<V>> MenuType.Typed<V, B> typed(Class<V> viewClass) {
        if (viewClass.isAssignableFrom(this.viewClass)) {
            return (MenuType.Typed<V, B>) (MenuType.Typed) this;
        }
        throw new IllegalArgumentException("Cannot type InventoryView " + this + " to InventoryView type "
                + viewClass.getSimpleName());
    }

    @Override
    public Class<? extends InventoryView> getInventoryViewClass() {
        return viewClass;
    }

    @Override
    public String toString() {
        return key.toString();
    }

    /** Returns the menu code Rust uses for this menu type. */
    public int code() {
        return code;
    }

    // Builders

    /** Builder values shared by every menu type, like CraftAbstractInventoryViewBuilder. */
    abstract static class Base<B extends InventoryViewBuilder<InventoryView>> implements InventoryViewBuilder<InventoryView> {
        final MagnetiteMenuType type;
        boolean checkReachable;
        @Nullable Predicate<? super HumanEntity> validator;
        @Nullable Component title;

        Base(MagnetiteMenuType type) {
            this.type = type;
        }

        Base(Base<B> other) {
            this.type = other.type;
            this.checkReachable = other.checkReachable;
            this.validator = other.validator;
            this.title = other.title;
        }

        B self() {
            return (B) this;
        }

        @Override
        public B title(@Nullable Component title) {
            this.title = title;
            return self();
        }

        @Override
        public B validator(@Nullable Predicate<? super HumanEntity> validator) {
            this.validator = validator;
            return self();
        }

        Component titleOr(Component fallback) {
            return title != null ? title : fallback;
        }

        MenuViews.Plan plan(MenuViews.Route route) {
            MenuViews.Plan plan = new MenuViews.Plan();
            plan.route = route;
            plan.validator = validator;
            plan.reach = checkReachable;
            return plan;
        }

        static MagnetitePlayer player(@Nullable HumanEntity player) {
            Preconditions.checkArgument(player != null, "The given player must not be null");
            Preconditions.checkArgument(player instanceof MagnetitePlayer, "The given player must be a Magnetite player");
            return (MagnetitePlayer) player;
        }

        // A menu whose items Java holds, like a detached block entity or a plain container.
        InventoryView detached(MagnetitePlayer p, Component shown) {
            int code = type.code;
            InventoryType t = MenuViews.typeOf(code);
            int size = code >= 1 && code <= 6 ? code * 9 : code == 125 ? 27 : t.getDefaultSize();
            MagnetiteInventory inv = new MagnetiteInventory(null, t, size, shown);
            return MenuViews.typed(p, code, inv, null, shown, null, plan(MenuViews.Route.RECORD));
        }

        // A menu Rust holds, opened through the station, block or merchant op.
        InventoryView linked(MagnetitePlayer p, Component shown, MenuViews.Plan plan, @Nullable Merchant merchant,
                @Nullable Inventory blockItems, @Nullable InventoryHolder holder) {
            MenuViews.MenuSlots slots = new MenuViews.MenuSlots();
            Inventory plain = blockItems != null ? blockItems : MenuViews.menuSlots(type.code, slots);
            MenuViews.Linked view = MenuViews.typed(p, type.code, plain, holder, shown, merchant, plan);
            slots.view(view);
            return view;
        }
    }

    private static final class Standard extends Base<InventoryViewBuilder<InventoryView>> {

        Standard(MagnetiteMenuType type) {
            super(type);
        }

        private Standard(Standard other) {
            super(other);
        }

        @Override
        public InventoryViewBuilder<InventoryView> copy() {
            return new Standard(this);
        }

        @Override
        public InventoryView build(HumanEntity player) {
            MagnetitePlayer p = player(player);
            return detached(p, titleOr(Component.translatable("container.chest")));
        }
    }

    private static final class AtLocation extends Base<LocationInventoryViewBuilder<InventoryView>>
            implements LocationInventoryViewBuilder<InventoryView> {
        private @Nullable Location location;

        AtLocation(MagnetiteMenuType type) {
            super(type);
        }

        private AtLocation(AtLocation other) {
            super(other);
            this.location = other.location == null ? null : other.location.clone();
        }

        @Override
        public LocationInventoryViewBuilder<InventoryView> copy() {
            return new AtLocation(this);
        }

        @Override
        public LocationInventoryViewBuilder<InventoryView> title(@Nullable Component title) {
            return super.title(title);
        }

        @Override
        public LocationInventoryViewBuilder<InventoryView> validator(@Nullable Predicate<? super HumanEntity> validator) {
            return super.validator(validator);
        }

        @Override
        public LocationInventoryViewBuilder<InventoryView> checkReachable(boolean checkReachable) {
            this.checkReachable = checkReachable;
            return this;
        }

        @Override
        public LocationInventoryViewBuilder<InventoryView> location(Location location) {
            Preconditions.checkArgument(location != null, "The provided location must not be null");
            Preconditions.checkArgument(location.getWorld() != null, "The provided location must be associated with a world");
            this.location = location.clone();
            return this;
        }

        @Override
        public InventoryView build(HumanEntity player) {
            MagnetitePlayer p = player(player);
            Component fallback = Component.translatable(type.titleKey);
            if (type.kind == Kind.ACCESS) {
                MenuViews.Plan plan = plan(MenuViews.Route.STATION);
                plan.stationCode = type.station;
                // Without a location the menu works at the block the player stands in, like Paper.
                plan.location = location != null ? location.clone() : p.getLocation();
                return linked(p, titleOr(fallback), plan, null, null, null);
            }
            Block block = location != null && location.getWorld() == p.getWorld() ? location.getBlock() : null;
            if (type.kind == Kind.DOUBLE_CHEST) {
                if (block != null && block.getBlockData() instanceof Chest chest && chest.getType() != Chest.Type.SINGLE) {
                    MenuViews.Plan plan = plan(MenuViews.Route.BLOCK);
                    plan.location = block.getLocation();
                    return linked(p, titleOr(nameOr(block, fallback)), plan, null, null, holder(block));
                }
                return detached(p, titleOr(fallback));
            }
            if (block != null && matches(block)) {
                MenuViews.Plan plan = plan(MenuViews.Route.BLOCK);
                plan.location = block.getLocation();
                plan.single = true;
                InventoryHolder holder = holder(block);
                // Containers keep their items in the block, the lectern and beacon only in the menu.
                Inventory items = type.code == 117 || type.code == 123 ? null
                        : blockItems(p, block, holder);
                return linked(p, titleOr(nameOr(block, fallback)), plan, null, items, holder);
            }
            return detached(p, titleOr(fallback));
        }

        // True when the block at the location makes a menu of this type, like the type check of Paper.
        private boolean matches(Block block) {
            Material m = block.getType();
            boolean onJukebox = block.getRelative(BlockFace.DOWN).getType() == Material.JUKEBOX;
            return switch (type.code) {
                case 3 -> (m == Material.CHEST || m == Material.TRAPPED_CHEST) && !onJukebox || m == Material.BARREL;
                case 125 -> (m == Material.CHEST || m == Material.TRAPPED_CHEST) && onJukebox;
                case 100 -> m == Material.DISPENSER || m == Material.DROPPER;
                case 101 -> m == Material.HOPPER;
                case 102 -> m.name().endsWith("SHULKER_BOX");
                case 110 -> m == Material.FURNACE;
                case 111 -> m == Material.BLAST_FURNACE;
                case 112 -> m == Material.SMOKER;
                case 116 -> m == Material.BREWING_STAND;
                case 117 -> m == Material.BEACON;
                case 123 -> m == Material.LECTERN;
                case 124 -> m == Material.CRAFTER;
                default -> false;
            };
        }

        private static @Nullable InventoryHolder holder(Block block) {
            return block.getState() instanceof InventoryHolder h ? h : null;
        }

        private static Component nameOr(Block block, Component fallback) {
            return block.getState() instanceof Nameable n && n.customName() != null ? n.customName() : fallback;
        }

        private static @Nullable Inventory blockItems(MagnetitePlayer p, Block block,
                @Nullable InventoryHolder holder) {
            if (!(p.getWorld() instanceof MagnetiteWorld w)) {
                return null;
            }
            return BlockInventories.of(w.rustId(), block.getX(), block.getY(), block.getZ(), holder);
        }
    }

    private static final class Trading extends Base<MerchantInventoryViewBuilder<InventoryView>>
            implements MerchantInventoryViewBuilder<InventoryView> {
        private @Nullable Merchant merchant;

        Trading(MagnetiteMenuType type) {
            super(type);
        }

        private Trading(Trading other) {
            super(other);
            this.merchant = other.merchant;
        }

        @Override
        public MerchantInventoryViewBuilder<InventoryView> copy() {
            return new Trading(this);
        }

        @Override
        public MerchantInventoryViewBuilder<InventoryView> title(@Nullable Component title) {
            return super.title(title);
        }

        @Override
        public MerchantInventoryViewBuilder<InventoryView> validator(@Nullable Predicate<? super HumanEntity> validator) {
            return super.validator(validator);
        }

        @Override
        public MerchantInventoryViewBuilder<InventoryView> merchant(Merchant merchant) {
            this.merchant = merchant;
            return this;
        }

        @Override
        public MerchantInventoryViewBuilder<InventoryView> checkReachable(boolean checkReachable) {
            this.checkReachable = checkReachable;
            return this;
        }

        @Override
        public InventoryView build(HumanEntity player) {
            MagnetitePlayer p = player(player);
            Merchant m = merchant;
            if (m == null) {
                m = title == null ? new PluginMerchant(Component.empty()) : new PluginMerchant(title);
            }
            Component fallback;
            if (m instanceof Entity e) {
                fallback = e.customName() != null ? e.customName() : Component.translatable(e.getType().translationKey());
            } else if (m instanceof PluginMerchant pm) {
                fallback = pm.title();
            } else {
                throw new IllegalStateException("Provided merchant during MenuType creation can not find a default title! This is a bug!");
            }
            MenuViews.Plan plan = plan(MenuViews.Route.MERCHANT);
            plan.merchant = m;
            return linked(p, titleOr(fallback), plan, m, null, null);
        }
    }
}
