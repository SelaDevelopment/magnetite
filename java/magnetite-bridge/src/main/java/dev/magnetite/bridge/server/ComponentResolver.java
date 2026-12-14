package dev.magnetite.bridge.server;

import com.mojang.brigadier.StringReader;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.exceptions.SimpleCommandExceptionType;
import dev.magnetite.bridge.command.ComponentMessages;
import dev.magnetite.bridge.command.Selector;
import dev.magnetite.bridge.command.SourceStack;
import io.papermc.paper.scoreboard.numbers.FixedFormat;
import io.papermc.paper.scoreboard.numbers.NumberFormat;
import io.papermc.paper.scoreboard.numbers.StyledFormat;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.NBTComponent;
import net.kyori.adventure.text.ScoreComponent;
import net.kyori.adventure.text.SelectorComponent;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.TranslationArgument;
import net.kyori.adventure.text.event.HoverEvent;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.Style;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Entity;
import org.bukkit.scoreboard.Objective;
import org.bukkit.scoreboard.Score;
import org.bukkit.scoreboard.Scoreboard;
import org.bukkit.scoreboard.Team;
import org.jspecify.annotations.Nullable;

/** Resolves selector and score components over the bridge selector. */
final class ComponentResolver {

    private static final int DEPTH_LIMIT = 100;
    private static final SimpleCommandExceptionType NOT_SINGLE = new SimpleCommandExceptionType(
            new ComponentMessages.ComponentMessage(Component.translatable("argument.entity.toomany")));

    private final @Nullable CommandSender sender;
    private final @Nullable Entity subject;
    private final boolean bypassPermissions;
    private final @Nullable SourceStack source;

    private ComponentResolver(@Nullable CommandSender sender, @Nullable Entity subject, boolean bypassPermissions) {
        this.sender = sender;
        this.bypassPermissions = bypassPermissions;
        this.source = sender == null ? null : SourceStack.of(sender);
        this.subject = subject != null ? subject : source == null ? null : source.executor();
    }

    /** Resolves a component for a sender, where the scoreboard subject stands in for the star score name. */
    static Component resolve(Component component, @Nullable CommandSender sender, @Nullable Entity subject,
            boolean bypassPermissions) throws IOException {
        try {
            return new ComponentResolver(sender, subject, bypassPermissions).resolve(component, 0);
        } catch (CommandSyntaxException e) {
            throw new IOException(e);
        }
    }

    private Component resolve(Component component, int depth) throws CommandSyntaxException {
        if (depth > DEPTH_LIMIT) {
            return component;
        }
        Component result = switch (component) {
            case SelectorComponent selector -> selector(selector, depth + 1);
            case ScoreComponent score -> score(score);
            case NBTComponent<?> nbt -> throw new UnsupportedOperationException(
                    "Magnetite cannot resolve nbt components, the Rust text has no nbt content");
            case TranslatableComponent translatable -> translatable(translatable, depth + 1);
            default -> component.children(List.of()).style(Style.empty());
        };
        List<Component> children = new ArrayList<>(result.children());
        for (Component child : component.children()) {
            children.add(resolve(child, depth + 1));
        }
        Style own = hover(component.style(), depth);
        return result.children(children).style(result.style().merge(own));
    }

    private Style hover(Style style, int depth) throws CommandSyntaxException {
        HoverEvent<?> event = style.hoverEvent();
        if (event != null && event.action() == HoverEvent.Action.SHOW_TEXT && event.value() instanceof Component text) {
            return style.hoverEvent(HoverEvent.showText(resolve(text, depth + 1)));
        }
        return style;
    }

    private Component translatable(TranslatableComponent component, int depth) throws CommandSyntaxException {
        List<TranslationArgument> arguments = new ArrayList<>(component.arguments().size());
        for (TranslationArgument argument : component.arguments()) {
            arguments.add(argument.value() instanceof Component inner
                    ? TranslationArgument.component(resolve(inner, depth)) : argument);
        }
        return Component.translatable(component.key(), Style.empty()).fallback(component.fallback())
                .arguments(arguments);
    }

    private @Nullable Component separator(@Nullable Component separator, int depth) throws CommandSyntaxException {
        return separator == null ? null : resolve(separator, depth);
    }

    private List<Entity> find(String pattern) throws CommandSyntaxException {
        StringReader reader = new StringReader(pattern);
        Selector parsed = Selector.parse(reader);
        if (reader.canRead()) {
            throw new IllegalArgumentException("Could not parse selector " + pattern + ", trailing input");
        }
        return parsed.find(source.sender(), source.location(), source.executor(), bypassPermissions);
    }

    private Component selector(SelectorComponent component, int depth) throws CommandSyntaxException {
        if (source == null) {
            return Component.empty();
        }
        Component separator = separator(component.separator(), depth);
        List<Component> names = new ArrayList<>();
        for (Entity entity : find(component.pattern())) {
            names.add(display(entity));
        }
        return join(names, separator);
    }

    // The default separator is a gray comma.
    private static Component join(List<Component> values, @Nullable Component separator) {
        if (values.isEmpty()) {
            return Component.empty();
        }
        if (values.size() == 1) {
            return values.getFirst();
        }
        Component between = separator != null ? separator : Component.text(", ", NamedTextColor.GRAY);
        Component result = Component.empty();
        boolean first = true;
        for (Component value : values) {
            if (!first) {
                result = result.append(between);
            }
            result = result.append(value);
            first = false;
        }
        return result;
    }

    // The team formats the name, with the entity hover and the uuid as insertion.
    private static Component display(Entity entity) {
        Component name = entity.name();
        Team team = Bukkit.getScoreboardManager().getMainScoreboard().getEntityTeam(entity);
        if (team != null) {
            Component formatted = Component.empty().append(team.prefix()).append(name).append(team.suffix());
            name = team.hasColor() ? formatted.color(team.color()) : formatted;
        }
        return name.hoverEvent(HoverEvent.showEntity(entity.getType().getKey(), entity.getUniqueId(), entity.name()))
                .insertion(entity.getUniqueId().toString());
    }

    private Component score(ScoreComponent component) throws CommandSyntaxException {
        if (source == null) {
            return Component.empty();
        }
        String holder = holder(component.name());
        Scoreboard scoreboard = Bukkit.getScoreboardManager().getMainScoreboard();
        Objective objective = scoreboard.getObjective(component.objective());
        if (objective == null) {
            return Component.empty();
        }
        Score score = objective.getScore(holder);
        if (!score.isScoreSet()) {
            return Component.empty();
        }
        NumberFormat format = score.numberFormat() != null ? score.numberFormat() : objective.numberFormat();
        Component plain = Component.text(score.getScore());
        return switch (format) {
            case null -> plain;
            case FixedFormat fixed -> fixed.component();
            case StyledFormat styled -> plain.style(styled.style());
            default -> Component.empty();
        };
    }

    // A name that selects one entity scores that entity, the star scores the subject, anything else is a plain name.
    private String holder(String name) throws CommandSyntaxException {
        List<Entity> found;
        try {
            found = find(name);
        } catch (IllegalArgumentException e) {
            found = List.of();
        } catch (CommandSyntaxException e) {
            if (name.startsWith("@")) {
                throw e;
            }
            found = List.of();
        }
        if (found.size() > 1) {
            throw NOT_SINGLE.create();
        }
        if (found.isEmpty()) {
            return name.equals("*") && subject != null ? subject.getScoreboardEntryName() : name;
        }
        return found.getFirst().getScoreboardEntryName();
    }
}
