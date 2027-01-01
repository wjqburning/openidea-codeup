"use strict";
const strings = {
  ...sharedPickerStrings, ...branchStrings, ...referenceStrings,
  branchBadge: ["Current branch", "当前分支"],
  cloudSearch: ["Search Codeup", "云端搜索"],
  localFind: ["Find in loaded rows", "本地查找"],
  clearFilter: ["Clear filter", "清除筛选"],
  listOptions: ["Sort & creation dates", "排序与创建日期"],
  updatedDesc: ["Recently updated", "最近更新"], updatedAsc: ["Least recently updated", "最早更新"],
  createdDesc: ["Newest first", "最新创建"], createdAsc: ["Oldest first", "最早创建"],
  createdFrom: ["Created from", "创建起始日"], createdThrough: ["Through", "创建截止日"],
  applyOptions: ["Apply", "应用"], clearDates: ["Clear dates", "清空日期"],
  states: ["Merge request status", "合并请求状态"],
  retry: mrStrings.retry,
  offline: ["Showing saved results. Refresh to retry.", "正在显示上次结果，请刷新重试。"],
  pendingOffline: ["Refresh to reconnect and open Needs my review.", "请刷新重试，恢复连接后将打开待评审列表。"],
  timeout: ["Codeup timed out. Refresh to retry.", "请求超时，请刷新重试。"],
  all: ["All", "全部"],
  search: ["Search", "搜索"],
  recent: ["Recent searches & filters", "最近搜索与筛选"],
  clearHistory: ["Clear history", "清空历史"],
  currentBranch: ["Find MRs for current branch", "查找当前分支的 MR"],
  source: ["Source", "源分支"],
  unread: ["Unread", "未读"],
  conflict: ["Conflict", "冲突"], unresolved: ["Unresolved", "未解决"],
  markRead: ["Mark as read", "标为已读"],
  markUnread: ["Mark as unread", "标为未读"],
  beside: ["Open to the right", "在右侧打开"],
  onlyMatches: ["Show only matches", "只看匹配项"],
  repositories: ["Search repositories", "搜索代码库"],
  follow: ["Follow active file", "跟随当前文件"],
  searchHint: ["Title, MR link, !number or id:business-id", "输入标题、MR 链接、!编号或 id:业务ID"],
};
// Each mounted inbox gets its own editor keys, including duplicate project windows.
inboxWindow = Array.from(crypto.getRandomValues(new Uint32Array(4)));
let resume, checkout, focusedCheckout, focusTimer;
let repositories = [], follow = true;
const send = (action, key, wait) => request(action, { key, resume, checkout }, wait);
window.addEventListener("pagehide", event => {
  if (!event.persisted) openidea.postMessage(JSON.stringify({ id: 0, action: "release", window: inboxWindow }));
});
const popup = $("options");
let scopes, menu, targetPicker, reset, generation = 0;
let recent = [];
// A Tools command can arrive while the initial list or another action is loading.
let ready = false, connected = false, readOnlySnapshot = false;
const commands = [];
// Only a read-only notification may wait for recovery. The resume tag includes
// the window, account, repository, checkout and current query.
let pendingReviewTag;
const restoredWindows = new Map();
function attachRestored() {
  if (!ready || !resume) return;
  for (const [key, {window: previous, checkout: target}] of restoredWindows) {
    if (target && target !== checkout) continue;
    restoredWindows.delete(key);
    void send("attach", previous).catch(error => console.warn("Codeup tab attachment", error.message));
  }
}
function drainCommands() {
  if (!ready || document.body.hasAttribute("aria-busy") || !commands.length) return;
  const command = commands.shift();
  if (command.checkout && command.checkout !== checkout) {
    void act("repository", command.checkout, command);
  } else if (readOnlySnapshot && command.action === "scope" && command.key === "pending" && resume) {
    pendingReviewTag = resume.tag;
    $("error").textContent = t("pendingOffline");
    queueMicrotask(drainCommands);
  } else void act(command.action, command.key);
}
listenForReplies(message => {
  if (message.event === "editorRepository") {
    focusedCheckout = message.checkout;
    clearTimeout(focusTimer);
    if (focusedCheckout) focusTimer = setTimeout(followEditor, 150);
  }
  if (message.event === "windowFocused" ||
      (message.event === "revisit" && message.window.every((n, i) => n === inboxWindow[i]))) inboxReturn.revisit();
  if (message.event === "contextChanged") scheduleRefresh(600, true);
  if (message.event === "command" && message.action === "confirmMcp") {
    // Rust retains the intent and asks for confirmation in a native dialog.
    void send("confirmMcp", message.key, 120_000).then(result => {
      if (["applied", "partial"].includes(result.status)) scheduleRefresh(0, true);
    }).catch(error => { $("error").textContent = error.message; });
    return;
  }
  if (message.event === "command") {
    commands.push(message);
    drainCommands();
  }
  if (message.event === "reviewDue" && message.window.every((n, i) => n === inboxWindow[i])) {
    scheduleRefresh(0);
  }
  if (message.event === "restore") {
    if (message.window.every((n, i) => n === inboxWindow[i])) {
      if (!ready || !message.checkout || message.checkout === checkout) void act("load");
    } else {
      restoredWindows.set(message.window.join() + "/" + (message.checkout ?? ""), message);
      attachRestored();
    }
  }
  if (message.event === "updated") {
    render(message.review);
    scheduleCheck();
  }
  if (message.event === "selection") highlight(message.selected);
});
function hide() {
  menu?.close();
}

