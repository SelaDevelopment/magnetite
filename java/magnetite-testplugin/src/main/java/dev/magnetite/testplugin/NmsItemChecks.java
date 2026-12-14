package dev.magnetite.testplugin;

import io.papermc.paper.inventory.tooltip.TooltipContext;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.Arrays;
import java.util.List;
import java.util.logging.Level;
import java.util.stream.IntStream;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.command.CommandSender;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemStack;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;

/** Turns items and entity data into Minecraft objects and back, behind mt nmsitems. */
final class NmsItemChecks {

    private static final String CRAFT = "org.bukkit.craftbukkit.inventory.CraftItemStack";

    private NmsItemChecks() {
    }

    /** Runs the checks, the last one a few ticks later. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("nms needs a player");
            return;
        }
        try {
            items(p);
            data(p);
            p.setHealth(9);
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            fail(plugin, p, e);
        }
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            try {
                Object data = call(call(p, "getHandle"), "getEntityData");
                p.sendMessage("nms later " + call(data, "get", accessor("LivingEntity", "DATA_HEALTH_ID")) + " "
                        + call(data, "get", accessor("Avatar", "DATA_PLAYER_MODE_CUSTOMISATION")));
            } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
                fail(plugin, p, e);
            }
            p.sendMessage("nms done");
        }, 3);
    }

    private static void fail(JavaPlugin plugin, Player p, Throwable e) {
        p.sendMessage("nms failed " + e);
        plugin.getLogger().log(Level.WARNING, "minecraft item checks failed", e);
    }

    private static ItemStack ticket() {
        ItemStack stack = ItemStack.of(Material.PAPER, 2);
        stack.editMeta(m -> {
            m.displayName(Component.text("Ticket", NamedTextColor.GOLD).append(Component.text(" one")));
            m.lore(List.of(Component.text("admits one")));
            m.addEnchant(Enchantment.UNBREAKING, 2, true);
            m.getPersistentDataContainer().set(new NamespacedKey("magnetite", "seat"), PersistentDataType.INTEGER, 7);
        });
        return stack;
    }

    @SuppressWarnings("deprecation")
    private static void items(Player p) throws ReflectiveOperationException {
        Class<?> craft = Class.forName(CRAFT);
        ItemStack ticket = ticket();
        Object made = call(craft, "asNMSCopy", ticket);
        p.sendMessage("nms copy " + made.getClass().getName() + " " + call(made, "getCount") + " "
                + call(call(made, "getHoverName"), "getString") + " " + call(made, "isEnchanted"));
        ItemStack back = (ItemStack) call(craft, "asBukkitCopy", made);
        p.sendMessage("nms back " + back.equals(ticket) + " " + ticket.equals(back) + " "
                + (back.hashCode() == ticket.hashCode()));

        // Changes through the mirror reach the Minecraft stack, and the other way round.
        ItemStack mirror = (ItemStack) call(craft, "asBukkitMirror", made);
        mirror.setAmount(5);
        mirror.editMeta(m -> m.displayName(Component.text("Changed")));
        mirror.removeEnchantments();
        p.sendMessage("nms mirror " + call(made, "getCount") + " " + call(call(made, "getHoverName"), "getString")
                + " " + call(made, "isEnchanted") + " " + mirror.getPersistentDataContainer().has(
                        new NamespacedKey("magnetite", "seat")));
        call(made, "setCount", 3);
        p.sendMessage("nms shared " + mirror.getAmount() + " " + back.getAmount() + " " + mirror.isSimilar(ticket));
        p.getInventory().setItem(4, mirror);
        p.sendMessage("nms slot " + mirror.equals(p.getInventory().getItem(4)) + " "
                + p.getInventory().getItem(4).equals(mirror));
        mirror.setType(Material.STONE);
        p.sendMessage("nms type " + mirror.getType() + " " + mirror.getAmount());

        Method copy = craft.getMethod("asNMSCopy", ItemStack.class);
        ItemStack none = (ItemStack) call(craft, "asBukkitCopy", copy.invoke(null, (Object) null));
        p.sendMessage("nms none " + call(copy.invoke(null, (Object) null), "isEmpty") + " " + none.isEmpty());
        List<String> lines = ticket.computeTooltipLines(TooltipContext.create(false, false), p).stream()
                .map(PlainTextComponentSerializer.plainText()::serialize).toList();
        p.sendMessage("nms tooltip " + lines.getFirst() + " " + lines.contains("admits one"));
    }

    private static void data(Player p) throws ReflectiveOperationException {
        Object handle = call(p, "getHandle");
        Object data = call(handle, "getEntityData");
        Object parts = accessor("Avatar", "DATA_PLAYER_MODE_CUSTOMISATION");
        List<?> set = (List<?>) call(data, "getNonDefaultValues");
        p.sendMessage("nms data " + call(data, "get", accessor("LivingEntity", "DATA_HEALTH_ID")) + " "
                + call(data, "get", parts) + " " + !set.isEmpty());
        // What a plugin sets stays until the server changes that value itself.
        call(data, "set", parts, (byte) 5);
        p.sendMessage("nms set " + call(call(handle, "getEntityData"), "get", parts));
    }

    private static Object accessor(String owner, String name) throws ReflectiveOperationException {
        String path = "net.minecraft.world.entity.";
        Field f = Class.forName(path + owner).getDeclaredField(name);
        f.setAccessible(true);
        return f.get(null);
    }

    // Calls a public method that takes these arguments, a static one when the target is a class.
    private static Object call(Object target, String name, Object... args) throws ReflectiveOperationException {
        Class<?> type = target instanceof Class<?> c ? c : target.getClass();
        Method found = Arrays.stream(type.getMethods())
                .filter(m -> m.getName().equals(name) && takes(m.getParameterTypes(), args))
                .findFirst().orElseThrow(() -> new NoSuchMethodException(name + " on " + type.getName()));
        found.setAccessible(true);
        return found.invoke(target instanceof Class<?> ? null : target, args);
    }

    private static boolean takes(Class<?>[] types, Object[] args) {
        return types.length == args.length && IntStream.range(0, args.length).allMatch(i ->
                types[i].isInstance(args[i]) || types[i] == int.class && args[i] instanceof Integer);
    }
}
