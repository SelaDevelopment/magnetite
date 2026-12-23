package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.command.SourceStack;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.world.phys.Vec2;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Location;
import org.bukkit.command.CommandSender;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.entity.Entity;
import org.jspecify.annotations.Nullable;

/** A command source for plugins that use Minecraft classes. */
public final class PluginSource extends CommandSourceStack implements SourceStack {

    private final CommandSender sender;
    private final Location location;
    private final @Nullable Entity executor;

    /** Makes the source of a command in a world. */
    public PluginSource(CommandSender sender, Location at, @Nullable Entity executor) {
        super(new SenderSource(sender), new Vec3(at.getX(), at.getY(), at.getZ()),
                new Vec2(at.getPitch(), at.getYaw()), ((CraftWorld) at.getWorld()).getHandle(),
                sender.isOp() ? PermissionSet.ALL_PERMISSIONS : PermissionSet.NO_PERMISSIONS,
                MinecraftServer.getServer(), executor instanceof CraftEntity entity ? entity.getHandle() : null);
        this.sender = sender;
        this.location = at;
        this.executor = executor;
    }

    @Override
    public CommandSender sender() {
        return sender;
    }

    @Override
    public Location location() {
        return location;
    }

    @Override
    public @Nullable Entity executor() {
        return executor;
    }
}
