// Magnetite class under the Paper name plugins look up. Not Paper or Mojang code.
package io.papermc.paper.adventure;

import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.vanilla.Components;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.bossbar.BossBar;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.minecraft.resources.Identifier;
import net.minecraft.world.BossEvent;
import net.minecraft.world.scores.TeamColor;
import org.jspecify.annotations.Nullable;

/** Converts between Adventure components and the Minecraft components. */
public final class PaperAdventure {

    private PaperAdventure() {
    }

    /** Converts an Adventure key. */
    public static Identifier asVanilla(Key key) {
        return Identifier.fromNamespaceAndPath(key.namespace(), key.value());
    }

    /** Converts a Minecraft identifier. */
    public static Key asAdventure(Identifier id) {
        return Key.key(id.getNamespace(), id.getPath());
    }

    /** Converts an Adventure component. */
    public static net.minecraft.network.chat.Component asVanilla(Component component) {
        return Components.parse(Text.toJson(component));
    }

    /** Converts an Adventure component that may be null. */
    public static net.minecraft.network.chat.@Nullable Component asVanillaNullable(@Nullable Component component) {
        return component == null ? null : asVanilla(component);
    }

    /** Converts Adventure components. */
    public static List<net.minecraft.network.chat.Component> asVanilla(List<? extends Component> components) {
        List<net.minecraft.network.chat.Component> out = new ArrayList<>(components.size());
        for (Component c : components) {
            out.add(asVanilla(c));
        }
        return out;
    }

    /** Converts a Minecraft component. */
    public static Component asAdventure(net.minecraft.network.chat.Component component) {
        return Text.fromJson(Components.write(component));
    }

    /** Converts Minecraft components. */
    public static ArrayList<Component> asAdventure(List<? extends net.minecraft.network.chat.Component> components) {
        ArrayList<Component> out = new ArrayList<>(components.size());
        for (net.minecraft.network.chat.Component c : components) {
            out.add(asAdventure(c));
        }
        return out;
    }

    /** Converts a named Adventure color. */
    public static TeamColor asVanilla(NamedTextColor color) {
        return TeamColor.byName(color.toString());
    }

    /** Converts a team color. */
    public static NamedTextColor asAdventure(TeamColor color) {
        return NamedTextColor.NAMES.valueOrThrow(color.getSerializedName());
    }

    /** Converts an Adventure boss bar color. */
    public static BossEvent.BossBarColor asVanilla(BossBar.Color color) {
        return switch (color) {
            case PINK -> BossEvent.BossBarColor.PINK;
            case BLUE -> BossEvent.BossBarColor.BLUE;
            case RED -> BossEvent.BossBarColor.RED;
            case GREEN -> BossEvent.BossBarColor.GREEN;
            case YELLOW -> BossEvent.BossBarColor.YELLOW;
            case PURPLE -> BossEvent.BossBarColor.PURPLE;
            case WHITE -> BossEvent.BossBarColor.WHITE;
        };
    }

    /** Converts an Adventure boss bar overlay. */
    public static BossEvent.BossBarOverlay asVanilla(BossBar.Overlay overlay) {
        return switch (overlay) {
            case PROGRESS -> BossEvent.BossBarOverlay.PROGRESS;
            case NOTCHED_6 -> BossEvent.BossBarOverlay.NOTCHED_6;
            case NOTCHED_10 -> BossEvent.BossBarOverlay.NOTCHED_10;
            case NOTCHED_12 -> BossEvent.BossBarOverlay.NOTCHED_12;
            case NOTCHED_20 -> BossEvent.BossBarOverlay.NOTCHED_20;
        };
    }
}
