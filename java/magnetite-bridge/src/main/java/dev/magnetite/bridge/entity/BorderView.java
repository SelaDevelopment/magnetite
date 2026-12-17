package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.MagnetiteWorldBorder;
import org.bukkit.WorldBorder;
import org.jspecify.annotations.Nullable;

/** The world border only one player sees. */
final class BorderView {

    private final int player;
    private final MagnetiteWorldBorder.Viewer viewer = this::send;
    private volatile @Nullable MagnetiteWorldBorder own;

    BorderView(int player) {
        this.player = player;
    }

    /** The border a plugin gave the player. */
    @Nullable WorldBorder border() {
        return own;
    }

    /** Shows a border to the player or the one of the world again. */
    synchronized void show(MagnetitePlayer who, @Nullable WorldBorder border) {
        MagnetiteWorldBorder next = (MagnetiteWorldBorder) border;
        if (next != null && !next.isVirtual() && !who.getWorld().equals(next.getWorld())) {
            throw new UnsupportedOperationException("Cannot set player world border to that of another world");
        }
        MagnetiteWorldBorder before = own;
        if (before != null) {
            before.removeViewer(viewer);
        }
        MagnetiteWorldBorder shown;
        if (next == null || !next.isVirtual()) {
            own = null;
            shown = (MagnetiteWorldBorder) who.getWorld().getWorldBorder();
        } else {
            own = next;
            shown = next;
            next.addViewer(viewer);
        }
        for (int part = MagnetiteWorldBorder.SIZE; part <= MagnetiteWorldBorder.WARNING_DISTANCE; part++) {
            send(shown, part);
        }
    }

    private void send(MagnetiteWorldBorder border, int part) {
        Wire.Writer w = new Wire.Writer().i32(part);
        switch (part) {
            case MagnetiteWorldBorder.SIZE -> w.i64(PlayerHost.bits(border.lerpTarget()));
            case MagnetiteWorldBorder.LERP -> w.i64(PlayerHost.bits(border.getSize()))
                    .i64(PlayerHost.bits(border.lerpTarget())).i64(border.lerpTicks());
            case MagnetiteWorldBorder.CENTER -> w.i64(PlayerHost.bits(border.getCenter().getX()))
                    .i64(PlayerHost.bits(border.getCenter().getZ()));
            case MagnetiteWorldBorder.WARNING_TIME -> w.i32(border.getWarningTimeTicks());
            default -> w.i32(border.getWarningDistance());
        }
        PlayerHost.client(player, PlayerHost.C_BORDER, w);
    }
}
