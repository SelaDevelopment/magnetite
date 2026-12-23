package dev.magnetite.bridge.command;

import com.destroystokyo.paper.brigadier.BukkitBrigadierCommandSource;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.exceptions.SimpleCommandExceptionType;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.vanilla.PluginSource;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.ComponentLike;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextDecoration;
import org.bukkit.Bukkit;
import org.bukkit.GameRules;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.command.CommandSender;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** Command source of a Brigadier command. */
@SuppressWarnings("removal")
public interface SourceStack extends CommandSourceStack, BukkitBrigadierCommandSource {

    /** The error for a source that is no player. */
    SimpleCommandExceptionType NOT_PLAYER = new SimpleCommandExceptionType(
            new ComponentMessages.ComponentMessage(Component.translatable("permissions.requires.player")));
    /** The error for a source without an entity. */
    SimpleCommandExceptionType NOT_ENTITY = new SimpleCommandExceptionType(
            new ComponentMessages.ComponentMessage(Component.translatable("permissions.requires.entity")));

    /** A source without Minecraft classes. */
    record Plain(CommandSender sender, Location location, @Nullable Entity executor) implements SourceStack {
    }

    /** Returns who runs the command. */
    CommandSender sender();

    /** Returns where the command runs. The caller does not change it. */
    Location location();

    /** Returns the entity the command runs as. */
    @Nullable Entity executor();

    /** Makes a source that plugins can use as a Minecraft source when they can see Minecraft classes. */
    static SourceStack at(CommandSender sender, Location location, @Nullable Entity executor) {
        return VanillaMode.ready() && location.getWorld() != null ? new PluginSource(sender, location, executor)
                : new Plain(sender, location, executor);
    }

    /** Builds the source for a sender. */
    static SourceStack of(CommandSender sender) {
        if (sender instanceof Entity entity) {
            return at(sender, entity.getLocation(), entity);
        }
        List<World> worlds = Bukkit.getWorlds();
        Location spawn = worlds.isEmpty() ? new Location(null, 0, 0, 0) : worlds.get(0).getSpawnLocation();
        return at(sender, spawn, null);
    }

    @Override
    default @Nullable Entity getBukkitEntity() {
        return executor();
    }

    @Override
    default @Nullable World getBukkitWorld() {
        return location().getWorld();
    }

    @Override
    default Location getBukkitLocation() {
        return getLocation();
    }

    @Override
    default CommandSender getBukkitSender() {
        return sender();
    }

    @Override
    default Location getLocation() {
        return location().clone();
    }

    @Override
    default CommandSender getSender() {
        return sender();
    }

    @Override
    default @Nullable Entity getExecutor() {
        return executor();
    }

    @Override
    default Player getPlayerOrThrow() throws CommandSyntaxException {
        if (executor() instanceof Player player) {
            return player;
        }
        throw NOT_PLAYER.create();
    }

    @Override
    default Entity getEntityOrThrow() throws CommandSyntaxException {
        if (executor() != null) {
            return executor();
        }
        throw NOT_ENTITY.create();
    }

    @Override
    default CommandSourceStack withLocation(Location location) {
        return at(sender(), location.clone(), executor());
    }

    @Override
    default CommandSourceStack withExecutor(Entity executor) {
        return at(sender(), location(), executor);
    }

    @Override
    default void sendReply(ComponentLike message) {
        sender().sendMessage(message.asComponent());
    }

    @Override
    default void sendSuccess(ComponentLike message, boolean allowInformingAdmins) {
        Component text = message.asComponent();
        boolean feedback = rule(true);
        if (!(sender() instanceof Player) || feedback) {
            sender().sendMessage(text);
        }
        if (allowInformingAdmins) {
            informAdmins(text, feedback);
        }
    }

    @Override
    default void sendFailure(ComponentLike message) {
        sender().sendMessage(Component.empty().append(message.asComponent()).color(NamedTextColor.RED));
    }

    // Vanilla broadcastToAdmins.
    private void informAdmins(Component message, boolean feedback) {
        Component line = Component.translatable("chat.type.admin", sender().name(), message)
                .color(NamedTextColor.GRAY).decorate(TextDecoration.ITALIC);
        if (feedback) {
            for (Player player : Bukkit.getOnlinePlayers()) {
                if (player != sender() && player.hasPermission("minecraft.admin.command_feedback")) {
                    player.sendMessage(line);
                }
            }
        }
        if (!(sender() instanceof ConsoleCommandSender) && rule(false)) {
            Bukkit.getConsoleSender().sendMessage(line);
        }
    }

    // Reads send_command_feedback or log_admin_commands.
    private boolean rule(boolean feedback) {
        try {
            List<World> worlds = Bukkit.getWorlds();
            if (worlds.isEmpty()) {
                return true;
            }
            Boolean value = worlds.get(0).getGameRuleValue(feedback ? GameRules.SEND_COMMAND_FEEDBACK
                    : GameRules.LOG_ADMIN_COMMANDS);
            return value == null || value;
        } catch (RuntimeException e) {
            return true;
        }
    }
}
