// "More": the pages that aren't on the bottom bar. Add a page to ROUTES in app.js with `sub: true` and list it here.
const PAGES = [
  ["#/gym", "Gym & weight", "Workouts, streak, body weight", "gym"],
  ["#/tasks", "Tasks & notes", "To-dos, notes, reading list", "tasks"],
  ["#/goals", "Goals", "Life goals you track", "goals"],
];

export async function render(view) {
  const grid = document.createElement("div");
  grid.className = "more-grid";
  for (const [hash, title, sub, area] of PAGES) {
    const a = document.createElement("a");
    a.className = "today-tile";
    a.href = hash;
    a.dataset.area = area;
    const t = document.createElement("span");
    t.className = "today-value";
    t.textContent = title;
    const d = document.createElement("span");
    d.className = "today-detail";
    d.textContent = sub;
    a.append(t, d);
    grid.append(a);
  }
  const head = document.createElement("header");
  head.className = "topbar";
  const h1 = document.createElement("h1");
  h1.className = "brand";
  h1.textContent = "More";
  head.append(h1);
  view.replaceChildren(head, grid);
}
