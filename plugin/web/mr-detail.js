"use strict";

const strings = {
  localCompare: ["Compare these two commits in local Git", "在本地 Git 中比较这两个提交"],
  ...pickerStrings, ...actionStrings, ...mrStrings,
  previous: ["Previous thread", "上一条讨论"], next: ["Next thread", "下一条讨论"],
  restored: ["Request refreshed. Review it before trying again.", "合并请求已刷新，请核对后重新操作。"],
  tree: ["File tree", "文件树"], filter: ["Filter activity", "筛选动态"],
  ...activityStrings, ...readingStrings,
  versions: ["Versions", "版本动态"], allActivity: ["All activity", "全部动态"],
  noActivity: ["No matching activity", "暂无相关动态"],
  emptyComment: ["No comment yet", "暂无评论内容"],
  draftBlocked: ["Remove WIP before merging", "请先取消开发中标记"],
  unavailable: ["Merge status not confirmed", "尚未确认可合并"],
  back: ["Back to requests", "返回合并请求列表"], refresh: ["Refresh", "刷新"],
  approve: ["Approve", "通过"],
  overview: ["Overview", "概览"],
  openCheck: ["Build details", "构建详情"],
  checks: ["Automated checks", "自动化检查"],
  comments: ["Comments", "全部评论"], unresolved: ["Unresolved", "待解决"],
  activity: ["Activity", "动态"],
  left: ["Compare from", "起始版本"], right: ["Compare to", "对比版本"],
  merge: ["wants to merge", "希望将"], into: ["into", "合并至"],
  conflict: ["Merge conflicts unresolved", "代码冲突未解决"], blocked: ["Cannot merge", "无法合并"],
  clean: ["No conflicts", "无代码冲突"], passed: ["Merge requirements passed", "合并条件已满足"],
  unmet: ["Merge requirements not met", "合并条件尚未满足"],
  behind: ["Behind", "落后"], ahead: ["Ahead", "领先"],
  noDescription: ["No description", "暂无描述"], noLabels: ["No labels", "暂无类标"],
  nobody: ["No reviewers", "暂无评审人"], noCommits: ["No commits", "暂无提交"],
  filesFailed: ["Could not load changed files", "文件改动加载失败"],
  fileNotFound: ["File not found in the selected comparison", "当前比较中未找到该文件"],
  commitsFailed: ["Could not load commits", "提交记录加载失败"],
  noFiles: ["No changed files", "暂无文件改动"], version: ["Version ", "版本"],
  base: ["Target ", "目标版本"], changed: ["Updated target branch", "更新目标分支"],
  added: ["Added", "新增"],
  commentHint: ["Write a comment in Markdown", "展开讲讲你的看法，支持 Markdown"],
  publish: ["Publish comment", "发布评论"],
  pending: ["Pending", "待评审"], pass: ["Approved", "通过"], reject: ["Request changes", "不通过"],
};

let revision = 0;
let recovering;
let current;
let busy = false;
let pendingNavigation;
let pendingComparison;
const commentDrafts = new Map();
let showPreview;
let page;
let commitRequest;
let threadFilter = "unresolved";
let discussions = [];
async function ask(action, args) {
  const snapshot = revision;
  return request(action, { ...args, revision: snapshot });
}

function notice(message, error = false) {
  const box = $("notice");
  box.hidden = !message;
  box.className = error ? "error" : "muted";
  box.textContent = message;
}

// The Rust session advances one revision at a time. Only queue navigation, never writes.
function navigate(name, args, external = false) {
  pendingNavigation = { name, args, external };
  return drainNavigation();
}

function drainNavigation() {
  if (!pendingNavigation || busy || !current || savedNeedsRefresh || $("operation").open) return;
  const { name, args, external } = pendingNavigation;
  pendingNavigation = undefined;
  // A deep link has no comparison identity. Never interpret its line against
  // a historical pair or a previously loaded head in a reused editor.
  if (external && name === "files") return run(() => reloadPage({ page: name, target: args }));
  return run(() => show(name, args));
}

async function run(task, comparison) {
  if ((busy && !(comparison && pendingComparison)) || (savedNeedsRefresh && task !== reloadPage)) return;
  pendingComparison = comparison;
  busy = true;
  $("publish").querySelector(".primary").disabled = $("save-draft").disabled = true;
  $("left").disabled = $("right").disabled = !comparison;
  document.body.setAttribute("aria-busy", "true");
  try {
    await task();
    if (pendingComparison === comparison) notice("");
  } catch (error) {
    if (pendingComparison !== comparison) return;
    notice(error.message, true);
    if (!current || savedNeedsRefresh || writePending?.failed) $("notice").append(button(t("retry"), load));
  } finally {
    if (pendingComparison !== comparison) return;
    pendingComparison = undefined;
    document.body.removeAttribute("aria-busy");
    busy = false;
    $("publish").querySelector(".primary").disabled = $("save-draft").disabled = false;
    $("left").disabled = $("right").disabled = false;
    if (current) setVersions();
    if (!drainNavigation()) refreshAfterWrite();
  }
}

