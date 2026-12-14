package dev.magnetite.testplugin;

import io.papermc.paper.persistence.PersistentDataKey;
import io.papermc.paper.text.PaperComponents;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import java.util.Set;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.BlockNBTComponent;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.Statistic;
import org.bukkit.attribute.Attributable;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.command.CommandSender;
import org.bukkit.damage.DamageEffect;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.enchantments.EnchantmentOffer;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.Objective;

/** Calls the Paper internal bridge methods through their public API and compares with vanilla values. */
final class InternalApiChecks {

    // The bow enchantments of the enchanting table tag.
    private static final Set<String> BOW_ENCHANTMENTS = Set.of("power", "punch", "flame", "infinity",
            "unbreaking");
    private static final List<String> LINES = new ArrayList<>();

    private InternalApiChecks() {
    }

    private static void check(String label, Object want, Object got) {
        LINES.add(label + (want.equals(got) ? " ok" : " FAIL want " + want + " got " + got));
    }

    private static String plain(Component component) {
        return PlainTextComponentSerializer.plainText().serialize(component);
    }

    private static String thrown(Runnable run) {
        try {
            run.run();
            return "none";
        } catch (RuntimeException e) {
            return e.getClass().getSimpleName();
        }
    }

    // The vanilla enchanting cost of a row, from EnchantmentHelper getEnchantmentCost.
    private static int cost(Random random, int row, int power) {
        int selected = random.nextInt(8) + 1 + (power >> 1) + random.nextInt(power + 1);
        int cost = switch (row) {
            case 0 -> Math.max(selected / 3, 1);
            case 1 -> selected * 2 / 3 + 1;
            default -> Math.max(selected, power * 2);
        };
        return cost < row + 1 ? 0 : cost;
    }

    private static void effects(CommandSender sender) {
        check("effect.hurt", Sound.ENTITY_PLAYER_HURT, DamageEffect.HURT.getSound());
        check("effect.thorns", Sound.ENTITY_PLAYER_HURT, DamageEffect.THORNS.getSound());
        check("effect.drowning", Sound.ENTITY_PLAYER_HURT_DROWN, DamageEffect.DROWNING.getSound());
        check("effect.burning", Sound.ENTITY_PLAYER_HURT_ON_FIRE, DamageEffect.BURNING.getSound());
        check("effect.poking", Sound.ENTITY_PLAYER_HURT_SWEET_BERRY_BUSH, DamageEffect.POKING.getSound());
        check("effect.freezing", Sound.ENTITY_PLAYER_HURT_FREEZE, DamageEffect.FREEZING.getSound());
        check("type.drown", DamageEffect.DROWNING, DamageType.DROWN.getDamageEffect());
        check("type.on_fire", DamageEffect.BURNING, DamageType.ON_FIRE.getDamageEffect());
        check("type.sweet_berry_bush", DamageEffect.POKING, DamageType.SWEET_BERRY_BUSH.getDamageEffect());
        check("type.freeze", DamageEffect.FREEZING, DamageType.FREEZE.getDamageEffect());
        check("type.thorns", DamageEffect.THORNS, DamageType.THORNS.getDamageEffect());
        check("type.cactus", DamageEffect.HURT, DamageType.CACTUS.getDamageEffect());
        if (sender instanceof Player player) {
            DamageSource drown = DamageSource.builder(DamageType.DROWN).build();
            check("player.hurt_sound", Sound.ENTITY_PLAYER_HURT_DROWN, player.getHurtSound(drown));
        }
    }

