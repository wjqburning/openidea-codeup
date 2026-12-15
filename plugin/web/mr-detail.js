"use strict";

const strings = {
  ...pickerStrings, ...actionStrings, ...mrStrings,
  previous: ["Previous thread", "上一条讨论"], next: ["Next thread", "下一条讨论"],
  tree: ["File tree", "文件树"], filter: ["Filter activity", "筛选动态"],
  ...activityStrings,
  versions: ["Versions", "版本动态"], allActivity: ["All activity", "全部动态"],
  noActivity: ["No matching activity", "暂无相关动态"],
  emptyComment: ["No comment yet", "暂无评论内容"],
  draftBlocked: ["Remove WIP before merging", "请先取消开发中标记"],
  unavailable: ["Merge status not confirmed", "尚未确认可合并"],
  back: ["Back to requests", "返回合并请求列表"], refresh: ["Refresh", "刷新"],
  approve: ["Approve", "通过"],
  overview: ["Overview", "概览"], files: ["Files", "文件改动"],
  commits: ["Commits", "提交改动"], checks: ["Automated checks", "自动化检查"],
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
  noFiles: ["No changed files", "暂无文件改动"], version: ["Version ", "版本"],
  base: ["Target ", "目标版本"], changed: ["Updated target branch", "更新目标分支"],
  added: ["Added", "新增"],
  commentHint: ["Write a comment in Markdown", "展开讲讲你的看法，支持 Markdown"],
  publish: ["Publish comment", "发布评论"],
  pending: ["Pending", "待评审"], pass: ["Approved", "通过"], reject: ["Request changes", "不通过"],
};

let revision = 0;
let current;
let busy = false;
let pendingNavigation;
const commentDrafts = new Map();
let showPreview;
let page;
let commitRequest;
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
  $("publish").querySelector(".primary").disabled = $("save-draft").disabled = true;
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
    $("publish").querySelector(".primary").disabled = $("save-draft").disabled = false;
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
      heading.append(iconNode("chevron-right"), iconNode("folder"), label);
      folder.append(heading);
      parent.append(folder);
      folders.set(entry.key, { parent: folder, depth: depth + 1 });
      continue;
    }
    const row = button("", () => navigate("files", { initialComparisonKey: entry.key }), "path");
    row.style.setProperty("--indent", 28 + 15 * depth + "px");
    row.title = file.path;
    row.append(changeIcon(file.path, file.status), label);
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
    const divergence = node("span", "divergence");
    divergence.append(m.behind, iconNode("vcs-incoming"), m.ahead, iconNode("vcs-outgoing"));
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
    const clean = node("span", "plus");
    clean.append(iconNode("success"), t("clean"));
    conditions.append(clean);
  }
  if (m.conflicts !== "HAS_CONFLICT" && m.requirements != null) conditions.append(node("span", "", t(m.requirements ? "passed" : "unmet")));
  conditions.hidden = !conditions.childElementCount || ["MERGED","CLOSED"].includes(m.state);
  count("file-count", m.count);
  updateDiscussionTools();
  $("reviewers").replaceChildren(...m.reviewers.map(p => person(p.name,
    t(p.status === "PASS" ? "pass" : p.status === "NOT_PASS" ? "reject" : "pending"))));
  if (!m.reviewers.length) $("reviewers").append(node("span", "muted", t("nobody")));
  const description = $("markdown-preview");
  if (m.description.html) description.innerHTML = m.description.html;
  else description.replaceChildren(node("div", "plain", m.description.text || t("noDescription")));
  description.classList.toggle("empty", !m.description.text && !m.description.html);
  paths(m);
  setVersions();
  const patch = m.versions.find(p => p.id === m.right);
  $("draft-panel").hidden = sample;
  $("publish").hidden = sample || !patch?.source;
  $("comment-version").textContent = patch?.source ? t("version") + patch.version : "";
}

async function loadDrafts(target, selecting) {
  const list = node("div");
  target.replaceChildren(list);
  list.setAttribute("aria-busy", "true");
  try {
    const drafts = await ask("drafts");
    if (!list.isConnected) return;
    if (!drafts.length) list.append(node("small", "muted", t("noDrafts")));
    else if (selecting) list.append(node("strong", "", t("includeDrafts")));
    for (const c of drafts) {
      if (selecting) {
        const label = node("label", "checkbox");
        const box = node("input");
        box.type = "checkbox";
        box.value = c.key;
        label.append(box, node("span", "plain", [locationLabel(c), c.content].filter(Boolean).join(" · ")));
        list.append(label);
      } else {
        list.append(commentRow(c, true));
      }
    }
  } catch (error) {
    list.append(node("span", "error", error.message), button(t("retry"), () => loadDrafts(target, selecting)));
  } finally {
    list.removeAttribute("aria-busy");
  }
}

