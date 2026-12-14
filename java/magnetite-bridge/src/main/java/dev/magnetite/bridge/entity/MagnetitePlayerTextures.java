package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import java.net.MalformedURLException;
import java.net.URI;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.Locale;
import java.util.Objects;
import org.bukkit.profile.PlayerTextures;
import org.jspecify.annotations.Nullable;

/** The skin and cape of a profile, read from and written to its textures property. */
final class MagnetitePlayerTextures implements PlayerTextures {

    static final String PROPERTY = "textures";
    private static final String HOST = "textures.minecraft.net";
    private static final String PATH = "/texture/";

    private final MagnetitePlayerProfile profile;

    /** What one property value says. */
    private record Content(@Nullable URL skin, SkinModel model, @Nullable URL cape, long timestamp) {
        static final Content NONE = new Content(null, SkinModel.CLASSIC, null, 0);
    }

    MagnetitePlayerTextures(MagnetitePlayerProfile profile) {
        this.profile = profile;
    }

    private Content content() {
        ProfileProperty held = profile.property(PROPERTY);
        if (held == null) {
            return Content.NONE;
        }
        try {
            String json = new String(Base64.getDecoder().decode(held.getValue()), StandardCharsets.UTF_8);
            JsonObject root = JsonParser.parseString(json).getAsJsonObject();
            JsonObject textures = object(root, "textures");
            JsonObject skin = object(textures, "SKIN");
            boolean slim = "slim".equalsIgnoreCase(text(object(skin, "metadata"), "model"));
            long time = root.get("timestamp") instanceof JsonPrimitive p && p.isNumber() ? p.getAsLong() : 0;
            return new Content(url(text(skin, "url")), slim ? SkinModel.SLIM : SkinModel.CLASSIC,
                    url(text(object(textures, "CAPE"), "url")), time);
        } catch (IllegalArgumentException | IllegalStateException | JsonParseException e) {
            return Content.NONE;
        }
    }

    private static @Nullable JsonObject object(@Nullable JsonObject in, String key) {
        JsonElement e = in == null ? null : in.get(key);
        return e instanceof JsonObject o ? o : null;
    }

    private static @Nullable String text(@Nullable JsonObject in, String key) {
        JsonElement e = in == null ? null : in.get(key);
        return e instanceof JsonPrimitive p ? p.getAsString() : null;
    }

    private static @Nullable URL url(@Nullable String text) {
        try {
            return text == null ? null : URI.create(text).toURL();
        } catch (IllegalArgumentException | MalformedURLException e) {
            return null;
        }
    }

    // Writes a new property, unsigned and without a time, since only Mojang can sign one.
    private void write(@Nullable URL skin, @Nullable SkinModel model, @Nullable URL cape) {
        if (skin == null && cape == null) {
            profile.removeProperty(PROPERTY);
            return;
        }
        JsonObject textures = new JsonObject();
        if (skin != null) {
            JsonObject entry = new JsonObject();
            entry.addProperty("url", skin.toExternalForm());
            if (model != null && model != SkinModel.CLASSIC) {
                JsonObject metadata = new JsonObject();
                metadata.addProperty("model", model.name().toLowerCase(Locale.ROOT));
                entry.add("metadata", metadata);
            }
            textures.add("SKIN", entry);
        }
        if (cape != null) {
            JsonObject entry = new JsonObject();
            entry.addProperty("url", cape.toExternalForm());
            textures.add("CAPE", entry);
        }
        JsonObject root = new JsonObject();
        root.add("textures", textures);
        byte[] json = root.toString().getBytes(StandardCharsets.UTF_8);
        profile.setProperty(new ProfileProperty(PROPERTY, Base64.getEncoder().encodeToString(json)));
    }

    // Clients only load textures from Mojang's own host.
    private static void check(@Nullable URL url) {
        if (url != null && !(url.getHost().equals(HOST) && url.getPath().startsWith(PATH))) {
            throw new IllegalArgumentException("Expected a texture at http://" + HOST + PATH + " but got " + url);
        }
    }

    private static boolean same(@Nullable URL a, @Nullable URL b) {
        return Objects.equals(a == null ? null : a.toExternalForm(), b == null ? null : b.toExternalForm());
    }

    /** Takes over the textures of another profile, keeping a signature made for the same account. */
    void copyFrom(PlayerTextures other) {
        if (other instanceof MagnetitePlayerTextures from) {
            ProfileProperty held = from.profile.property(PROPERTY);
            if (held == null) {
                clear();
                return;
            }
            if (from.profile.equals(profile)) {
                profile.setProperty(held);
                return;
            }
        }
        write(other.getSkin(), other.getSkinModel(), other.getCape());
    }

    @Override
    public boolean isEmpty() {
        Content c = content();
        return c.skin() == null && c.cape() == null;
    }

    @Override
    public void clear() {
        profile.removeProperty(PROPERTY);
    }

    @Override
    public @Nullable URL getSkin() {
        return content().skin();
    }

    @Override
    public void setSkin(@Nullable URL skin) {
        setSkin(skin, SkinModel.CLASSIC);
    }

    @Override
    public void setSkin(@Nullable URL skin, @Nullable SkinModel model) {
        check(skin);
        Content c = content();
        SkinModel wanted = skin == null || model == null ? SkinModel.CLASSIC : model;
        if (!same(c.skin(), skin) || c.model() != wanted) {
            write(skin, wanted, c.cape());
        }
    }

    @Override
    public SkinModel getSkinModel() {
        return content().model();
    }

    @Override
    public @Nullable URL getCape() {
        return content().cape();
    }

    @Override
    public void setCape(@Nullable URL cape) {
        check(cape);
        Content c = content();
        if (!same(c.cape(), cape)) {
            write(c.skin(), c.model(), cape);
        }
    }

    @Override
    public long getTimestamp() {
        return content().timestamp();
    }

    // Clients check the signature themselves, here it only counts whether there is one.
    @Override
    public boolean isSigned() {
        ProfileProperty held = profile.property(PROPERTY);
        return held != null && held.isSigned();
    }

    @Override
    public boolean equals(@Nullable Object obj) {
        return obj instanceof MagnetitePlayerTextures other
                && Objects.equals(profile.property(PROPERTY), other.profile.property(PROPERTY));
    }

    @Override
    public int hashCode() {
        return Objects.hashCode(profile.property(PROPERTY));
    }

    @Override
    public String toString() {
        return "MagnetitePlayerTextures{" + content() + "}";
    }
}
