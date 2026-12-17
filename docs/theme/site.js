"use strict";

// The bar of the site sits above the sidebar and holds the menu and search buttons of the book.
(() => {
  const bar = document.getElementById("site-bar");
  const tools = document.getElementById("site-tools");
  document.body.prepend(bar);
  for (const id of ["mdbook-sidebar-toggle", "mdbook-search-toggle"]) {
    const button = document.getElementById(id);
    if (button) tools.append(button);
  }
  const menu = document.getElementById("mdbook-sidebar-toggle");
  if (menu) {
    menu.setAttribute("role", "button");
    menu.tabIndex = 0;
    menu.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      menu.click();
    });
  }
  const edit = document.querySelector("#mdbook-menu-bar a[rel=edit]");
  const main = document.querySelector("#mdbook-content main");
  if (edit && main) {
    edit.textContent = edit.title;
    edit.className = "site-edit";
    edit.removeAttribute("title");
    main.append(edit);
  }
})();
