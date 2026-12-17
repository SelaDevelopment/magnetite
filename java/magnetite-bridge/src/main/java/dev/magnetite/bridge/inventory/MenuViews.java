package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.PluginMerchant;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Predicate;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Nameable;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.Block;
import org.bukkit.block.DoubleChest;
import org.bukkit.block.banner.PatternType;
import org.bukkit.block.data.type.Chest;
import org.bukkit.craftbukkit.inventory.view.CraftAnvilView;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.enchantments.EnchantmentOffer;
import org.bukkit.entity.Entity;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.Mob;
import org.bukkit.entity.Player;
import org.bukkit.entity.Villager;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.AnvilInventory;
import org.bukkit.inventory.BeaconInventory;
import org.bukkit.inventory.BrewerInventory;
import org.bukkit.inventory.CartographyInventory;
import org.bukkit.inventory.CrafterInventory;
import org.bukkit.inventory.CraftingInventory;
import org.bukkit.inventory.DoubleChestInventory;
import org.bukkit.inventory.EnchantingInventory;
import org.bukkit.inventory.FurnaceInventory;
import org.bukkit.inventory.GrindstoneInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.JukeboxInventory;
import org.bukkit.inventory.LecternInventory;
import org.bukkit.inventory.LoomInventory;
import org.bukkit.inventory.MenuType;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.MerchantInventory;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.inventory.Recipe;
import org.bukkit.inventory.SmithingInventory;
import org.bukkit.inventory.StonecutterInventory;
import org.bukkit.inventory.StonecuttingRecipe;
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
import org.bukkit.inventory.meta.BookMeta;
import org.bukkit.inventory.view.StonecutterView;
import org.bukkit.potion.PotionEffectType;
import org.jspecify.annotations.Nullable;

/** Typed views of player menus. */
@SuppressWarnings({"deprecation", "removal"})
public final class MenuViews {

    static final int OP_OPEN = 0;
    static final int OP_STATION = 3;
    static final int OP_MERCHANT = 4;
    static final int OP_OPEN_BLOCK = 6;
    static final int OP_SLOT = 7;
    static final int OP_FIELD = 8;
    static final int OP_OFFERS = 9;
    static final int OP_EXPECT = 10;
    static final int OP_RUN = 11;
    static final int OP_RESEND = 12;
    static final int OP_OPEN_ENTITY = 14;

    static final int F_REPAIR_ITEM_COUNT = 1;
    static final int F_REPAIR_COST = 2;
    static final int F_MAX_REPAIR_COST = 3;
    static final int F_BYPASS_LEVELS = 4;
    static final int F_PRIMARY = 5;
    static final int F_SECONDARY = 6;
    static final int F_DATA = 7;
    static final int F_CRAFTER_SLOT = 8;
    static final int F_SEED = 9;
    static final int F_OFFERS = 10;
    static final int F_PAGE = 11;

    /** Menu code of the trading menu. */
    public static final int MERCHANT_CODE = 126;
    static final int CRAFTING_CODE = 113;
    static final int BEACON_CODE = 117;
    static final int CRAFTER_CODE = 124;
    private static final int MOUNT_CODE = 200;
    private static final double NEAR_ENTITY = 6;

    /** The menu of a container block with its items. */
    public static final int BLOCK_ITEMS = 1;
    /** The menu of a block that has a state but not these items. */
    public static final int BLOCK_STATE = 2;
    /** The menu of an entity whose id is x. */
    public static final int ENTITY = 3;
    /** The ender chest of the player opened from a block. */
    public static final int ENDER_CHEST = 4;
    /** The menu of a block without a state. */
    public static final int STATION = 5;

    // True once a plugin opened an anvil whose result it works out.
    private static volatile boolean ownResults;

    private MenuViews() {
    }

    /** Tells whether a plugin runs anvils whose result it works out. */
    public static boolean ownResults() {
        return ownResults;
    }

    /** How a built view reaches the client. */
    enum Route {
        /** A menu Rust already opened. */
        OPEN,
        /** A plugin menu record whose items Java holds. */
        RECORD,
        /** A work station at a place. */
        STATION,
        /** The menu of a block in the world. */
        BLOCK,
        /** The menu of a vehicle or mount. */
        ENTITY,
        /** A trading menu. */
        MERCHANT,
        /** A menu whose slots and rules a plugin keeps. */
        RUN
    }

    /** The open menu of a player as Rust published it. */
    public record State(int window, int token, int code, String title, int blockMode, int x, int y, int z,
            int merchant, int[] data, int[] ints, String[] strs) {

        int datum(int i, int fallback) {
            return i < data.length ? data[i] : fallback;
        }

        int value(int i, int fallback) {
            return i < ints.length ? ints[i] : fallback;
        }

        String text(int i) {
            return i < strs.length ? strs[i] : "";
        }
    }

    /** Reads the open menu of a player. */
    public static @Nullable State state(int player) {
        if (!HostCall.available()) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.MENU_VIEW, 0, new Wire.Writer().i32(player).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        int window = in.i32();
        int token = in.i32();
        int code = in.i32();
        String title = in.text();
        int mode = in.i32();
        int x = 0;
        int y = 0;
        int z = 0;
        if (mode != 0) {
            x = in.i32();
            y = in.i32();
            z = in.i32();
        }
        int merchant = in.i32();
        int[] data = ints(in);
        int[] ints = ints(in);
        int n = Math.max(0, in.i32());
        String[] strs = new String[n];
        for (int i = 0; i < n; i++) {
            strs[i] = in.text();
        }
        return new State(window, token, code, title, mode, x, y, z, merchant, data, ints, strs);
    }