function show(el, onDismiss) {
  const same = el.getAttribute("aria-expanded") === "true";
  hide();
  targetPicker?.close();
  if (same) return false;
  popup.classList.toggle("compact", el === $("scope"));
  popup.setAttribute("aria-label", el.getAttribute("aria-label") || el.textContent);
  menu = fieldPopup(el, popup, null, reason => {
    generation++;
    popup.replaceChildren();
    menu = null;
    if (reason === "outside") onDismiss?.();
  });
  menu.open();
  return !popup.hidden;
}

// A newer list query can interrupt an older one. Resolve queued controls
// against the final list when their options depend on the selected status.
let listRead;
let pendingNavigation;
document.addEventListener("click", event => {
  if (!document.body.hasAttribute("aria-busy")) return;
  const button = event.target.closest("#states button, #filters button, #scope, [data-control=search]");
  if (!button) return;
  if (listRead && button.matches("#states button, #scope, [data-control=search]")) return;
  event.stopPropagation();
  event.preventDefault();
  const scope = currentScope;
  const index = [...$("states").children].indexOf(button);
  pendingNavigation = () => {
    if (scope !== currentScope) return;
    const target = index >= 0 ? $("states").children[index] : button === $("scope") ? button :
      [...document.querySelectorAll("[data-control]")].find(el => el.dataset.control === button.dataset.control);
    if (!target || target.disabled) return;
    target.focus({ preventScroll: true });
    target.click();
  };
}, true);
document.addEventListener("keydown", event => {
  if (event.key === "Escape") pendingNavigation = undefined;
});

async function act(action, key, afterSwitch) {
  const refresh = action === "button" && key === "refresh";
  const reconnect = refresh || ["load", "context", "repository", "tick", "revisit"].includes(action);
  if (readOnlySnapshot && !reconnect) {
    $("error").textContent = t("offline");
    queueMicrotask(drainCommands);
    return;
  }
  const query = ["scope", "options", "apply", "search", "recall"].includes(action) ||
    (action === "button" && (key.startsWith("openidea.choice.") ||
      (key.startsWith("clear-") && key !== "clear-history") ||
      ["reset", "refresh", "openidea.loadMore", "retry-page", "current-branch"].includes(key)));
  if (document.body.hasAttribute("aria-busy") && !(listRead && query)) return;
  if (listRead) pendingNavigation = undefined;
  const token = listRead = query ? Symbol() : null;
  if (popup.contains(document.activeElement)) {
    document.querySelector('[aria-controls="options"][aria-expanded="true"]')?.focus({ preventScroll: true });
  }
  hide();
  targetPicker?.close();
  const refreshButton = document.querySelector('[data-control="refresh"]');
  if (refresh) refreshButton?.setAttribute("aria-busy", "true");
  else refreshButton?.removeAttribute("aria-busy");
  document.body.setAttribute("aria-busy", "true");
  try {
    // OpenIDEA pauses the task deadline during the 180s browser callback wait.
    const login = action === "button" && key === "login";
    const data = await send(action, key, login ? 180_000 : 0);
    if (token !== listRead) return;
    if (action === "reviewWorktree" && data === null) return;
    if (action === "reference" && data === null) {
      $("error").textContent = "";
      if (key.operation !== "web") showCopied();
      return;
    }
    if (data.locale) setLocale(data.locale);
    if (data.connected != null) connected = data.connected;
    const wasAutomatic = automatic;
    if (data.automatic != null) automatic = data.automatic;
    if (wasAutomatic !== automatic || (automatic && action === "load")) armRefresh();
    if (data.scopes) scopes = data.scopes;
    if (data.repositories) {
      repositories = data.repositories;
      if (checkout !== data.checkout) {
        pendingNavigation = undefined;
        clearTimeout(checkTimer);
        ++checkGeneration;
        clearAssociation();
        previousReviews = null;
        requestedTicket = undefined;
      }
      checkout = data.checkout;
      renderRepository();
    }
    if (afterSwitch && checkout === afterSwitch.checkout && data.review.resume) commands.unshift(afterSwitch);
    $("error").textContent = "";
    render(data.review);
    if (reconnect || login || action === "scope" && key === "pending") {
      inboxReturn.fresh();
      if (!resume) {
        clearAssociation();
        previousReviews = null;
        clearTimeout(checkTimer);
        ++checkGeneration;
      } else if (refreshTicket == null) scheduleCheck();
      attachRestored();
    }
  } catch (error) {
    if (token === listRead) $("error").textContent = error.message;
  } finally {
    if (token !== listRead) return;
    listRead = undefined;
    refreshButton?.removeAttribute("aria-busy");
    document.body.removeAttribute("aria-busy");
    const pending = pendingNavigation;
    pendingNavigation = undefined;
    if (!commands.length) pending?.();
    drainCommands();
    schedulePage();
    scheduleBackground();
  }
}