function ref(value) {
  const span = node("span", "ref", value);
  span.title = value;
  return span;
}

function person(name, status) {
  const row = node("div", "person");
  row.append(authorAvatar(name), node("span", "", name));
  if (status) row.append(node("span", "muted", status));
  return row;
}

function versionDate(value) {
  const text = dateText(value);
  const date = new Date(value);
  if (!value || !Number.isFinite(date.getTime())) return "";
  const day = d => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  const offset = (day(date) - day(new Date())) / 86400000;
  if (offset < -2 || offset > 0) return text;
  const relative = new Intl.RelativeTimeFormat(document.documentElement.lang, { numeric: "auto" });
  return relative.format(offset, "day") + " " + text.slice(-5);
}

function setVersions() {
  // Target version numbers belong to a separate sequence. Base can precede any source.
  const versions = [...current.versions].sort((a, b) => b.version - a.version || Number(b.source) - Number(a.source));
  const base = versions.find(p => !p.source);
  const left = versions.find(p => p.id === current.left);
  const right = versions.find(p => p.id === current.right);
  for (const side of ["left", "right"]) {
    const options = versions.filter(p => side === "left"
      ? !p.source || p.version < right.version
      : p.source && (!left.source || p.version > left.version)
    ).map(p => ({
      value: p.id,
      label: p === base ? "Base" : (p.source ? t("version") : t("base")) + p.version,
      title: p.label,
      date: p.date
    }));
    setChoices($(side), options, current[side], () => compare($("left").value, $("right").value, page));
  }
}

function compare(left, right, destination = "files") {
  const token = Symbol();
  void run(async () => {
    const next = await ask("compare", { left, right });
    if (pendingComparison !== token) return;
    $("left").disabled = $("right").disabled = true;
    render(next);
    await show(destination);
  }, token);
}

function loadFailure(title, message, retry) {
  const panel = node("div", "load-failure");
  panel.setAttribute("role", "status");
  const actions = node("div", "actions");
  actions.append(button(t("retry"), retry));
  if (!sample) actions.append(button(t("web"), () => run(() => ask("web")), "link"));
  panel.append(node("strong", "", t(title)), node("span", "muted", message), actions);
  return panel;
}

// A response belongs to the overview that requested it, even when the same MR is refreshed.
async function loadTree(m) {
  const root = $("paths");
  root.inert = true;
  root.setAttribute("aria-busy", "true");
  try {
    const tree = await ask("fileTree");
    if (current !== m) return;
    m.tree = tree;
    m.treeError = null;
  } catch (error) {
    if (current !== m) return;
    m.treeError = error.message;
  }
  renderTree(m);
}

function treeFailure() {
  return loadFailure("filesFailed", current.treeError, () => run(async () => {
    const data = current;
    await loadTree(data);
    if (current !== data) return;
    // File anchors in the activity feed depend on the loaded tree.
    if (data.tree) data.activityUntil = 0;
    if (page === "files") await show("files");
    else if (data.tree && page === "overview") void activity();
  }));
}

function renderTree(m) {
  const tree = m.tree;
  setCount($("file-count"), tree?.count);
  const totals = $("change-totals");
  totals.replaceChildren();
  totals.hidden = !!m.treeError || (!!tree && !tree.totals);
  if (tree?.totals) totals.append(node("strong", "plus", "+" + tree.totals.added), node("strong", "minus", "−" + tree.totals.deleted));
  const root = $("paths");
  root.inert = false;
  root.removeAttribute("aria-busy");
  $("reading-tools").hidden = !tree?.count;
  $("file-empty").hidden = true;
  if (tree) {
    readKeys = new Set(tree.read);
    selectedFile = tree.selected;
    paths(tree);
    filterTree();
  } else if (m.treeError) {
    selectedFile = undefined;
    readKeys.clear();
    fileNavigation = {};
    updateProgress();
    root.replaceChildren(treeFailure());
  }
}

