package dev.magnetite.bridge.command;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.permissions.Permissible;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionDefault;
import org.bukkit.util.permissions.DefaultPermissions;

/** The top level commands Rust runs, with the permission Paper checks for each. */
public final class VanillaCommands {

    /** Gate of a vanilla command, the level or the permission. */
    public static final int GATE_VANILLA = 0;
    /** Gate of a Bukkit style command, the permission only. */
    public static final int GATE_PERMISSION = 1;
    /** Gate of a command everyone may use. */
    public static final int GATE_OPEN = 2;

    private static volatile List<Root> roots;

    private VanillaCommands() {
    }

    /** One top level command. */
    public record Root(String label, int gate, int level, String permission) {

        /** Tells whether a sender may use the command, like the requirement Paper puts on it. */
        public boolean allowed(Permissible sender, int opLevel) {
            return switch (gate) {
                case GATE_VANILLA -> level == 0 ? sender.hasPermission(permission)
                        : opLevel >= level || sender.hasPermission(permission);
                case GATE_PERMISSION -> sender.hasPermission(permission);
                default -> true;
            };
        }
    }

    /** Returns the commands Rust told about, read once through host call 53. */
    public static List<Root> roots() {
        List<Root> known = roots;
        if (known != null) {
            return known;
        }
        if (!HostCall.available()) {
            return List.of();
        }
        HostCall.Result r = HostCall.call(HostCall.VANILLA_COMMANDS, 0, new byte[0]);
        if (!r.ok()) {
            return List.of();
        }
        known = parse(r.reader());
        roots = known;
        return known;
    }

    /** Reads the answer of host call 53. */
    public static List<Root> parse(Wire.Reader in) {
        int n = in.i32();
        List<Root> out = new ArrayList<>(Math.max(0, n));
        for (int i = 0; i < n; i++) {
            out.add(new Root(in.text(), in.i32(), in.i32(), in.text()));
        }
        return List.copyOf(out);
    }

    /** Sets the commands, for tests and for a server without the host call. */
    public static void set(List<Root> list) {
        roots = List.copyOf(list);
    }

    /** Registers the vanilla permissions like CraftBukkit, with level zero commands open to all. */
    public static void registerPermissions() {
        Permission parent = DefaultPermissions.registerPermission("minecraft",
                "Gives the user the ability to use all vanilla utilities and commands");
        Permission commands = DefaultPermissions.registerPermission("minecraft.command",
                "Gives the user the ability to use all vanilla minecraft commands", parent);
        for (Root root : roots()) {
            if (root.gate() == GATE_VANILLA && root.level() == 0 && commands.getChildren().get(root.permission()) == null) {
                DefaultPermissions.registerPermission(root.permission(), "Allows the user to use /" + root.label(),
                        PermissionDefault.TRUE, commands);
            }
        }
        DefaultPermissions.registerPermission("minecraft.nbt.place",
                "Gives the user the ability to place restricted blocks with NBT in creative", PermissionDefault.OP, parent);
        DefaultPermissions.registerPermission("minecraft.nbt.copy",
                "Gives the user the ability to copy NBT in creative", PermissionDefault.TRUE, parent);
        DefaultPermissions.registerPermission("minecraft.debugstick",
                "Gives the user the ability to use the debug stick in creative", PermissionDefault.OP, parent);
        DefaultPermissions.registerPermission("minecraft.debugstick.always",
                "Gives the user the ability to use the debug stick in all game modes", PermissionDefault.FALSE);
        DefaultPermissions.registerPermission("minecraft.commandblock",
                "Gives the user the ability to use command blocks.", PermissionDefault.OP, parent);
        commands.recalculatePermissibles();
        parent.recalculatePermissibles();
    }
}
