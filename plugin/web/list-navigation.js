"use strict";

// Prefer an exact substring. Keep numbered requests and account IDs literal.
function matchOffsets(text, query) {
  const value = text.toLowerCase(), term = query.toLowerCase();
  const at = value.indexOf(term);
  if (at >= 0) return [[at, at + term.length]];
  if (/\d/.test(term)) return null;
  const offsets = [];
  let next = 0;
  for (const letter of term) {
    const start = value.indexOf(letter, next);
    if (start < 0) return null;
    next = start + letter.length;
    if (offsets.at(-1)?.[1] === start) offsets.at(-1)[1] = next;
    else offsets.push([start, next]);
  }
  return offsets;
}

function markMatch(label, query) {
  const text = label.textContent;
  if (label.childElementCount) label.textContent = text;
  if (!query) return true;
  const offsets = matchOffsets(text, query);
  if (!offsets) return false;
  const content = document.createDocumentFragment();
  let end = 0;
  for (const [from, to] of offsets) {
    content.append(text.slice(end, from), node("mark", "match", text.slice(from, to)));
    end = to;
  }
  content.append(text.slice(end));
  label.replaceChildren(content);
  return true;
}

function moveRow(list, rows, current, key, wrap = false) {
  if (!rows.length) return;
  const index = rows.indexOf(current);
  const last = rows.length - 1;
  const step = Math.max(1, Math.floor(list.clientHeight / rows[0].offsetHeight) - 1);
  switch (key) {
    case "Home": return rows[0];
    case "End": return rows[last];
    case "ArrowUp": return rows[wrap && index === 0 ? last : Math.max(0, index - 1)];
    case "ArrowDown": return rows[wrap && index === last ? 0 : Math.min(last, index + 1)];
    case "PageUp": return rows[Math.max(0, index - step)];
    case "PageDown": return rows[Math.min(last, index + step)];
  }
}

// Keep keyboard focus on the list while typing. Only loaded rows participate.
function quickSearch(list, output, selector, activate, filter) {
  let query = "", timer, lastHit;
  const rows = () => [...list.querySelectorAll(selector)];
  const label = node("span");
  output.append(label);
  output.hidden = true;
  if (filter) {
    output.append(filter);
    list.tabIndex = -1;
    filter.onmousedown = event => event.preventDefault();
    filter.onclick = () => {
      filter.setAttribute("aria-pressed", String(filter.getAttribute("aria-pressed") !== "true"));
      const hits = update();
      if (!hits.includes(document.activeElement)) focus(hits[0] || list);
    };
  }
  function update() {
    const all = rows();
    const matching = [];
    const only = filter?.getAttribute("aria-pressed") === "true";
    for (const row of all) {
      let match = false;
      for (const part of row.querySelectorAll(".find-text")) {
        if (markMatch(part, query)) match = true;
      }
      if (match) matching.push(row);
    }
    const visible = query && only ? new Set(matching) : null;
    for (const row of all) row.hidden = !!visible && !visible.has(row);
    output.hidden = !query;
    label.textContent = query && !matching.length ? query + " · " + t("empty") : query;
    output.classList.toggle("no-match", !matching.length);
    clearTimeout(timer);
    if (query && !only) timer = setTimeout(clear, 1800);
    return matching;
  }
  function clear() {
    if (!query) return;
    query = "";
    update();
    if (document.activeElement === list) focus(list.contains(lastHit) ? lastHit : rows()[0]);
    lastHit = null;
  }
  function focus(row) {
    row?.focus({ preventScroll: true });
    row?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
  function type(value) {
    if (!value) return clear();
    query = value.slice(0, 256);
    if (document.activeElement.matches(selector)) lastHit = document.activeElement;
    const matching = update();
    // Keep the keyboard on the list when filtering hides the last result.
    if (!matching.includes(document.activeElement)) focus(matching[0] || (filter && list));
  }
  list.addEventListener("focusout", event => {
    if (event.relatedTarget && !list.contains(event.relatedTarget) && !output.contains(event.relatedTarget)) clear();
  });
  list.addEventListener("paste", event => {
    const value = event.clipboardData?.getData("text/plain").split(/\r?\n/)[0];
    if (!value) return;
    event.preventDefault();
    type(query + value);
  });
  list.addEventListener("keydown", event => {
    if (event.defaultPrevented || event.isComposing || event.altKey) return;
    const { key, target } = event;
    if (!target.matches(selector) && !(target === list && query)) return;
    if (key === "Enter" || key === "F4" || key === "ArrowDown" && event.metaKey) {
      event.preventDefault();
      if (target === list || query && output.classList.contains("no-match")) return;
      clear();
      activate(target);
      return;
    }
    if (event.metaKey || event.ctrlKey) return;
    if (key === "Escape" && query) {
      event.preventDefault();
      clear();
    } else if (key === "Backspace" && query || key.length === 1 && (key !== " " || query)) {
      event.preventDefault();
      type(key === "Backspace" ? query.slice(0, -1) : query + key);
    } else if (["ArrowDown","ArrowUp","Home","End","PageDown","PageUp"].includes(key)) {
      event.preventDefault();
      focus(moveRow(list, query ? update() : rows(), target, key, true));
    }
  });
  return { clear, refresh() { if (query) update(); } };
}
