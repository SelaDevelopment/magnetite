package dev.magnetite.bridge.vanilla;

import io.papermc.paper.adventure.PaperAdventure;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.Vec2;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.command.BlockCommandSender;
import org.bukkit.command.CommandSender;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftPlayer;

/** A Minecraft command source that answers through a Bukkit sender. */
public record SenderSource(CommandSender sender) implements CommandSource {

    /** Returns the command source stack of a sender, at its position with its permissions. */
    public static CommandSourceStack stack(CommandSender sender) {
        Location at = switch (sender) {
            case org.bukkit.entity.Entity e -> e.getLocation();
            case BlockCommandSender b -> b.getBlock().getLocation();
            default -> Bukkit.getWorlds().getFirst().getSpawnLocation();
        };
        Entity entity = sender instanceof CraftPlayer p ? p.getHandle() : null;
        return new CommandSourceStack(new SenderSource(sender), new Vec3(at.getX(), at.getY(), at.getZ()),
                new Vec2(at.getPitch(), at.getYaw()), ((CraftWorld) at.getWorld()).getHandle(),
                sender.isOp() ? PermissionSet.ALL_PERMISSIONS : PermissionSet.NO_PERMISSIONS,
                MinecraftServer.getServer(), entity);
    }

    @Override
    public void sendSystemMessage(Component message) {
        sender.sendMessage(PaperAdventure.asAdventure(message));
    }

    @Override
    public boolean acceptsSuccess() {
        return true;
    }

    @Override
    public boolean acceptsFailure() {
        return true;
    }

    @Override
    public boolean shouldInformAdmins() {
        return false;
    }
}
