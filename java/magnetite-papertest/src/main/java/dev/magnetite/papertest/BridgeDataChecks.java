package dev.magnetite.papertest;

import com.mojang.brigadier.builder.LiteralArgumentBuilder;
import com.mojang.brigadier.context.CommandContext;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.Commands;
import io.papermc.paper.command.brigadier.argument.ArgumentTypes;
import io.papermc.paper.command.brigadier.argument.SignedMessageResolver;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import net.kyori.adventure.chat.ChatType;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.advancement.Advancement;
import org.bukkit.advancement.AdvancementProgress;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Recipe;
import org.bukkit.inventory.ShapedRecipe;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.Plugin;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.Vector;

/** Commands that exercise entity state, player data, recipes and signed message arguments. */
final class BridgeDataChecks {

    private final Plugin plugin;
    private final NamespacedKey visits;
    private final NamespacedKey boost;
    private final NamespacedKey sticks;
    private volatile LivingEntity mob;

    BridgeDataChecks(Plugin plugin) {
        this.plugin = plugin;
        this.visits = new NamespacedKey(plugin, "visits");
        this.boost = new NamespacedKey(plugin, "boost");
        this.sticks = new NamespacedKey(plugin, "bridge_sticks");
    }

    private static int reply(CommandContext<CommandSourceStack> ctx, String text) {
        ctx.getSource().getSender().sendMessage(text);
        return 1;
    }

    private interface Check {
        String run(Player p) throws CommandSyntaxException;
    }

    private static LiteralArgumentBuilder<CommandSourceStack> sub(String name, Check check) {
        return Commands.literal(name).executes(ctx -> reply(ctx, check.run(ctx.getSource().getPlayerOrThrow())));
    }