function highlight(key) {
  for (const row of $("requests").querySelectorAll("[data-request]")) {
    const pressed = String(row.dataset.request === key);
    if (row.getAttribute("aria-pressed") !== pressed) row.setAttribute("aria-pressed", pressed);
  }
}

// Timers belong to this mounted window. Deferring while hidden avoids
// polling every open project and keeps a popup or draft undisturbed.
let automatic = false, refreshTimer, contextTimer, checkTimer, previousReviews = null, checkGeneration = 0;
function armRefresh() {
  clearTimeout(refreshTimer);
  void send("arm").catch(error => {
    // The host caps pending timers per plugin across all open windows.
    console.warn("Codeup review timer", error.message);
    if (automatic) scheduleRefresh(300_000);
  });
}
function deferListUpdate() {
  // The branch combobox stays expanded inside its hidden popup.
  return document.hidden || document.body.hasAttribute("aria-busy") || !quickFind.hidden ||
    document.querySelector(".field-popup:not([hidden])") !== null;
}
const inboxReturn = onReviewReturn(
  () => ready && connected && resume && contextTimer == null && refreshTicket == null && !deferListUpdate(),
  () => act("revisit")
);

function scheduleRefresh(delay, context = false) {
  clearTimeout(context ? contextTimer : refreshTimer);
  const timer = setTimeout(() => {
    if (!ready || deferListUpdate()) {
      scheduleRefresh(5000, context);
      return;
    }
    if (automatic && !context) armRefresh();
    if (context) {
      contextTimer = undefined;
      void act("context");
    } else if (automatic && resume) void act("tick");
  }, delay);
  if (context) contextTimer = timer;
  else refreshTimer = timer;
}
let associatedRow, associationTimer, associationGeneration = 0;

function markBranch(row) {
  associatedRow = row;
  for (const badge of requests.querySelectorAll(".branch-badge")) {
    badge.hidden = badge.closest("[data-request]").dataset.request !== row;
  }
}

function clearAssociation() {
  clearTimeout(associationTimer);
  ++associationGeneration;
  markBranch(null);
}

function scheduleCheck() {
  if (!connected || !resume || readOnlySnapshot) return;
  clearTimeout(checkTimer);
  const generation = ++checkGeneration;
  clearTimeout(associationTimer);
  const token = ++associationGeneration;
  associationTimer = setTimeout(async () => {
    try {
      const row = await send("association");
      if (token === associationGeneration) markBranch(row);
    } catch (error) {
      if (token !== associationGeneration) return;
      markBranch(null);
      console.warn("Codeup branch association", error.message);
    }
  }, 300);
  checkTimer = setTimeout(async () => {
    try {
      const data = await send("check", previousReviews);
      if (generation !== checkGeneration) return;
      if (data?.snapshot) previousReviews = data.snapshot;
      if (data?.cold && automatic) scheduleRefresh(600, true);
    } catch (error) {
      if (generation === checkGeneration) console.warn("Codeup review count", error.message);
    }
  }, 400);
}

