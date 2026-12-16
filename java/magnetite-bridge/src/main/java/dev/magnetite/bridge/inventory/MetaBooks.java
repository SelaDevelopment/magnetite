package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import net.kyori.adventure.inventory.Book;
import net.kyori.adventure.text.Component;
import org.bukkit.inventory.meta.BookMeta;
import org.jspecify.annotations.Nullable;

/** The calls of book metas. A written book holds texts and a writable one plain pages. */
@SuppressWarnings({"deprecation", "unchecked"})
final class MetaBooks {

    private static final String WRITTEN = "written_book_content";
    private static final String WRITABLE = "writable_book_content";
    private static final int PAGE_LENGTH = 1024;
    private static final int TITLE_LENGTH = 32;
    private static final int WRITABLE_PAGES = 100;
    private static final BookMeta.Generation[] GENERATIONS = BookMeta.Generation.values();

    private final Map<String, Object> raw;
    private final boolean written;

    private MetaBooks(Map<String, Object> raw, boolean written) {
        this.raw = raw;
        this.written = written;
    }

    /** Handles one call. */
    static @Nullable Object handle(Object self, Map<String, Object> raw, boolean written, String name, Object[] a) {
        return new MetaBooks(raw, written).call(self, name, a);
    }

    private Map<String, Object> content() {
        return ComponentAdapters.map(raw.get(written ? WRITTEN : WRITABLE));
    }

    private static @Nullable Object unwrap(@Nullable Object filterable) {
        return filterable instanceof Map<?, ?> m ? m.get("raw") : filterable;
    }

    private static Map<String, Object> wrap(Object value) {
        Map<String, Object> c = Nbt.compound();
        c.put("raw", value);
        return c;
    }

    // Changes one field and drops a content that says nothing.
    private void write(String field, @Nullable Object value) {
        Map<String, Object> c = content();
        MetaComponents.put(c, field, value);
        boolean empty = !written || title(c).isEmpty() && author(c).isEmpty() && !c.containsKey("generation");
        if (empty && !c.containsKey("pages")) {
            raw.remove(written ? WRITTEN : WRITABLE);
            return;
        }
        if (written) {
            c.putIfAbsent("title", wrap(""));
            c.putIfAbsent("author", "");
        }
        raw.put(written ? WRITTEN : WRITABLE, c);
    }

    private static String title(Map<String, Object> content) {
        return unwrap(content.get("title")) instanceof String s ? s : "";
    }

    private static String author(Map<String, Object> content) {
        return content.get("author") instanceof String s ? s : "";
    }

    private static @Nullable String orNull(String text) {
        return text.isEmpty() ? null : text;
    }

    // The pages as they are saved.
    private List<Object> pages() {
        List<Object> out = new ArrayList<>();
        for (Object page : ComponentAdapters.list(content().get("pages"))) {
            out.add(Objects.requireNonNullElse(unwrap(page), ""));
        }
        return out;
    }

    private void pages(List<Object> pages) {
        List<Object> out = new ArrayList<>();
        for (Object page : pages) {
            if (written || out.size() < WRITABLE_PAGES) {
                out.add(wrap(page));
            }
        }
        write("pages", out.isEmpty() ? null : out);
    }

    private Component shown(Object page) {
        return written ? MetaComponents.nbtToComponent(page) : Text.fromLegacy(String.valueOf(page));
    }

    private String plain(Object page) {
        return written ? Text.toLegacy(MetaComponents.nbtToComponent(page)) : String.valueOf(page);
    }

    private Object saved(@Nullable String page) {
        String text = page == null ? "" : page.substring(0, Math.min(page.length(), PAGE_LENGTH));
        return written ? MetaComponents.componentToNbt(MetaText.parse(text)) : text;
    }

    private Object saved(@Nullable Component page) {
        Component text = page == null ? Component.empty() : page;
        return written ? MetaComponents.componentToNbt(text) : saved(Text.toLegacy(text));
    }

