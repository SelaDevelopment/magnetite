package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.inventory.PrepareResultEvent;
import com.destroystokyo.paper.event.player.PlayerPickupExperienceEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.PluginMerchant;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.MenuBacking;
import dev.magnetite.bridge.inventory.MenuViews;
import dev.magnetite.bridge.world.MagnetiteBlock;
import dev.magnetite.bridge.world.Worlds;
import io.papermc.paper.event.player.PlayerArmSwingEvent;
import io.papermc.paper.event.player.PlayerPurchaseEvent;
import io.papermc.paper.event.player.PlayerTradeEvent;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.kyori.adventure.text.Component;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Statistic;
import org.bukkit.advancement.Advancement;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.enchantments.EnchantmentOffer;
import org.bukkit.entity.AbstractVillager;
import org.bukkit.entity.ArmorStand;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.ExperienceOrb;
import org.bukkit.entity.Fish;
import org.bukkit.entity.FishHook;
import org.bukkit.entity.Item;
import org.bukkit.entity.Player;
import org.bukkit.event.Event;
import org.bukkit.event.enchantment.EnchantItemEvent;
import org.bukkit.event.enchantment.PrepareItemEnchantEvent;
import org.bukkit.event.inventory.PrepareAnvilEvent;
import org.bukkit.event.inventory.PrepareGrindstoneEvent;
import org.bukkit.event.inventory.PrepareSmithingEvent;
import org.bukkit.event.player.PlayerAdvancementDoneEvent;
import org.bukkit.event.player.PlayerAnimationEvent;
import org.bukkit.event.player.PlayerArmorStandManipulateEvent;
import org.bukkit.event.player.PlayerBucketEmptyEvent;
import org.bukkit.event.player.PlayerBucketEntityEvent;
import org.bukkit.event.player.PlayerBucketEvent;
import org.bukkit.event.player.PlayerBucketFillEvent;
import org.bukkit.event.player.PlayerBucketFishEvent;
import org.bukkit.event.player.PlayerChangedMainHandEvent;
import org.bukkit.event.player.PlayerEditBookEvent;
import org.bukkit.event.player.PlayerExpChangeEvent;
import org.bukkit.event.player.PlayerExpCooldownChangeEvent;
import org.bukkit.event.player.PlayerFishEvent;
import org.bukkit.event.player.PlayerInteractAtEntityEvent;
import org.bukkit.event.player.PlayerInteractEntityEvent;
import org.bukkit.event.player.PlayerItemBreakEvent;
import org.bukkit.event.player.PlayerItemDamageEvent;
import org.bukkit.event.player.PlayerItemMendEvent;
import org.bukkit.event.player.PlayerLevelChangeEvent;
import org.bukkit.event.player.PlayerLocaleChangeEvent;
import org.bukkit.event.player.PlayerRecipeDiscoverEvent;
import org.bukkit.event.player.PlayerStatisticIncrementEvent;
import org.bukkit.event.player.PlayerToggleFlightEvent;
import org.bukkit.event.player.PlayerVelocityEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MainHand;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.inventory.meta.BookMeta;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Builds the player action events Rust fires as game events 37 and 65 to 99. Server thread. */
@SuppressWarnings({"deprecation", "removal"})
final class PlayerActionEvents {

    private static final byte CANCELLED = 1;
    private static final byte CHANGED = 2;
    private static final byte RESEND = 4;
    private static final byte[] NONE = new byte[0];

    static final int INTERACT_ENTITY = 37;
    static final int ARMOR_STAND = 65;
    static final int BUCKET_EMPTY = 66;
    static final int BUCKET_FILL = 67;
    static final int BUCKET_ENTITY = 68;
    static final int FISH = 69;
    static final int EXP_CHANGE = 70;
    static final int LEVEL_CHANGE = 71;
    static final int EXP_COOLDOWN = 72;
    static final int TOGGLE_FLIGHT = 73;
    static final int ANIMATION = 74;
    static final int ITEM_DAMAGE = 75;
    static final int ITEM_BREAK = 76;
    static final int ITEM_MEND = 77;
    static final int ADVANCEMENT = 78;
    static final int STATISTIC = 79;
    static final int EDIT_BOOK = 80;
    static final int VELOCITY = 81;
    static final int RECIPE_DISCOVER = 82;
    static final int MAIN_HAND = 83;
    static final int LOCALE = 84;
    static final int ENCHANT_ITEM = 85;
    static final int PREPARE_ENCHANT = 86;
    static final int PREPARE_RESULT = 87;
    static final int TRADE = 88;
    static final int PICKUP_EXP = 89;

    /** What the events need from the server, so tests can stand in for it. */
    interface Env {
        /** Returns the player of an id, or null. */
        @Nullable Player player(int id);