function paths(data) {
  const root = $("paths");
  const top = $("tree-side").scrollTop;
  const collapsed = new Set(Array.from(root.querySelectorAll("details")).filter(el =>
    el.hasAttribute("data-expanded") ? el.dataset.expanded === "false" : !el.open).map(el=>el.dataset.key));
  root.replaceChildren();
  const folders = new Map([[null, { parent: root, depth: 0 }]]);
  for (const entry of data.files) {
    const { parent, depth } = folders.get(entry.parent);
    const file = entry.file;
    const label = node("span", "name", entry.label);
    if (!file) {
      const folder = node("details");
      folder.dataset.key = entry.key;
      folder.open = !collapsed.has(entry.key);
      const heading = node("summary", "path folder");
      heading.style.setProperty("--indent", 6 + 15 * depth + "px");
      heading.append(iconNode("chevron-right"), iconNode("folder"), label);
      folder.append(heading);
      parent.append(folder);
      folders.set(entry.key, { parent: folder, depth: depth + 1 });
      continue;
    }
    const row = button("", () => navigate("files", { rowKey: entry.key }), "path");
    row.style.setProperty("--indent", 28 + 15 * depth + "px");
    row.title = file.path;
    row.append(changeIcon(file.path, file.status), label);
    if (file.added) row.append(node("small", "plus", "+" + file.added));
    if (file.deleted) row.append(node("small", "minus", "−" + file.deleted));
    parent.append(decorateFile(entry, row));
  }
  $("tree-side").scrollTop = top;
  if (!data.count) root.append(node("p", "muted", t("noFiles")));
}

// A keyed editor belongs to one MR. Reuse only the presentation of an
// unchanged snapshot, never its row keys for actions in the next revision.
function sameSnapshot(m) {
  return current && current.number === m.number && current.state === m.state &&
    current.left === m.left && current.right === m.right && current.base === m.base &&
    current.versions.length === m.versions.length && m.versions.every(({id, sha}, i) =>
      sha && current.versions[i].id === id && current.versions[i].sha === sha);
}

function render(result) {
  revision = result.revision;
  const m = result.overview;
  const retain = sameSnapshot(m);
  const totals = retain ? $("change-totals") : node("span");
  if (current?.right !== m.right) {
    const input = $("content");
    if (current) {
      if (input.value) commentDrafts.set(current.right, input.value);
      else commentDrafts.delete(current.right);
    }
    input.value = commentDrafts.get(m.right) || "";
    showPreview(false);
  }
  if (!current) {
    prepareReading(m.reading?.layout);
    prepareActivityFilter(m.reading?.layout?.activity || "all");
  }
  if (!retain) {
    discussions = [];
    selectedFile = undefined;
    fileNavigation = {};
    readKeys.clear();
  }
  current = m;
  baseline = m.reading?.baseline;
  $("nav").hidden = false;
  $("title").textContent = $("title").title = document.title = m.title;
  displayActions(m);
  clearTimeout(checkTimer);
  const state = node("span", "state", m.stateLabel);
  state.dataset.state = m.state;
  const meta = $("meta");
  const draftShortcut = $("draft-shortcut");
  const sourceActions = $("source-actions");
  const update = $("review-update");
  update.hidden = true;
  $("source-ref").textContent = $("source-ref").title = m.source;
  meta.replaceChildren(state, node("span", "", "#" + m.number), node("span", "", m.author),
    node("span", "", t("merge")), sourceActions, ...(sample ? [ref(m.source)] : []), node("span", "", t("into")), ref(m.target));
  if (m.behind != null && m.ahead != null) {
    const divergence = node("span", "divergence");
    divergence.append(m.behind, iconNode("vcs-incoming"), m.ahead, iconNode("vcs-outgoing"));
    divergence.title = t("behind") + " " + m.behind + " · " + t("ahead") + " " + m.ahead;
    meta.append(divergence);
  }
  totals.id = "change-totals";
  meta.append(totals, draftShortcut, update);
  const conditions = $("conditions");
  conditions.replaceChildren();
  if (m.conflicts !== "HAS_CONFLICT") resolvingLocally = false;
  if (m.conflicts === "HAS_CONFLICT") {
    conditions.append(conflictWarning(m));
  } else if (m.conflicts === "NO_CONFLICT") {
    const clean = node("span", "plus");
    clean.append(iconNode("success"), t("clean"));
    conditions.append(clean);
  }
  if (m.conflicts !== "HAS_CONFLICT" && m.requirements != null) conditions.append(node("span", "", t(m.requirements ? "passed" : "unmet")));
  conditions.hidden = !conditions.childElementCount || ["MERGED","CLOSED"].includes(m.state);
  updateDiscussionTools();
  $("reviewers").replaceChildren(...m.reviewers.map(p => person(p.name,
    t(p.status === "PASS" ? "pass" : p.status === "NOT_PASS" ? "reject" :
      p.commented ? "commented" : p.commented === false ? "notCommented" : "pending"))));
  if (!m.reviewers.length) $("reviewers").append(node("span", "muted", t("nobody")));
  const description = $("markdown-preview");
  const expanded = retain && description.nextElementSibling?.matches(".fold-button[aria-expanded=true]");
  if (description.nextElementSibling?.matches(".fold-button")) description.nextElementSibling.remove();
  description.classList.remove("folded");
  if (m.description.html) description.innerHTML = m.description.html;
  else description.replaceChildren(node("div", "plain", m.description.text || t("noDescription")));
  if (description.textContent.length > 900 || description.querySelectorAll("p,li,pre,tr").length > 16) foldMarkdown(description, expanded);
  description.classList.toggle("empty", !m.description.text && !m.description.html);
  if (!retain) $("paths").replaceChildren();
  if (m.tree || m.treeError || !retain) renderTree(m);
  if (!m.tree && !m.treeError) m.pendingTree = loadTree(m);
  setVersions();
  const patch = m.versions.find(p => p.id === m.right);
  $("draft-panel").hidden = sample;
  draftShortcut.hidden = sample || !m.active;
  $("publish").hidden = sample || !patch?.source;
  $("comment-version").textContent = patch?.source ? t("version") + patch.version : "";
}

