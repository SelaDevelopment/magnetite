package dev.magnetite.bridge.inventory;

import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.common.base.Preconditions;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.FireworkEffect;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.OfflinePlayer;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.block.banner.Pattern;
import org.bukkit.block.banner.PatternType;
import org.bukkit.inventory.ItemStack;
import org.bukkit.map.MapView;
import org.bukkit.potion.PotionData;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;
import org.bukkit.profile.PlayerProfile;
import org.jspecify.annotations.Nullable;

/** Typed item meta views over raw item components. */
@SuppressWarnings({"deprecation", "removal"})
final class MetaComponents {

    /** Returned when no typed meta handles the call. */
    static final Object UNHANDLED = new Object();

    private static final int DEFAULT_LEATHER = 0xA06540;
    private static final int WATER_COLOR = 0x385DC6;

    private MetaComponents() {
    }

    /** Handles one call of a typed meta. */
    static @Nullable Object handle(Object self, Map<String, Object> raw, MetaKind kind, String n, Object[] args) {
        return switch (kind) {
            case SKULL -> skull(raw, n, args);
            case LEATHER_ARMOR -> leather(raw, n, args);
            case COLORABLE_ARMOR -> {
                Object out = leather(raw, n, args);
                yield out == UNHANDLED ? MetaKinds.trim(raw, n, args) : out;
            }
            case POTION -> potion(raw, n, args);
            case BOOK -> MetaBooks.handle(self, raw, false, n, args);
            case BOOK_SIGNED -> MetaBooks.handle(self, raw, true, n, args);
            case BANNER -> banner(raw, n, args);
            case SHIELD -> {
                Object out = banner(raw, n, args);
                yield out == UNHANDLED ? MetaKinds.shield(raw, n, args) : out;
            }
            case FIREWORK -> firework(raw, n, args);
            case FIREWORK_EFFECT -> fireworkEffect(raw, n, args);
            case MAP -> map(raw, n, args);
            case COMPASS -> compass(raw, n, args);
            case BUNDLE -> itemList(raw, "bundle_contents", n, args, "hasItems", "getItems", "setItems", "addItem");
            case CROSSBOW -> itemList(raw, "charged_projectiles", n, args, "hasChargedProjectiles",
                    "getChargedProjectiles", "setChargedProjectiles", "addChargedProjectile");
            default -> MetaKinds.handle(raw, kind, n, args);
        };
    }

    // Small NBT helpers.

    private static @Nullable Map<String, Object> compound(Map<String, Object> raw, String key) {
        return raw.get(key) instanceof Map<?, ?> m ? castMap(m) : null;
    }

    @SuppressWarnings("unchecked")
    static Map<String, Object> castMap(Map<?, ?> m) {
        return (Map<String, Object>) m;
    }

    private static Map<String, Object> edit(Map<String, Object> raw, String key) {
        Map<String, Object> c = compound(raw, key);
        return c == null ? Nbt.compound() : c;
    }

    // Stores a compound.
    private static void save(Map<String, Object> raw, String key, Map<String, Object> value) {
        put(raw, key, value.isEmpty() ? null : value);
    }

    /** Sets or removes one field. */
    static void put(Map<String, Object> raw, String key, @Nullable Object value) {
        if (value == null) {
            raw.remove(key);
        } else {
            raw.put(key, value);
        }
    }

    private static List<Object> listOf(@Nullable Object value) {
        return value instanceof List<?> l ? new ArrayList<>(l) : new ArrayList<>();
    }

    static boolean bool(@Nullable Object value, boolean fallback) {
        if (value instanceof Number num) {
            return num.intValue() != 0;
        }
        return value instanceof Boolean b ? b : fallback;
    }

    static Byte flag(boolean value) {
        return (byte) (value ? 1 : 0);
    }

    static int number(@Nullable Object value, int fallback) {
        return value instanceof Number num ? num.intValue() : fallback;
    }

