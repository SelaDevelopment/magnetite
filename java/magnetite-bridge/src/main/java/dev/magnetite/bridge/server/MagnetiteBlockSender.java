package dev.magnetite.bridge.server;

import dev.magnetite.bridge.entity.MagnetiteMob;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.Server;
import org.bukkit.block.Block;
import org.bukkit.command.BlockCommandSender;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.minecart.CommandMinecart;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Sender of a command block like CraftBlockCommandSender, an operator whose output Rust keeps. */
@SuppressWarnings("deprecation")
final class MagnetiteBlockSender implements BlockCommandSender {

    private final Server server;
    private final Block block;
    private final String name;
    private final List<Component> said = new ArrayList<>();
    private final PermissibleBase permissions = new PermissibleBase(this);
    private final Spigot spigot = new Spigot() {
        @Override
        public void sendMessage(BaseComponent component) {
            sendMessage(new BaseComponent[] {component});
        }

        @Override
        public void sendMessage(BaseComponent... components) {
            MagnetiteBlockSender.this.sendMessage(BaseComponent.toLegacyText(components));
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

    MagnetiteBlockSender(Server server, Block block, String name) {
        this.server = server;
        this.block = block;
        this.name = name;
    }

    /** Messages the sender got, in order. */
    List<Component> said() {
        return said;
    }

    /** Makes a command block minecart the sender like CraftMinecartCommand. */
    CommandSender asMinecart(int id) {
        if (!(MagnetiteMob.byId(id) instanceof CommandMinecart cart)) {
            return this;
        }
        MagnetiteBlockSender self = this;
        InvocationHandler handler = (proxy, method, args) -> {
            Class<?> owner = method.getDeclaringClass();
            Object target = owner != Object.class && owner.isInstance(self) ? self : cart;
            try {
                return method.invoke(target, args);
            } catch (InvocationTargetException e) {
                throw e.getCause();
            }
        };
        return (CommandSender) Proxy.newProxyInstance(CommandMinecart.class.getClassLoader(),
                new Class<?>[] {CommandMinecart.class}, handler);
    }

    @Override
    public Block getBlock() {
        return block;
    }

    @Override
    public void sendMessage(Component message) {
        said.add(message);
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
    public Server getServer() {
        return server;
    }

    @Override
    public String getName() {
        return name;
    }

    @Override
    public Component name() {
        return Component.text(name);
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
        throw new UnsupportedOperationException("A command block is always an operator");
    }
}