let activityRequest = 0;
async function activity() {
  const target = $("discussion");
  const token = ++activityRequest;
  const data = current;
  if (data.comments === 0) {
    target.replaceChildren();
    target.removeAttribute("aria-busy");
    discussions = [];
    filterTree();
    return renderTimeline();
  }
  if (data.activityUntil > Date.now()) {
    if ($("activity-filter").value === "file") renderTimeline();
    return;
  }
  // Keep this request's existing comments in place until the refresh completes.
  target.setAttribute("aria-busy", "true");
  renderTimeline();
  try {
    // Build line anchors against the selected comparison, even if the tree is slow.
    await data.pendingTree;
    if (current !== data || token !== activityRequest || page !== "overview") return;
    const list = await ask("activity");
    if (current !== data || token !== activityRequest) return;
    target.replaceChildren();
    discussions = list;
    data.activityUntil = Date.now() + 30_000;
  } catch (error) {
    if (current === data && token === activityRequest) target.replaceChildren(node("span","error", error.message), button(t("retry"), activity));
  } finally {
    if (token === activityRequest) {
      target.removeAttribute("aria-busy");
      if (current === data) { renderTimeline(); filterTree(); }
    }
  }
}

function rememberFile(key) {
  if (!current.tree || !key) return;
  selectedFile = current.tree.selected = key;
  if ($("compose-line") && !$("embedded").hidden) $("compose-line").hidden = false;
  filterTree();
}

function canRefreshReview() {
  return !sample && tabVisible && !document.hidden && current?.latest && current.base &&
    !busy && !recovering && !savedNeedsRefresh && !resolvingLocally &&
    ["overview", "commits", "checks"].includes(page) && !$("content").value &&
    !document.querySelector("dialog[open], .inline-edit, .field-popup:not([hidden])");
}

// Only a successful read can acknowledge the writes that preceded it.
// After a failure, wait for an explicit retry, a new write or a tab return.
let writePending, writeTimer;
function refreshAfterWrite() {
  if (!writePending || writePending.failed || writeTimer) return;
  writeTimer = setTimeout(() => {
    writeTimer = undefined;
    if (writePending && !writePending.failed && canRefreshReview()) void load();
  }, 100);
}

function canRevisit() {
  return !writePending && !$("draft-panel").open && canRefreshReview();
}

const detailReturn = onReviewReturn(canRevisit, async () => {
  const snapshot = current;
  const changed = await ask("probe");
  // An edit or comparison may have started while the server was replying.
  if (changed && snapshot === current && canRevisit()) await load();
});

function revisitReview() {
  if (!writePending) return detailReturn.revisit();
  writePending.failed = false;
  refreshAfterWrite();
}

