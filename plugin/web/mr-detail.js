"use strict";

const strings = {
  ...pickerStrings, ...actionStrings, ...editorStrings,
  previous: ["Previous thread", "上一条讨论"], next: ["Next thread", "下一条讨论"],
  tree: ["File tree", "文件树"], filter: ["Filter activity", "筛选动态"],
  versions: ["Versions", "版本动态"], allActivity: ["All activity", "全部动态"],
  noActivity: ["No matching activity", "暂无相关动态"],
  emptyComment: ["No comment yet", "暂无评论内容"],
  draftBlocked: ["Remove WIP before merging", "请先取消开发中标记"],
  unavailable: ["Merge status not confirmed", "尚未确认可合并"],
  back: ["Back to requests", "返回合并请求列表"], refresh: ["Refresh", "刷新"],
  web: ["Open in Codeup", "在云效打开"], approve: ["Approve", "通过"],
  overview: ["Overview", "概览"], files: ["Files", "文件改动"],
  commits: ["Commits", "提交改动"], checks: ["Automated checks", "自动化检查"],
  comments: ["Comments", "全部评论"], unresolved: ["Unresolved", "待解决"],
  activity: ["Activity", "动态"], info: ["Basic information", "基础信息"],
  reviewers: ["Reviewers", "评审人"], labels: ["Labels", "类标"],
  left: ["Compare from", "起始版本"], right: ["Compare to", "对比版本"],
  merge: ["wants to merge", "希望将"], into: ["into", "合并至"],
  conflict: ["Merge conflicts unresolved", "代码冲突未解决"], blocked: ["Cannot merge", "无法合并"],
  clean: ["No conflicts", "无代码冲突"], passed: ["Merge requirements passed", "合并条件已满足"],
  unmet: ["Merge requirements not met", "合并条件尚未满足"], unknown: ["Not reported", "未提供"],
  behind: ["Behind", "落后"], ahead: ["Ahead", "领先"],
  noDescription: ["No description", "暂无描述"], noLabels: ["No labels", "暂无类标"],
  nobody: ["No reviewers", "暂无评审人"], noCommits: ["No commits", "暂无提交"],
  noFiles: ["No changed files", "暂无文件改动"], version: ["Version ", "版本"],
  base: ["Target ", "目标版本"], changed: ["Updated target branch", "更新目标分支"],
  added: ["Added", "新增"],
  commentHint: ["Write a comment in Markdown", "展开讲讲你的看法，支持 Markdown"],
  publish: ["Publish comment", "发布评论"],
  timeout: ["OpenIDEA did not return a response.", "OpenIDEA 未返回响应。"],
  retry: ["Retry", "重试"],
  pending: ["Pending", "待评审"], pass: ["Approved", "通过"], reject: ["Request changes", "不通过"],
};

let revision = 0;
let current;
let busy = false;
let pendingNavigation;
const commentDrafts = new Map();
let showPreview;
let page;
let commits;
let threadFilter = "unresolved";
let discussions = [];
const ask = (action, args) => request(action, { ...args, revision });

function notice(message, error = false) {
  const box = $("notice");
  box.hidden = !message;
  box.className = error ? "error" : "muted";
  box.textContent = message;
}

// The Rust session advances one revision at a time. Only queue navigation, never writes.
function navigate(name, args) {
  if (busy) {
    pendingNavigation = { name, args };
    return;
  }
  return run(() => show(name, args));
}

async function run(task) {
  if (busy || (savedNeedsRefresh && task !== reloadPage)) return;
  busy = true;
  $("publish").querySelector(".primary").disabled = true;
  $("left").disabled = $("right").disabled = true;
  notice("");
  document.body.setAttribute("aria-busy", "true");
  try {
    await task();
    notice("");
  } catch (error) {
    notice(error.message, true);
    if (!current || savedNeedsRefresh) $("notice").append(button(t("retry"), load));
  } finally {
    document.body.removeAttribute("aria-busy");
    busy = false;
    $("publish").querySelector(".primary").disabled = false;
    $("left").disabled = $("right").disabled = false;
    if (current) setVersions();
    const next = pendingNavigation;
    pendingNavigation = undefined;
    if (next && !savedNeedsRefresh) void navigate(next.name, next.args);
  }
}

function count(id, n) {
  const badge = $(id);
  badge.hidden = n == null;
  badge.textContent = n > 99 ? "99+" : n;
  badge.title = n == null ? "" : String(n);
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
  void run(async () => {
    const next = await ask("compare", { left, right });
    render(next);
    await show(destination);
  });
}

