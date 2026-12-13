package dev.magnetite.testplugin;

import com.destroystokyo.paper.SkinParts;
import com.destroystokyo.paper.entity.ai.Goal;
import com.destroystokyo.paper.entity.ai.GoalKey;
import com.destroystokyo.paper.entity.ai.GoalType;
import com.destroystokyo.paper.entity.ai.MobGoals;
import com.destroystokyo.paper.entity.ai.VanillaGoal;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.boss.BossBar;
import org.bukkit.boss.DragonBattle;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.ArmorStand;
import org.bukkit.entity.Cow;
import org.bukkit.entity.Drowned;
import org.bukkit.entity.Mannequin;
import org.bukkit.entity.Mob;
import org.bukkit.entity.Pig;
import org.bukkit.entity.Player;
import org.bukkit.entity.Pose;
import org.bukkit.entity.Slime;
import org.bukkit.entity.Trident;
import org.bukkit.entity.Wither;
import org.bukkit.entity.WitherSkull;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MainHand;
import org.bukkit.plugin.java.JavaPlugin;

/** Mannequins, wither and drowned attacks, vanilla goals and the dragon fight, behind mt mannequindragon. */
@SuppressWarnings({"deprecation", "removal"})
final class MannequinDragonChecks {

    private MannequinDragonChecks() {
    }

    private static void check(List<String> out, String name, Callable<String> body) {
        try {
            out.add("md " + body.call());
        } catch (Throwable t) {
            out.add("md failed " + name + " " + t);
        }
    }

    private static void send(CommandSender sender, List<String> out) {
        for (String line : out) {
            sender.sendMessage(line);
        }
        out.clear();
    }

    private static String plain(Component c) {
        return PlainTextComponentSerializer.plainText().serialize(c);
    }

