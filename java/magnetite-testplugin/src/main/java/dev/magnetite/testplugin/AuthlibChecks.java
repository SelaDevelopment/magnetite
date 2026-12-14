package dev.magnetite.testplugin;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.common.collect.ImmutableMultimap;
import com.google.common.collect.Multimap;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.net.URI;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.UUID;
import java.util.logging.Level;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.block.Skull;
import org.bukkit.command.CommandSender;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.SkullMeta;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.profile.PlayerTextures;

/** Authlib objects used by reflection like plugins without a server dependency. */
@SuppressWarnings("deprecation")
final class AuthlibChecks {

    /** A textures value plugins put on heads. */
    static final String TEXTURES = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUv"
            + "NmQ2MTY3NmU2NTc0Njk3NDY1In19fQ==";
    /** A second textures value. */
    static final String OTHER = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUv"
            + "Njg2NTYxNjQ3MyJ9fX0=";
    private static final UUID HEAD = UUID.fromString("6d61676e-6574-6974-6568-656164000001");

    private AuthlibChecks() {
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("auth needs a player");
            return;
        }
        List<String> out = new ArrayList<>();
        Block block = p.getLocation().getBlock().getRelative(0, 3, 0);
        try {
            Class<?> profileClass = Class.forName("com.mojang.authlib.GameProfile");
            Class.forName("com.mojang.authlib.Environment");
            out.add("auth present true");
            // The profile of the online player with its signed skin.
            Object own = p.getClass().getMethod("getProfile").invoke(p);
            Object ownTextures = textures(own);
            out.add("auth player " + p.getUniqueId().equals(call(own, "id")) + " " + p.getName().equals(call(own, "name"))
                    + " " + ((String) call(ownTextures, "value")).length() + " "
                    + ((String) call(ownTextures, "signature")).length());
            // The CraftPlayerProfile handle.
            PlayerProfile paper = p.getPlayerProfile();
            Object handle = paper.getClass().getMethod("getGameProfile").invoke(paper);
            out.add("auth handle " + paper.getClass().getName() + " "
                    + ((String) call(textures(handle), "signature")).length());
            Object custom = gameProfile(profileClass, TEXTURES);
            PlayerProfile copy = (PlayerProfile) paper.getClass().getMethod("asBukkitCopy", profileClass)
                    .invoke(null, custom);
            out.add("auth copy " + has(copy, TEXTURES));
            out.addAll(textureChecks(paper));
            // The profile field of skull meta.
            ItemStack head = new ItemStack(Material.PLAYER_HEAD);
            SkullMeta meta = (SkullMeta) head.getItemMeta();
            out.add("auth meta class " + meta.getClass().getName());
            Field field = meta.getClass().getDeclaredField("profile");
            field.setAccessible(true);
            field.set(meta, custom);
            head.setItemMeta(meta);
            SkullMeta again = (SkullMeta) head.getItemMeta();
            out.add("auth meta field " + has(again.getPlayerProfile(), TEXTURES));
            Field readField = again.getClass().getDeclaredField("profile");
            readField.setAccessible(true);
            out.add("auth meta read " + TEXTURES.equals(call(textures(readField.get(again)), "value")));
            p.getInventory().setItem(0, head);
            // The setProfile method of skull meta.
            ItemStack second = new ItemStack(Material.PLAYER_HEAD);
            SkullMeta secondMeta = (SkullMeta) second.getItemMeta();
            Method setProfile = secondMeta.getClass().getDeclaredMethod("setProfile", profileClass);
            setProfile.setAccessible(true);
            setProfile.invoke(secondMeta, gameProfile(profileClass, OTHER));
            second.setItemMeta(secondMeta);
            out.add("auth meta method " + has(((SkullMeta) second.getItemMeta()).getPlayerProfile(), OTHER));
            p.getInventory().setItem(1, second);
            // The real signed skin of an online player on a head.
            ItemStack owned = new ItemStack(Material.PLAYER_HEAD);
            SkullMeta ownedMeta = (SkullMeta) owned.getItemMeta();
            ownedMeta.setOwningPlayer(p);
            out.add("auth owner " + ((String) call(textures(readField.get(ownedMeta)), "signature")).length());
            owned.setItemMeta(ownedMeta);
            p.getInventory().setItem(2, owned);
            // A head block, whose profile field the next steps set and read.
            block.setType(Material.PLAYER_HEAD);
            out.add("auth block at " + block.getX() + " " + block.getY() + " " + block.getZ());
        } catch (Throwable t) {
            out.add("auth failed " + t);
            plugin.getLogger().log(Level.WARNING, "authlib checks", t);
        }
        report(sender, out);
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            List<String> later = new ArrayList<>();
            try {
                BlockState state = block.getState();
                later.add("auth block class " + state.getClass().getName() + " " + (state instanceof Skull));
                Field field = state.getClass().getDeclaredField("profile");
                field.setAccessible(true);
                field.set(state, gameProfile(Class.forName("com.mojang.authlib.GameProfile"), TEXTURES));
                later.add("auth block update " + state.update(true, false));
            } catch (Throwable t) {
                later.add("auth failed " + t);
            }
            report(sender, later);
        }, 2);
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            List<String> later = new ArrayList<>();
            try {
                Skull placed = (Skull) block.getState();
                later.add("auth block " + has(placed.getPlayerProfile(), TEXTURES));
                Field field = placed.getClass().getDeclaredField("profile");
                field.setAccessible(true);
                later.add("auth block read " + TEXTURES.equals(call(textures(field.get(placed)), "value")));
            } catch (Throwable t) {
                later.add("auth failed " + t);
            }
            report(sender, later);
            sender.sendMessage("auth done");
        }, 5);
    }

    // Reads and changes the skin and cape of a profile, then saves it to a configuration file.
    private static List<String> textureChecks(PlayerProfile signed) throws Exception {
        List<String> out = new ArrayList<>();
        PlayerProfile profile = Bukkit.createProfile(HEAD, "Skins");
        PlayerTextures empty = profile.getTextures();
        out.add("auth skin empty " + empty.isEmpty() + " " + empty.getSkin() + " " + empty.isSigned());
        profile.setProperty(new ProfileProperty("textures", TEXTURES));
        PlayerTextures textures = profile.getTextures();
        out.add("auth skin " + textures.getSkin() + " " + textures.getSkinModel() + " " + textures.getCape());
        String host = "http://textures.minecraft.net/texture/";
        textures.setSkin(URI.create(host + "abc").toURL(), PlayerTextures.SkinModel.SLIM);
        textures.setCape(URI.create(host + "def").toURL());
        profile.setTextures(textures);
        PlayerTextures changed = profile.getTextures();
        out.add("auth skin changed " + changed.getSkin() + " " + changed.getSkinModel() + " " + changed.getCape());
        try {
            changed.setSkin(URI.create("http://example.com/texture/abc").toURL());
            out.add("auth skin other host taken");
        } catch (IllegalArgumentException e) {
            out.add("auth skin other host refused");
        }
        out.add("auth skin signed " + signed.getTextures().isSigned());
        YamlConfiguration file = new YamlConfiguration();
        file.set("owner", profile);
        YamlConfiguration loaded = new YamlConfiguration();
        loaded.loadFromString(file.saveToString());
        out.add("auth skin saved " + profile.equals(loaded.get("owner")) + " "
                + file.saveToString().contains("==: PlayerProfile"));
        profile.getTextures().clear();
        out.add("auth skin cleared " + profile.getTextures().isEmpty() + " " + profile.getProperties().size());
        return out;
    }

    private static void report(CommandSender sender, List<String> lines) {
        for (String line : lines) {
            sender.sendMessage(line);
        }
    }

    // A game profile with one unsigned textures property, built the way head plugins build it.
    private static Object gameProfile(Class<?> profileClass, String textures) throws ReflectiveOperationException {
        Class<?> propertyClass = Class.forName("com.mojang.authlib.properties.Property");
        Class<?> mapClass = Class.forName("com.mojang.authlib.properties.PropertyMap");
        Object property = propertyClass.getConstructor(String.class, String.class).newInstance("textures", textures);
        Object map = mapClass.getConstructor(Multimap.class).newInstance(ImmutableMultimap.of("textures", property));
        return profileClass.getConstructor(UUID.class, String.class, mapClass).newInstance(HEAD, "", map);
    }

    // The first textures property of a game profile.
    @SuppressWarnings("unchecked")
    private static Object textures(Object gameProfile) throws ReflectiveOperationException {
        Multimap<String, Object> properties = (Multimap<String, Object>) call(gameProfile, "properties");
        Collection<Object> textures = properties.get("textures");
        return textures.iterator().next();
    }

    private static Object call(Object target, String method) throws ReflectiveOperationException {
        return target.getClass().getMethod(method).invoke(target);
    }

    private static boolean has(PlayerProfile profile, String textures) {
        if (profile == null) {
            return false;
        }
        for (ProfileProperty property : profile.getProperties()) {
            if (property.getName().equals("textures") && property.getValue().equals(textures)) {
                return true;
            }
        }
        return false;
    }
}
