package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.inventory.ItemNames;
import dev.magnetite.bridge.server.Text;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.event.HoverEvent;
import org.bukkit.Bukkit;
import org.bukkit.entity.Entity;
import org.bukkit.entity.FallingBlock;
import org.bukkit.entity.Item;
import org.bukkit.entity.Player;
import org.bukkit.entity.Villager;
import org.bukkit.entity.minecart.CommandMinecart;
import org.bukkit.scoreboard.Team;

/** Names of entities. */
final class EntityNames {

    private EntityNames() {
    }

    /** The custom name or the name of what it is. */
    static Component name(Entity entity) {
        if (entity instanceof Player player) {
            return Component.text(player.getName());
        }
        Component custom = entity.customName();
        if (custom != null) {
            return custom;
        }
        String key = entity.getType().translationKey();
        if (entity instanceof Item item) {
            return item.getItemStack().isEmpty() ? Component.translatable(key) : ItemNames.of(item.getItemStack());
        }
        if (entity instanceof FallingBlock block) {
            return Component.translatable(key + "_type",
                    Component.translatable(block.getBlockData().getMaterial().getBlockTranslationKey()));
        }
        if (entity instanceof Villager villager) {
            return Component.translatable(key + "." + villager.getProfession().getKey().getKey());
        }
        return Component.translatable(key);
    }

    /** The name as English legacy text. */
    static String text(Entity entity) {
        return Text.toLegacy(sender(entity));
    }

    /** The name an entity runs commands with. */
    static Component sender(Entity entity) {
        return entity instanceof CommandMinecart && entity.customName() == null
                ? Component.text("@") : name(entity);
    }

    /** The name with its team and the details of the entity. */
    static Component display(Entity entity) {
        Component name = name(entity);
        String entry = entity instanceof Player player ? player.getName() : entity.getUniqueId().toString();
        Component shown = decorated(name, Bukkit.getScoreboardManager().getMainScoreboard().getEntryTeam(entry))
                .hoverEvent(HoverEvent.showEntity(entity.getType().getKey(), entity.getUniqueId(), name))
                .insertion(entry);
        return entity instanceof Player
                ? shown.clickEvent(ClickEvent.suggestCommand("/tell " + entry + " ")) : shown;
    }

    private static Component decorated(Component name, Team team) {
        if (team == null) {
            return name;
        }
        Component out = Component.text().append(team.prefix()).append(name).append(team.suffix()).build();
        return team.hasColor() ? out.color(team.color()) : out;
    }
}
