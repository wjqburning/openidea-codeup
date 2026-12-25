"use strict";

// Each page owns one trigger. Removing a picker, comparison or patch also
// disconnects its observer, including while the trigger is off screen.
customElements.define("page-end", class extends HTMLElement {
  connectedCallback() {
    this.observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting || !this.isConnected || !this.getClientRects().length) return;
      this.remove();
      this.load();
    });
    this.observer.observe(this);
  }

  disconnectedCallback() {
    this.observer.disconnect();
  }
});

function loadAtEnd(container, load) {
  const marker = node("page-end");
  marker.load = load;
  container.append(marker);
}

const sharedPickerStrings = {
  memberSelf: ["You", "我"],
  repositoryViewer: ["Viewer", "浏览者"],
  repositoryDeveloper: ["Developer", "开发者"],
  repositoryAdmin: ["Repository administrator", "库管理员"],
  selectMatches: ["Select all matches", "全选匹配项"],
  clearMatches: ["Deselect matches", "取消全选"],
  selectedCount: ["{n} selected", "已选 {n} 人"],
  moreChoices: ["Load more", "加载更多"],
  searchLabels: ["Search repository labels", "搜索代码库类标"],
  description: ["Description", "描述"],
  confirm: ["Confirm", "确定"],
  newLabel: ["New", "新建"],
  manage: ["Manage", "管理"],
  labelName: ["Label name", "类标名称"],
  save: ["Save", "保存"],
  labelNotice: ["Saving updates the repository immediately.", "保存后立即更新仓库类标。"],
  newLabelTitle: ["New repository label", "新建仓库类标"],
  editLabel: ["Edit repository label", "编辑仓库类标"],
  empty: ["No matches", "没有匹配结果"],
  cancel: ["Cancel", "取消"],
};

document.body.insertAdjacentHTML("beforeend", `
  <dialog id="label-editor" aria-labelledby="label-heading">
    <form>
      <strong id="label-heading"></strong>
      <label><span data-text="labelName"></span><input name="labelName" required autocomplete="off"></label>
      <label><span data-text="description"></span><input name="description" autocomplete="off"></label>
      <div class="colors"></div>
      <p class="muted" data-text="labelNotice"></p>
      <p role="alert" class="error"></p>
      <div class="actions">
        <button type="button" data-text="cancel"></button>
        <button type="submit" class="primary" data-text="save"></button>
      </div>
    </form>
  </dialog>
`);

function editLabel(label, colors, onSaved, send) {
  const dialog = $("label-editor");
  for (const el of dialog.querySelectorAll("[data-text]")) el.textContent = t(el.dataset.text);
  const form = dialog.querySelector("form");
  const name = form.elements.labelName;
  const description = form.elements.description;
  const error = form.querySelector(".error");
  $("label-heading").textContent = t(label ? "editLabel" : "newLabelTitle");
  error.textContent = "";
  name.value = label?.name || "";
  description.value = label?.description || "";
  form.querySelector(".colors").replaceChildren(...colors.map(color => {
    const radio = node("input");
    radio.type = "radio";
    radio.name = "color";
    radio.value = radio.title = color;
    radio.setAttribute("aria-label", color);
    radio.checked = color === (label?.color?.toUpperCase() || colors[0]);
    radio.required = true;
    radio.style.backgroundColor = color;
    return radio;
  }));
  const cancel = form.querySelector('[type="button"]');
  cancel.onclick = () => dialog.close();
  dialog.oncancel = event => { if (cancel.disabled) event.preventDefault(); };
  form.onsubmit = async event => {
    event.preventDefault();
    if (cancel.disabled || !name.value.trim()) return;
    const data = { labelId: label?.id, name: name.value, description: description.value, color: form.elements.color.value };
    for (const control of form.elements) control.disabled = true;
    error.textContent = "";
    try {
      const saved = await send("saveLabel", data);
      dialog.close();
      if (saved) onSaved(saved);
    } catch (reason) {
      error.textContent = reason.message;
    } finally {
      for (const control of form.elements) control.disabled = false;
    }
  };
  dialog.showModal();
  name.focus();
}