    private static Color color(int rgb) {
        return Color.fromRGB(rgb & 0xFFFFFF);
    }

    static int[] uuidToInts(UUID id) {
        long hi = id.getMostSignificantBits();
        long lo = id.getLeastSignificantBits();
        return new int[] {(int) (hi >> 32), (int) hi, (int) (lo >> 32), (int) lo};
    }

    static @Nullable UUID intsToUuid(@Nullable Object value) {
        if (value instanceof int[] a && a.length == 4) {
            return new UUID(((long) a[0] << 32) | (a[1] & 0xFFFFFFFFL), ((long) a[2] << 32) | (a[3] & 0xFFFFFFFFL));
        }
        return null;
    }

    static @Nullable NamespacedKey key(@Nullable Object value) {
        return value instanceof String s ? NamespacedKey.fromString(s) : null;
    }

    // Text components cross as JSON converted to NBT.

    private static Object jsonToNbt(JsonElement e) {
        if (e instanceof JsonObject o) {
            Map<String, Object> out = Nbt.compound();
            o.entrySet().forEach(entry -> out.put(entry.getKey(), jsonToNbt(entry.getValue())));
            return out;
        }
        if (e instanceof JsonArray a) {
            List<Object> out = new ArrayList<>();
            a.forEach(item -> out.add(jsonToNbt(item)));
            return out;
        }
        if (e instanceof JsonPrimitive p) {
            if (p.isBoolean()) {
                return flag(p.getAsBoolean());
            }
            if (p.isNumber()) {
                double d = p.getAsDouble();
                return d == Math.rint(d) && Math.abs(d) < Integer.MAX_VALUE ? (Object) (int) d : (Object) d;
            }
            return p.getAsString();
        }
        return "";
    }

    private static JsonElement nbtToJson(@Nullable Object v) {
        if (v instanceof Map<?, ?> m) {
            JsonObject out = new JsonObject();
            m.forEach((k, val) -> out.add(String.valueOf(k), nbtToJson(val)));
            return out;
        }
        if (v instanceof List<?> l) {
            JsonArray out = new JsonArray();
            l.forEach(item -> out.add(nbtToJson(item)));
            return out;
        }
        if (v instanceof Byte b) {
            return new JsonPrimitive(b != 0);
        }
        if (v instanceof Number num) {
            return new JsonPrimitive(num);
        }
        return new JsonPrimitive(v == null ? "" : String.valueOf(v));
    }

    static Object componentToNbt(Component component) {
        return jsonToNbt(JsonParser.parseString(Text.toJson(component)));
    }

    static Component nbtToComponent(@Nullable Object value) {
        return Text.fromJson(nbtToJson(value).toString());
    }

    // Skull.

    private static @Nullable MagnetitePlayerProfile readProfile(Map<String, Object> raw) {
        return ProfileComponent.read(raw.get("profile"));
    }

    private static void writeProfile(Map<String, Object> raw, @Nullable UUID id, @Nullable String name,
            @Nullable Iterable<ProfileProperty> props) {
        putProfile(raw, ProfileComponent.write(id, name, props));
    }

    private static void setProfile(Map<String, Object> raw, @Nullable PlayerProfile profile) {
        putProfile(raw, ProfileComponent.write(profile));
    }

    private static void putProfile(Map<String, Object> raw, @Nullable Object nbt) {
        if (nbt == null) {
            raw.remove("profile");
        } else {
            raw.put("profile", nbt);
        }
    }

