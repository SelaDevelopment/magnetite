package dev.magnetite.testplugin;

import com.destroystokyo.paper.entity.ai.Goal;
import com.destroystokyo.paper.entity.ai.GoalKey;
import com.destroystokyo.paper.entity.ai.GoalType;
import com.destroystokyo.paper.entity.ai.MobGoals;
import com.destroystokyo.paper.entity.ai.VanillaGoal;
import io.papermc.paper.datapack.Datapack;
import io.papermc.paper.datapack.DatapackManager;
import io.papermc.paper.datapack.DatapackSource;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.entity.Zombie;
import org.bukkit.inventory.BrewingRecipe;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.RecipeChoice;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.potion.PotionBrewer;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionType;

/** Data packs, the potion brewer and mob goals of the Paper server API, behind mt serverapi. */
@SuppressWarnings({"deprecation", "removal"})
final class ServerApiChecks {

    /** Key of the potion mix the checks leave in place for the brewing stand. */
    static final NamespacedKey MIX = new NamespacedKey("magnetite_test", "emerald_brew");

    private ServerApiChecks() {
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender, String[] args) {
        if (args.length > 1 && args[1].equalsIgnoreCase("reset")) {
            Bukkit.getPotionBrewer().resetPotionMixes();
            sender.sendMessage("sapi reset " + (Bukkit.getRecipe(MIX) == null));
            return;
        }
        if (!(sender instanceof Player p)) {
            sender.sendMessage("sapi needs a player");
            return;
        }
        List<String> out = new ArrayList<>();
        try {
            DatapackManager packs = Bukkit.getDatapackManager();
            Datapack vanilla = packs.getPack("vanilla");
            out.add("sapi vanilla " + (vanilla != null && vanilla.isEnabled()) + " "
                    + (vanilla != null && vanilla.getSource() == DatapackSource.BUILT_IN));
            Datapack test = packs.getPack("file/magnetite_test");
            out.add("sapi pack " + (test != null && test.isEnabled()) + " "
                    + (test != null ? test.getCompatibility() : "none") + " "
                    + packs.getEnabledPacks().size());
            if (test != null) {
                test.setEnabled(false);
                Datapack after = packs.getPack("file/magnetite_test");
                out.add("sapi disabled " + (after != null && !after.isEnabled()));
            }
        } catch (Throwable t) {
            out.add("sapi failed packs " + t);
        }
        try {
            PotionBrewer brewer = Bukkit.getPotionBrewer();
            brewer.addPotionMix(new io.papermc.paper.potion.PotionMix(MIX, new ItemStack(Material.DIAMOND),
                    new RecipeChoice.MaterialChoice(Material.POTION), new RecipeChoice.MaterialChoice(Material.EMERALD)));
            NamespacedKey other = new NamespacedKey("magnetite_test", "gone_brew");
            brewer.addPotionMix(new io.papermc.paper.potion.PotionMix(other, new ItemStack(Material.GOLD_INGOT),
                    new RecipeChoice.MaterialChoice(Material.POTION), new RecipeChoice.MaterialChoice(Material.STICK)));
            brewer.removePotionMix(other);
            out.add("sapi brew " + (Bukkit.getRecipe(MIX) instanceof BrewingRecipe) + " " + (Bukkit.getRecipe(other) == null));
            int speed = 0;
            for (PotionEffect e : brewer.getEffects(PotionType.SWIFTNESS, true, false)) {
                speed = e.getAmplifier() + 1;
            }
            out.add("sapi effects " + speed);
        } catch (Throwable t) {
            out.add("sapi failed brewer " + t);
        }
        AtomicInteger ticks = new AtomicInteger();
        AtomicBoolean started = new AtomicBoolean();
        Zombie zombie = null;
        try {
            MobGoals goals = Bukkit.getMobGoals();
            Location at = p.getLocation().add(4, 0, 0);
            zombie = p.getWorld().spawn(at, Zombie.class);
            boolean attack = goals.hasGoal(zombie, VanillaGoal.ZOMBIE_ATTACK);
            goals.removeGoal(zombie, VanillaGoal.FLOAT);
            out.add("sapi goals " + attack + " " + goals.hasGoal(zombie, VanillaGoal.FLOAT) + " "
                    + !goals.getAllGoals(zombie, GoalType.TARGET).isEmpty());
            GoalKey<Zombie> key = GoalKey.of(Zombie.class, new NamespacedKey("magnetite_test", "stand"));
            goals.addGoal(zombie, 0, new Goal<>() {
                @Override
                public boolean shouldActivate() {
                    return true;
                }

                @Override
                public void start() {
                    started.set(true);
                }

                @Override
                public void tick() {
                    ticks.incrementAndGet();
                }

                @Override
                public GoalKey<Zombie> getKey() {
                    return key;
                }

                @Override
                public EnumSet<GoalType> getTypes() {
                    return EnumSet.of(GoalType.MOVE, GoalType.LOOK);
                }
            });
            out.add("sapi plugin goal " + goals.hasGoal(zombie, key));
        } catch (Throwable t) {
            out.add("sapi failed goals " + t);
        }
        for (String line : out) {
            sender.sendMessage(line);
        }
        Zombie watched = zombie;
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            try {
                if (watched != null) {
                    MobGoals goals = Bukkit.getMobGoals();
                    GoalKey<Zombie> key = GoalKey.of(Zombie.class, new NamespacedKey("magnetite_test", "stand"));
                    boolean running = goals.getRunningGoals(watched).stream().anyMatch(g -> g.getKey().equals(key));
                    sender.sendMessage("sapi goal ran " + started.get() + " " + (ticks.get() > 0) + " " + running);
                    goals.removeGoal(watched, key);
                    sender.sendMessage("sapi goal removed " + !goals.hasGoal(watched, key));
                    watched.remove();
                }
            } catch (Throwable t) {
                sender.sendMessage("sapi failed later " + t);
            }
            sender.sendMessage("sapi done");
        }, 20);
    }
}
