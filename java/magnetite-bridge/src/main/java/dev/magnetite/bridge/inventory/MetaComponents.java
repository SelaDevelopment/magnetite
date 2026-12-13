package dev.magnetite.bridge.inventory;

import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import java.lang.reflect.Method;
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
import org.bukkit.inventory.meta.BannerMeta;
import org.bukkit.inventory.meta.BookMeta;
import org.bukkit.inventory.meta.BundleMeta;
import org.bukkit.inventory.meta.CompassMeta;
import org.bukkit.inventory.meta.CrossbowMeta;
import org.bukkit.inventory.meta.FireworkEffectMeta;
import org.bukkit.inventory.meta.FireworkMeta;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.inventory.meta.LeatherArmorMeta;
import org.bukkit.inventory.meta.MapMeta;
import org.bukkit.inventory.meta.PotionMeta;
import org.bukkit.inventory.meta.SkullMeta;
import org.bukkit.inventory.meta.WritableBookMeta;
import org.bukkit.map.MapView;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;
import org.bukkit.profile.PlayerProfile;
import org.jspecify.annotations.Nullable;

/** Typed item meta views over raw item components. */
@SuppressWarnings({"deprecation", "removal"})
final class MetaComponents {

    /** Returned when no typed meta handles the call, so the generic property bag answers. */
    static final Object UNHANDLED = new Object();

    private static final int DEFAULT_LEATHER = 0xA06540;
    private static final int WATER_COLOR = 0x385DC6;
    private static final BookMeta.Generation[] GENERATIONS = BookMeta.Generation.values();

    private MetaComponents() {
    }

    /** Handles one call of a typed meta. */
    static @Nullable Object handle(Map<String, Object> raw, Class<? extends ItemMeta> metaType, Method method,
            Object[] args) {
        return handle(null, raw, metaType, method, args);
    }

    /** Handles one call of a typed meta. */
    static @Nullable Object handle(@Nullable Object self, Map<String, Object> raw,
            Class<? extends ItemMeta> metaType, Method method, Object[] args) {
        String n = method.getName();
        if (SkullMeta.class.isAssignableFrom(metaType)) {
            return skull(raw, n, args);
        } else if (LeatherArmorMeta.class.isAssignableFrom(metaType)) {
            return leather(raw, n, args);
        } else if (PotionMeta.class.isAssignableFrom(metaType)) {
            return potion(raw, n, args);
        } else if (WritableBookMeta.class.isAssignableFrom(metaType)) {
            return book(self, raw, n, args);
        } else if (BannerMeta.class.isAssignableFrom(metaType)) {
            return banner(raw, n, args);
        } else if (FireworkMeta.class.isAssignableFrom(metaType)) {
            return firework(raw, n, args);
        } else if (FireworkEffectMeta.class.isAssignableFrom(metaType)) {
            return fireworkEffect(raw, n, args);
        } else if (MapMeta.class.isAssignableFrom(metaType)) {
            return map(raw, n, args);
        } else if (CompassMeta.class.isAssignableFrom(metaType)) {
            return compass(raw, n, args);
        } else if (BundleMeta.class.isAssignableFrom(metaType)) {
            return itemList(raw, "bundle_contents", n, args, "hasItems", "getItems", "setItems", "addItem");
        } else if (CrossbowMeta.class.isAssignableFrom(metaType)) {
            return itemList(raw, "charged_projectiles", n, args, "hasChargedProjectiles",
                    "getChargedProjectiles", "setChargedProjectiles", "addChargedProjectile");
        }
        return UNHANDLED;
    }

    // Small NBT helpers.

