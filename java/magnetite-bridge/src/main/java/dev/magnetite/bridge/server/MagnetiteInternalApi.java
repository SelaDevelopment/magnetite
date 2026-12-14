package dev.magnetite.bridge.server;

import com.destroystokyo.paper.SkinParts;
import com.destroystokyo.paper.util.VersionFetcher;
import dev.magnetite.bridge.base.AbstractInternalApiBridge;
import dev.magnetite.bridge.entity.ClientOptions;
import dev.magnetite.bridge.entity.DefaultEntityAttributes;
import dev.magnetite.bridge.entity.EntityTypeFacts;
import dev.magnetite.bridge.entity.MagnetiteCombatEntry;
import dev.magnetite.bridge.entity.MagnetiteDamageEffect;
import dev.magnetite.bridge.entity.MagnetiteDamageSource;
import dev.magnetite.bridge.entity.SpeciesMannequin;
import dev.magnetite.bridge.entity.Statistics;
import dev.magnetite.bridge.inventory.ItemOps;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import dev.magnetite.bridge.lifecycle.LifecycleManager;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataKey;
import dev.magnetite.bridge.registry.KeyedGameRule;
import dev.magnetite.bridge.registry.KeyedProxyAccess;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import io.papermc.paper.entity.poi.PoiType;
import io.papermc.paper.persistence.PersistentDataKey;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventManager;
import io.papermc.paper.world.damagesource.CombatEntry;
import io.papermc.paper.world.damagesource.FallLocationType;
import java.io.IOException;
import java.util.Objects;
import java.util.Set;
import java.util.function.BooleanSupplier;
import java.util.function.Function;
import java.util.function.Predicate;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.flattener.ComponentFlattener;
import org.bukkit.GameRule;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Statistic;
import org.bukkit.attribute.Attributable;
import org.bukkit.block.Biome;
import org.bukkit.command.CommandSender;
import org.bukkit.damage.DamageEffect;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.enchantments.EnchantmentOffer;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Pose;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.java.JavaPlugin;
import org.jspecify.annotations.Nullable;

