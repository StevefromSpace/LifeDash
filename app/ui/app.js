// Placeholder data. Amounts are integer paise. Replace with Tauri invoke calls later.
const demo = {
  spendTodayPaise: 124550,
  budget: { limitPaise: 5000000, spentPaise: 3420000 },
  bills: [
    { name: "Electricity", duePaise: 185000, due: "Dec 14" },
    { name: "Internet", duePaise: 89900, due: "Dec 16" },
    { name: "Credit card", duePaise: 642000, due: "Dec 20" },
  ],
  workout: { name: "Upper body strength", detail: "Push day, 45 min, not started" },
  goals: [
    { name: "Emergency fund", pct: 62 },
    { name: "Goa trip", pct: 35 },
    { name: "Read 12 books", pct: 50 },
  ],
  events: [
    { time: "10:00", title: "Standup" },
    { time: "13:00", title: "Dentist" },
    { time: "18:30", title: "Dinner with family" },
  ],
};

const PAISE_PER_RUPEE = 100;
const PERCENT = 100;
const inr = new Intl.NumberFormat("en-IN", { style: "currency", currency: "INR" });
const formatPaise = (paise) => inr.format(paise / PAISE_PER_RUPEE);

export function loadToday() {
  return demo;
}

const $ = (id) => document.getElementById(id);

function item(text, valueText) {
  const li = document.createElement("li");
  const name = document.createElement("span");
  name.textContent = text;
  const value = document.createElement("span");
  value.textContent = valueText;
  li.append(name, value);
  return li;
}

function renderBudget({ limitPaise, spentPaise }) {
  const leftPaise = limitPaise - spentPaise;
  const usedPct = Math.min(PERCENT, Math.round((spentPaise / limitPaise) * PERCENT));
  $("budget-left").textContent = `${formatPaise(leftPaise)} of ${formatPaise(limitPaise)} left`;
  const bar = $("budget-bar");
  bar.value = usedPct;
  bar.setAttribute("aria-valuetext", `${usedPct}% used`);
}

function renderBills(bills) {
  const list = $("bills");
  for (const bill of bills) {
    const li = item(`${bill.name} (${bill.due})`, formatPaise(bill.duePaise));
    li.classList.add("due-soon");
    list.append(li);
  }
}

function renderGoals(goals) {
  const list = $("goals");
  for (const goal of goals) {
    const li = document.createElement("li");
    li.className = "bar";
    const label = document.createElement("span");
    label.textContent = `${goal.name} ${goal.pct}%`;
    const bar = document.createElement("progress");
    bar.max = PERCENT;
    bar.value = goal.pct;
    bar.setAttribute("aria-label", goal.name);
    li.append(label, bar);
    list.append(li);
  }
}

function renderEvents(events) {
  const list = $("events");
  for (const event of events) {
    list.append(item(event.title, event.time));
  }
}

function render(data) {
  $("spend-today").textContent = formatPaise(data.spendTodayPaise);
  renderBudget(data.budget);
  renderBills(data.bills);
  $("workout-name").textContent = data.workout.name;
  $("workout-detail").textContent = data.workout.detail;
  renderGoals(data.goals);
  renderEvents(data.events);
}

function showDate() {
  $("today-date").textContent = new Date().toLocaleDateString("en-IN", {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
  });
}

function init() {
  showDate();
  render(loadToday());
}

init();