    private static void categories() {
        check("category.zombie", SpawnCategory.MONSTER, EntityType.ZOMBIE.getSpawnCategory());
        check("category.cow", SpawnCategory.ANIMAL, EntityType.COW.getSpawnCategory());
        check("category.bat", SpawnCategory.AMBIENT, EntityType.BAT.getSpawnCategory());
        check("category.axolotl", SpawnCategory.AXOLOTL, EntityType.AXOLOTL.getSpawnCategory());
        check("category.squid", SpawnCategory.WATER_ANIMAL, EntityType.SQUID.getSpawnCategory());
        check("category.glow_squid", SpawnCategory.WATER_UNDERGROUND_CREATURE,
                EntityType.GLOW_SQUID.getSpawnCategory());
        check("category.cod", SpawnCategory.WATER_AMBIENT, EntityType.COD.getSpawnCategory());
        check("category.arrow", SpawnCategory.MISC, EntityType.ARROW.getSpawnCategory());
    }

    private static void attributes() {
        check("attributes.zombie", true, EntityType.ZOMBIE.hasDefaultAttributes());
        check("attributes.arrow", false, EntityType.ARROW.hasDefaultAttributes());
        Attributable zombie = EntityType.ZOMBIE.getDefaultAttributes();
        check("zombie.max_health", 20.0, zombie.getAttribute(Attribute.MAX_HEALTH).getBaseValue());
        check("zombie.attack_damage", 3.0, zombie.getAttribute(Attribute.ATTACK_DAMAGE).getBaseValue());
        check("zombie.follow_range", 35.0, zombie.getAttribute(Attribute.FOLLOW_RANGE).getBaseValue());
        check("zombie.armor", 2.0, zombie.getAttribute(Attribute.ARMOR).getBaseValue());
        check("zombie.movement_speed", 0.23F,
                (float) zombie.getAttribute(Attribute.MOVEMENT_SPEED).getBaseValue());
        check("zombie.value", 20.0, zombie.getAttribute(Attribute.MAX_HEALTH).getValue());
        check("zombie.flying_speed", true, zombie.getAttribute(Attribute.FLYING_SPEED) == null);
        Attributable enderman = EntityType.ENDERMAN.getDefaultAttributes();
        check("enderman.max_health", 40.0, enderman.getAttribute(Attribute.MAX_HEALTH).getBaseValue());
        check("enderman.attack_damage", 7.0, enderman.getAttribute(Attribute.ATTACK_DAMAGE).getBaseValue());
        check("enderman.follow_range", 64.0, enderman.getAttribute(Attribute.FOLLOW_RANGE).getBaseValue());
        AttributeInstance health = zombie.getAttribute(Attribute.MAX_HEALTH);
        check("readonly.base", "UnsupportedOperationException", thrown(() -> health.setBaseValue(1.0)));
        check("readonly.modifier", "UnsupportedOperationException", thrown(() -> health.addModifier(
                new AttributeModifier(new NamespacedKey("mt", "m"), 1.0, AttributeModifier.Operation.ADD_NUMBER))));
        check("readonly.register", "UnsupportedOperationException",
                thrown(() -> zombie.registerAttribute(Attribute.MAX_HEALTH)));
        check("readonly.untouched", 20.0, health.getBaseValue());
    }

    private static void offers() {
        ItemStack bow = new ItemStack(Material.BOW);
        int seed = 12345;
        int shelves = 15;
        Random random = new Random(seed);
        EnchantmentOffer[] rolled = EnchantmentOffer.rollEnchantmentOffers(bow, seed, shelves, 3);
        check("offers.length", 3, rolled.length);
        for (int row = 0; row < 3; row++) {
            int want = cost(random, row, shelves);
            if (want == 0) {
                check("offers.row" + row, true, rolled[row] == null);
                continue;
            }
            EnchantmentOffer offer = rolled[row];
            check("offers.row" + row + ".cost", want, offer == null ? -1 : offer.getCost());
            if (offer != null) {
                check("offers.row" + row + ".fits", true,
                        BOW_ENCHANTMENTS.contains(offer.getEnchantment().getKey().getKey())
                                && offer.getEnchantmentLevel() >= 1 && offer.getEnchantmentLevel() <= 5);
                LINES.add("offers.row" + row + " " + offer.getEnchantment().getKey() + " "
                        + offer.getEnchantmentLevel() + " " + offer.getCost());
            }
        }
        EnchantmentOffer[] again = EnchantmentOffer.rollEnchantmentOffers(bow, seed, shelves, 3);
        check("offers.repeat", Arrays.toString(rolled), Arrays.toString(again));
        EnchantmentOffer[] stick = EnchantmentOffer.rollEnchantmentOffers(new ItemStack(Material.STICK), seed,
                shelves, 3);
        check("offers.stick", true, stick[0] == null && stick[1] == null && stick[2] == null);
    }

