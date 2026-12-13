// Tiny inline-SVG charts (no libraries). All text via textContent / createElementNS.
const NS = "http://www.w3.org/2000/svg";
const W = 320, H = 130, PAD = 24;

function svg(tag, attrs = {}, text) {
  const n = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v);
  if (text !== undefined) n.textContent = text;
  return n;
}

function frame(label, points, fmt, bounds) {
  const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, class: "chart", role: "img", "aria-label": label });
  if (!points.length) {
    root.append(svg("text", { x: W / 2, y: H / 2, "text-anchor": "middle", class: "chart-text" }, "No data yet"));
    return { root, empty: true };
  }
  const ys = points.map((p) => p.y);
  let lo = bounds ? bounds[0] : Math.min(...ys), hi = bounds ? bounds[1] : Math.max(...ys);
  if (hi === lo) { lo -= 1; hi += 1; }
  const x = (i) => PAD + (points.length === 1 ? (W - 2 * PAD) / 2 : (i * (W - 2 * PAD)) / (points.length - 1));
  const y = (v) => H - PAD - ((v - lo) / (hi - lo)) * (H - 2 * PAD);
  root.append(
    svg("text", { x: 2, y: 12, class: "chart-text" }, fmt(hi)),
    svg("text", { x: 2, y: H - PAD + 4, class: "chart-text" }, fmt(lo)),
    svg("text", { x: PAD, y: H - 6, class: "chart-text" }, points[0].x),
    svg("text", { x: W - PAD, y: H - 6, "text-anchor": "end", class: "chart-text" }, points[points.length - 1].x),
  );
  return { root, x, y, lo, hi };
}

/** points: [{x: label, y: number}] -> line chart with dots. */
export function lineChart(points, { label, fmt = String }) {
  const f = frame(label, points, fmt);
  if (f.empty) return f.root;
  f.root.append(svg("polyline", { class: "chart-line", fill: "none", points: points.map((p, i) => `${f.x(i)},${f.y(p.y)}`).join(" ") }));
  points.forEach((p, i) => {
    const dot = svg("circle", { class: "chart-dot", cx: f.x(i), cy: f.y(p.y), r: 3 });
    dot.append(svg("title", {}, `${p.x}: ${fmt(p.y)}`));
    f.root.append(dot);
  });
  return f.root;
}

/** points: [{x, y}] -> bar chart from zero, with an optional dashed target line. */
export function barChart(points, { label, fmt = String, target }) {
  const top = Math.max(...points.map((p) => p.y), target || 0, 1);
  const f = frame(label, points, fmt, [0, top]);
  if (f.empty) return f.root;
  const base = H - PAD;
  const bw = Math.max(2, ((W - 2 * PAD) / points.length) * 0.7);
  const px = (i) => PAD + ((i + 0.5) * (W - 2 * PAD)) / points.length;
  const h = (v) => (v / top) * (H - 2 * PAD);
  points.forEach((p, i) => {
    const bar = svg("rect", { class: "chart-bar", x: px(i) - bw / 2, y: base - h(p.y), width: bw, height: h(p.y) });
    bar.append(svg("title", {}, `${p.x}: ${fmt(p.y)}`));
    f.root.append(bar);
  });
  if (target) f.root.append(svg("line", { class: "chart-target", x1: PAD, x2: W - PAD, y1: base - h(target), y2: base - h(target) }));
  return f.root;
}
