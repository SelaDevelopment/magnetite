"use strict";

const REPO = "SelaDevelopment/magnetite";
const RELEASES = `https://api.github.com/repos/${REPO}/releases?per_page=100`;
const CACHE_KEY = "magnetite-releases";
const CACHE_MS = 5 * 60 * 1000;
const BUILD_TAG = /^(\d+(?:\.\d+)*)-build\.(\d+)$/;
const SHOWN_CHANGES = 4;
const PLATFORMS = [
  { key: "windows", label: "Windows", script: "start.bat" },
  { key: "linux", label: "Linux", script: "start.sh" },
];

// The font may arrive after the page.
const font = document.querySelector("link[data-font]");
const showFont = () => { font.media = "all"; };
if (font.sheet) showFont();
else font.addEventListener("load", showFont);

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (key === "class") node.className = value;
    else if (key === "text") node.textContent = value;
    else node.setAttribute(key, value);
  }
  for (const child of children) {
    if (child != null) node.append(child);
  }
  return node;
}

function compareVersions(a, b) {
  const x = a.split(".").map(Number);
  const y = b.split(".").map(Number);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

function readCache() {
  try {
    const saved = JSON.parse(sessionStorage.getItem(CACHE_KEY));
    if (saved && Date.now() - saved.at < CACHE_MS) return saved.releases;
  } catch {
    // Private browsing can refuse storage.
  }
  return null;
}

function writeCache(releases) {
  try {
    sessionStorage.setItem(CACHE_KEY, JSON.stringify({ at: Date.now(), releases }));
  } catch {
    // The cache only saves requests.
  }
}

async function fetchReleases() {
  const cached = readCache();
  if (cached) return cached;
  const releases = [];
  for (let page = 1; page <= 10; page++) {
    const response = await fetch(`${RELEASES}&page=${page}`, {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!response.ok) {
      const limited = response.status === 403 || response.status === 429;
      throw new Error(limited ? "rate-limited" : `HTTP ${response.status}`);
    }
    const batch = await response.json();
    releases.push(...batch);
    if (batch.length < 100) break;
  }
  const slim = releases.map((r) => ({
    tag_name: r.tag_name,
    draft: r.draft,
    published_at: r.published_at,
    html_url: r.html_url,
    target_commitish: r.target_commitish,
    body: r.body,
    assets: r.assets.map((a) => ({
      name: a.name,
      size: a.size,
      digest: a.digest,
      browser_download_url: a.browser_download_url,
    })),
  }));
  writeCache(slim);
  return slim;
}

async function fetchHistory() {
  try {
    const response = await fetch("history.json", { cache: "no-cache" });
    return response.ok ? await response.json() : [];
  } catch {
    // The builds on GitHub show without it.
    return [];
  }
}

// Builds without a release keep their place in the list but have no downloads.
function addHistory(versions, history) {
  const newest = new Map();
  for (const [version, builds] of versions) newest.set(version, Math.max(...builds.map((b) => b.number)));
  for (const entry of history) {
    const [, version, digits] = BUILD_TAG.exec(entry.tag) || [];
    const builds = versions.get(version);
    const number = Number(digits);
    if (!builds || number > newest.get(version) || builds.some((b) => b.number === number)) continue;
    builds.push({
      version,
      number,
      tag: entry.tag,
      date: new Date(entry.date),
      page: `https://github.com/${REPO}/tree/${entry.tag}`,
      commit: entry.commit,
      files: {},
      changes: entry.changes,
    });
  }
}

function parseBuilds(releases, history) {
  const versions = new Map();
  for (const release of releases) {
    const match = BUILD_TAG.exec(release.tag_name);
    if (release.draft || !match) continue;
    const files = {};
    for (const asset of release.assets) {
      const platform = PLATFORMS.find((p) => asset.name.includes(`-${p.key}-`));
      if (platform) {
        files[platform.key] = {
          name: asset.name,
          url: asset.browser_download_url,
          size: asset.size,
          sha256: (asset.digest || "").replace(/^sha256:/, ""),
        };
      }
    }
    const changes = (release.body || "")
      .split(/\r?\n/)
      .filter((line) => line.startsWith("- "))
      .map((line) => line.slice(2));
    const build = {
      version: match[1],
      number: Number(match[2]),
      tag: release.tag_name,
      date: new Date(release.published_at),
      page: release.html_url,
      commit: release.target_commitish,
      files,
      changes,
    };
    if (!versions.has(build.version)) versions.set(build.version, []);
    versions.get(build.version).push(build);
  }
  addHistory(versions, history);
  for (const builds of versions.values()) builds.sort((a, b) => b.number - a.number);
  return new Map([...versions].sort((a, b) => compareVersions(b[0], a[0])));
}

function preferredPlatform() {
  const agent = navigator.userAgentData?.platform || navigator.userAgent;
  if (/win/i.test(agent)) return "windows";
  if (/linux|x11/i.test(agent)) return "linux";
  return null;
}

function megabytes(bytes) {
  return `${(bytes / 1e6).toFixed(1)} MB`;
}

function timeAgo(date) {
  const units = [
    ["year", 31536000],
    ["month", 2592000],
    ["week", 604800],
    ["day", 86400],
    ["hour", 3600],
    ["minute", 60],
  ];
  const seconds = (date.getTime() - Date.now()) / 1000;
  const format = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  for (const [unit, size] of units) {
    if (Math.abs(seconds) >= size) return format.format(Math.round(seconds / size), unit);
  }
  return format.format(0, "minute");
}

function dateNode(date) {
  const full = new Intl.DateTimeFormat(undefined, { dateStyle: "long", timeStyle: "short" }).format(date);
  return el("time", { datetime: date.toISOString(), title: full, text: timeAgo(date) });
}

function changeText(text) {
  const line = el("li");
  const parts = text.split(/\(#(\d+)\)/);
  parts.forEach((part, i) => {
    if (i % 2 === 0) {
      line.append(part);
    } else {
      const link = el("a", { href: `https://github.com/${REPO}/pull/${part}`, text: `#${part}` });
      line.append("(", link, ")");
    }
  });
  return line;
}

function changeList(build, older, limit) {
  const list = el("ul", { class: "changes" });
  for (const change of build.changes.slice(0, limit)) list.append(changeText(change));
  const hidden = build.changes.length - limit;
  if (hidden > 0) {
    const href = older
      ? `https://github.com/${REPO}/compare/${older.tag}...${build.tag}`
      : build.page;
    list.append(el("li", { class: "more" }, el("a", { href, text: `and ${hidden} more` })));
  }
  return list;
}

function orderedPlatforms() {
  const first = preferredPlatform();
  return [...PLATFORMS].sort((a, b) => (b.key === first) - (a.key === first));
}

function downloadButtons(build) {
  const first = preferredPlatform();
  const row = el("div", { class: "downloads" });
  for (const platform of orderedPlatforms()) {
    const file = build.files[platform.key];
    if (!file) continue;
    const kind = platform.key === first || !first ? "download primary" : "download";
    row.append(
      el(
        "a",
        { class: kind, href: file.url },
        el("span", { class: "label", text: platform.label }),
        el("span", { class: "detail", text: `x86_64, ${platform.script}, ${megabytes(file.size)}` }),
      ),
    );
  }
  return row;
}

function copyButton(value) {
  const button = el("button", { type: "button", class: "copy", text: "Copy" });
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(value);
      button.textContent = "Copied";
    } catch {
      button.textContent = "Select and copy";
    }
    setTimeout(() => (button.textContent = "Copy"), 2000);
  });
  return button;
}

function checksums(build) {
  const files = orderedPlatforms()
    .map((p) => build.files[p.key])
    .filter((file) => file && file.sha256);
  if (files.length === 0) return null;
  const list = el("dl");
  for (const file of files) {
    list.append(
      el("dt", { text: file.name }),
      el("dd", {}, el("code", { text: file.sha256 }), copyButton(file.sha256)),
    );
  }
  return el("details", { class: "checksums" }, el("summary", { text: "SHA-256 checksums" }), list);
}

function commitLink(build) {
  if (!/^[0-9a-f]{40}$/.test(build.commit)) return null;
  return el(
    "p",
    { class: "meta" },
    "Built from ",
    el("a", { href: `https://github.com/${REPO}/commit/${build.commit}`, text: build.commit.slice(0, 7) }),
    ". ",
    el("a", { href: build.page, text: "Release page" }),
  );
}

function renderLatest(builds) {
  const build = builds[0];
  const section = document.getElementById("latest");
  section.replaceChildren(
    el(
      "div",
      { class: "head" },
      el("h2", { text: `Build ${build.number}` }),
      el("span", { class: "badge", text: "Latest build" }),
      dateNode(build.date),
    ),
    downloadButtons(build),
    el("h3", { text: "Changes" }),
    changeList(build, builds[1], 12),
    checksums(build),
    commitLink(build),
  );
  section.hidden = false;
}

function renderPrevious(builds) {
  const list = document.getElementById("builds");
  list.replaceChildren();
  builds.slice(1).forEach((build, i) => {
    const files = el("span", { class: "files" });
    for (const platform of orderedPlatforms()) {
      const file = build.files[platform.key];
      if (file) files.append(el("a", { href: file.url, text: platform.label, title: megabytes(file.size) }));
    }
    list.append(
      el(
        "li",
        { class: "build" },
        el(
          "div",
          { class: "row" },
          el("a", { class: "number", href: build.page, text: `Build ${build.number}` }),
          dateNode(build.date),
          files,
        ),
        changeList(build, builds[i + 2], SHOWN_CHANGES),
      ),
    );
  });
  document.getElementById("previous").hidden = builds.length < 2;
}

function renderVersions(versions, selected) {
  const nav = document.getElementById("versions");
  nav.replaceChildren();
  let first = true;
  for (const version of versions.keys()) {
    const link = el("a", { href: `#${version}`, text: version });
    if (first) link.append(el("span", { class: "badge", text: "Newest" }));
    if (version === selected) link.setAttribute("aria-current", "page");
    nav.append(link);
    first = false;
  }
}

function showStatus(message, link) {
  const status = document.getElementById("status");
  status.replaceChildren(message);
  if (link) status.append(" ", el("a", { href: `https://github.com/${REPO}/releases`, text: "Open GitHub Releases" }));
  status.hidden = false;
}

function render(versions) {
  const wanted = decodeURIComponent(location.hash.slice(1));
  const selected = versions.has(wanted) ? wanted : versions.keys().next().value;
  renderVersions(versions, selected);
  const builds = versions.get(selected);
  document.title = `Download Magnetite for Minecraft ${selected}`;
  renderLatest(builds);
  renderPrevious(builds);
  document.getElementById("status").hidden = true;
}

async function main() {
  document.getElementById("status").hidden = false;
  try {
    const versions = parseBuilds(...(await Promise.all([fetchReleases(), fetchHistory()])));
    if (versions.size === 0) {
      showStatus("No builds have been published yet.", true);
      return;
    }
    render(versions);
    window.addEventListener("hashchange", () => render(versions));
  } catch (error) {
    const reason =
      error.message === "rate-limited"
        ? "GitHub is limiting requests from your network for now, so the build list could not load."
        : "The build list could not load from GitHub.";
    showStatus(reason, true);
  }
}

main();