    /** Returns whether a player looks into an ender chest block. */
    static boolean showsEnderChest(int player) {
        State s = state(player);
        return s != null && s.window() != 0 && s.blockMode() == ENDER_CHEST;
    }

    /** Returns the players that have the own menu of a container open. */
    static List<HumanEntity> viewersOf(MenuPlace place) {
        List<HumanEntity> out = new ArrayList<>();
        if (!HostCall.available()) {
            return out;
        }
        List<int[]> blocks = place.entity() < 0 ? BlockInventories.parts(place) : List.of();
        for (Player p : Bukkit.getOnlinePlayers()) {
            boolean here = place.entity() >= 0
                    || p.getWorld() instanceof MagnetiteWorld w && w.rustId() == place.world();
            State s = here ? state(p.getEntityId()) : null;
            if (s == null || s.window() == 0) {
                continue;
            }
            boolean shows = switch (s.blockMode()) {
                case ENTITY -> s.x() == place.entity();
                case BLOCK_ITEMS, BLOCK_STATE -> blocks.stream()
                        .anyMatch(b -> b[0] == s.x() && b[1] == s.y() && b[2] == s.z());
                default -> false;
            };
            if (shows) {
                out.add(p);
            }
        }
        return out;
    }

    private static int[] ints(Wire.Reader in) {
        int n = Math.max(0, in.i32());
        int[] out = new int[n];
        for (int i = 0; i < n; i++) {
            out[i] = in.i32();
        }
        return out;
    }

    /** Inventory type of a menu code. */
    public static InventoryType typeOf(int code) {
        return switch (code) {
            case 0 -> InventoryType.CRAFTING;
            case 100 -> InventoryType.DISPENSER;
            case 101 -> InventoryType.HOPPER;
            case 102 -> InventoryType.SHULKER_BOX;
            case 110 -> InventoryType.FURNACE;
            case 111 -> InventoryType.BLAST_FURNACE;
            case 112 -> InventoryType.SMOKER;
            case 113 -> InventoryType.WORKBENCH;
            case 114 -> InventoryType.ANVIL;
            case 115 -> InventoryType.ENCHANTING;
            case 116 -> InventoryType.BREWING;
            case 117 -> InventoryType.BEACON;
            case 118 -> InventoryType.GRINDSTONE;
            case 119 -> InventoryType.LOOM;
            case 120 -> InventoryType.CARTOGRAPHY;
            case 121 -> InventoryType.SMITHING;
            case 122 -> InventoryType.STONECUTTER;
            case 123 -> InventoryType.LECTERN;
            case 124 -> InventoryType.CRAFTER;
            case MERCHANT_CODE -> InventoryType.MERCHANT;
            default -> InventoryType.CHEST;
        };
    }

    /** Slots of the own container of a menu code. */
    public static int sizeOf(int code) {
        return switch (code) {
            case 1, 2, 3, 4, 5, 6 -> code * 9;
            case 100 -> 9;
            case 101 -> 5;
            case 102, 125, 200 -> 27;
            case 110, 111, 112, 114, 118, 120, MERCHANT_CODE -> 3;
            case 113, 124 -> 10;
            case 115, 122 -> 2;
            case 116 -> 5;
            case 117, 123 -> 1;
            case 119, 121 -> 4;
            default -> 0;
        };
    }

    /** Registry name of the menu type of a code. */
    static @Nullable String menuName(int code) {
        return switch (code) {
            case 1, 2, 3, 4, 5, 6 -> "generic_9x" + code;
            case 100 -> "generic_3x3";
            case 101 -> "hopper";
            case 102 -> "shulker_box";
            case 110 -> "furnace";
            case 111 -> "blast_furnace";
            case 112 -> "smoker";
            case 113 -> "crafting";
            case 114 -> "anvil";
            case 115 -> "enchantment";
            case 116 -> "brewing_stand";
            case 117 -> "beacon";
            case 118 -> "grindstone";
            case 119 -> "loom";
            case 120 -> "cartography_table";
            case 121 -> "smithing";
            case 122 -> "stonecutter";
            case 123 -> "lectern";
            case 124 -> "crafter_3x3";
            case 125 -> "jukebox";
            case MERCHANT_CODE -> "merchant";
            default -> null;
        };
    }

    /** The code of a menu type a plugin can run itself. */
    public static int codeOf(String name) {
        for (int code = 1; code < MERCHANT_CODE; code++) {
            if (name.equals(menuName(code))) {
                return code;
            }
        }
        return 0;
    }

    /** Registry name of the menu type of a code. */
    public static @Nullable String menuNameOf(int code) {
        return menuName(code);
    }

    /** Reads the slots of the inventory of a player. */
    public static byte @Nullable [][] carriedBy(int player) {
        return new ContainerMirror(player, Abi.CONTAINER_PLAYER).read();
    }

    /** The plain inventory behind a narrowed menu inventory. */
    public static Inventory base(Inventory inv) {
        return MobInventories.plain(TypedInventories.base(inv));
    }

    static @Nullable MenuType menuType(int code) {
        String name = menuName(code);
        return name == null ? null : Registry.MENU.get(NamespacedKey.minecraft(name));
    }

    /** The narrow inventory interface of a menu code. */
    static Class<? extends Inventory> inventoryClass(int code) {
        return switch (code) {
            case 110, 111, 112 -> FurnaceInventory.class;
            case 113 -> CraftingInventory.class;
            case 114 -> AnvilInventory.class;
            case 115 -> EnchantingInventory.class;
            case 116 -> BrewerInventory.class;
            case 117 -> BeaconInventory.class;
            case 118 -> GrindstoneInventory.class;
            case 119 -> LoomInventory.class;
            case 120 -> CartographyInventory.class;
            case 121 -> SmithingInventory.class;
            case 122 -> StonecutterInventory.class;
            case 123 -> LecternInventory.class;
            case 124 -> CrafterInventory.class;
            case 125 -> JukeboxInventory.class;
            case MERCHANT_CODE -> MerchantInventory.class;
            default -> Inventory.class;
        };
    }