let activityRequest = 0;
async function activity() {
  if ($("draft-panel").open) void loadDrafts($("draft-list"), false);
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

function onTabEvent(message) {
  if (message.event === "reconnected" && !current) return load();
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
    const [icon, tone] = ["pass", "success", "passed"].includes(state) ? ["success", "plus"] :
      ["fail", "failed", "error"].includes(state) ? ["error", "error"] : ["clock", "muted"];
    row.append(iconNode(icon), node("strong", "", task.name), node("span", "muted", task.tag), node("span", tone, task.state));
    if (task.details) row.append(iconNode("chevron-right"));
    details.append(row);
    if (task.details) details.append(node("div", "plain muted", task.details));
    root.append(details);
  }
}

// Branch divergence changes after a merge. The badge and list use the same patch history.
function loadCommits() {
  if (!commitRequest) {
    const pending = ask("commits");
    commitRequest = pending;
    pending.then(rows => {
      if (pending === commitRequest) count("commit-count", rows.length);
    }, error => {
      if (pending !== commitRequest) return;
      commitRequest = undefined;
      console.warn("Could not load MR commits", error.message);
    });
  }
  return commitRequest;
}

async function show(name, args) {
  const reviewing = ["files", "comments", "unresolved", "commit"].includes(name);
  const selected = name === "commit" ? "commits" : reviewing ? "files" : name;
  if (name === "commits" && !$("commits").childElementCount) {
    const commits = await loadCommits();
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
  if (!reviewing || name === "files") {
    revision = (await ask("files", { locate: args?.initialComparisonKey })).revision;
  }
  page = name;
  updateDiscussionTools();
  $("side-tools").hidden = name !== "overview";
  actionVisibility(current, name);
  for (const tab of document.querySelectorAll("[data-page]")) tab.setAttribute("aria-selected", String(tab.dataset.page === selected));
  for (const panel of document.querySelectorAll(".panel")) panel.hidden = panel.id !== (reviewing ? "changes" : name);
  const comparison = $("comparison");
  document.querySelector(".paths").prepend($("versions"));
  comparison.replaceChildren();
  if (name === "files") comparison.append($("versions"));
  if (name === "commit") {
    const back = button(t("commitBack"), () => navigate("commits"), "link");
    back.prepend(iconNode("arrow-left"));
    comparison.append(back);
  }
  // Hiding the panel keeps the file tree, selection and Diff scroll position mounted.
  if (reviewing) await showReview($("embedded"), revision, args?.initialComparisonKey);
  if (name === "overview") void activity();
}

async function reloadPage() {
  const data = await ask("load");
  savedNeedsRefresh = false;
  commitRequest = undefined;
  $("commits").replaceChildren();
  count("commit-count", null);
  render(data);
  await show(page === "commit" ? "commits" : page || "overview");
  void displayLabels();
  if (!sample) void displayItems();
  void loadCommits();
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
  await initTab(onTabEvent);
  for (const el of document.querySelectorAll("[data-text]")) el.textContent = t(el.dataset.text);
  for (const el of document.querySelectorAll("[data-label]")) {
    el.title = t(el.dataset.label);
    el.setAttribute("aria-label", el.title);
  }
  $("title").textContent = sample ? "Codeup · Sample" : "Codeup";
  $("web").hidden = sample;
  $("back").onclick = () => openidea.tab.close();
  $("refresh").onclick = load;
  $("web").onclick = () => run(() => ask("web"));
  prepareActions();
  prepareLayout();
  actionMenu("discussion-filter");
  $("previous").onclick = () => navigate(threadFilter, { backward: true });
  $("next").onclick = () => navigate(threadFilter, { backward: false });
  prepareActivityFilter("all");
  showPreview = markdownControls($("content"), $("comment-preview"), ask, t("emptyComment"));
  for (const tab of document.querySelectorAll("[data-page]")) tab.onclick = () => navigate(tab.dataset.page);
  $("content").placeholder = t("commentHint");
  $("draft-panel").ontoggle = () => {
    if ($("draft-panel").open) void loadDrafts($("draft-list"), false);
    else $("draft-list").replaceChildren();
  };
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
      render(result);
      if (publication === "draft") {
        if ($("draft-panel").open) void loadDrafts($("draft-list"), false);
        else $("draft-panel").open = true;
      } else void activity();
    });
  };
  await load();
}
start().catch(error => notice(error.message, true));