    /** Runs the checks, some of them later once the world ticked. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("md needs a player");
            return;
        }
        World w = p.getWorld();
        Location base = p.getLocation();
        List<String> out = new ArrayList<>();
        check(out, "mannequin", () -> mannequin(w, base.clone().add(-3, 0, 0)));
        Wither[] wither = new Wither[1];
        check(out, "wither bar", () -> {
            Wither wi = w.spawn(base.clone().add(0, 0, 6), Wither.class);
            wither[0] = wi;
            BossBar bar = wi.getBossBar();
            String before = "wither bar " + bar.getColor() + " " + bar.getStyle() + " "
                    + bar.hasFlag(BarFlag.DARKEN_SKY) + " " + bar.hasFlag(BarFlag.PLAY_BOSS_MUSIC) + " "
                    + bar.isVisible();
            bar.setColor(BarColor.BLUE);
            bar.setStyle(BarStyle.SEGMENTED_10);
            bar.addFlag(BarFlag.CREATE_FOG);
            bar.setProgress(0.5);
            String rejected;
            try {
                bar.setProgress(2.0);
                rejected = "accepted";
            } catch (IllegalArgumentException e) {
                rejected = "rejected";
            }
            return before + " " + bar.getColor() + " " + bar.getStyle() + " " + bar.hasFlag(BarFlag.CREATE_FOG)
                    + " " + bar.getProgress() + " " + rejected + " " + bar.equals(wi.getBossBar());
        });
        int[] counts = new int[2];
        check(out, "ranged", () -> {
            Pig pig = w.spawn(base.clone().add(12, 0, 0), Pig.class);
            Drowned drowned = w.spawn(base.clone().add(0, 0, -6), Drowned.class);
            counts[0] = w.getEntitiesByClass(WitherSkull.class).size();
            counts[1] = w.getEntitiesByClass(Trident.class).size();
            wither[0].rangedAttack(pig, 1.0f);
            drowned.rangedAttack(pig, 1.0f);
            return "ranged sent";
        });
        ArmorStand[] stands = new ArmorStand[2];
        Slime[] slime = new Slime[1];
        check(out, "switches", () -> {
            stands[0] = w.spawn(base.clone().add(2, 5, 3), ArmorStand.class);
            stands[1] = w.spawn(base.clone().add(-2, 5, 3), ArmorStand.class);
            stands[1].setCanTick(false);
            slime[0] = w.spawn(base.clone().add(0, 0, -10), Slime.class);
            slime[0].setWander(false);
            return "switches " + stands[0].canTick() + " " + stands[1].canTick() + " " + slime[0].canWander();
        });
        Cow[] cows = new Cow[2];
        check(out, "cows", () -> {
            cows[0] = w.spawn(base.clone().add(21, 0, 1), Cow.class);
            cows[1] = w.spawn(base.clone().add(-8, 0, -4), Cow.class);
            return "cows " + cows[0].getType() + " " + cows[1].getType();
        });
        ArmorStand[] life = new ArmorStand[2];
        check(out, "stand life", () -> {
            // Forty ticks of fire burn a stand twice, four points each, like ArmorStand hurtServer.
            life[0] = w.spawn(base.clone().add(-6, 0, -8), ArmorStand.class);
            life[0].setCustomName("Burning");
            life[0].setFireTicks(40);
            life[1] = w.spawn(base.clone().add(-6, 5, -11), ArmorStand.class);
            life[1].setCanMove(false);
            return "stand life " + life[0].getFireTicks() + " " + life[1].canMove();
        });
        check(out, "egg", () -> {
            // A spawn egg whose data makes a mannequin with a profile, for the player to use.
            ItemStack egg = Bukkit.getItemFactory().createItemStack(
                    "minecraft:pig_spawn_egg[entity_data={id:\"minecraft:mannequin\"},profile={name:\"Plugin\"}]");
            p.getInventory().setItemInMainHand(egg);
            return "egg " + p.getInventory().getItemInMainHand().getType();
        });
        send(sender, out);
        AtomicBoolean started = new AtomicBoolean();
        AtomicInteger ticks = new AtomicInteger();
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            check(out, "goal", () -> wrapGoal(cows, started, ticks));
            // Skulls blow up on what they hit, so they are counted while they fly.
            check(out, "later ranged", () -> "later ranged "
                    + (w.getEntitiesByClass(WitherSkull.class).size() > counts[0]) + " "
                    + (w.getEntitiesByClass(Trident.class).size() > counts[1]));
            send(sender, out);
        }, 3);
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            check(out, "later bar", () -> {
                BossBar bar = wither[0].getBossBar();
                boolean seen = bar.getPlayers().contains(p);
                bar.removePlayer(p);
                boolean gone = !bar.getPlayers().contains(p);
                bar.addPlayer(p);
                bar.setVisible(false);
                boolean hidden = !bar.isVisible();
                bar.setVisible(true);
                bar.setTitle("Boss Bar");
                return "later bar " + seen + " " + gone + " " + bar.getPlayers().contains(p) + " " + hidden + " "
                        + bar.getTitle();
            });
            check(out, "later switches", () -> {
                double free = stands[0].getLocation().getY();
                double held = stands[1].getLocation().getY();
                return "later switches " + (free < base.getY() + 0.5) + " " + (held > base.getY() + 4.9) + " "
                        + (slime[0].getLocation().getY() < base.getY() + 0.01);
            });
            check(out, "later goal", () -> "later goal " + started.get() + " " + (ticks.get() > 0));
            check(out, "later life", () -> "later life " + (life[1].getLocation().getY() > base.getY() + 4.9) + " "
                    + life[1].canMove() + " " + life[0].isValid());
            wither[0].remove();
            send(sender, out);
            // The dragon fight runs once a player is near the arena of the end.
            World end = Bukkit.getWorld("world_the_end");
            if (end == null) {
                out.add("md failed dragon no end world");
                out.add("md done");
                send(sender, out);
                return;
            }
            check(out, "dragon early", () -> dragonEarly(end));
            p.teleport(new Location(end, 0.5, 90, 0.5));
            send(sender, out);
            Bukkit.getScheduler().runTaskLater(plugin, () -> {
                check(out, "dragon", () -> dragon(end, p));
                out.add("md done");
                send(sender, out);
            }, 60);
        }, 40);
    }

    private static String mannequin(World w, Location at) {
        Mannequin m = w.spawn(at, Mannequin.class);
        String before = (m.getProfile().name() == null) + " " + (m.getDescription() instanceof TranslatableComponent t
                ? t.key() : "none") + " " + m.getMainHand() + " " + m.getSkinParts().getRaw() + " " + m.isImmovable();
        UUID id = UUID.fromString("8667ba71-b85a-4004-af54-457a9734eed7");
        m.setProfile(ResolvableProfile.resolvableProfile().name("Steve").uuid(id).build());
        m.setDescription(Component.text("Shop"));
        String label = plain(m.getDescription());
        m.setMainHand(MainHand.LEFT);
        SkinParts.Mutable parts = m.getSkinParts();
        parts.setCapeEnabled(false);
        m.setSkinParts(parts);
        m.setImmovable(true);
        m.setPose(Pose.SNEAKING);
        String rejected;
        try {
            m.setPose(Pose.DYING);
            rejected = "accepted";
        } catch (IllegalArgumentException e) {
            rejected = "rejected";
        }
        ResolvableProfile back = m.getProfile();
        String after = back.name() + " " + id.equals(back.uuid()) + " " + label + " " + m.getMainHand() + " "
                + m.getSkinParts().getRaw() + " " + m.isImmovable() + " " + m.getPose() + " " + rejected;
        m.setDescription(null);
        String hidden = String.valueOf(m.getDescription() == null);
        String statics = Mannequin.validPoses().size() + " " + (Mannequin.defaultProfile().name() == null) + " "
                + ((TranslatableComponent) Mannequin.defaultDescription()).key();
        return "mannequin " + before + " " + after + " " + hidden + " " + statics;
    }

    // Wraps the float goal of the wet cow in a plugin goal that runs the vanilla one.
    private static String wrapGoal(Cow[] cows, AtomicBoolean started, AtomicInteger ticks) {
        MobGoals goals = Bukkit.getMobGoals();
        Mob wetCow = cows[0];
        Mob dryCow = cows[1];
        Goal<Mob> wet = goals.getGoal(wetCow, VanillaGoal.FLOAT);
        Goal<Mob> dry = goals.getGoal(dryCow, VanillaGoal.FLOAT);
        if (wet == null || dry == null) {
            return "goal missing";
        }
        boolean wetUse = wet.shouldActivate();
        boolean dryUse = dry.shouldActivate();
        goals.removeGoal(wetCow, wet);
        GoalKey<Mob> key = GoalKey.of(Mob.class, new NamespacedKey("magnetite_test", "wrapped_float"));
        goals.addGoal(wetCow, 0, new Goal<>() {
            @Override
            public boolean shouldActivate() {
                return wet.shouldActivate();
            }

            @Override
            public boolean shouldStayActive() {
                return wet.shouldStayActive();
            }

            @Override
            public void start() {
                started.set(true);
                wet.start();
            }

            @Override
            public void tick() {
                ticks.incrementAndGet();
                wet.tick();
            }

            @Override
            public void stop() {
                wet.stop();
            }

            @Override
            public GoalKey<Mob> getKey() {
                return key;
            }

            @Override
            public EnumSet<GoalType> getTypes() {
                return EnumSet.of(GoalType.JUMP);
            }
        });
        return "goal " + wetUse + " " + dryUse + " " + goals.hasGoal(wetCow, key) + " "
                + !goals.hasGoal(wetCow, VanillaGoal.FLOAT);
    }

    private static String dragonEarly(World end) {
        DragonBattle b = end.getEnderDragonBattle();
        if (b == null) {
            return "dragon early none";
        }
        BossBar bar = b.getBossBar();
        return "dragon early " + b.getRespawnPhase() + " " + bar.getColor() + " " + bar.hasFlag(BarFlag.PLAY_BOSS_MUSIC)
                + " " + bar.hasFlag(BarFlag.CREATE_FOG) + " " + b.getGatewayCount();
    }

    private static String dragon(World end, Player p) {
        DragonBattle b = end.getEnderDragonBattle();
        if (b == null) {
            return "dragon none";
        }
        StringBuilder s = new StringBuilder("dragon");
        s.append(' ').append(p.getWorld().equals(end));
        s.append(' ').append(b.getEnderDragon() != null);
        BossBar bar = b.getBossBar();
        s.append(' ').append(bar.getPlayers().contains(p));
        bar.setColor(BarColor.RED);
        s.append(' ').append(bar.getColor());
        boolean killed = b.hasBeenPreviouslyKilled();
        b.setPreviouslyKilled(true);
        s.append(' ').append(killed).append(' ').append(b.hasBeenPreviouslyKilled());
        boolean portal = b.generateEndPortal(false);
        s.append(' ').append(portal || b.getEndPortalLocation() != null);
        s.append(' ').append(b.getEndPortalLocation() != null);
        int gateways = b.getGatewayCount();
        boolean spawned = b.spawnNewGateway();
        s.append(' ').append(spawned).append(' ').append(b.getGatewayCount() == gateways + 1);
        s.append(' ').append(b.getHealingCrystals().size() >= 0);
        String bad;
        try {
            b.setRespawnPhase(DragonBattle.RespawnPhase.NONE);
            bad = "accepted";
        } catch (IllegalArgumentException e) {
            bad = "rejected";
        }
        s.append(' ').append(bad);
        // A living dragon blocks a respawn, like EndDragonFight tryRespawn.
        s.append(' ').append(b.initiateRespawn(List.of()));
        s.append(' ').append(b.getRespawnPhase());
        s.append(' ').append(b.equals(end.getEnderDragonBattle()));
        return s.toString();
    }
}