    /** Where a built view opens and how. */
    public static final class Plan {
        Route route = Route.OPEN;
        int stationCode;
        @Nullable Location location;
        boolean reach;
        boolean single;
        boolean ownTitle;
        int entity;
        @Nullable Merchant merchant;
        @Nullable Predicate<? super HumanEntity> validator;
        @Nullable MenuBacking backing;

        Plan() {
        }
    }

    /** Slots of a menu Rust holds. */
    static final class MenuSlots implements SlotStore.Mirror {

        private @Nullable Linked view;
        private @Nullable MenuPlace place;

        void view(Linked view) {
            this.view = view;
        }

        /** Makes every player at the menu of a block a viewer. */
        void sharedBy(Block block) {
            if (block.getWorld() instanceof MagnetiteWorld w) {
                place = MenuPlace.block(w.rustId(), block.getX(), block.getY(), block.getZ(), false);
            }
        }

        @Override
        public @Nullable MenuPlace place() {
            return place;
        }

        @Override
        public List<HumanEntity> watchers() {
            Linked v = view;
            return place != null || v == null || v.live() == null ? List.of() : List.of(v.getPlayer());
        }

        @Override
        public byte @Nullable [][] read() {
            Linked v = view;
            if (v == null || !(v.getPlayer() instanceof MagnetitePlayer p) || v.live() == null) {
                return null;
            }
            return new ContainerMirror(p.id(), Abi.CONTAINER_MENU).read();
        }

        @Override
        public void write(int slot, byte[] item) {
            Linked v = view;
            if (v != null) {
                v.send(OP_SLOT, new Wire.Writer().i32(slot).bytes(item));
            }
        }
    }

    /** A view whose typed values come from the open Rust menu. */
    public static class Linked extends MagnetiteInventoryView {

        final int code;
        final Plan plan;
        // Field writes made before the menu opened.
        private final Map<Integer, byte[]> drafts = new LinkedHashMap<>();
        private volatile boolean adopt;
        private volatile boolean refused;

        Linked(HumanEntity player, Inventory top, Component title, int code, Plan plan) {
            super(player, top, player.getInventory(), title, menuType(code));
            this.code = code;
            this.plan = plan;
        }

        /** Returns the menu code of this view. */
        public int code() {
            return code;
        }

        /** Records that a listener stopped the open of this view. */
        public void refuse() {
            refused = true;
        }

        /** Tells whether a listener stopped the open of this view. */
        public boolean refused() {
            return refused;
        }

        /** Makes this view take the next menu Rust opens without a token. */
        public void adoptNext() {
            adopt = true;
        }

        @Override
        public boolean binds(State state) {
            if (window == 0 && adopt && state.window() != 0 && state.token() == 0 && state.code() == code) {
                adopt = false;
                bind(state.window());
                return true;
            }
            return super.binds(state);
        }

        /** The open menu record when this view shows it. */
        @Nullable State live() {
            if (!(getPlayer() instanceof MagnetitePlayer p) || !p.isOnline()) {
                return null;
            }
            State s = state(p.id());
            return s != null && binds(s) ? s : null;
        }

        /** Tells whether this view was handed to Rust. */
        boolean sent() {
            return window != 0 || queued >= 0;
        }

        void send(int op, Wire.Writer body) {
            if (!sent() || !(getPlayer() instanceof MagnetitePlayer p) || !p.isOnline()) {
                return;
            }
            int target = window != 0 ? window : -token;
            Native.playerMenu(p.id(), op, new Wire.Writer().i32(target).raw(body.toBytes()).toBytes());
        }

        /** Sets a typed field now when open. */
        void field(int key, int field, Wire.Writer values) {
            byte[] body = new Wire.Writer().i32(field).raw(values.toBytes()).toBytes();
            synchronized (drafts) {
                drafts.put(key, body);
            }
            send(OP_FIELD, new Wire.Writer().raw(body));
        }

        /** Sends what was set before the menu opened. */
        void replay() {
            List<byte[]> list;
            synchronized (drafts) {
                list = new ArrayList<>(drafts.values());
            }
            for (byte[] body : list) {
                send(OP_FIELD, new Wire.Writer().raw(body));
            }
        }

        /** Returns what keeps the menu when a plugin runs it. */
        public @Nullable MenuBacking backing() {
            return plan.backing;
        }

        /** Returns the slots of the window. */
        public byte @Nullable [][] window() {
            if (!(getPlayer() instanceof MagnetitePlayer p) || live() == null) {
                return null;
            }
            return new ContainerMirror(p.id(), Abi.CONTAINER_MENU).read();
        }

        /** Shows the window of a menu a plugin runs. */
        public void openRun(int id, String titleJson, boolean keep, byte[][] slots) {
            if (!(getPlayer() instanceof MagnetitePlayer p)) {
                return;
            }
            bind(0);
            Wire.Writer w = new Wire.Writer().i32(id).i32(keep ? 1 : 0).i32(code).text(titleJson).i32(slots.length);
            for (byte[] slot : slots) {
                w.bytes(slot);
            }
            handOver(p, OP_RUN, w);
        }

        /** Sets one slot of the window. */
        public void setSlot(int slot, byte[] item) {
            send(OP_SLOT, new Wire.Writer().i32(slot).bytes(item));
        }

        /** Sets one number the window shows. */
        public void setData(int index, int value) {
            send(OP_FIELD, new Wire.Writer().i32(F_DATA).i32(index).i32(value));
        }

