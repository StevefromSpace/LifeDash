// Tiny DOM helpers for the money pages. Data only ever goes in via textContent / .value.
export function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "text") el.textContent = v;
    else if (k.startsWith("on")) el[k] = v;
    else if (v === true) el.setAttribute(k, "");
    else if (v !== false && v != null) el.setAttribute(k, v);
  }
  el.append(...kids.filter((k) => k != null));
  return el;
}

/** A labelled field: <label for>+control. */
export function field(id, label, control) {
  control.id = id;
  return h("div", { class: "field" }, h("label", { for: id, text: label }), control);
}

export function select(options, value) {
  const s = h("select");
  for (const o of options) s.append(h("option", { value: o, text: o }));
  if (value !== undefined) s.value = value;
  return s;
}

/** Run an async action, show failure text in `errEl`. */
const inFlight = new WeakSet();
export async function guarded(errEl, fn) {
  if (inFlight.has(errEl)) return; // a double tap must not post twice
  inFlight.add(errEl);
  errEl.textContent = "";
  try {
    await fn();
  } catch (e) {
    errEl.textContent = e.message;
  } finally {
    inFlight.delete(errEl);
  }
}

/** Rupees string from paise for <input>: 12050 -> "120.5". */
export const rupees = (paise) => String(paise / 100);

/** Accessible <dialog> confirmation; Esc or Cancel resolves false, OK resolves true. Focuses Cancel (safe). */
export function confirmDialog(message, okLabel = "Delete") {
  return new Promise((resolve) => {
    const dlg = h("dialog", { class: "confirm-dialog", "aria-labelledby": "cf-msg" });
    const cancel = h("button", { class: "btn btn-quiet", type: "button", text: "Cancel" });
    const ok = h("button", { class: "btn", type: "submit", text: okLabel });
    const form = h("form", { class: "stack", method: "dialog" },
      h("p", { id: "cf-msg", text: message }),
      h("div", { class: "row" }, ok, cancel));
    let done = false;
    const finish = (v) => {
      if (done) return;
      done = true;
      dlg.remove();
      resolve(v);
    };
    cancel.onclick = () => { dlg.close(); finish(false); };
    dlg.oncancel = () => finish(false);
    form.onsubmit = (e) => { e.preventDefault(); dlg.close(); finish(true); };
    dlg.append(form);
    document.body.append(dlg);
    dlg.showModal();
    cancel.focus();
  });
}