/** Paper internal bridge service. JavaPlugin needs it to build its lifecycle manager. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteInternalApi extends AbstractInternalApiBridge {

    /** Creates the service. Called by the service loader. */
    public MagnetiteInternalApi() {
    }

    @Override
    public LifecycleEventManager<Plugin> createPluginLifecycleEventManager(JavaPlugin plugin,
            BooleanSupplier registrationCheck) {
        return new LifecycleManager<>(plugin, registrationCheck);
    }

    /** A command requirement marked as restricted, which run command click events must confirm. */
    public record Restricted(Predicate<CommandSourceStack> predicate, boolean restricted)
            implements Predicate<CommandSourceStack> {
        @Override
        public boolean test(CommandSourceStack source) {
            return predicate.test(source);
        }
    }

    @Override
    public Predicate<CommandSourceStack> restricted(Predicate<CommandSourceStack> predicate, boolean restricted) {
        return new Restricted(predicate, restricted);
    }

    @Override
    public Predicate<CommandSourceStack> hasPermission(String permission) {
        return source -> source.getSender().hasPermission(permission);
    }

    /** A point of interest occupancy by its vanilla name. */
    record Occupancy(String name) implements PoiType.Occupancy {
    }

    @Override
    public PoiType.Occupancy createOccupancy(String name) {
        return new Occupancy(name);
    }

    @Override
    public VersionFetcher getVersionFetcher() {
        return new BuiltInCommands.Fetcher();
    }

    @Override
    public ItemStack deserializeItem(byte[] data) {
        return ItemOps.fromBytes(data);
    }

    @Override
    public ItemStack createEmptyStack() {
        return new MagnetiteItemStack(Material.AIR, 0);
    }

    @Override
    public <M, L> GameRule<L> legacyGameRuleBridge(GameRule<M> rule, Function<L, M> fromLegacyToModern,
            Function<M, L> toLegacyFromModern, Class<L> legacyClass) {
        return new KeyedGameRule<>(rule.getKey(), legacyClass, toLegacyFromModern.apply(rule.getDefaultValue()));
    }

    @Override
    public Biome constructLegacyCustomBiome() {
        return KeyedProxyAccess.customBiome();
    }

    @Override
    public DamageSource.Builder createDamageSourceBuilder(DamageType damageType) {
        return new MagnetiteDamageSource.Builder(damageType);
    }

    @Override
    public ComponentFlattener componentFlattener() {
        return ComponentFlattener.basic();
    }

    @Override
    public String getTranslationKey(EntityType type) {
        NamespacedKey key = type.getKey();
        return "entity." + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public SkinParts.Mutable allSkinParts() {
        return ClientOptions.allParts();
    }

    @Override
    public Set<Pose> validMannequinPoses() {
        return SpeciesMannequin.VALID_POSES;
    }

    @Override
    public ResolvableProfile defaultMannequinProfile() {
        return SpeciesMannequin.defaultProfile();
    }

    @Override
    public Component defaultMannequinDescription() {
        return SpeciesMannequin.defaultDescription();
    }

    // Only water counts without a climbable block.
    @Override
    public CombatEntry createCombatEntry(LivingEntity entity,
            DamageSource damageSource, float damage) {
        FallLocationType fall = entity.isInWater()
                ? FallLocationType.WATER : null;
        return createCombatEntry(damageSource, damage, fall, entity.getFallDistance());
    }

    @Override
    public CombatEntry createCombatEntry(DamageSource damageSource, float damage,
            @Nullable FallLocationType fallLocationType,
            float fallDistance) {
        return new MagnetiteCombatEntry(damageSource, damage, fallLocationType,
                fallDistance);
    }

    @Override
    public DamageEffect getDamageEffect(String key) {
        return Objects.requireNonNull(MagnetiteDamageEffect.byId(key),
                "No DamageEffect found for " + key + ". This is a bug.");
    }

    @Override
    public SpawnCategory getSpawnCategory(EntityType entityType) {
        EntityTypeFacts facts = entityType == EntityType.UNKNOWN ? null : EntityTypeFacts.of(entityType.getKey());
        if (facts == null) {
            throw new IllegalArgumentException("Unknown entity type " + entityType);
        }
        return facts.spawnCategory();
    }

    @Override
    public boolean hasDefaultEntityAttributes(NamespacedKey entityKey) {
        EntityTypeFacts facts = EntityTypeFacts.of(entityKey);
        return facts != null && facts.living();
    }

    @Override
    public Attributable getDefaultEntityAttributes(NamespacedKey entityKey) {
        EntityTypeFacts facts = EntityTypeFacts.of(entityKey);
        if (facts == null || !facts.living()) {
            throw new IllegalArgumentException("No default attributes for " + entityKey);
        }
        return new DefaultEntityAttributes(facts.attributes());
    }

    // A typed statistic is named after its own key.
    @Override
    public String getStatisticCriteriaKey(Statistic statistic) {
        if (statistic.getType() != Statistic.Type.UNTYPED) {
            return "minecraft.custom:minecraft." + statistic.getKey().getKey();
        }
        return "minecraft.custom:" + Statistics.customId(statistic).replace(':', '.');
    }

    @Override
    public Component resolveWithContext(Component component, @Nullable CommandSender context,
            @Nullable Entity scoreboardSubject, boolean bypassPermissions) throws IOException {
        return ComponentResolver.resolve(component, context, scoreboardSubject, bypassPermissions);
    }

    @Override
    public <C> PersistentDataKey<C> createPersistentDataKey(Key key, PersistentDataType<?, C> type) {
        NamespacedKey namespaced = key instanceof NamespacedKey own ? own : new NamespacedKey(key.namespace(), key.value());
        return new MagnetitePersistentDataKey<>(namespaced, type);
    }

    @Override
    public @Nullable EnchantmentOffer[] rollEnchantmentOffers(ItemStack targetStack, int seed, int bookshelfCount,
            int offerAmount) {
        return EnchantOffers.roll(targetStack, seed, bookshelfCount, offerAmount);
    }
}
