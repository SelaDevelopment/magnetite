package dev.magnetite.bridge.generator;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.function.BiFunction;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** One plugin call on a hidden entity made from saved data. */
record HiddenCall(HiddenEntities entities, World world, Map<String, Object> data,
        Map<EquipmentSlot, ItemStack> equipment, List<Step> steps, BiFunction<Entity, Object, Object> keep)
        implements Callable<HiddenCall.Answer> {

    /** The slots kept next to the saved data. */
    static final List<EquipmentSlot> SLOTS = List.of(EquipmentSlot.HAND, EquipmentSlot.OFF_HAND, EquipmentSlot.FEET,
            EquipmentSlot.LEGS, EquipmentSlot.CHEST, EquipmentSlot.HEAD);

    /** A method with its arguments. */
    record Step(Method method, Object[] args) {

        @Nullable Object on(Object target) throws Exception {
            try {
                return method.invoke(target, args);
            } catch (InvocationTargetException e) {
                if (e.getCause() instanceof Exception cause) {
                    throw cause;
                }
                if (e.getCause() instanceof Error cause) {
                    throw cause;
                }
                throw e;
            }
        }
    }

    /** What the call gave and what the entity became. The data of an entity that is gone is null. */
    record Answer(@Nullable Object value, @Nullable Map<String, Object> data,
            Map<EquipmentSlot, ItemStack> equipment) {
    }

    @Override
    public Answer call() throws Exception {
        Entity entity = entities.make(world, data);
        if (entity == null) {
            throw new IllegalStateException("The server cannot make " + data.get("id") + " to call "
                    + steps.getLast().method().getName());
        }
        try {
            EntityEquipment worn = worn(entity);
            if (worn != null) {
                equipment.forEach(worn::setItem);
            }
            Object value = entity;
            for (Step step : steps) {
                if (value == null) {
                    throw new IllegalStateException("The entity has no longer what " + step.method().getName()
                            + " belongs to");
                }
                value = step.on(value);
            }
            Object kept = value == null ? null : keep.apply(entity, value);
            return new Answer(kept, entities.save(entity), items(worn));
        } finally {
            entities.drop(entity);
        }
    }

    private static @Nullable EntityEquipment worn(Entity entity) {
        return entity instanceof LivingEntity living ? living.getEquipment() : null;
    }

    private static Map<EquipmentSlot, ItemStack> items(@Nullable EntityEquipment worn) {
        Map<EquipmentSlot, ItemStack> out = new EnumMap<>(EquipmentSlot.class);
        if (worn != null) {
            for (EquipmentSlot slot : SLOTS) {
                ItemStack item = worn.getItem(slot);
                if (!item.isEmpty()) {
                    out.put(slot, item.clone());
                }
            }
        }
        return out;
    }
}
