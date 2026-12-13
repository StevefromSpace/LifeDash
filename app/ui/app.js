// Hash router + nav. To add a module: append one entry to ROUTES and create <module>.js
// exporting `render(viewEl)`. The first entry is the default page.
const ROUTES = [
  { hash: "#/today", label: "Today", icon: "\u2600", module: "./today.js" },
  { hash: "#/money", label: "Money", icon: "\u20B9", module: "./money.js" },
  { hash: "#/goals", label: "Goals", icon: "\u{1F3AF}", module: "./goals.js" },
  { hash: "#/tasks", label: "Tasks", icon: "\u2705", module: "./tasks.js" },
  { hash: "#/invest", label: "Invest", icon: "\uD83D\uDCC8", module: "./invest.js" },
  { hash: "#/gym", label: "Gym", icon: "\u{1F3CB}", module: "./gym.js" },
  { hash: "#/health", label: "Health", icon: "\u2764", module: "./health.js" },
  { hash: "#/bills", label: "Bills", icon: "\u{1F9FE}", module: "./bills.js" },
];

const view = document.getElementById("view");
const navList = document.getElementById("nav-list");
const links = new Map();

for (const r of ROUTES) {
  const li = document.createElement("li");
  const a = document.createElement("a");
  a.className = "nav-link";
  a.href = r.hash;
  const icon = document.createElement("span");
  icon.className = "nav-icon";
  icon.setAttribute("aria-hidden", "true");
  icon.textContent = r.icon;
  const label = document.createElement("span");
  label.textContent = r.label;
  a.append(icon, label);
  li.append(a);
  navList.append(li);
  links.set(r.hash, a);
}

async function route() {
  const r = ROUTES.find((x) => x.hash === location.hash) || ROUTES[0];
  for (const [h, a] of links) {
    if (h === r.hash) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
  document.title = `${r.label} · LifeDash`;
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

addEventListener("hashchange", route);
route();
