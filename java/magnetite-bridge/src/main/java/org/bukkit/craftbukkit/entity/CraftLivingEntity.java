package org.bukkit.craftbukkit.entity;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import org.bukkit.entity.LivingEntity;

/** A living entity under its CraftBukkit name. */
public abstract class CraftLivingEntity extends CraftEntity implements LivingEntity {

    /** Creates an entity whose class writes every method. */
    protected CraftLivingEntity() {
    }

    /** Creates an entity with the methods its class numbers. */
    protected CraftLivingEntity(InvocationHandler handler, Method[] methods) {
        super(handler, methods);
    }

    @Override
    public net.minecraft.world.entity.LivingEntity getHandle() {
        return (net.minecraft.world.entity.LivingEntity) super.getHandle();
    }
}
