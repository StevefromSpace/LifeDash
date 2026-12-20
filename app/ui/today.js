// Today: the day as a timeline (overdue, today, this week, later) built from every module's
// /summary `due` items, with the summary numbers and a month calendar beside it.
import { api, isoDay } from "./api.js";

const SOURCES = [
  { path: "/api/money/summary", label: "Money", hash: "#/money", area: "money" },
  { path: "/api/bills/summary", label: "Bills", hash: "#/bills", area: "bills" },
  { path: "/api/invest/summary", label: "Invest", hash: "#/invest", area: "invest" },
  { path: "/api/gym/summary", label: "Gym", hash: "#/gym", area: "gym" },
  { path: "/api/health/summary", label: "Weight", hash: "#/gym", area: "gym" },
  { path: "/api/goals/summary", label: "Goals", hash: "#/goals", area: "goals" },
  { path: "/api/tasks/summary", label: "Tasks", hash: "#/tasks", area: "tasks" },
];
const LATER_MAX = 8;

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

const longDate = (iso, opts = { weekday: "short", day: "numeric", month: "short" }) =>
  new Date(`${iso}T00:00:00`).toLocaleDateString("en-IN", opts);
const addDays = (iso, n) => {
  const d = new Date(`${iso}T12:00:00`);
  d.setDate(d.getDate() + n);
  return isoDay(d);
};

export async function render(view) {
  const today = isoDay(new Date());
  const header = el("header", "topbar today-topbar");
  header.append(el("h1", "brand", longDate(today, { weekday: "long", day: "numeric", month: "long" })));
  const reset = el("button", "chip", "Reset view");
  reset.type = "button";
  reset.hidden = true;
  header.append(reset);
  const timeline = el("section", "timeline");
  timeline.setAttribute("aria-labelledby", "tl-title");
  const numbers = el("section", "today-numbers");
  numbers.setAttribute("aria-label", "Numbers");
  const main = el("div", "today-main");
  const layout = el("div", "today-layout");
  layout.append(numbers, main);
  view.replaceChildren(header, layout);

  const results = await Promise.allSettled(SOURCES.map((s) => api(`${s.path}?date=${today}`)));
  const due = [];
  const mods = el("div", "today-mods");
  results.forEach((r, i) => {
    const src = SOURCES[i];
    if (r.status === "rejected") {
      mods.append(moduleGroup(src, [{ title: src.label, value: "—", detail: `Couldn't load: ${r.reason.message}`, failed: true }]));
      return;
    }
    const cards = r.value.cards || [];
    if (cards.length) mods.append(moduleGroup(src, cards));
    for (const d of r.value.due || []) due.push({ ...d, src });
  });
  due.sort((a, b) => a.date.localeCompare(b.date) || a.title.localeCompare(b.title));

  numbers.append(mods);
  let pickedDay = null;
  let calReset = () => {};
  let calMark = () => {};
  const syncReset = (atHomeMonth) => {
    reset.hidden = atHomeMonth && pickedDay === null;
  };
  const showDay = (day) => {
    pickedDay = day;
    drawTimeline(timeline, today, due, day, showDay);
    calMark(day);
    syncReset(cal.isHomeMonth());
  };
  const cal = calendar(today, due, showDay, (atHome) => syncReset(atHome));
  calReset = cal.reset;
  calMark = cal.setSelected;
  reset.addEventListener("click", () => {
    pickedDay = null;
    calReset();
    calMark(null);
    drawTimeline(timeline, today, due, null, showDay);
    syncReset(true);
  });
  main.append(timeline, cal);
  showDay(null);
}

function moduleGroup(src, cards) {
  const link = el("a", "today-mod");
  link.href = src.hash;
  link.dataset.area = src.area;
  link.append(el("span", "today-mod-label", src.label));
  const rows = el("div", "today-rows");
  for (const c of cards) {
    const row = el("div", "today-row");
    if (c.detail && !c.failed) row.title = c.detail;
    const main = el("div", "today-row-main");
    main.append(el("span", "today-row-title", c.title), el("strong", "today-row-val", c.value));
    row.append(main);
    if (c.failed) row.append(el("span", c.failed ? "error today-row-detail" : "today-row-detail", c.detail));
    rows.append(row);
  }
  link.append(rows);
  return link;
}