function onTabEvent(message) {
  if (message.event === "mrChanged") {
    writePending = { failed: false };
    return refreshAfterWrite();
  }
  if (message.event === "revisit") return revisitReview();
  if (message.event === "navigate" &&
      ["files", "unresolved", "overview", "checks", "commits"].includes(message.page)) return navigate(message.page, message.target, true);
  if (message.event === "composeLine" && message.revision === revision && page === "files" && !$("embedded").hidden) {
    composeReview({key:message.key, path:message.preview.path, preview:message.preview,
      send: command => request("review", {revision:message.revision, command})});
    return;
  }
  if (message.event === "selectedFile" && current?.tree && message.revision === revision) {
    closeComposer();
    rememberFile(message.key);
    return;
  }
  if (message.event === "reconnected" && !current && tabVisible) return load();
  if (message.event === "restore" && current && !recovering && !$("operation").open) return load();
  if (message.event !== "discussionChanged" || !current || message.revision !== revision) return;
  current.activityUntil = 0;
  current.comments = message.comments;
  current.unresolved = message.unresolved;
  updateDiscussionTools();
  if (page === "overview") {
    activityPending = true;
    loadVisibleSections();
  }
}

function updateDiscussionTools() {
  setCount($("comment-count"), current.comments);
  setCount($("pending-count"), current.unresolved);
  const n = current[threadFilter];
  $("discussion-label").textContent = t(threadFilter) + (n == null ? "" : " " + (n > 99 ? "99+" : n));
  $("previous").disabled = $("next").disabled = n === 0;
  $("discussion-filter").classList.toggle("selected", page === threadFilter);
}

let checkTimer;
function scheduleChecks() {
  clearTimeout(checkTimer);
  if (!tabVisible || page !== "checks" || !current?.checks?.running) return;
  checkTimer = setTimeout(() => {
    if (busy || $("operation").open) scheduleChecks();
    else void navigate("checks");
  }, Math.max(1000,current.checks.until - Date.now()));
}

async function loadChecks() {
  const data = current;
  if (data.checks?.until > Date.now()) return;
  const report = await ask("checks");
  if (current !== data) return;
  const running = report.running || report.tasks.some(task => !task.invalid && /^(pending|queued|in_progress|processing|running|waiting|created)$/i.test(task.state));
  data.checks = report.error ? null : {running,until:Date.now() + (running ? 15_000 : report.tasks.length ? 120_000 : 15_000)};
  renderChecks(report);
}

function renderChecks(report) {
  const root = $("report");
  const expanded = new Set([...root.querySelectorAll("details[open]")].map(el=>el.dataset.check));
  const top = $("checks").scrollTop;
  root.replaceChildren(node("div", "check-summary", report.summary));
  if (report.error) {
    root.append(node("p", "error", report.error), button(t("retry"), () => navigate("checks")));
  }
  for (const task of report.tasks) {
    const details = node(task.details ? "details" : "div", "check-task");
    details.dataset.check = JSON.stringify([task.name,task.tag]);
    if (expanded.has(details.dataset.check)) details.open = true;
    const row = node(task.details ? "summary" : "div", "check-row");
    const state = task.state.toLowerCase();
    const [icon, tone] = task.invalid ? ["clock", "muted"] : ["pass", "success", "passed"].includes(state) ? ["success", "plus"] :
      ["fail", "failed", "failure", "error"].includes(state) ? ["error", "error"] : ["clock", "muted"];
    row.append(iconNode(icon), node("strong", "", task.name), node("span", "muted", task.tag), node("span", tone, task.state));
    if (Number.isInteger(task.link)) {
      const link = button(t("openCheck"), () => void run(() => ask("openCheck", { index: task.link })), "link");
      link.addEventListener("click", e => e.preventDefault());
      row.append(link);
    }
    if (task.details) row.append(iconNode("chevron-right"));
    details.append(row);
    if (task.details) details.append(node("div", "plain muted", task.details));
    root.append(details);
  }
  $("checks").scrollTop = top;
}

// Branch divergence changes after a merge. The badge and list use the same patch history.
function loadCommits() {
  if (!commitRequest) {
    const pending = ask("commits");
    commitRequest = pending;
    pending.then(rows => {
      if (pending === commitRequest) setCount($("commit-count"), rows.length);
    }, error => {
      if (pending !== commitRequest) return;
      commitRequest = undefined;
      setCount($("commit-count"), null);
      console.warn("Could not load MR commits", error.message);
    });
  }
  return commitRequest;
}