    private Object savedAny(@Nullable Object page) {
        return page instanceof Component text ? saved(text) : saved((String) page);
    }

    private static List<Object> listOf(@Nullable Object pages) {
        return pages == null ? List.of() : pages instanceof Object[] array ? Arrays.asList(array) : (List<Object>) pages;
    }

    private static int checked(Object page, int count) {
        int number = (Integer) page;
        Preconditions.checkArgument(number > 0 && number <= count, "Invalid page number (%s)", number);
        return number - 1;
    }

    private @Nullable Object call(Object self, String name, Object[] a) {
        switch (name) {
            case "hasPages" -> {
                return !pages().isEmpty();
            }
            case "getPageCount" -> {
                return pages().size();
            }
            case "getPage" -> {
                List<Object> pages = pages();
                return plain(pages.get(checked(a[0], pages.size())));
            }
            case "getPages" -> {
                return pages().stream().map(this::plain).toList();
            }
            case "page", "setPage" -> {
                List<Object> pages = pages();
                int at = checked(a[0], pages.size());
                if (a.length == 1) {
                    return shown(pages.get(at));
                }
                pages.set(at, savedAny(a[1]));
                pages(pages);
                return null;
            }
            case "pages" -> {
                if (a.length == 0) {
                    return pages().stream().map(this::shown).toList();
                }
                pages(new ArrayList<>(listOf(a[0]).stream().map(this::savedAny).toList()));
                return self;
            }
            case "setPages" -> {
                pages(new ArrayList<>(listOf(a[0]).stream().map(this::savedAny).toList()));
                return null;
            }
            case "addPage", "addPages" -> {
                List<Object> pages = pages();
                listOf(a[0]).forEach(page -> pages.add(savedAny(page)));
                pages(pages);
                return null;
            }
            case "asBook" -> {
                return Book.book(Text.fromLegacy(title(content())), Text.fromLegacy(author(content())),
                        pages().stream().map(this::shown).toList());
            }
            case "spigot" -> {
                return new BookPages((BookMeta) self);
            }
            default -> {
                return signed(self, name, a);
            }
        }
    }

    // The title with the author and the generation.
    private @Nullable Object signed(Object self, String name, Object[] a) {
        switch (name) {
            case "hasTitle" -> {
                return !title(content()).isEmpty();
            }
            case "getTitle" -> {
                return orNull(title(content()));
            }
            case "setTitle" -> {
                String title = (String) a[0];
                if (title != null && title.length() > TITLE_LENGTH) {
                    return false;
                }
                if (written) {
                    write("title", title == null ? null : wrap(title));
                }
                return written;
            }
            case "title" -> {
                String title = title(content());
                if (a.length == 0) {
                    return title.isEmpty() ? null : Text.fromLegacy(title);
                }
                signed(self, "setTitle", new Object[] {a[0] == null ? null : Text.toLegacy((Component) a[0])});
                return self;
            }
            case "hasAuthor" -> {
                return !author(content()).isEmpty();
            }
            case "getAuthor" -> {
                return orNull(author(content()));
            }
            case "setAuthor" -> {
                if (written) {
                    write("author", a[0]);
                }
                return null;
            }
            case "author" -> {
                String author = author(content());
                if (a.length == 0) {
                    return author.isEmpty() ? null : Text.fromLegacy(author);
                }
                signed(self, "setAuthor", new Object[] {a[0] == null ? null : Text.toLegacy((Component) a[0])});
                return self;
            }
            case "hasGeneration" -> {
                return content().get("generation") instanceof Number;
            }
            case "getGeneration" -> {
                if (!written) {
                    return null;
                }
                int generation = ComponentAdapters.i(content().get("generation"), 0);
                return GENERATIONS[Math.clamp(generation, 0, GENERATIONS.length - 1)];
            }
            case "setGeneration" -> {
                if (written) {
                    write("generation", a[0] == null ? null : ((BookMeta.Generation) a[0]).ordinal());
                }
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }
}
