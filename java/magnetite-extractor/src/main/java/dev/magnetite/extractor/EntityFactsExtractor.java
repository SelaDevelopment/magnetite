package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.Leashable;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.animal.AgeableWaterCreature;
import net.minecraft.world.entity.animal.fish.WaterAnimal;
import net.minecraft.world.entity.monster.Enemy;
import net.minecraft.world.entity.monster.Monster;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.TagValueOutput;

/** Makes one entity of each type and writes down what it answers. */
final class EntityFactsExtractor {

    private static final double FAR = 1.0e9;
    private static final Set<String> PLACE = Set.of("UUID", "Pos", "Rotation", "Motion");

    private EntityFactsExtractor() {
    }

    static JsonObject facts(RegistryAccess registries) throws ReflectiveOperationException {
        FactLevel level = new FactLevel(registries);
        JsonObject all = new JsonObject();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            Entity entity = type.create(level, EntitySpawnReason.LOAD);
            if (entity == null) {
                continue;
            }
            JsonObject o = new JsonObject();
            o.addProperty("saved", saved(entity, type.create(level, EntitySpawnReason.LOAD)).toString());
            common(o, entity);
            if (entity instanceof LivingEntity living) {
                living(o, living);
            }
            if (entity instanceof Mob mob) {
                mob(o, mob);
            }
            step(o, entity, level);
            all.add(BuiltInRegistries.ENTITY_TYPE.getKey(type).toString(), o);
        }
        return all;
    }

    // Two new entities only differ in what is rolled for each of them.
    private static CompoundTag saved(Entity one, Entity other) {
        CompoundTag first = save(one);
        CompoundTag second = save(other);
        PLACE.forEach(first::remove);
        for (String key : Set.copyOf(first.keySet())) {
            if (!first.get(key).equals(second.get(key))) {
                first.remove(key);
            }
        }
        return first;
    }

    private static CompoundTag save(Entity entity) {
        TagValueOutput out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING,
                entity.level().registryAccess());
        entity.saveWithoutId(out);
        return out.buildResult();
    }

    private static void common(JsonObject o, Entity entity) throws ReflectiveOperationException {
        o.addProperty("gravity", (Double) call(entity, "getDefaultGravity"));
        o.addProperty("air_drag", (Float) call(entity, "getAirDrag"));
        o.addProperty("no_physics", entity.noPhysics);
        o.addProperty("no_gravity", entity.isNoGravity());
        o.addProperty("piston", entity.getPistonPushReaction().name());
        o.addProperty("source", entity.getSoundSource().name());
        o.addProperty("pickable", entity.isPickable());
        o.addProperty("pushable", entity.isPushable());
        o.addProperty("ignores_triggers", entity.isIgnoringBlockTriggers());
        sound(o, "swim", call(entity, "getSwimSound"));
        sound(o, "splash", call(entity, "getSwimSplashSound"));
        sound(o, "fast_splash", call(entity, "getSwimHighSpeedSplashSound"));
        ItemStack picked = entity.getPickResult();
        if (picked != null && !picked.isEmpty()) {
            o.addProperty("pick", BuiltInRegistries.ITEM.getKey(picked.getItem()).toString());
        }
        o.addProperty("leashable", entity instanceof Leashable held && held.canBeLeashed());
    }

    // Writes the step sound of a type that does not sound like the block it walks on.
    private static void step(JsonObject o, Entity entity, FactLevel level) throws ReflectiveOperationException {
        BlockState stone = Blocks.STONE.defaultBlockState();
        level.lastSound();
        method(entity.getClass(), "playStepSound", BlockPos.class, BlockState.class)
                .invoke(entity, BlockPos.ZERO, stone);
        FactLevel.Played played = level.lastSound();
        if (played != null && !played.sound().location().getPath().startsWith("block.")) {
            sound(o, "step", played.sound());
            o.addProperty("step_volume", played.volume());
        }
        o.addProperty("silent_steps", played == null);
    }

    private static void living(JsonObject o, LivingEntity living) throws ReflectiveOperationException {
        DamageSource generic = living.damageSources().generic();
        sound(o, "hurt", method(living.getClass(), "getHurtSound", DamageSource.class).invoke(living, generic));
        sound(o, "death", call(living, "getDeathSound"));
        sound(o, "small_fall", living.getFallSounds().small());
        sound(o, "big_fall", living.getFallSounds().big());
        o.addProperty("volume", (Float) call(living, "getSoundVolume"));
        o.addProperty("breathes_water", living.canBreatheUnderwater());
        o.addProperty("water_hurts", living.isSensitiveToWater());
        o.addProperty("freezes", living.canFreeze());
        o.addProperty("potions", living.isAffectedByPotions());
        JsonArray slots = new JsonArray();
        for (EquipmentSlot slot : EquipmentSlot.VALUES) {
            if (living.canUseSlot(slot)) {
                slots.add(slot.getName());
            }
        }
        o.add("slots", slots);
    }

    private static void mob(JsonObject o, Mob mob) throws ReflectiveOperationException {
        sound(o, "ambient", call(mob, "getAmbientSound"));
        o.addProperty("ambient_interval", mob.getAmbientSoundInterval());
        Field reward = Mob.class.getDeclaredField("xpReward");
        reward.setAccessible(true);
        o.addProperty("xp", reward.getInt(mob));
        // Animals give a few points by chance.
        o.addProperty("xp_by_chance", mob instanceof Animal || mob instanceof WaterAnimal
                || mob instanceof AgeableWaterCreature);
        o.addProperty("gives_xp", mob.shouldDropExperience());
        mob.setBaby(true);
        o.addProperty("baby_gives_xp", mob.shouldDropExperience());
        mob.setBaby(false);
        o.addProperty("enemy", mob instanceof Enemy);
        o.addProperty("monster", mob instanceof Monster);
        o.addProperty("leaves_far", mob.removeWhenFarAway(FAR));
        o.addProperty("stays", mob.requiresCustomPersistence());
        o.addProperty("picks_up", mob.canPickUpLoot());
        o.addProperty("head_pitch", mob.getMaxHeadXRot());
        o.addProperty("head_yaw", mob.getMaxHeadYRot());
        o.addProperty("head_speed", mob.getHeadRotSpeed());
        o.addProperty("group", mob.getMaxSpawnClusterSize());
        o.addProperty("leaves_peaceful", !mob.getType().isAllowedInPeaceful());
    }

    private static void sound(JsonObject o, String name, Object sound) {
        if (sound instanceof SoundEvent event) {
            o.addProperty(name, event.location().toString());
        }
    }

    private static Object call(Entity entity, String name) throws ReflectiveOperationException {
        return method(entity.getClass(), name).invoke(entity);
    }

    // Finds a method that may be protected in a parent class.
    private static Method method(Class<?> type, String name, Class<?>... args) throws NoSuchMethodException {
        for (Class<?> c = type; c != null; c = c.getSuperclass()) {
            try {
                Method found = c.getDeclaredMethod(name, args);
                found.setAccessible(true);
                return found;
            } catch (NoSuchMethodException e) {
                continue;
            }
        }
        throw new NoSuchMethodException(type + " " + name);
    }
}