async function show(name, args) {
  const reviewing = ["files", "comments", "unresolved", "commit"].includes(name);
  const selected = name === "commit" ? "commits" : reviewing ? "files" : name;
  if (name === "commits" && $("commits").inert) {
    const root = $("commits");
    try {
      const commits = await loadCommits();
      const fragment = document.createDocumentFragment();
      const list = new CommitListPreview(fragment, ask, commit => navigate("commit", commit));
      list.append(commits);
      if (!commits.length) fragment.append(node("p","muted", t("noCommits")));
      root.replaceChildren(fragment);
    } catch (error) {
      root.replaceChildren(loadFailure("commitsFailed", error.message, () => {
        root.inert = true;
        navigate("commits");
      }));
    } finally {
      root.inert = false;
    }
  } else if (name === "checks") {
    await loadChecks();
  } else if (name === "commit") {
    revision = (await ask("commit", { sha: args.id })).revision;
  } else if (name === "comments" || name === "unresolved") {
    await current.pendingTree;
    revision = (await ask(args ? "stepThread" : "comments", { unresolved: name === "unresolved", ...args })).revision;
    threadFilter = name;
  }
  if (name === "files") {
    await current.pendingTree;
    if (args?.path && current.tree) {
      const matches = current.tree.files.filter(entry => entry.file?.path === args.path);
      if (matches.length !== 1) {
        await show("overview");
        throw new Error(t("fileNotFound"));
      }
      args = { ...args, rowKey: matches[0].key };
    }
  }
  let comparisonPrefix;
  // The overview starts in Files mode. Asking the host to reset it again
  // would queue first paint behind the tree and history requests.
  const resetReview = !reviewing && ["commit", "comments", "unresolved"].includes(page);
  if (resetReview || name === "files" || (page === "files" && !reviewing)) {
    const result = await ask("files", { locate: args?.rowKey });
    ({ revision, comparisonPrefix } = result);
    rememberFile(result.selected ?? args?.rowKey ?? selectedFile);
  }
  closeComposer();
  page = name;
  scheduleChecks();
  updateDiscussionTools();
  $("side-tools").hidden = name !== "overview";
  actionVisibility(current, name);
  selectTab(selected);
  $("changes").setAttribute("aria-labelledby", name === "commit" ? "tab-commits" : "tab-files");
  $("tab-commits").setAttribute("aria-controls", name === "commit" ? "changes" : "commits");
  for (const panel of document.querySelectorAll(".panel")) panel.hidden = panel.id !== (reviewing ? "changes" : name);
  const comparison = $("comparison");
  document.querySelector(".paths").prepend($("versions"));
  const nav = $("file-navigation");
  nav.hidden = name !== "files" || !current.tree?.count;
  $("changes").append(nav);
  comparison.replaceChildren();
  if (name === "files") comparison.append($("versions"),nav);
  if (name === "commit") {
    const back = commitBackButton(navigate);
    comparison.append(back);
    back.focus();
  }
  const native = $("embedded");
  const discussion = $("discussion-pane");
  $("file-error").hidden = true;
  if (reviewing) {
    const threads = name === "comments" || name === "unresolved";
    const unavailable = name === "files" && !current.tree;
    native.hidden = threads || unavailable;
    discussion.hidden = !threads;
    discussion.replaceChildren();
    if (unavailable) {
      await openidea.tab.review(null);
      $("file-error").replaceChildren(treeFailure());
      $("file-error").hidden = false;
    } else if (threads) {
      await openidea.tab.review(null);
      await showDiscussion(discussion, revision);
    } else {
      const mount = rowKey => openidea.tab.review(native, revision, rowKey && comparisonPrefix + rowKey);
      await mount(args?.rowKey ?? (name === "files" ? selectedFile : undefined));
      if (name === "files" && current.active && current.base && current.latest && !sample) {
        const line = button(reviewLabel("line"), async () => {
          if (busy || !selectedFile) return;
          const key = selectedFile, at = revision;
          line.disabled = true;
          try {
            const preview = await ask("review", { command: {kind:"lineOptions", key, number:1} });
            if (line.isConnected && !native.hidden && selectedFile === key)
              onTabEvent({ event:"composeLine", revision:at, key, preview });
          } catch (error) {
            if (line.isConnected && at === revision && selectedFile === key) notice(error.message, true);
          } finally { line.disabled = false; }
        }, "text-action");
        line.id = "compose-line";
        line.hidden = !selectedFile;
        const toggle = button(reviewLabel("draft"), () => run(async () => {
          closeComposer();
          line.hidden = discussion.hidden;
          if (discussion.hidden) {
            native.hidden = true;
            discussion.hidden = false;
            toggle.textContent = reviewLabel("back");
            await showDiscussion(discussion, revision, selectedFile);
          } else {
            const selected = discussion.querySelector('.rv-row[aria-pressed="true"]')?.dataset.key;
            discussion.hidden = true;
            discussion.replaceChildren();
            native.hidden = false;
            toggle.textContent = reviewLabel("draft");
            rememberFile(selected);
            await mount(selectedFile);
          }
        }), "text-action");
        comparison.append(toggle, line);
      }
      if (name === "files" && args?.line) {
        await ask("jumpLine", { key: args.rowKey, side: args.side ?? "right", line: args.line });
      }
    }
  }
  if (name === "overview") {
    if (selectedFile && current.tree) {
      const row = $("paths").querySelector(".file-entry.selected");
      if (row && !row.hidden) row.scrollIntoView({block:"nearest"});
    }
    activityPending = true;
    loadVisibleSections();
  }
}

