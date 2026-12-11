package dev.magnetite.bridge.entity;

import static dev.magnetite.bridge.entity.MobState.bool;
import static dev.magnetite.bridge.entity.MobState.num;
import static dev.magnetite.bridge.entity.MobState.on;
import static dev.magnetite.bridge.entity.MobState.put;
import static dev.magnetite.bridge.entity.MobState.text;

import com.destroystokyo.paper.SkinParts;
import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.entity.Mannequin;
import org.bukkit.entity.Pose;
import org.bukkit.inventory.MainHand;
import org.bukkit.profile.PlayerTextures;
import org.jspecify.annotations.Nullable;

/** The Paper Mannequin methods like CraftMannequin, with the profile as vanilla codec JSON. */
public final class SpeciesMannequin {

    /** The poses a mannequin may hold, like Mannequin VALID_POSES. */
    public static final Set<Pose> VALID_POSES = Set.of(Pose.STANDING, Pose.SNEAKING, Pose.SWIMMING,
            Pose.FALL_FLYING, Pose.SLEEPING);

    /** The translation key of the label a mannequin shows by default. */
    public static final String DEFAULT_DESCRIPTION = "entity.minecraft.mannequin.label";

    private SpeciesMannequin() {
    }

    static void register() {
        Class<?> c = Mannequin.class;
        bool(c, "isImmovable", "setImmovable", "immovable");
        on(c, "getProfile", 0, (id, s, a) -> profile(text(id, "profile")));
        on(c, "setProfile", 1, (id, s, a) -> {
            if (a[0] == null) {
                throw new IllegalArgumentException("profile cannot be null");
            }
            return put(id, "profile", json((ResolvableProfile) a[0]));
        });
        on(c, "getSkinParts", 0,
                (id, s, a) -> ClientOptions.skinParts((int) num(id, "skin_parts", 0x7F)).mutableCopy());
        on(c, "setSkinParts", 1, (id, s, a) -> {
            if (a[0] == null) {
                throw new IllegalArgumentException("parts cannot be null");
            }
            return put(id, "skin_parts", ((SkinParts) a[0]).getRaw() & 0x7F);
        });
        on(c, "getDescription", 0, (id, s, a) -> {
            String json = text(id, "description");
            return json.isEmpty() ? null : Text.fromJson(json);
        });
        // A null label hides it, like CraftMannequin setDescription.
        on(c, "setDescription", 1,
                (id, s, a) -> put(id, "description", a[0] == null ? "" : Text.toJson((Component) a[0])));
        on(c, "getMainHand", 0, (id, s, a) -> num(id, "main_hand", 1) == 0 ? MainHand.LEFT : MainHand.RIGHT);
        on(c, "setMainHand", 1, (id, s, a) -> {
            if (a[0] == null) {
                throw new IllegalArgumentException("hand cannot be null");
            }
            return put(id, "main_hand", a[0] == MainHand.LEFT ? 0 : 1);
        });
        // Only the mannequin poses are allowed, the entity API sets the pose itself.
        on(c, "setPose", (id, s, a) -> {
            if (!(a[0] instanceof Pose p) || !VALID_POSES.contains(p)) {
                throw new IllegalArgumentException("Invalid pose for mannequin: " + a[0]);
            }
            return MobState.SKIP;
        });
    }

    /** The empty profile, like Mannequin DEFAULT_PROFILE. */
    public static ResolvableProfile defaultProfile() {
        return ResolvableProfile.resolvableProfile().build();
    }

    /** The label a mannequin shows by default, like Mannequin DEFAULT_DESCRIPTION. */
    public static Component defaultDescription() {
        return Component.translatable(DEFAULT_DESCRIPTION);
    }

    private static @Nullable String str(JsonObject o, String key) {
        JsonElement e = o.get(key);
        return e == null || !e.isJsonPrimitive() ? null : e.getAsString();
    }

    private static @Nullable Key key(@Nullable String s) {
        return s == null ? null : Key.key(s);
    }

    /** Reads the JSON form of a profile, empty for the empty profile. */
    static ResolvableProfile profile(String json) {
        ResolvableProfile.Builder b = ResolvableProfile.resolvableProfile();
        if (json.isEmpty()) {
            return b.build();
        }
        JsonObject o = JsonParser.parseString(json).getAsJsonObject();
        b.name(str(o, "name"));
        String id = str(o, "id");
        b.uuid(id == null ? null : UUID.fromString(id));
        if (o.get("properties") instanceof JsonArray list) {
            for (JsonElement e : list) {
                JsonObject p = e.getAsJsonObject();
                b.addProperty(new ProfileProperty(str(p, "name"), str(p, "value"), str(p, "signature")));
            }
        }
        String model = str(o, "model");
        b.skinPatch(patch -> patch.body(key(str(o, "texture"))).cape(key(str(o, "cape")))
                .elytra(key(str(o, "elytra"))).model(model == null ? null : "slim".equals(model)
                        ? PlayerTextures.SkinModel.SLIM : PlayerTextures.SkinModel.CLASSIC));
        return b.build();
    }

    /** Writes the JSON form of a profile. */
    static String json(ResolvableProfile profile) {
        JsonObject o = new JsonObject();
        if (profile.name() != null) {
            o.addProperty("name", profile.name());
        }
        if (profile.uuid() != null) {
            o.addProperty("id", profile.uuid().toString());
        }
        if (!profile.properties().isEmpty()) {
            JsonArray list = new JsonArray();
            for (ProfileProperty p : profile.properties()) {
                JsonObject e = new JsonObject();
                e.addProperty("name", p.getName());
                e.addProperty("value", p.getValue());
                if (p.getSignature() != null) {
                    e.addProperty("signature", p.getSignature());
                }
                list.add(e);
            }
            o.add("properties", list);
        }
        ResolvableProfile.SkinPatch skin = profile.skinPatch();
        if (skin.body() != null) {
            o.addProperty("texture", skin.body().asString());
        }
        if (skin.cape() != null) {
            o.addProperty("cape", skin.cape().asString());
        }
        if (skin.elytra() != null) {
            o.addProperty("elytra", skin.elytra().asString());
        }
        if (skin.model() != null) {
            o.addProperty("model", skin.model() == PlayerTextures.SkinModel.SLIM ? "slim" : "wide");
        }
        return o.toString();
    }
}