    private static void small() {
        check("criteria.jump", "minecraft.custom:minecraft.jump", Criteria.statistic(Statistic.JUMP).getName());
        check("criteria.play_time", "minecraft.custom:minecraft.play_time",
                Criteria.statistic(Statistic.PLAY_ONE_MINUTE).getName());
        PersistentDataKey<String> key = PersistentDataKey.of(new NamespacedKey("mt", "tag"),
                PersistentDataType.STRING);
        check("pdk.key", "mt:tag", key.key().toString());
        check("pdk.type", PersistentDataType.STRING, key.dataType());
        PersistentDataKey<Integer> plain = PersistentDataKey.of(Key.key("other", "n"), PersistentDataType.INTEGER);
        check("pdk.plain", "other:n", plain.key().toString());
    }

    private static void components(CommandSender sender) throws Exception {
        if (!(sender instanceof Player player)) {
            return;
        }
        String name = player.getName();
        Component self = PaperComponents.resolveWithContext(Component.selector("@s"), player, null, true);
        check("resolve.selector", name, plain(self));
        Component all = PaperComponents.resolveWithContext(Component.selector("@a"), player, null, true);
        check("resolve.all", name, plain(all));
        Component text = PaperComponents.resolveWithContext(
                Component.text("hi ").append(Component.selector("@s")), player, null, true);
        check("resolve.tree", "hi " + name, plain(text));
        Component arg = PaperComponents.resolveWithContext(
                Component.translatable("chat.type.text", Component.selector("@s"), Component.text("x")), player,
                null, true);
        check("resolve.translatable_arg", name, plain(((TranslatableComponent) arg)
                .arguments().get(0).asComponent()));
        Objective objective = Bukkit.getScoreboardManager().getMainScoreboard().getObjective("mt_internal");
        if (objective == null) {
            objective = Bukkit.getScoreboardManager().getMainScoreboard().registerNewObjective("mt_internal",
                    Criteria.DUMMY, Component.text("mt"));
        }
        objective.getScore(name).setScore(7);
        Component score = PaperComponents.resolveWithContext(
                Component.score("@s", "mt_internal"), player, null, true);
        check("resolve.score", "7", plain(score));
        Component star = PaperComponents.resolveWithContext(Component.score("*", "mt_internal"), player, player,
                true);
        check("resolve.score_star", "7", plain(star));
        Component none = PaperComponents.resolveWithContext(Component.score("nobody_here", "mt_internal"), player,
                null, true);
        check("resolve.score_unset", "", plain(none));
        Component noSender = PaperComponents.resolveWithContext(Component.selector("@s"), null, null, true);
        check("resolve.no_source", "", plain(noSender));
        check("resolve.nbt", "UnsupportedOperationException", thrown(() -> {
            try {
                PaperComponents.resolveWithContext(Component.blockNBT().nbtPath("x").pos(
                        BlockNBTComponent.Pos.fromString("0 0 0")).build(), player, null,
                        true);
            } catch (IOException e) {
                throw new IllegalStateException(e);
            }
        }));
    }

    /** Runs every check and tells the result in one line. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        LINES.clear();
        try {
            effects(sender);
            categories();
            attributes();
            offers();
            small();
            components(sender);
        } catch (Throwable e) {
            LINES.add("FAIL threw " + e);
        }
        sender.sendMessage("internalapi " + String.join(" | ", LINES));
    }
}
