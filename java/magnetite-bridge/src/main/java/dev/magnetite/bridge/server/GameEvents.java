package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.entity.PreSpawnerSpawnEvent;
import com.destroystokyo.paper.event.player.PlayerAdvancementCriterionGrantEvent;
import com.destroystokyo.paper.event.player.PlayerClientOptionsChangeEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.ClientOptions;
import dev.magnetite.bridge.entity.CloseReasons;
import dev.magnetite.bridge.entity.MagnetiteDamageSource;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.generator.GeneratorHost;
import dev.magnetite.bridge.inventory.BlockInventories;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.MagnetiteInventory;
import dev.magnetite.bridge.inventory.MagnetiteInventoryView;
import dev.magnetite.bridge.inventory.MenuViews;
import dev.magnetite.bridge.inventory.PluginMenu;
import dev.magnetite.bridge.world.MagnetiteBlock;
import dev.magnetite.bridge.world.MagnetiteWorld;
import dev.magnetite.bridge.world.Worlds;
import io.papermc.paper.block.bed.BedRuleResult;
import io.papermc.paper.event.inventory.TradeResultUpdateEvent;
import io.papermc.paper.event.player.PlayerAdvancementCriterionRevokeEvent;
import io.papermc.paper.event.player.PlayerAdvancementRevokeEvent;
import io.papermc.paper.event.player.PlayerBedFailEnterEvent;
import io.papermc.paper.event.server.ServerResourcesReloadedEvent;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.logging.Level;
import net.kyori.adventure.pointer.Pointers;
import net.kyori.adventure.text.Component;
import org.bukkit.Chunk;
import org.bukkit.ExplosionResult;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.advancement.Advancement;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.block.CreatureSpawner;
import org.bukkit.block.sign.Side;
import org.bukkit.command.CommandSender;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.FallingBlock;
import org.bukkit.entity.Item;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Pose;
import org.bukkit.entity.Projectile;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.block.Action;
import org.bukkit.event.block.BlockBreakEvent;
import org.bukkit.event.block.BlockBurnEvent;
import org.bukkit.event.block.BlockDamageEvent;
import org.bukkit.event.block.BlockExplodeEvent;
import org.bukkit.event.block.BlockFromToEvent;
import org.bukkit.event.block.BlockPistonEvent;
import org.bukkit.event.block.BlockPistonExtendEvent;
import org.bukkit.event.block.BlockPistonRetractEvent;
import org.bukkit.event.block.BlockPlaceEvent;
import org.bukkit.event.block.BlockRedstoneEvent;
import org.bukkit.event.block.CrafterCraftEvent;
import org.bukkit.event.block.LeavesDecayEvent;
import org.bukkit.event.block.SignChangeEvent;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.event.entity.EntityDamageByBlockEvent;
import org.bukkit.event.entity.EntityDamageByEntityEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityDeathEvent;
import org.bukkit.event.entity.EntityExplodeEvent;
import org.bukkit.event.entity.EntityPickupItemEvent;
import org.bukkit.event.entity.EntityPoseChangeEvent;
import org.bukkit.event.entity.EntitySpawnEvent;
import org.bukkit.event.entity.EntityToggleGlideEvent;
import org.bukkit.event.entity.EntityToggleSwimEvent;
import org.bukkit.event.entity.FoodLevelChangeEvent;
import org.bukkit.event.entity.PlayerDeathEvent;
import org.bukkit.event.entity.SpawnerSpawnEvent;
import org.bukkit.event.inventory.ClickType;
import org.bukkit.event.inventory.CraftItemEvent;
import org.bukkit.event.inventory.FurnaceBurnEvent;
import org.bukkit.event.inventory.FurnaceSmeltEvent;
import org.bukkit.event.inventory.InventoryAction;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryDragEvent;
import org.bukkit.event.inventory.InventoryMoveItemEvent;
import org.bukkit.event.inventory.InventoryOpenEvent;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.event.inventory.PrepareItemCraftEvent;
import org.bukkit.event.player.PlayerBedEnterEvent;
import org.bukkit.event.player.PlayerBedLeaveEvent;
import org.bukkit.event.player.PlayerChangedWorldEvent;
import org.bukkit.event.player.PlayerDropItemEvent;
import org.bukkit.event.player.PlayerInteractEvent;
import org.bukkit.event.player.PlayerItemConsumeEvent;
import org.bukkit.event.player.PlayerItemHeldEvent;
import org.bukkit.event.player.PlayerPortalEvent;
import org.bukkit.event.player.PlayerRespawnEvent;
import org.bukkit.event.player.PlayerSwapHandItemsEvent;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.event.player.PlayerToggleSneakEvent;
import org.bukkit.event.player.PlayerToggleSprintEvent;
import org.bukkit.event.server.ServerCommandEvent;
import org.bukkit.event.world.ChunkLoadEvent;
import org.bukkit.event.world.ChunkPopulateEvent;
import org.bukkit.event.world.ChunkUnloadEvent;
import org.bukkit.event.world.WorldSaveEvent;
import org.bukkit.inventory.CraftingInventory;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MenuType;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.inventory.view.MerchantView;
import org.jspecify.annotations.Nullable;

/** Builds Bukkit events from up_event payloads and writes the verdict back on the Server thread. */
@SuppressWarnings({"deprecation", "removal"})
final class GameEvents {

    private static final byte CANCELLED = 1;
    // The pre spawner event asked to skip the other spawn attempts.
    private static final byte ABORT_SPAWN = 2;
    private static final byte[] NONE = new byte[0];
    private static final byte[] NONE_FLAG = {0};

    private final MagnetiteServer server;

    GameEvents(MagnetiteServer server) {
        this.server = server;
        this.actions = PlayerActionEvents.of(server);
    }

    // The player action events of ids 37 and 65 to 99.
    private final PlayerActionEvents.Env actions;

    private byte[] hooked(Hooks.Hook hook, byte[] payload) {
        try {
            return hook.handler().handle(new EventIn(server, payload));
        } catch (RuntimeException e) {
            server.getLogger().log(Level.SEVERE, "Event " + hook.name() + " failed", e);
            return NONE;
        }
    }

