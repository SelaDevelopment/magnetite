package dev.magnetite.bridge.plugin;

import com.google.common.collect.ImmutableSet;
import io.papermc.paper.plugin.PermissionManager;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.WeakHashMap;
import org.bukkit.permissions.Permissible;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionDefault;
import org.bukkit.plugin.SimplePluginManager;
import org.jspecify.annotations.Nullable;

/** Registered permissions, their defaults and subscriptions, with the Bukkit rules. */
@SuppressWarnings("removal")
public final class PermissionRegistry implements PermissionManager {

    private final SimplePluginManager maps;

    /** Creates the registry over the maps of a plugin manager. */
    public PermissionRegistry(SimplePluginManager maps) {
        this.maps = maps;
    }

    private static String key(String name) {
        return name.toLowerCase(Locale.ROOT);
    }

    @Override
    public synchronized @Nullable Permission getPermission(String name) {
        return maps.permissions.get(key(name));
    }

    @Override
    public void addPermission(Permission perm) {
        addPermission(perm, true);
    }

    private void addPermission(Permission perm, boolean dirty) {
        String name = key(perm.getName());
        synchronized (this) {
            if (maps.permissions.containsKey(name)) {
                throw new IllegalArgumentException("The permission " + name + " is already defined");
            }
            maps.permissions.put(name, perm);
        }
        calculateDefault(perm, dirty);
    }

    @Override
    public void addPermissions(List<Permission> perms) {
        for (Permission perm : perms) {
            addPermission(perm, false);
        }
        dirty(true);
        dirty(false);
    }

    @Override
    public synchronized void removePermission(Permission perm) {
        removePermission(perm.getName());
    }

    @Override
    public synchronized void removePermission(String name) {
        maps.permissions.remove(key(name));
    }

    @Override
    public synchronized Set<Permission> getDefaultPermissions(boolean op) {
        Set<Permission> defaults = maps.defaultPerms.get(op);
        return defaults == null ? ImmutableSet.of() : ImmutableSet.copyOf(defaults);
    }

    @Override
    public void recalculatePermissionDefaults(Permission perm) {
        synchronized (this) {
            if (perm == null || !maps.permissions.containsKey(key(perm.getName()))) {
                return;
            }
            defaults(true).remove(perm);
            defaults(false).remove(perm);
        }
        calculateDefault(perm, true);
    }

    private Set<Permission> defaults(boolean op) {
        return maps.defaultPerms.computeIfAbsent(op, k -> new LinkedHashSet<>());
    }

    private void calculateDefault(Permission perm, boolean dirty) {
        PermissionDefault def = perm.getDefault();
        if (def == PermissionDefault.OP || def == PermissionDefault.TRUE) {
            synchronized (this) {
                defaults(true).add(perm);
            }
            if (dirty) {
                dirty(true);
            }
        }
        if (def == PermissionDefault.NOT_OP || def == PermissionDefault.TRUE) {
            synchronized (this) {
                defaults(false).add(perm);
            }
            if (dirty) {
                dirty(false);
            }
        }
    }

    private void dirty(boolean op) {
        for (Permissible p : getDefaultPermSubscriptions(op)) {
            p.recalculatePermissions();
        }
    }

    @Override
    public synchronized void subscribeToPermission(String permission, Permissible permissible) {
        String name = key(permission);
        Map<Permissible, Boolean> map = maps.permSubs.get(name);
        if (map == null) {
            map = new WeakHashMap<>();
            maps.permSubs.put(name, map);
        }
        map.put(permissible, true);
    }

    @Override
    public synchronized void unsubscribeFromPermission(String permission, Permissible permissible) {
        String name = key(permission);
        Map<Permissible, Boolean> map = maps.permSubs.get(name);
        if (map != null) {
            map.remove(permissible);
            if (map.isEmpty()) {
                maps.permSubs.remove(name);
            }
        }
    }

    @Override
    public synchronized Set<Permissible> getPermissionSubscriptions(String permission) {
        Map<Permissible, Boolean> map = maps.permSubs.get(key(permission));
        return map == null ? ImmutableSet.of() : ImmutableSet.copyOf(map.keySet());
    }

    @Override
    public synchronized void subscribeToDefaultPerms(boolean op, Permissible permissible) {
        Map<Permissible, Boolean> map = maps.defSubs.get(op);
        if (map == null) {
            map = new WeakHashMap<>();
            maps.defSubs.put(op, map);
        }
        map.put(permissible, true);
    }

    @Override
    public synchronized void unsubscribeFromDefaultPerms(boolean op, Permissible permissible) {
        Map<Permissible, Boolean> map = maps.defSubs.get(op);
        if (map != null) {
            map.remove(permissible);
            if (map.isEmpty()) {
                maps.defSubs.remove(op);
            }
        }
    }

    @Override
    public synchronized Set<Permissible> getDefaultPermSubscriptions(boolean op) {
        Map<Permissible, Boolean> map = maps.defSubs.get(op);
        return map == null ? ImmutableSet.of() : ImmutableSet.copyOf(map.keySet());
    }

    @Override
    public synchronized Set<Permission> getPermissions() {
        return new HashSet<>(maps.permissions.values());
    }

    @Override
    public synchronized void clearPermissions() {
        maps.permissions.clear();
        defaults(true).clear();
        defaults(false).clear();
    }
}
