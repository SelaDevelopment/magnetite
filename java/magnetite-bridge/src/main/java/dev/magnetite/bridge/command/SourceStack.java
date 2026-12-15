package dev.magnetite.bridge.command;

import com.destroystokyo.paper.brigadier.BukkitBrigadierCommandSource;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.exceptions.SimpleCommandExceptionType;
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
public record SourceStack(CommandSender sender, Location location, @Nullable Entity executor)
        implements CommandSourceStack, BukkitBrigadierCommandSource {

    private static final SimpleCommandExceptionType NOT_PLAYER = new SimpleCommandExceptionType(
            new ComponentMessages.ComponentMessage(Component.translatable("permissions.requires.player")));
    private static final SimpleCommandExceptionType NOT_ENTITY = new SimpleCommandExceptionType(
            new ComponentMessages.ComponentMessage(Component.translatable("permissions.requires.entity")));

    /** Builds the source for a sender. */
    public static SourceStack of(CommandSender sender) {
        if (sender instanceof Entity entity) {
            return new SourceStack(sender, entity.getLocation(), entity);
        }
        List<World> worlds = Bukkit.getWorlds();
        Location spawn = worlds.isEmpty() ? new Location(null, 0, 0, 0) : worlds.get(0).getSpawnLocation();
        return new SourceStack(sender, spawn, null);
    }

    @Override
    public @Nullable Entity getBukkitEntity() {
        return executor;
    }

    @Override
    public @Nullable World getBukkitWorld() {
        return location.getWorld();
    }

    @Override
    public Location getBukkitLocation() {
        return getLocation();
    }

    @Override
    public CommandSender getBukkitSender() {
        return sender;
    }

    @Override
    public Location getLocation() {
        return location.clone();
    }

    @Override
    public CommandSender getSender() {
        return sender;
    }

    @Override
    public @Nullable Entity getExecutor() {
        return executor;
    }

    @Override
    public Player getPlayerOrThrow() throws CommandSyntaxException {
        if (executor instanceof Player player) {
            return player;
        }
        throw NOT_PLAYER.create();
    }

    @Override
    public Entity getEntityOrThrow() throws CommandSyntaxException {
        if (executor != null) {
            return executor;
        }
        throw NOT_ENTITY.create();
    }

    @Override
    public CommandSourceStack withLocation(Location location) {
        return new SourceStack(sender, location.clone(), executor);
    }

    @Override
    public CommandSourceStack withExecutor(Entity executor) {
        return new SourceStack(sender, location, executor);
    }

    @Override
    public void sendReply(ComponentLike message) {
        sender.sendMessage(message.asComponent());
    }

    @Override
    public void sendSuccess(ComponentLike message, boolean allowInformingAdmins) {
        Component text = message.asComponent();
        boolean feedback = rule(true);
        if (!(sender instanceof Player) || feedback) {
            sender.sendMessage(text);
        }
        if (allowInformingAdmins) {
            informAdmins(text, feedback);
        }
    }

    @Override
    public void sendFailure(ComponentLike message) {
        sender.sendMessage(Component.empty().append(message.asComponent()).color(NamedTextColor.RED));
    }

    // Vanilla broadcastToAdmins.
    private void informAdmins(Component message, boolean feedback) {
        Component line = Component.translatable("chat.type.admin", sender.name(), message)
                .color(NamedTextColor.GRAY).decorate(TextDecoration.ITALIC);
        if (feedback) {
            for (Player player : Bukkit.getOnlinePlayers()) {
                if (player != sender && player.hasPermission("minecraft.admin.command_feedback")) {
                    player.sendMessage(line);
                }
            }
        }
        if (!(sender instanceof ConsoleCommandSender) && rule(false)) {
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