let countTicket, refreshTicket, requestedTicket, backgroundTimer;
function scheduleBackground() {
  clearTimeout(backgroundTimer);
  const ticket = refreshTicket ?? countTicket;
  if (ticket == null || ticket === requestedTicket || document.hidden ||
      document.body.hasAttribute("aria-busy")) return;
  // Let navigation settle and paint the cached rows before contacting Codeup.
  backgroundTimer = setTimeout(() => {
    if (document.hidden || document.body.hasAttribute("aria-busy")) return;
    requestedTicket = ticket;
    if (ticket === refreshTicket) void revalidate(ticket);
    else void loadCounts(ticket);
  }, 180);
}
async function revalidate(ticket) {
  try {
    const data = await send("revalidate", ticket);
    if (ticket !== refreshTicket) return;
    if (data?.more) {
      requestedTicket = undefined;
      scheduleBackground();
    } else {
      refreshTicket = undefined;
      if (data?.review) {
        inboxReturn.fresh();
        render(data.review);
        scheduleCheck();
      }
    }
  } catch (error) {
    if (ticket !== refreshTicket) return;
    refreshTicket = undefined;
    $("error").textContent = error.message;
  }
}
async function loadCounts(ticket) {
  try {
    const counts = await send("counts", ticket);
    if (!counts || countTicket !== ticket) return;
    for (const { id, count } of counts.states) {
      const tab = $(id);
      if (tab) setCount(tab.querySelector(".count"), count);
    }
    $("summary").textContent = counts.status;
  } catch (error) {
    if (countTicket === ticket) $("summary").textContent += " · " + error.message;
  }
}

function renderStates(states = []) {
  const bar = $("states");
  const list = $("requests");
  bar.hidden = !states.length;
  bar.replaceChildren();
  list.removeAttribute("aria-labelledby");
  for (const { id, label, count, enabled, selected } of states) {
    const tab = node("button");
    tab.append(node("span", "", label));
    tab.type = "button";
    tab.id = id;
    tab.dataset.page = id;
    tab.disabled = !enabled;
    tab.setAttribute("role", "tab");
    tab.setAttribute("aria-controls", list.id);
    const badge = node("span", "count");
    setCount(badge, count);
    tab.append(badge);
    bar.append(tab);
    if (selected) list.setAttribute("aria-labelledby", tab.id);
  }
  if (!states.length) return;
  selectTab(list.getAttribute("aria-labelledby"));
  bindTabs(id => {
    if (listRead || id !== list.getAttribute("aria-labelledby")) void act("button", id.replace(".on.", ".off."));
  }, t("states"));
}

function bindRowMenu(el, row, unread, worktree) {
  const beside = () => act("beside", row);
  const open = event => {
    event.preventDefault();
    if (document.body.hasAttribute("aria-busy") || !show(el)) return;
    popup.classList.add("compact");
    const list = node("div", "choices");
    list.append(pickerRow(t("beside"), beside, "diff-side-by-side"));
    if (connected) {
      const item = (operation, label, icon = "copy") => pickerRow(t(label), () => {
        el.focus({ preventScroll: true });
        void act("reference", { row, operation });
      }, icon);
      list.append(item("web", "web", "external-link"), item("link", "copyLink"),
        item("source", "copySource"), item("target", "copyTarget"));
    }
    if (connected && worktree) {
      list.append(pickerRow(t("reviewWorktree"), () => act("reviewWorktree", { list: currentList, row }), "branch"));
    }
    list.append(pickerRow(t(unread ? "markRead" : "markUnread"), () => {
      el.focus({ preventScroll: true });
      void act("mark", { row, read: unread });
    }, "eye"));
    popup.append(list);
    list.firstElementChild.focus({ preventScroll: true });
  };
  el.addEventListener("contextmenu", open);
  el.addEventListener("keydown", event => {
    if (event.altKey && event.key === "Enter") {
      event.preventDefault();
      beside();
    } else if (event.shiftKey && event.key === "F10") open(event);
  });
}

const positions = new Map();
let currentScope, currentList, currentPosition;
function requestButton(row, unread) {
  const el = button("", () => act("select", row.key));
  el.dataset.request = row.key;
  const warm = () => schedulePreload(el);
  el.addEventListener("pointerenter", warm);
  el.addEventListener("focus", warm);
  el.classList.toggle("unread", unread);
  bindRowMenu(el, row.key, unread, row.worktree);

  const flags = node("span", "request-flags");
  const badge = node("span", "branch-badge", t("branchBadge"));
  badge.hidden = associatedRow !== row.key;
  flags.append(badge);
  if (row.conflict) flags.append(node("span", "conflict find-text", t("conflict")));
  if (row.unresolved) {
    flags.append(node("span", "pending find-text", t("unresolved") + " " + row.unresolved));
  }
  flags.append(node("span", "request-state", row.state));
  const top = node("span", "request-line");
  top.append(iconNode("toolwindow-pull-requests"), node("span", "find-text request-title", row.label), flags);

  const meta = node("span", "request-meta muted");
  const updated = dateText(row.updated);
  const byline = [row.author, row.source && row.source + " → " + row.target].filter(Boolean).join(" · ");
  meta.append(node("span", "find-text request-route", byline));
  if (updated) meta.append(node("span", "request-time", updated.slice(5)));
  // Keep the full vote and discussion summary searchable even in a narrow pane.
  const summary = node("span", "find-text request-summary", row.detail);
  el.append(top, meta, summary);
  el.title = [row.label, byline, row.conflict && t("conflict"), row.detail, updated].filter(Boolean).join("\n");
  el.setAttribute("aria-label", (unread ? t("unread") + " · " : "") + el.title.replaceAll("\n", " · "));
  return el;
}

