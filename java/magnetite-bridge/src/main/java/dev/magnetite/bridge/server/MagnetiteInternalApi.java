package dev.magnetite.bridge.server;

import dev.magnetite.bridge.base.AbstractInternalApiBridge;
import dev.magnetite.bridge.lifecycle.LifecycleManager;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventManager;
import dev.magnetite.bridge.entity.MagnetiteDamageSource;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import dev.magnetite.bridge.registry.KeyedGameRule;
import dev.magnetite.bridge.registry.KeyedProxyAccess;
import java.util.function.BooleanSupplier;
import java.util.function.Function;
import java.util.function.Predicate;
import net.kyori.adventure.text.flattener.ComponentFlattener;
import org.bukkit.GameRule;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.block.Biome;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.java.JavaPlugin;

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
    record Occupancy(String name) implements io.papermc.paper.entity.poi.PoiType.Occupancy {
    }

    @Override
    public io.papermc.paper.entity.poi.PoiType.Occupancy createOccupancy(String name) {
        return new Occupancy(name);
    }

    @Override
    public com.destroystokyo.paper.util.VersionFetcher getVersionFetcher() {
        return new BuiltInCommands.Fetcher();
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
    public com.destroystokyo.paper.SkinParts.Mutable allSkinParts() {
        return dev.magnetite.bridge.entity.ClientOptions.allParts();
    }

    @Override
    public java.util.Set<org.bukkit.entity.Pose> validMannequinPoses() {
        return dev.magnetite.bridge.entity.SpeciesMannequin.VALID_POSES;
    }

    @Override
    public io.papermc.paper.datacomponent.item.ResolvableProfile defaultMannequinProfile() {
        return dev.magnetite.bridge.entity.SpeciesMannequin.defaultProfile();
    }

    @Override
    public net.kyori.adventure.text.Component defaultMannequinDescription() {
        return dev.magnetite.bridge.entity.SpeciesMannequin.defaultDescription();
    }

    // Like getCurrentFallLocation, only water counts without a climbable block.
    @Override
    public io.papermc.paper.world.damagesource.CombatEntry createCombatEntry(org.bukkit.entity.LivingEntity entity,
            DamageSource damageSource, float damage) {
        io.papermc.paper.world.damagesource.FallLocationType fall = entity.isInWater()
                ? io.papermc.paper.world.damagesource.FallLocationType.WATER : null;
        return createCombatEntry(damageSource, damage, fall, entity.getFallDistance());
    }

    @Override
    public io.papermc.paper.world.damagesource.CombatEntry createCombatEntry(DamageSource damageSource, float damage,
            io.papermc.paper.world.damagesource.@org.jspecify.annotations.Nullable FallLocationType fallLocationType,
            float fallDistance) {
        return new dev.magnetite.bridge.entity.MagnetiteCombatEntry(damageSource, damage, fallLocationType,
                fallDistance);
    }
}
