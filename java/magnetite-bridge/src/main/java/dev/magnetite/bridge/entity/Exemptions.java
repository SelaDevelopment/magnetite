package dev.magnetite.bridge.entity;

import java.util.AbstractSet;
import java.util.Iterator;
import java.util.LinkedHashSet;
import java.util.Set;
import java.util.UUID;
import org.jspecify.annotations.Nullable;

/** Entities that an entity collides with the other way around. */
final class Exemptions extends AbstractSet<UUID> {
    private final int entity;

    /** Creates the live set of an entity. */
    Exemptions(int entity) {
        this.entity = entity;
    }

    private Set<UUID> now() {
        Set<UUID> all = new LinkedHashSet<>();
        for (String id : MobState.text(entity, "exemptions").split(",")) {
            if (!id.isEmpty()) {
                all.add(UUID.fromString(id));
            }
        }
        return all;
    }

    @Override
    public boolean add(UUID other) {
        boolean added = !contains(other);
        MobState.put(entity, "exempt", other.toString());
        return added;
    }

    @Override
    public boolean remove(@Nullable Object other) {
        boolean known = contains(other);
        if (known) {
            MobState.put(entity, "unexempt", other.toString());
        }
        return known;
    }

    @Override
    public boolean contains(@Nullable Object other) {
        return now().contains(other);
    }

    @Override
    public Iterator<UUID> iterator() {
        Iterator<UUID> all = now().iterator();
        return new Iterator<>() {
            private @Nullable UUID last;

            @Override
            public boolean hasNext() {
                return all.hasNext();
            }

            @Override
            public UUID next() {
                UUID next = all.next();
                last = next;
                return next;
            }

            @Override
            public void remove() {
                if (last == null) {
                    throw new IllegalStateException();
                }
                Exemptions.this.remove(last);
                last = null;
            }
        };
    }

    @Override
    public int size() {
        return now().size();
    }
}