    byte[] handle(int kind, byte[] payload) {
        if (PlayerActionEvents.owns(kind)) {
            return PlayerActionEvents.handle(actions, kind, payload);
        }
        worldOwner = -1;
        eventDim = 0;
        Hooks.Hook hook = Hooks.of(kind);
        if (hook != null) {
            return hooked(hook, payload);
        }
        GameEvent event = GameEvent.of(kind);
        if (event == null) {
            return NONE;
        }
        try {
            Wire.Reader in = new Wire.Reader(payload);
            return switch (event) {
                case BLOCK_BREAK -> blockBreak(in);
                case BLOCK_PLACE -> blockPlace(in);
                case PLAYER_INTERACT -> interact(in);
                case DROP_ITEM -> drop(in);
                case INVENTORY_CLICK -> click(in);
                case INVENTORY_DRAG -> drag(in);
                case INVENTORY_CLOSE -> close(in);
                case INVENTORY_OPEN -> open(in);
                case SIGN_CHANGE -> sign(in);
                case TOGGLE_SNEAK -> toggle(in, true);
                case TOGGLE_SPRINT -> toggle(in, false);
                case RESPAWN -> respawn(in);
                case ITEM_HELD -> held(in);
                case SWAP_HANDS -> swap(in);
                case FOOD_LEVEL -> food(in);
                case CONSUME -> consume(in);
                case BLOCK_DAMAGE -> damage(in);
                case PLAYER_DEATH -> death(in);
                case ENTITY_DAMAGE -> entityDamage(in);
                case PICKUP_ITEM -> pickup(in);
                case MOB_DAMAGE -> mobDamage(in);
                case ENTITY_DEATH -> mobDeath(in);
                case BED_ENTER -> bedEnter(in);
                case BED_LEAVE -> bedLeave(in);
                case BED_FAIL -> bedFail(in);
                case POSE -> pose(in);
                case CHANGED_WORLD -> changedWorld(in);
                case PORTAL -> portal(in);
                case WORLD_SAVE -> worldSave(in);
                case CHUNK_LOAD -> chunk(in, true);
                case CHUNK_UNLOAD -> chunk(in, false);
                case BLOCK_REDSTONE -> redstone(in);
                case BLOCK_FROM_TO -> fromTo(in);
                case BLOCK_BURN -> burn(in);
                case LEAVES_DECAY -> decay(in);
                case PISTON -> piston(in);
                case EXPLODE -> explode(in);
                case ENTITY_SPAWN -> spawn(in);
                case CRAFT_ITEM -> craft(in);
                case PREPARE_CRAFT -> prepareCraft(in);
                case FURNACE_SMELT -> furnaceSmelt(in);
                case FURNACE_BURN -> furnaceBurn(in);
                case MOVE_ITEM -> moveItem(in);
                case CRAFTER -> crafter(in);
                case TELEPORT -> teleport(in);
                case DATA_RELOAD -> dataReload();
                case RECIPE_CHOICE -> recipeChoice(in);
                case CHUNK_POPULATE -> populate(in);
                case BLOCK_COMMAND -> blockCommand(in);
                case RESOURCE_PACK_STATUS -> ConnectionEvents.packStatus(server, in);
                case PRE_SPAWNER_SPAWN -> preSpawnerSpawn(in);
                case CUSTOM_CLICK -> ConnectionEvents.customClick(server, in);
                case BLOCK_SPREAD, BLOCK_FORM, BLOCK_GROW, BLOCK_FADE, BLOCK_IGNITE, BLOCK_PHYSICS, BLOCK_DISPENSE,
                        BLOCK_FERTILIZE, BLOCK_CAN_BUILD, FLUID_LEVEL, SPONGE_ABSORB, MOISTURE_CHANGE, NOTE_PLAY ->
                        BlockHookEvents.handle(server, event, payload);
                case ENTITY_TARGET, ENTITY_CHANGE_BLOCK, REGAIN_HEALTH, SHOOT_BOW, PROJECTILE_LAUNCH, PROJECTILE_HIT,
                        ENTITY_TELEPORT, COMBUST, POTION_EFFECT, POTION_SPLASH, BREED_TAME, ITEM_SPAWN, ITEM_DESPAWN,
                        ITEM_MERGE, EXPLOSION_PRIME, MOB_ITEM, AIR_CHANGE, VILLAGER_TRADE, TRANSFORM ->
                        EntityHookEvents.handle(server, event, payload);
                case VEHICLE, VEHICLE_MOVE, HANGING, WEATHER, WORLD_CHANGE, SERVER_PING, RAID, BATCH, LOOT_GENERATE,
                        ITEM_FRAME, CHUNK_ENTITIES ->
                        WorldHookEvents.handle(server, event, payload);
                case CLIENT_OPTIONS -> clientOptions(in);
                case USE_UNKNOWN_ENTITY -> ConnectionEvents.useUnknown(server, in);
                case CLIENT_LOADED -> ConnectionEvents.loaded(server, in);
                case CONFIGURE -> ConnectionEvents.configure(server, in);
                case CONFIGURE_ANSWER -> ConnectionEvents.configureAnswer(in);
                case TRADE_RESULT -> tradeResult(in);
                case ADVANCEMENT_REVOKE -> advancementRevoke(in);
                case ADVANCEMENT_GRANT -> advancementGrant(in);
                default -> NONE;
            };
        } catch (RuntimeException e) {
            server.getLogger().log(Level.SEVERE, "Event " + event + " failed", e);
            return NONE;
        }
    }

    // Commands Paper never runs from a command block.
    private static final Set<String> BLOCKED_FROM_BLOCKS = Set.of(
            "stop", "kick", "op", "deop", "ban", "ban-ip", "pardon", "pardon-ip", "reload");

    // World, block, sender, line and minecart id. The server command event fires first.
    private byte[] blockCommand(Wire.Reader in) {
        int dim = in.i32();
        int x = in.i32();
        int y = in.i32();
        int z = in.i32();
        String name = in.text();
        String line = in.text();
        int cart = in.hasMore() ? in.i32() : -1;
        eventDim = dim;
        MagnetiteBlockSender said = new MagnetiteBlockSender(server, block(x, y, z), name);
        CommandSender sender = cart >= 0 ? said.asMinecart(cart) : said;
        ServerCommandEvent event =
                new ServerCommandEvent(sender, line);
        server.plugins().callEvent(event);
        String command = event.getCommand();
        if (command.startsWith("/")) {
            command = command.substring(1);
        }
        String trimmed = command.stripLeading();
        int space = trimmed.indexOf(' ');
        String label = (space < 0 ? trimmed : trimmed.substring(0, space)).toLowerCase(Locale.ROOT);
        String bare = label.startsWith("minecraft:") ? label.substring(10)
                : label.startsWith("bukkit:") ? label.substring(7) : label;
        byte result = 0;
        if (event.isCancelled() || BLOCKED_FROM_BLOCKS.contains(bare)) {
            result = CANCELLED;
        } else if (!label.isEmpty() && server.getCommandMap().getCommand(label) != null) {
            result = 2;
            if (server.dispatchCommand(sender, command)) {
                result |= 4;
            }
        }
        Wire.Writer out = new Wire.Writer().raw(new byte[] {result}).text(command).i32(said.said().size());
        for (Component message : said.said()) {
            out.text(Text.toJson(message));
        }
        return out.toBytes();
    }

    private static byte[] flags(boolean cancelled) {
        return cancelled ? new byte[] {CANCELLED} : NONE;
    }

    // Player of the event being built, whose world the blocks belong to.
    private int worldOwner = -1;

    private @Nullable MagnetitePlayer player(int id) {
        worldOwner = id;
        return server.players().getOrCreate(id);
    }

    // World of the blocks of events that have no player, read from the payload.
    private int eventDim;

    private MagnetiteBlock block(int x, int y, int z) {
        int dim = worldOwner >= 0 ? Worlds.playerWorld(worldOwner) : eventDim;
        return new MagnetiteBlock(server.world(dim), x, y, z);
    }

    private static ItemStack item(Wire.Reader in) {
        ItemStack stack = ItemCodec.decode(in.bytes());
        return stack == null ? ItemStack.empty() : stack;
    }

    private static BlockFace face(int id) {
        return switch (id) {
            case 0 -> BlockFace.DOWN;
            case 1 -> BlockFace.UP;
            case 2 -> BlockFace.NORTH;
            case 3 -> BlockFace.SOUTH;
            case 4 -> BlockFace.WEST;
            default -> BlockFace.EAST;
        };
    }

    private static EquipmentSlot hand(int hand) {
        return hand == 0 ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
    }

    // Block break, result cancel, drop items and the exp or minus one.
    private byte[] blockBreak(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        Block block = block(in.i32(), in.i32(), in.i32());
        if (p == null) {
            return NONE;
        }
        BlockBreakEvent event = new BlockBreakEvent(block, p);
        server.plugins().callEvent(event);
        Wire.Writer out = new Wire.Writer();
        out.raw(new byte[] {event.isCancelled() ? CANCELLED : 0});
        out.i32(event.isDropItems() ? 1 : 0).i32(event.getExpToDrop() != 0 ? event.getExpToDrop() : -1);
        return out.toBytes();
    }