let tabVisible = true;
let activityPending = false;
let factsPending = false;
let historyPending = false;

function loadVisibleSections() {
  if (!tabVisible || !current) return;
  if (draftsPending) refreshDrafts();
  if (historyPending) {
    historyPending = false;
    void loadCommits();
  }
  if (page !== "overview") return;
  if (activityPending) {
    activityPending = false;
    void activity();
  }
  loadVisibleFacts();
}

function loadVisibleFacts() {
  if (!tabVisible || !factsPending || page !== "overview" || $("info-side").hidden) return;
  factsPending = false;
  void displayLabels();
  if (!sample) void displayItems();
}

async function reloadPage(requested) {
  const pending = writePending;
  let data;
  try {
    data = await ask("load", { visible: tabVisible });
  } catch (error) {
    if (pending) pending.failed = true;
    throw error;
  }
  if (writePending === pending) writePending = undefined;
  detailReturn.fresh();
  savedNeedsRefresh = false;
  commitRequest = undefined;
  $("commits").inert = true;
  if (!sameSnapshot(data.overview)) {
    $("commits").replaceChildren();
    setCount($("commit-count"), null);
  }
  // Retire requests for the preceding snapshot even when this sidebar is hidden.
  factsPending = true;
  ++labelRequest;
  ++itemRequest;
  $("linked").inert = true;
  render(data);
  draftsPending = !sample && (current.active || $("draft-panel").open);
  const { remount } = data;
  if (remount?.draft) {
    if (current.right === remount.patch) $("content").value = remount.draft;
    else commentDrafts.set(remount.patch, remount.draft);
  }
  const destination = requested?.page || data.destination || remount?.page || (page === "commit" ? "commits" : page || "overview");
  historyPending = destination !== "commits";
  try {
    await show(destination, requested ? requested.target : data.target);
  } finally {
    if (page !== "overview") loadVisibleSections();
  }
  if (remount?.interrupted) throw new Error(t("restored"));
}

// Several reads can arrive together after idle reclamation. Recover once and
// only resume navigation that does not rely on stale rows or write decisions.
async function recoverRequest(action, payload) {
  // A cold probe must pass the same UI guards before restoring the session.
  if (action === "probe") return true;
  const previous = current;
  recovering ??= reloadPage().finally(() => { recovering = undefined; });
  await recovering;
  if (["checks", "comments", "compare", "files", "description", "drafts", "markdown"].includes(action)) {
    if (action === "files") {
      await current.pendingTree;
      if (payload.locate && !sameSnapshot(previous)) throw new Error(t("restored"));
    }
    return request(action, { ...payload, revision });
  }
  if (action === "commits") return loadCommits();
  throw new Error(t("restored"));
}

function load() {
  return run(reloadPage);
}