function render(data) {
  const wasReadOnly = readOnlySnapshot;
  readOnlySnapshot = !!data.connectionError;
  if (readOnlySnapshot) {
    clearTimeout(checkTimer);
    ++checkGeneration;
    clearAssociation();
    requestedTicket = undefined;
  }
  const sameQuery = resume?.tag === data.resume?.tag;
  resume = data.resume;
  if (pendingReviewTag) {
    const sameTarget = pendingReviewTag === resume?.tag;
    if (readOnlySnapshot && sameTarget) {
      $("error").textContent = t("pendingOffline");
    } else {
      pendingReviewTag = undefined;
      $("error").textContent = "";
      if (sameTarget) {
        commands.unshift({action:"scope", key:"pending", checkout});
        queueMicrotask(drainCommands);
      }
    }
  }
  quickFind.dataset.label = t("localFind");
  recent = data.history || [];
  if (scopes) {
    const label = scopes.find(s => s.selected).label;
    $("scope").replaceChildren(node("span", "picker-value", label), iconNode("chevron-down"));
    const options = resume?.query?.options;
    $("scope").title = options ? [label, t(options.order), ...[options.from, options.through].filter(Boolean).map(value => new Date(value).toLocaleDateString())].join(" · ") : label;
    $("scope").classList.toggle("custom-order", !!options);
  }
  const list = $("requests");
  const scope = scopes?.find(s => s.selected)?.id;
  if (currentPosition) positions.set(currentPosition, { id: currentList, top: list.scrollTop });
  const status = data.states?.find(s => s.selected)?.id;
  currentPosition = scope && status ? (checkout ?? "") + "/" + scope + "/" + status : undefined;
  const saved = positions.get(currentPosition);
  const sameList = sameQuery && currentScope === scope && currentList === data.listId;
  if (!sameList) finder.clear();
  onlyMatches.textContent = t("onlyMatches");
  currentScope = scope;
  currentList = data.listId;
  const scroll = saved && saved.id === currentList ? saved.top : 0;
  const focus = document.activeElement;
  const inStates = $("states").contains(focus);
  const control = focus.dataset.control;
  const requestKey = sameList && focus.dataset.request;
  renderStates(data.states);
  // Detail updates and pagination keep the query ID. Preserve an open picker,
  // its unconfirmed selection and the search caret until the query changes.
  const keepControls = sameList && currentList != null;
  if (!keepControls) {
    hide();
    targetPicker?.close();
    targetPicker = null;
    reset = null;
    $("tools").replaceChildren();
    $("filters").replaceChildren();
    if (resume?.query?.source) {
      const label = t("source") + " · " + resume.query.source;
      const chip = button("", () => act("button", "clear-source"), "choice-trigger");
      chip.append(node("span", "picker-value", label), node("span", "", "×"));
      chip.title = label;
      chip.dataset.control = "clear-source";
      $("filters").append(chip);
    }
  }
  const unread = new Set(data.unread);
  const fragment = document.createDocumentFragment();
  for (const row of data.rows) {
    if (!row.key.startsWith("mr:")) {
      fragment.append(node("p", row.key === "error" ? "inbox-error" : "", row.label));
      continue;
    }
    fragment.append(requestButton(row, unread.has(row.key)));
  }
  for (const { id, enabled, label, icon } of data.toolbar) {
    const paging = id === "openidea.loadMore" || id === "retry-page";
    if (keepControls && !paging) continue;
    if (id === "reset") {
      if (enabled) reset = { label, icon };
      continue;
    }
    const field = id.startsWith("openidea.filter.") && id.split(".").at(-1);
    const run = () => {
      if (field === "target") return hide();
      if (field) return filter(el, field);
      if (id === "search") return search(el, data.search);
      return act("button", id);
    };
    const el = expui.has(icon) ? iconButton(label, icon, run) : button(label, run);
    el.dataset.control = id;
    if (field) {
      el.classList.add("choice-trigger");
      el.replaceChildren(node("span", "picker-value", label), iconNode("toolbar-expand"));
    }
    if (field || id === "search") {
      el.setAttribute("aria-haspopup", "dialog");
      el.setAttribute("aria-expanded", "false");
      el.setAttribute("aria-controls", popup.id);
      if (field !== "target") openOnArrowDown(el);
    }
    el.title = id === "search" ? t("cloudSearch") : label;
    el.setAttribute("aria-label", el.title);
    el.disabled = !enabled;
    if (field) {
      const name = { author: "authors", reviewer: "reviewers", label: "labels" }[field] || field;
      if (resume?.query?.[name]?.length) {
        const group = node("span", "active-filter");
        const clear = button("×", () => act("button", "clear-" + field));
        clear.dataset.control = "clear-" + field;
        clear.title = t("clearFilter") + " · " + label;
        clear.setAttribute("aria-label", clear.title);
        group.append(el, clear);
        $("filters").append(group);
      } else $("filters").append(el);
      if (field === "target") targetPicker = targetFilter(el);
    } else if (paging) {
      el.className = "inbox-more";
      if (id === "openidea.loadMore") el.dataset.next = "";
      fragment.append(el);
    } else $("tools").append(el);
  }
  list.replaceChildren(fragment);
  if (readOnlySnapshot || wasReadOnly) {
    for (const el of [$("scope"), $("states"), $("filters"), list, ...$("tools").children]) {
      if (el.dataset.control !== "refresh") el.inert = readOnlySnapshot;
    }
  }
  finder.refresh();
  highlight(data.selected);
  list.scrollTop = scroll;
  if (inStates) {
    const tab = $("states").querySelector('[aria-selected=true]');
    if (tab) {
      tab.focus({ preventScroll: true });
      tab.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  } else if (control || requestKey) {
    const elements = document.querySelectorAll("[data-control], [data-request]");
    const match = Array.from(elements).find(el => control ? el.dataset.control === control : el.dataset.request === requestKey);
    match?.focus({ preventScroll: true });
  }
  const summary = $("summary");
  summary.textContent = readOnlySnapshot ? t("offline") + " " + data.connectionError : data.status || "";
  summary.classList.toggle("offline", readOnlySnapshot);
  summary.title = readOnlySnapshot ? summary.textContent : "";
  schedulePage();
  if (requestedTicket !== (data.refreshTicket ?? data.countTicket)) requestedTicket = undefined;
  refreshTicket = data.refreshTicket;
  countTicket = data.countTicket;
  scheduleBackground();
  schedulePreload();
}

function followEditor() {
  if (!follow || !focusedCheckout) return;
  // While a switch is in flight, checkout still names the previous repository.
  if (checkout === focusedCheckout && !document.body.hasAttribute("aria-busy")) return;
  if (deferListUpdate()) {
    focusTimer = setTimeout(followEditor, 500);
    return;
  }
  if (repositories.some(r => r.id === focusedCheckout)) void act("repository", focusedCheckout);
}

function renderRepository() {
  const trigger = $("repository");
  const current = repositories.find(r => r.id === checkout);
  trigger.hidden = !current || repositories.length < 2;
  if (trigger.hidden) return;
  const name = current.label.split("/").pop();
  const duplicate = repositories.some(r => r.id !== checkout && r.label.split("/").pop() === name);
  const label = duplicate ? current.directory || current.label : name;
  trigger.title = current.path + (follow ? " · " + t("follow") : "");
  trigger.replaceChildren(node("span", "picker-value", label), iconNode("chevron-down"));
}

openOnArrowDown($("repository"));
$("repository").onclick = () => {
  if (document.body.hasAttribute("aria-busy") || !show($("repository"))) return;
  const input = pickerSearch(popup, t("repositories"));
  const list = node("div", "choices");
  popup.append(list);
  const sync = choiceKeys(input, list);
  const choose = id => {
    follow = !id;
    hide();
    $("repository").focus({ preventScroll: true });
    if (follow) {
      if (focusedCheckout && repositories.some(r => r.id === focusedCheckout)) id = focusedCheckout;
      else id = focusedCheckout === undefined ? "" : checkout;
    }
    if (id !== checkout) void act("repository", id);
    else renderRepository();
  };
  const update = () => {
    const query = input.value.trim().toLowerCase();
    list.replaceChildren();
    const add = (id, label, selected, title) => {
      const row = choice(label, selected, () => choose(id));
      row.id = list.id + "-" + list.childElementCount;
      row.dataset.id = id;
      row.title = title || label;
      row.tabIndex = -1;
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(selected));
      list.append(row);
    };

    for (const r of repositories) {
      if (!(r.path + " " + r.directory).toLowerCase().includes(query)) continue;
      const label = r.label.split("/").pop() === r.directory ? r.label : r.label + " · " + r.directory;
      add(r.id, label, r.id === checkout, r.path);
    }
    if (!list.children.length) list.append(node("div", "choice-warning", t("empty")));
    sync(list.querySelector('[aria-selected="true"]'));
  };
  const mode = node("label", "checkbox repository-mode");
  const toggle = node("input");
  toggle.type = "checkbox";
  toggle.checked = follow;
  toggle.onchange = () => choose(toggle.checked ? "" : checkout);
  mode.append(toggle, node("span", "", t("follow")));
  popup.append(mode);
  searchOnInput(input, update);
  update();
  input.focus({ preventScroll: true });
};