        /** Sends the window to the client again. */
        public void resend() {
            send(OP_RESEND, new Wire.Writer());
        }

        /** Returns the validator a builder gave. */
        public @Nullable Predicate<? super HumanEntity> validator() {
            return plan.validator;
        }

        /** Tells whether the menu stays open for its validator. */
        public boolean stillValid() {
            Predicate<? super HumanEntity> v = plan.validator;
            if (v == null) {
                return true;
            }
            try {
                return v.test(getPlayer());
            } catch (RuntimeException e) {
                return false;
            }
        }

        /** Tells whether a builder made this view. */
        public boolean built() {
            return plan.route != Route.OPEN;
        }

        /** Opens this view for its player. */
        public void openFor(MagnetitePlayer p) {
            bind(0);
            queued = -1;
            switch (plan.route) {
                case RECORD -> {
                    if (base(getTopInventory()) instanceof MenuTop inv && p.openPluginView(this, inv, code)) {
                        replay();
                    }
                }
                case STATION -> {
                    Location at = plan.location == null ? p.getLocation() : plan.location;
                    Wire.Writer w = new Wire.Writer().i32(plan.stationCode).text(titleJson())
                            .i32(at.getBlockX()).i32(at.getBlockY()).i32(at.getBlockZ()).i32(plan.reach ? 1 : 0);
                    handOver(p, OP_STATION, w);
                }
                case BLOCK -> {
                    Location at = Objects.requireNonNull(plan.location);
                    Wire.Writer w = new Wire.Writer().i32(at.getBlockX()).i32(at.getBlockY()).i32(at.getBlockZ())
                            .i32(plan.reach ? 1 : 0).i32(plan.single ? 1 : 0).text(plan.ownTitle ? "" : titleJson());
                    handOver(p, OP_OPEN_BLOCK, w);
                }
                case ENTITY -> handOver(p, OP_OPEN_ENTITY, new Wire.Writer().i32(plan.entity)
                        .text(plan.ownTitle ? "" : titleJson()));
                case MERCHANT -> {
                    Merchant m = Objects.requireNonNull(plan.merchant);
                    handOver(p, OP_MERCHANT, merchantRecord(Text.toJson(title()), m));
                    if (m instanceof PluginMerchant pm) {
                        pm.trader(p);
                    }
                }
                case RUN -> Objects.requireNonNull(plan.backing).open();
                case OPEN -> throw new IllegalStateException("This view is already open");
            }
        }

        private String titleJson() {
            return Text.toJson(title());
        }

        // Queues the open op after the token.
        private void handOver(MagnetitePlayer p, int op, Wire.Writer record) {
            long tick = Bukkit.getCurrentTick();
            queuedAt(tick);
            p.expectView(this);
            Native.playerMenu(p.id(), OP_EXPECT, new Wire.Writer().i32(token).toBytes());
            Native.playerMenu(p.id(), op, record.toBytes());
            Inventory top = unwrap(getTopInventory());
            if (plan.route == Route.STATION) {
                for (int i = 0; i < top.getSize(); i++) {
                    ItemStack s = top.getItem(i);
                    if (s != null && !s.getType().isAir()) {
                        send(OP_SLOT, new Wire.Writer().i32(i).bytes(ItemCodec.encode(s)));
                    }
                }
            }
            replay();
        }

        /** Asks Rust to resend the offers of the trading menu. */
        void sendOffers(Merchant m) {
            send(OP_OFFERS, offers(new Wire.Writer(), m));
        }
    }

    // The merchant open record.
    static Wire.Writer merchantRecord(String titleJson, Merchant merchant) {
        return offers(new Wire.Writer().text(titleJson), merchant);
    }

    // Level, experience and offers of a merchant.
    static Wire.Writer offers(Wire.Writer w, Merchant merchant) {
        int level = merchant instanceof Villager v ? v.getVillagerLevel() : 1;
        int xp = merchant instanceof Villager v ? v.getVillagerExperience() : 0;
        w.i32(level).i32(xp);
        List<MerchantRecipe> recipes = merchant.getRecipes();
        w.i32(recipes.size());
        for (MerchantRecipe r : recipes) {
            List<ItemStack> in = r.getIngredients();
            w.bytes(ItemCodec.encode(in.isEmpty() ? null : in.get(0)));
            w.bytes(ItemCodec.encode(in.size() < 2 ? null : in.get(1)));
            w.bytes(ItemCodec.encode(r.getResult()));
            w.i32(r.getUses()).i32(r.getMaxUses()).i32(r.getVillagerExperience()).i32(r.getSpecialPrice())
                    .i32(r.getDemand());
            w.i64(Double.doubleToLongBits(r.getPriceMultiplier()));
        }
        return w;
    }

    /** The plain inventory behind a narrowed one. */
    static Inventory unwrap(Inventory inv) {
        return TypedInventories.base(inv);
    }

    // Typed views

    /** Anvil view. */
    public static class Anvil extends Linked implements AnvilView {
        private @Nullable String rename;
        private int itemCount;
        private int cost;
        private int max = 40;
        private boolean bypass;

        /** Creates the view. */
        protected Anvil(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 114, plan);
        }

        @Override
        public AnvilInventory getTopInventory() {
            return (AnvilInventory) super.getTopInventory();
        }

        @Override
        public @Nullable String getRenameText() {
            State s = live();
            return s == null ? rename : s.value(0, 0) != 0 ? s.text(0) : null;
        }

        @Override
        public int getRepairItemCountCost() {
            State s = live();
            return s == null ? itemCount : s.value(1, 0);
        }

        @Override
        public int getRepairCost() {
            State s = live();
            return s == null ? cost : s.value(2, 0);
        }

        @Override
        public int getMaximumRepairCost() {
            State s = live();
            return s == null ? max : s.value(3, 40);
        }