function prepareLayout() {
  const tree = $("tree-toggle");
  const info = $("info-toggle");
  const splitter = $("splitter");
  const narrow = matchMedia("(max-width: 680px)");
  const compact = matchMedia("(max-width: 980px)");
  let preferred = 270;
  function layout() {
    const hasTree = !$("tree-side").hidden;
    const hasInfo = !$("info-side").hidden;
    tree.setAttribute("aria-expanded", String(hasTree));
    info.setAttribute("aria-expanded", String(hasInfo));
    if (hasInfo) loadVisibleFacts();
    splitter.hidden = !hasTree || narrow.matches;
    const max = Math.min(540, innerWidth - (hasInfo && !compact.matches ? 690 : 390));
    const width = Math.max(215, Math.min(max, preferred));
    $("overview").style.setProperty("--tree-width", width + "px");
    splitter.setAttribute("aria-valuemin", 215);
    splitter.setAttribute("aria-valuemax", Math.max(215, max));
    splitter.setAttribute("aria-valuenow", width);
  }
  let showTree = true, showInfo = true;
  restoreLayout = settings => {
    if (!settings) return;
    preferred = settings.width;
    showTree = settings.tree;
    showInfo = settings.info;
    resetLayout();
  };
  saveLayout = () => {
    if (!current) return;
    const layout = {width:Math.round(preferred),tree:showTree,info:showInfo,
      filter:$("file-filter").value,activity:$("activity-filter").value};
    void saveReading({kind:"layout",layout}).catch(e=>notice(e.message,true));
  };
  function resetLayout() {
    $("tree-side").hidden = narrow.matches || !showTree;
    $("info-side").hidden = compact.matches || !showInfo;
    layout();
  }
  for (const toggle of [tree, info]) {
    toggle.onclick = () => {
      const side = $(toggle.getAttribute("aria-controls"));
      side.hidden = !side.hidden;
      if (toggle === tree && !narrow.matches) showTree = !side.hidden;
      if (toggle === info && !compact.matches) showInfo = !side.hidden;
      saveLayout();
      if (!side.hidden && narrow.matches) $(toggle === tree ? "info-side" : "tree-side").hidden = true;
      layout();
    };
  }
  function resize(px) {
    preferred = Math.max(215, Math.min(Number(splitter.getAttribute("aria-valuemax")), px));
    layout();
  }
  splitter.onlostpointercapture = () => saveLayout();
  splitter.onpointerdown = event => splitter.setPointerCapture(event.pointerId);
  splitter.onpointermove = event => {
    if (splitter.hasPointerCapture(event.pointerId)) resize(event.clientX);
  };
  splitter.onkeydown = event => {
    if (["ArrowLeft", "ArrowRight"].includes(event.key)) {
      event.preventDefault();
      resize(Number(splitter.getAttribute("aria-valuenow")) + (event.key === "ArrowLeft" ? -12 : 12));
      saveLayout();
    }
  };
  splitter.ondblclick = () => { resize(270); saveLayout(); };
  narrow.onchange = compact.onchange = resetLayout;
  window.addEventListener("resize", layout);
  resetLayout();
}

async function start() {
  const tab = await initTab(onTabEvent);
  inboxWindow = tab.window;
  inboxCheckout = tab.checkout;
  tabVisible = tab.visible;
  restoreSession = recoverRequest;
  for (const el of document.querySelectorAll("[data-text]")) el.textContent = t(el.dataset.text);
  for (const el of document.querySelectorAll("[data-label]")) {
    el.title = t(el.dataset.label);
    el.setAttribute("aria-label", el.title);
  }
  $("title").textContent = sample ? "Codeup · Sample" : "Codeup";
  $("web").hidden = sample;
  $("back").onclick = () => openidea.tab.close();
  $("refresh").onclick = load;
  $("operation").addEventListener("close", drainNavigation);
  for (const event of ["visibilitychange", "input", "click", "keyup", "close"]) {
    document.addEventListener(event, refreshAfterWrite, true);
  }
  $("web").onclick = () => run(() => ask("web"));
  openidea.tab.onChange(({ visible }) => {
    const returned = visible && !tabVisible;
    tabVisible = visible;
    if (returned) revisitReview();
    scheduleChecks();
    if (visible && page === "overview" && current?.activityUntil <= Date.now()) activityPending = true;
    if (!visible) return;
    if ((!current || resolvingLocally) && !busy && !$("operation").open) void load();
    else loadVisibleSections();
  });
  prepareActions();
  prepareLayout();
  $("previous").onclick = () => navigate(threadFilter, { backward: true });
  $("next").onclick = () => navigate(threadFilter, { backward: false });
  $("file-search").placeholder = t("searchFiles");
  for (const id of ["file-before","file-after","previous","next"]) {
    $(id).title += " · Alt+" + (["previous","next"].includes(id) ? "Shift+" : "") + (["file-before","previous"].includes(id) ? "↑" : "↓");
  }
  showPreview = markdownControls($("content"), $("comment-preview"), ask, t("emptyComment"));
  bindTabs(navigate);
  for (const option of $("discussion-options").querySelectorAll("[data-page]")) {
    option.onclick = () => navigate(option.dataset.page);
  }
  $("content").placeholder = t("commentHint");
  prepareDrafts();
  $("publish").onsubmit = event => {
    event.preventDefault();
    void run(async () => {
      const content = $("content").value;
      const publication = event.submitter === $("save-draft") ? "draft" : "publish";
      const result = await ask("comment", { content, patch: current.right, publication });
      if ($("content").value === content) {
        $("content").value = "";
        showPreview(false);
      }
      if (!result.overview.tree) result.overview.treeError = current.treeError;
      render(result);
      if (publication === "draft") {
        $("draft-panel").open = true;
        refreshDrafts();
      } else void activity();
    });
  };
  // A hot reload remounts all tabs at once. Hidden tabs must not consume
  // the limited host timers needed by the active review and inbox.
  if (tabVisible) await load();
}
start().catch(error => notice(error.message, true));