openOnArrowDown($("scope"));
$("scope").onclick = () => {
  if (!scopes || !show($("scope"))) return;
  const list = node("div", "choices");
  for (const s of scopes) list.append(choice(s.label, s.selected, () => act("scope", s.id)));
  if (resume?.query) {
    if (connected) list.append(pickerRow(t("currentBranch"), () => act("button", "current-branch"), "branch"));
    const item = pickerRow(t("listOptions"), showListOptions);
    item.setAttribute("aria-pressed", String(!!resume.query.options));
    item.dataset.control = "list-options";
    list.append(item);
  }
  if (reset) {
    const item = pickerRow(reset.label, () => act("button", "reset"), reset.icon);
    item.dataset.control = "reset";
    list.append(item);
  }
  popup.append(list);
  list.querySelector("[aria-pressed=true]").focus();
};

function showListOptions() {
  const options = resume.query.options || {};
  let order = options.order || "updatedDesc";
  const form = node("form", "list-options");
  const orders = node("div", "choices");
  for (const id of ["updatedDesc", "updatedAsc", "createdDesc", "createdAsc"]) {
    const row = choice(t(id), order === id, () => {
      order = id;
      for (const item of orders.children) item.setAttribute("aria-pressed", String(item === row));
    });
    row.type = "button";
    row.dataset.order = id;
    orders.append(row);
  }
  form.append(orders);
  function day(label, value) {
    const field = node("label", "date-option", t(label));
    const input = node("input");
    input.type = "date";
    input.name = label;
    if (value) {
      const date = new Date(value);
      date.setMinutes(date.getMinutes() - date.getTimezoneOffset());
      input.value = date.toISOString().slice(0, 10);
    }
    field.append(input);
    form.append(field);
    return input;
  }
  const from = day("createdFrom", options.from);
  const through = day("createdThrough", options.through);
  from.onchange = () => { through.min = from.value; };
  from.onchange();
  const clear = button(t("clearDates"), () => { from.value = through.value = through.min = ""; }, "text-action");
  clear.type = "button";
  const actions = node("div", "popup-actions");
  actions.append(clear);
  const submit = node("button", "primary", t("applyOptions"));
  submit.type = "submit";
  appendPickerActions(actions, () => { hide(); $("scope").focus(); }, submit);
  form.append(actions);
  form.onsubmit = event => {
    event.preventDefault();
    const instant = (input, time) => input.value ? new Date(input.value + "T" + time).toISOString() : null;
    void act("options", { order, from: instant(from, "00:00:00"), through: instant(through, "23:59:59.999") });
  };
  popup.classList.remove("compact");
  popup.replaceChildren(form);
  orders.querySelector("[aria-pressed=true]").focus();
}