        /** Returns any entity of an id, players included, or null. */
        @Nullable Entity entity(int id);

        /** Returns an entity that has no id yet, near a player. */
        @Nullable Entity embryo(String type, Player near, double[] at);

        /** Returns a block in the world of a player. */
        Block block(Player near, int x, int y, int z);

        /** Returns an advancement by key, or null. */
        @Nullable Advancement advancement(NamespacedKey key);

        /** Returns an empty written book meta. */
        BookMeta book();

        /** Calls an event on the plugins. */
        void call(Event event);
    }

    private PlayerActionEvents() {
    }

    /** Tells whether this class handles a game event id, which is 37 and 65 to 99. */
    static boolean owns(int kind) {
        return kind == INTERACT_ENTITY || kind >= 65 && kind < 100;
    }

    /** The environment over the running server. */
    static Env of(MagnetiteServer server) {
        return new Env() {
            @Override
            public @Nullable Player player(int id) {
                return server.players().getOrCreate(id);
            }

            @Override
            public @Nullable Entity entity(int id) {
                Player p = server.players().get(id);
                return p != null ? p : MagnetiteMob.byId(id);
            }

            @Override
            public @Nullable Entity embryo(String type, Player near, double[] at) {
                return MagnetiteMob.embryo(type, near.getWorld(), at);
            }

            @Override
            public Block block(Player near, int x, int y, int z) {
                int dim = Worlds.playerWorld(near.getEntityId());
                return new MagnetiteBlock(server.world(dim), x, y, z);
            }

            @Override
            public @Nullable Advancement advancement(NamespacedKey key) {
                return MagnetiteAdvancement.get(key);
            }

            @Override
            public BookMeta book() {
                return (BookMeta) server.getItemFactory().getItemMeta(Material.WRITTEN_BOOK);
            }

            @Override
            public void call(Event event) {
                server.plugins().callEvent(event);
            }
        };
    }

    /** Builds one event from its payload and returns the result bytes. */
    static byte[] handle(Env env, int kind, byte[] payload) {
        Wire.Reader in = new Wire.Reader(payload);
        try {
            return switch (kind) {
                case INTERACT_ENTITY -> interactEntity(env, in);
                case ARMOR_STAND -> armorStand(env, in);
                case BUCKET_EMPTY -> bucket(env, in, false);
                case BUCKET_FILL -> bucket(env, in, true);
                case BUCKET_ENTITY -> bucketEntity(env, in);
                case FISH -> fish(env, in);
                case EXP_CHANGE -> expChange(env, in);
                case LEVEL_CHANGE -> levelChange(env, in);
                case EXP_COOLDOWN -> expCooldown(env, in);
                case TOGGLE_FLIGHT -> toggleFlight(env, in);
                case ANIMATION -> animation(env, in);
                case ITEM_DAMAGE -> itemDamage(env, in);
                case ITEM_BREAK -> itemBreak(env, in);
                case ITEM_MEND -> itemMend(env, in);
                case ADVANCEMENT -> advancement(env, in);
                case STATISTIC -> statistic(env, in);
                case EDIT_BOOK -> editBook(env, in);
                case VELOCITY -> velocity(env, in);
                case RECIPE_DISCOVER -> recipeDiscover(env, in);
                case MAIN_HAND -> mainHand(env, in);
                case LOCALE -> locale(env, in);
                case ENCHANT_ITEM -> enchantItem(env, in);
                case PREPARE_ENCHANT -> prepareEnchant(env, in);
                case PREPARE_RESULT -> prepareResult(env, in);
                case TRADE -> trade(env, in);
                case PICKUP_EXP -> pickupExp(env, in);
                default -> NONE;
            };
        } catch (RuntimeException e) {
            Logger.getLogger("Magnetite").log(Level.SEVERE, "Event " + kind + " failed", e);
            return NONE;
        }
    }

    private static byte[] flags(boolean cancelled) {
        return cancelled ? new byte[] {CANCELLED} : NONE;
    }

    private static Wire.Writer out(int bits) {
        return new Wire.Writer().raw(new byte[] {(byte) bits});
    }

    private static ItemStack item(Wire.Reader in) {
        ItemStack stack = ItemCodec.decode(in.bytes());
        return stack == null ? ItemStack.empty() : stack;
    }

