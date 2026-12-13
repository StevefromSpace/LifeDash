// One box that logs anything: "198 food swiggy", "70.4kg", "todo call bank tomorrow".
// parseQuick is pure so it can be tested with `node --test app/ui`.

const AMOUNT = /^\d[\d,]*(\.\d{1,2})?$/;
const WEIGHT = /^(?:weight\s+)?(\d{2,3}(?:\.\d{1,2})?)\s*kg$/i;
const TASK = /^(?:todo|task)\s+(.+)$/i;

/** Text -> { kind: "money"|"weight"|"task", ... } or { kind: "error", hint }. `today` is YYYY-MM-DD. */
export function parseQuick(input, today) {
  const text = input.trim().replace(/\s+/g, " ");
  if (!text) return { kind: "error", hint: "Type something to log." };

  const w = text.match(WEIGHT);
  if (w) {
    const [kg, frac = ""] = w[1].split(".");
    return { kind: "weight", weight_g: Number(kg) * 1000 + Number(frac.padEnd(3, "0")) };
  }

  const t = text.match(TASK);
  if (t) return task(t[1], today);

  // The owner's sheet syntax goes straight to the server parser.
  if (/\(/.test(text)) return { kind: "money", text, note: null };

  // "198 food swiggy + 80 travel" or "food 198": amount and category in either order, rest is a note.
  const parts = [];
  const notes = [];
  for (const chunk of text.split(" + ")) {
    const words = chunk.split(" ");
    const at = words.findIndex((x) => AMOUNT.test(x));
    if (at < 0 || at > 1 || words.length < 2) {
      return { kind: "error", hint: 'Try "198 food swiggy", "70.4kg" or "todo pay rent".' };
    }
    const amount = words[at].replaceAll(",", "");
    const category = at === 0 ? words[1] : words[0];
    parts.push(`${category}(${amount})`);
    notes.push(...words.slice(2));
  }
  return { kind: "money", text: parts.join(" + "), note: notes.join(" ") || null };
}

function task(rest, today) {
  const m = rest.match(/^(.+?)\s+(today|tomorrow)$/i);
  if (!m) return { kind: "task", title: rest, due: null };
  const d = new Date(`${today}T12:00:00`);
  if (m[2].toLowerCase() === "tomorrow") d.setDate(d.getDate() + 1);
  return { kind: "task", title: m[1], due: d.toLocaleDateString("en-CA") };
}