function paths(data) {
  const root = $("paths");
  root.replaceChildren();
  const folders = new Map([[null, { parent: root, depth: 0 }]]);
  for (const entry of data.files) {
    const { parent, depth } = folders.get(entry.parent);
    const file = entry.file;
    const label = node("span", "name", entry.label);
    if (!file) {
      const folder = node("details");
      folder.open = true;
      const heading = node("summary", "path folder");
      heading.style.setProperty("--indent", 6 + 15 * depth + "px");
      heading.innerHTML = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1.5 3h5l2 2h6v8h-13z"/></svg>';
      heading.append(label);
      folder.append(heading);
      parent.append(folder);
      folders.set(entry.key, { parent: folder, depth: depth + 1 });
      continue;
    }
    const row = button("", () => navigate("files", { initialComparisonKey: entry.key }), "path");
    row.style.setProperty("--indent", 23 + 15 * depth + "px");
    row.title = file.path;
    const [color, symbol] = { added: ["plus", "+"], deleted: ["minus", "−"], renamed: ["renamed","→"], modified: ["modified","·"] }[file.status];
    row.append(node("span", "status " + color, symbol), label);
    if (file.added) row.append(node("small", "plus", "+" + file.added));
    if (file.deleted) row.append(node("small", "minus", "−" + file.deleted));
    parent.append(row);
  }
  if (!data.count) root.append(node("p", "muted", t("noFiles")));
}

function render(result) {
  revision = result.revision;
  const m = result.overview;
  if (current?.right !== m.right) {
    const input = $("content");
    if (current) {
      if (input.value) commentDrafts.set(current.right, input.value);
      else commentDrafts.delete(current.right);
    }
    input.value = commentDrafts.get(m.right) || "";
    showPreview(false);
  }
  current = m;
  $("nav").hidden = false;
  $("title").textContent = $("title").title = document.title = m.title;
  displayActions(m);
  const state = node("span", "state", m.stateLabel);
  state.dataset.state = m.state;
  const meta = $("meta");
  meta.replaceChildren(state, node("span", "", "#" + m.number), node("span", "", m.author),
    node("span", "", t("merge")), ref(m.source), node("span", "", t("into")), ref(m.target));
  if (m.behind != null && m.ahead != null) {
    const divergence = node("span", "", m.behind + " ↓  " + m.ahead + " ↑");
    divergence.title = t("behind") + " " + m.behind + " · " + t("ahead") + " " + m.ahead;
    meta.append(divergence);
  }
  if (m.totals) meta.append(node("strong", "plus", "+" + m.totals.added), node("strong", "minus", "−" + m.totals.deleted));
  const conditions = $("conditions");
  conditions.replaceChildren();
  if (m.conflicts !== "HAS_CONFLICT") resolvingLocally = false;
  if (m.conflicts === "HAS_CONFLICT") {
    conditions.append(conflictWarning(m));
  } else if (m.conflicts === "NO_CONFLICT") {
    conditions.append(node("span", "plus", "✓ " + t("clean")));
  }
  if (m.conflicts !== "HAS_CONFLICT" && m.requirements != null) conditions.append(node("span", "", t(m.requirements ? "passed" : "unmet")));
  conditions.hidden = !conditions.childElementCount || ["MERGED","CLOSED"].includes(m.state);
  count("file-count", m.count);
  count("commit-count", commits?.length ?? m.ahead);
  updateDiscussionTools();
  $("reviewers").replaceChildren(...m.reviewers.map(p => person(p.name,
    t(p.status === "PASS" ? "pass" : p.status === "NOT_PASS" ? "reject" : "pending"))));
  if (!m.reviewers.length) $("reviewers").append(node("span", "muted", t("nobody")));
  displayLabels(m);
  const description = $("markdown-preview");
  if (m.description.html) description.innerHTML = m.description.html;
  else description.replaceChildren(node("div", "plain", m.description.text || t("noDescription")));
  description.classList.toggle("empty", !m.description.text && !m.description.html);
  paths(m);
  setVersions();
  const patch = m.versions.find(p => p.id === m.right);
  $("publish").hidden = sample || !patch?.source;
  $("comment-version").textContent = patch?.source ? t("version") + patch.version : "";
}

