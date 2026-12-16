package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.entity.ProjectileCollideEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.AbstractCubeMob;
import org.bukkit.entity.AbstractVillager;
import org.bukkit.entity.AnimalTamer;
import org.bukkit.entity.AreaEffectCloud;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Item;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Piglin;
import org.bukkit.entity.Player;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.ThrownPotion;
import org.bukkit.event.Event;
import org.bukkit.event.entity.AreaEffectCloudApplyEvent;
import org.bukkit.event.entity.EntityAirChangeEvent;
import org.bukkit.event.entity.EntityBreakDoorEvent;
import org.bukkit.event.entity.EntityBreedEvent;
import org.bukkit.event.entity.EntityChangeBlockEvent;
import org.bukkit.event.entity.EntityCombustByBlockEvent;
import org.bukkit.event.entity.EntityCombustByEntityEvent;
import org.bukkit.event.entity.EntityCombustEvent;
import org.bukkit.event.entity.EntityDropItemEvent;
import org.bukkit.event.entity.EntityPickupItemEvent;
import org.bukkit.event.entity.EntityPotionEffectEvent;
import org.bukkit.event.entity.EntityRegainHealthEvent;
import org.bukkit.event.entity.EntityShootBowEvent;
import org.bukkit.event.entity.EntityTameEvent;
import org.bukkit.event.entity.EntityTargetEvent;
import org.bukkit.event.entity.EntityTargetLivingEntityEvent;
import org.bukkit.event.entity.EntityTeleportEvent;
import org.bukkit.event.entity.EntityTransformEvent;
import org.bukkit.event.entity.ExplosionPrimeEvent;
import org.bukkit.event.entity.ItemDespawnEvent;
import org.bukkit.event.entity.ItemMergeEvent;
import org.bukkit.event.entity.ItemSpawnEvent;
import org.bukkit.event.entity.LingeringPotionSplashEvent;
import org.bukkit.event.entity.PiglinBarterEvent;
import org.bukkit.event.entity.PotionSplashEvent;
import org.bukkit.event.entity.ProjectileHitEvent;
import org.bukkit.event.entity.ProjectileLaunchEvent;
import org.bukkit.event.entity.SlimeSplitEvent;
import org.bukkit.event.entity.VillagerAcquireTradeEvent;
import org.bukkit.event.entity.VillagerReplenishTradeEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.projectiles.ProjectileSource;
import org.jspecify.annotations.Nullable;

/** Entity events 113 to 131. */
@SuppressWarnings({"deprecation", "removal"})
final class EntityHookEvents {

    private static final byte[] NONE = new byte[0];

    private EntityHookEvents() {
    }

    static byte[] handle(MagnetiteServer server, GameEvent kind, byte[] payload) {
        EventIn e = new EventIn(server, payload);
        return switch (kind) {
            case ENTITY_TARGET -> target(e);
            case ENTITY_CHANGE_BLOCK -> changeBlock(e);
            case REGAIN_HEALTH -> regain(e);
            case SHOOT_BOW -> shootBow(e);
            case PROJECTILE_LAUNCH -> launch(e);
            case PROJECTILE_HIT -> hit(e);
            case ENTITY_TELEPORT -> teleport(e);
            case COMBUST -> combust(e);
            case POTION_EFFECT -> effect(e);
            case POTION_SPLASH -> splash(e);
            case BREED_TAME -> breedTame(e);
            case ITEM_SPAWN -> itemSpawn(e);
            case ITEM_DESPAWN -> itemDespawn(e);
            case ITEM_MERGE -> itemMerge(e);
            case EXPLOSION_PRIME -> prime(e);
            case MOB_ITEM -> mobItem(e);
            case AIR_CHANGE -> air(e);
            case VILLAGER_TRADE -> trade(e);
            case TRANSFORM -> transform(e);
            default -> NONE;
        };
    }

    private static void call(EventIn e, Event event) {
        e.server.plugins().callEvent(event);
    }

