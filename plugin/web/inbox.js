"use strict";
const strings = {
  timeout: ["Codeup timed out. Refresh to retry.", "请求超时，请刷新重试。"],
  all: ["All", "全部"], ok: ["OK", "确定"], cancel: ["Cancel", "取消"],
  more: ["Load more", "加载更多"], search: ["Search", "搜索"], empty: ["No matches", "无匹配结果"],
  searchHint: ["Title, MR link, !number or id:business-id", "输入标题、MR 链接、!编号或 id:业务ID"],
  newLabel: ["New", "新建"], manage: ["Manage", "管理"],
};
// Each mounted inbox gets its own editor keys, including duplicate project windows.
const windowKey = Array.from(crypto.getRandomValues(new Uint32Array(4)));
const send = (action, key, wait) => request(action, { key, window: windowKey }, wait);
window.addEventListener("pagehide", event => {
  if (!event.persisted) openidea.postMessage(JSON.stringify({ id: 0, action: "release", window: windowKey }));
});
const popup = $("options");
let scopes, anchor, generation = 0;
listenForReplies(message => {
  if (message.event === "reviewMounted") {
    send("bind", message.key).catch(error => { $("error").textContent = error.message; });
  }
  if (message.event === "updated") render(message.review);
  if (message.event === "selection") highlight(message.selected);
});
function hide() {
  generation++;
  popup.hidden = true;
  popup.replaceChildren();
  anchor?.setAttribute("aria-expanded", "false");
  anchor = null;
}
function show(el, compact) {
  const same = anchor === el;
  hide();
  if (same) return false;
  anchor = el;
  el.setAttribute("aria-expanded", "true");
  popup.classList.toggle("compact", compact);
  popup.hidden = false;
  const box = el.getBoundingClientRect();
  popup.style.left = Math.max(3, Math.min(box.left, innerWidth - popup.offsetWidth - 4)) + "px";
  popup.style.top = Math.min(box.bottom + 3, innerHeight * .45) + "px";
  popup.style.maxHeight = Math.min(380, innerHeight - popup.offsetTop - 5) + "px";
  return true;
}
document.addEventListener("pointerdown", event => {
  if (!popup.contains(event.target) && !anchor?.contains(event.target)) hide();
});
document.addEventListener("keydown", event => {
  if (event.key === "Escape") { anchor?.focus(); hide(); }
});
window.addEventListener("resize", hide);

async function act(action, key) {
  if (document.body.hasAttribute("aria-busy")) return;
  hide();
  document.body.setAttribute("aria-busy", "true");
  $("error").textContent = "";
  try {
    // OpenIDEA pauses the task deadline during the 180s browser callback wait.
    const login = action === "button" && key === "login";
    const data = await send(action, key, login ? 180_000 : 0);
    if (data.locale) setLocale(data.locale);
    if (data.scopes) scopes = data.scopes;
    render(data.review);
    if (action === "search" || action === "apply" || action === "scope" || (action === "button" && !["openidea.loadMore", "retry-page", "new-mr"].includes(key))) $("requests").scrollTop = 0;
  } catch (error) {
    $("error").textContent = error.message;
  } finally {
    document.body.removeAttribute("aria-busy");
  }
}

function highlight(key) {
  for (const row of $("requests").querySelectorAll("[data-request]")) {
    const pressed = String(row.dataset.request === key);
    if (row.getAttribute("aria-pressed") !== pressed) row.setAttribute("aria-pressed", pressed);
  }
}

function render(data) {
  if (scopes) $("scope").replaceChildren(scopes.find(s => s.selected).label, iconNode("chevron-down"));
  const list = $("requests");
  const scroll = list.scrollTop;
  $("tools").replaceChildren();
  $("states").replaceChildren();
  $("filters").replaceChildren();
  const fragment = document.createDocumentFragment();
  for (const row of data.rows) {
    if (!row.key.startsWith("mr:")) {
      fragment.append(node("p", row.key === "error" ? "inbox-error" : "", row.label));
      continue;
    }
    const el = button(row.label, () => act("select", row.key));
    el.prepend(iconNode("toolwindow-pull-requests"));
    el.dataset.request = row.key;
    el.append(node("span", "", "   " + row.detail));
    el.title = row.label + "\n" + row.detail;
    fragment.append(el);
  }
  for (const { id, enabled, label, icon } of data.toolbar) {
    const field = id.startsWith("openidea.filter.") && id.split(".").at(-1);
    const run = () => {
      if (field) return filter(el, field);
      if (id === "search") return search(el, data.search);
      return act("button", id);
    };
    const el = expui.has(icon) ? iconButton(label, icon, run) : button(label, run);
    if (field) el.append(iconNode("chevron-down"));
    el.title = label;
    el.setAttribute("aria-label", label);
    el.disabled = !enabled;
    if (field) $("filters").append(el);
    else if (id.startsWith("openidea.choice.")) {
      el.setAttribute("aria-pressed", String(id.startsWith("openidea.choice.on.")));
      $("states").append(el);
    } else if (id === "openidea.loadMore" || id === "retry-page") {
      el.className = "inbox-more";
      if (id === "openidea.loadMore") el.dataset.next = "";
      fragment.append(el);
    } else $("tools").append(el);
  }
  list.replaceChildren(fragment);
  highlight(data.selected);
  list.scrollTop = scroll;
  $("summary").textContent = data.status || "";
}

