package dev.magnetite.testplugin;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.event.player.PlayerClientOptionsChangeEvent;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.bukkit.entity.Projectile;
import org.bukkit.event.entity.EntityAirChangeEvent;
import org.bukkit.event.entity.EntityBreakDoorEvent;
import org.bukkit.event.entity.EntityBreedEvent;
import org.bukkit.event.entity.EntityDamageByEntityEvent;
import org.bukkit.event.entity.EntityDeathEvent;
import org.bukkit.event.entity.EntityTameEvent;
import org.bukkit.event.entity.EntityTeleportEvent;
import org.bukkit.event.entity.EntityTransformEvent;
import org.bukkit.event.entity.ExplosionPrimeEvent;
import org.bukkit.event.entity.ProjectileLaunchEvent;
import org.bukkit.event.entity.SlimeSplitEvent;
import org.bukkit.event.entity.VillagerAcquireTradeEvent;
import org.bukkit.event.player.PlayerExpCooldownChangeEvent;
import org.bukkit.block.Block;
import org.bukkit.command.CommandSender;
import org.bukkit.event.EventHandler;
import org.bukkit.event.EventPriority;
import org.bukkit.event.Listener;
import org.bukkit.event.block.BlockFadeEvent;
import org.bukkit.event.block.BlockIgniteEvent;
import org.bukkit.event.block.BlockPhysicsEvent;
import org.bukkit.event.entity.EntityPotionEffectEvent;
import org.bukkit.event.entity.ItemSpawnEvent;
import org.bukkit.event.vehicle.VehicleCreateEvent;
import org.bukkit.event.weather.LightningStrikeEvent;
import org.bukkit.event.weather.WeatherChangeEvent;
import org.bukkit.plugin.Plugin;

/** Listeners for the world hook events behind the mt hooks command. */
final class HookChecks implements Listener {

    private static final List<String> SEEN = new CopyOnWriteArrayList<>();
    private static boolean registered;
    private static boolean lifeRegistered;

    private static String at(Block b) {
        return b.getX() + " " + b.getY() + " " + b.getZ();
    }

    /** Runs a hooks subcommand, on registers the listeners and anything else dumps the records. */
    static void run(Plugin plugin, CommandSender sender, String[] args) {
        if (args.length > 1 && args[1].equals("on")) {
            if (!registered) {
                Bukkit.getPluginManager().registerEvents(new HookChecks(), plugin);
                registered = true;
            }
            SEEN.clear();
            sender.sendMessage("hooks on");
            return;
        }
        if (args.length > 1 && args[1].equals("life")) {
            if (!lifeRegistered) {
                Bukkit.getPluginManager().registerEvents(new Life(), plugin);
                lifeRegistered = true;
            }
            SEEN.clear();
            sender.sendMessage("hooks life");
            return;
        }
        if (args.length > 1 && args[1].equals("cooldown") && sender instanceof Player p) {
            p.setExpCooldown(7);
            sender.sendMessage("cooldown " + p.getExpCooldown());
            return;
        }
        if (args.length > 1 && args[1].equals("options") && sender instanceof Player p) {
            sender.sendMessage("options " + p.getClientOption(ClientOption.MAIN_HAND) + " "
                    + p.getClientOption(ClientOption.PARTICLE_VISIBILITY) + " "
                    + p.getClientOption(ClientOption.VIEW_DISTANCE) + " "
                    + p.getClientOption(ClientOption.SKIN_PARTS).getRaw() + " "
                    + p.getClientOption(ClientOption.CHAT_VISIBILITY) + " "
                    + p.getClientOption(ClientOption.TEXT_FILTERING_ENABLED));
            return;
        }
        sender.sendMessage("hooks " + String.join(" | ", SEEN));
        SEEN.clear();
    }

    /** Keeps fire that would go out. */
    @EventHandler
    public void onFade(BlockFadeEvent event) {
        if (event.getBlock().getType() == Material.FIRE) {
            SEEN.add("fade fire " + at(event.getBlock()) + " to " + event.getNewState().getType());
            event.setCancelled(true);
        }
    }

    /** Stops every fire from lighting. */
    @EventHandler
    public void onIgnite(BlockIgniteEvent event) {
        SEEN.add("ignite " + event.getCause() + " " + at(event.getBlock()));
        event.setCancelled(true);
    }

    /** Watches lamp updates, at monitor priority so the updates come in the tick batch. */
    @EventHandler(priority = EventPriority.MONITOR)
    public void onPhysics(BlockPhysicsEvent event) {
        if (event.getChangedType() == Material.REDSTONE_LAMP) {
            SEEN.add("physics lamp " + at(event.getBlock()) + " from " + at(event.getSourceBlock()));
        }
    }

    /** Keeps the weather clear. */
    @EventHandler
    public void onWeather(WeatherChangeEvent event) {
        SEEN.add("weather " + event.toWeatherState() + " " + event.getCause());
        event.setCancelled(true);
    }

    /** Stops speed effects and records the others. */
    @EventHandler
    public void onEffect(EntityPotionEffectEvent event) {
        String type = event.getModifiedType().getKey().getKey();
        SEEN.add("effect " + event.getAction() + " " + event.getCause() + " " + type);
        event.setCancelled(type.equals("speed"));
    }