function renderTimeline() {
  const filter = $("activity-filter").value;
  const timeline = $("timeline");
  const m = current;
  const entries = [];
  const latest = new Map();
  for (const p of m.versions) {
    if (!latest.has(p.source) || p.version > latest.get(p.source).version) latest.set(p.source, p);
  }
  for (const patch of filter === "all" || filter === "versions" ? m.versions : []) {
    const row = node("div", "event");
    const marker = node("span", "event-icon");
    marker.setAttribute("aria-hidden", "true");
    marker.innerHTML = patch.source
      ? '<svg viewBox="0 0 16 16"><path d="M1 8h4m6 0h4"/><circle cx="8" cy="8" r="3"/></svg>'
      : '<svg viewBox="0 0 16 16"><path d="M4 4v8m0-4h4q4 0 4-4"/><circle cx="4" cy="3" r="1.5"/><circle cx="12" cy="3" r="1.5"/><circle cx="4" cy="13" r="1.5"/></svg>';
    row.append(marker);
    const name = (patch.source ? t("version") : t("base")) + patch.version;
    const opposite = latest.get(!patch.source);
    const link = button(name, () => patch.source ? compare(opposite.id, patch.id) : compare(patch.id, opposite.id), "link");
    row.append(node("span", "muted", patch.source ? t("added") : t("changed")), link, node("code", "muted", patch.sha.slice(0, 8)));
    if (patch.date) row.append(node("time", "muted", dateText(patch.date)));
    entries.push({ row, date: patch.date });
  }
  if (filter !== "versions") {
    for (const c of discussions) {
      if (filter === "unresolved" && c.resolved !== false) continue;
      entries.push({ row: commentRow(c), date: c.date });
    }
  }
  for (const entry of entries) {
    const time = Date.parse(entry.date);
    entry.time = Number.isFinite(time) ? time : Infinity;
  }
  entries.sort((a, b) => a.time - b.time);
  timeline.replaceChildren(...entries.map(e => e.row));
  if (!entries.length && !$("discussion").childElementCount && !$("discussion").hasAttribute("aria-busy")) timeline.append(node("p", "muted", t("noActivity")));
}

function commentRow(c) {
  const row = node("article", "comment");
  const heading = person(c.author, c.path ? c.path + (c.line ? ":" + c.line : "") : "");
  if (c.date) heading.append(node("time", "muted", dateText(c.date)));
  row.append(heading, node("p", "", c.content));
  for (const reply of c.replies || []) row.append(commentRow(reply));
  return row;
}

let activityRequest = 0;
async function activity() {
  const target = $("discussion");
  const token = ++activityRequest;
  const data = current;
  target.replaceChildren();
  if (data.comments === 0) {
    target.removeAttribute("aria-busy");
    discussions = [];
    return renderTimeline();
  }
  // Keep this request's existing comments in place until the refresh completes.
  target.setAttribute("aria-busy", "true");
  renderTimeline();
  try {
    const list = await ask("activity");
    if (current !== data || token !== activityRequest) return;
    discussions = list;
  } catch (error) {
    if (current === data && token === activityRequest) target.replaceChildren(node("span","error", error.message), button(t("retry"), activity));
  } finally {
    if (token === activityRequest) {
      target.removeAttribute("aria-busy");
      if (current === data) renderTimeline();
    }
  }
}

function discussionChanged(message) {
  if (message.event !== "discussionChanged" || !current || message.revision !== revision) return;
  current.comments = message.comments;
  current.unresolved = message.unresolved;
  updateDiscussionTools();
  if (page === "overview") void activity();
}

function updateDiscussionTools() {
  count("comment-count", current.comments);
  count("pending-count", current.unresolved);
  const n = current[threadFilter];
  $("discussion-label").textContent = t(threadFilter) + (n == null ? "" : " " + (n > 99 ? "99+" : n));
  $("previous").disabled = $("next").disabled = n === 0;
  $("discussion-filter").classList.toggle("selected", page === threadFilter);
}

function renderChecks(report) {
  const root = $("report");
  root.replaceChildren(node("div", "check-summary", report.summary));
  if (report.error) {
    root.append(node("p", "error", report.error), button(t("retry"), () => navigate("checks")));
  }
  for (const task of report.tasks) {
    const details = node(task.details ? "details" : "div", "check-task");
    const row = node(task.details ? "summary" : "div", "check-row");
    const state = task.state.toLowerCase();
    const [icon, tone] = ["pass", "success", "passed"].includes(state) ? ["✓", "plus"] :
      ["fail", "failed", "error"].includes(state) ? ["×", "error"] : ["◷", "muted"];
    row.append(node("span", tone, icon), node("strong", "", task.name), node("span", "muted", task.tag), node("span", tone, task.state));
    details.append(row);
    if (task.details) details.append(node("div", "plain muted", task.details));
    root.append(details);
  }
}

