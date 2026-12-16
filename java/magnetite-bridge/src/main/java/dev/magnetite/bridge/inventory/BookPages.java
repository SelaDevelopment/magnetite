package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.server.BungeeText;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.inventory.meta.BookMeta;

/** The pages of a book as bungee text. */
@SuppressWarnings("deprecation")
final class BookPages extends BookMeta.Spigot {

    private final BookMeta book;

    /** Shows the pages of a book. */
    BookPages(BookMeta book) {
        this.book = book;
    }

    private static BaseComponent[] bungee(Component page) {
        return BungeeText.fromJson(Text.toJson(page));
    }

    private static Component adventure(BaseComponent[] page) {
        return Text.fromJson(BungeeText.toJson(page));
    }

    private void check(int page) {
        if (page <= 0 || page > book.getPageCount()) {
            throw new IllegalArgumentException("Invalid page number");
        }
    }

    @Override
    public BaseComponent[] getPage(int page) {
        check(page);
        return bungee(book.page(page));
    }

    @Override
    public void setPage(int page, BaseComponent... text) {
        check(page);
        book.page(page, text == null ? Component.empty() : adventure(text));
    }

    @Override
    public List<BaseComponent[]> getPages() {
        return new ArrayList<>(book.pages().stream().map(BookPages::bungee).toList());
    }

    @Override
    public void setPages(List<BaseComponent[]> pages) {
        book.pages(pages.stream().map(BookPages::adventure).toList());
    }

    @Override
    public void setPages(BaseComponent[]... pages) {
        setPages(Arrays.asList(pages));
    }

    @Override
    public void addPage(BaseComponent[]... pages) {
        for (BaseComponent[] page : pages) {
            book.addPages(page == null ? Component.empty() : adventure(page));
        }
    }
}
