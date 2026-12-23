package dev.magnetite.bridge.vanilla;

import com.mojang.brigadier.context.CommandContext;
import com.mojang.brigadier.suggestion.Suggestions;
import com.mojang.brigadier.suggestion.SuggestionsBuilder;
import java.util.Collection;
import java.util.List;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.function.Predicate;
import java.util.stream.Stream;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.ParseContext;
import net.minecraft.commands.suggestions.SuggestionContext;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec3;
import org.jspecify.annotations.Nullable;

/** Gives the arguments of Minecraft the context they expect in place of a command source. */
public final class CommandContexts {

    private CommandContexts() {
    }

    /** Returns what an argument parses with. */
    public static Object parsing(Object source) {
        return source instanceof CommandSourceStack stack ? ParseContext.of(stack) : source;
    }

    /** Returns the context an argument suggests with. */
    @SuppressWarnings("unchecked")
    public static CommandContext<?> suggesting(CommandContext<?> context) {
        return context.getSource() instanceof CommandSourceStack stack
                ? ((CommandContext<Object>) context).copyFor(new Typed(stack)) : context;
    }

    /** A source whose command is still typed. */
    private record Typed(CommandSourceStack stack) implements SuggestionContext {

        @Override
        public PermissionSet permissions() {
            return stack.permissions();
        }

        @Override
        public FeatureFlagSet enabledFeatures() {
            return stack.enabledFeatures();
        }

        @Override
        public Collection<String> onlinePlayerNames() {
            return List.of(server().getPlayerNames());
        }

        @Override
        public Collection<String> allTeams() {
            return server().getScoreboard().getTeamNames();
        }

        @Override
        public Stream<Identifier> availableSounds() {
            return BuiltInRegistries.SOUND_EVENT.keySet().stream();
        }

        @Override
        public Stream<Identifier> availablePostEffects() {
            return Stream.empty();
        }

        @Override
        public MinecraftServer server() {
            return stack.getServer();
        }

        @Override
        public Level level() {
            return stack.getLevel();
        }

        @Override
        public Set<ResourceKey<Level>> levels() {
            return server().levelKeys();
        }

        @Override
        public @Nullable Entity entity() {
            return stack.getEntity();
        }

        @Override
        public Vec3 position() {
            return stack.getPosition();
        }

        @Override
        public HolderLookup.Provider holderLookups() {
            return server().reloadableRegistries().lookup().filterFeatures(enabledFeatures());
        }

        @Override
        public CompletableFuture<Suggestions> suggestObjectiveNames(CommandContext<?> context,
                SuggestionsBuilder builder) {
            return SuggestionContext.suggest(server().getScoreboard().getObjectiveNames(), builder);
        }

        @Override
        public CompletableFuture<Suggestions> customSuggestion(CommandContext<?> context) {
            return Suggestions.empty();
        }

        @Override
        public <E> CompletableFuture<Suggestions> suggestRegistryElements(CommandContext<?> context,
                ResourceKey<? extends Registry<? extends E>> key, ElementSuggestionType type,
                SuggestionsBuilder builder, Predicate<E> wanted) {
            holderLookups().lookup(key).ifPresent(
                    elements -> this.<E>suggestRegistryElements(elements, type, builder, wanted));
            return builder.buildFuture();
        }
    }
}
