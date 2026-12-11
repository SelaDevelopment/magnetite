package dev.magnetite.testplugin;

import java.util.ArrayList;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.DyeColor;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.ArmorStand;
import org.bukkit.entity.Bee;
import org.bukkit.entity.Creeper;
import org.bukkit.entity.Enderman;
import org.bukkit.entity.Fox;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Horse;
import org.bukkit.entity.Llama;
import org.bukkit.entity.Panda;
import org.bukkit.entity.Pig;
import org.bukkit.entity.Piglin;
import org.bukkit.entity.Pillager;
import org.bukkit.entity.Player;
import org.bukkit.entity.Sheep;
import org.bukkit.entity.Shulker;
import org.bukkit.entity.Slime;
import org.bukkit.entity.Villager;
import org.bukkit.entity.Warden;
import org.bukkit.entity.Wolf;
import org.bukkit.entity.Zombie;
import org.bukkit.entity.ZombieVillager;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.util.EulerAngle;

/** Species, riding and entity methods of mobs, read back two ticks later, behind mt mobs. */
@SuppressWarnings("deprecation")
final class MobChecks {

    private MobChecks() {
    }

    private static Location at(World w, double x) {
        return new Location(w, x, -60, 0.5);
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        World w = Bukkit.getWorlds().get(0);
        species(plugin, w, sender);
        List<String> out = new ArrayList<>();
        try {
            Creeper creeper = w.spawn(at(w, 2.5), Creeper.class);
            creeper.setPowered(true);
            creeper.setFuseTicks(7);
            Sheep sheep = w.spawn(at(w, 4.5), Sheep.class);
            sheep.setColor(DyeColor.RED);
            sheep.setSheared(true);
            Wolf wolf = w.spawn(at(w, 6.5), Wolf.class);
            if (sender instanceof Player p) {
                wolf.setOwner(p);
            }
            wolf.setSitting(true);
            wolf.setCollarColor(DyeColor.BLUE);
            Horse horse = w.spawn(at(w, 8.5), Horse.class);
            horse.setColor(Horse.Color.BLACK);
            horse.setStyle(Horse.Style.WHITE_DOTS);
            horse.setDomestication(40);
            horse.setJumpStrength(0.9);
            Villager villager = w.spawn(at(w, 10.5), Villager.class);
            villager.setProfession(Villager.Profession.LIBRARIAN);
            villager.setVillagerLevel(3);
            Enderman enderman = w.spawn(at(w, 12.5), Enderman.class);
            enderman.setCarriedBlock(Material.TNT.createBlockData());
            ArmorStand stand = w.spawn(at(w, 14.5), ArmorStand.class);
            stand.setSmall(true);
            stand.setArms(true);
            stand.setHeadPose(new EulerAngle(Math.toRadians(30), 0, 0));
            Slime slime = w.spawn(at(w, 16.5), Slime.class);
            slime.setSize(3);
            Zombie zombie = w.spawn(at(w, 8.5), Zombie.class);
            zombie.setGlowing(true);
            zombie.setSilent(true);
            zombie.setInvulnerable(true);
            out.add("set right away " + creeper.isPowered() + " " + sheep.getColor() + " " + wolf.isSitting());
            Bukkit.getScheduler().runTaskLater(plugin, () -> {
                List<String> later = new ArrayList<>();
                try {
                    // An idle creeper shrinks its fuse a tick at a time, so seven went down a little.
                    int fuse = creeper.getFuseTicks();
                    later.add("creeper " + creeper.isPowered() + " " + (fuse > 0 && fuse < 7) + " of "
                            + creeper.getMaxFuseTicks());
                    later.add("sheep " + sheep.getColor() + " " + sheep.isSheared());
                    later.add("wolf " + wolf.isTamed() + " " + wolf.isSitting() + " " + wolf.getCollarColor() + " "
                            + (wolf.getOwner() != null && wolf.getOwner().getName() != null));
                    later.add("horse " + horse.getColor() + " " + horse.getStyle() + " " + horse.getDomestication()
                            + " " + horse.getJumpStrength());
                    later.add("villager " + villager.getProfession().getKey().getKey() + " "
                            + villager.getVillagerLevel());
                    later.add("enderman " + enderman.getCarriedBlock().getMaterial());
                    later.add("stand " + stand.isSmall() + " " + stand.hasArms() + " " + stand.hasBasePlate() + " "
                            + Math.round(Math.toDegrees(stand.getHeadPose().getX())));
                    later.add("slime " + slime.getSize());
                    later.add("zombie " + zombie.isGlowing() + " " + zombie.isSilent() + " " + zombie.isInvulnerable());
                    boolean rode = horse.addPassenger(zombie);
                    later.add("ride " + rode);
                    Bukkit.getScheduler().runTaskLater(plugin, () -> {
                        try {
                            List<Entity> riders = horse.getPassengers();
                            Entity vehicle = zombie.getVehicle();
                            sender.sendMessage("mobs riders " + riders.size() + " "
                                    + (vehicle != null && vehicle.getEntityId() == horse.getEntityId()));
                            sender.sendMessage("mobs left " + zombie.leaveVehicle());
                        } catch (Throwable e) {
                            sender.sendMessage("mobs failed " + e);
                        }
                        sender.sendMessage("mobs done");
                    }, 2L);
                } catch (Throwable e) {
                    later.add("failed " + e);
                }
                for (String line : later) {
                    sender.sendMessage("mobs " + line);
                }
            }, 2L);
        } catch (Throwable e) {
            out.add("failed " + e);
        }
        for (String line : out) {
            sender.sendMessage("mobs " + line);
        }
    }

