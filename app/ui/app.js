// LifeDash web UI. Talks to the local Rust server's JSON API (crates/server/src/api.rs).
// All text goes through textContent, never innerHTML.

const $ = (id) => document.getElementById(id);
const inr = new Intl.NumberFormat("en-IN", { style: "currency", currency: "INR", maximumFractionDigits: 2 });
const money = (paise) => inr.format(paise / 100);
const isoDay = (d) => d.toLocaleDateString("en-CA"); // YYYY-MM-DD in local time

async function api(path, { method = "GET", json, body } = {}) {
  const headers = method === "GET" ? {} : { "x-lifedash": "1" };
  if (json !== undefined) {
    headers["content-type"] = "application/json";
    body = JSON.stringify(json);
  }
  const res = await fetch(path, { method, headers, body, credentials: "same-origin" });
  const data = await res.json().catch(() => ({}));
  if (res.status === 401 && path !== "/api/unlock") showLock();
  if (!res.ok) throw new Error(data.error || `request failed (${res.status})`);
  return data;
}

async function showLock() {
  $("app").hidden = true;
  $("lock").hidden = false;
  const s = await api("/api/status").catch(() => ({ exists: true }));
  $("lock-hint").textContent = s.exists
    ? "Enter your password to unlock."
    : "First time: choose a password (8+ characters). It encrypts your data and can't be recovered, so write it down.";
  $("password").autocomplete = s.exists ? "current-password" : "new-password";
  $("password").focus();
}

function showApp() {
  $("lock").hidden = true;
  $("app").hidden = false;
  load();
}

function monthRange() {
  const [y, m] = $("month").value.split("-").map(Number);
  const last = new Date(y, m, 0).getDate();
  const mm = String(m).padStart(2, "0");
  return { from: `${y}-${mm}-01`, to: `${y}-${mm}-${last}` };
}

function li(left, right, cls) {
  const el = document.createElement("li");
  if (cls) el.className = cls;
  const a = document.createElement("span");
  a.textContent = left;
  const b = document.createElement("span");
  b.textContent = right;
  el.append(a, b);
  return el;
}

async function load() {
  const { from, to } = monthRange();
  const txns = await api(`/api/txns?from=${from}&to=${to}`);
  const today = isoDay(new Date());
  // Investments are savings, not spending; shown separately like the sheet's Investment tab.
  const invest = txns.filter((t) => !t.credit && t.category === "Investment");
  const spend = txns.filter((t) => !t.credit && t.category !== "Investment");
  const sum = (xs) => xs.reduce((s, t) => s + t.amount_minor, 0);

  $("spend-month").textContent = money(sum(spend));
  $("spend-today").textContent = money(sum(spend.filter((t) => t.date === today)));
  $("income-month").textContent = money(sum(txns.filter((t) => t.credit)));
  $("invest-month").textContent = money(sum(invest));

  const byCat = new Map();
  for (const t of spend) {
    const c = t.category || "Needs review";
    byCat.set(c, (byCat.get(c) || 0) + t.amount_minor);
  }
  const cats = [...byCat].sort((a, b) => b[1] - a[1]);
  const total = sum(spend) || 1;
  $("categories").replaceChildren(
    ...(cats.length
      ? cats.map(([c, v]) => {
          const el = li(c, money(v));
          const bar = document.createElement("progress");
          bar.className = "bar";
          bar.max = total;
          bar.value = v;
          bar.setAttribute("aria-label", `${c} share of spending`);
          el.append(bar);
          return el;
        })
      : [li("Nothing yet", "")]),
  );

  const review = txns.filter((t) => t.status === "needs_review").length;
  $("review-note").hidden = review === 0;
  $("review-note").textContent = `${review} entr${review === 1 ? "y needs" : "ies need"} a check (the amounts didn't add up).`;

  $("txns").replaceChildren(
    ...(txns.length
      ? [...txns].reverse().map((t) => {
          const review = t.status === "needs_review";
          const label = `${t.date.slice(8)} · ${t.category || "Needs review"}`;
          const el = li(label, `${t.credit ? "+" : "−"}${money(t.amount_minor)}`, review ? "due-soon" : "");
          el.lastChild.className = "amt";
          const del = document.createElement("button");
          del.type = "button";
          del.className = "link-btn";
          del.textContent = "Delete";
          del.setAttribute("aria-label", `Delete ${label}`);
          del.onclick = async () => {
            if (!confirm(`Delete "${label}"?`)) return;
            await api(`/api/txns/${encodeURIComponent(t.id)}/delete`, { method: "POST", json: {} });
            load();
          };
          el.append(del);
          if (review) {
            const note = document.createElement("span");
            note.className = "note";
            note.textContent = `From sheet: ${t.narration}`;
            el.append(note);
          }
          return el;
        })
      : [li("No entries this month", "")]),
  );
}

function init() {
  const now = new Date();
  $("month").value = isoDay(now).slice(0, 7);
  $("entry-date").value = isoDay(now);
  $("import-year").value = now.getFullYear();
  $("month").onchange = load;

  $("lock-form").onsubmit = async (e) => {
    e.preventDefault();
    $("lock-error").textContent = "";
    try {
      await api("/api/unlock", { method: "POST", json: { password: $("password").value } });
      $("password").value = "";
      showApp();
    } catch (err) {
      $("lock-error").textContent = err.message;
    }
  };

  $("lock-btn").onclick = async () => {
    await api("/api/lock", { method: "POST", json: {} }).catch(() => {});
    showLock();
  };

  $("entry-form").onsubmit = async (e) => {
    e.preventDefault();
    $("entry-error").textContent = "";
    try {
      await api("/api/entry", { method: "POST", json: { date: $("entry-date").value, text: $("entry-text").value } });
      $("entry-text").value = "";
      load();
    } catch (err) {
      $("entry-error").textContent = err.message;
    }
  };

  $("import-form").onsubmit = async (e) => {
    e.preventDefault();
    const out = $("import-result");
    out.textContent = "Importing…";
    try {
      const r = await api(`/api/import/sheet?year=${$("import-year").value}`, { method: "POST", body: $("import-file").files[0] });
      out.textContent = `Read ${r.read} rows, added ${r.added} new, ${r.needs_review} to check.`;
      load();
    } catch (err) {
      out.textContent = err.message;
    }
  };

  api("/api/status").then((s) => (s.unlocked ? showApp() : showLock())).catch(showLock);
}

init();