/** Groups due items into the timeline. `day` shows a single calendar day instead. */
function drawTimeline(box, today, due, day, showDay) {
  const title = el("h2", "visually-hidden", day ? longDate(day) : "Your day");
  title.id = "tl-title";
  box.replaceChildren(title);
  if (day) {
    const back = el("button", "btn btn-quiet", "Show everything");
    back.type = "button";
    back.addEventListener("click", () => showDay(null));
    box.append(group(longDate(day, { weekday: "long", day: "numeric", month: "long" }), due.filter((d) => d.date === day), today, "Nothing due this day."), back);
    back.focus();
    return;
  }
  const week = addDays(today, 7);
  const later = due.filter((d) => d.date > week);
  const overdue = due.filter((d) => d.date < today);
  if (overdue.length) box.append(group("Overdue", overdue, today, "", "late"));
  box.append(group("Today", due.filter((d) => d.date === today), today, "Nothing due today. Log something with the box above.", "now"));
  box.append(group("This week", due.filter((d) => d.date > today && d.date <= week), today, "A clear week ahead."));
  if (later.length) box.append(group("Later", later.slice(0, LATER_MAX), today, ""));
}

function group(label, items, today, empty, mark = "") {
  const sec = el("section", "tl-group");
  if (mark) sec.dataset.mark = mark;
  sec.append(el("h3", "tl-label", label));
  const ol = el("ol", "tl-list");
  if (!items.length) ol.append(el("li", "tl-empty", empty));
  for (const d of items) {
    const li = el("li", "tl-item");
    li.dataset.area = d.src.area;
    const a = el("a", "tl-title", d.title);
    a.href = d.src.hash;
    const when = d.date === today ? d.src.label : `${d.src.label}, ${longDate(d.date)}`;
    li.append(a, el("span", "tl-meta", when));
    ol.append(li);
  }
  sec.append(ol);
  return sec;
}

function calendar(today, due, onPick, onMonthChange) {
  const card = el("section", "card today-cal-card");
  card.setAttribute("aria-labelledby", "td-cal-title");
  const head = el("div", "today-cal-head");
  const title = el("h2", null);
  title.id = "td-cal-title";
  const prev = el("button", "icon-btn", "‹");
  const next = el("button", "icon-btn", "›");
  prev.type = next.type = "button";
  prev.setAttribute("aria-label", "Previous month");
  next.setAttribute("aria-label", "Next month");
  head.append(prev, title, next);
  const cells = el("div", "today-cal");
  card.append(head, cells);

  const counts = new Map();
  for (const d of due) counts.set(d.date, (counts.get(d.date) || 0) + 1);

  const [homeY, homeM] = today.split("-").map(Number);
  let y = homeY;
  let m = homeM;
  let selectedDay = null;
  const isHomeMonth = () => y === homeY && m === homeM;
  const syncSelected = () => {
    for (const b of cells.querySelectorAll(".today-cal-day")) {
      if (b.dataset.day === selectedDay) b.setAttribute("aria-pressed", "true");
      else b.removeAttribute("aria-pressed");
    }
  };
  const draw = () => {
    title.textContent = new Date(y, m - 1, 1).toLocaleDateString("en-IN", { month: "long", year: "numeric" });
    cells.replaceChildren();
    for (const w of ["M", "T", "W", "T", "F", "S", "S"]) cells.append(el("span", "today-cal-dow", w));
    const lead = (new Date(y, m - 1, 1).getDay() + 6) % 7; // Monday-first
    for (let i = 0; i < lead; i++) cells.append(el("span"));
    const days = new Date(y, m, 0).getDate();
    for (let d = 1; d <= days; d++) {
      const iso = `${y}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
      const n = counts.get(iso) || 0;
      const b = el("button", "today-cal-day", String(d));
      b.type = "button";
      b.dataset.day = iso;
      if (iso === today) b.setAttribute("aria-current", "date");
      if (iso === selectedDay) b.setAttribute("aria-pressed", "true");
      if (n) b.dataset.due = String(n);
      b.setAttribute("aria-label", `${longDate(iso)}${n ? `, ${n} due` : ""}`);
      b.addEventListener("click", () => onPick(iso));
      cells.append(b);
    }
    if (onMonthChange) onMonthChange(isHomeMonth());
  };
  prev.addEventListener("click", () => { if (--m < 1) { m = 12; y--; } draw(); });
  next.addEventListener("click", () => { if (++m > 12) { m = 1; y++; } draw(); });
  card.isHomeMonth = isHomeMonth;
  card.setSelected = (day) => { selectedDay = day; syncSelected(); };
  card.reset = () => { y = homeY; m = homeM; selectedDay = null; draw(); };
  draw();
  return card;
}
