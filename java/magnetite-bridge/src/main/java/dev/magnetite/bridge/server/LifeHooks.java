package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.entity.EntityAddToWorldEvent;
import com.destroystokyo.paper.event.entity.EntityKnockbackByEntityEvent;
import com.destroystokyo.paper.event.entity.EntityRemoveFromWorldEvent;
import com.destroystokyo.paper.event.player.PlayerPostRespawnEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.KeyInput;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.event.entity.EntityDyeEvent;
import io.papermc.paper.event.entity.EntityKnockbackEvent;
import io.papermc.paper.event.entity.EntityPushedByEntityAttackEvent;
import io.papermc.paper.event.player.PlayerItemCooldownEvent;
import io.papermc.paper.event.player.PlayerItemGroupCooldownEvent;
import io.papermc.paper.event.player.PlayerPickBlockEvent;
import io.papermc.paper.event.player.PlayerPickEntityEvent;
import io.papermc.paper.event.player.PlayerPickItemEvent;
import io.papermc.paper.event.player.PrePlayerAttackEntityEvent;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.DyeColor;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Item;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Sheep;
import org.bukkit.event.block.BlockDropItemEvent;
import org.bukkit.event.entity.EntityUnleashEvent.UnleashReason;
import org.bukkit.event.entity.EntityUnleashEvent;
import org.bukkit.event.entity.PlayerLeashEntityEvent;
import org.bukkit.event.entity.SheepDyeWoolEvent;
import org.bukkit.event.player.PlayerInputEvent;
import org.bukkit.event.player.PlayerRespawnEvent.RespawnReason;
import org.bukkit.event.player.PlayerRiptideEvent;
import org.bukkit.event.player.PlayerUnleashEntityEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Events about entities that join a world and what players do with them. */
@SuppressWarnings({"deprecation", "removal"})
final class LifeHooks {

    static final int ADD_TO_WORLD = 161;
    static final int REMOVE_FROM_WORLD = 162;
    static final int KNOCKBACK = 163;
    static final int LEASH = 164;
    static final int UNLEASH = 165;
    static final int DYE = 166;
    static final int INPUT = 167;
    static final int POST_RESPAWN = 168;
    static final int BLOCK_DROPS = 169;
    static final int RIPTIDE = 170;
    static final int PRE_ATTACK = 171;
    static final int PICK = 172;
    static final int COOLDOWN = 173;

    private LifeHooks() {
    }

    static void add() {
        Hooks.on(ADD_TO_WORLD, "ADD_TO_WORLD", LifeHooks::added, EntityAddToWorldEvent::getHandlerList);
        Hooks.on(REMOVE_FROM_WORLD, "REMOVE_FROM_WORLD", LifeHooks::removed,
                EntityRemoveFromWorldEvent::getHandlerList);
        Hooks.on(KNOCKBACK, "KNOCKBACK", LifeHooks::knockback,
                org.bukkit.event.entity.EntityKnockbackEvent::getHandlerList, EntityKnockbackEvent::getHandlerList);
        Hooks.on(LEASH, "LEASH", LifeHooks::leash, PlayerLeashEntityEvent::getHandlerList);
        Hooks.on(UNLEASH, "UNLEASH", LifeHooks::unleash, EntityUnleashEvent::getHandlerList);
        Hooks.on(DYE, "DYE", LifeHooks::dye, EntityDyeEvent::getHandlerList);
        Hooks.on(INPUT, "INPUT", LifeHooks::input, PlayerInputEvent::getHandlerList);
        Hooks.on(POST_RESPAWN, "POST_RESPAWN", LifeHooks::respawned, PlayerPostRespawnEvent::getHandlerList);
        Hooks.on(BLOCK_DROPS, "BLOCK_DROPS", LifeHooks::blockDrops, BlockDropItemEvent::getHandlerList);
        Hooks.on(RIPTIDE, "RIPTIDE", LifeHooks::riptide, PlayerRiptideEvent::getHandlerList);
        Hooks.on(PRE_ATTACK, "PRE_ATTACK", LifeHooks::attack, PrePlayerAttackEntityEvent::getHandlerList);
        Hooks.on(PICK, "PICK", LifeHooks::pick, PlayerPickItemEvent::getHandlerList);
        Hooks.on(COOLDOWN, "COOLDOWN", LifeHooks::cooldown, PlayerItemGroupCooldownEvent::getHandlerList);
    }