    /** Stops every new vehicle. */
    @EventHandler
    public void onVehicleCreate(VehicleCreateEvent event) {
        SEEN.add("vehicle create " + event.getVehicle().getType());
        event.setCancelled(true);
    }

    /** Records lightning strikes and lets them happen. */
    @EventHandler
    public void onLightning(LightningStrikeEvent event) {
        SEEN.add("lightning " + event.getCause());
    }

    /** Turns spawned dirt items into diamonds. */
    @EventHandler
    public void onItemSpawn(ItemSpawnEvent event) {
        org.bukkit.inventory.ItemStack stack = event.getEntity().getItemStack();
        SEEN.add("item " + stack.getType());
        if (stack.getType() == Material.DIRT) {
            event.getEntity().setItemStack(new org.bukkit.inventory.ItemStack(Material.DIAMOND, stack.getAmount()));
        }
    }

    /** Listeners of the life events behind the mt hooks life command. */
    static final class Life implements Listener {

        private static String name(World w) {
            return w == null ? "none" : w.getName();
        }

        /** Lets a baby come but takes its experience away. */
        @EventHandler
        public void onBreed(EntityBreedEvent event) {
            SEEN.add("breed " + event.getEntity().getType() + " exp " + (event.getExperience() > 0));
            event.setExperience(0);
        }

        /** Stops every tame. */
        @EventHandler
        public void onTame(EntityTameEvent event) {
            SEEN.add("tame " + event.getEntity().getType() + " by " + event.getOwner().getName());
            event.setCancelled(true);
        }

        /** Stops every explosive. */
        @EventHandler
        public void onPrime(ExplosionPrimeEvent event) {
            SEEN.add("prime " + event.getEntity().getType() + " " + event.getRadius() + " " + event.getFire());
            event.setCancelled(true);
        }

        /** Keeps the air of cods. */
        @EventHandler
        public void onAir(EntityAirChangeEvent event) {
            if (event.getEntity().getType() == EntityType.COD) {
                String line = "air COD " + event.getAmount();
                if (!SEEN.contains(line)) {
                    SEEN.add(line);
                }
                event.setCancelled(true);
            }
        }

        /** Stops new villager offers. */
        @EventHandler
        public void onTrade(VillagerAcquireTradeEvent event) {
            String line = "acquire " + event.getEntity().getType();
            if (!SEEN.contains(line)) {
                SEEN.add(line);
            }
            event.setCancelled(true);
        }

        /** Splits every slime into one. */
        @EventHandler
        public void onSplit(SlimeSplitEvent event) {
            SEEN.add("split " + event.getEntity().getType());
            event.setCount(1);
        }

        /** Keeps every door a mob would break. */
        @EventHandler
        public void onDoor(EntityBreakDoorEvent event) {
            SEEN.add("door " + event.getBlock().getType() + " to " + event.getTo() + " by "
                    + event.getEntity().getType());
            event.setCancelled(true);
        }

        private static String type(Object entity) {
            return entity instanceof Entity e ? e.getType().toString() : "none";
        }

        /** Records who dealt a hit and who is behind it. */
        @EventHandler
        public void onHit(EntityDamageByEntityEvent event) {
            Object shooter = event.getDamager() instanceof Projectile p ? p.getShooter() : null;
            SEEN.add("hit " + type(event.getEntity()) + " by " + type(event.getDamager()) + " " + event.getCause()
                    + " behind " + type(event.getDamageSource().getCausingEntity()) + " shot by " + type(shooter));
        }

        /** Records what killed a mob. */
        @EventHandler
        public void onDeath(EntityDeathEvent event) {
            SEEN.add("death " + event.getEntity().getType() + " by "
                    + type(event.getDamageSource().getDirectEntity()));
        }

        /** Records transformations. */
        @EventHandler
        public void onTransform(EntityTransformEvent event) {
            SEEN.add("transform " + event.getTransformReason() + " " + event.getTransformedEntities().size());
        }

        /** Keeps entities in their world. */
        @EventHandler
        public void onTeleport(EntityTeleportEvent event) {
            if (event.getTo() != null && event.getTo().getWorld() != event.getFrom().getWorld()) {
                SEEN.add("teleport " + event.getEntity().getType() + " to " + name(event.getTo().getWorld()));
                event.setCancelled(true);
            }
        }

        /** Stops arrows. */
        @EventHandler
        public void onLaunch(ProjectileLaunchEvent event) {
            if (event.getEntity().getType() == EntityType.ARROW) {
                SEEN.add("launch ARROW");
                event.setCancelled(true);
            }
        }

        /** Records client options with the hand known before. */
        @EventHandler
        public void onOptions(PlayerClientOptionsChangeEvent event) {
            SEEN.add("options " + event.getLocale() + " " + event.getViewDistance() + " " + event.getMainHand() + " "
                    + event.getParticleVisibility() + " " + event.getSkinParts().getRaw() + " changed "
                    + event.hasMainHandChanged());
        }

        /** Raises a cooldown a plugin sets. */
        @EventHandler
        public void onCooldown(PlayerExpCooldownChangeEvent event) {
            if (event.getReason() == PlayerExpCooldownChangeEvent.ChangeReason.PLUGIN) {
                SEEN.add("cooldown PLUGIN " + event.getNewCooldown());
                event.setNewCooldown(9);
            }
        }
    }
}
