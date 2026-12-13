// Today: every module's /summary cards, a merged "coming up" list and a month calendar of due items.
import { api, isoDay } from "./api.js";

const SOURCES = [
  { path: "/api/money/summary", label: "Money", hash: "#/money" },
  { path: "/api/bills/summary", label: "Bills", hash: "#/bills" },
  { path: "/api/invest/summary", label: "Invest", hash: "#/invest" },
  { path: "/api/gym/summary", label: "Gym", hash: "#/gym" },
  { path: "/api/health/summary", label: "Health", hash: "#/health" },
  { path: "/api/goals/summary", label: "Goals", hash: "#/goals" },
  { path: "/api/tasks/summary", label: "Tasks", hash: "#/tasks" },
];

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

const longDate = (iso) =>
  new Date(`${iso}T00:00:00`).toLocaleDateString("en-IN", { weekday: "short", day: "numeric", month: "short" });

export async function render(view) {
  const today = isoDay(new Date());
  const header = el("header", "topbar");
  header.append(el("h1", "brand", "Today"), el("p", "muted", longDate(today)));
  const grid = el("div", "grid");
  view.replaceChildren(header, grid);

  const results = await Promise.allSettled(SOURCES.map((s) => api(`${s.path}?date=${today}`)));

  const tiles = el("section", "card card-wide");
  tiles.setAttribute("aria-label", "At a glance");
  const tileGrid = el("div", "today-tiles");
  const due = [];
  results.forEach((r, i) => {
    const src = SOURCES[i];
    if (r.status === "rejected") {
      const t = el("a", "today-tile");
      t.href = src.hash;
      t.append(el("span", "muted", src.label), el("span", "error", `Couldn't load: ${r.reason.message}`));
      tileGrid.append(t);
      return;
    }
    for (const c of r.value.cards || []) {
      const t = el("a", "today-tile");
      t.href = src.hash;
      t.append(el("span", "muted", c.title), el("strong", "today-value", c.value));
      if (c.detail) t.append(el("span", "muted today-detail", c.detail));
      tileGrid.append(t);
    }
    for (const d of r.value.due || []) due.push({ ...d, src });
  });
  tiles.append(tileGrid);

  due.sort((a, b) => a.date.localeCompare(b.date) || a.title.localeCompare(b.title));
  const agenda = el("section", "card");
  agenda.setAttribute("aria-labelledby", "td-agenda-title");
  const agendaTitle = el("h2", null, "Coming up");
  agendaTitle.id = "td-agenda-title";
  const agendaList = el("ul", "list");
  agenda.append(agendaTitle, agendaList);

  const showAgenda = (onlyDay) => {
    const items = onlyDay ? due.filter((d) => d.date === onlyDay) : due.slice(0, 15);
    agendaTitle.textContent = onlyDay ? longDate(onlyDay) : "Coming up";
    agendaList.replaceChildren();
    if (!items.length) agendaList.append(el("li", "muted", onlyDay ? "Nothing due this day." : "Nothing due. Nice."));
    for (const d of items) {
      const li = el("li", d.date < today ? "today-overdue" : null);
      const a = el("a", null, d.title);
      a.href = d.src.hash;
      const when = d.date < today ? `overdue · ${longDate(d.date)}` : d.date === today ? "today" : longDate(d.date);
      li.append(a, el("span", "muted", `${d.src.label} · ${when}`));
      agendaList.append(li);
    }
  };

  grid.append(tiles, agenda, calendar(today, due, showAgenda));
  showAgenda(null);
}

function calendar(today, due, onPick) {
  const card = el("section", "card");
  card.setAttribute("aria-labelledby", "td-cal-title");
  const head = el("div", "today-cal-head");
  const title = el("h2", null);
  title.id = "td-cal-title";
  const prev = el("button", "btn link-btn", "‹");
  const next = el("button", "btn link-btn", "›");
  prev.type = next.type = "button";
  prev.setAttribute("aria-label", "Previous month");
  next.setAttribute("aria-label", "Next month");
  head.append(prev, title, next);
  const cells = el("div", "today-cal");
  cells.setAttribute("role", "grid");
  card.append(head, cells);

  const counts = new Map();
  for (const d of due) counts.set(d.date, (counts.get(d.date) || 0) + 1);

  let [y, m] = today.split("-").map(Number);
  const draw = () => {
    title.textContent = new Date(y, m - 1, 1).toLocaleDateString("en-IN", { month: "long", year: "numeric" });
    cells.replaceChildren();
    for (const w of ["M", "T", "W", "T", "F", "S", "S"]) cells.append(el("span", "muted today-cal-dow", w));
    const lead = (new Date(y, m - 1, 1).getDay() + 6) % 7; // Monday-first
    for (let i = 0; i < lead; i++) cells.append(el("span"));
    const days = new Date(y, m, 0).getDate();
    for (let d = 1; d <= days; d++) {
      const iso = `${y}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
      const n = counts.get(iso) || 0;
      const b = el("button", "today-cal-day", String(d));
      b.type = "button";
      if (iso === today) b.setAttribute("aria-current", "date");
      if (n) b.dataset.due = String(n);
      b.setAttribute("aria-label", `${longDate(iso)}${n ? `, ${n} due` : ""}`);
      b.addEventListener("click", () => onPick(iso));
      cells.append(b);
    }
  };
  prev.addEventListener("click", () => { if (--m < 1) { m = 12; y--; } draw(); });
  next.addEventListener("click", () => { if (++m > 12) { m = 1; y++; } draw(); });
  draw();
  return card;
}
