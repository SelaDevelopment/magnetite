package dev.magnetite.bridge.world;

import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.inventory.ProfileComponent;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import java.util.function.Consumer;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.OfflinePlayer;
import org.bukkit.SkullType;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.Directional;
import org.bukkit.block.data.Rotatable;
import org.bukkit.profile.PlayerProfile;
import org.jspecify.annotations.Nullable;

/** The Skull methods of a head block state, like Paper CraftSkull. */
@SuppressWarnings({"deprecation", "removal"})
final class SkullStates {

    private static final String PROFILE = "profile";
    private static final int MAX_OWNER_LENGTH = 16;

    private SkullStates() {
    }

    /** Answers a Skull method. */
    static @Nullable Object call(TileStates tile, BlockData data, Consumer<BlockData> setData, String n, Object[] a) {
        switch (n) {
            case "hasOwner" -> {
                return profile(tile) != null;
            }
            case "getOwner" -> {
                MagnetitePlayerProfile p = profile(tile);
                return p == null ? null : p.getName();
            }
            case "setOwner" -> {
                String name = (String) a[0];
                if (name == null || name.length() > MAX_OWNER_LENGTH) {
                    return false;
                }
                put(tile, ProfileComponent.write(null, name, null));
                return true;
            }
            case "getPlayerProfile", "getOwnerProfile" -> {
                return profile(tile);
            }
            case "setPlayerProfile" -> {
                put(tile, ProfileComponent.write(Objects.requireNonNull(
                        (PlayerProfile) a[0], "profile")));
                return null;
            }
            case "setOwnerProfile" -> {
                put(tile, ProfileComponent.write((PlayerProfile) a[0]));
                return null;
            }
            case "getOwningPlayer" -> {
                MagnetitePlayerProfile p = profile(tile);
                if (p == null) {
                    return null;
                }
                UUID id = p.getId();
                String name = p.getName();
                return id != null ? Bukkit.getOfflinePlayer(id) : name == null ? null : Bukkit.getOfflinePlayer(name);
            }
            case "setOwningPlayer" -> {
                OfflinePlayer player = Objects.requireNonNull((OfflinePlayer) a[0], "player");
                put(tile, ProfileComponent.write(ProfileComponent.owner(player)));
                return null;
            }
            case "getProfile" -> {
                return a.length == 0 ? ProfileComponent.resolvable(tile.data().get(PROFILE)) : TileStates.UNHANDLED;
            }
            case "setProfile" -> {
                if (a.length != 1 || a[0] != null && !(a[0] instanceof ResolvableProfile)) {
                    return TileStates.UNHANDLED;
                }
                put(tile, a[0] == null ? null : ProfileComponent.resolvableNbt((ResolvableProfile) a[0]));
                return null;
            }
            case "getNoteBlockSound" -> {
                return tile.data().get("note_block_sound") instanceof String s ? NamespacedKey.fromString(s) : null;
            }
            case "setNoteBlockSound" -> {
                set(tile, "note_block_sound", a[0] == null ? null : a[0].toString());
                return null;
            }
            case "customName" -> {
                if (a.length == 0) {
                    Object name = tile.data().get("custom_name");
                    return name == null ? null : TileStates.fromTag(name);
                }
                set(tile, "custom_name", a[0] == null ? null : TileStates.toTag((Component) a[0]));
                return null;
            }
            case "getRotation" -> {
                return data instanceof Rotatable r ? r.getRotation() : data instanceof Directional d ? d.getFacing()
                        : BlockFace.NORTH;
            }
            case "setRotation" -> {
                BlockFace face = Objects.requireNonNull((BlockFace) a[0], "rotation");
                BlockData changed = data.clone();
                if (changed instanceof Rotatable r) {
                    r.setRotation(face);
                } else if (changed instanceof Directional d) {
                    d.setFacing(face);
                }
                setData.accept(changed);
                return null;
            }
            case "getSkullType" -> {
                return skullType(data.getMaterial().getKey().getKey());
            }
            case "setSkullType" -> {
                throw new UnsupportedOperationException("Must change block type");
            }
            default -> {
                return TileStates.UNHANDLED;
            }
        }
    }

    private static @Nullable MagnetitePlayerProfile profile(TileStates tile) {
        return ProfileComponent.read(tile.data().get(PROFILE));
    }

    private static void put(TileStates tile, @Nullable Object profile) {
        set(tile, PROFILE, profile);
    }

    private static void set(TileStates tile, String key, @Nullable Object value) {
        Map<String, Object> data = tile.data();
        if (value == null) {
            data.remove(key);
        } else {
            data.put(key, value);
        }
        tile.changed();
    }

    private static SkullType skullType(String block) {
        if (block.startsWith("wither_skeleton")) {
            return SkullType.WITHER;
        }
        if (block.startsWith("skeleton")) {
            return SkullType.SKELETON;
        }
        if (block.startsWith("zombie")) {
            return SkullType.ZOMBIE;
        }
        if (block.startsWith("creeper")) {
            return SkullType.CREEPER;
        }
        if (block.startsWith("dragon")) {
            return SkullType.DRAGON;
        }
        if (block.startsWith("piglin")) {
            return SkullType.PIGLIN;
        }
        return SkullType.PLAYER;
    }
}