    private static byte[] added(EventIn in) {
        Entity entity = in.entity();
        if (entity != null) {
            Hooks.call(in, new EntityAddToWorldEvent(entity, in.world));
        }
        return Hooks.NONE;
    }

    private static byte[] removed(EventIn in) {
        Entity entity = in.entity();
        if (entity != null) {
            Hooks.call(in, new EntityRemoveFromWorldEvent(entity, in.world));
        }
        return Hooks.NONE;
    }

    // The Bukkit event decides first and the Paper event sees its result.
    private static byte[] knockback(EventIn in) {
        Entity entity = in.entity();
        Entity by = in.byId(in.i32());
        EntityKnockbackEvent.Cause cause = EventIn.named(EntityKnockbackEvent.Cause.class, in.text(),
                EntityKnockbackEvent.Cause.UNKNOWN);
        double strength = in.f64();
        Vector push = new Vector(in.f64(), in.f64(), in.f64());
        Entity via = in.byId(in.i32());
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityKnockbackEvent event;
        if (entity instanceof LivingEntity living && cause != EntityKnockbackEvent.Cause.PUSH) {
            Vector now = living.getVelocity();
            var old = old(living, via != null ? via : by, cause.name(), strength, push, now.clone().add(push));
            Hooks.call(in, old);
            Vector left = old.getFinalKnockback().subtract(now);
            event = by != null ? new EntityKnockbackByEntityEvent(living, by, cause, (float) strength, left)
                    : new EntityKnockbackEvent(living, cause, left);
            event.setCancelled(old.isCancelled());
        } else if (by != null) {
            event = new EntityPushedByEntityAttackEvent(entity, cause, by, push);
        } else {
            event = new EntityKnockbackEvent(entity, cause, push);
        }
        Hooks.call(in, event);
        Vector left = event.getKnockback();
        Wire.Writer out = EventIn.result(event.isCancelled());
        return EventIn.dbl(EventIn.dbl(EventIn.dbl(out, left.getX()), left.getY()), left.getZ()).toBytes();
    }

    private static org.bukkit.event.entity.EntityKnockbackEvent old(LivingEntity entity, @Nullable Entity by,
            String name, double strength, Vector push, Vector after) {
        var cause = EventIn.named(org.bukkit.event.entity.EntityKnockbackEvent.KnockbackCause.class, name,
                org.bukkit.event.entity.EntityKnockbackEvent.KnockbackCause.UNKNOWN);
        return by != null
                ? new org.bukkit.event.entity.EntityKnockbackByEntityEvent(entity, by, cause, strength, push, after)
                : new org.bukkit.event.entity.EntityKnockbackEvent(entity, cause, strength, push, after);
    }

    private static EquipmentSlot hand(EventIn in) {
        return in.i32() == 0 ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
    }