    private static double dbl(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    private static EquipmentSlot hand(int hand) {
        return hand == 1 ? EquipmentSlot.OFF_HAND : EquipmentSlot.HAND;
    }

    private static BlockFace face(int id) {
        return switch (id) {
            case 0 -> BlockFace.DOWN;
            case 1 -> BlockFace.UP;
            case 2 -> BlockFace.NORTH;
            case 3 -> BlockFace.SOUTH;
            case 4 -> BlockFace.WEST;
            case 5 -> BlockFace.EAST;
            default -> BlockFace.SELF;
        };
    }

    // Equipment slot of a Rust equipment index, main hand, off hand, feet, legs, chest and head.
    private static EquipmentSlot slot(int index) {
        return switch (index) {
            case 1 -> EquipmentSlot.OFF_HAND;
            case 2 -> EquipmentSlot.FEET;
            case 3 -> EquipmentSlot.LEGS;
            case 4 -> EquipmentSlot.CHEST;
            case 5 -> EquipmentSlot.HEAD;
            case 6 -> EquipmentSlot.BODY;
            default -> EquipmentSlot.HAND;
        };
    }

    // Player, target, hand, hit position and mode. Each event guards its own step, bit 2 is at.
    private static byte[] interactEntity(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int target = in.i32();
        EquipmentSlot hand = hand(in.i32());
        Vector at = new Vector(dbl(in), dbl(in), dbl(in));
        int mode = in.i32();
        Entity e = env.entity(target);
        if (p == null || e == null) {
            return NONE;
        }
        int bits = 0;
        if (mode != 2) {
            PlayerInteractAtEntityEvent event = new PlayerInteractAtEntityEvent(p, e, at, hand);
            env.call(event);
            if (event.isCancelled()) {
                bits |= mode == 1 ? CANCELLED : CHANGED;
            }
        }
        if (mode != 1) {
            PlayerInteractEntityEvent event = new PlayerInteractEntityEvent(p, e, hand);
            env.call(event);
            if (event.isCancelled()) {
                bits |= CANCELLED;
            }
        }
        return bits == 0 ? NONE : new byte[] {(byte) bits};
    }

    // Player, stand, player item, stand item, slot index and hand. Result cancel.
    private static byte[] armorStand(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        Entity e = env.entity(in.i32());
        ItemStack held = item(in);
        ItemStack worn = item(in);
        EquipmentSlot slot = slot(in.i32());
        EquipmentSlot hand = hand(in.i32());
        if (p == null || !(e instanceof ArmorStand stand)) {
            return NONE;
        }
        PlayerArmorStandManipulateEvent event = new PlayerArmorStandManipulateEvent(p, stand, held, worn, slot, hand);
        env.call(event);
        return flags(event.isCancelled());
    }

    // World, player, block, clicked block, face, hand, bucket, item. Result cancel and hand item.
    private static byte[] bucket(Env env, Wire.Reader in, boolean fill) {
        in.i32();
        Player p = env.player(in.i32());
        int[] at = {in.i32(), in.i32(), in.i32()};
        int[] clicked = {in.i32(), in.i32(), in.i32()};
        BlockFace face = face(in.i32());
        EquipmentSlot hand = hand(in.i32());
        ItemStack held = item(in);
        ItemStack result = item(in);
        if (p == null) {
            return NONE;
        }
        Block block = env.block(p, at[0], at[1], at[2]);
        Block against = env.block(p, clicked[0], clicked[1], clicked[2]);
        PlayerBucketEvent event = fill
                ? new PlayerBucketFillEvent(p, block, against, face, held.getType(), result, hand)
                : new PlayerBucketEmptyEvent(p, block, against, face, held.getType(), result, hand);
        env.call(event);
        ItemStack now = event.getItemStack();
        return out(event.isCancelled() ? CANCELLED : 0).bytes(ItemCodec.encode(now)).toBytes();
    }

    // World, player, mob, original bucket, filled bucket, hand. Result cancel and the filled bucket.
    private static byte[] bucketEntity(Env env, Wire.Reader in) {
        in.i32();
        Player p = env.player(in.i32());
        Entity e = env.entity(in.i32());
        ItemStack original = item(in);
        ItemStack filled = item(in);
        EquipmentSlot hand = hand(in.i32());
        if (p == null || e == null) {
            return NONE;
        }
        PlayerBucketEntityEvent event = e instanceof Fish fish
                ? new PlayerBucketFishEvent(p, fish, original, filled, hand)
                : new PlayerBucketEntityEvent(p, e, original, filled, hand);
        env.call(event);
        return out(event.isCancelled() ? CANCELLED : 0).bytes(ItemCodec.encode(event.getEntityBucket())).toBytes();
    }

    private static final PlayerFishEvent.State[] FISH_STATES = {
        PlayerFishEvent.State.FISHING, PlayerFishEvent.State.CAUGHT_FISH, PlayerFishEvent.State.CAUGHT_ENTITY,
        PlayerFishEvent.State.IN_GROUND, PlayerFishEvent.State.FAILED_ATTEMPT, PlayerFishEvent.State.REEL_IN,
        PlayerFishEvent.State.BITE, PlayerFishEvent.State.LURED,
    };

    // World, player, hook, state, hand, caught entity and item, exp. Result cancel, exp and item.
    private static byte[] fish(Env env, Wire.Reader in) {
        in.i32();
        Player p = env.player(in.i32());
        int hookId = in.i32();
        int state = in.i32();
        int hand = in.i32();
        int caughtId = in.i32();
        ItemStack caughtItem = item(in);
        int exp = in.i32();
        double[] at = {dbl(in), dbl(in), dbl(in)};
        if (p == null || state < 0 || state >= FISH_STATES.length) {
            return NONE;
        }
        Entity hook = hookId >= 0 ? env.entity(hookId) : null;
        if (!(hook instanceof FishHook)) {
            hook = env.embryo("minecraft:fishing_bobber", p, at);
        }
        if (!(hook instanceof FishHook fishHook)) {
            return NONE;
        }
        Item[] dropped = {null};
        Entity caught = null;
        if (FISH_STATES[state] == PlayerFishEvent.State.CAUGHT_FISH && !caughtItem.getType().isAir()) {
            dropped[0] = droppedItem(new Location(p.getWorld(), at[0], at[1], at[2]), caughtItem);
            caught = dropped[0];
        } else if (caughtId >= 0) {
            caught = env.entity(caughtId);
        }
        PlayerFishEvent event = new PlayerFishEvent(p, caught, fishHook, hand < 0 ? null : hand(hand), FISH_STATES[state]);
        if (FISH_STATES[state] == PlayerFishEvent.State.CAUGHT_FISH) {
            event.setExpToDrop(exp);
        }
        env.call(event);
        Wire.Writer w = out(event.isCancelled() ? CANCELLED : 0).i32(event.getExpToDrop());
        w.bytes(ItemCodec.encode(dropped[0] == null ? ItemStack.empty() : dropped[0].getItemStack()));
        return w.toBytes();
    }

    /** A caught item entity for the fish event, whose stack a listener may replace. */
    static Item droppedItem(Location at, ItemStack first) {
        UUID id = UUID.randomUUID();
        ItemStack[] stack = {first};
        Vector[] velocity = {new Vector()};
        return (Item) Proxy.newProxyInstance(Item.class.getClassLoader(), new Class<?>[] {Item.class},
                (proxy, method, args) -> switch (method.getName()) {
                    case "getItemStack" -> stack[0];
                    case "setItemStack" -> {
                        stack[0] = args[0] == null ? ItemStack.empty() : (ItemStack) args[0];
                        yield null;
                    }
                    case "getVelocity" -> velocity[0].clone();
                    case "setVelocity" -> {
                        velocity[0] = ((Vector) args[0]).clone();
                        yield null;
                    }
                    case "getLocation" -> at.clone();
                    case "getWorld" -> at.getWorld();
                    case "getUniqueId" -> id;
                    case "getEntityId" -> -1;
                    case "getType" -> EntityType.ITEM;
                    case "isValid" -> true;
                    case "isDead" -> false;
                    case "hashCode" -> id.hashCode();
                    case "equals" -> proxy == args[0];
                    case "toString" -> "CaughtItem{" + stack[0] + "}";
                    default -> throw new UnsupportedOperationException("Item." + method.getName());
                });
    }

    // Player, orb or minus one, amount, orb position. Result the amount to give.
    private static byte[] expChange(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int orb = in.i32();
        int amount = in.i32();
        if (p == null) {
            return NONE;
        }
        Entity source = orb >= 0 ? env.entity(orb) : null;
        PlayerExpChangeEvent event = new PlayerExpChangeEvent(p, source, amount);
        env.call(event);
        return out(0).i32(event.getAmount()).toBytes();
    }

    private static byte[] levelChange(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int old = in.i32();
        int now = in.i32();
        if (p != null) {
            env.call(new PlayerLevelChangeEvent(p, old, now));
        }
        return NONE;
    }

    // Player, cooldown, reason 0 orb pickup or 1 plugin. Result the cooldown to use.
    private static byte[] expCooldown(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int cooldown = in.i32();
        int reason = in.i32();
        if (p == null) {
            return NONE;
        }
        PlayerExpCooldownChangeEvent event = new PlayerExpCooldownChangeEvent(p, cooldown,
                reason == 1 ? PlayerExpCooldownChangeEvent.ChangeReason.PLUGIN
                        : PlayerExpCooldownChangeEvent.ChangeReason.PICKUP_ORB);
        env.call(event);
        return out(0).i32(event.getNewCooldown()).toBytes();
    }

    private static byte[] toggleFlight(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        boolean flying = in.i32() != 0;
        if (p == null) {
            return NONE;
        }
        PlayerToggleFlightEvent event = new PlayerToggleFlightEvent(p, flying);
        env.call(event);
        return flags(event.isCancelled());
    }

    private static byte[] animation(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int type = in.i32();
        if (p == null) {
            return NONE;
        }
        PlayerAnimationEvent event = new PlayerArmSwingEvent(p,
                type == 1 ? EquipmentSlot.OFF_HAND : EquipmentSlot.HAND);
        env.call(event);
        return flags(event.isCancelled());
    }

    // World, player, item, damage after unbreaking, damage before it. Result cancel and the damage.
    private static byte[] itemDamage(Env env, Wire.Reader in) {
        in.i32();
        Player p = env.player(in.i32());
        ItemStack stack = item(in);
        int damage = in.i32();
        int original = in.i32();
        if (p == null) {
            return NONE;
        }
        PlayerItemDamageEvent event = new PlayerItemDamageEvent(p, stack, damage, original);
        env.call(event);
        return out(event.isCancelled() ? CANCELLED : 0).i32(event.getDamage()).toBytes();
    }

    // World, player and the item.
    private static byte[] itemBreak(Env env, Wire.Reader in) {
        in.i32();
        Player p = env.player(in.i32());
        ItemStack stack = item(in);
        if (p != null) {
            env.call(new PlayerItemBreakEvent(p, stack));
        }
        return NONE;
    }

    // Player, item, slot, orb, orb position, repair amount, experience. Result cancel and repair.
    private static byte[] itemMend(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        ItemStack stack = item(in);
        EquipmentSlot slot = slot(in.i32());
        int orbId = in.i32();
        double[] at = {dbl(in), dbl(in), dbl(in)};
        int repair = in.i32();
        int consumed = in.i32();
        if (p == null) {
            return NONE;
        }
        Entity orb = orbId >= 0 ? env.entity(orbId) : null;
        if (!(orb instanceof ExperienceOrb)) {
            orb = env.embryo("minecraft:experience_orb", p, at);
        }
        if (!(orb instanceof ExperienceOrb xp)) {
            return NONE;
        }
        PlayerItemMendEvent event = new PlayerItemMendEvent(p, stack, slot, xp, repair, consumed);
        env.call(event);
        return out(event.isCancelled() ? CANCELLED : 0).i32(event.getRepairAmount()).toBytes();
    }

    // Player, advancement key, announcement JSON or empty. Result the announcement or empty.
    private static byte[] advancement(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        String key = in.text();
        String json = in.text();
        NamespacedKey k = NamespacedKey.fromString(key);
        Advancement adv = k == null ? null : env.advancement(k);
        if (p == null || adv == null) {
            return NONE;
        }
        Component message = json.isEmpty() ? null : Text.fromJson(json);
        PlayerAdvancementDoneEvent event = new PlayerAdvancementDoneEvent(p, adv, message);
        env.call(event);
        Component now = event.message();
        return out(CHANGED).text(now == null ? "" : Text.toJson(now)).toBytes();
    }

    // Vanilla custom stat names whose Bukkit constant has another name.
    private static final Map<String, String> RENAMED = Map.ofEntries(
            Map.entry("clean_armor", "ARMOR_CLEANED"), Map.entry("clean_banner", "BANNER_CLEANED"),
            Map.entry("drop", "DROP_COUNT"), Map.entry("eat_cake_slice", "CAKE_SLICES_EATEN"),
            Map.entry("enchant_item", "ITEM_ENCHANTED"), Map.entry("fill_cauldron", "CAULDRON_FILLED"),
            Map.entry("inspect_dispenser", "DISPENSER_INSPECTED"), Map.entry("inspect_dropper", "DROPPER_INSPECTED"),
            Map.entry("inspect_hopper", "HOPPER_INSPECTED"), Map.entry("interact_with_beacon", "BEACON_INTERACTION"),
            Map.entry("interact_with_brewingstand", "BREWINGSTAND_INTERACTION"),
            Map.entry("interact_with_crafting_table", "CRAFTING_TABLE_INTERACTION"),
            Map.entry("interact_with_furnace", "FURNACE_INTERACTION"), Map.entry("open_chest", "CHEST_OPENED"),
            Map.entry("open_enderchest", "ENDERCHEST_OPENED"), Map.entry("open_shulker_box", "SHULKER_BOX_OPENED"),
            Map.entry("play_noteblock", "NOTEBLOCK_PLAYED"), Map.entry("play_record", "RECORD_PLAYED"),
            Map.entry("play_time", "PLAY_ONE_MINUTE"), Map.entry("pot_flower", "FLOWER_POTTED"),
            Map.entry("trigger_trapped_chest", "TRAPPED_CHEST_TRIGGERED"), Map.entry("tune_noteblock", "NOTEBLOCK_TUNED"),
            Map.entry("use_cauldron", "CAULDRON_USED"));

    // Bukkit statistics of the vanilla stat types in registry order.
    private static final Statistic[] TYPED = {
        Statistic.MINE_BLOCK, Statistic.CRAFT_ITEM, Statistic.USE_ITEM, Statistic.BREAK_ITEM, Statistic.PICKUP,
        Statistic.DROP, Statistic.KILL_ENTITY, Statistic.ENTITY_KILLED_BY,
    };

    /** Returns the Bukkit statistic of a vanilla custom stat key, or null. */
    static @Nullable Statistic custom(String key) {
        String path = key.startsWith("minecraft:") ? key.substring(10) : key;
        String name = RENAMED.getOrDefault(path, path.toUpperCase(Locale.ROOT));
        try {
            return Statistic.valueOf(name);
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    // Player, stat type, value key, old and new value. Result cancel.
    private static byte[] statistic(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int type = in.i32();
        String key = in.text();
        int old = in.i32();
        int now = in.i32();
        if (p == null) {
            return NONE;
        }
        PlayerStatisticIncrementEvent event;
        if (type == 8) {
            Statistic stat = custom(key);
            if (stat == null) {
                return NONE;
            }
            event = new PlayerStatisticIncrementEvent(p, stat, old, now);
        } else if (type >= 0 && type < TYPED.length) {
            Statistic stat = TYPED[type];
            if (stat.getType() == Statistic.Type.ENTITY) {
                NamespacedKey k = NamespacedKey.fromString(key);
                EntityType entity = k == null ? null : Registry.ENTITY_TYPE.get(k);
                if (entity == null) {
                    return NONE;
                }
                event = new PlayerStatisticIncrementEvent(p, stat, old, now, entity);
            } else {
                Material material = Material.matchMaterial(key);
                if (material == null) {
                    return NONE;
                }
                event = new PlayerStatisticIncrementEvent(p, stat, old, now, material);
            }
        } else {
            return NONE;
        }
        env.call(event);
        return flags(event.isCancelled());
    }

    private static List<String> pages(Wire.Reader in) {
        int n = in.i32();
        List<String> out = new ArrayList<>(Math.max(0, n));
        for (int i = 0; i < n; i++) {
            out.add(in.text());
        }
        return out;
    }

    private static BookMeta meta(Env env, List<String> pages, String title, String author) {
        BookMeta meta = env.book();
        meta.setPages(pages);
        if (!title.isEmpty()) {
            meta.setTitle(title);
        }
        if (!author.isEmpty()) {
            meta.setAuthor(author);
        }
        return meta;
    }

    // Player, slot, signing flag, old and new pages, title and author. Result cancel, bit 2 signed.
    private static byte[] editBook(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int slot = in.i32();
        boolean signing = in.i32() != 0;
        List<String> before = pages(in);
        List<String> after = pages(in);
        String title = in.text();
        String author = in.text();
        if (p == null) {
            return NONE;
        }
        BookMeta old = meta(env, before, "", "");
        BookMeta next = meta(env, after, signing ? title : "", signing ? author : "");
        PlayerEditBookEvent event = new PlayerEditBookEvent(p, slot >= 0 && slot <= 8 ? slot : -1, old, next, signing);
        env.call(event);
        BookMeta now = event.getNewBookMeta();
        int bits = (event.isCancelled() ? CANCELLED : 0) | (event.isSigning() ? CHANGED : 0);
        Wire.Writer w = out(bits);
        w.text(now.hasTitle() ? now.getTitle() : title).text(now.hasAuthor() ? now.getAuthor() : author);
        List<String> kept = now.getPages();
        w.i32(kept.size());
        for (String page : kept) {
            w.text(page);
        }
        return w.toBytes();
    }

    // Player and velocity. Result cancel, bit 2 with the new velocity.
    private static byte[] velocity(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        Vector v = new Vector(dbl(in), dbl(in), dbl(in));
        if (p == null) {
            return NONE;
        }
        PlayerVelocityEvent event = new PlayerVelocityEvent(p, v.clone());
        env.call(event);
        if (event.isCancelled()) {
            return new byte[] {CANCELLED};
        }
        Vector now = event.getVelocity();
        if (now.equals(v)) {
            return NONE;
        }
        return out(CHANGED).i64(Double.doubleToLongBits(now.getX())).i64(Double.doubleToLongBits(now.getY()))
                .i64(Double.doubleToLongBits(now.getZ())).toBytes();
    }

    // Player, recipe key, notification flag. Result cancel, bit 2 hides the notification.
    private static byte[] recipeDiscover(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        NamespacedKey key = NamespacedKey.fromString(in.text());
        boolean notify = in.i32() != 0;
        if (p == null || key == null) {
            return NONE;
        }
        PlayerRecipeDiscoverEvent event = new PlayerRecipeDiscoverEvent(p, key, notify);
        env.call(event);
        int bits = (event.isCancelled() ? CANCELLED : 0) | (notify && !event.shouldShowNotification() ? CHANGED : 0);
        return bits == 0 ? NONE : new byte[] {(byte) bits};
    }

    // Player and the new main hand, 0 left and 1 right.
    private static byte[] mainHand(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int hand = in.i32();
        if (p != null) {
            env.call(new PlayerChangedMainHandEvent(p, hand == 0 ? MainHand.LEFT : MainHand.RIGHT));
        }
        return NONE;
    }

    private static byte[] locale(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        String locale = in.text();
        if (p != null) {
            env.call(new PlayerLocaleChangeEvent(p, locale));
        }
        return NONE;
    }

    private static @Nullable Enchantment enchantment(String key) {
        NamespacedKey k = key.isEmpty() ? null : NamespacedKey.fromString(key);
        return k == null ? null : Registry.ENCHANTMENT.get(k);
    }

    private static String keyOf(@Nullable Enchantment e) {
        return e == null ? "" : e.getKey().toString();
    }

    // Player, table, item, lapis, seed, cost, hint, button, enchantments. Result cancel and adds.
    private static byte[] enchantItem(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int[] at = {in.i32(), in.i32(), in.i32()};
        ItemStack stack = item(in);
        ItemStack lapis = item(in);
        int seed = in.i32();
        int cost = in.i32();
        Enchantment hint = enchantment(in.text());
        int hintLevel = in.i32();
        int button = in.i32();
        int n = in.i32();
        Map<Enchantment, Integer> enchants = new LinkedHashMap<>();
        for (int i = 0; i < n; i++) {
            Enchantment e = enchantment(in.text());
            int level = in.i32();
            if (e != null) {
                enchants.put(e, level);
            }
        }
        if (p == null || enchants.isEmpty()) {
            return NONE;
        }
        if (hint == null) {
            hint = enchants.keySet().iterator().next();
        }
        EnchantItemEvent event = new EnchantItemEvent(p, MenuEventViews.enchanting(p, stack, lapis, seed),
                env.block(p, at[0], at[1], at[2]), stack, cost, enchants, hint, hintLevel, button);
        env.call(event);
        Wire.Writer w = out(event.isCancelled() ? CANCELLED : 0).i32(event.getExpLevelCost());
        Map<Enchantment, Integer> add = event.getEnchantsToAdd();
        w.i32(add.size());
        for (Map.Entry<Enchantment, Integer> e : add.entrySet()) {
            w.text(keyOf(e.getKey())).i32(e.getValue());
        }
        return w.toBytes();
    }

    // Player, table, item, lapis, seed, bonus, preset cancel flag and three offers. Result cancel.
    private static byte[] prepareEnchant(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int[] at = {in.i32(), in.i32(), in.i32()};
        ItemStack stack = item(in);
        ItemStack lapis = item(in);
        int seed = in.i32();
        int bonus = in.i32();
        boolean preset = in.i32() != 0;
        EnchantmentOffer[] offers = new EnchantmentOffer[3];
        for (int i = 0; i < 3; i++) {
            Enchantment e = enchantment(in.text());
            int level = in.i32();
            int cost = in.i32();
            offers[i] = e == null ? null : new EnchantmentOffer(e, level, cost);
        }
        if (p == null) {
            return NONE;
        }
        PrepareItemEnchantEvent event = new PrepareItemEnchantEvent(p, MenuEventViews.enchanting(p, stack, lapis, seed),
                env.block(p, at[0], at[1], at[2]), stack, offers, bonus);
        event.setCancelled(preset);
        env.call(event);
        Wire.Writer w = out(event.isCancelled() ? CANCELLED : 0);
        for (EnchantmentOffer o : event.getOffers()) {
            if (o == null) {
                w.text("").i32(-1).i32(0);
            } else {
                w.text(keyOf(o.getEnchantment())).i32(o.getEnchantmentLevel()).i32(o.getCost());
            }
        }
        return w.toBytes();
    }

    // Player, kind 0 anvil, 1 smithing or 2 grindstone, slots and costs. Result bits 2 changed and 4 resend, the item and costs.
    private static byte[] prepareResult(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int kind = in.i32();
        int n = in.i32();
        byte[][] sent = new byte[Math.max(0, n)][];
        ItemStack[] slots = new ItemStack[sent.length];
        for (int i = 0; i < slots.length; i++) {
            sent[i] = in.bytes();
            slots[i] = Objects.requireNonNullElseGet(ItemCodec.decode(sent[i]), ItemStack::empty);
        }
        MenuEventViews.AnvilState state = new MenuEventViews.AnvilState();
        if (kind == 0) {
            state.repairCost = in.i32();
            state.repairItemCount = in.i32();
            String rename = in.text();
            state.rename = rename.isEmpty() ? null : rename;
            state.maxRepairCost = in.i32();
            state.bypassLimit = in.i32() != 0;
        }
        if (p == null || slots.length == 0) {
            return NONE;
        }
        // A menu a plugin runs works out the result without an event.
        if (kind == 0 && p instanceof MagnetitePlayer player && player.shownView() instanceof MenuViews.Linked run
                && run.backing() != null && run.backing().prepare(sent, state.rename) instanceof MenuBacking.Result own) {
            return out(own.resend() ? CHANGED | RESEND : CHANGED).bytes(own.item()).i32(own.cost())
                    .i32(state.repairItemCount).i32(state.maxRepairCost).i32(state.bypassLimit ? 1 : 0).toBytes();
        }
        ItemStack result = slots[slots.length - 1];
        ItemStack given = result.getType().isAir() ? null : result;
        PrepareResultEvent event = switch (kind) {
            case 0 -> new PrepareAnvilEvent(MenuEventViews.anvil(p, slots, state), given);
            case 1 -> new PrepareSmithingEvent(MenuEventViews.smithing(p, slots), given);
            default -> new PrepareGrindstoneEvent(MenuEventViews.grindstone(p, slots), given);
        };
        env.call(event);
        ItemStack now = event.getResult();
        if (now == null) {
            now = ItemStack.empty();
        }
        Wire.Writer w = out(now.equals(result) ? 0 : CHANGED).bytes(ItemCodec.encode(now));
        if (kind == 0) {
            w.i32(state.repairCost).i32(state.repairItemCount).i32(state.maxRepairCost).i32(state.bypassLimit ? 1 : 0);
        }
        return w.toBytes();
    }

    // Player, merchant, result, costs, uses, exp, price, demand. Result cancel, flags and result.
    private static byte[] trade(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int merchant = in.i32();
        ItemStack result = item(in);
        ItemStack costA = item(in);
        ItemStack costB = item(in);
        int uses = in.i32();
        int maxUses = in.i32();
        boolean reward = in.i32() != 0;
        int villagerXp = in.i32();
        float multiplier = Float.intBitsToFloat(in.i32());
        int demand = in.i32();
        int special = in.i32();
        boolean increase = in.i32() != 0;
        if (p == null) {
            return NONE;
        }
        MerchantRecipe recipe = new MerchantRecipe(result, uses, maxUses, reward, villagerXp, multiplier, demand, special);
        List<ItemStack> ingredients = new ArrayList<>();
        ingredients.add(costA);
        if (!costB.getType().isAir()) {
            ingredients.add(costB);
        }
        recipe.setIngredients(ingredients);
        Entity e = merchant >= 0 ? env.entity(merchant) : null;
        PlayerPurchaseEvent event;
        if (e instanceof AbstractVillager villager) {
            event = new PlayerTradeEvent(p, villager, recipe, reward, increase);
        } else if (PluginMerchant.tradingWith(p) instanceof Merchant m) {
            // A plugin merchant asks the purchase event, which rewards no experience.
            event = new PlayerPurchaseEvent(p, m, recipe, false, increase);
        } else {
            return NONE;
        }
        env.call(event);
        MerchantRecipe now = event.getTrade();
        return out(event.isCancelled() ? CANCELLED : 0).i32(event.isRewardingExp() ? 1 : 0)
                .i32(event.willIncreaseTradeUses() ? 1 : 0).bytes(ItemCodec.encode(now.getResult()))
                .i32(now.getMaxUses()).i32(now.getVillagerExperience()).toBytes();
    }

    // Player, orb, orb position and value. Result cancel.
    private static byte[] pickupExp(Env env, Wire.Reader in) {
        Player p = env.player(in.i32());
        int orbId = in.i32();
        double[] at = {dbl(in), dbl(in), dbl(in)};
        in.i32();
        if (p == null) {
            return NONE;
        }
        Entity orb = orbId >= 0 ? env.entity(orbId) : null;
        if (!(orb instanceof ExperienceOrb)) {
            orb = env.embryo("minecraft:experience_orb", p, at);
        }
        if (!(orb instanceof ExperienceOrb xp)) {
            return NONE;
        }
        PlayerPickupExperienceEvent event =
                new PlayerPickupExperienceEvent(p, xp);
        env.call(event);
        return flags(event.isCancelled());
    }
}