function search(el, value = "") {
  if (!show(el)) return;
  const form = node("form");
  const input = pickerSearch(form, t("searchHint"));
  input.setAttribute("aria-label", t("search"));
  input.value = value;
  const submit = node("button", "primary", t("cloudSearch"));
  submit.type = "submit";
  form.onsubmit = event => {
    event.preventDefault();
    void act("search", input.value);
  };
  const actions = node("div", "popup-actions");
  appendPickerActions(actions, () => { hide(); el.focus(); }, submit);
  if (recent.length) {
    const header = node("div", "recent-title");
    header.append(node("span", "muted", t("recent")),
      button(t("clearHistory"), () => act("button", "clear-history"), "text-action"));
    const list = node("div", "choices");
    for (const {tag, label, options} of recent) {
      const parts = [label];
      if (options) {
        if (options.order !== "updatedDesc") parts.push(t(options.order));
        if (options.from) parts.push(t("createdFrom") + " " + new Date(options.from).toLocaleDateString());
        if (options.through) parts.push(t("createdThrough") + " " + new Date(options.through).toLocaleDateString());
      }
      list.append(pickerRow(parts.join(" · "), () => act("recall", tag), "search"));
    }
    form.className = "history-form";
    form.append(header, list);
  }
  form.append(actions);
  popup.append(form);
  input.focus();
  input.select();
}

function targetFilter(el) {
  el.id = "target-picker";
  let current;
  return branchPicker("target", {
    allLabel: t("all"),
    current: () => current,
    async load(page, query) {
      if (query || page !== 1) return send("lookup", { page, query });
      const data = await send("filter", "target");
      current = data.selected[0];
      return data;
    },
    select(branch) {
      if (current?.name !== branch?.name) void act("apply", branch ? [branch.name] : []);
    },
  });
}