    void register(Commands commands) {
        commands.register(Commands.literal("pdata")
                .then(sub("effect", p -> {
                    p.addPotionEffect(new PotionEffect(PotionEffectType.SPEED, 400, 1));
                    PotionEffect now = p.getPotionEffect(PotionEffectType.SPEED);
                    return "effect now=" + p.hasPotionEffect(PotionEffectType.SPEED) + " amp="
                            + (now == null ? -1 : now.getAmplifier());
                }))
                .then(sub("effects", p -> {
                    List<String> out = new ArrayList<>();
                    for (PotionEffect e : p.getActivePotionEffects()) {
                        out.add(e.getType().getKey().getKey() + ":" + e.getAmplifier());
                    }
                    p.removePotionEffect(PotionEffectType.SPEED);
                    return "effects " + String.join(",", out) + " after=" + p.hasPotionEffect(PotionEffectType.SPEED);
                }))
                .then(sub("attr", p -> {
                    AttributeInstance a = p.getAttribute(Attribute.MAX_HEALTH);
                    a.setBaseValue(30);
                    a.addModifier(new AttributeModifier(boost, 0.5, AttributeModifier.Operation.ADD_SCALAR,
                            EquipmentSlotGroup.ANY));
                    return "attr base=" + a.getBaseValue() + " value=" + a.getValue() + " mods=" + a.getModifiers().size();
                }))
                .then(sub("attrs", p -> {
                    AttributeInstance a = p.getAttribute(Attribute.MAX_HEALTH);
                    String line = "attrs base=" + a.getBaseValue() + " value=" + a.getValue()
                            + " mods=" + a.getModifiers().size() + " has=" + (a.getModifier(boost) != null);
                    a.removeModifier(boost);
                    a.setBaseValue(20);
                    return line;
                }))
                .then(sub("tag", p -> "tag added=" + p.addScoreboardTag("bridge_tag") + " has="
                        + p.getScoreboardTags().contains("bridge_tag") + " again=" + p.addScoreboardTag("bridge_tag")))
                .then(sub("tags", p -> "tags " + String.join(",", p.getScoreboardTags())))
                .then(sub("hurt", p -> {
                    p.damage(3.0);
                    return "hurt queued";
                }))
                .then(sub("health", p -> "health " + p.getHealth()))
                .then(sub("vel", p -> {
                    p.setVelocity(new Vector(0, 0.75, 0));
                    return "vel y=" + p.getVelocity().getY();
                }))
                .then(sub("mob", p -> {
                    Location at = p.getLocation().add(3, 0, 0);
                    LivingEntity zombie = (LivingEntity) p.getWorld().spawnEntity(at, EntityType.ZOMBIE);
                    zombie.addPotionEffect(new PotionEffect(PotionEffectType.SLOWNESS, 600, 2));
                    zombie.getAttribute(Attribute.MAX_HEALTH).setBaseValue(40);
                    zombie.damage(5.0, p);
                    mob = zombie;
                    return "mob spawned " + zombie.getType().getKey().getKey();
                }))
                .then(sub("mobcheck", p -> {
                    LivingEntity zombie = mob;
                    if (zombie == null) {
                        return "mobcheck none";
                    }
                    AttributeInstance max = zombie.getAttribute(Attribute.MAX_HEALTH);
                    AttributeInstance speed = zombie.getAttribute(Attribute.MOVEMENT_SPEED);
                    zombie.addScoreboardTag("bridge_mob");
                    String line = "mobcheck slow=" + zombie.hasPotionEffect(PotionEffectType.SLOWNESS)
                            + " max=" + (max == null ? -1 : max.getValue())
                            + " hurt=" + (zombie.getHealth() < 20)
                            + " speed=" + (speed != null && speed.getBaseValue() > 0)
                            + " tag=" + zombie.getScoreboardTags().contains("bridge_mob");
                    zombie.remove();
                    return line;
                }))
                .then(sub("pdcset", p -> {
                    PersistentDataContainer pdc = p.getPersistentDataContainer();
                    pdc.set(visits, PersistentDataType.INTEGER, 42);
                    pdc.set(new NamespacedKey(plugin, "tags"), PersistentDataType.LIST.strings(), List.of("a", "b"));
                    return "pdcset " + pdc.get(visits, PersistentDataType.INTEGER);
                }))
                .then(sub("pdcget", p -> {
                    PersistentDataContainer pdc = p.getPersistentDataContainer();
                    return "pdcget visits=" + pdc.get(visits, PersistentDataType.INTEGER) + " tags="
                            + pdc.get(new NamespacedKey(plugin, "tags"), PersistentDataType.LIST.strings());
                }))
                .then(sub("recipe", p -> {
                    ShapedRecipe r = new ShapedRecipe(sticks, new ItemStack(Material.STICK, 7));
                    r.shape("ab");
                    r.setIngredient('a', Material.OAK_LOG);
                    r.setIngredient('b', Material.DIRT);
                    boolean added = Bukkit.addRecipe(r);
                    boolean again = Bukkit.addRecipe(r);
                    Recipe got = Bukkit.getRecipe(sticks);
                    boolean discover = p.discoverRecipe(sticks);
                    return "recipe added=" + added + " again=" + again + " get=" + (got instanceof ShapedRecipe s
                            && s.getResult().getAmount() == 7) + " discover=" + discover;
                }))
                .then(sub("recipes", p -> {
                    int total = 0;
                    for (Iterator<Recipe> it = Bukkit.recipeIterator(); it.hasNext(); it.next()) {
                        total++;
                    }
                    return "recipes known=" + p.getDiscoveredRecipes().contains(sticks) + " many=" + (total > 500)
                            + " planks=" + (Bukkit.getRecipe(NamespacedKey.minecraft("oak_planks")) != null);
                }))
                .then(sub("unrecipe", p -> "unrecipe removed=" + Bukkit.removeRecipe(sticks) + " get="
                        + (Bukkit.getRecipe(sticks) != null)))
                .then(sub("adv", p -> {
                    Advancement a = Bukkit.getAdvancement(NamespacedKey.minecraft("story/mine_stone"));
                    if (a == null) {
                        return "adv missing";
                    }
                    AdvancementProgress progress = p.getAdvancementProgress(a);
                    boolean award = progress.awardCriteria("get_stone");
                    return "adv award=" + award + " done=" + progress.isDone() + " left="
                            + progress.getRemainingCriteria().size() + " title="
                            + PlainTextComponentSerializer.plainText().serialize(a.getDisplay().title())
                                    .replace(' ', '_');
                }))
                .then(sub("advcheck", p -> {
                    Advancement a = Bukkit.getAdvancement(NamespacedKey.minecraft("story/mine_stone"));
                    AdvancementProgress progress = p.getAdvancementProgress(a);
                    return "advcheck done=" + progress.isDone() + " date="
                            + (progress.getDateAwarded("get_stone") != null) + " parent="
                            + a.getParent().getKey() + " root=" + a.getRoot().getKey();
                }))
                .build(), "Bridge data checks", List.of());
        commands.register(Commands.literal("pmsg")
                .then(Commands.argument("message", ArgumentTypes.signedMessage())
                        .executes(ctx -> {
                            SignedMessageResolver resolver = ctx.getArgument("message", SignedMessageResolver.class);
                            CommandSourceStack source = ctx.getSource();
                            resolver.resolveSignedMessage("message", ctx).thenAccept(message -> {
                                ChatType.Bound bound = ChatType.CHAT.bind(source.getSender().name());
                                for (Player p : Bukkit.getOnlinePlayers()) {
                                    p.sendMessage(message, bound);
                                }
                                source.getSender().sendMessage("pmsg signed=" + (message.signature() != null)
                                        + " text=" + message.message().replace(' ', '_'));
                            });
                            return 1;
                        }))
                .build(), "Signed message test", List.of());
    }
}