function choice(label, checked, run) {
  const el = button(label, run);
  el.prepend(iconNode("check"));
  el.setAttribute("aria-pressed", String(checked));
  return el;
}
$("scope").onclick = () => {
  if (!scopes || !show($("scope"), true)) return;
  const list = node("div", "inbox-choices");
  for (const s of scopes) list.append(choice(s.label, s.selected, () => act("scope", s.id)));
  popup.append(list);
  list.querySelector("[aria-pressed=true]").focus();
};

function search(el, value = "") {
  if (!show(el, false)) return;
  const form = node("form", "inbox-buttons");
  const input = node("input");
  input.type = "search";
  input.placeholder = t("searchHint");
  input.setAttribute("aria-label", t("search"));
  input.value = value;
  const submit = node("button", "primary", t("search"));
  submit.type = "submit";
  form.onsubmit = event => {
    event.preventDefault();
    void act("search", input.value);
  };
  form.append(input, button(t("cancel"), () => { hide(); el.focus(); }), submit);
  popup.append(form);
  input.focus();
  input.select();
}

async function filter(el, field) {
  if (!show(el, field === "kinds")) return;
  const token = generation;
  const selected = new Map(), base = new Map(), rows = new Map();
  const input = node("input");
  input.placeholder = t("search");
  const list = node("div", "inbox-choices");
  const warning = node("div", "inbox-warning");
  const actions = node("div", "inbox-buttons");
  const apply = () => act("apply", [...selected.keys()]);
  const single = field === "target";
  let timer, serial = 0, more = false, page = 1;
  popup.append(warning, list, actions);
  function paint() {
    const all = new Map([...rows, ...base, ...selected]);
    const q = input.value.trim().toLowerCase();
    list.replaceChildren(choice(t("all"), !selected.size, () => {
      selected.clear();
      if (single) apply(); else paint();
    }));
    for (const [id, row] of all) {
      if (!rows.has(id) && !selected.has(id) && ![row.name, row.detail].some(v => v?.toLowerCase().includes(q))) continue;
      const item = choice(row.name, selected.has(id), () => {
        if (single) selected.clear();
        if (selected.has(id)) selected.delete(id);
        else selected.set(id, row);
        if (single) apply(); else paint();
      });
      if (row.detail) item.append(node("small", "", row.detail));
      if (/^#[a-f0-9]{6}$/i.test(row.color)) item.style.borderLeft = "3px solid " + row.color;
      list.append(item);
    }
    if (more) list.append(button(t("more"), () => lookup(page + 1), "link"));
    if (list.childElementCount === 1 && !warning.textContent) list.append(node("p", "muted", t("empty")));
  }
  async function lookup(next) {
    const id = ++serial;
    try {
      const data = await send("lookup", { query: input.value, page: next });
      if (generation !== token || serial !== id) return;
      for (const row of data.rows) rows.set(row.id, row);
      page = next;
      more = data.more;
      warning.textContent = data.error || "";
      paint();
    } catch (e) { if (serial === id) warning.textContent = e.message; }
  }
  async function label(create) {
    try {
      const row = await send("label", create);
      if (row && token === generation) { selected.set(row.id, row); paint(); }
    } catch (e) { warning.textContent = e.message; }
  }
  try {
    const data = await send("filter", field);
    if (token !== generation) return;
    for (const row of data.selected) selected.set(row.id, row);
    for (const row of data.rows) base.set(row.id, row);
    more = data.more;
    warning.textContent = data.error || "";
    if (data.manage) actions.append(button(t("newLabel"), () => label(true), "link"), button(t("manage"), () => label(false), "link"));
    if (!single) actions.append(button(t("cancel"), hide), button(t("ok"), apply, "primary"));
    if (field !== "kinds") {
      popup.prepend(input);
      input.focus();
      input.oninput = () => {
        clearTimeout(timer);
        serial++;
        rows.clear();
        more = !input.value.trim() && data.more;
        page = 1;
        warning.textContent = "";
        paint();
        if (input.value.trim()) timer = setTimeout(() => { if (token === generation) lookup(1); }, 250);
      };
    }
    paint();
  } catch (e) { warning.textContent = e.message; }
}

$("requests").addEventListener("scroll", () => {
  const list = $("requests");
  if (list.scrollTop > 0 && list.scrollHeight - list.scrollTop - list.clientHeight < 60) {
    list.querySelector("[data-next]")?.click();
  }
});
void act("load");
