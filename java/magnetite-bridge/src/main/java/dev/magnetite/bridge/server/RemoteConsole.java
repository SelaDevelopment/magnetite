package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.Server;
import org.bukkit.command.RemoteConsoleCommandSender;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Sender of an RCON command like CraftRemoteConsoleCommandSender, whose reply goes to Rust. */
@SuppressWarnings("deprecation")
final class RemoteConsole implements RemoteConsoleCommandSender {

    private static final int STATE = 0;
    private static final int OUTPUT = 1;

    private final Server server;
    private final SocketAddress address;
    private final PermissibleBase permissions = new PermissibleBase(this);
    private final Spigot spigot = new Spigot() {
        @Override
        public void sendMessage(BaseComponent component) {
            sendMessage(new BaseComponent[] {component});
        }

        @Override
        public void sendMessage(BaseComponent... components) {
            RemoteConsole.this.sendMessage(BaseComponent.toLegacyText(components));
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

    private RemoteConsole(Server server, SocketAddress address) {
        this.server = server;
        this.address = address;
    }

    /** Returns the sender of the RCON command Rust runs on this thread, or null. */
    static @Nullable RemoteConsole running(Server server) {
        HostCall.Result r = HostCall.call(HostCall.REMOTE_CONSOLE, 0, new Wire.Writer().i32(STATE).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        String peer = in.text();
        int colon = peer.lastIndexOf(':');
        InetSocketAddress address;
        try {
            address = InetSocketAddress.createUnresolved(peer.substring(0, colon), Integer.parseInt(peer.substring(colon + 1)));
        } catch (RuntimeException e) {
            address = InetSocketAddress.createUnresolved("127.0.0.1", 0);
        }
        return new RemoteConsole(server, address);
    }

    @Override
    public SocketAddress getAddress() {
        return address;
    }

    // Like Paper every text message ends with a line break, to keep plugin output readable.
    @Override
    public void sendMessage(String message) {
        HostCall.call(HostCall.REMOTE_CONSOLE, 0, new Wire.Writer().i32(OUTPUT).text(message + "\n").toBytes());
    }

    // Like Paper a component reaches the reply as plain text with no line break.
    @Override
    public void sendMessage(Component message) {
        HostCall.call(HostCall.REMOTE_CONSOLE, 0, new Wire.Writer().i32(OUTPUT).text(Text.toPlain(message)).toBytes());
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
    public Server getServer() {
        return server;
    }

    @Override
    public String getName() {
        return "Rcon";
    }

    @Override
    public Component name() {
        return Component.text(getName());
    }

    @Override
    public Spigot spigot() {
        return spigot;
    }

    @Override
    public boolean isPermissionSet(String perm) {
        return permissions.isPermissionSet(perm);
    }

    @Override
    public boolean isPermissionSet(Permission perm) {
        return permissions.isPermissionSet(perm);
    }

    @Override
    public boolean hasPermission(String perm) {
        return permissions.hasPermission(perm);
    }

    @Override
    public boolean hasPermission(Permission perm) {
        return permissions.hasPermission(perm);
    }

    @Override
    public PermissionAttachment addAttachment(Plugin plugin, String perm, boolean value) {
        return permissions.addAttachment(plugin, perm, value);
    }

    @Override
    public PermissionAttachment addAttachment(Plugin plugin) {
        return permissions.addAttachment(plugin);
    }

    @Override
    public @Nullable PermissionAttachment addAttachment(Plugin plugin, String perm, boolean value, int ticks) {
        return permissions.addAttachment(plugin, perm, value, ticks);
    }

    @Override
    public @Nullable PermissionAttachment addAttachment(Plugin plugin, int ticks) {
        return permissions.addAttachment(plugin, ticks);
    }

    @Override
    public void removeAttachment(PermissionAttachment attachment) {
        permissions.removeAttachment(attachment);
    }

    @Override
    public void recalculatePermissions() {
        permissions.recalculatePermissions();
    }

    @Override
    public Set<PermissionAttachmentInfo> getEffectivePermissions() {
        return permissions.getEffectivePermissions();
    }

    @Override
    public boolean isOp() {
        return true;
    }

    @Override
    public void setOp(boolean value) {
        throw new UnsupportedOperationException("Cannot change operator status of remote controller.");
    }
}
