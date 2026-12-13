package dev.magnetite.bridge.inventory;

import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import org.bukkit.OfflinePlayer;
import org.bukkit.entity.Player;
import org.bukkit.profile.PlayerProfile;
import org.jspecify.annotations.Nullable;

/** The profile of a head as NBT, the same for the item component and the skull block entity. */
@SuppressWarnings({"deprecation", "removal"})
public final class ProfileComponent {

    private ProfileComponent() {
    }

    /** Reads a profile component, a bare name or a compound with name, id and properties. */
    public static @Nullable MagnetitePlayerProfile read(@Nullable Object nbt) {
        if (nbt instanceof String name) {
            return name.isEmpty() ? null : MagnetitePlayerProfile.ofData(null, name, List.of());
        }
        if (!(nbt instanceof Map<?, ?> m)) {
            return null;
        }
        String name = m.get("name") instanceof String s && !s.isEmpty() ? s : null;
        UUID id = MetaComponents.intsToUuid(m.get("id"));
        List<ProfileProperty> props = new ArrayList<>();
        if (m.get("properties") instanceof List<?> list) {
            for (Object o : list) {
                if (o instanceof Map<?, ?> p && p.get("name") instanceof String pn
                        && p.get("value") instanceof String pv) {
                    props.add(new ProfileProperty(pn, pv, p.get("signature") instanceof String sig ? sig : null));
                }
            }
        }
        return MagnetitePlayerProfile.ofData(id, name, props);
    }

    /** Writes a profile component. */
    public static @Nullable Object write(@Nullable UUID id, @Nullable String name,
            @Nullable Iterable<ProfileProperty> props) {
        List<Object> list = new ArrayList<>();
        if (props != null) {
            for (ProfileProperty p : props) {
                Map<String, Object> entry = Nbt.compound();
                entry.put("name", p.getName());
                entry.put("value", p.getValue());
                if (p.getSignature() != null) {
                    entry.put("signature", p.getSignature());
                }
                list.add(entry);
            }
        }
        if (id == null && name == null && list.isEmpty()) {
            return null;
        }
        Map<String, Object> c = Nbt.compound();
        if (name != null) {
            c.put("name", name);
        }
        if (id != null) {
            c.put("id", MetaComponents.uuidToInts(id));
        }
        if (!list.isEmpty()) {
            c.put("properties", list);
        }
        return c;
    }

    /** Writes the profile component of a profile. Paper profiles carry their properties. */
    public static @Nullable Object write(@Nullable PlayerProfile profile) {
        if (profile == null) {
            return null;
        }
        Iterable<ProfileProperty> props = profile instanceof com.destroystokyo.paper.profile.PlayerProfile p
                ? p.getProperties() : null;
        return write(profile.getUniqueId(), profile.getName(), props);
    }

    /** Returns the profile a head of a player gets. */
    public static PlayerProfile owner(OfflinePlayer player) {
        if (player instanceof Player online && online.isOnline()) {
            return online.getPlayerProfile();
        }
        return MagnetitePlayerProfile.of(player.getUniqueId(), player.getName());
    }

    /** Reads a profile component as the Paper data component value. */
    public static @Nullable ResolvableProfile resolvable(@Nullable Object nbt) {
        return nbt == null ? null : ComponentAdapters.profile(nbt);
    }

    /** Writes the Paper data component value as a profile component. */
    public static Object resolvableNbt(ResolvableProfile value) {
        return ComponentAdapters.profileNbt(value);
    }
}
