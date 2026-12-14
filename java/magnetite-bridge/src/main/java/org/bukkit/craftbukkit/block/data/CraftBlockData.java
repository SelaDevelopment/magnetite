package org.bukkit.craftbukkit.block.data;

import dev.magnetite.bridge.vanilla.Blocks;
import dev.magnetite.bridge.world.HandledBlockData;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import net.minecraft.world.level.block.state.BlockState;

/** Block data under its CraftBukkit name, with the Minecraft state behind it. */
public abstract class CraftBlockData extends HandledBlockData {

    /** Creates the data with the methods its class numbers. */
    protected CraftBlockData(InvocationHandler handler, Method[] methods) {
        super(handler, methods);
    }

    /** Returns the Minecraft state. */
    public BlockState getState() {
        return Blocks.state(this);
    }

    /** Makes the data of a Minecraft state. */
    public static CraftBlockData fromData(BlockState data) {
        return Blocks.data(data);
    }
}