    private static @Nullable Map<String, Object> compound(Map<String, Object> raw, String key) {
        return raw.get(key) instanceof Map<?, ?> m ? castMap(m) : null;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> castMap(Map<?, ?> m) {
        return (Map<String, Object>) m;
    }

    private static Map<String, Object> edit(Map<String, Object> raw, String key) {
        Map<String, Object> c = compound(raw, key);
        return c == null ? Nbt.compound() : c;
    }

    // Stores a compound, or drops the component when it has no field left.
    private static void save(Map<String, Object> raw, String key, Map<String, Object> value) {
        if (value.isEmpty()) {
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

    // Text components cross as JSON converted to NBT, since booleans are bytes there.

    private static Object jsonToNbt(JsonElement e) {
        if (e instanceof JsonObject o) {
            Map<String, Object> out = Nbt.compound();
            o.entrySet().forEach(entry -> out.put(entry.getKey(), jsonToNbt(entry.getValue())));
            return out;
        }
        if (e instanceof JsonArray a) {
            List<Object> out = new ArrayList<>();
            a.forEach(item -> out.add(jsonToNbt(item)));
            // An NBT list holds one tag type, so text parts mixing strings and objects become objects.
            boolean mixed = out.stream().map(Object::getClass).distinct().count() > 1;
            if (mixed) {
                out.replaceAll(v -> {
                    if (v instanceof Map<?, ?>) {
                        return v;
                    }
                    Map<String, Object> text = Nbt.compound();
                    text.put("text", v instanceof Byte b ? String.valueOf(b != 0) : String.valueOf(v));
                    return text;
                });
            }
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
        c.put("amplifier", (byte) effect.getAmplifier());
        c.put("duration", effect.getDuration());
        c.put("ambient", flag(effect.isAmbient()));
        c.put("show_particles", flag(effect.hasParticles()));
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
            case "hasCustomPotionName", "hasCustomName" -> {
                Map<String, Object> c = compound(raw, "potion_contents");
                return c != null && c.get("custom_name") instanceof String;
            }
            case "getCustomPotionName", "getCustomName" -> {
                Map<String, Object> c = compound(raw, "potion_contents");
                return c != null && c.get("custom_name") instanceof String s ? s : null;
            }
            case "setCustomPotionName", "setCustomName" -> {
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

    // Books. A written book holds text components, a writable book holds plain strings.

    private static boolean written(Map<String, Object> raw) {
        return raw.containsKey("written_book_content");
    }

    private static String contentKey(Map<String, Object> raw) {
        return written(raw) ? "written_book_content" : "writable_book_content";
    }

    private static Object unwrap(@Nullable Object filterable) {
        return filterable instanceof Map<?, ?> m ? m.get("raw") : filterable;
    }

    private static Map<String, Object> wrap(Object value) {
        Map<String, Object> c = Nbt.compound();
        c.put("raw", value);
        return c;
    }

    private static List<Component> pageComponents(Map<String, Object> raw) {
        Map<String, Object> c = compound(raw, contentKey(raw));
        List<Component> out = new ArrayList<>();
        if (c != null) {
            boolean written = written(raw);
            for (Object o : listOf(c.get("pages"))) {
                Object page = unwrap(o);
                out.add(written ? nbtToComponent(page) : Component.text(page instanceof String s ? s : ""));
            }
        }
        return out;
    }

    private static List<String> pageStrings(Map<String, Object> raw) {
        Map<String, Object> c = compound(raw, contentKey(raw));
        List<String> out = new ArrayList<>();
        if (c != null) {
            boolean written = written(raw);
            for (Object o : listOf(c.get("pages"))) {
                Object page = unwrap(o);
                out.add(written ? Text.toLegacy(nbtToComponent(page)) : page instanceof String s ? s : "");
            }
        }
        return out;
    }

    private static void writePages(Map<String, Object> raw, List<Component> pages, boolean legacyPlain) {
        String key = contentKey(raw);
        Map<String, Object> c = edit(raw, key);
        List<Object> list = new ArrayList<>();
        for (Component page : pages) {
            list.add(wrap(written(raw) ? componentToNbt(page) : legacyPlain ? Text.toLegacy(page) : Text.toPlain(page)));
        }
        if (list.isEmpty()) {
            c.remove("pages");
        } else {
            c.put("pages", list);
        }
        raw.put(key, c);
        if (!written(raw) && list.isEmpty()) {
            raw.remove(key);
        }
    }

    private static void setPageStrings(Map<String, Object> raw, List<String> pages) {
        List<Component> list = new ArrayList<>();
        for (String page : pages) {
            list.add(written(raw) ? Text.fromLegacy(page) : Component.text(page));
        }
        writePages(raw, list, true);
    }

    // Moves the pages to a written book content so a title or author can be kept.
    private static Map<String, Object> toWritten(Map<String, Object> raw) {
        if (!written(raw)) {
            List<String> pages = pageStrings(raw);
            raw.remove("writable_book_content");
            Map<String, Object> c = Nbt.compound();
            c.put("title", wrap(""));
            c.put("author", "");
            raw.put("written_book_content", c);
            List<Component> converted = new ArrayList<>();
            pages.forEach(p -> converted.add(Component.text(p)));
            writePages(raw, converted, true);
        }
        return edit(raw, "written_book_content");
    }

    private static String title(Map<String, Object> raw) {
        Map<String, Object> c = compound(raw, "written_book_content");
        return c != null && unwrap(c.get("title")) instanceof String s ? s : "";
    }

    private static String author(Map<String, Object> raw) {
        Map<String, Object> c = compound(raw, "written_book_content");
        return c != null && c.get("author") instanceof String s ? s : "";
    }

    private static int checkedPage(Map<String, Object> raw, Object[] a) {
        int page = (Integer) a[0];
        if (page <= 0 || page > pageStrings(raw).size()) {
            throw new IllegalArgumentException("Invalid page number " + page);
        }
        return page - 1;
    }

    @SuppressWarnings("unchecked")
    private static List<Component> componentList(Object value) {
        return value instanceof Component[] array ? List.of(array) : (List<Component>) value;
    }

    private static @Nullable Object book(@Nullable Object self, Map<String, Object> raw, String n, Object[] a) {
        switch (n) {
            case "hasPages" -> {
                return !pageStrings(raw).isEmpty();
            }
            case "getPageCount" -> {
                return pageStrings(raw).size();
            }
            case "getPage" -> {
                return pageStrings(raw).get(checkedPage(raw, a));
            }
            case "setPage" -> {
                List<String> pages = pageStrings(raw);
                pages.set(checkedPage(raw, a), (String) a[1]);
                setPageStrings(raw, pages);
                return null;
            }
            case "getPages" -> {
                return pageStrings(raw);
            }
            case "setPages" -> {
                List<String> pages = a[0] instanceof String[] array ? new ArrayList<>(List.of(array))
                        : new ArrayList<>(castStrings(a[0]));
                setPageStrings(raw, pages);
                return null;
            }
            case "addPage" -> {
                List<String> pages = pageStrings(raw);
                pages.addAll(List.of((String[]) a[0]));
                setPageStrings(raw, pages);
                return null;
            }
            case "page" -> {
                if (a.length == 1) {
                    return pageComponents(raw).get(checkedPage(raw, a));
                }
                List<Component> pages = pageComponents(raw);
                pages.set(checkedPage(raw, a), (Component) a[1]);
                writePages(raw, pages, false);
                return null;
            }
            case "pages" -> {
                if (a.length == 0) {
                    return pageComponents(raw);
                }
                writePages(raw, new ArrayList<>(componentList(a[0])), false);
                return self;
            }
            case "addPages" -> {
                List<Component> pages = pageComponents(raw);
                pages.addAll(componentList(a[0]));
                writePages(raw, pages, false);
                return null;
            }
            case "hasTitle" -> {
                return !title(raw).isEmpty();
            }
            case "getTitle" -> {
                String t = title(raw);
                return t.isEmpty() ? null : t;
            }
            case "setTitle" -> {
                String t = (String) a[0];
                if (t != null && t.length() > 32) {
                    return false;
                }
                if (t != null || written(raw)) {
                    Map<String, Object> c = toWritten(raw);
                    c.put("title", wrap(t == null ? "" : t));
                    raw.put("written_book_content", c);
                }
                return true;
            }
            case "title" -> {
                if (a.length == 0) {
                    String t = title(raw);
                    return t.isEmpty() ? null : Text.fromLegacy(t);
                }
                book(self, raw, "setTitle", new Object[] {a[0] == null ? null : Text.toLegacy((Component) a[0])});
                return self;
            }
            case "hasAuthor" -> {
                return !author(raw).isEmpty();
            }
            case "getAuthor" -> {
                String t = author(raw);
                return t.isEmpty() ? null : t;
            }
            case "setAuthor" -> {
                setAuthor(raw, (String) a[0]);
                return null;
            }
            case "author" -> {
                if (a.length == 0) {
                    String t = author(raw);
                    return t.isEmpty() ? null : Text.fromLegacy(t);
                }
                setAuthor(raw, a[0] == null ? null : Text.toLegacy((Component) a[0]));
                return self;
            }
            case "hasGeneration" -> {
                Map<String, Object> c = compound(raw, "written_book_content");
                return c != null && c.get("generation") instanceof Number;
            }
            case "getGeneration" -> {
                Map<String, Object> c = compound(raw, "written_book_content");
                if (c != null && c.get("generation") instanceof Number num) {
                    return GENERATIONS[Math.max(0, Math.min(GENERATIONS.length - 1, num.intValue()))];
                }
                return null;
            }
            case "setGeneration" -> {
                BookMeta.Generation g = (BookMeta.Generation) a[0];
                if (g == null && !written(raw)) {
                    return null;
                }
                Map<String, Object> c = toWritten(raw);
                if (g == null) {
                    c.remove("generation");
                } else {
                    c.put("generation", g.ordinal());
                }
                raw.put("written_book_content", c);
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    @SuppressWarnings("unchecked")
    private static List<String> castStrings(Object value) {
        return (List<String>) value;
    }

    private static void setAuthor(Map<String, Object> raw, @Nullable String author) {
        if (author == null && !written(raw)) {
            return;
        }
        Map<String, Object> c = toWritten(raw);
        c.put("author", author == null ? "" : author);
        raw.put("written_book_content", c);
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

    private static final String[] SHAPES = {"small_ball", "large_ball", "star", "creeper", "burst"};

    static @Nullable FireworkEffect readExplosion(@Nullable Object value) {
        if (!(value instanceof Map<?, ?> m)) {
            return null;
        }
        int shape = 0;
        for (int i = 0; i < SHAPES.length; i++) {
            if (SHAPES[i].equals(m.get("shape"))) {
                shape = i;
            }
        }
        FireworkEffect.Type type = switch (shape) {
            case 1 -> FireworkEffect.Type.BALL_LARGE;
            case 2 -> FireworkEffect.Type.STAR;
            case 3 -> FireworkEffect.Type.CREEPER;
            case 4 -> FireworkEffect.Type.BURST;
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

    // A plain int list, which Rust reads where vanilla may also write an int array.
    static List<Object> rgbs(List<Color> colors) {
        List<Object> out = new ArrayList<>(colors.size());
        colors.forEach(c -> out.add(c.asRGB()));
        return out;
    }

    static Object writeExplosion(FireworkEffect effect) {
        Map<String, Object> c = Nbt.compound();
        c.put("shape", SHAPES[effect.getType().ordinal()]);
        c.put("colors", rgbs(effect.getColors()));
        c.put("fade_colors", rgbs(effect.getFadeColors()));
        c.put("has_trail", flag(effect.hasTrail()));
        c.put("has_twinkle", flag(effect.hasFlicker()));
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

    private static int power(Map<String, Object> raw) {
        Map<String, Object> c = compound(raw, "fireworks");
        return c == null ? 0 : number(c.get("flight_duration"), 0);
    }

    private static void writeFireworks(Map<String, Object> raw, int power, List<FireworkEffect> effects) {
        if (power == 0 && effects.isEmpty()) {
            raw.remove("fireworks");
            return;
        }
        Map<String, Object> c = Nbt.compound();
        c.put("flight_duration", (byte) power);
        List<Object> list = new ArrayList<>();
        effects.forEach(e -> list.add(writeExplosion(e)));
        c.put("explosions", list);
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
                return power(raw) != 0;
            }
            case "getPower" -> {
                return power(raw);
            }
            case "setPower" -> {
                int power = (Integer) a[0];
                if (power < 0 || power > 255) {
                    throw new IllegalArgumentException("Power cannot be outside the range 0 to 255");
                }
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
        switch (n) {
            case "hasMapId", "hasMapView" -> {
                return raw.get("map_id") instanceof Number;
            }
            case "getMapId" -> {
                return number(raw.get("map_id"), 0);
            }
            case "setMapId" -> {
                raw.put("map_id", (Integer) a[0]);
                return null;
            }
            case "getMapView" -> {
                return raw.get("map_id") instanceof Number id ? Bukkit.getMap(id.intValue()) : null;
            }
            case "setMapView" -> {
                MapView view = (MapView) a[0];
                if (view == null) {
                    raw.remove("map_id");
                } else {
                    raw.put("map_id", view.getId());
                }
                return null;
            }
            case "hasColor" -> {
                return raw.get("map_color") instanceof Number;
            }
            case "getColor" -> {
                return raw.get("map_color") instanceof Number num ? color(num.intValue()) : null;
            }
            case "setColor" -> {
                Color c = (Color) a[0];
                if (c == null) {
                    raw.remove("map_color");
                } else {
                    raw.put("map_color", c.asRGB());
                }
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
                    if (world == null) {
                        throw new IllegalArgumentException("Location needs a world");
                    }
                    Map<String, Object> t = Nbt.compound();
                    t.put("pos", new int[] {location.getBlockX(), location.getBlockY(), location.getBlockZ()});
                    t.put("dimension", world.getKey().toString());
                    out.put("target", t);
                }
                raw.put("lodestone_tracker", out);
                return null;
            }
            case "isLodestoneTracked" -> {
                return c == null || bool(c.get("tracked"), true);
            }
            case "setLodestoneTracked" -> {
                Map<String, Object> out = edit(raw, "lodestone_tracker");
                out.put("tracked", flag((Boolean) a[0]));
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

    // Bundle and crossbow stacks keep their components through Rust, else only id and count.

    @SuppressWarnings("unchecked")
    static @Nullable Map<String, Object> itemToNbt(@Nullable ItemStack stack) {
        if (stack == null || stack.getType().isAir() || stack.getAmount() <= 0) {
            return null;
        }
        if (ComponentStore.available() && ComponentStore.toNbt(List.of(stack)).getFirst() instanceof Map<?, ?> full) {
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
            if (c == null) {
                throw new IllegalArgumentException("Cannot add an empty item");
            }
            List<Object> list = listOf(raw.get(key));
            list.add(c);
            raw.put(key, list);
            return null;
        }
        return UNHANDLED;
    }
}