    private static byte[] leash(EventIn in) {
        Entity entity = in.entity();
        Entity holder = in.entity();
        MagnetitePlayer player = in.player(in.i32());
        EquipmentSlot hand = hand(in);
        if (entity == null || holder == null || player == null) {
            return Hooks.NONE;
        }
        PlayerLeashEntityEvent event = Hooks.call(in,
                new PlayerLeashEntityEvent(entity, holder, player, hand));
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Answers whether the lead drops.
    private static byte[] unleash(EventIn in) {
        Entity entity = in.entity();
        UnleashReason reason = EventIn.named(UnleashReason.class, in.text(), UnleashReason.UNKNOWN);
        MagnetitePlayer player = in.player(in.i32());
        boolean drop = in.flag();
        EquipmentSlot hand = hand(in);
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityUnleashEvent event = Hooks.call(in, player != null
                ? new PlayerUnleashEntityEvent(entity, player, hand, drop)
                : new EntityUnleashEvent(entity, reason, drop));
        return EventIn.result(event.isCancelled()).i32(event.isDropLeash() ? 1 : 0).toBytes();
    }

    // Answers the color to use.
    private static byte[] dye(EventIn in) {
        Entity entity = in.entity();
        MagnetitePlayer player = in.player(in.i32());
        DyeColor color = DyeColor.values()[in.i32()];
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityDyeEvent event = Hooks.call(in, entity instanceof Sheep sheep ? new SheepDyeWoolEvent(sheep, color, player)
                : new EntityDyeEvent(entity, color, player));
        return EventIn.result(event.isCancelled()).i32(event.getColor().ordinal()).toBytes();
    }

    private static byte[] input(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        int keys = in.i32();
        if (player != null) {
            Hooks.call(in, new PlayerInputEvent(player, new KeyInput(keys)));
        }
        return Hooks.NONE;
    }

    private static byte[] respawned(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        World world = in.server.world(in.i32());
        double[] at = in.vec();
        Location place = new Location(world, at[0], at[1], at[2], (float) in.f64(), (float) in.f64());
        boolean bed = in.flag();
        boolean anchor = in.flag();
        RespawnReason reason = EventIn.named(RespawnReason.class, in.text(), RespawnReason.DEATH);
        if (player != null) {
            Hooks.call(in, new PlayerPostRespawnEvent(player, place, bed, anchor, false, reason));
        }
        return Hooks.NONE;
    }

    // Answers the items to spawn with their stacks.
    private static byte[] blockDrops(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Block block = in.block();
        BlockState before = in.state(block, in.i32());
        List<EventItem> held = new ArrayList<>();
        List<Item> items = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            EventItem item = EventItem.of(in.entity(), in.item());
            if (item != null) {
                held.add(item);
                items.add(item.view());
            }
        }
        if (player == null) {
            return Hooks.NONE;
        }
        BlockDropItemEvent event = Hooks.call(in, new BlockDropItemEvent(block, before, player, items));
        Wire.Writer out = EventIn.result(event.isCancelled()).i32(event.getItems().size());
        for (Item item : event.getItems()) {
            out.i32(item.getEntityId()).bytes(ItemCodec.encode(item.getItemStack()));
        }
        held.forEach(EventItem::answer);
        return out.toBytes();
    }

    private static byte[] riptide(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        ItemStack item = in.item();
        Vector speed = new Vector(in.f64(), in.f64(), in.f64());
        if (player == null) {
            return Hooks.NONE;
        }
        PlayerRiptideEvent event = Hooks.call(in, new PlayerRiptideEvent(player, item, speed));
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] attack(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity victim = in.entity();
        boolean hits = in.flag();
        if (player == null || victim == null) {
            return Hooks.NONE;
        }
        PrePlayerAttackEntityEvent event = Hooks.call(in, new PrePlayerAttackEntityEvent(player, victim, hits));
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Answers the hotbar slot to fill and the slot that holds the item.
    private static byte[] pick(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        boolean isBlock = in.i32() == 0;
        Block block = isBlock ? in.block() : null;
        Entity entity = isBlock ? null : in.entity();
        ItemStack item = in.item();
        boolean data = in.flag();
        int target = in.i32();
        int source = in.i32();
        PlayerPickItemEvent event;
        if (player != null && block != null) {
            event = new PlayerPickBlockEvent(player, block, item, data, target, source);
        } else if (player != null && entity != null) {
            event = new PlayerPickEntityEvent(player, entity, item, data, target, source);
        } else {
            return Hooks.NONE;
        }
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).i32(event.getTargetSlot()).i32(event.getSourceSlot()).toBytes();
    }

    // Answers the ticks to wait.
    private static byte[] cooldown(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        NamespacedKey item = NamespacedKey.fromString(in.text());
        NamespacedKey group = NamespacedKey.fromString(in.text());
        int ticks = in.i32();
        if (player == null || group == null) {
            return Hooks.NONE;
        }
        Material type = item == null ? null : Registry.MATERIAL.get(item);
        PlayerItemGroupCooldownEvent event = Hooks.call(in, type == null
                ? new PlayerItemGroupCooldownEvent(player, group, ticks)
                : new PlayerItemCooldownEvent(player, type, group, ticks));
        return EventIn.result(event.isCancelled()).i32(event.getCooldown()).toBytes();
    }
}