    private static @Nullable Object skull(Map<String, Object> raw, String n, Object[] a) {
        switch (n) {
            case "hasOwner" -> {
                return readProfile(raw) != null;
            }
            case "getOwner" -> {
                MagnetitePlayerProfile p = readProfile(raw);
                return p == null ? null : p.getName();
            }
            case "setOwner" -> {
                String name = (String) a[0];
                if (name != null && name.length() > 16) {
                    return false;
                }
                writeProfile(raw, null, name, null);
                return true;
            }
            case "getPlayerProfile", "getOwnerProfile" -> {
                return readProfile(raw);
            }
            case "setPlayerProfile", "setOwnerProfile" -> {
                setProfile(raw, (PlayerProfile) a[0]);
                return null;
            }
            case "getOwningPlayer" -> {
                MagnetitePlayerProfile p = readProfile(raw);
                if (p == null) {
                    return null;
                }
                UUID id = p.getId();
                String name = p.getName();
                return id != null ? Bukkit.getOfflinePlayer(id) : name == null ? null : Bukkit.getOfflinePlayer(name);
            }
            case "setOwningPlayer" -> {
                OfflinePlayer player = (OfflinePlayer) a[0];
                setProfile(raw, player == null ? null : ProfileComponent.owner(player));
                return true;
            }
            case "getNoteBlockSound" -> {
                return key(raw.get("note_block_sound"));
            }
            case "setNoteBlockSound" -> {
                NamespacedKey sound = (NamespacedKey) a[0];
                if (sound == null) {
                    raw.remove("note_block_sound");
                } else {
                    raw.put("note_block_sound", sound.toString());
                }
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    // Leather armor.

    private static @Nullable Integer dyed(Map<String, Object> raw) {
        Object v = raw.get("dyed_color");
        if (v instanceof Map<?, ?> m) {
            v = m.get("rgb");
        }
        return v instanceof Number num ? num.intValue() & 0xFFFFFF : null;
    }

    private static @Nullable Object leather(Map<String, Object> raw, String n, Object[] a) {
        switch (n) {
            case "getColor" -> {
                Integer rgb = dyed(raw);
                return color(rgb == null ? DEFAULT_LEATHER : rgb);
            }
            case "setColor" -> {
                Color c = (Color) a[0];
                if (c == null) {
                    raw.remove("dyed_color");
                } else {
                    raw.put("dyed_color", c.asRGB());
                }
                return null;
            }
            case "isDyed" -> {
                return dyed(raw) != null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    // Potion.

    static @Nullable PotionEffect readEffect(@Nullable Object value) {
        if (!(value instanceof Map<?, ?> m)) {
            return null;
        }
        NamespacedKey id = key(m.get("id"));
        PotionEffectType type = id == null ? null : Registry.EFFECT.get(id);
        if (type == null) {
            return null;
        }
        boolean particles = bool(m.get("show_particles"), true);
        return new PotionEffect(type, number(m.get("duration"), 0), number(m.get("amplifier"), 0),
                bool(m.get("ambient"), false), particles, bool(m.get("show_icon"), particles));
    }

    static Object writeEffect(PotionEffect effect) {
        Map<String, Object> c = Nbt.compound();
        c.put("id", effect.getType().getKey().toString());
        if (effect.getAmplifier() != 0) {
            c.put("amplifier", (byte) effect.getAmplifier());
        }
        if (effect.getDuration() != 0) {
            c.put("duration", effect.getDuration());
        }
        if (effect.isAmbient()) {
            c.put("ambient", flag(true));
        }
        if (!effect.hasParticles()) {
            c.put("show_particles", flag(false));
        }
        c.put("show_icon", flag(effect.hasIcon()));
        return c;
    }

    private static List<PotionEffect> customEffects(Map<String, Object> raw) {
        List<PotionEffect> out = new ArrayList<>();
        Map<String, Object> c = compound(raw, "potion_contents");
        if (c != null) {
            for (Object o : listOf(c.get("custom_effects"))) {
                PotionEffect effect = readEffect(o);
                if (effect != null) {
                    out.add(effect);
                }
            }
        }
        return out;
    }

    private static void writeEffects(Map<String, Object> raw, List<PotionEffect> effects) {
        Map<String, Object> c = edit(raw, "potion_contents");
        if (effects.isEmpty()) {
            c.remove("custom_effects");
        } else {
            List<Object> list = new ArrayList<>();
            effects.forEach(e -> list.add(writeEffect(e)));
            c.put("custom_effects", list);
        }
        save(raw, "potion_contents", c);
    }

    private static int indexOf(List<PotionEffect> effects, PotionEffectType type) {
        for (int i = 0; i < effects.size(); i++) {
            if (effects.get(i).getType().equals(type)) {
                return i;
            }
        }
        return -1;
    }

    static @Nullable PotionType basePotion(Map<String, Object> raw) {
        Object v = raw.get("potion_contents");
        if (v instanceof Map<?, ?> m) {
            v = m.get("potion");
        }
        NamespacedKey id = key(v);
        return id == null ? null : Registry.POTION.get(id);
    }

    static List<PotionEffect> allEffects(Map<String, Object> raw) {
        List<PotionEffect> out = new ArrayList<>();
        PotionType base = basePotion(raw);
        if (base != null) {
            out.addAll(base.getPotionEffects());
        }
        out.addAll(customEffects(raw));
        return out;
    }

    static Color effectiveColor(Map<String, Object> raw) {
        Map<String, Object> c = compound(raw, "potion_contents");
        if (c != null && c.get("custom_color") instanceof Number num) {
            return color(num.intValue());
        }
        long r = 0;
        long g = 0;
        long b = 0;
        long weight = 0;
        for (PotionEffect e : allEffects(raw)) {
            Color ec = e.getType().getColor();
            int w = e.getAmplifier() + 1;
            r += (long) ec.getRed() * w;
            g += (long) ec.getGreen() * w;
            b += (long) ec.getBlue() * w;
            weight += w;
        }
        return weight == 0 ? color(WATER_COLOR) : Color.fromRGB((int) (r / weight), (int) (g / weight), (int) (b / weight));
    }

    private static @Nullable Object potion(Map<String, Object> raw, String n, Object[] a) {
        switch (n) {
            case "setBasePotionType" -> {
                Map<String, Object> c = edit(raw, "potion_contents");
                PotionType type = (PotionType) a[0];
                if (type == null) {
                    c.remove("potion");
                } else {
                    c.put("potion", type.getKey().toString());
                }
                save(raw, "potion_contents", c);
                return null;
            }
            case "getBasePotionType" -> {
                return basePotion(raw);
            }
            case "getBasePotionData" -> {
                PotionType type = basePotion(raw);
                return type == null ? null : PotionLevels.data(type);
            }
            case "setBasePotionData" -> {
                return potion(raw, "setBasePotionType",
                        new Object[] {a[0] == null ? null : PotionLevels.type((PotionData) a[0])});
            }
            case "hasBasePotionType" -> {
                return basePotion(raw) != null;
            }
            case "hasCustomEffects" -> {
                return !customEffects(raw).isEmpty();
            }
            case "getCustomEffects" -> {
                return customEffects(raw);
            }
            case "getAllEffects" -> {
                return allEffects(raw);
            }
            case "addCustomEffect" -> {
                PotionEffect effect = (PotionEffect) a[0];
                boolean overwrite = (Boolean) a[1];
                List<PotionEffect> list = customEffects(raw);
                int index = indexOf(list, effect.getType());
                if (index >= 0) {
                    if (!overwrite || list.get(index).equals(effect)) {
                        return false;
                    }
                    list.set(index, effect);
                } else {
                    list.add(effect);
                }
                writeEffects(raw, list);
                return true;
            }
            case "removeCustomEffect" -> {
                List<PotionEffect> list = customEffects(raw);
                int index = indexOf(list, (PotionEffectType) a[0]);
                if (index < 0) {
                    return false;
                }
                list.remove(index);
                writeEffects(raw, list);
                return true;
            }
            case "hasCustomEffect" -> {
                return indexOf(customEffects(raw), (PotionEffectType) a[0]) >= 0;
            }
            case "setMainEffect" -> {
                List<PotionEffect> list = customEffects(raw);
                int index = indexOf(list, (PotionEffectType) a[0]);
                if (index <= 0) {
                    return false;
                }
                list.add(0, list.remove(index));
                writeEffects(raw, list);
                return true;
            }
            case "clearCustomEffects" -> {
                boolean had = !customEffects(raw).isEmpty();
                writeEffects(raw, List.of());
                return had;
            }
            case "hasColor" -> {
                Map<String, Object> c = compound(raw, "potion_contents");
                return c != null && c.get("custom_color") instanceof Number;
            }
            case "getColor" -> {
                Map<String, Object> c = compound(raw, "potion_contents");
                return c != null && c.get("custom_color") instanceof Number num ? color(num.intValue()) : null;
            }
            case "setColor" -> {
                Map<String, Object> c = edit(raw, "potion_contents");
                Color color = (Color) a[0];
                if (color == null) {
                    c.remove("custom_color");
                } else {
                    c.put("custom_color", color.asRGB());
                }
                save(raw, "potion_contents", c);
                return null;
            }
            case "computeEffectiveColor" -> {
                return effectiveColor(raw);
            }
            case "hasCustomPotionName" -> {
                Map<String, Object> c = compound(raw, "potion_contents");
                return c != null && c.get("custom_name") instanceof String;
            }
            case "getCustomPotionName" -> {
                Map<String, Object> c = compound(raw, "potion_contents");
                return c != null && c.get("custom_name") instanceof String s ? s : null;
            }
            case "setCustomPotionName" -> {
                Map<String, Object> c = edit(raw, "potion_contents");
                String name = (String) a[0];
                if (name == null) {
                    c.remove("custom_name");
                } else {
                    c.put("custom_name", name);
                }
                save(raw, "potion_contents", c);
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    // Banner.

    private static List<Pattern> patterns(Map<String, Object> raw) {
        List<Pattern> out = new ArrayList<>();
        for (Object o : listOf(raw.get("banner_patterns"))) {
            if (o instanceof Map<?, ?> m) {
                NamespacedKey id = key(m.get("pattern"));
                PatternType type = id == null ? null : Registry.BANNER_PATTERN.get(id);
                DyeColor dye = m.get("color") instanceof String s ? dyeColor(s) : null;
                if (type != null && dye != null) {
                    out.add(new Pattern(dye, type));
                }
            }
        }
        return out;
    }

    static @Nullable DyeColor dyeColor(String name) {
        try {
            return DyeColor.valueOf(name.toUpperCase(Locale.ROOT));
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    private static void writePatterns(Map<String, Object> raw, List<Pattern> patterns) {
        if (patterns.isEmpty()) {
            raw.remove("banner_patterns");
            return;
        }
        List<Object> list = new ArrayList<>();
        for (Pattern p : patterns) {
            Map<String, Object> c = Nbt.compound();
            c.put("pattern", p.getPattern().getKey().toString());
            c.put("color", p.getColor().name().toLowerCase(Locale.ROOT));
            list.add(c);
        }
        raw.put("banner_patterns", list);
    }

    @SuppressWarnings("unchecked")
    private static @Nullable Object banner(Map<String, Object> raw, String n, Object[] a) {
        switch (n) {
            case "getPatterns" -> {
                return patterns(raw);
            }
            case "setPatterns" -> {
                writePatterns(raw, new ArrayList<>((List<Pattern>) a[0]));
                return null;
            }
            case "addPattern" -> {
                List<Pattern> list = patterns(raw);
                list.add((Pattern) a[0]);
                writePatterns(raw, list);
                return null;
            }
            case "getPattern" -> {
                return patterns(raw).get((Integer) a[0]);
            }
            case "removePattern" -> {
                List<Pattern> list = patterns(raw);
                Pattern removed = list.remove((int) (Integer) a[0]);
                writePatterns(raw, list);
                return removed;
            }
            case "setPattern" -> {
                List<Pattern> list = patterns(raw);
                list.set((Integer) a[0], (Pattern) a[1]);
                writePatterns(raw, list);
                return null;
            }
            case "numberOfPatterns" -> {
                return patterns(raw).size();
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    // Fireworks.

    static @Nullable FireworkEffect readExplosion(@Nullable Object value) {
        if (!(value instanceof Map<?, ?> m)) {
            return null;
        }
        FireworkEffect.Type type = switch (String.valueOf(m.get("shape"))) {
            case "large_ball" -> FireworkEffect.Type.BALL_LARGE;
            case "star" -> FireworkEffect.Type.STAR;
            case "creeper" -> FireworkEffect.Type.CREEPER;
            case "burst" -> FireworkEffect.Type.BURST;
            default -> FireworkEffect.Type.BALL;
        };
        List<Color> colors = colors(m.get("colors"));
        if (colors.isEmpty()) {
            colors.add(Color.BLACK);
        }
        return FireworkEffect.builder().with(type).withColor(colors).withFade(colors(m.get("fade_colors")))
                .trail(bool(m.get("has_trail"), false)).flicker(bool(m.get("has_twinkle"), false)).build();
    }

    static List<Color> colors(@Nullable Object value) {
        List<Color> out = new ArrayList<>();
        if (value instanceof int[] ints) {
            for (int rgb : ints) {
                out.add(color(rgb));
            }
        } else if (value instanceof List<?> list) {
            for (Object o : list) {
                if (o instanceof Number num) {
                    out.add(color(num.intValue()));
                }
            }
        }
        return out;
    }

    // A plain int list.
    static List<Object> rgbs(List<Color> colors) {
        List<Object> out = new ArrayList<>(colors.size());
        colors.forEach(c -> out.add(c.asRGB()));
        return out;
    }

    static Object writeExplosion(FireworkEffect effect) {
        Map<String, Object> c = Nbt.compound();
        c.put("shape", switch (effect.getType()) {
            case BALL -> "small_ball";
            case BALL_LARGE -> "large_ball";
            case STAR -> "star";
            case CREEPER -> "creeper";
            case BURST -> "burst";
        });
        c.put("colors", rgbs(effect.getColors()));
        if (!effect.getFadeColors().isEmpty()) {
            c.put("fade_colors", rgbs(effect.getFadeColors()));
        }
        if (effect.hasTrail()) {
            c.put("has_trail", flag(true));
        }
        if (effect.hasFlicker()) {
            c.put("has_twinkle", flag(true));
        }
        return c;
    }

    private static List<FireworkEffect> explosions(Map<String, Object> raw) {
        List<FireworkEffect> out = new ArrayList<>();
        Map<String, Object> c = compound(raw, "fireworks");
        if (c != null) {
            for (Object o : listOf(c.get("explosions"))) {
                FireworkEffect effect = readExplosion(o);
                if (effect != null) {
                    out.add(effect);
                }
            }
        }
        return out;
    }

    // Fireworks without stars or a duration name a duration of zero.
    private static @Nullable Integer power(Map<String, Object> raw) {
        Map<String, Object> c = compound(raw, "fireworks");
        if (c == null) {
            return null;
        }
        return c.get("flight_duration") instanceof Number power ? (Integer) (power.intValue() & 0xFF)
                : c.containsKey("explosions") ? null : (Integer) 0;
    }

    private static void writeFireworks(Map<String, Object> raw, @Nullable Integer power, List<FireworkEffect> effects) {
        if (power == null && effects.isEmpty()) {
            raw.remove("fireworks");
            return;
        }
        Map<String, Object> c = Nbt.compound();
        if (power != null && power != 0) {
            c.put("flight_duration", power.byteValue());
        }
        if (!effects.isEmpty()) {
            c.put("explosions", new ArrayList<Object>(effects.stream().map(MetaComponents::writeExplosion).toList()));
        }
        raw.put("fireworks", c);
    }

    private static @Nullable Object firework(Map<String, Object> raw, String n, Object[] a) {
        switch (n) {
            case "addEffect" -> {
                List<FireworkEffect> list = explosions(raw);
                list.add(Objects.requireNonNull((FireworkEffect) a[0]));
                writeFireworks(raw, power(raw), list);
                return null;
            }
            case "addEffects" -> {
                List<FireworkEffect> list = explosions(raw);
                if (a[0] instanceof FireworkEffect[] array) {
                    list.addAll(List.of(array));
                } else {
                    for (Object o : (Iterable<?>) a[0]) {
                        list.add((FireworkEffect) o);
                    }
                }
                writeFireworks(raw, power(raw), list);
                return null;
            }
            case "getEffects" -> {
                return explosions(raw);
            }
            case "getEffectsSize" -> {
                return explosions(raw).size();
            }
            case "hasEffects" -> {
                return !explosions(raw).isEmpty();
            }
            case "removeEffect" -> {
                List<FireworkEffect> list = explosions(raw);
                int index = (Integer) a[0];
                if (index < 0 || index >= list.size()) {
                    throw new IndexOutOfBoundsException("Index " + index + " out of bounds");
                }
                list.remove(index);
                writeFireworks(raw, power(raw), list);
                return null;
            }
            case "clearEffects" -> {
                writeFireworks(raw, power(raw), List.of());
                return null;
            }
            case "hasPower" -> {
                return power(raw) != null;
            }
            case "getPower" -> {
                return number(power(raw), 0);
            }
            case "setPower" -> {
                int power = (Integer) a[0];
                Preconditions.checkArgument(power >= 0, "power cannot be less than zero: %s", power);
                Preconditions.checkArgument(power <= 255, "power cannot be more than 255: %s", power);
                writeFireworks(raw, power, explosions(raw));
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    private static @Nullable Object fireworkEffect(Map<String, Object> raw, String n, Object[] a) {
        switch (n) {
            case "setEffect" -> {
                FireworkEffect effect = (FireworkEffect) a[0];
                if (effect == null) {
                    raw.remove("firework_explosion");
                } else {
                    raw.put("firework_explosion", writeExplosion(effect));
                }
                return null;
            }
            case "hasEffect" -> {
                return readExplosion(raw.get("firework_explosion")) != null;
            }
            case "getEffect" -> {
                return readExplosion(raw.get("firework_explosion"));
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    // Map.

    private static @Nullable Object map(Map<String, Object> raw, String n, Object[] a) {
        boolean known = raw.get("map_id") instanceof Number;
        switch (n) {
            case "hasMapId", "hasMapView" -> {
                return known;
            }
            case "getMapId" -> {
                Preconditions.checkState(known, "Item does not have map associated - check hasMapId() first!");
                return number(raw.get("map_id"), 0);
            }
            case "setMapId" -> {
                raw.put("map_id", (Integer) a[0]);
                return null;
            }
            case "getMapView" -> {
                Preconditions.checkState(known, "Item does not have map associated - check hasMapView() first!");
                return Bukkit.getMap(number(raw.get("map_id"), 0));
            }
            case "setMapView" -> {
                put(raw, "map_id", a[0] == null ? null : ((MapView) a[0]).getId());
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    // Compass.

    private static @Nullable Object compass(Map<String, Object> raw, String n, Object[] a) {
        Map<String, Object> c = compound(raw, "lodestone_tracker");
        Map<String, Object> target = c != null && c.get("target") instanceof Map<?, ?> t ? castMap(t) : null;
        switch (n) {
            case "hasLodestone" -> {
                return target != null;
            }
            case "getLodestone" -> {
                if (target == null || !(target.get("pos") instanceof int[] pos) || pos.length != 3) {
                    return null;
                }
                NamespacedKey dimension = key(target.get("dimension"));
                World world = dimension == null ? null : Bukkit.getWorld(dimension);
                return new Location(world, pos[0], pos[1], pos[2]);
            }
            case "setLodestone" -> {
                Location location = (Location) a[0];
                Map<String, Object> out = edit(raw, "lodestone_tracker");
                if (location == null) {
                    out.remove("target");
                } else {
                    World world = location.getWorld();
                    Preconditions.checkArgument(world != null, "world is null");
                    Map<String, Object> t = Nbt.compound();
                    t.put("pos", new int[] {location.getBlockX(), location.getBlockY(), location.getBlockZ()});
                    t.put("dimension", world.getKey().toString());
                    out.put("target", t);
                }
                raw.put("lodestone_tracker", out);
                return null;
            }
            case "isLodestoneTracked" -> {
                return c != null && bool(c.get("tracked"), true);
            }
            case "setLodestoneTracked" -> {
                Map<String, Object> out = edit(raw, "lodestone_tracker");
                put(out, "tracked", (Boolean) a[0] ? null : flag(false));
                raw.put("lodestone_tracker", out);
                return null;
            }
            case "isLodestoneCompass" -> {
                return c != null;
            }
            case "clearLodestone" -> {
                raw.remove("lodestone_tracker");
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    // Bundle and crossbow stacks keep their components through Rust.

    @SuppressWarnings("unchecked")
    static @Nullable Map<String, Object> itemToNbt(@Nullable ItemStack stack) {
        if (stack == null || stack.getType().isAir() || stack.getAmount() <= 0) {
            return null;
        }
        if (ComponentStore.available() && ComponentStore.templates(List.of(stack)).getFirst() instanceof Map<?, ?> full) {
            return (Map<String, Object>) full;
        }
        Map<String, Object> c = Nbt.compound();
        c.put("id", stack.getType().getKey().toString());
        c.put("count", stack.getAmount());
        return c;
    }

    static @Nullable ItemStack nbtToItem(@Nullable Object value) {
        if (value != null && ComponentStore.available()) {
            return ComponentStore.fromNbt(List.of(value)).getFirst();
        }
        if (!(value instanceof Map<?, ?> m) || !(m.get("id") instanceof String id)) {
            return null;
        }
        Material material = Material.matchMaterial(id);
        return material == null || material.isAir() ? null : new ItemStack(material, Math.max(1, number(m.get("count"), 1)));
    }

    private static List<ItemStack> readItems(Map<String, Object> raw, String key) {
        List<ItemStack> out = new ArrayList<>();
        for (Object o : listOf(raw.get(key))) {
            ItemStack stack = nbtToItem(o);
            if (stack != null) {
                out.add(stack);
            }
        }
        return out;
    }

    @SuppressWarnings("unchecked")
    private static @Nullable Object itemList(Map<String, Object> raw, String key, String n, Object[] a,
            String has, String get, String set, String add) {
        if (n.equals(has)) {
            return !readItems(raw, key).isEmpty();
        } else if (n.equals(get)) {
            return readItems(raw, key);
        } else if (n.equals(set)) {
            List<Object> list = new ArrayList<>();
            if (a[0] != null) {
                for (ItemStack stack : (List<ItemStack>) a[0]) {
                    Map<String, Object> c = itemToNbt(stack);
                    if (c != null) {
                        list.add(c);
                    }
                }
            }
            if (list.isEmpty()) {
                raw.remove(key);
            } else {
                raw.put(key, list);
            }
            return null;
        } else if (n.equals(add)) {
            Map<String, Object> c = itemToNbt((ItemStack) a[0]);
            Preconditions.checkArgument(c != null, "item is null or empty");
            List<Object> list = listOf(raw.get(key));
            list.add(c);
            raw.put(key, list);
            return null;
        }
        return UNHANDLED;
    }
}
