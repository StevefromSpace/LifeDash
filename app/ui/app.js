// Hash router + nav + the quick-add box. To add a module: append one entry to ROUTES and create
// <module>.js exporting `render(viewEl)`. The first entry is the default page. `area` picks the
// page colour (style.css "areas"); `icon` is an SVG path on a 24px grid.
import { api, isoDay } from "./api.js";
import { parseQuick } from "./quick.js";

const ROUTES = [
  { hash: "#/today", label: "Today", area: "today", module: "./today.js", icon: "M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6l1.4 1.4M17 17l1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z" },
  { hash: "#/money", label: "Money", area: "money", module: "./money.js", icon: "M3 7h18v12H3zM3 11h18M7 15h3" },
  { hash: "#/more", label: "More", area: "today", module: "./more.js", icon: "M5 12h.01M12 12h.01M19 12h.01" },
  { hash: "#/gym", sub: true, label: "Gym", area: "gym", module: "./gym.js", icon: "M6 8v8M3 10v4M18 8v8M21 10v4M6 12h12" },
  { hash: "#/tasks", sub: true, label: "Tasks", area: "tasks", module: "./tasks.js", icon: "M4 6l2 2 3-3M4 14l2 2 3-3M12 7h8M12 15h8" },
  { hash: "#/goals", sub: true, label: "Goals", area: "goals", module: "./goals.js", icon: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z" },
  { hash: "#/invest", sub: true, nav: "#/money", label: "Money · Invest", area: "money", module: "./money.js", icon: "M3 17l6-6 4 4 8-8M15 7h6v6" },
  { hash: "#/bills", sub: true, nav: "#/money", label: "Money · Bills", area: "money", module: "./money.js", icon: "M6 3h12v18l-3-2-3 2-3-2-3 2zM9 8h6M9 12h6" },
];
const SVG = "http://www.w3.org/2000/svg";

const view = document.getElementById("view");
const navList = document.getElementById("nav-list");
const links = new Map();

for (const r of ROUTES.filter((x) => !x.sub)) {
  const li = document.createElement("li");
  const a = document.createElement("a");
  a.className = "nav-link";
  a.href = r.hash;
  a.dataset.area = r.area;
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("nav-icon");
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", r.icon);
  svg.append(path);
  const label = document.createElement("span");
  label.textContent = r.label;
  a.append(svg, label);
  li.append(a);
  navList.append(li);
  links.set(r.hash, a);
}

async function route() {
  const r = ROUTES.find((x) => x.hash === location.hash) || ROUTES[0];
  for (const [h, a] of links) {
    if (h === r.hash || (r.nav ? h === r.nav : r.sub && h === "#/more")) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
  document.title = `${r.label} · LifeDash`;
  document.body.dataset.area = r.area;
  quick.hidden = r.module === "./money.js";
  view.replaceChildren();
  try {
    const mod = await import(r.module);
    await mod.render(view);
  } catch (err) {
    const p = document.createElement("p");
    p.className = "error";
    p.setAttribute("role", "alert");
    p.textContent = `Couldn't load ${r.label}: ${err.message}`;
    view.replaceChildren(p);
  }
}

// Quick add: one box for money, weight and tasks (grammar in quick.js).
const quick = document.getElementById("quick");
const quickText = document.getElementById("quick-text");
const quickMsg = document.getElementById("quick-msg");

async function save(q, date) {
  if (q.kind === "money") {
    await api("/api/entry", { method: "POST", json: { date, text: q.text, note: q.note } });
    return `Logged ${q.text}${q.note ? `, ${q.note}` : ""}`;
  }
  if (q.kind === "weight") {
    // The log endpoint replaces the whole day, so keep any note already saved.
    const [old] = await api(`/api/health/log?from=${date}&to=${date}`);
    await api("/api/health/log", { method: "POST", json: { date, weight_g: q.weight_g, note: old?.note || "" } });
    return `Logged ${(q.weight_g / 1000).toFixed(1)} kg`;
  }
  await api("/api/tasks", { method: "POST", json: { title: q.title, due: q.due } });
  return `Added task "${q.title}"${q.due ? ` for ${q.due}` : ""}`;
}

quick.addEventListener("submit", async (e) => {
  e.preventDefault();
  const date = isoDay(new Date());
  const q = parseQuick(quickText.value, date);
  if (q.kind === "error") {
    quick.dataset.state = "error";
    quickMsg.textContent = q.hint;
    return;
  }
  try {
    quickMsg.textContent = await save(q, date);
    quick.dataset.state = "ok";
    quickText.value = "";
    await route();
    quickText.focus();
  } catch (err) {
    quick.dataset.state = "error";
    quickMsg.textContent = `Not saved: ${err.message}`;
  }
});

addEventListener("hashchange", () => {
  quickMsg.textContent = "";
  quick.dataset.state = "";
  route();
});
route();

api("/api/health").then((h) => { document.getElementById("ver").textContent = `v${h.version}`; }).catch(() => {});

// Updater result from the desktop app: show only "available" / "restart" states.
api("/api/update-status").then(({ status }) => {
  if (/^(Update .* available|Updated to)/.test(status)) {
    const u = document.getElementById("upd");
    u.textContent = status;
    u.hidden = false;
  }
}).catch(() => {});