        @Override
        public void setRepairItemCountCost(int amount) {
            itemCount = amount;
            field(F_REPAIR_ITEM_COUNT, F_REPAIR_ITEM_COUNT, new Wire.Writer().i32(amount));
        }

        @Override
        public void setRepairCost(int cost) {
            this.cost = cost;
            field(F_REPAIR_COST, F_REPAIR_COST, new Wire.Writer().i32(cost));
        }

        @Override
        public void setMaximumRepairCost(int levels) {
            Preconditions.checkArgument(levels >= 0, "Maximum repair cost must be positive (or 0)");
            max = levels;
            field(F_MAX_REPAIR_COST, F_MAX_REPAIR_COST, new Wire.Writer().i32(levels));
        }

        @Override
        public boolean bypassesEnchantmentLevelRestriction() {
            State s = live();
            return s == null ? bypass : s.value(4, 0) != 0;
        }

        @Override
        public void bypassEnchantmentLevelRestriction(boolean bypassEnchantmentLevelRestriction) {
            bypass = bypassEnchantmentLevelRestriction;
            field(F_BYPASS_LEVELS, F_BYPASS_LEVELS, new Wire.Writer().i32(bypass ? 1 : 0));
        }
    }

    /** Beacon view. */
    public static final class Beacon extends Linked implements BeaconView {
        private static final Set<String> EFFECTS = Set.of("speed", "haste", "resistance", "jump_boost", "strength",
                "regeneration");
        private int primary;
        private int secondary;

        Beacon(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 117, plan);
        }

        @Override
        public BeaconInventory getTopInventory() {
            return (BeaconInventory) super.getTopInventory();
        }

        @Override
        public int getTier() {
            State s = live();
            return s == null ? 0 : s.value(0, 0);
        }

        @Override
        public @Nullable PotionEffectType getPrimaryEffect() {
            State s = live();
            return effect(s == null ? primary : s.value(1, 0));
        }

        @Override
        public @Nullable PotionEffectType getSecondaryEffect() {
            State s = live();
            return effect(s == null ? secondary : s.value(2, 0));
        }

        @Override
        public void setPrimaryEffect(@Nullable PotionEffectType effect) {
            primary = allowed(effect);
            field(F_PRIMARY, F_PRIMARY, new Wire.Writer().i32(primary));
        }

        @Override
        public void setSecondaryEffect(@Nullable PotionEffectType effect) {
            secondary = allowed(effect);
            field(F_SECONDARY, F_SECONDARY, new Wire.Writer().i32(secondary));
        }

        // A beacon only gives some effects.
        private static int allowed(@Nullable PotionEffectType effect) {
            return effect != null && EFFECTS.contains(effect.getKey().getKey()) ? effect.getId() : 0;
        }

        // Beacon menus send an effect as its id plus one.
        private static @Nullable PotionEffectType effect(int id) {
            if (id <= 0) {
                return null;
            }
            for (PotionEffectType t : Registry.EFFECT) {
                if (t.getId() == id) {
                    return t;
                }
            }
            return null;
        }
    }

    /** Brewing stand view. */
    public static final class Brewing extends Linked implements BrewingStandView {
        private final int[] data = {0, 0, 400};

        Brewing(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 116, plan);
        }

        private int datum(int i) {
            State s = live();
            return s == null ? data[i] : s.datum(i, data[i]);
        }

        private void datum(int i, int value) {
            data[i] = value;
            field(100 + i, F_DATA, new Wire.Writer().i32(i).i32(value));
        }

        @Override
        public BrewerInventory getTopInventory() {
            return (BrewerInventory) super.getTopInventory();
        }

        @Override
        public int getFuelLevel() {
            return datum(1);
        }

        @Override
        public int getBrewingTicks() {
            return datum(0);
        }

        @Override
        public void setFuelLevel(int level) {
            Preconditions.checkArgument(level > 0, "The given fuel level must be greater than 0");
            datum(1, level);
        }

        @Override
        public void setBrewingTicks(int ticks) {
            Preconditions.checkArgument(ticks > 0, "The given brewing ticks must be greater than 0");
            datum(0, ticks);
        }

        @Override
        public void setRecipeBrewTime(int recipeBrewTime) {
            Preconditions.checkArgument(recipeBrewTime > 0, "recipeBrewTime must be positive");
            datum(2, recipeBrewTime);
        }

        @Override
        public int getRecipeBrewTime() {
            return datum(2);
        }
    }

    /** Crafter view. */
    public static final class Crafter extends Linked implements CrafterView {
        private int disabled;

        Crafter(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 124, plan);
        }

        @Override
        public CrafterInventory getTopInventory() {
            return (CrafterInventory) super.getTopInventory();
        }

        @Override
        public boolean isSlotDisabled(int slot) {
            State s = live();
            int mask = s == null ? disabled : s.value(0, 0);
            return slot >= 0 && slot < 9 && (mask & 1 << slot) != 0;
        }

        @Override
        public boolean isPowered() {
            State s = live();
            return s != null && s.value(1, 0) != 0;
        }

        @Override
        public void setSlotDisabled(int slot, boolean disabled) {
            Preconditions.checkArgument(slot >= 0 && slot < 9, "Invalid slot index %s for Crafter", slot);
            this.disabled = disabled ? this.disabled | 1 << slot : this.disabled & ~(1 << slot);
            field(200 + slot, F_CRAFTER_SLOT, new Wire.Writer().i32(slot).i32(disabled ? 1 : 0));
        }

        @Override
        public int convertSlot(int rawSlot) {
            if (rawSlot == 45) {
                return 9;
            }
            return rawSlot >= 36 ? rawSlot - 36 : rawSlot;
        }

        @Override
        public @Nullable Inventory getInventory(int rawSlot) {
            if (rawSlot < 0) {
                return null;
            }
            return rawSlot < getTopInventory().getSize() - 1 || rawSlot == 45 ? getTopInventory() : getBottomInventory();
        }
    }

    /** Enchanting table view. */
    public static final class Enchanting extends Linked implements EnchantmentView {
        private int seed;
        private final @Nullable EnchantmentOffer[] offers = new EnchantmentOffer[3];

        Enchanting(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 115, plan);
        }

        @Override
        public EnchantingInventory getTopInventory() {
            return (EnchantingInventory) super.getTopInventory();
        }

        @Override
        public int getEnchantmentSeed() {
            State s = live();
            return s == null ? seed : s.value(0, 0);
        }

        @Override
        public void setEnchantmentSeed(int seed) {
            this.seed = seed;
            field(F_SEED, F_SEED, new Wire.Writer().i32(seed));
        }

        @Override
        public @Nullable EnchantmentOffer[] getOffers() {
            State s = live();
            if (s == null) {
                return offers.clone();
            }
            EnchantmentOffer[] out = new EnchantmentOffer[3];
            for (int i = 0; i < 3; i++) {
                String key = s.text(i);
                Enchantment e = key.isEmpty() ? null : Registry.ENCHANTMENT.get(Objects.requireNonNull(NamespacedKey.fromString(key)));
                out[i] = e == null ? null : new EnchantmentOffer(e, s.value(2 + i * 3, 0), s.value(3 + i * 3, 0));
            }
            return out;
        }

        @Override
        public void setOffers(@Nullable EnchantmentOffer[] offers) {
            Preconditions.checkArgument(offers.length == 3, "There must be 3 offers given");
            Wire.Writer w = new Wire.Writer();
            for (int i = 0; i < 3; i++) {
                EnchantmentOffer o = offers[i];
                this.offers[i] = o;
                if (o == null) {
                    w.text("").i32(-1).i32(0);
                } else {
                    w.text(o.getEnchantment().getKey().toString()).i32(o.getEnchantmentLevel()).i32(o.getCost());
                }
            }
            field(F_OFFERS, F_OFFERS, w);
        }
    }

    /** Furnace view. */
    public static final class Furnace extends Linked implements FurnaceView {
        private final int[] data = new int[4];

        Furnace(HumanEntity player, Inventory top, Component title, int code, Plan plan) {
            super(player, top, title, code, plan);
        }

        private int datum(int i) {
            State s = live();
            return s == null ? data[i] : s.datum(i, data[i]);
        }

        private void datum(int i, int value) {
            data[i] = value;
            field(100 + i, F_DATA, new Wire.Writer().i32(i).i32(value));
        }

        @Override
        public FurnaceInventory getTopInventory() {
            return (FurnaceInventory) super.getTopInventory();
        }

        @Override
        public float getCookTime() {
            int progress = datum(2);
            int total = datum(3);
            return total != 0 && progress != 0 ? Math.clamp(progress / (float) total, 0f, 1f) : 0f;
        }

        @Override
        public float getBurnTime() {
            int duration = datum(1);
            if (duration == 0) {
                duration = 200;
            }
            return Math.clamp(datum(0) / (float) duration, 0f, 1f);
        }

        @Override
        public boolean isBurning() {
            return datum(0) > 0;
        }

        @Override
        public void setCookTime(int cookProgress, int cookDuration) {
            datum(2, cookProgress);
            datum(3, cookDuration);
        }

        @Override
        public void setBurnTime(int burnProgress, int burnDuration) {
            datum(0, burnProgress);
            datum(1, burnDuration);
        }
    }

    /** Jukebox menu view. */
    public static final class Jukebox extends Linked implements JukeboxView {

        Jukebox(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 125, plan);
        }

        @Override
        public JukeboxInventory getTopInventory() {
            return (JukeboxInventory) super.getTopInventory();
        }
    }

    /** Lectern view. */
    public static final class Lectern extends Linked implements LecternView {
        private int page;

        Lectern(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 123, plan);
        }

        @Override
        public LecternInventory getTopInventory() {
            return (LecternInventory) super.getTopInventory();
        }

        @Override
        public int getPage() {
            State s = live();
            return s == null ? page : s.value(0, 0);
        }

        @Override
        public void setPage(int page) {
            Preconditions.checkArgument(page >= 0, "The minimum page is 0");
            ItemStack book = getTopInventory().getItem(0);
            int pages = book != null && book.getItemMeta() instanceof BookMeta meta ? meta.getPageCount() : 0;
            this.page = Math.max(0, Math.min(page, pages - 1));
            field(F_PAGE, F_PAGE, new Wire.Writer().i32(this.page));
        }
    }

    /** Loom view. */
    public static final class Loom extends Linked implements LoomView {

        Loom(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 119, plan);
        }

        @Override
        public LoomInventory getTopInventory() {
            return (LoomInventory) super.getTopInventory();
        }

        @Override
        public List<PatternType> getSelectablePatterns() {
            State s = live();
            List<PatternType> out = new ArrayList<>();
            if (s != null) {
                for (String key : s.strs()) {
                    NamespacedKey k = NamespacedKey.fromString(key);
                    PatternType t = k == null ? null : Registry.BANNER_PATTERN.get(k);
                    if (t != null) {
                        out.add(t);
                    }
                }
            }
            return out;
        }

        @Override
        public int getSelectedPatternIndex() {
            State s = live();
            return s == null ? 0 : s.value(0, 0);
        }
    }

    /** Trading view. */
    public static final class Trading extends Linked implements MerchantView {
        private final @Nullable Merchant merchant;

        Trading(HumanEntity player, Inventory top, Component title, @Nullable Merchant merchant, Plan plan) {
            super(player, top, title, MERCHANT_CODE, plan);
            this.merchant = merchant;
        }

        @Override
        public MerchantInventory getTopInventory() {
            return (MerchantInventory) super.getTopInventory();
        }

        @Override
        public Merchant getMerchant() {
            if (merchant != null) {
                return merchant;
            }
            State s = live();
            if (s != null && s.merchant() != 0) {
                for (Entity e : getPlayer().getWorld().getEntities()) {
                    if (e.getEntityId() == s.merchant() && e instanceof Merchant m) {
                        return m;
                    }
                }
            }
            throw new IllegalStateException("The merchant of this trading menu is gone");
        }

        /** Index of the selected trade. */
        int selected() {
            State s = live();
            return s == null ? 0 : s.value(0, 0);
        }

        @Override
        public void updateRecipes() {
            if (live() == null) {
                return;
            }
            sendOffers(getMerchant());
        }
    }

    /** Stonecutter view. */
    public static final class Stonecutter extends Linked implements StonecutterView {

        Stonecutter(HumanEntity player, Inventory top, Component title, Plan plan) {
            super(player, top, title, 122, plan);
        }

        @Override
        public StonecutterInventory getTopInventory() {
            return (StonecutterInventory) super.getTopInventory();
        }

        @Override
        public int getSelectedRecipeIndex() {
            State s = live();
            return s == null ? 0 : s.value(0, 0);
        }

        @Override
        public List<StonecuttingRecipe> getRecipes() {
            State s = live();
            List<StonecuttingRecipe> out = new ArrayList<>();
            if (s != null) {
                for (String key : s.strs()) {
                    NamespacedKey k = NamespacedKey.fromString(key);
                    Recipe r = k == null ? null : Bukkit.getRecipe(k);
                    if (r instanceof StonecuttingRecipe sr) {
                        out.add(sr);
                    }
                }
            }
            return out;
        }

        @Override
        public int getRecipeAmount() {
            State s = live();
            return s == null ? 0 : s.strs().length;
        }
    }

    /** Builds the typed view of a menu code over a top inventory. */
    static Linked typed(HumanEntity player, int code, Inventory plain, @Nullable InventoryHolder holder, Component title,
            @Nullable Merchant merchant, Plan plan) {
        return typed(player, code, plain, holder, title, merchant, plan, new TypedInventories.Ref());
    }

    static Linked typed(HumanEntity player, int code, Inventory plain, @Nullable InventoryHolder holder,
            Component title, @Nullable Merchant merchant, Plan plan, TypedInventories.Ref ref) {
        Inventory top = TypedInventories.narrow(plain, inventoryClass(code), holder, ref);
        Linked view = switch (code) {
            case 110, 111, 112 -> new Furnace(player, top, title, code, plan);
            case 114 -> new CraftAnvilView(player, top, title, plan);
            case 115 -> new Enchanting(player, top, title, plan);
            case 116 -> new Brewing(player, top, title, plan);
            case 117 -> new Beacon(player, top, title, plan);
            case 119 -> new Loom(player, top, title, plan);
            case 122 -> new Stonecutter(player, top, title, plan);
            case 123 -> new Lectern(player, top, title, plan);
            case 124 -> new Crafter(player, top, title, plan);
            case 125 -> new Jukebox(player, top, title, plan);
            case MERCHANT_CODE -> new Trading(player, top, title, merchant, plan);
            default -> new Linked(player, top, title, code, plan);
        };
        ref.view = view;
        return view;
    }

    /** Builds the view of a menu whose slots and rules a plugin keeps. */
    public static Linked run(MagnetitePlayer p, int code, Component title, MenuBacking backing) {
        Plan plan = new Plan();
        plan.route = Route.RUN;
        plan.backing = backing;
        ownResults |= backing.ownsResult();
        SlotStore.Mirror slots = new SlotStore.Mirror() {
            @Override
            public byte @Nullable [][] read() {
                return backing.read();
            }

            @Override
            public void write(int slot, byte[] item) {
                backing.write(slot, item);
            }
        };
        return typed(p, code, menuSlots(code, slots), null, title, null, plan);
    }

    /** A store of menu slots kept elsewhere. */
    static MagnetiteInventory menuSlots(int code, SlotStore.Mirror slots) {
        return new MagnetiteInventory((InventoryHolder) null, typeOf(code), new SlotStore(sizeOf(code), slots));
    }

    /** A store of the slots of a menu at a block. */
    static MagnetiteInventory menuSlots(int code, SlotStore.Mirror slots, Block block) {
        return new MagnetiteInventory(block, typeOf(code), new SlotStore(sizeOf(code), slots));
    }

    /** Builds the view of the own menu of a container close to a player. Null when it has none there. */
    public static @Nullable Linked placed(MagnetitePlayer p, Inventory inventory) {
        Inventory plain = base(inventory);
        MenuPlace place = plain instanceof MagnetiteInventory inv ? inv.place() : null;
        if (place == null) {
            return null;
        }
        Plan plan = new Plan();
        Location at = p.getLocation();
        InventoryHolder holder = plain.getHolder();
        int code;
        if (place.entity() >= 0) {
            if (!(holder instanceof Entity entity) || entity.getWorld() != p.getWorld()
                    || entity.getLocation().distanceSquared(at) > NEAR_ENTITY * NEAR_ENTITY) {
                return null;
            }
            plan.route = Route.ENTITY;
            plan.entity = place.entity();
            code = holder instanceof Mob ? MOUNT_CODE : PluginMenu.windowCode(plain.getType(), plain.getSize());
        } else {
            if (!(p.getWorld() instanceof MagnetiteWorld world) || world.rustId() != place.world()
                    || Math.abs((place.x() >> 4) - (at.getBlockX() >> 4)) > 1
                    || Math.abs((place.z() >> 4) - (at.getBlockZ() >> 4)) > 1
                    || hasNoMenu(plain.getType())) {
                return null;
            }
            plan.route = Route.BLOCK;
            plan.location = new Location(world, place.x(), place.y(), place.z());
            plan.single = place.half();
            code = PluginMenu.windowCode(plain.getType(), plain.getSize());
        }
        plan.ownTitle = true;
        return typed(p, code, plain, holder, titleOf(plain, holder), null, plan);
    }

    /** Returns the title the window of a container gets. */
    static Component titleOf(Inventory inventory, @Nullable InventoryHolder holder) {
        if (holder instanceof DoubleChest chest) {
            Component left = nameOf(chest.getLeftSide());
            Component right = left != null ? left : nameOf(chest.getRightSide());
            return right != null ? right : Component.translatable("container.chestDouble");
        }
        Component name = nameOf(holder);
        if (name != null) {
            return name;
        }
        return holder instanceof Entity entity ? entity.name() : inventory.getType().defaultTitle();
    }

    private static @Nullable Component nameOf(@Nullable InventoryHolder holder) {
        return holder instanceof Nameable named ? named.customName() : null;
    }

    /** Tells whether the menu of an open event gets a typed view. */
    public static boolean viewable(int code, int mode) {
        return menuName(code) != null || mode == ENTITY;
    }

    private static @Nullable InventoryHolder stateOf(Block block) {
        return block.getState() instanceof InventoryHolder h ? h : null;
    }

    // The items of a container block as a menu of this code shows them.
    private static @Nullable Inventory itemsOf(MagnetiteWorld world, Block block, int code) {
        Inventory all = BlockInventories.of(world, block.getX(), block.getY(), block.getZ(), stateOf(block));
        if (all instanceof DoubleChestInventory && sizeOf(code) < all.getSize()
                && block.getBlockData() instanceof Chest chest) {
            return BlockInventories.half(block, chest.getType() == Chest.Type.LEFT);
        }
        return all;
    }

    /** The crafting grid in the inventory of a player. */
    private record Grid(ContainerMirror slots, HumanEntity owner) implements SlotStore.Mirror {

        @Override
        public byte @Nullable [][] read() {
            return slots.read();
        }

        @Override
        public void write(int slot, byte[] item) {
            slots.write(slot, item);
        }

        @Override
        public List<HumanEntity> watchers() {
            return List.of(owner);
        }
    }

    /** Builds the view of the inventory of a player with its crafting grid. */
    public static InventoryView own(MagnetitePlayer p) {
        SlotStore store = new SlotStore(5, new Grid(new ContainerMirror(p.id(), Abi.CONTAINER_GRID), p));
        Inventory grid = TypedInventories.narrow(new MagnetiteInventory(p, InventoryType.CRAFTING, store),
                CraftingInventory.class, p, new TypedInventories.Ref());
        return new MagnetiteInventoryView(p, grid, p.getInventory(), Component.translatable("container.crafting"));
    }

    /** Builds a view of a menu Rust holds. */
    public static Linked world(MagnetitePlayer p, int code, Component title, byte @Nullable [][] own,
            @Nullable State state) {
        Plan plan = new Plan();
        TypedInventories.Ref ref = new TypedInventories.Ref();
        Inventory plain = null;
        InventoryHolder holder = null;
        Block block = null;
        int mode = state == null ? 0 : state.blockMode();
        switch (mode) {
            case BLOCK_ITEMS -> {
                block = p.getWorld().getBlockAt(state.x(), state.y(), state.z());
                // The menu of a crafter has a result slot that the block lacks.
                plain = p.getWorld() instanceof MagnetiteWorld w && code != CRAFTER_CODE ? itemsOf(w, block, code) : null;
                holder = plain == null ? stateOf(block) : plain.getHolder();
            }
            case BLOCK_STATE -> {
                block = p.getWorld().getBlockAt(state.x(), state.y(), state.z());
                holder = stateOf(block);
            }
            case ENTITY -> {
                holder = MagnetiteMob.byId(state.x()) instanceof InventoryHolder h ? h : null;
                // The slots of a villager are not its trading menu.
                plain = holder == null || code == MERCHANT_CODE ? null : holder.getInventory();
            }
            case ENDER_CHEST -> plain = p.enderChestAt(p.getWorld().getBlockAt(state.x(), state.y(), state.z()));
            case STATION -> {
                block = p.getWorld().getBlockAt(state.x(), state.y(), state.z());
                holder = code == CRAFTING_CODE ? p : new StationHolder(block, ref);
            }
            default -> {
            }
        }
        MenuSlots slots = new MenuSlots();
        if (plain == null) {
            if (code == CRAFTER_CODE && block != null) {
                slots.sharedBy(block);
            }
            SlotStore store = new SlotStore(sizeOf(code), slots);
            MagnetiteInventory inv = block != null ? new MagnetiteInventory(block, typeOf(code), store)
                    : new MagnetiteInventory(holder, typeOf(code), store);
            for (int i = 0; own != null && i < own.length && i < inv.getSize(); i++) {
                ItemStack s = ItemCodec.decode(own[i]);
                if (s != null) {
                    inv.setItem(i, s);
                }
            }
            plain = inv;
        }
        Linked view = typed(p, code, plain, holder, title, null, plan, ref);
        slots.view = view;
        return view;
    }

    // Containers without an own menu.
    private static boolean hasNoMenu(InventoryType type) {
        return switch (type) {
            case CHISELED_BOOKSHELF, SHELF, DECORATED_POT, JUKEBOX -> true;
            default -> false;
        };
    }
}
