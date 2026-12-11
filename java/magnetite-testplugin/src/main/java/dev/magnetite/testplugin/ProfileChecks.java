package dev.magnetite.testplugin;

import com.destroystokyo.paper.profile.PlayerProfile;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import java.util.concurrent.TimeUnit;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.bukkit.command.CommandSender;

/** Name lookups of offline players and profiles through the name cache, behind mt profiles. */
final class ProfileChecks {

    private ProfileChecks() {
    }

    private static String id(OfflinePlayer player) {
        return player == null ? "null" : player.getUniqueId() + " " + player.getName();
    }

    /** Runs the checks. */
    static void run(CommandSender sender) {
        try {
            sender.sendMessage("prof cached before " + id(Bukkit.getOfflinePlayerIfCached("ItsRishon")));
            sender.sendMessage("prof offline " + id(Bukkit.getOfflinePlayer("ITSRISHON")));
            sender.sendMessage("prof cached after " + id(Bukkit.getOfflinePlayerIfCached("itsrishon")));
            UUID offline = UUID.nameUUIDFromBytes("OfflinePlayer:NoSuchPlayer".getBytes(StandardCharsets.UTF_8));
            sender.sendMessage("prof unknown " + offline.equals(Bukkit.getOfflinePlayer("NoSuchPlayer").getUniqueId()));
            sender.sendMessage("prof uuid " + Bukkit.getPlayerUniqueId("ItsRishon"));
            PlayerProfile byName = Bukkit.createProfile("itsrishon");
            sender.sendMessage("prof complete " + byName.completeFromCache() + " " + byName.getId() + " " + byName.getName());
            PlayerProfile byId = Bukkit.createProfile(byName.getId(), null);
            sender.sendMessage("prof name " + byId.completeFromCache() + " " + byId.getName());
            PlayerProfile later = Bukkit.createProfile("ItsRishon");
            PlayerProfile updated = later.update().get(10, TimeUnit.SECONDS);
            sender.sendMessage("prof update " + (updated != later) + " " + updated.getId() + " " + later.getId());
            PlayerProfile skin = Bukkit.createProfile(byName.getId(), null);
            boolean complete = skin.complete(true);
            String textures = skin.getProperties().stream().filter(p -> p.getName().equals("textures"))
                    .map(p -> p.getValue() + " " + p.isSigned()).findFirst().orElse("none");
            sender.sendMessage("prof textures " + complete + " " + skin.getName() + " " + textures);
        } catch (Exception e) {
            sender.sendMessage("prof failed " + e);
        }
        sender.sendMessage("prof done");
    }
}
