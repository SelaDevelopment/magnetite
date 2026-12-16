package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.SoundCategory;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.event.entity.EntityDeathEvent;
import org.bukkit.event.entity.PlayerDeathEvent;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** What a dying body leaves behind and how its death event answers. */
record Deaths(double revive, boolean loud, @Nullable Sound sound, @Nullable SoundCategory category,
        float volume, float pitch, int exp, List<ItemStack> drops) {
    private static final SoundCategory[] CATEGORIES = SoundCategory.values();
    private static final int PLAYER_SLOTS = 43;
    private static final int CANCELLED = 1;
    private static final int KEEP_INVENTORY = 2;
    private static final int KEEP_LEVEL = 4;
    private static final int SHOW = 8;
    private static final int DROP_EXP = 16;

    static Deaths read(Wire.Reader in) {
        double revive = number(in);
        boolean loud = in.i32() != 0;
        NamespacedKey key = NamespacedKey.fromString(in.text());
        Sound sound = key == null ? null : Registry.SOUNDS.get(key);
        int category = in.i32();
        float volume = (float) number(in);
        float pitch = (float) number(in);
        int exp = in.i32();
        List<ItemStack> drops = new ArrayList<>();
        for (int n = in.i32(); n > 0; n--) {
            ItemStack stack = ItemCodec.decode(in.bytes());
            if (stack != null && !stack.isEmpty()) {
                drops.add(stack);
            }
        }
        return new Deaths(revive, loud, sound, category < 0 ? null : CATEGORIES[category], volume,
                pitch, exp, drops);
    }

    /** Gives an event the values of the game. */
    void fill(EntityDeathEvent event) {
        event.setReviveHealth(revive);
        event.setShouldPlayDeathSound(loud);
        event.setDeathSound(sound);
        event.setDeathSoundCategory(category);
        event.setDeathSoundVolume(volume);
        event.setDeathSoundPitch(pitch);
    }

    static byte[] answer(EntityDeathEvent event) {
        return body(event, event.isCancelled() ? CANCELLED : 0).toBytes();
    }

    static byte[] answer(PlayerDeathEvent event) {
        int bits = event.isCancelled() ? CANCELLED : 0;
        bits |= event.getKeepInventory() ? KEEP_INVENTORY : 0;
        bits |= event.getKeepLevel() ? KEEP_LEVEL : 0;
        bits |= event.getShowDeathMessages() ? SHOW : 0;
        bits |= event.shouldDropExperience() ? DROP_EXP : 0;
        Wire.Writer out = body(event, bits);
        text(out, event.deathMessage());
        text(out, event.deathScreenMessageOverride());
        out.i32(event.getNewExp()).i32(event.getNewLevel()).i32(event.getNewTotalExp());
        List<ItemStack> left = new ArrayList<>(event.getItemsToKeep());
        List<Integer> kept = kept(event.getPlayer().getInventory(), left);
        out.i32(kept.size());
        kept.forEach(out::i32);
        items(out, left);
        return out.toBytes();
    }

    // The slots that hold an item to keep. Every item counts once.
    private static List<Integer> kept(Inventory inventory, List<ItemStack> wanted) {
        List<Integer> slots = new ArrayList<>();
        for (int i = 0; i < PLAYER_SLOTS && !wanted.isEmpty(); i++) {
            ItemStack stack = inventory.getItem(i);
            if (stack != null && !stack.isEmpty() && !stack.containsEnchantment(Enchantment.VANISHING_CURSE)
                    && wanted.remove(stack)) {
                slots.add(i);
            }
        }
        return slots;
    }

    private static Wire.Writer body(EntityDeathEvent event, int bits) {
        Sound sound = event.getDeathSound();
        NamespacedKey key = sound == null ? null : Registry.SOUNDS.getKey(sound);
        SoundCategory category = event.getDeathSoundCategory();
        Wire.Writer out = new Wire.Writer().raw(new byte[] {(byte) bits})
                .i64(Double.doubleToRawLongBits(event.getReviveHealth()))
                .i32(event.shouldPlayDeathSound() ? 1 : 0)
                .text(key == null ? "" : key.toString())
                .i32(category == null ? -1 : category.ordinal())
                .i64(Double.doubleToRawLongBits(event.getDeathSoundVolume()))
                .i64(Double.doubleToRawLongBits(event.getDeathSoundPitch()))
                .i32(event.getDroppedExp());
        items(out, event.getDrops());
        return out;
    }

    private static void items(Wire.Writer out, List<ItemStack> items) {
        List<ItemStack> real = new ArrayList<>();
        for (ItemStack stack : items) {
            if (stack != null && !stack.isEmpty()) {
                real.add(stack);
            }
        }
        out.i32(real.size());
        for (ItemStack stack : real) {
            out.bytes(ItemCodec.encode(stack));
        }
    }

    private static void text(Wire.Writer out, @Nullable Component text) {
        out.text(text == null || text.equals(Component.empty()) ? "" : Text.toJson(text));
    }

    private static double number(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }
}