    private static Location row(World w, double x) {
        return new Location(w, x, -60, 6.5);
    }

    /** Species state of many kinds, set at once and read two ticks later. */
    private static void species(JavaPlugin plugin, World w, CommandSender sender) {
        try {
            Fox fox = w.spawn(row(w, 2.5), Fox.class);
            fox.setFoxType(Fox.Type.SNOW);
            fox.setCrouching(true);
            fox.setSleeping(true);
            Panda panda = w.spawn(row(w, 4.5), Panda.class);
            panda.setMainGene(Panda.Gene.WEAK);
            panda.setHiddenGene(Panda.Gene.WEAK);
            panda.setOnBack(true);
            Wolf wolf = w.spawn(row(w, 6.5), Wolf.class);
            wolf.setVariant(Wolf.Variant.BLACK);
            // A bee drops a hive that is not there on its first goal tick, like ValidateHiveGoal.
            w.getBlockAt(5, -61, 5).setType(Material.BEEHIVE);
            Bee bee = w.spawn(row(w, 8.5).add(0, 2, 0), Bee.class);
            bee.setHive(new Location(w, 5, -61, 5));
            bee.setHasNectar(true);
            bee.setAnger(400);
            Zombie zombie = w.spawn(row(w, 10.5), Zombie.class);
            zombie.setCanBreakDoors(true);
            zombie.setConversionTime(300);
            // A zombie on dry land stops converting on its next tick, so this one is read at once.
            sender.sendMessage("mobs species zombie " + zombie.canBreakDoors() + " " + zombie.isConverting() + " "
                    + zombie.getConversionTime());
            Llama llama = w.spawn(row(w, 12.5), Llama.class);
            llama.setStrength(4);
            llama.setColor(Llama.Color.GRAY);
            Shulker shulker = w.spawn(row(w, 14.5), Shulker.class);
            shulker.setColor(DyeColor.RED);
            shulker.setPeek(0.5f);
            sender.sendMessage("mobs species peek " + shulker.getPeek());
            // Some experience keeps the trade without a workstation, like ResetProfession wants.
            Villager trader = w.spawn(row(w, 16.5), Villager.class);
            trader.setProfession(Villager.Profession.FARMER);
            trader.setVillagerExperience(1);
            Villager doomed = w.spawn(row(w, 18.5), Villager.class);
            doomed.setProfession(Villager.Profession.FARMER);
            doomed.setVillagerExperience(1);
            Creeper creeper = w.spawn(row(w, 44.5), Creeper.class);
            ArmorStand stand = w.spawn(row(w, 22.5), ArmorStand.class);
            stand.setDisabledSlots(EquipmentSlot.HEAD);
            Pillager pillager = w.spawn(row(w, 24.5), Pillager.class);
            pillager.setWave(2);
            pillager.setPatrolLeader(true);
            Piglin piglin = w.spawn(row(w, 26.5), Piglin.class);
            piglin.setDancing(true);
            piglin.setIsAbleToHunt(false);
            Sheep sheep = w.spawn(row(w, 28.5), Sheep.class);
            Horse steed = w.spawn(row(w, 30.5), Horse.class);
            Warden warden = w.spawn(row(w, 34.5), Warden.class);
            Pig pig = w.spawn(row(w, 20.5), Pig.class);
            pig.setAge(-100);
            pig.setAgeLock(true);
            Bukkit.getScheduler().runTaskLater(plugin, () -> {
                List<String> later = new ArrayList<>();
                try {
                    later.add("fox " + fox.getFoxType() + " " + fox.isCrouching() + " " + fox.isSleeping());
                    later.add("panda " + panda.getMainGene() + " " + panda.getCombinedGene() + " " + panda.isOnBack());
                    later.add("wolf " + wolf.getVariant().getKey());
                    Location hive = bee.getHive();
                    later.add("bee " + (hive != null && hive.getBlockX() == 5 && hive.getBlockY() == -61) + " "
                            + bee.hasNectar() + " " + (bee.getAnger() > 300 && bee.getAnger() <= 400));
                    later.add("llama " + llama.getStrength() + " " + llama.getColor());
                    later.add("shulker " + shulker.getColor());
                    boolean levelled = trader.increaseLevel(1);
                    int offers = trader.getRecipeCount();
                    trader.restock();
                    later.add("villager " + levelled + " " + trader.getVillagerLevel() + " " + (offers >= 4) + " "
                            + trader.getRestocksToday());
                    MerchantRecipe recipe = new MerchantRecipe(new ItemStack(Material.DIAMOND), 0, 3, true, 2, 0.05f);
                    recipe.addIngredient(new ItemStack(Material.EMERALD, 5));
                    trader.setRecipes(List.of(recipe));
                    MerchantRecipe back = trader.getRecipe(0);
                    later.add("merchant " + trader.getRecipeCount() + " " + back.getResult().getType() + " "
                            + back.getIngredients().get(0).getAmount() + " " + back.getMaxUses());
                    ZombieVillager zv = doomed.zombify();
                    later.add("zombify " + (zv != null && !doomed.isValid()) + " "
                            + (zv == null ? "none" : zv.getVillagerProfession().getKey().getKey()));
                    creeper.explode();
                    later.add("explode " + !creeper.isValid());
                    later.add("stand " + stand.isSlotDisabled(EquipmentSlot.HEAD) + " "
                            + stand.isSlotDisabled(EquipmentSlot.FEET));
                    later.add("raider " + pillager.getWave() + " " + pillager.isPatrolLeader());
                    later.add("piglin " + piglin.isDancing() + " " + piglin.isAbleToHunt());
                    sheep.shear();
                    later.add("shear " + sheep.isSheared());
                    later.add("age " + pig.getAge() + " " + pig.getAgeLock() + " " + pig.isAdult());
                    steed.getInventory().setSaddle(new ItemStack(Material.SADDLE));
                    ItemStack saddle = steed.getInventory().getSaddle();
                    later.add("inventory " + (saddle != null && saddle.getType() == Material.SADDLE) + " "
                            + steed.getInventory().getSize() + " " + trader.getInventory().getSize());
                    warden.increaseAnger(sheep, 50);
                    later.add("warden " + warden.getAnger(sheep) + " " + warden.getHighestAnger());
                } catch (Throwable e) {
                    later.add("failed " + e);
                }
                later.add("done");
                for (String line : later) {
                    sender.sendMessage("mobs species " + line);
                }
            }, 2L);
        } catch (Throwable e) {
            sender.sendMessage("mobs species failed " + e);
            sender.sendMessage("mobs species done");
        }
    }
}