async function show(name, args) {
  const native = ["files", "comments", "unresolved", "commit"].includes(name);
  const selected = name === "commit" ? "commits" : native ? "files" : name;
  if (name === "commits" && !commits) {
    commits = await ask("commits");
    count("commit-count", commits.length);
    $("commits").replaceChildren();
    const list = new CommitListPreview($("commits"), ask, commit => navigate("commit", commit));
    list.append(commits);
    if (!commits.length) $("commits").append(node("p","muted", t("noCommits")));
  } else if (name === "checks") {
    renderChecks(await ask("checks"));
  } else if (name === "commit") {
    revision = (await ask("commit", { sha: args.id })).revision;
  } else if (name === "comments" || name === "unresolved") {
    revision = (await ask(args ? "stepThread" : "comments", { unresolved: name === "unresolved", ...args })).revision;
    threadFilter = name;
  }
  if (!native || name === "files") {
    revision = (await ask("files", { locate: args?.initialComparisonKey })).revision;
  }
  page = name;
  updateDiscussionTools();
  $("side-tools").hidden = name !== "overview";
  actionVisibility(current, name);
  for (const tab of document.querySelectorAll("[data-page]")) tab.setAttribute("aria-selected", String(tab.dataset.page === selected));
  for (const panel of document.querySelectorAll(".panel")) panel.hidden = panel.id !== (native ? "changes" : name);
  const comparison = $("comparison");
  document.querySelector(".paths").prepend($("versions"));
  comparison.replaceChildren();
  if (name === "files") comparison.append($("versions"));
  if (name === "commit") comparison.append(button("← " + t("commitBack"), () => navigate("commits"), "link"));
  // Hiding the panel keeps the host tree, selection and Diff scroll position mounted.
  if (native) await openidea.tab.review($("native"), revision, args?.initialComparisonKey);
  if (name === "overview") void activity();
}

async function reloadPage() {
  const data = await ask("load");
  savedNeedsRefresh = false;
  commits = undefined;
  render(data);
  await show(page === "commit" ? "commits" : page || "overview");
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
    splitter.hidden = !hasTree || narrow.matches;
    const max = Math.min(540, innerWidth - (hasInfo && !compact.matches ? 690 : 390));
    const width = Math.max(215, Math.min(max, preferred));
    $("overview").style.setProperty("--tree-width", width + "px");
    splitter.setAttribute("aria-valuemin", 215);
    splitter.setAttribute("aria-valuemax", Math.max(215, max));
    splitter.setAttribute("aria-valuenow", width);
  }
  function resetLayout() {
    $("tree-side").hidden = narrow.matches;
    $("info-side").hidden = compact.matches;
    layout();
  }
  for (const toggle of [tree, info]) {
    toggle.onclick = () => {
      const side = $(toggle.getAttribute("aria-controls"));
      side.hidden = !side.hidden;
      if (!side.hidden && narrow.matches) $(toggle === tree ? "info-side" : "tree-side").hidden = true;
      layout();
    };
  }
  function resize(px) {
    preferred = Math.max(215, Math.min(Number(splitter.getAttribute("aria-valuemax")), px));
    layout();
  }
  splitter.onpointerdown = event => splitter.setPointerCapture(event.pointerId);
  splitter.onpointermove = event => {
    if (splitter.hasPointerCapture(event.pointerId)) resize(event.clientX);
  };
  splitter.onkeydown = event => {
    if (["ArrowLeft", "ArrowRight"].includes(event.key)) {
      event.preventDefault();
      resize(Number(splitter.getAttribute("aria-valuenow")) + (event.key === "ArrowLeft" ? -12 : 12));
    }
  };
  splitter.ondblclick = () => resize(270);
  narrow.onchange = compact.onchange = resetLayout;
  window.addEventListener("resize", layout);
  resetLayout();
}

async function start() {
  const scope = await initTab(discussionChanged);
  for (const el of document.querySelectorAll("[data-text]")) el.textContent = t(el.dataset.text);
  for (const el of document.querySelectorAll("[data-label]")) {
    el.title = t(el.dataset.label);
    el.setAttribute("aria-label", el.title);
  }
  $("title").textContent = scope.sample ? "Codeup · Sample" : "Codeup";
  $("web").hidden = sample;
  $("back").onclick = () => openidea.tab.close();
  $("refresh").onclick = load;
  $("web").onclick = () => run(() => ask("web"));
  prepareActions();
  prepareLayout();
  actionMenu("discussion-filter");
  prepareReviewMenus([...document.querySelectorAll(".action-menu")], [$("changes")]);
  $("previous").onclick = () => navigate(threadFilter, { backward: true });
  $("next").onclick = () => navigate(threadFilter, { backward: false });
  setChoices($("activity-filter"), [
    { value: "all", label: t("allActivity") },
    { value: "versions", label: t("versions") },
    { value: "comments", label: t("comments") },
    { value: "unresolved", label: t("unresolved") },
  ], "all", renderTimeline);
  showPreview = markdownControls($("content"), $("comment-preview"), ask, t("emptyComment"));
  for (const tab of document.querySelectorAll("[data-page]")) tab.onclick = () => navigate(tab.dataset.page);
  $("content").placeholder = t("commentHint");
  $("content").addEventListener("invalid", () => showPreview(false));
  $("publish").onsubmit = event => {
    event.preventDefault();
    void run(async () => {
      const content = $("content").value;
      const result = await ask("comment", { content, patch: current.right });
      if ($("content").value === content) {
        $("content").value = "";
        showPreview(false);
      }
      render(result);
      void activity();
    });
  };
  await load();
}
start().catch(error => notice(error.message, true));
