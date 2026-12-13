package io.papermc.paper.command.brigadier.argument;

import com.mojang.brigadier.arguments.ArgumentType;
import dev.magnetite.bridge.command.Arguments;
import io.papermc.paper.command.brigadier.argument.predicate.BlockInWorldPredicate;
import io.papermc.paper.command.brigadier.argument.predicate.ItemStackPredicate;
import io.papermc.paper.command.brigadier.argument.range.DoubleRangeProvider;
import io.papermc.paper.command.brigadier.argument.range.IntegerRangeProvider;
import io.papermc.paper.command.brigadier.argument.resolvers.AngleResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.BlockPositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.ColumnBlockPositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.ColumnFinePositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.FinePositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.PlayerProfileListResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.RotationResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.selector.EntitySelectorArgumentResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.selector.PlayerSelectorArgumentResolver;
import io.papermc.paper.entity.LookAnchor;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import java.util.UUID;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.Style;
import net.kyori.adventure.text.format.TextColor;
import org.bukkit.GameMode;
import org.bukkit.HeightMap;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.block.BlockState;
import org.bukkit.block.structure.Mirror;
import org.bukkit.block.structure.StructureRotation;
import org.bukkit.inventory.ItemStack;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.DisplaySlot;

/** Paper ArgumentTypes service. */
public final class MagnetiteArgumentProvider implements VanillaArgumentProvider {

    /** Creates the service. Called by the service loader. */
    public MagnetiteArgumentProvider() {
    }

    @Override
    public ArgumentType<EntitySelectorArgumentResolver> entity() {
        return Arguments.as("minecraft:entity", Arguments.entity(), (byte) 1);
    }

    @Override
    public ArgumentType<PlayerSelectorArgumentResolver> player() {
        return Arguments.as("minecraft:entity", Arguments.player(), (byte) 3);
    }

    @Override
    public ArgumentType<EntitySelectorArgumentResolver> entities() {
        return Arguments.as("minecraft:entity", Arguments.entities(), (byte) 0);
    }

    @Override
    public ArgumentType<PlayerSelectorArgumentResolver> players() {
        return Arguments.as("minecraft:entity", Arguments.players(), (byte) 2);
    }

    @Override
    public ArgumentType<PlayerProfileListResolver> playerProfiles() {
        return Arguments.as("minecraft:game_profile", Arguments.playerProfiles());
    }

    @Override
    public ArgumentType<BlockPositionResolver> blockPosition() {
        return Arguments.as("minecraft:block_pos", Arguments.blockPosition());
    }

    @Override
    public ArgumentType<ColumnBlockPositionResolver> columnBlockPosition() {
        return Arguments.as("minecraft:column_pos", Arguments.columnBlockPosition());
    }

    @Override
    public ArgumentType<FinePositionResolver> finePosition(boolean centerIntegers) {
        return Arguments.as("minecraft:vec3", Arguments.finePosition(centerIntegers),
                (byte) (centerIntegers ? 1 : 0));
    }

    @Override
    public ArgumentType<ColumnFinePositionResolver> columnFinePosition(boolean centerIntegers) {
        return Arguments.as("minecraft:vec2", Arguments.columnFinePosition(centerIntegers),
                (byte) (centerIntegers ? 1 : 0));
    }

    @Override
    public ArgumentType<RotationResolver> rotation() {
        return Arguments.as("minecraft:rotation", Arguments.rotation());
    }

    @Override
    public ArgumentType<AngleResolver> angle() {
        return Arguments.as("minecraft:angle", Arguments.angle());
    }

    @Override
    public ArgumentType<AxisSet> axes() {
        return Arguments.as("minecraft:swizzle", Arguments.axes());
    }

    @Override
    public ArgumentType<BlockState> blockState() {
        return Arguments.as("minecraft:block_state", Arguments.blockState());
    }

    @Override
    public ArgumentType<BlockInWorldPredicate> blockInWorldPredicate() {
        return Arguments.as("minecraft:block_predicate", Arguments.blockInWorldPredicate());
    }

