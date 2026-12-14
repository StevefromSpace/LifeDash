// Shared helpers for every module: fetch wrapper + formatters. Text only via textContent.

export const $ = (id) => document.getElementById(id);

const inr = new Intl.NumberFormat("en-IN", { style: "currency", currency: "INR", maximumFractionDigits: 2 });
/** Paise (integer) to "₹1,23,456.00". */
export const money = (paise) => inr.format(paise / 100);
/** Local-time YYYY-MM-DD. */
export const isoDay = (d) => d.toLocaleDateString("en-CA");

/** JSON in/out. Writes get the x-lifedash header the server requires. Throws Error(message). */
export async function api(path, { method = "GET", json, body, headers: extra = {} } = {}) {
  const headers = method === "GET" ? {} : { "x-lifedash": "1", ...extra };
  if (json !== undefined) {
    headers["content-type"] = "application/json";
    body = JSON.stringify(json);
  }
  const res = await fetch(path, { method, headers, body });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `request failed (${res.status})`);
  return data;
}
