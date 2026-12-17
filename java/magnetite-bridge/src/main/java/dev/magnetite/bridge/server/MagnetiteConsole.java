package dev.magnetite.bridge.server;

import dev.magnetite.bridge.base.AbstractConsoleSender;
import java.util.Set;
import java.util.UUID;
import java.util.logging.Logger;
import net.kyori.adventure.text.Component;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.Server;
import org.bukkit.command.CommandSender;
import org.bukkit.conversations.Conversation;
import org.bukkit.conversations.ConversationAbandonedEvent;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The console sender. Messages go to the server log. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteConsole extends AbstractConsoleSender {

    private final Server server;
    private final Logger logger;
    private final CommandSender.Spigot spigot = new CommandSender.Spigot() {
        @Override
        public void sendMessage(BaseComponent component) {
            sendMessage(new BaseComponent[] {component});
        }

        @Override
        public void sendMessage(BaseComponent... components) {
            logger.info(BaseComponent.toLegacyText(components));
        }

        @Override
        public void sendMessage(@Nullable UUID sender, BaseComponent component) {
            sendMessage(component);
        }

        @Override
        public void sendMessage(@Nullable UUID sender, BaseComponent... components) {
            sendMessage(components);
        }
    };
    private final ConversationQueue conversations = new ConversationQueue();
    private volatile @Nullable PermissibleBase permissions;

    /** Creates the console. */
    public MagnetiteConsole(Server server, Logger logger) {
        this.server = server;
        this.logger = logger;
    }

    // Built on first use.
    private PermissibleBase perms() {
        PermissibleBase p = permissions;
        if (p == null) {
            synchronized (this) {
                p = permissions;
                if (p == null) {
                    p = new PermissibleBase(this);
                    permissions = p;
                }
            }
        }
        return p;
    }

    @Override
    public void sendMessage(Component message) {
        logger.info(Text.toConsole(message));
    }

    @Override
    public void sendMessage(String message) {
        sendMessage(Text.fromLegacy(message));
    }

    @Override
    public void sendMessage(String... messages) {
        for (String message : messages) {
            sendMessage(message);
        }
    }

    @Override
    public void sendMessage(@Nullable UUID sender, String message) {
        sendMessage(message);
    }

    @Override
    public void sendMessage(@Nullable UUID sender, String... messages) {
        sendMessage(messages);
    }

    @Override
    public void sendRawMessage(String message) {
        logger.info(message);
    }

    @Override
    public void sendRawMessage(@Nullable UUID sender, String message) {
        sendRawMessage(message);
    }

    @Override
    public String getName() {
        return "CONSOLE";
    }

    @Override
    public Component name() {
        return Component.text(getName());
    }

    @Override
    public Server getServer() {
        return server;
    }

    @Override
    public CommandSender.Spigot spigot() {
        return spigot;
    }

    @Override
    public boolean isOp() {
        return true;
    }

    @Override
    public void setOp(boolean value) {
        throw new UnsupportedOperationException("Cannot change operator status of server console");
    }

    @Override
    public boolean isConversing() {
        return conversations.isConversing();
    }

    @Override
    public void acceptConversationInput(String input) {
        conversations.accept(input);
    }

    @Override
    public boolean beginConversation(Conversation conversation) {
        return conversations.begin(conversation);
    }

    @Override
    public void abandonConversation(Conversation conversation) {
        conversations.abandon(conversation);
    }

    @Override
    public void abandonConversation(Conversation conversation, ConversationAbandonedEvent details) {
        conversations.abandon(conversation, details);
    }

    @Override
    public boolean isPermissionSet(String name) {
        return perms().isPermissionSet(name);
    }

    @Override
    public boolean isPermissionSet(Permission perm) {
        return perms().isPermissionSet(perm);
    }

    @Override
    public boolean hasPermission(String name) {
        return perms().hasPermission(name);
    }

    @Override
    public boolean hasPermission(Permission perm) {
        return perms().hasPermission(perm);
    }

    @Override
    public PermissionAttachment addAttachment(Plugin plugin, String name, boolean value) {
        return perms().addAttachment(plugin, name, value);
    }

    @Override
    public PermissionAttachment addAttachment(Plugin plugin) {
        return perms().addAttachment(plugin);
    }

    @Override
    public @Nullable PermissionAttachment addAttachment(Plugin plugin, String name, boolean value, int ticks) {
        return perms().addAttachment(plugin, name, value, ticks);
    }

    @Override
    public @Nullable PermissionAttachment addAttachment(Plugin plugin, int ticks) {
        return perms().addAttachment(plugin, ticks);
    }

    @Override
    public void removeAttachment(PermissionAttachment attachment) {
        perms().removeAttachment(attachment);
    }

    @Override
    public void recalculatePermissions() {
        perms().recalculatePermissions();
    }

    @Override
    public Set<PermissionAttachmentInfo> getEffectivePermissions() {
        return perms().getEffectivePermissions();
    }
}