async function filter(el, field) {
  const kinds = field === "kinds";
  const members = field === "author" || field === "reviewer";
  const selected = new Map();
  let initial;
  function apply() {
    if (!initial) return;
    const ids = kinds && selected.size === initial.rows.length ? [] : [...selected.keys()];
    if (kinds && initial.selected.length === ids.length && initial.selected.every(row => ids.includes(row.id))) {
      hide();
      return;
    }
    void act("apply", ids);
  }
  if (!show(el, kinds ? apply : null)) return;
  const token = generation;
  const input = kinds ? null : pickerSearch(popup, t(field === "label" ? "searchLabels" : "search"));
  input?.focus();
  const { start, list, warning, paint } = multiChoices(popup, {
    input, members, selected, clearLabel: t("all"), apply,
    load: (page, query) => send("lookup", { page, query }),
  });
  const actions = node("div", "popup-actions");
  popup.append(actions);
  function labelActions(colors) {
    const create = button(t("newLabel"), () => editLabel(null, colors, row => {
      if (token !== generation) return;
      selected.set(row.id, { ...row, detail: row.description });
      paint();
    }, send), "text-action");
    const manage = button(t("manage"), async () => {
      try { await send("manageLabels"); }
      catch (error) { warning.textContent = error.message; }
    }, "text-action");
    manage.append(iconNode("external-link"));
    actions.append(create, manage);
  }
  async function initialize() {
    let data;
    try {
      data = await send("filter", field);
    } catch (error) {
      if (token !== generation) return;
      pendingChoices(list, false);
      warning.textContent = error.message;
      const retry = button(t("retry"), () => {
        retry.remove();
        warning.textContent = "";
        pendingChoices(list, true);
        input?.focus();
        void initialize();
      }, "text-action");
      list.append(retry);
      return;
    }
    if (token !== generation) return;
    initial = data;
    for (const row of data.selected) selected.set(row.id, row);
    if (data.colors?.length) labelActions(data.colors);
    if (kinds) {
      list.onkeydown = event => {
        if (event.isComposing || event.key !== "Enter") return;
        event.preventDefault();
        el.focus({ preventScroll: true });
        apply();
      };
    } else {
      appendPickerActions(actions, () => { hide(); el.focus(); }, button(t("confirm"), apply, "primary"));
    }
    start(data);
    if (!input) list.querySelector('[aria-pressed="true"]')?.focus();
  }
  await initialize();
}

let warmDetailTimer, warmPageTimer;
function schedulePreload(el) {
  const list = currentList;
  if (!connected || !resume || readOnlySnapshot || list == null || refreshTicket != null) return;
  const run = () => {
    if (readOnlySnapshot || currentList !== list || refreshTicket != null || deferListUpdate() ||
        document.querySelector("dialog[open]")) return;
    if (el ? !el.isConnected || !el.matches(":hover,:focus") :
        !requests.querySelector("[data-next]:enabled")) return;
    void send("preload", { list, row: el?.dataset.request }).catch(() => console.warn("Codeup preload failed"));
  };
  if (el) {
    clearTimeout(warmDetailTimer);
    warmDetailTimer = setTimeout(run, 420);
  } else {
    clearTimeout(warmPageTimer);
    warmPageTimer = setTimeout(run, 900);
  }
}
document.addEventListener("visibilitychange", () => { if (!document.hidden) schedulePreload(); });
const requests = $("requests");
const quickFind = $("quick-find");
const onlyMatches = node("button", "text-action");
onlyMatches.type = "button";
onlyMatches.setAttribute("aria-pressed", "false");
const finder = quickSearch(requests, quickFind, "[data-request]", row => row.click(), onlyMatches);

// Auto-fill only while the list is visible and no picker owns the current query.
let scheduled = false, lastPage;
function schedulePage() {
  if (scheduled) return;
  scheduled = true;
  requestAnimationFrame(() => {
    scheduled = false;
    if (readOnlySnapshot || refreshTicket != null || !requests.clientHeight || deferListUpdate()) return;
    const next = requests.querySelector("[data-next]:enabled");
    if (!next || requests.scrollHeight - requests.scrollTop - requests.clientHeight > 3 * next.offsetHeight) return;
    // Stop on an empty filtered page or a failed request. The explicit button remains available.
    const cursor = currentList + ":" + requests.childElementCount;
    if (lastPage === cursor) return;
    lastPage = cursor;
    next.click();
  });
}
requests.addEventListener("scroll", schedulePage);
new ResizeObserver(schedulePage).observe(requests);
new MutationObserver(schedulePage).observe(document.body, { subtree: true, attributeFilter: ["hidden"] });
document.addEventListener("visibilitychange", schedulePage);
document.addEventListener("visibilitychange", scheduleBackground);
void act("load").then(() => {
  ready = true;
  attachRestored();
  drainCommands();
});