    private static int idOf(@Nullable Entity entity) {
        return entity == null ? -1 : entity.getEntityId();
    }

    // Entity, target or none. Result cancel.
    private static byte[] target(EventIn e) {
        Entity entity = e.entity();
        Entity target = e.entity();
        EntityTargetEvent.TargetReason reason = EventIn.named(EntityTargetEvent.TargetReason.class, e.text(),
                EntityTargetEvent.TargetReason.UNKNOWN);
        if (entity == null) {
            return NONE;
        }
        EntityTargetEvent event = target == null || target instanceof LivingEntity
                ? new EntityTargetLivingEntityEvent(entity, (LivingEntity) target, reason)
                : new EntityTargetEvent(entity, target, reason);
        call(e, event);
        return EventIn.result(event.isCancelled()).i32(idOf(event.getTarget())).toBytes();
    }

    // Entity. Result cancel.
    private static byte[] changeBlock(EventIn e) {
        Entity entity = e.entity();
        Block block = e.block();
        int state = e.i32();
        boolean preCancelled = e.hasMore() && e.flag();
        boolean door = e.hasMore() && e.flag();
        if (entity == null) {
            return EventIn.result(preCancelled).toBytes();
        }
        EntityChangeBlockEvent event = door && entity instanceof LivingEntity living
                ? new EntityBreakDoorEvent(living, block, e.data(state))
                : new EntityChangeBlockEvent(entity, block, e.data(state));
        event.setCancelled(preCancelled);
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Entity. Result cancel and the amount.
    private static byte[] regain(EventIn e) {
        Entity entity = e.entity();
        double amount = e.f64();
        EntityRegainHealthEvent.RegainReason reason = EventIn.named(EntityRegainHealthEvent.RegainReason.class,
                e.text(), EntityRegainHealthEvent.RegainReason.CUSTOM);
        boolean fast = e.flag();
        if (entity == null) {
            return NONE;
        }
        EntityRegainHealthEvent event = new EntityRegainHealthEvent(entity, amount, reason, fast);
        call(e, event);
        return EventIn.dbl(EventIn.result(event.isCancelled()), event.getAmount()).toBytes();
    }

    // Shooter. Result cancel, the consume flag and whether the projectile itself flies.
    private static byte[] shootBow(EventIn e) {
        Entity shooter = e.entity();
        ItemStack bow = e.item();
        ItemStack consumable = e.item();
        Entity projectile = e.entity();
        EquipmentSlot hand = e.i32() == 1 ? EquipmentSlot.OFF_HAND : EquipmentSlot.HAND;
        float force = (float) e.f64();
        boolean consume = e.flag();
        if (!(shooter instanceof LivingEntity living) || projectile == null) {
            return NONE;
        }
        EntityShootBowEvent event = new EntityShootBowEvent(living, bow.getType().isAir() ? null : bow,
                consumable.getType().isAir() ? null : consumable, projectile, hand, force, consume);
        call(e, event);
        boolean flies = projectile.equals(event.getProjectile());
        if (event.isCancelled() && !flies) {
            event.getProjectile().remove();
        }
        return EventIn.result(event.isCancelled()).i32(event.shouldConsumeItem() ? 1 : 0).i32(flies ? 1 : 0)
                .toBytes();
    }

    // Projectile. Result cancel.
    private static byte[] launch(EventIn e) {
        Entity projectile = e.entity();
        Entity shooter = e.byId(e.i32());
        if (projectile == null) {
            return NONE;
        }
        if (shooter instanceof ProjectileSource source && projectile instanceof Projectile p) {
            try {
                p.setShooter(source);
            } catch (UnsupportedOperationException ignored) {
                // A snapshot keeps its shooter unknown.
            }
        }
        ProjectileLaunchEvent event = new ProjectileLaunchEvent(projectile);
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Projectile, hit entity id or minus one. Result cancel.
    private static byte[] hit(EventIn e) {
        Entity projectile = e.entity();
        Entity hitEntity = e.byId(e.i32());
        Block block = null;
        BlockFace face = null;
        if (e.flag()) {
            block = e.block();
            face = EventIn.face(e.i32());
        }
        Entity shooter = e.hasMore() ? e.byId(e.i32()) : null;
        if (!(projectile instanceof Projectile p)) {
            return NONE;
        }
        ProjectileHitEvent event = new ProjectileHitEvent(p, hitEntity, block, face);
        MagnetiteMob.duringShot(p, shooter, () -> {
            event.setCancelled(hitEntity != null && passes(e, p, hitEntity));
            call(e, event);
        });
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // True when a projectile flies through an entity. It never hits players its shooter can not see.
    private static boolean passes(EventIn e, Projectile projectile, Entity hit) {
        if (projectile.getShooter() instanceof Player by && hit instanceof Player other && !by.canSee(other)) {
            return true;
        }
        ProjectileCollideEvent event = new ProjectileCollideEvent(projectile, hit);
        call(e, event);
        return event.isCancelled();
    }

    // Entity. Result cancel and new target.
    private static byte[] teleport(EventIn e) {
        Entity entity = e.entity();
        Location from = e.rotated();
        Location to = e.rotated();
        boolean across = e.hasMore();
        if (across) {
            from.setWorld(e.server.world(e.i32()));
            to.setWorld(e.server.world(e.i32()));
        }
        if (entity == null) {
            return NONE;
        }
        EntityTeleportEvent event = new EntityTeleportEvent(entity, from, to.clone());
        call(e, event);
        Location now = event.getTo();
        if (event.isCancelled() || now == null) {
            return EventIn.result(true).toBytes();
        }
        if (now.equals(to)) {
            return NONE;
        }
        Wire.Writer out = EventIn.result(false, 2);
        for (double v : new double[] {now.getX(), now.getY(), now.getZ(), now.getYaw(), now.getPitch()}) {
            EventIn.dbl(out, v);
        }
        if (across) {
            World world = now.getWorld() != null ? now.getWorld() : to.getWorld();
            out.i32(world instanceof MagnetiteWorld w ? w.rustId() : e.dim);
        }
        return out.toBytes();
    }

    // Entity. Result cancel and seconds.
    private static byte[] combust(EventIn e) {
        Entity entity = e.entity();
        float seconds = (float) e.f64();
        int by = e.i32();
        Block block = by == 1 ? e.block() : null;
        Entity combuster = by == 2 ? e.entity() : null;
        if (entity == null) {
            return NONE;
        }
        EntityCombustEvent event = by == 1 ? new EntityCombustByBlockEvent(block, entity, seconds)
                : combuster != null ? new EntityCombustByEntityEvent(combuster, entity, seconds)
                        : new EntityCombustEvent(entity, seconds);
        call(e, event);
        return EventIn.dbl(EventIn.result(event.isCancelled()), event.getDuration()).toBytes();
    }

    private static @Nullable PotionEffect potion(EventIn e) {
        return e.flag() ? potionOf(e) : null;
    }

    // Type, ticks, amplifier and the three flags of an effect.
    static @Nullable PotionEffect potionOf(EventIn e) {
        NamespacedKey key = NamespacedKey.fromString(e.text());
        int duration = e.i32();
        int amplifier = e.i32();
        boolean ambient = e.flag();
        boolean particles = e.flag();
        boolean icon = e.flag();
        PotionEffectType type = key == null ? null : Registry.EFFECT.get(key);
        return type == null ? null : new PotionEffect(type, duration, amplifier, ambient, particles, icon);
    }

    // Entity, action, cause, source, old and new effect and override flag. Result cancel.
    private static byte[] effect(EventIn e) {
        Entity entity = e.entity();
        EntityPotionEffectEvent.Action action = EventIn.named(EntityPotionEffectEvent.Action.class, e.text(),
                EntityPotionEffectEvent.Action.ADDED);
        EntityPotionEffectEvent.Cause cause = EventIn.named(EntityPotionEffectEvent.Cause.class, e.text(),
                EntityPotionEffectEvent.Cause.UNKNOWN);
        Entity source = e.byId(e.i32());
        PotionEffect old = potion(e);
        PotionEffect now = potion(e);
        boolean override = e.flag();
        if (!(entity instanceof LivingEntity living)) {
            return NONE;
        }
        EntityPotionEffectEvent event = new EntityPotionEffectEvent(living, old, now, source, cause, action,
                override);
        call(e, event);
        return EventIn.result(event.isCancelled()).i32(event.isOverride() ? 1 : 0).toBytes();
    }

    /** A potion that broke and what it hit. */
    record Broken(ThrownPotion potion, @Nullable Entity hit, @Nullable Block block, @Nullable BlockFace face) {
    }

    static @Nullable Broken broken(EventIn e) {
        Entity potion = e.entity();
        ItemStack item = e.item();
        Entity hit = e.byId(e.i32());
        Block block = null;
        BlockFace face = null;
        if (e.flag()) {
            block = e.block();
            face = EventIn.face(e.i32());
        }
        if (!(potion instanceof ThrownPotion thrown)) {
            return null;
        }
        try {
            thrown.setItem(item);
        } catch (UnsupportedOperationException ignored) {
            // The snapshot keeps the default potion item.
        }
        return new Broken(thrown, hit, block, face);
    }

    // Sub kind 0 splash.
    private static byte[] splash(EventIn e) {
        int sub = e.i32();
        if (sub == 2) {
            Entity cloud = e.entity();
            int n = e.i32();
            List<LivingEntity> affected = new ArrayList<>();
            for (int i = 0; i < n; i++) {
                if (e.entity() instanceof LivingEntity l) {
                    affected.add(l);
                }
            }
            if (!(cloud instanceof AreaEffectCloud c)) {
                return NONE;
            }
            AreaEffectCloudApplyEvent event = new AreaEffectCloudApplyEvent(c, affected);
            call(e, event);
            Wire.Writer out = EventIn.result(event.isCancelled()).i32(event.getAffectedEntities().size());
            for (LivingEntity l : event.getAffectedEntities()) {
                out.i32(l.getEntityId());
            }
            return out.toBytes();
        }
        Broken broken = broken(e);
        if (broken == null) {
            return NONE;
        }
        ThrownPotion thrown = broken.potion();
        Entity hitEntity = broken.hit();
        Block block = broken.block();
        BlockFace face = broken.face();
        if (sub == 1) {
            Entity cloud = e.entity();
            if (!(cloud instanceof AreaEffectCloud c)) {
                return NONE;
            }
            LingeringPotionSplashEvent event = new LingeringPotionSplashEvent(thrown, hitEntity, block, face, c);
            call(e, event);
            return EventIn.result(event.isCancelled()).i32(event.allowsEmptyCreation() ? 1 : 0).toBytes();
        }
        int n = e.i32();
        Map<LivingEntity, Double> affected = new HashMap<>();
        for (int i = 0; i < n; i++) {
            Entity target = e.entity();
            double intensity = e.f64();
            if (target instanceof LivingEntity l) {
                affected.put(l, intensity);
            }
        }
        PotionSplashEvent event = new PotionSplashEvent(thrown, hitEntity, block, face, affected);
        call(e, event);
        Wire.Writer out = EventIn.result(event.isCancelled());
        List<LivingEntity> kept = new ArrayList<>(event.getAffectedEntities());
        out.i32(kept.size());
        for (LivingEntity l : kept) {
            EventIn.dbl(out.i32(l.getEntityId()), event.getIntensity(l));
        }
        return out.toBytes();
    }

    // Sub kind 0 is breed and sub kind 1 is tame. Both return cancel.
    private static byte[] breedTame(EventIn e) {
        int sub = e.i32();
        if (sub == 1) {
            Entity animal = e.entity();
            Entity owner = e.byId(e.i32());
            if (!(animal instanceof LivingEntity living) || !(owner instanceof AnimalTamer tamer)) {
                return NONE;
            }
            EntityTameEvent event = new EntityTameEvent(living, tamer);
            call(e, event);
            return EventIn.result(event.isCancelled()).toBytes();
        }
        Entity child = e.entity();
        Entity mother = e.entity();
        Entity father = e.entity();
        Entity breeder = e.byId(e.i32());
        ItemStack item = e.item();
        int exp = e.i32();
        if (!(child instanceof LivingEntity c) || !(mother instanceof LivingEntity m)
                || !(father instanceof LivingEntity f)) {
            return NONE;
        }
        EntityBreedEvent event = new EntityBreedEvent(c, m, f, breeder instanceof LivingEntity b ? b : null,
                item.getType().isAir() ? null : item, exp);
        call(e, event);
        return EventIn.result(event.isCancelled()).i32(event.getExperience()).toBytes();
    }

    // Item entity and its stack. Result cancel and the stack after listeners.
    private static byte[] itemSpawn(EventIn e) {
        EventItem item = e.itemEntity();
        if (item == null) {
            return NONE;
        }
        ItemSpawnEvent event = new ItemSpawnEvent(item.view());
        call(e, event);
        return EventIn.result(event.isCancelled()).bytes(item.answer()).toBytes();
    }

    private static byte[] itemDespawn(EventIn e) {
        EventItem item = e.itemEntity();
        if (item == null) {
            return NONE;
        }
        ItemDespawnEvent event = new ItemDespawnEvent(item.view(), item.view().getLocation());
        call(e, event);
        item.apply();
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] itemMerge(EventIn e) {
        EventItem item = e.itemEntity();
        EventItem target = e.itemEntity();
        if (item == null || target == null) {
            return NONE;
        }
        ItemMergeEvent event = new ItemMergeEvent(item.view(), target.view());
        call(e, event);
        item.apply();
        target.apply();
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Explosive, radius and fire flag. Result cancel, radius and fire flag.
    private static byte[] prime(EventIn e) {
        Entity entity = e.entity();
        float radius = (float) e.f64();
        boolean fire = e.flag();
        if (entity == null) {
            return NONE;
        }
        ExplosionPrimeEvent event = new ExplosionPrimeEvent(entity, radius, fire);
        call(e, event);
        return EventIn.dbl(EventIn.result(event.isCancelled()), event.getRadius()).i32(event.getFire() ? 1 : 0)
                .toBytes();
    }

    // Sub kind 0 is a mob pickup and sub kind 1 is a drop. Result cancel and the stack after listeners.
    private static byte[] mobItem(EventIn e) {
        int sub = e.i32();
        Entity entity = e.entity();
        if (sub == 2) {
            return barter(e, entity);
        }
        EventItem item = e.itemEntity();
        if (entity == null || item == null) {
            return NONE;
        }
        if (sub == 0) {
            int remaining = e.i32();
            if (!(entity instanceof LivingEntity living)) {
                return NONE;
            }
            EntityPickupItemEvent event = new EntityPickupItemEvent(living, item.view(), remaining);
            call(e, event);
            return EventIn.result(event.isCancelled()).bytes(item.answer()).toBytes();
        }
        EntityDropItemEvent event = new EntityDropItemEvent(entity, item.view());
        call(e, event);
        return EventIn.result(event.isCancelled()).bytes(item.answer()).toBytes();
    }

    // A piglin, its gold and the goods. Result cancel and the goods to throw.
    private static byte[] barter(EventIn e, Entity entity) {
        ItemStack gold = e.item();
        int n = e.i32();
        List<ItemStack> goods = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            goods.add(e.item());
        }
        if (!(entity instanceof Piglin piglin)) {
            return NONE;
        }
        PiglinBarterEvent event = new PiglinBarterEvent(piglin, gold, goods);
        call(e, event);
        Wire.Writer out = EventIn.result(event.isCancelled());
        List<ItemStack> left = event.getOutcome().stream().filter(i -> i != null && !i.isEmpty()).toList();
        out.i32(left.size());
        for (ItemStack item : left) {
            out.bytes(ItemCodec.encode(item));
        }
        return out.toBytes();
    }

    // Entity and the new air supply. Result cancel and the amount.
    private static byte[] air(EventIn e) {
        Entity entity = e.entity();
        int amount = e.i32();
        if (entity == null) {
            return NONE;
        }
        EntityAirChangeEvent event = new EntityAirChangeEvent(entity, amount);
        call(e, event);
        return EventIn.result(event.isCancelled()).i32(event.getAmount()).toBytes();
    }

    private static MerchantRecipe recipe(EventIn e) {
        ItemStack result = e.item();
        int n = e.i32();
        List<ItemStack> ingredients = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            ingredients.add(e.item());
        }
        int uses = e.i32();
        int maxUses = e.i32();
        boolean reward = e.flag();
        int villagerXp = e.i32();
        float multiplier = (float) e.f64();
        int demand = e.i32();
        int special = e.i32();
        MerchantRecipe recipe = new MerchantRecipe(result, uses, maxUses, reward, villagerXp, multiplier, demand,
                special);
        recipe.setIngredients(ingredients);
        return recipe;
    }

    private static Wire.Writer recipe(Wire.Writer out, MerchantRecipe r) {
        out.bytes(ItemCodec.encode(r.getResult())).i32(r.getIngredients().size());
        for (ItemStack s : r.getIngredients()) {
            out.bytes(ItemCodec.encode(s));
        }
        out.i32(r.getUses()).i32(r.getMaxUses()).i32(r.hasExperienceReward() ? 1 : 0).i32(r.getVillagerExperience());
        return EventIn.dbl(out, r.getPriceMultiplier()).i32(r.getDemand()).i32(r.getSpecialPrice());
    }

    // Sub kind 0 acquire or 1 replenish. Result cancel.
    private static byte[] trade(EventIn e) {
        int sub = e.i32();
        Entity villager = e.entity();
        MerchantRecipe recipe = recipe(e);
        if (!(villager instanceof AbstractVillager v)) {
            return NONE;
        }
        if (sub == 1) {
            VillagerReplenishTradeEvent event = new VillagerReplenishTradeEvent(v, recipe);
            call(e, event);
            return recipe(EventIn.result(event.isCancelled()), event.getRecipe()).toBytes();
        }
        VillagerAcquireTradeEvent event = new VillagerAcquireTradeEvent(v, recipe);
        call(e, event);
        return recipe(EventIn.result(event.isCancelled()), event.getRecipe()).toBytes();
    }

    // Sub kind 0 is transform and sub kind 1 is slime split. Result cancel.
    private static byte[] transform(EventIn e) {
        int sub = e.i32();
        Entity entity = e.entity();
        if (sub == 1) {
            int count = e.i32();
            if (!(entity instanceof AbstractCubeMob cube)) {
                return NONE;
            }
            SlimeSplitEvent event = new SlimeSplitEvent(cube, count);
            call(e, event);
            return EventIn.result(event.isCancelled()).i32(event.getCount()).toBytes();
        }
        EntityTransformEvent.TransformReason reason = EventIn.named(EntityTransformEvent.TransformReason.class,
                e.text(), EntityTransformEvent.TransformReason.UNKNOWN);
        int n = e.i32();
        List<Entity> into = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            Entity next = e.entity();
            if (next != null) {
                into.add(next);
            }
        }
        if (entity == null || into.isEmpty()) {
            return NONE;
        }
        EntityTransformEvent event = new EntityTransformEvent(entity, into, reason);
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }
}