    private byte[] blockPlace(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int x = in.i32();
        int y = in.i32();
        int z = in.i32();
        int state = in.i32();
        in.i32();
        Block against = block(in.i32(), in.i32(), in.i32());
        int hand = in.i32();
        ItemStack held = item(in);
        if (p == null) {
            return NONE;
        }
        Block placed = MagnetiteBlock.pending(server.world(), x, y, z, state);
        BlockPlaceEvent event = new BlockPlaceEvent(placed, null, against, held, p, true, hand(hand));
        server.plugins().callEvent(event);
        return flags(event.isCancelled() || !event.canBuild());
    }

    // Result bit 2 denies the block, bit 4 denies the item, bit 1 denies both.
    private byte[] interact(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int action = in.i32();
        int hand = in.i32();
        Block block = block(in.i32(), in.i32(), in.i32());
        BlockFace face = face(in.i32());
        ItemStack held = item(in);
        if (p == null) {
            return NONE;
        }
        Action a = switch (action) {
            case 0 -> Action.LEFT_CLICK_AIR;
            case 1 -> Action.LEFT_CLICK_BLOCK;
            case 2 -> Action.RIGHT_CLICK_AIR;
            default -> Action.RIGHT_CLICK_BLOCK;
        };
        boolean hasBlock = a == Action.LEFT_CLICK_BLOCK || a == Action.RIGHT_CLICK_BLOCK;
        PlayerInteractEvent event = new PlayerInteractEvent(p, a, held.getType().isAir() ? null : held,
                hasBlock ? block : null, face, hand(hand));
        server.plugins().callEvent(event);
        int bits = denied(event);
        return bits == 0 ? NONE : new byte[] {(byte) bits};
    }

    /** What a click event denies, 2 for the block, 4 for the item and 1 on top for both. */
    static int denied(PlayerInteractEvent event) {
        // A click into the air always counts as cancelled, only its item can be denied.
        boolean block = event.useInteractedBlock() == Event.Result.DENY;
        boolean item = event.useItemInHand() == Event.Result.DENY;
        return (block ? 2 : 0) | (item ? 4 : 0) | (block && item ? CANCELLED : 0);
    }