function labelDot(color) {
  const dot = node("span", "label-dot");
  if (/^#[0-9a-f]{6}$/i.test(color)) dot.style.backgroundColor = color;
  return dot;
}

function appendPickerActions(actions, dismiss, confirm) {
  actions.append(button(t("cancel"), dismiss, "cancel-selection"), confirm);
}

function openOnArrowDown(trigger) {
  trigger.onkeydown = event => {
    if (event.key === "ArrowDown" && !event.isComposing) {
      event.preventDefault();
      if (trigger.getAttribute("aria-expanded") !== "true") trigger.click();
    }
  };
}

function searchOnInput(input, search) {
  input.oninput = event => { if (!event.isComposing) search(); };
  input.oncompositionend = search;
}

function pickerSearch(panel, placeholder) {
  const box = node("label", "search-box");
  const input = node("input");
  input.type = "search";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.placeholder = placeholder;
  input.setAttribute("aria-label", placeholder);
  box.append(iconNode("search"), input);
  panel.prepend(box);
  return input;
}

function pickerRow(label, run, icon = "check") {
  const row = button("", run, "option");
  row.title = label;
  row.append(iconNode(icon), node("span", "ellipsis", label));
  return row;
}

function focusMenuItem(menu, event) {
  const items = [...menu.querySelectorAll("button:enabled")].filter(item => item.getClientRects().length);
  if (!items.length) return;
  const next = moveRow(menu, items, event.target, event.key, true);
  if (!next) return;
  event.preventDefault();
  next.focus({ preventScroll: true });
  next.scrollIntoView({ block: "nearest" });
}

// Template summaries use native details. Action buttons own a hidden menu.
function bindMenu(anchor, menu) {
  const details = anchor.closest("details");
  const group = anchor.parentElement;
  const isOpen = () => details ? details.open : !menu.hidden;
  function toggle(open) {
    if (details) details.open = open;
    else {
      menu.hidden = !open;
      anchor.setAttribute("aria-expanded", String(open));
    }
  }
  if (!details) {
    anchor.onclick = () => toggle(!isOpen());
    menu.addEventListener("click", () => toggle(false));
  }
  group.addEventListener("keydown", event => {
    if (event.isComposing || event.defaultPrevented) return;
    if (event.target !== anchor && !menu.contains(event.target)) return;
    if (event.key === "Escape" && isOpen()) {
      event.preventDefault();
      toggle(false);
      anchor.focus();
      return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    if (!isOpen() && !event.key.startsWith("Arrow")) return;
    toggle(true);
    focusMenuItem(menu, event);
  });
  const outside = event => {
    if (isOpen() && !menu.contains(event.target) && !anchor.contains(event.target)) toggle(false);
  };
  document.addEventListener("pointerdown", outside);
  document.addEventListener("focusin", outside);
  window.addEventListener("blur", () => toggle(false));
}

// Keep the popup's height while replacing results. Old choices must not
// remain selectable under a different query, even during the debounce.
function pendingChoices(list, pending) {
  if (pending) {
    if (list.childElementCount) list.style.flexBasis = list.getBoundingClientRect().height + "px";
    list.setAttribute("aria-busy", "true");
  } else {
    list.style.removeProperty("flex-basis");
    list.removeAttribute("aria-busy");
  }
}

// Search, retry and scroll paging share one generation per open picker.
function pagedChoices(results, load, render, onPage, keyOf = row => row.id) {
  const seen = new Set();
  let generation = 0;
  let timer;
  function reset(pending) {
    generation++;
    clearTimeout(timer);
    pendingChoices(results, pending);
    seen.clear();
    results.replaceChildren();
    results.scrollTop = 0;
  }
  async function fetchPage(page, query, token) {
    if (generation !== token) return;
    results.setAttribute("aria-busy", "true");
    try {
      const response = await load(page, query);
      if (generation !== token) return;
      const previousSize = seen.size;
      for (const row of response.rows) {
        const key = keyOf(row);
        if (seen.has(key)) continue;
        const option = render(row, seen.size);
        if (!option) continue;
        seen.add(key);
        results.append(option);
      }
      onPage(response);
      if (response.more && response.rows.length) {
        const next = () => fetchPage(page + 1, query, token);
        if (seen.size > previousSize) loadAtEnd(results, next);
        else {
          // Repeated pages leave the observer in view. Keep paging explicit until progress resumes.
          const more = button(t("moreChoices"), () => { more.remove(); void next(); }, "text-action");
          results.append(more);
        }
      } else if (!results.querySelector(".option")) {
        results.append(node("p", "muted", t("empty")));
      }
    } catch (error) {
      if (generation !== token) return;
      const failure = node("p", "muted", error.message);
      const retry = button(t("retry"), () => {
        failure.remove();
        retry.remove();
        void fetchPage(page, query, token);
      });
      results.append(failure, retry);
    } finally {
      if (generation === token) pendingChoices(results, false);
    }
  }
  function search(value, delay = 0) {
    reset(true);
    const token = generation;
    const run = () => void fetchPage(1, value.trim(), token);
    if (delay) timer = setTimeout(run, delay);
    else run();
  }
  return { search, clear: () => reset(false) };
}

// Open above a field near the footer, keeping the controls outside the scrolling list.
function fieldPopup(anchor, panel, onOpen, onClose) {
  const scroll = anchor.closest(".scroll, .facts") || document.body;
  function place() {
    if (panel.hidden) return;
    const box = anchor.getBoundingClientRect();
    const bounds = scroll.getBoundingClientRect();
    if (box.bottom < bounds.top || box.top > bounds.bottom) return close();
    // The host paints the native Diff above the WebView, regardless of z-index.
    const review = scroll.querySelector('[role="tabpanel"]:not([hidden]) .native-review');
    const bottom = review ? Math.min(bounds.bottom, review.getBoundingClientRect().top) : bounds.bottom;
    const below = bottom - box.bottom - 10;
    const above = box.top - bounds.top - 10;
    const up = below < 312 && above > below;
    panel.style.maxHeight = Math.max(0, up ? above : below) + "px";
    panel.style.top = up ? "auto" : box.bottom + 4 + "px";
    panel.style.bottom = up ? innerHeight - box.top + 4 + "px" : "auto";
    panel.style.left = Math.max(8, Math.min(box.left, innerWidth - panel.offsetWidth - 8)) + "px";
  }
  function close(reason) {
    if (panel.hidden) return;
    panel.hidden = true;
    anchor.setAttribute("aria-expanded", "false");
    document.removeEventListener("pointerdown", outside);
    document.removeEventListener("focusin", outside);
    document.removeEventListener("keydown", navigate);
    scroll.removeEventListener("scroll", place);
    window.removeEventListener("resize", place);
    onClose(reason);
  }
  function open() {
    if (!panel.hidden) return;
    panel.hidden = false;
    anchor.setAttribute("aria-expanded", "true");
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    document.addEventListener("keydown", navigate);
    scroll.addEventListener("scroll", place);
    window.addEventListener("resize", place);
    place();
    if (!panel.hidden) onOpen?.();
  }
  const inside = target => anchor.contains(target) || panel.contains(target);
  function outside(event) {
    if (!inside(event.target) && !event.target.closest("dialog")) close("outside");
  }
  function navigate(event) {
    if (event.defaultPrevented || panel.hidden || event.isComposing || !inside(event.target)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      anchor.focus();
      close();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const list = panel.querySelector(".choices");
      if (!list || (!list.contains(event.target) && event.target.type !== "search")) return;
      event.preventDefault();
      const rows = [...list.querySelectorAll("button:enabled, input:enabled")];
      const index = rows.indexOf(event.target);
      if (event.key === "ArrowDown") rows[index + 1]?.focus();
      else if (index > 0) rows[index - 1].focus();
      else (panel.querySelector('.search-box:not([hidden]) input') || anchor).focus();
    }
  }
  return { open, close };
}

// Keep the caret in the search box and restore the cursor after remote paging.
let choiceSequence = 0;
function choiceKeys(input, list, apply) {
  if (!list.id) list.id = "choices-" + (++choiceSequence);
  list.setAttribute("role", "listbox");
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-controls", list.id);
  input.setAttribute("aria-expanded", "true");
  input.setAttribute("aria-autocomplete", "list");
  let active;
  const selector = '[role="option"]';
  const options = () => [...list.querySelectorAll(selector)];
  function highlight(row) {
    active?.classList.remove("highlight");
    active = row;
    if (!row) return input.removeAttribute("aria-activedescendant");
    row.classList.add("highlight");
    input.setAttribute("aria-activedescendant", row.id);
  }
  input.onkeydown = event => {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      if (apply && (event.metaKey || event.ctrlKey)) apply();
      else if (list.contains(active)) active.click();
      return;
    }
    if (!["ArrowUp", "ArrowDown", "PageUp", "PageDown"].includes(event.key)) return;
    event.preventDefault();
    const row = moveRow(list, options(), active, event.key);
    if (row) {
      highlight(row);
      row.scrollIntoView({block: "nearest"});
    }
  };
  list.addEventListener("pointermove", event => {
    const row = event.target.closest(selector);
    if (row && row !== active) highlight(row);
  });
  return preferred => {
    const rows = options();
    highlight(rows.find(row => row.dataset.id === active?.dataset.id) || preferred || rows[0]);
  };
}

function choice(label, checked, run) {
  const el = pickerRow(label, run);
  el.setAttribute("aria-pressed", String(checked));
  return el;
}

function memberNameKey(row) {
  return row.name.trim().toLowerCase();
}

function showMember(item, row, viewer, duplicate) {
  const name = item.querySelector(".ellipsis");
  const avatar = authorAvatar(row.name);
  name.before(avatar);
  if (/^data:image\/(png|jpeg|webp|gif);base64,/i.test(row.avatar)) {
    const image = node("img");
    image.alt = "";
    image.onload = () => avatar.replaceChildren(image);
    image.src = row.avatar;
  }
  if (row.id === viewer) item.append(node("span", "member-self", t("memberSelf")));
  const level = {20:"repositoryViewer", 30:"repositoryDeveloper", 40:"repositoryAdmin"}[row.accessLevel];
  const details = [row.name, row.email, row.username, level && t(level)];
  item.title = [...new Set(details.filter(Boolean))].join("\n");
  if (duplicate) {
    const account = row.username?.replace(/^aliyun_ram:/, "");
    const hint = [row.email, account].find(value => value && value.toLowerCase() !== memberNameKey(row));
    if (hint) item.append(node("small", "ellipsis", hint));
  }
}

// One checked set survives local filtering, server search and page changes.
function multiChoices(popup, { input, members, selected, clearLabel, editing = false, load, apply, exclude, onSelection }) {
  const base = new Map(), rows = new Map();
  const list = node("div", "choices");
  const warning = node("div", "choice-warning");
  warning.setAttribute("role", "alert");
  let timer, serial = 0, more = false, page = 1, retryPage;
  const matches = new Map();
  const count = node("span");
  const bulk = button("", () => {
    const clear = allMatched();
    for (const [id, row] of matches) {
      if (clear) selected.delete(id);
      else selected.set(id, row);
    }
    paint();
  }, "text-action");
  function allMatched() {
    return matches.size > 0 && [...matches.keys()].every(id => selected.has(id));
  }
  if (members) {
    const selection = node("div", "member-selection");
    count.setAttribute("aria-live", "polite");
    selection.append(bulk, count);
    bulk.disabled = true;
    popup.append(selection);
  }
  popup.append(warning, list);
  list.setAttribute("aria-busy", "true");
  if (input) list.setAttribute("aria-multiselectable", "true");
  const syncCursor = input && choiceKeys(input, list, apply);
  let searching = false, initial, viewer;
  // Repository and search responses can carry different fields for one person.
  // Keep the profile with the selection even after clearing a remote search.
  function remember(target, row) {
    if (members) {
      const previous = base.get(row.id) || rows.get(row.id) || selected.get(row.id);
      if (previous) {
        row = {
          ...row,
          name: base.get(row.id)?.name || row.name,
          username: row.username || previous.username,
          email: row.email || previous.email,
          accessLevel: row.accessLevel ?? previous.accessLevel,
          avatar: row.avatar || previous.avatar,
        };
        if (base.has(row.id)) base.set(row.id, row);
        if (selected.has(row.id)) selected.set(row.id, row);
      }
    }
    target.set(row.id, row);
  }
  function paint() {
    const top = list.scrollTop;
    matches.clear();
    const focused = list.contains(document.activeElement) ? document.activeElement.dataset.id : undefined;
    const q = input?.value.trim().toLowerCase() || "";
    const all = new Map(q ? [...rows, ...base] : [...base, ...rows]);
    for (const [id, row] of selected) if (!all.has(id)) all.set(id, row);
    list.replaceChildren();
    if (clearLabel) {
      const clear = choice(clearLabel, !editing && !selected.size, () => {
        selected.clear();
        paint();
      });
      clear.dataset.id = "";
      if (editing) {
        clear.removeAttribute("aria-pressed");
        clear.firstChild.remove();
        clear.disabled = !selected.size;
      }
      list.append(clear);
    }
    const nameCounts = new Map();
    if (members) {
      for (const [id, row] of all) {
        if (exclude?.has(id)) continue;
        const key = memberNameKey(row);
        nameCounts.set(key, (nameCounts.get(key) || 0) + 1);
      }
    }
    for (const [id, row] of all) {
      if (exclude?.has(id)) continue;
      const matchesQuery = rows.has(id) || (q
        ? [row.name, row.detail, row.username, row.email].some(value => value && matchOffsets(value, q))
        : !editing || base.has(id));
      if (matchesQuery) matches.set(id, row);
      else if (!selected.has(id)) continue;
      const item = choice(row.name, selected.has(id), () => {
        if (selected.has(id)) selected.delete(id);
        else selected.set(id, row);
        paint();
      });
      if (input && matchesQuery) {
        item.id = list.id + "-" + matches.size;
        item.setAttribute("role", "option");
        item.setAttribute("aria-selected", String(selected.has(id)));
      }
      item.dataset.id = id;
      if (members) showMember(item, row, viewer, nameCounts.get(memberNameKey(row)) > 1);
      else if (row.detail) {
        item.append(node("small", "ellipsis", row.detail));
        item.title += "\n" + row.detail;
      }
      if (q && matchesQuery) {
        for (const part of item.querySelectorAll(".ellipsis")) markMatch(part, q);
      }
      if (row.color) item.querySelector(".ellipsis").before(labelDot(row.color));
      list.append(item);
    }
    if (members) {
      count.textContent = t("selectedCount").replace("{n}", selected.size);
      bulk.textContent = t(allMatched() ? "clearMatches" : "selectMatches");
      bulk.disabled = !matches.size;
      onSelection?.(bulk, allMatched(), q);
    }
    syncCursor?.();
    if (focused !== undefined) {
      const previous = Array.from(list.children).find(item => item.dataset.id === focused);
      (previous || list.firstElementChild || input)?.focus({ preventScroll: true });
    }
    if (!searching && retryPage) list.append(button(t("retry"), () => lookup(retryPage), "text-action"));
    else if (!searching && more) {
      list.append(button(t("moreChoices"), () => lookup(page + 1), "text-action"));
      loadAtEnd(list, () => lookup(page + 1));
    }
    list.scrollTop = top;
    if (!searching && !matches.size && !warning.textContent) list.append(node("p", "muted", t("empty")));
  }
  async function lookup(next) {
    if (!list.isConnected || (searching && next > 1)) return;
    searching = true;
    retryPage = null;
    list.querySelector("page-end")?.remove();
    list.querySelector(".text-action")?.setAttribute("disabled", "");
    pendingChoices(list, true);
    const id = ++serial;
    try {
      const query = input.value.trim();
      const data = await load(next, query);
      if (!list.isConnected || serial !== id) return;
      if (!query && next === 1) {
        // A successful retry must survive typing a search and clearing it again.
        setInitial(data);
        return;
      }
      if (data.error) throw new Error(data.error);
      const previousSize = rows.size;
      viewer = data.viewer ?? viewer;
      for (const row of data.rows) remember(rows, row);
      page = next;
      more = data.more && rows.size > previousSize;
      warning.textContent = "";
    } catch (e) {
      if (!list.isConnected || serial !== id) return;
      warning.textContent = e.message;
      retryPage = next;
    }
    searching = false;
    pendingChoices(list, false);
    paint();
  }
  function setInitial(data) {
    if (initial !== data) {
      initial = data;
      viewer = data.viewer ?? viewer;
      base.clear();
      for (const row of data.rows) remember(base, row);
    }
    searching = false;
    pendingChoices(list, false);
    more = data.more;
    retryPage = data.error ? 1 : null;
    warning.textContent = data.error || "";
    paint();
  }
  function start(data) {
    setInitial(data);
    if (input) {
      const search = () => {
        clearTimeout(timer);
        serial++;
        searching = Boolean(input.value.trim());
        pendingChoices(list, searching);
        rows.clear();
        list.scrollTop = 0;
        page = 1;
        if (!searching) return setInitial(initial);
        retryPage = null;
        more = false;
        warning.textContent = "";
        paint();
        timer = setTimeout(() => lookup(1), 250);
      };
      searchOnInput(input, search);
      if (input.value) search();
    }
  }
  return { start, list, warning, paint };
}
