package dev.magnetite.testplugin;

import java.util.Locale;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.type.Stairs;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;

/** Core API checks behind the mt command. Each one answers with one chat line. */
@SuppressWarnings({"removal", "deprecation"})
final class CoreChecks {

    private CoreChecks() {
    }

    // A plugin.yml plugin must not see a Paper plugin it does not depend on.
    private static boolean sees(String name) {
        try {
            Class.forName(name, false, CoreChecks.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }

    /** Runs a check. */
    static boolean run(CommandSender sender, String sub, String[] args) {
        try {
            switch (sub.toLowerCase(Locale.ROOT)) {
                case "blockdata" -> blockData(sender);
                case "gamerule" -> gameRule(sender);
                case "worlds" -> worlds(sender);
                case "wcreate", "wtp", "wblock", "wunload" -> WorldChecks.run(sender, sub, args);
                case "border" -> border(sender);
                case "chest" -> chest(sender, args.length > 1 ? args[1] : "");
                case "drops" -> drops(sender);
                case "nether" -> nether(sender);
                case "chunks" -> sender.sendMessage("chunks " + CoreListener.CHUNKS.get());
                case "seepaper" -> sender.sendMessage("seepaper " + sees("dev.magnetite.papertest.PaperTestPlugin"));
                case "itemmeta" -> itemMeta(sender, args.length > 1 ? args[1] : "");
                case "mob" -> mob(sender, args.length > 1 ? args[1] : "");
                case "mobdrops" -> {
                    CoreListener.DROPS = args.length > 1 && args[1].equals("on");
                    sender.sendMessage("mobdrops " + CoreListener.DROPS);
                }
                case "cancelspawn" -> {
                    CoreListener.CANCEL_SPAWN = args.length > 1 && args[1].equals("on");
                    sender.sendMessage("cancelspawn " + CoreListener.CANCEL_SPAWN);
                }
                case "cancelcraft" -> {
                    CoreListener.CANCEL_CRAFT = args.length > 1 && args[1].equals("on");
                    sender.sendMessage("cancelcraft " + CoreListener.CANCEL_CRAFT);
                }
                case "itemcount" -> {
                    int n = 0;
                    StringBuilder where = new StringBuilder();
                    for (org.bukkit.entity.Entity e : ((Player) sender).getWorld().getEntities()) {
                        if (e.getType() == org.bukkit.entity.EntityType.ITEM
                                && e.getLocation().distanceSquared(((Player) sender).getLocation()) < 400) {
                            n++;
                            where.append(e.getLocation().getBlockX()).append(',').append(e.getLocation().getBlockY())
                                    .append(',').append(e.getLocation().getBlockZ()).append(' ');
                        }
                    }
                    sender.sendMessage("itemcount " + n + " at " + where + "me " + ((Player) sender).getLocation());
                }
                case "pdc" -> pdc(sender, args.length > 1 ? args[1] : "");
                case "sign" -> sign(sender, args.length > 1 ? args[1] : "");
                case "blockdata2" -> blockData2(sender);
                case "flag" -> {
                    CoreListener.FLAGS.put(args[1], args[2].equals("on"));
                    sender.sendMessage("flag " + args[1] + " " + args[2]);
                }
                case "blocktype" -> sender.sendMessage("blocktype " + ((Player) sender).getLocation()
                        .add(Integer.parseInt(args[1]), Integer.parseInt(args[2]), Integer.parseInt(args[3]))
                        .getBlock().getType());
                case "furnace" -> furnace(sender, args[1]);
                case "hopper" -> hopper(sender, args[1]);
                case "crafter" -> crafter(sender, args[1]);
                case "mob2" -> mob2(sender, args.length > 1 ? args[1] : "");
                case "prepare" -> {
                    CoreListener.PREPARE = args.length > 1 && args[1].equals("on");
                    sender.sendMessage("prepare " + CoreListener.PREPARE);
                }
                default -> {
                    return false;
                }
            }
        } catch (RuntimeException | LinkageError e) {
            sender.sendMessage(sub + " failed " + e + " cause " + e.getCause() + " at " + java.util.Arrays.toString(java.util.Arrays.copyOf((e.getCause() != null ? e.getCause() : e).getStackTrace(), 4)));
        }
        return true;
    }

    // Reads keepInventory, flips it and reads again, then restores it.
    private static void gameRule(CommandSender sender) {
        org.bukkit.World world = Bukkit.getWorlds().get(0);
        Boolean before = world.getGameRuleValue(org.bukkit.GameRules.KEEP_INVENTORY);
        boolean set = world.setGameRule(org.bukkit.GameRules.KEEP_INVENTORY, !before);
        Boolean after = world.getGameRuleValue(org.bukkit.GameRules.KEEP_INVENTORY);
        boolean text = world.setGameRuleValue("keep_inventory", "true");
        world.setGameRule(org.bukkit.GameRules.KEEP_INVENTORY, before);
        sender.sendMessage("gamerule before=" + before + " set=" + set + " after=" + after + " text=" + text);
    }

    private static void worlds(CommandSender sender) {
        StringBuilder names = new StringBuilder();
        for (org.bukkit.World w : Bukkit.getWorlds()) {
            names.append(w.getName()).append(':').append(w.getEnvironment()).append(' ');
        }
        String here = sender instanceof Player p ? p.getWorld().getName() : "none";
        sender.sendMessage("worlds " + Bukkit.getWorlds().size() + " " + names + "here=" + here);
    }

    // Steps of a chest check, place, fill and read, run in separate ticks.
    private static void chest(CommandSender sender, String step) {
        if (!(sender instanceof Player player)) {
            return;
        }
        Block block = player.getLocation().add(3, 0, 0).getBlock();
        switch (step) {
            case "place" -> {
                block.setType(org.bukkit.Material.CHEST);
                sender.sendMessage("chest placed " + block.getX() + " " + block.getY() + " " + block.getZ());
            }
            case "fill" -> {
                org.bukkit.inventory.Inventory inv = ((org.bukkit.block.Chest) block.getState()).getInventory();
                inv.setItem(2, new org.bukkit.inventory.ItemStack(org.bukkit.Material.DIAMOND, 5));
                inv.addItem(new org.bukkit.inventory.ItemStack(org.bukkit.Material.APPLE, 2));
                sender.sendMessage("chest filled size=" + inv.getSize() + " now=" + inv.getItem(2));
            }
            default -> {
                org.bukkit.inventory.Inventory inv = ((org.bukkit.block.Chest) block.getState()).getInventory();
                sender.sendMessage("chest read size=" + inv.getSize() + " slot0=" + inv.getItem(0) + " slot2="
                        + inv.getItem(2));
            }
        }
    }

    // Writes an item with a name, lore, enchantment and flags into the chest, then reads it back.
    private static void itemMeta(CommandSender sender, String step) {
        Block block = ((Player) sender).getLocation().add(3, 0, 0).getBlock();
        org.bukkit.inventory.Inventory inv = ((org.bukkit.block.Chest) block.getState()).getInventory();
        if (step.equals("write")) {
            org.bukkit.inventory.ItemStack item = new org.bukkit.inventory.ItemStack(org.bukkit.Material.DIAMOND_SWORD);
            org.bukkit.inventory.meta.ItemMeta meta = item.getItemMeta();
            meta.displayName(net.kyori.adventure.text.Component.text("Excalibur"));
            meta.lore(java.util.List.of(net.kyori.adventure.text.Component.text("line one"),
                    net.kyori.adventure.text.Component.text("line two")));
            meta.addEnchant(org.bukkit.enchantments.Enchantment.SHARPNESS, 3, true);
            meta.setUnbreakable(true);
            meta.setCustomModelData(7);
            meta.addItemFlags(org.bukkit.inventory.ItemFlag.HIDE_ENCHANTS);
            item.setItemMeta(meta);
            inv.setItem(10, item);
            sender.sendMessage("itemmeta written " + item.getItemMeta().toString().replaceAll("TextComponentImpl[{]content=.([a-zA-Z ]*).*?[}][}]", "T$1"));
            return;
        }
        org.bukkit.inventory.ItemStack item = inv.getItem(10);
        if (item == null) {
            sender.sendMessage("itemmeta read null");
            return;
        }
        org.bukkit.inventory.meta.ItemMeta meta = item.getItemMeta();
        net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer plain =
                net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer.plainText();
        java.util.List<net.kyori.adventure.text.Component> lore = meta.lore();
        sender.sendMessage("itemmeta read name=" + (meta.displayName() == null ? "NULL " + item.getClass() + " " + meta : plain.serialize(meta.displayName())) + " lore="
                + (lore == null ? 0 : lore.size()) + " sharp="
                + meta.getEnchantLevel(org.bukkit.enchantments.Enchantment.SHARPNESS) + " unbreakable="
                + meta.isUnbreakable() + " cmd=" + meta.getCustomModelData() + " hide="
                + meta.hasItemFlag(org.bukkit.inventory.ItemFlag.HIDE_ENCHANTS));
    }

    // Finds the first mob of the world, sets its state in one step and reads it back in the next.
    private static void mob(CommandSender sender, String step) {
        Player player = (Player) sender;
        org.bukkit.entity.LivingEntity found = null;
        int living = 0;
        for (org.bukkit.entity.LivingEntity e : player.getWorld().getLivingEntities()) {
            if (!(e instanceof Player)) {
                living++;
                if (found == null) {
                    found = e;
                }
            }
        }
        switch (step) {
            case "set" -> {
                if (found == null) {
                    sender.sendMessage("mob set none");
                    return;
                }
                ((org.bukkit.entity.Mob) found).setTarget(player);
                found.setAI(false);
                found.customName(net.kyori.adventure.text.Component.text("Bessie"));
                found.setCustomNameVisible(true);
                found.getEquipment().setHelmet(new org.bukkit.inventory.ItemStack(org.bukkit.Material.IRON_HELMET));
                found.setHealth(7);
                sender.sendMessage("mob set " + found.getType() + " total=" + player.getWorld().getEntities().size());
            }
            case "read" -> {
                if (found == null) {
                    sender.sendMessage("mob read none");
                    return;
                }
                org.bukkit.entity.LivingEntity target = found instanceof org.bukkit.entity.Mob m ? m.getTarget() : null;
                sender.sendMessage("mob read " + found.getType() + " target=" + (target == null ? null : target.getName())
                        + " ai=" + found.hasAI() + " name=" + found.getCustomName() + " visible="
                        + found.isCustomNameVisible() + " helmet=" + found.getEquipment().getHelmet().getType()
                        + " health=" + found.getHealth());
            }
            case "remove" -> {
                if (found != null) {
                    found.remove();
                }
                sender.sendMessage("mob remove " + (found != null));
            }
            default -> sender.sendMessage("mob count " + living);
        }
    }

    // Writes persistent data and an attribute modifier into an item in the chest, then reads them back.
    private static void pdc(CommandSender sender, String step) {
        Block block = ((Player) sender).getLocation().add(3, 0, 0).getBlock();
        org.bukkit.inventory.Inventory inv = ((org.bukkit.block.Chest) block.getState()).getInventory();
        org.bukkit.NamespacedKey key = new org.bukkit.NamespacedKey("magnetite", "test");
        org.bukkit.NamespacedKey nums = new org.bukkit.NamespacedKey("magnetite", "nums");
        if (step.equals("write")) {
            org.bukkit.inventory.ItemStack item = new org.bukkit.inventory.ItemStack(org.bukkit.Material.STICK);
            org.bukkit.inventory.meta.ItemMeta meta = item.getItemMeta();
            meta.getPersistentDataContainer().set(key, org.bukkit.persistence.PersistentDataType.STRING, "hello");
            meta.getPersistentDataContainer().set(nums, org.bukkit.persistence.PersistentDataType.INTEGER_ARRAY,
                    new int[] {4, 2});
            meta.addAttributeModifier(org.bukkit.attribute.Attribute.ATTACK_DAMAGE,
                    new org.bukkit.attribute.AttributeModifier(new org.bukkit.NamespacedKey("magnetite", "boost"), 2.5,
                            org.bukkit.attribute.AttributeModifier.Operation.ADD_NUMBER,
                            org.bukkit.inventory.EquipmentSlotGroup.MAINHAND));
            item.setItemMeta(meta);
            inv.setItem(11, item);
            sender.sendMessage("pdc written");
            return;
        }
        org.bukkit.inventory.ItemStack item = inv.getItem(11);
        if (item == null) {
            sender.sendMessage("pdc read null");
            return;
        }
        org.bukkit.inventory.meta.ItemMeta meta = item.getItemMeta();
        int[] n = meta.getPersistentDataContainer().get(nums, org.bukkit.persistence.PersistentDataType.INTEGER_ARRAY);
        java.util.Collection<org.bukkit.attribute.AttributeModifier> mods =
                meta.getAttributeModifiers(org.bukkit.attribute.Attribute.ATTACK_DAMAGE);
        sender.sendMessage("pdc read str=" + meta.getPersistentDataContainer().get(key,
                org.bukkit.persistence.PersistentDataType.STRING) + " nums=" + (n == null ? null : n[0] + "," + n[1])
                + " attr=" + (mods == null ? 0 : mods.size()) + " amount="
                + (mods == null || mods.isEmpty() ? 0 : mods.iterator().next().getAmount()));
    }

    // Places a sign, writes both sides in one step and reads them in the next.
    private static void sign(CommandSender sender, String step) {
        Block block = ((Player) sender).getLocation().add(5, 0, 0).getBlock();
        switch (step) {
            case "place" -> {
                block.setType(org.bukkit.Material.OAK_SIGN);
                sender.sendMessage("sign placed");
            }
            case "write" -> {
                org.bukkit.block.Sign s = (org.bukkit.block.Sign) block.getState();
                s.setLine(0, "Hello");
                s.getSide(org.bukkit.block.sign.Side.BACK).setLine(1, "Back");
                s.setWaxed(true);
                s.update();
                sender.sendMessage("sign written");
            }
            default -> {
                org.bukkit.block.Sign s = (org.bukkit.block.Sign) block.getState();
                sender.sendMessage("sign read front=" + s.getLine(0) + " back="
                        + s.getSide(org.bukkit.block.sign.Side.BACK).getLine(1) + " waxed=" + s.isWaxed());
            }
        }
    }

    // Rotates and mirrors stairs and reads the sound group and the collision shape.
    private static void blockData2(CommandSender sender) {
        org.bukkit.block.data.type.Stairs stairs = (org.bukkit.block.data.type.Stairs) Bukkit
                .createBlockData("minecraft:oak_stairs[facing=east,shape=inner_left]");
        stairs.rotate(org.bukkit.block.structure.StructureRotation.CLOCKWISE_90);
        String turned = stairs.getFacing() + "/" + stairs.getShape();
        stairs.mirror(org.bukkit.block.structure.Mirror.LEFT_RIGHT);
        String mirrored = stairs.getFacing() + "/" + stairs.getShape();
        BlockData slab = Bukkit.createBlockData(org.bukkit.Material.STONE);
        sender.sendMessage("blockdata2 turned=" + turned + " mirrored=" + mirrored + " sound="
                + slab.getSoundGroup().getBreakSound().getKey() + " boxes="
                + slab.getCollisionShape(new Location(Bukkit.getWorlds().get(0), 0, 0, 0)).getBoundingBoxes().size()
                + " state=" + slab.createBlockState().getType());
    }

    // Spawns a pig through the world, dresses every slot and sends it to the nether, then reads it back.
    private static void mob2(CommandSender sender, String step) {
        Player player = (Player) sender;
        if (step.equals("spawn")) {
            org.bukkit.entity.Entity e = player.getWorld().spawnEntity(player.getLocation().add(4, 0, 0),
                    org.bukkit.entity.EntityType.ZOMBIE);
            org.bukkit.inventory.EntityEquipment eq = ((org.bukkit.entity.LivingEntity) e).getEquipment();
            eq.setHelmet(new org.bukkit.inventory.ItemStack(org.bukkit.Material.IRON_HELMET));
            eq.setChestplate(new org.bukkit.inventory.ItemStack(org.bukkit.Material.IRON_CHESTPLATE));
            eq.setLeggings(new org.bukkit.inventory.ItemStack(org.bukkit.Material.IRON_LEGGINGS));
            eq.setBoots(new org.bukkit.inventory.ItemStack(org.bukkit.Material.IRON_BOOTS));
            eq.setItemInMainHand(new org.bukkit.inventory.ItemStack(org.bukkit.Material.IRON_SWORD));
            eq.setItemInOffHand(new org.bukkit.inventory.ItemStack(org.bukkit.Material.SHIELD));
            e.setCustomName("Spawned");
            e.teleport(new Location(Bukkit.getWorld("world_nether"), 0.5, 100, 0.5));
            sender.sendMessage("mob2 spawned " + e.getType());
            return;
        }
        for (org.bukkit.entity.LivingEntity e : Bukkit.getWorld("world_nether").getLivingEntities()) {
            if ("Spawned".equals(e.getCustomName())) {
                org.bukkit.inventory.EntityEquipment q = e.getEquipment();
                sender.sendMessage("mob2 read world=" + e.getWorld().getName() + " " + q.getHelmet().getType() + " "
                        + q.getChestplate().getType() + " " + q.getLeggings().getType() + " " + q.getBoots().getType()
                        + " " + q.getItemInMainHand().getType() + " " + q.getItemInOffHand().getType());
                e.remove();
                return;
            }
        }
        sender.sendMessage("mob2 read none");
    }

    private static Block at(CommandSender sender, int x, int y, int z) {
        return ((Player) sender).getLocation().add(x, y, z).getBlock();
    }

    private static org.bukkit.block.Furnace snapshot;

    // A furnace snapshot taken early must not wipe items added after it.
    private static void furnace(CommandSender sender, String step) {
        Block block = at(sender, 6, 0, 0);
        switch (step) {
            case "snap" -> {
                block.setType(org.bukkit.Material.FURNACE);
                sender.sendMessage("furnace snap");
            }
            case "load" -> {
                snapshot = (org.bukkit.block.Furnace) block.getState();
                sender.sendMessage("furnace load " + snapshot.getBurnTime());
            }
            case "fill" -> {
                org.bukkit.inventory.Inventory inv = ((org.bukkit.block.Furnace) block.getState()).getInventory();
                inv.setItem(0, new org.bukkit.inventory.ItemStack(org.bukkit.Material.RAW_IRON, 1));
                inv.setItem(1, new org.bukkit.inventory.ItemStack(org.bukkit.Material.COAL, 1));
                sender.sendMessage("furnace fill");
            }
            case "apply" -> {
                snapshot.setBurnTime((short) 200);
                snapshot.setCookTime((short) 199);
                snapshot.setCookTimeTotal(200);
                snapshot.update();
                sender.sendMessage("furnace apply");
            }
            default -> {
                org.bukkit.inventory.Inventory inv = ((org.bukkit.block.Furnace) block.getState()).getInventory();
                org.bukkit.inventory.ItemStack in = inv.getItem(0);
                org.bukkit.inventory.ItemStack out = inv.getItem(2);
                sender.sendMessage("furnace read in=" + (in == null ? null : in.getType()) + " out="
                        + (out == null ? null : out.getType()));
            }
        }
    }

    private static void hopper(CommandSender sender, String step) {
        Block chest = at(sender, 7, 1, 0);
        Block hopper = at(sender, 7, 0, 0);
        switch (step) {
            case "place" -> {
                chest.setType(org.bukkit.Material.CHEST);
                hopper.setType(org.bukkit.Material.HOPPER);
                sender.sendMessage("hopper placed");
            }
            case "fill" -> {
                ((org.bukkit.block.Chest) chest.getState()).getInventory()
                        .setItem(0, new org.bukkit.inventory.ItemStack(org.bukkit.Material.APPLE, 1));
                sender.sendMessage("hopper fill");
            }
            default -> {
                int c = 0;
                for (org.bukkit.inventory.ItemStack s : ((org.bukkit.block.Chest) chest.getState()).getInventory()) {
                    c += s == null ? 0 : s.getAmount();
                }
                int h = 0;
                for (org.bukkit.inventory.ItemStack s : ((org.bukkit.block.Hopper) hopper.getState()).getInventory()) {
                    h += s == null ? 0 : s.getAmount();
                }
                sender.sendMessage("hopper read chest=" + c + " hopper=" + h);
            }
        }
    }

    private static void crafter(CommandSender sender, String step) {
        Block crafter = at(sender, 9, 0, 0);
        switch (step) {
            case "place" -> {
                crafter.setType(org.bukkit.Material.CRAFTER);
                sender.sendMessage("crafter placed");
            }
            case "fill" -> {
                ((org.bukkit.block.Crafter) crafter.getState()).getInventory()
                        .setItem(0, new org.bukkit.inventory.ItemStack(org.bukkit.Material.OAK_LOG, 1));
                sender.sendMessage("crafter fill");
            }
            default -> {
                at(sender, 9, 1, 0).setType(org.bukkit.Material.REDSTONE_BLOCK);
                sender.sendMessage("crafter power");
            }
        }
    }

    // Sends the player to the nether at the same coordinates.
    private static void nether(CommandSender sender) {
        Player player = (Player) sender;
        org.bukkit.World nether = Bukkit.getWorld("world_nether");
        boolean ok = player.teleport(new Location(nether, 0.5, 100, 0.5));
        sender.sendMessage("nether teleport " + ok);
    }

    private static void drops(CommandSender sender) {
        Block block = ((Player) sender).getLocation().add(0, -2, 0).getBlock();
        sender.sendMessage("drops " + block.getType() + " " + block.getDrops(new org.bukkit.inventory.ItemStack(
                org.bukkit.Material.IRON_PICKAXE)).size());
    }

    private static void border(CommandSender sender) {
        org.bukkit.WorldBorder border = Bukkit.getWorlds().get(0).getWorldBorder();
        border.setCenter(10, 20);
        border.setSize(1000);
        border.setDamageAmount(1.5);
        sender.sendMessage("border size=" + border.getSize() + " center=" + border.getCenter().getX() + ","
                + border.getCenter().getZ() + " damage=" + border.getDamageAmount());
        border.reset();
    }

    // Creates oak stairs facing east, reads the properties and places them above the player.
    private static void blockData(CommandSender sender) {
        BlockData data = Bukkit.createBlockData("minecraft:oak_stairs[facing=east,half=top]");
        if (!(data instanceof Stairs stairs) || !(sender instanceof Player player)) {
            sender.sendMessage("blockdata failed not stairs");
            return;
        }
        stairs.setShape(Stairs.Shape.INNER_LEFT);
        Location at = player.getLocation().add(0, 4, 0);
        Block block = at.getBlock();
        block.setBlockData(stairs, false);
        BlockData back = block.getBlockData();
        sender.sendMessage("blockdata " + stairs.getAsString() + " facing=" + stairs.getFacing() + " half="
                + stairs.getHalf() + " back=" + back.getAsString() + " at " + block.getX() + " " + block.getY() + " "
                + block.getZ() + " faces=" + stairs.getFaces().contains(BlockFace.EAST));
    }
}
