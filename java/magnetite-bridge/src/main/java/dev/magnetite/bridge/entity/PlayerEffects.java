package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.StructureTemplates;
import io.papermc.paper.entity.PlayerPostEffects;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.SequencedCollection;
import net.kyori.adventure.key.Key;

/** The post effect shaders of a player, kept by Rust and sent like Paper. */
final class PlayerEffects implements PlayerPostEffects {

    private static final int POST_GET = 5;
    private static final int POST_SET = 6;
    private static final int POST_SEND = 7;

    private final MagnetitePlayer player;

    PlayerEffects(MagnetitePlayer player) {
        this.player = player;
    }

    private HostCall.Result call(Wire.Writer w) {
        HostCall.Result r = StructureTemplates.onServerThread(HostCall.ENTITY_STATE, 0, w.toBytes());
        if (r.code() == Abi.NOT_NOW) {
            throw new IllegalStateException("Post effects can only be changed on the server thread");
        }
        return r;
    }

    @Override
    public List<Key> values() {
        HostCall.Result r = call(new Wire.Writer().i32(POST_GET).i32(player.getEntityId()));
        if (!r.ok()) {
            return List.of();
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        List<Key> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            out.add(Key.key(in.text()));
        }
        return Collections.unmodifiableList(out);
    }

    @Override
    public boolean set(SequencedCollection<Key> postEffects) {
        Preconditions.checkArgument(postEffects != null, "postEffects cannot be null");
        Wire.Writer w = new Wire.Writer().i32(POST_SET).i32(player.getEntityId()).i32(postEffects.size());
        for (Key k : postEffects) {
            Preconditions.checkArgument(k != null, "post effect cannot be null");
            w.text(k.asString());
        }
        HostCall.Result r = call(w);
        return r.ok() && r.reader().i32() != 0;
    }

    @Override
    public boolean add(Key effect) {
        Preconditions.checkArgument(effect != null, "effect cannot be null");
        List<Key> now = new ArrayList<>(values());
        if (now.stream().anyMatch(k -> k.asString().equals(effect.asString()))) {
            return false;
        }
        now.add(effect);
        return set(now);
    }

    @Override
    public boolean remove(Key effect) {
        Preconditions.checkArgument(effect != null, "effect cannot be null");
        List<Key> now = new ArrayList<>(values());
        return now.removeIf(k -> k.asString().equals(effect.asString())) && set(now);
    }

    @Override
    public boolean clear() {
        return !values().isEmpty() && set(List.of());
    }

    @Override
    public void update() {
        call(new Wire.Writer().i32(POST_SEND).i32(player.getEntityId()));
    }
}