    @Override
    public ArgumentType<ItemStack> itemStack() {
        return Arguments.as("minecraft:item_stack", Arguments.itemStack());
    }

    @Override
    public ArgumentType<ItemStackPredicate> itemStackPredicate() {
        return Arguments.as("minecraft:item_predicate", Arguments.itemStackPredicate());
    }

    @Override
    public ArgumentType<NamedTextColor> namedColor() {
        return Arguments.as("minecraft:team_color", Arguments.namedColor());
    }

    @Override
    public ArgumentType<TextColor> hexColor() {
        return Arguments.as("minecraft:hex_color", Arguments.hexColor());
    }

    @Override
    public ArgumentType<Component> component() {
        return Arguments.as("minecraft:component", Arguments.component());
    }

    @Override
    public ArgumentType<Style> style() {
        return Arguments.as("minecraft:style", Arguments.style());
    }

    @Override
    public ArgumentType<SignedMessageResolver> signedMessage() {
        return Arguments.as("minecraft:message", Arguments.signedMessage());
    }

    @Override
    public ArgumentType<DisplaySlot> scoreboardDisplaySlot() {
        return Arguments.as("minecraft:scoreboard_slot", Arguments.scoreboardDisplaySlot());
    }

    @Override
    public ArgumentType<NamespacedKey> namespacedKey() {
        return Arguments.as("minecraft:resource_location", Arguments.namespacedKey());
    }

    @Override
    public ArgumentType<Key> key() {
        return Arguments.as("minecraft:resource_location", Arguments.key());
    }

    @Override
    public ArgumentType<IntegerRangeProvider> integerRange() {
        return Arguments.as("minecraft:int_range", Arguments.integerRange());
    }

    @Override
    public ArgumentType<DoubleRangeProvider> doubleRange() {
        return Arguments.as("minecraft:float_range", Arguments.doubleRange());
    }

    @Override
    public ArgumentType<World> world() {
        return Arguments.as("minecraft:dimension", Arguments.world());
    }

    @Override
    public ArgumentType<GameMode> gameMode() {
        return Arguments.as("minecraft:gamemode", Arguments.gameMode());
    }

    @Override
    public ArgumentType<HeightMap> heightMap() {
        return Arguments.as("minecraft:heightmap", Arguments.heightMap());
    }

    @Override
    public ArgumentType<UUID> uuid() {
        return Arguments.as("minecraft:uuid", Arguments.uuid());
    }

    @Override
    public ArgumentType<Criteria> objectiveCriteria() {
        return Arguments.as("minecraft:objective_criteria", Arguments.objectiveCriteria());
    }

    @Override
    public ArgumentType<LookAnchor> entityAnchor() {
        return Arguments.as("minecraft:entity_anchor", Arguments.entityAnchor());
    }

    @Override
    public ArgumentType<Integer> time(int minTicks) {
        // Bounds like the integer parser, a flags byte with only the minimum set, then the minimum.
        return Arguments.as("minecraft:time", Arguments.time(minTicks), (byte) 1, (byte) (minTicks >>> 24),
                (byte) (minTicks >>> 16), (byte) (minTicks >>> 8), (byte) minTicks);
    }

    @Override
    public ArgumentType<Mirror> templateMirror() {
        return Arguments.as("minecraft:template_mirror", Arguments.templateMirror());
    }

    @Override
    public ArgumentType<StructureRotation> templateRotation() {
        return Arguments.as("minecraft:template_rotation", Arguments.templateRotation());
    }

    @Override
    public <T> ArgumentType<TypedKey<T>> resourceKey(RegistryKey<T> registryKey) {
        // Vanilla dropped the resource_key parser and completes keys with the resource parser.
        return Arguments.as("minecraft:resource", Arguments.resourceKey(registryKey),
                Arguments.registryProperty(registryKey));
    }

    @Override
    public <T> ArgumentType<T> resource(RegistryKey<T> registryKey) {
        return Arguments.as("minecraft:resource", Arguments.resource(registryKey),
                Arguments.registryProperty(registryKey));
    }
}