    private byte[] drop(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        ItemStack stack = item(in);
        if (p == null) {
            return NONE;
        }
        PlayerDropItemEvent event = new PlayerDropItemEvent(p, DroppedItem.of(server.world(), p.getLocation(), stack));
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    private byte[] toggle(Wire.Reader in, boolean sneak) {
        MagnetitePlayer p = player(in.i32());
        boolean on = in.i32() != 0;
        if (p == null) {
            return NONE;
        }
        if (sneak) {
            PlayerToggleSneakEvent event = new PlayerToggleSneakEvent(p, on);
            server.plugins().callEvent(event);
            return flags(event.isCancelled());
        }
        PlayerToggleSprintEvent event = new PlayerToggleSprintEvent(p, on);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    private byte[] held(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int from = in.i32();
        int to = in.i32();
        if (p == null) {
            return NONE;
        }
        PlayerItemHeldEvent event = new PlayerItemHeldEvent(p, from, to);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    private byte[] swap(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        ItemStack main = item(in);
        ItemStack off = item(in);
        if (p == null) {
            return NONE;
        }
        // The items are what each hand gets after the swap, listeners may change both.
        PlayerSwapHandItemsEvent event = new PlayerSwapHandItemsEvent(p, main, off);
        server.plugins().callEvent(event);
        if (event.isCancelled()) {
            return new byte[] {CANCELLED};
        }
        ItemStack toMain = event.getMainHandItem();
        ItemStack toOff = event.getOffHandItem();
        return new Wire.Writer().raw(new byte[] {2}).bytes(ItemCodec.encode(toMain)).bytes(ItemCodec.encode(toOff))
                .toBytes();
    }

    // Result cancel, then the level to use.
    private byte[] food(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int level = in.i32();
        if (p == null) {
            return NONE;
        }
        FoodLevelChangeEvent event = new FoodLevelChangeEvent(p, level);
        server.plugins().callEvent(event);
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0}).i32(event.getFoodLevel())
                .toBytes();
    }

    private byte[] consume(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        ItemStack stack = item(in);
        int hand = in.i32();
        if (p == null) {
            return NONE;
        }
        // Result bit 2 with the item to consume instead, bit 4 with the item the hand keeps.
        PlayerItemConsumeEvent event = new PlayerItemConsumeEvent(p, stack, hand(hand));
        server.plugins().callEvent(event);
        if (event.isCancelled()) {
            return new byte[] {CANCELLED};
        }
        ItemStack now = event.getItem();
        ItemStack replacement = event.getReplacement();
        int bits = (now.equals(stack) ? 0 : 2) | (replacement == null ? 0 : 4);
        if (bits == 0) {
            return NONE;
        }
        Wire.Writer out = new Wire.Writer().raw(new byte[] {(byte) bits});
        if ((bits & 2) != 0) {
            out.bytes(ItemCodec.encode(now));
        }
        if ((bits & 4) != 0) {
            out.bytes(ItemCodec.encode(replacement));
        }
        return out.toBytes();
    }

    private byte[] damage(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        Block block = block(in.i32(), in.i32(), in.i32());
        ItemStack stack = item(in);
        boolean insta = in.i32() != 0;
        if (p == null) {
            return NONE;
        }
        BlockDamageEvent event = new BlockDamageEvent(p, block, stack, insta);
        server.plugins().callEvent(event);
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0})
                .i32(event.getInstaBreak() ? 1 : 0).toBytes();
    }

    // Sign lines in and out as four plain strings.
    private byte[] sign(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        Block block = block(in.i32(), in.i32(), in.i32());
        boolean front = in.i32() != 0;
        String[] lines = {in.text(), in.text(), in.text(), in.text()};
        if (p == null) {
            return NONE;
        }
        SignChangeEvent event = new SignChangeEvent(block, p, lines, front ? Side.FRONT : Side.BACK);
        server.plugins().callEvent(event);
        Wire.Writer out = new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0});
        for (int i = 0; i < 4; i++) {
            String line = event.getLine(i);
            out.text(line == null ? "" : line);
        }
        return out.toBytes();
    }

    // Player, item, count left.
    private byte[] pickup(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        ItemStack stack = item(in);
        if (p == null) {
            return NONE;
        }
        EntityPickupItemEvent event = new EntityPickupItemEvent(p,
                DroppedItem.of(server.world(), p.getLocation(), stack), 0);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    // The mob snapshot at the start of a mob event, null for types plugins cannot see.
    private @Nullable LivingEntity mob(Wire.Reader in, boolean dead) {
        int id = in.i32();
        String type = in.text();
        UUID uuid = new UUID(in.i64(), in.i64());
        double[] at = {Double.longBitsToDouble(in.i64()), Double.longBitsToDouble(in.i64()),
                Double.longBitsToDouble(in.i64())};
        double health = Double.longBitsToDouble(in.i64());
        return MagnetiteMob.of(id, type, uuid, server.world(), at, health, dead);
    }

    // An entity behind a hit, an online player, a live entity or a snapshot of one that is gone.
    private @Nullable Entity dealer(Wire.Reader in) {
        int id = in.i32();
        String type = in.text();
        double[] at = {Double.longBitsToDouble(in.i64()), Double.longBitsToDouble(in.i64()),
                Double.longBitsToDouble(in.i64())};
        if (id < 0) {
            return null;
        }
        MagnetitePlayer p = server.players().get(id);
        if (p != null) {
            return p;
        }
        return type.isEmpty() ? MagnetiteMob.byId(id)
                : MagnetiteMob.ref(id, type, server.world(), at);
    }

    /** A hit with its source and the facts that only its event carries. */
    private record Hit(MagnetiteDamageSource source, @Nullable Entity damager,
            EntityDamageEvent.@Nullable DamageCause cause, @Nullable MagnetiteBlock block,
            @Nullable BlockState lost) {

        String type() {
            return source.type().getKey().getKey();
        }

        // A lost block only shows as the snapshot it left.
        EntityDamageEvent event(Entity victim, double amount) {
            if (damager != null) {
                return new EntityDamageByEntityEvent(damager, victim,
                        cause != null ? cause : DamageCauses.byEntity(type(), damager), source, amount);
            }
            if (block != null || DamageCauses.alwaysBlock(type())) {
                return new EntityDamageByBlockEvent(lost == null ? block : null, lost, victim,
                        cause != null ? cause : DamageCauses.byBlock(type()), source, amount);
            }
            return new EntityDamageEvent(victim, cause != null ? cause : DamageCauses.alone(type()),
                    source, amount);
        }
    }

    // Attacker, the entity that dealt it, damage type, event damager, cause, block and place.
    private Hit hit(Wire.Reader in) {
        Entity causing = dealer(in);
        Entity direct = dealer(in);
        if (causing != null && direct != null && causing.getEntityId() == direct.getEntityId()) {
            direct = causing;
        }
        // A falling block is also the cause of its hit.
        if (direct instanceof FallingBlock) {
            causing = direct;
        }
        DamageType type = WorldHookEvents.damageType(in.text());
        Entity shown = dealer(in);
        String cause = in.text();
        int kind = in.i32();
        MagnetiteWorld world = server.world(in.i32());
        MagnetiteBlock block = kind == 0 ? null
                : new MagnetiteBlock(world, in.i32(), in.i32(), in.i32());
        BlockState lost = kind == 2 && block != null ? block.lostState(in.i32()) : null;
        Location at = in.i32() == 0 ? null : new Location(world, Double.longBitsToDouble(in.i64()),
                Double.longBitsToDouble(in.i64()), Double.longBitsToDouble(in.i64()));
        return new Hit(new MagnetiteDamageSource(type, causing, direct, at, Pointers.empty()),
                shown != null ? shown : direct,
                cause.isEmpty() ? null : EntityDamageEvent.DamageCause.valueOf(cause), block, lost);
    }

    // Calls the event of a hit, a projectile that dealt it knows its shooter meanwhile.
    private void callHit(Event event, Hit hit) {
        if (hit.source().direct() instanceof Projectile shot) {
            MagnetiteMob.duringShot(shot, hit.source().causing(),
                    () -> server.plugins().callEvent(event));
        } else {
            server.plugins().callEvent(event);
        }
    }

    // Mob, hit source, damage. Result cancel then the final damage.
    private byte[] mobDamage(Wire.Reader in) {
        LivingEntity victim = mob(in, false);
        Hit hit = hit(in);
        double amount = Double.longBitsToDouble(in.i64());
        if (victim == null) {
            return NONE;
        }
        EntityDamageEvent event = hit.event(victim, amount);
        callHit(event, hit);
        // A hit that goes through becomes the last damage cause.
        if (!event.isCancelled()) {
            victim.setLastDamageCause(event);
        }
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0})
                .i64(Double.doubleToLongBits(event.getFinalDamage())).toBytes();
    }

    // Mob, hit source, experience, drops. Result the experience and drops to use.
    private byte[] mobDeath(Wire.Reader in) {
        LivingEntity victim = mob(in, true);
        Hit hit = hit(in);
        int exp = in.i32();
        int n = in.i32();
        List<ItemStack> drops = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            ItemStack stack = item(in);
            if (!stack.getType().isAir()) {
                drops.add(stack);
            }
        }
        if (victim == null) {
            return NONE;
        }
        EntityDeathEvent event =
                new EntityDeathEvent(victim, hit.source(), drops, exp);
        callHit(event, hit);
        Wire.Writer out = new Wire.Writer().raw(NONE_FLAG).i32(event.getDroppedExp()).i32(event.getDrops().size());
        for (ItemStack stack : event.getDrops()) {
            out.bytes(ItemCodec.encode(stack));
        }
        return out.toBytes();
    }

    // World, source entity id or minus one, its type, position, power, fire flag, block positions.
    private byte[] explode(Wire.Reader in) {
        int dim = in.i32();
        int sourceId = in.i32();
        String sourceType = in.text();
        double x = Double.longBitsToDouble(in.i64());
        double y = Double.longBitsToDouble(in.i64());
        double z = Double.longBitsToDouble(in.i64());
        double power = Double.longBitsToDouble(in.i64());
        in.i32();
        int n = in.i32();
        eventDim = dim;
        List<Block> blocks = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            blocks.add(block(in.i32(), in.i32(), in.i32()));
        }
        int lost = in.i32();
        World world = server.world(dim);
        Location at = new Location(world, x, y, z);
        Entity source = null;
        if (sourceId >= 0) {
            source = sourceType.equals("minecraft:player") ? server.players().getOrCreate(sourceId)
                    : MagnetiteMob.byId(sourceId);
        }
        float yield = 1.0f / (float) power;
        boolean cancelled;
        if (source != null) {
            EntityExplodeEvent event = new EntityExplodeEvent(source,
                    at, blocks, yield, ExplosionResult.DESTROY);
            server.plugins().callEvent(event);
            cancelled = event.isCancelled();
            yield = event.getYield();
            blocks = event.blockList();
        } else {
            MagnetiteBlock origin = block((int) Math.floor(x), (int) Math.floor(y), (int) Math.floor(z));
            BlockExplodeEvent event = new BlockExplodeEvent(origin,
                    lost < 0 ? origin.getState() : origin.lostState(lost), blocks, yield, ExplosionResult.DESTROY);
            server.plugins().callEvent(event);
            cancelled = event.isCancelled();
            yield = event.getYield();
            blocks = event.blockList();
        }
        Wire.Writer out = new Wire.Writer().raw(new byte[] {cancelled ? CANCELLED : 0})
                .i64(Double.doubleToLongBits(yield)).i32(blocks.size());
        for (Block b : blocks) {
            out.i32(b.getX()).i32(b.getY()).i32(b.getZ());
        }
        return out.toBytes();
    }

    private static CreatureSpawnEvent.SpawnReason reason(int id) {
        return switch (id) {
            case 0 -> CreatureSpawnEvent.SpawnReason.NATURAL;
            case 1 -> CreatureSpawnEvent.SpawnReason.SPAWNER_EGG;
            case 2 -> CreatureSpawnEvent.SpawnReason.BREEDING;
            case 3 -> CreatureSpawnEvent.SpawnReason.COMMAND;
            case 4 -> CreatureSpawnEvent.SpawnReason.SPAWNER;
            case 5 -> CreatureSpawnEvent.SpawnReason.CUSTOM;
            case 6 -> CreatureSpawnEvent.SpawnReason.CHUNK_GEN;
            case 7 -> CreatureSpawnEvent.SpawnReason.DROWNED;
            case 8 -> CreatureSpawnEvent.SpawnReason.INFECTION;
            case 9 -> CreatureSpawnEvent.SpawnReason.CURED;
            case 10 -> CreatureSpawnEvent.SpawnReason.PIGLIN_ZOMBIFIED;
            case 11 -> CreatureSpawnEvent.SpawnReason.SHEARED;
            case 12 -> CreatureSpawnEvent.SpawnReason.METAMORPHOSIS;
            case 13 -> CreatureSpawnEvent.SpawnReason.FROZEN;
            case 14 -> CreatureSpawnEvent.SpawnReason.LIGHTNING;
            default -> CreatureSpawnEvent.SpawnReason.DEFAULT;
        };
    }

    // Result bit of a spawn by a spawner, the spawner event was cancelled.
    private static final byte SPAWNER_CANCELLED = 2;

    // Entity type, spawn reason, world, position and spawner. Result cancel or the spawner bit.
    private byte[] spawn(Wire.Reader in) {
        String type = in.text();
        int reason = in.i32();
        int dim = in.i32();
        double[] at = {Double.longBitsToDouble(in.i64()), Double.longBitsToDouble(in.i64()),
            Double.longBitsToDouble(in.i64())};
        Entity entity = MagnetiteMob.embryo(type, server.world(dim), at);
        if (entity == null) {
            return NONE;
        }
        // A spawner asks the spawner event first.
        if (in.hasMore()) {
            int x = in.i32();
            int y = in.i32();
            int z = in.i32();
            eventDim = dim;
            CreatureSpawner spawner =
                    block(x, y, z).getState() instanceof CreatureSpawner s ? s : null;
            SpawnerSpawnEvent event =
                    new SpawnerSpawnEvent(entity, spawner);
            server.plugins().callEvent(event);
            if (event.isCancelled()) {
                return new byte[] {SPAWNER_CANCELLED};
            }
        }
        if (entity instanceof LivingEntity living) {
            CreatureSpawnEvent event = new CreatureSpawnEvent(living,
                    reason(reason));
            server.plugins().callEvent(event);
            return flags(event.isCancelled());
        }
        EntitySpawnEvent event = new EntitySpawnEvent(entity);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    // Type, world, position and spawner. Result bit 2 skips the other tries.
    private byte[] preSpawnerSpawn(Wire.Reader in) {
        String type = in.text();
        int dim = in.i32();
        double x = Double.longBitsToDouble(in.i64());
        double y = Double.longBitsToDouble(in.i64());
        double z = Double.longBitsToDouble(in.i64());
        int bx = in.i32();
        int by = in.i32();
        int bz = in.i32();
        World world = server.world(dim);
        NamespacedKey key = NamespacedKey.fromString(type);
        EntityType kind = key == null ? null : Registry.ENTITY_TYPE.get(key);
        if (world == null || kind == null) {
            return NONE;
        }
        PreSpawnerSpawnEvent event =
                new PreSpawnerSpawnEvent(new Location(world, x, y, z), kind,
                        new Location(world, bx, by, bz));
        server.plugins().callEvent(event);
        if (!event.isCancelled()) {
            return NONE;
        }
        return new byte[] {(byte) (CANCELLED | (event.shouldAbortSpawn() ? ABORT_SPAWN : 0))};
    }

    private static ItemStack[] grid(Wire.Reader in) {
        ItemStack[] out = new ItemStack[in.i32()];
        for (int i = 0; i < out.length; i++) {
            out[i] = item(in);
        }
        return out;
    }

    // Player, menu code, slot, button, click mode, result, grid. Result cancel.
    private byte[] craft(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int code = in.i32();
        int slot = in.i32();
        int button = in.i32();
        int mode = in.i32();
        ItemStack result = item(in);
        ItemStack[] grid = grid(in);
        if (p == null) {
            return NONE;
        }
        CraftingInventory inv = CraftingView.of(code == 0, result, grid);
        InventoryView view = new MagnetiteInventoryView(p, inv, p.getInventory(), Component.empty());
        ClickType type = clickType(mode, button);
        CraftItemEvent event = new CraftItemEvent(null, view,
                InventoryType.SlotType.RESULT, slot, type, action(type, result, ItemStack.empty()));
        server.plugins().callEvent(event);
        return flags(event.isCancelled() || event.getResult() == Event.Result.DENY);
    }

    // Player, menu code, result, grid. Result bit 2 and the result item when a listener changed it.
    private byte[] prepareCraft(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int code = in.i32();
        ItemStack result = item(in);
        ItemStack[] grid = grid(in);
        if (p == null) {
            return NONE;
        }
        CraftingInventory inv = CraftingView.of(code == 0, result, grid);
        InventoryView view = new MagnetiteInventoryView(p, inv, p.getInventory(), Component.empty());
        server.plugins().callEvent(new PrepareItemCraftEvent(inv, view, false));
        ItemStack now = inv.getResult();
        if (now == null) {
            now = ItemStack.empty();
        }
        if (now.equals(result)) {
            return NONE;
        }
        return new Wire.Writer().raw(new byte[] {2}).bytes(ItemCodec.encode(now)).toBytes();
    }

    // World, furnace position, source and result. Result cancel and the result item.
    private byte[] furnaceSmelt(Wire.Reader in) {
        eventDim = in.i32();
        Block furnace = block(in.i32(), in.i32(), in.i32());
        ItemStack source = item(in);
        ItemStack result = item(in);
        FurnaceSmeltEvent event = new FurnaceSmeltEvent(furnace,
                source, result);
        server.plugins().callEvent(event);
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0})
                .bytes(ItemCodec.encode(event.getResult())).toBytes();
    }

    // World, furnace position, fuel and burn time. Result cancel and the burn time.
    private byte[] furnaceBurn(Wire.Reader in) {
        eventDim = in.i32();
        Block furnace = block(in.i32(), in.i32(), in.i32());
        ItemStack fuel = item(in);
        int ticks = in.i32();
        FurnaceBurnEvent event = new FurnaceBurnEvent(furnace,
                fuel, ticks);
        server.plugins().callEvent(event);
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0}).i32(event.getBurnTime())
                .toBytes();
    }

    // World, crafter position, result. Result cancel and the result item.
    private byte[] crafter(Wire.Reader in) {
        eventDim = in.i32();
        Block crafter = block(in.i32(), in.i32(), in.i32());
        ItemStack result = item(in);
        CrafterCraftEvent event = new CrafterCraftEvent(crafter, null,
                result);
        server.plugins().callEvent(event);
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0})
                .bytes(ItemCodec.encode(event.getResult())).toBytes();
    }

    // World, source and destination positions, whether the source moved it, the item. Result cancel and the item.
    private byte[] moveItem(Wire.Reader in) {
        int dim = in.i32();
        int[] from = {in.i32(), in.i32(), in.i32()};
        int[] to = {in.i32(), in.i32(), in.i32()};
        boolean bySource = in.i32() != 0;
        ItemStack stack = item(in);
        Inventory source = BlockInventories.of(dim, from[0], from[1], from[2], null);
        Inventory dest = BlockInventories.of(dim, to[0], to[1], to[2], null);
        if (source == null || dest == null) {
            return NONE;
        }
        InventoryMoveItemEvent event = new InventoryMoveItemEvent(
                source, stack, dest, bySource);
        server.plugins().callEvent(event);
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0})
                .bytes(ItemCodec.encode(event.getItem())).toBytes();
    }

    // Player and the bed position.
    private byte[] bedEnter(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        Block bed = block(in.i32(), in.i32(), in.i32());
        if (p == null) {
            return NONE;
        }
        BedTry attempt = BedTry.read(in);
        PlayerBedEnterEvent event = new PlayerBedEnterEvent(p, bed, attempt.result(), attempt);
        server.plugins().callEvent(event);
        return switch (event.useBed()) {
            case DENY -> flags(true);
            case ALLOW -> new byte[] {2};
            case DEFAULT -> NONE;
        };
    }

    // Player, bed position, what went wrong and whether the bed explodes.
    private byte[] bedFail(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        Block bed = block(in.i32(), in.i32(), in.i32());
        BedTry attempt = BedTry.read(in);
        boolean explodes = in.i32() != 0;
        if (p == null) {
            return NONE;
        }
        PlayerBedFailEnterEvent event = new PlayerBedFailEnterEvent(
                p, attempt.failReason(), bed, explodes, attempt.errorMessage(), attempt);
        server.plugins().callEvent(event);
        int bits = (event.isCancelled() ? CANCELLED : 0) | (event.getWillExplode() ? 2 : 0);
        Component message = event.getMessage();
        return new Wire.Writer().raw(new byte[] {(byte) bits})
                .text(message == null ? "" : Text.toJson(message)).toBytes();
    }

    // Player and the bed it gets out of.
    private byte[] bedLeave(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        Block bed = block(in.i32(), in.i32(), in.i32());
        if (p == null) {
            return NONE;
        }
        PlayerBedLeaveEvent event = new PlayerBedLeaveEvent(p, bed, true);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    // Player, what changed and its new value.
    private byte[] pose(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int what = in.i32();
        int value = in.i32();
        if (p == null) {
            return NONE;
        }
        Event event = switch (what) {
            case 0 -> new EntityToggleGlideEvent(p, value != 0);
            case 1 -> new EntityToggleSwimEvent(p, value != 0);
            default -> new EntityPoseChangeEvent(p, Pose.values()[value]);
        };
        server.plugins().callEvent(event);
        return flags(event instanceof Cancellable c && c.isCancelled());
    }

    // Player and the world it left.
    private byte[] changedWorld(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        World from = server.world(in.i32());
        if (p != null) {
            Worlds.changed(p.getEntityId());
            server.plugins().callEvent(new PlayerChangedWorldEvent(p, from));
        }
        return NONE;
    }

    // Player, from and to world, portal kind then the target position.
    private byte[] portal(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        World from = server.world(in.i32());
        World to = server.world(in.i32());
        int kind = in.i32();
        double x = Double.longBitsToDouble(in.i64());
        double y = Double.longBitsToDouble(in.i64());
        double z = Double.longBitsToDouble(in.i64());
        if (p == null) {
            return NONE;
        }
        PlayerTeleportEvent.TeleportCause cause = kind == 0
                ? PlayerTeleportEvent.TeleportCause.NETHER_PORTAL
                : kind == 1 ? PlayerTeleportEvent.TeleportCause.END_PORTAL
                        : PlayerTeleportEvent.TeleportCause.END_GATEWAY;
        PlayerPortalEvent event = new PlayerPortalEvent(p,
                p.getLocation().clone(), new Location(to, x, y, z), cause);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    // Player, cause, then from and to locations. Result bit 2 when a listener moved the target.
    private byte[] teleport(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int cause = in.i32();
        Location from = location(server.world(in.i32()), in);
        Location to = location(server.world(in.i32()), in);
        if (p == null) {
            return NONE;
        }
        PlayerTeleportEvent.TeleportCause why = switch (cause) {
            case 0 -> PlayerTeleportEvent.TeleportCause.COMMAND;
            case 1 -> PlayerTeleportEvent.TeleportCause.ENDER_PEARL;
            case 2 -> PlayerTeleportEvent.TeleportCause.CONSUMABLE_EFFECT;
            case 3 -> PlayerTeleportEvent.TeleportCause.SPECTATE;
            default -> PlayerTeleportEvent.TeleportCause.UNKNOWN;
        };
        PlayerTeleportEvent event = new PlayerTeleportEvent(p, from,
                to.clone(), why, Set.of());
        server.plugins().callEvent(event);
        if (event.isCancelled()) {
            return flags(true);
        }
        Location result = event.getTo();
        if (result.equals(to)) {
            return NONE;
        }
        int target = result.getWorld() instanceof MagnetiteWorld w ? w.rustId() : 0;
        Wire.Writer out = new Wire.Writer().raw(new byte[] {2}).i32(target);
        for (double v : new double[] {result.getX(), result.getY(), result.getZ(), result.getYaw(), result.getPitch()}) {
            out.i64(Double.doubleToLongBits(v));
        }
        return out.toBytes();
    }

    // Player and client options, which Rust stores afterwards.
    private byte[] clientOptions(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        String locale = in.text();
        int view = in.i32();
        int chat = in.i32();
        boolean colors = in.i32() != 0;
        int skin = in.i32();
        int hand = in.i32();
        boolean filtering = in.i32() != 0;
        boolean listings = in.i32() != 0;
        int particles = in.i32();
        if (p != null) {
            server.plugins().callEvent(new PlayerClientOptionsChangeEvent(p,
                    ClientOptions.all(locale, view, chat, colors, skin, hand, filtering,
                            listings, particles)));
        }
        return NONE;
    }

    private static Location location(World world, Wire.Reader in) {
        double x = Double.longBitsToDouble(in.i64());
        double y = Double.longBitsToDouble(in.i64());
        double z = Double.longBitsToDouble(in.i64());
        float yaw = (float) Double.longBitsToDouble(in.i64());
        float pitch = (float) Double.longBitsToDouble(in.i64());
        return new Location(world, x, y, z, yaw, pitch);
    }

    // A data pack reload runs COMMANDS again with the reload cause.
    private byte[] dataReload() {
        server.commands().reload();
        server.plugins().callEvent(new ServerResourcesReloadedEvent(
                ServerResourcesReloadedEvent.Cause.COMMAND));
        return NONE;
    }

    // Each world fires its own save event.
    private byte[] worldSave(Wire.Reader in) {
        World world = server.world(in.hasMore() ? in.i32() : 0);
        server.plugins().callEvent(new WorldSaveEvent(world));
        return NONE;
    }

    // Chunk x and z, the new chunk flag, then the world index.
    private byte[] chunk(Wire.Reader in, boolean load) {
        int x = in.i32();
        int z = in.i32();
        boolean fresh = in.i32() != 0;
        Chunk chunk = server.world(in.hasMore() ? in.i32() : 0).getChunkAt(x, z);
        if (load) {
            server.plugins().callEvent(new ChunkLoadEvent(chunk, fresh));
        } else {
            server.plugins().callEvent(new ChunkUnloadEvent(chunk));
        }
        return NONE;
    }

    // A chunk generated just now runs the old block populators, then the event.
    private byte[] populate(Wire.Reader in) {
        World world = server.world(in.i32());
        Chunk chunk = world.getChunkAt(in.i32(), in.i32());
        GeneratorHost.populateLoaded(world, chunk);
        server.plugins().callEvent(new ChunkPopulateEvent(chunk));
        return NONE;
    }

    // Choice id and stack. Bit 2 when the plugin predicate takes the stack.
    private byte[] recipeChoice(Wire.Reader in) {
        int id = in.i32();
        ItemStack stack = item(in);
        return new byte[] {(byte) (ServerRecipes.testPredicate(id, stack) ? 2 : 0)};
    }

    // Block, old and new power. Result the power to use.
    private byte[] redstone(Wire.Reader in) {
        eventDim = in.i32();
        Block block = block(in.i32(), in.i32(), in.i32());
        int old = in.i32();
        int now = in.i32();
        BlockRedstoneEvent event = new BlockRedstoneEvent(block, old, now);
        server.plugins().callEvent(event);
        return new Wire.Writer().raw(NONE_FLAG).i32(event.getNewCurrent()).toBytes();
    }

    private byte[] fromTo(Wire.Reader in) {
        eventDim = in.i32();
        Block from = block(in.i32(), in.i32(), in.i32());
        Block to = block(in.i32(), in.i32(), in.i32());
        BlockFromToEvent event = new BlockFromToEvent(from, to);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    private byte[] burn(Wire.Reader in) {
        eventDim = in.i32();
        Block block = block(in.i32(), in.i32(), in.i32());
        Block igniter = block(in.i32(), in.i32(), in.i32());
        BlockBurnEvent event = new BlockBurnEvent(block, igniter);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    private byte[] decay(Wire.Reader in) {
        eventDim = in.i32();
        LeavesDecayEvent event = new LeavesDecayEvent(
                block(in.i32(), in.i32(), in.i32()));
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    // Piston block, direction id, extend flag, moved block count then positions.
    private byte[] piston(Wire.Reader in) {
        eventDim = in.i32();
        Block piston = block(in.i32(), in.i32(), in.i32());
        BlockFace face = face(in.i32());
        boolean extend = in.i32() != 0;
        int n = in.i32();
        List<Block> moved = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            moved.add(block(in.i32(), in.i32(), in.i32()));
        }
        BlockPistonEvent event = extend
                ? new BlockPistonExtendEvent(piston, moved, face)
                : new BlockPistonRetractEvent(piston, moved, face);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    // Victim, hit source, damage bits. Result cancel then final damage bits.
    private byte[] entityDamage(Wire.Reader in) {
        MagnetitePlayer victim = player(in.i32());
        Hit hit = hit(in);
        double amount = Double.longBitsToDouble(in.i64());
        if (victim == null) {
            return NONE;
        }
        EntityDamageEvent event = hit.event(victim, amount);
        callHit(event, hit);
        if (!event.isCancelled()) {
            victim.setLastDamageCause(event);
        }
        return new Wire.Writer().raw(new byte[] {event.isCancelled() ? CANCELLED : 0})
                .i64(Double.doubleToLongBits(event.getFinalDamage())).toBytes();
    }

    // Player, hit source, message, experience, keep flag and drops. Result bits keep inventory and level.
    private byte[] death(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        Hit hit = hit(in);
        String message = in.text();
        int exp = in.i32();
        boolean keep = in.i32() != 0;
        int n = in.i32();
        List<ItemStack> drops = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            ItemStack stack = item(in);
            if (!stack.getType().isAir()) {
                drops.add(stack);
            }
        }
        if (p == null) {
            return NONE;
        }
        Component msg = message.isEmpty() ? null : Text.fromJson(message);
        PlayerDeathEvent event = new PlayerDeathEvent(p, hit.source(), drops, exp, msg, keep);
        callHit(event, hit);
        int bits = 0;
        if (event.getKeepInventory()) {
            bits |= 2;
        }
        if (event.getKeepLevel()) {
            bits |= 4;
        }
        Component result = event.deathMessage();
        Wire.Writer out = new Wire.Writer().raw(new byte[] {(byte) bits}).i32(event.getDroppedExp())
                .text(result == null ? "" : Text.toJson(result));
        List<ItemStack> finalDrops = new ArrayList<>();
        for (ItemStack stack : event.getDrops()) {
            if (stack != null && !stack.getType().isAir()) {
                finalDrops.add(stack);
            }
        }
        out.i32(finalDrops.size());
        for (ItemStack stack : finalDrops) {
            out.bytes(ItemCodec.encode(stack));
        }
        return out.toBytes();
    }

    // Result bit 2 when a listener moved the respawn point, then its three doubles.
    private byte[] respawn(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        double x = Double.longBitsToDouble(in.i64());
        double y = Double.longBitsToDouble(in.i64());
        double z = Double.longBitsToDouble(in.i64());
        boolean bed = in.i32() != 0;
        if (p == null) {
            return NONE;
        }
        Location at = new Location(server.world(), x, y, z);
        PlayerRespawnEvent event = new PlayerRespawnEvent(p, at, bed, false, false,
                PlayerRespawnEvent.RespawnReason.DEATH);
        server.plugins().callEvent(event);
        Location to = event.getRespawnLocation();
        boolean moved = to.getX() != x || to.getY() != y || to.getZ() != z;
        Wire.Writer out = new Wire.Writer().raw(new byte[] {moved ? (byte) 2 : 0});
        out.i64(Double.doubleToLongBits(to.getX())).i64(Double.doubleToLongBits(to.getY()))
                .i64(Double.doubleToLongBits(to.getZ()));
        return out.toBytes();
    }

    // Menus

    private static byte[][] slots(Wire.Reader in) {
        int n = in.i32();
        byte[][] out = new byte[Math.max(n, 0)][];
        for (int i = 0; i < out.length; i++) {
            out[i] = in.bytes();
        }
        return out;
    }

    private InventoryView viewOf(MagnetitePlayer p, boolean plugin, int code, byte[][] own) {
        InventoryView open = p.shownView();
        Inventory openTop = MenuViews.base(open.getTopInventory());
        if (plugin && openTop instanceof MagnetiteInventory inv && inv.menu() != null) {
            // A menu that opens again already has newer contents than the window that closes.
            if (open == p.getOpenInventory() || !p.shows(inv)) {
                inv.menu().receive(own);
            }
            return open;
        }
        // The typed view of the open menu.
        if (open instanceof MenuViews.Linked linked && linked.code() == code) {
            return linked;
        }
        if (code != 0 && MenuViews.menuNameOf(code) != null) {
            return MenuViews.world(p, code, Component.empty(), own, null);
        }
        // A menu Rust owns shows as a plain inventory with the contents it sent.
        InventoryType type = switch (code) {
            case 100 -> InventoryType.DISPENSER;
            case 101 -> InventoryType.HOPPER;
            case 102 -> InventoryType.SHULKER_BOX;
            case PluginMenu.JUKEBOX_CODE -> InventoryType.CHEST;
            case 0 -> InventoryType.CRAFTING;
            default -> InventoryType.CHEST;
        };
        int size = own.length == 0 ? type.getDefaultSize() : own.length;
        MenuType menuType = code == PluginMenu.JUKEBOX_CODE ? MenuType.JUKEBOX : null;
        Inventory top = type == InventoryType.CHEST ? server.createInventory(null, Math.max(9, size - size % 9))
                : server.createInventory(null, type);
        for (int i = 0; i < own.length && i < top.getSize(); i++) {
            ItemStack stack = ItemCodec.decode(own[i]);
            if (stack != null) {
                top.setItem(i, stack);
            }
        }
        return new MagnetiteInventoryView(p, top, p.getInventory(), Component.empty(), menuType);
    }

    // Plugin flag, window code, slot, button, click mode, own slots, clicked item and cursor.
    private byte[] click(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        boolean plugin = in.i32() != 0;
        int code = in.i32();
        int slot = in.i32();
        int button = in.i32();
        int mode = in.i32();
        byte[][] own = slots(in);
        ItemStack clicked = item(in);
        ItemStack cursor = item(in);
        if (p == null) {
            return NONE;
        }
        InventoryView view = viewOf(p, plugin, code, own);
        ClickType type = clickType(mode, button);
        InventoryAction action = action(type, clicked, cursor);
        InventoryType.SlotType slotType = slot < 0 ? InventoryType.SlotType.OUTSIDE : view.getSlotType(slot);
        InventoryClickEvent event = new InventoryClickEvent(view, slotType, slot, type, action,
                mode == 2 ? button : -1);
        server.plugins().callEvent(event);
        return flags(event.isCancelled() || event.getResult() == Event.Result.DENY);
    }

    // The menu, then what the drag leaves. Bit 2 when a listener set another carried item, which follows.
    private byte[] drag(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        boolean plugin = in.i32() != 0;
        int code = in.i32();
        byte[][] own = slots(in);
        boolean single = in.i32() != 0;
        ItemStack before = item(in);
        ItemStack after = item(in);
        Map<Integer, ItemStack> stacks = new LinkedHashMap<>();
        for (int n = in.i32(); n > 0; n--) {
            int slot = in.i32();
            stacks.put(slot, item(in));
        }
        if (p == null) {
            return NONE;
        }
        InventoryDragEvent event = new InventoryDragEvent(viewOf(p, plugin, code, own),
                after.isEmpty() ? null : after.clone(), before, single, stacks);
        server.plugins().callEvent(event);
        if (event.isCancelled() || event.getResult() == Event.Result.DENY) {
            return flags(true);
        }
        ItemStack left = event.getCursor() == null ? ItemStack.empty() : event.getCursor();
        if (left.equals(after)) {
            return NONE;
        }
        return EventIn.result(false, 2).bytes(ItemCodec.encode(left)).toBytes();
    }

    private static ClickType clickType(int mode, int button) {
        return switch (mode) {
            case 0 -> button == 0 ? ClickType.LEFT : ClickType.RIGHT;
            case 1 -> button == 0 ? ClickType.SHIFT_LEFT : ClickType.SHIFT_RIGHT;
            case 2 -> button == 40 ? ClickType.SWAP_OFFHAND : ClickType.NUMBER_KEY;
            case 3 -> ClickType.MIDDLE;
            case 4 -> button == 0 ? ClickType.DROP : ClickType.CONTROL_DROP;
            case 6 -> ClickType.DOUBLE_CLICK;
            default -> ClickType.UNKNOWN;
        };
    }

    private static InventoryAction action(ClickType type, ItemStack clicked, ItemStack cursor) {
        boolean slotEmpty = clicked.getType().isAir();
        boolean cursorEmpty = cursor.getType().isAir();
        return switch (type) {
            case SHIFT_LEFT, SHIFT_RIGHT -> InventoryAction.MOVE_TO_OTHER_INVENTORY;
            case DROP -> InventoryAction.DROP_ONE_SLOT;
            case CONTROL_DROP -> InventoryAction.DROP_ALL_SLOT;
            case NUMBER_KEY -> InventoryAction.HOTBAR_SWAP;
            case DOUBLE_CLICK -> InventoryAction.COLLECT_TO_CURSOR;
            case LEFT -> slotEmpty && cursorEmpty ? InventoryAction.NOTHING
                    : slotEmpty ? InventoryAction.PLACE_ALL
                    : cursorEmpty ? InventoryAction.PICKUP_ALL : InventoryAction.SWAP_WITH_CURSOR;
            case RIGHT -> slotEmpty && cursorEmpty ? InventoryAction.NOTHING
                    : slotEmpty ? InventoryAction.PLACE_ONE
                    : cursorEmpty ? InventoryAction.PICKUP_HALF : InventoryAction.SWAP_WITH_CURSOR;
            default -> InventoryAction.UNKNOWN;
        };
    }

    private byte[] close(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        boolean plugin = in.i32() != 0;
        int code = in.i32();
        byte[][] own = slots(in);
        InventoryCloseEvent.Reason reason = CloseReasons.of(in.hasMore() ? in.i32() : 0);
        if (p == null) {
            return NONE;
        }
        InventoryView view = viewOf(p, plugin, code, own);
        server.plugins().callEvent(new InventoryCloseEvent(view, reason));
        p.viewClosed(view);
        return NONE;
    }

    // A menu about to open, window code, title as JSON, slots and the block behind it.
    private byte[] open(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        int code = in.i32();
        String title = in.text();
        byte[][] own = slots(in);
        int mode = in.hasMore() ? in.i32() : 0;
        int[] at = mode == 0 ? new int[3] : new int[] {in.i32(), in.i32(), in.i32()};
        if (p == null) {
            return NONE;
        }
        Component shownTitle = title.isEmpty() ? Component.empty() : Text.fromJson(title);
        // A view a plugin built and opened through Rust is the view of its open event.
        InventoryView pending = p.pendingView(code);
        InventoryView shown;
        if (pending != null) {
            shown = pending;
        } else if (MenuViews.menuNameOf(code) != null) {
            MenuViews.State block = new MenuViews.State(0, 0,
                    code, title, mode, at[0], at[1], at[2], 0, new int[0], new int[0], new String[0]);
            MenuViews.Linked made = MenuViews.world(p, code,
                    shownTitle, own, block);
            made.adoptNext();
            shown = made;
        } else {
            InventoryView view = viewOf(p, false, code, own);
            shown = new MagnetiteInventoryView(p, view.getTopInventory(), p.getInventory(), shownTitle, view.getMenuType());
        }
        InventoryOpenEvent event = new InventoryOpenEvent(shown);
        server.plugins().callEvent(event);
        if (event.isCancelled()) {
            if (pending != null) {
                p.viewChanged(null);
            }
            return flags(true);
        }
        if (pending == null) {
            p.viewChanged(shown);
        }
        return flags(false);
    }

    // Player, advancement, criterion and whether the revoke undoes the advancement.
    private byte[] advancementRevoke(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        NamespacedKey key = NamespacedKey.fromString(in.text());
        String criterion = in.text();
        boolean undone = in.i32() != 0;
        Advancement adv = key == null ? null : server.getAdvancement(key);
        if (p == null || adv == null) {
            return NONE;
        }
        PlayerAdvancementCriterionRevokeEvent event =
                new PlayerAdvancementCriterionRevokeEvent(p, adv, criterion);
        server.plugins().callEvent(event);
        if (event.isCancelled()) {
            return flags(true);
        }
        if (undone) {
            server.plugins().callEvent(new PlayerAdvancementRevokeEvent(p, adv));
        }
        return flags(false);
    }

    // Player, advancement and criterion, fired after the grant.
    private byte[] advancementGrant(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        NamespacedKey key = NamespacedKey.fromString(in.text());
        String criterion = in.text();
        Advancement adv = key == null ? null : server.getAdvancement(key);
        if (p == null || adv == null) {
            return NONE;
        }
        PlayerAdvancementCriterionGrantEvent event =
                new PlayerAdvancementCriterionGrantEvent(p, adv, criterion);
        server.plugins().callEvent(event);
        return flags(event.isCancelled());
    }

    // Player, window, active offer or minus one and the result.
    private byte[] tradeResult(Wire.Reader in) {
        MagnetitePlayer p = player(in.i32());
        in.i32();
        int offer = in.i32();
        ItemStack result = item(in);
        if (p == null || !(p.getOpenInventory() instanceof MerchantView view)) {
            return NONE;
        }
        MerchantRecipe recipe = null;
        try {
            List<MerchantRecipe> recipes = view.getMerchant().getRecipes();
            recipe = offer >= 0 && offer < recipes.size() ? recipes.get(offer) : null;
        } catch (IllegalStateException e) {
            // A merchant that is gone has no recipe to show.
        }
        server.plugins().callEvent(new TradeResultUpdateEvent(view, recipe,
                result.getType().isAir() ? null : result));
        return NONE;
    }

    /** A dropped item stack for events, a thin entity view with the item and a position. */
    private static final class DroppedItem {
        static Item of(World world, Location at, ItemStack stack) {
            UUID id = UUID.randomUUID();
            return (Item) Proxy.newProxyInstance(Item.class.getClassLoader(),
                    new Class<?>[] {Item.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getItemStack" -> stack;
                        case "getLocation" -> at.clone();
                        case "getWorld" -> world;
                        case "getUniqueId" -> id;
                        case "getEntityId" -> -1;
                        case "getType" -> EntityType.ITEM;
                        case "isValid" -> true;
                        case "isDead" -> false;
                        case "hashCode" -> id.hashCode();
                        case "equals" -> proxy == args[0];
                        case "toString" -> "DroppedItem{" + stack + "}";
                        default -> throw new UnsupportedOperationException("Item." + method.getName());
                    });
        }
    }
}
