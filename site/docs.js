// DeeCure documentation pages: search, the menu on small screens, copy buttons, and the
// "On this page" highlight. No third-party code; works without it too (plain links).
(() => {
  "use strict";
  const root = document.body.dataset.root || "../";

  // Copy buttons on shell commands.
  document.querySelectorAll(".code .copy").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const code = btn.parentElement.querySelector("code").innerText;
      try {
        await navigator.clipboard.writeText(code.trimEnd() + "\n");
        btn.textContent = "Copied";
      } catch {
        btn.textContent = "Select and copy";
      }
      setTimeout(() => (btn.textContent = "Copy"), 1600);
    });
  });

  // The menu button on small screens.
  const menu = document.querySelector(".d-menu");
  const side = document.querySelector(".d-side");
  if (menu && side) {
    menu.addEventListener("click", () => {
      const open = side.classList.toggle("open");
      menu.setAttribute("aria-expanded", String(open));
    });
  }

  // Search: page names and every section heading, from search.json.
  const input = document.getElementById("d-q");
  const list = document.querySelector(".d-results");
  let index = null;
  let active = -1;
  const words = (s) => s.toLowerCase().normalize("NFKD").replace(/[^\p{L}\p{N} ]+/gu, " ").split(/\s+/).filter(Boolean);
  const load = () =>
    index
      ? Promise.resolve(index)
      : fetch(root + "docs/search.json")
          .then((r) => r.json())
          .then((data) => (index = data.map((e) => ({ ...e, w: words(e.t + " " + e.p).join(" ") }))));
  const show = (items, query) => {
    list.replaceChildren();
    active = -1;
    if (!query) {
      list.hidden = true;
      return;
    }
    if (!items.length) {
      const li = document.createElement("li");
      li.className = "none";
      li.textContent = "Nothing found. Try another word.";
      list.append(li);
    }
    for (const e of items.slice(0, 12)) {
      const li = document.createElement("li");
      const a = document.createElement("a");
      a.href = root + "docs/" + e.u;
      a.textContent = e.t;
      const small = document.createElement("small");
      small.textContent = e.p;
      a.append(small);
      li.append(a);
      list.append(li);
    }
    list.hidden = false;
  };
  const search = () => {
    const q = words(input.value);
    if (!q.length) return show([], "");
    load().then((all) => {
      const hits = all
        .map((e) => {
          let score = 0;
          for (const w of q) {
            if (!e.w.includes(w)) return null;
            score += (" " + e.w).includes(" " + w) ? 2 : 1;
          }
          return { e, score: score + (e.u.includes("#") ? 0 : 1) };
        })
        .filter(Boolean)
        .sort((a, b) => b.score - a.score);
      show(hits.map((h) => h.e), input.value);
    }).catch(() => show([], input.value));
  };
  if (input && list) {
    input.addEventListener("input", search);
    input.addEventListener("focus", () => load().catch(() => {}));
    input.addEventListener("keydown", (ev) => {
      const links = [...list.querySelectorAll("a")];
      if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
        ev.preventDefault();
        if (!links.length) return;
        active = (active + (ev.key === "ArrowDown" ? 1 : -1) + links.length) % links.length;
        links.forEach((a, i) => a.classList.toggle("on", i === active));
      } else if (ev.key === "Enter" && links.length) {
        (links[active] || links[0]).click();
      } else if (ev.key === "Escape") {
        input.value = "";
        show([], "");
      }
    });
    document.addEventListener("click", (ev) => {
      if (!ev.target.closest(".d-search")) list.hidden = true;
    });
  }

  // "On this page": mark the part being read.
  const toc = [...document.querySelectorAll(".d-toc a")];
  if (toc.length && "IntersectionObserver" in window) {
    const byId = new Map(toc.map((a) => [a.getAttribute("href").slice(1), a]));
    const seen = new Set();
    const io = new IntersectionObserver(
      (entries) => {
        for (const en of entries) en.isIntersecting ? seen.add(en.target.id) : seen.delete(en.target.id);
        const first = [...byId.keys()].find((id) => seen.has(id));
        if (first) toc.forEach((a) => a.classList.toggle("on", a === byId.get(first)));
      },
      { rootMargin: "-80px 0px -60% 0px" },
    );
    document.querySelectorAll(".doc h2[id]").forEach((h) => io.observe(h));
  }
})();
