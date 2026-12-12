"use strict";

const strings = {
  ...pickerStrings, ...editorStrings,
  heading: ["New merge request", "新建合并请求"],
  conflicts: ["Merge conflicts detected. You can still create the merge request.", "代码存在冲突，仍可创建合并请求。"],
  unchecked: ["Conflicts not checked", "未检测冲突"],
  missingTip: ["Select branches with full commit IDs.", "请选择包含完整提交 ID 的分支。"],
  back: ["Close new merge request", "关闭新建合并请求"],
  sample: ["Sample repository", "示例代码库"],
  source: ["Source branch", "来源"],
  target: ["Target branch", "目标"],
  branches: ["Branches", "分支"],
  details: ["Merge request details", "合并请求详情"],
  chooseBranch: ["Choose a branch", "选择分支"],
  branchSearch: ["Search branches", "搜索分支"],
  noHead: ["No commit details", "无提交信息"],
  defaultBranch: ["Default branch", "默认分支"],
  info: ["Basic information", "基础信息"],
  commits: ["Commits", "提交列表"],
  files: ["Changed files", "文件改动"],
  web: ["Open in Codeup ↗", "在云效打开 ↗"],
  title: ["Title", "标题"],
  titleHint: ["Summarize the change", "简要概括本次改动"],
  descriptionHint: ["Summarize the change and how you tested it. Markdown is supported.", "直接输入描述或选择描述模板，支持 Markdown"],
  reviewers: ["Reviewers", "评审人"],
  wip: ["Mark as work in progress (WIP)", "标记为开发中（WIP）"],
  viewDocs: ["View documentation", "查看文档"],
  noComparison: ["Could not check AI review limits. Retry the comparison on the Commits or Files tab.", "无法检查 AI 评审限制，请在提交列表或文件改动中重试。"],
  runAiReview: ["Run AI review after creation", "新建后立即执行 AI 评审"],
  aiReviewHint: ["Requires Yunxiao AI review to be enabled for your organization.", "需在云效组织开通 AI 评审，使用时可能消耗 AI 积分。"],
  labels: ["Labels", "类标"],
  moreTemplates: ["More templates", "更多模板"],
  recommended: ["Recommended by Yunxiao", "来自云效官方推荐"],
  recentReviewers: ["Recently added", "最近添加过"],
  recentUnavailable: ["Could not load recent reviewers", "最近评审人加载失败"],
  repositoryTemplates: ["Repository templates", "代码库模板"],
  commitNotesOption: ["Commit notes", "提交说明"],
  emptyDescription: ["The description is empty.", "描述为空。"],
  commitNotes: ["Add commit notes", "添加提交说明"],
  noCommitNotes: ["There are no commit notes for these branches.", "当前分支比较没有可添加的提交说明。"],
  templates: ["Description templates", "描述模板"],
  retryLabels: ["Retry labels", "重试关联类标"],
  openCreated: ["Open merge request", "打开合并请求"],
  labelFailure: ["Labels could not be attached", "类标关联失败"],
  wipUnconfirmed: ["Codeup did not confirm the WIP status.", "云效返回的状态未确认是「开发中」。"],
  loading: ["Loading…", "加载中…"],
  retry: ["Retry", "重试"],
  chooseBoth: ["Choose a source and target branch to preview the changes.", "选择源分支和目标分支后查看变更。"],
  sameBranch: ["Source and target must be different.", "源分支和目标分支必须不同。"],
  none: ["No changes in this comparison.", "这两个分支之间没有改动。"],
  titleLength: ["Use a title of at most 256 characters.", "标题最多 256 个字符。"],
  descriptionLength: ["Use a description of at most 10,000 characters.", "描述最多 10,000 个字符。"],
  created: ["Created merge request", "已创建合并请求"],
  unconfirmed: ["Creation could not be confirmed. Check Created by me before trying again.", "未能确认是否已创建。请先检查「我发起的」，再决定是否重试。"],
  timeout: ["OpenIDEA did not return a response.", "OpenIDEA 未返回响应。"],
  broken: ["Could not open this form. Close the tab and reopen it from Codeup.", "表单加载失败。请关闭标签页，再从 Codeup 打开。"],
};

function picker(container, labelId, placeholder, searchLabel, load, display, onChoose) {
  const root = $("picker-template").content.firstElementChild.cloneNode(true);
  container.append(root);
  const summary = root.querySelector("summary");
  const value = root.querySelector(".picker-value");
  value.id = container.id + "-value";
  summary.setAttribute("aria-labelledby", labelId + " " + value.id);
  const search = root.querySelector("input");
  search.placeholder = searchLabel;
  search.setAttribute("aria-label", searchLabel);
  const results = root.querySelector(".picker-results");
  const setValue = (name) => {
    value.textContent = name || placeholder;
    value.title = name || "";
  };
  setValue();
  const pages = pagedChoices(results, load, (item) => {
    const [name, detail] = display(item);
    if (!name) return;
    const option = button(name, () => {
      onChoose(item);
      root.open = false;
      summary.focus();
    }, "option");
    option.title = name;
    if (detail) option.append(node("small", "", detail));
    return option;
  });
  root.addEventListener("toggle", () => {
    fitReviewMenus();
    if (root.open) {
      search.focus();
      pages.search("");
    } else {
      pages.clear();
      search.value = "";
    }
  });
  search.addEventListener("input", () => pages.search(search.value, 250));
  root.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && root.open) {
      event.stopPropagation();
      root.open = false;
      summary.focus();
    } else if (event.key === "Enter" && event.target === search) {
      event.preventDefault();
      results.querySelector(".option")?.click();
    } else if (event.key === "ArrowDown" && event.target === search) {
      event.preventDefault();
      results.querySelector("button")?.focus();
    }
  });
  document.addEventListener("pointerdown", (event) => {
    if (root.open && !root.contains(event.target)) root.open = false;
  });
  root.addEventListener("focusout", (event) => {
    if (event.relatedTarget && !root.contains(event.relatedTarget)) root.open = false;
  });
  return { setValue };
}

const branches = { source: null, target: null };
const reviewers = new Map();
let recentReviewers = [];
const labels = new Map();
const workItems = new Map();
let lookingUpWorkItem = false;
let addingCommitNotes = false;
const tabs = ["info", "commits", "files"];
const loaded = new Set();
let active = "info";
let comparisonVersion = 0;
let conflictTimer;
let comparisonCommits;
let commitScroll = 0;
let fitReviewMenus;
let sending = false;
let locked = false;
let titleEdited = false;
let initialBranches;

function info(text, error = false) {
  $("status").textContent = text;
  $("status").classList.toggle("error", error);
}

function setWip(enabled) {
  const title = $("title");
  title.value = (enabled ? "[WIP]" : "") + title.value.trimStart().replace(wipPrefix, "");
  updateSubmit();
}

let aiReviewState;
function setAiReview(state, limit) {
  aiReviewState = state;
  const option = $("ai-option");
  const input = $("ai-review");
  input.disabled = state !== "ready";
  if (input.disabled && state !== "loading") input.checked = false;
  option.tabIndex = input.disabled ? 0 : -1;
  $("ai-review-hint").textContent = limit || t(state === "ready" ? "aiReviewHint" : state);
  $("ai-docs").hidden = !limit;
  updateSubmit();
}

function updateSubmit() {
  const title = $("title").value.trim();
  const wip = wipPrefix.test(title);
  $("wip").checked = wip;
  $("toggle-wip").textContent = t(wip ? "cancelWip" : "markWip");
  const tooLong = [...title].length > 256;
  const longDescription = [...$("description").value].length > 10_000;
  const same = branches.source && branches.target && branches.source.name === branches.target.name;
  $("title").setCustomValidity(tooLong ? t("titleLength") : "");
  $("description").setCustomValidity(longDescription ? t("descriptionLength") : "");
  $("submit").disabled = sending || locked || lookingUpWorkItem ||
    !branches.source || !branches.target || same || !title.replace(wipPrefix, "") || tooLong || longDescription ||
    ($("ai-review").checked && $("ai-review").disabled);
  for (const option of document.querySelectorAll("[data-commit-notes]")) {
    option.disabled = addingCommitNotes || !branches.source || !branches.target || same;
  }
  if (!sending && !locked) {
    const message = same ? t("sameBranch") : tooLong ? t("titleLength") : longDescription ? t("descriptionLength") : "";
    info(message, Boolean(message));
  }
}

function renderHead(side) {
  const element = $(side + "-head");
  const commit = branches[side]?.commit;
  element.replaceChildren();
  if (!commit) {
    element.append(node("span", "muted", branches[side] ? t("noHead") : "—"));
    return;
  }
  const title = node("span", "head-title ellipsis", commit.title || "");
  title.title = commit.title || "";
  const author = node("span", "head-author ellipsis", commit.authorName || "");
  author.title = commit.authorName || "";
  if (commit.authorName) element.append(authorAvatar(commit.authorName, 1));
  element.append(author, title, node("time", "muted", dateText(commit.committedDate)), commitHash(commit.id));
}

function pair() {
  return { source: branches.source?.name, target: branches.target?.name };
}

function showCheck(state, reason = "") {
  const status = $("conflict-status");
  status.hidden = !state;
  status.dataset.state = state;
  $("check-message").textContent = state ? t(state) + (reason ? " · " + reason : "") : "";
  $("retry-check").hidden = state !== "unchecked";
}

async function checkConflicts() {
  const version = comparisonVersion;
  const sourceSha = branches.source.commit?.id;
  const targetSha = branches.target.commit?.id;
  if (!sourceSha || !targetSha) {
    showCheck("unchecked", t("missingTip"));
    return;
  }
  showCheck("");
  $("branches").setAttribute("aria-busy", "true");
  try {
    const result = await request("checkConflicts", { ...pair(), sourceSha, targetSha });
    if (version === comparisonVersion) showCheck(result.conflicts ? "conflicts" : "");
  } catch (error) {
    if (version === comparisonVersion) showCheck("unchecked", error.message);
  } finally {
    if (version === comparisonVersion) $("branches").removeAttribute("aria-busy");
  }
}

function setBranch(side, branch, pick) {
  branches[side] = branch;
  descriptionStatus("");
  pick.setValue(branch.name);
  if (side === "source" && !titleEdited) {
    const title = branch.commit?.title || "";
    $("title").value = $("wip").checked && !wipPrefix.test(title) ? "[WIP]" + title : title;
  }
  renderHead(side);
  const canCompare = branches.source && branches.target && branches.source.name !== branches.target.name;
  setAiReview(canCompare ? "loading" : "chooseBoth");
  comparisonVersion++;
  clearTimeout(conflictTimer);
  $("branches").removeAttribute("aria-busy");
  showCheck("");
  if (!sample && canCompare) {
    conflictTimer = setTimeout(checkConflicts, 250);
  }
  if (active === "commit") changeTab("commits");
  if ($("files").querySelector(".native-review")) {
    void openidea.tab.review(null).catch(error => showCheck(error.message));
  }
  loaded.clear();
  comparisonCommits = undefined;
  commitScroll = 0;
  for (const list of ["commits", "files"]) {
    $("tab-" + list).querySelector(".count").hidden = true;
    $(list).removeAttribute("aria-busy");
    $(list).replaceChildren();
  }
  if (active !== "info") void renderComparison(active);
  else if (canCompare) {
    // Populate both counts from the same comparison used by the two tabs.
    void renderComparison("commits");
  }
}

function changeTab(next, focus = false) {
  if (active === "commits") commitScroll = document.querySelector(".scroll").scrollTop;
  if (active === "commit") {
    $("commit").replaceChildren();
    void openidea.tab.review(null).catch(error => info(error.message, true));
  }
  active = next;
  $("commit").hidden = next !== "commit";
  for (const name of tabs) {
    const tab = $("tab-" + name);
    const selected = (next === "commit" ? "commits" : next) === name;
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    $(name).hidden = next !== name;
  }
  if (focus) $("tab-" + next).focus();
  if (next === "commits" && comparisonCommits) document.querySelector(".scroll").scrollTop = commitScroll;
  if (next !== "info" && next !== "commit" && !loaded.has(next)) void renderComparison(next);
}

async function previewCommit(refs, commit) {
  const panel = $("commit");
  const nav = node("div", "commit-nav");
  const slot = node("div", "native-review");
  const back = button("← " + t("commitBack"), () => changeTab("commits", true), "text-action");
  nav.append(back, node("code", "", commit.id.slice(0, 8)));
  if (!sample) nav.append(button(t("web"), async () => {
    try {
      await request("openCommit", { ...refs, sha: commit.id });
    } catch (error) {
      if (nav.isConnected) info(error.message, true);
    }
  }, "text-action"));
  // Only one native surface can be attached to the tab at a time.
  loaded.delete("files");
  $("files").replaceChildren();
  changeTab("commit");
  panel.replaceChildren(nav, slot);
  slot.setAttribute("aria-busy", "true");
  back.focus();
  try {
    const result = await request("previewCommit", { ...refs, sha: commit.id });
    if (!nav.isConnected) return;
    fitReviewMenus();
    await openidea.tab.review(slot, result.revision);
  } catch (error) {
    if (!nav.isConnected) return;
    slot.replaceWith(node("p", "message error", error.message));
  } finally {
    slot.removeAttribute("aria-busy");
  }
}

async function renderComparison(list, offset = 0) {
  const panel = $(list);
  const refs = pair();
  const version = comparisonVersion;
  if (!refs.source || !refs.target || refs.source === refs.target) {
    panel.replaceChildren(node("p", "message muted", t("chooseBoth")));
    return;
  }
  if (!offset) loaded.add(list);
  const feedback = offset ? comparisonCommits.more : panel;
  const slot = list === "files" ? node("div", "native-review") : null;
  if (slot) panel.append(slot);
  const owner = slot || feedback;
  owner.setAttribute("aria-busy", "true");
  try {
    const result = await request("compare", { ...refs, list, offset });
    if (version !== comparisonVersion || !owner.isConnected) return;
    if (!offset) setAiReview(result.aiReviewLimit ? "limited" : "ready", result.aiReviewLimit);
    for (const name of ["commits", "files"]) {
      const count = $("tab-" + name).querySelector(".count");
      count.textContent = result[name] > 99 ? "99+" : result[name];
      count.title = String(result[name]);
      count.setAttribute("aria-label", count.title);
      count.hidden = false;
    }
    if (slot) {
      if (result.files) {
        fitReviewMenus();
        await openidea.tab.review(slot, result.revision);
      } else {
        slot.replaceWith(node("p", "message muted", t("none")));
      }
      return;
    }
    if (!result.rows.length && !offset) {
      panel.append(node("p", "message muted", t("none")));
      return;
    }
    const next = offset + result.rows.length;
    const showMore = result.rows.length && next < result[list]
      ? () => void renderComparison(list, next) : undefined;
    comparisonCommits ??= new CommitListPreview(panel,
      (action, payload) => request(action, { ...refs, ...payload }),
      commit => previewCommit(refs, commit));
    comparisonCommits.append(result.rows, showMore);
  } catch (error) {
    if (version !== comparisonVersion || !owner.isConnected) return;
    slot?.remove();
    if (!offset && aiReviewState === "loading") setAiReview("noComparison");
    const failure = node("p", "message error", error.message);
    const retry = button(t("retry"), () => {
      failure.remove();
      retry.remove();
      void renderComparison(list, offset);
    });
    feedback.append(failure, retry);
  } finally {
    if (version === comparisonVersion) owner.removeAttribute("aria-busy");
  }
}

function renderChips(container, items, label, focus, color, onRemove) {
  $(container).replaceChildren(...[...items.entries()].map(([id, item]) => {
    const name = label(item);
    const remove = button(name + " ×", () => {
      items.delete(id);
      renderChips(container, items, label, focus, color, onRemove);
      onRemove?.();
      focus().focus();
    }, "chip");
    remove.setAttribute("aria-label", language ? "移除 " + name : "Remove " + name);
    const tint = color?.(item);
    if (/^#[0-9a-f]{6}$/i.test(tint || "")) remove.style.borderInlineStart = "3px solid " + tint;
    return remove;
  }));
}

function renderReviewers() {
  renderChips("selected-reviewers", reviewers, (row) => row.name,
    () => $("reviewer-picker").querySelector("button"), undefined, renderRecentReviewers);
  renderRecentReviewers();
}

function renderRecentReviewers() {
  const section = $("recent-reviewers");
  const offered = recentReviewers.filter((person) => !reviewers.has(person.userId)).slice(0, 3);
  section.hidden = !offered.length;
  section.replaceChildren();
  for (const person of offered) {
    const pick = button(person.name, () => {
      reviewers.set(person.userId, person);
      renderReviewers();
      $("reviewer-picker").querySelector("button").focus();
    });
    section.append(pick);
  }
  section.append(node("span", "muted", t("recentReviewers")));
}

async function loadRecentReviewers() {
  const section = $("recent-reviewers");
  try {
    recentReviewers = await request("recentReviewers");
    renderRecentReviewers();
  } catch (error) {
    section.hidden = false;
    const retry = button(t("retry"), () => {
      retry.disabled = true;
      void loadRecentReviewers();
    });
    section.replaceChildren(node("span", "muted", t("recentUnavailable") + " · " + error.message), retry);
  }
}

function descriptionStatus(message, error = false) {
  const status = $("description-status");
  status.textContent = message;
  status.classList.toggle("error", error);
  status.hidden = !message;
}

function appendDescription(text) {
  const description = $("description");
  const tail = description.value.trim() && !text.startsWith("\n") ? "\n\n" : "";
  if ([...description.value + tail + text].length > 10_000) {
    descriptionStatus(t("descriptionLength"), true);
    return;
  }
  showMarkdownPreview(false);
  description.setRangeText(tail + text, description.value.length, description.value.length, "end");
  description.focus();
  descriptionStatus("");
  updateSubmit();
}

let showMarkdownPreview;
function prepareDescription() {
  const editor = $("description");
  showMarkdownPreview = markdownControls(editor, $("markdown-preview"), request, t("emptyDescription"));
  const templateMenu = $("templates");
  const more = $("more-templates");
  for (const { name, text, icon } of codeupTemplates) {
    const insert = () => {
      templateMenu.open = more.open = false;
      appendDescription(text);
    };
    $("built-in-templates").append(button(name[language], insert));
    if (icon) {
      const shortcut = button("", insert, "template-card");
      const symbol = node("span", "template-icon", icon);
      symbol.setAttribute("aria-hidden", "true");
      const label = node("span", "", name[language]);
      label.append(node("small", "muted", t("recommended")));
      shortcut.append(symbol, label);
      more.before(shortcut);
    } else {
      $("more-template-options").append(button(name[language], insert));
    }
  }
  for (const [menu, options] of [[templateMenu, $("built-in-templates")], [more, $("more-template-options")]]) {
    const notes = button(t("commitNotesOption"), () => {
      menu.open = false;
      $("commit-notes").click();
    });
    notes.dataset.commitNotes = "";
    notes.disabled = $("commit-notes").disabled;
    options.append(notes);
    document.addEventListener("pointerdown", (event) => {
      if (menu.open && !menu.contains(event.target)) menu.open = false;
    });
    menu.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && menu.open) {
        menu.open = false;
        menu.querySelector("summary").focus();
      }
    });
  }
  const repository = $("repository-templates");
  let loadedTemplates = false;
  const loadTemplates = async () => {
    if (loadedTemplates || repository.hasAttribute("aria-busy")) return;
    repository.setAttribute("aria-busy", "true");
    repository.replaceChildren();
    try {
      const { reference, files } = await request("listTemplates");
      $("repository-section").hidden = !files.length;
      if (files.length) {
        repository.replaceChildren(...files.map((file) => {
          const name = file.path.split("/").at(-1);
          const option = button(name, async () => {
            templateMenu.open = false;
            descriptionStatus("");
            option.disabled = true;
            try {
              const { text } = await request("templateText", { path: file.path });
              appendDescription(text);
            } catch (error) {
              loadedTemplates = false;
              descriptionStatus(error.message, true);
            } finally {
              option.disabled = false;
            }
          });
          option.title = reference + " · " + file.path;
          option.append(node("small", "", file.path));
          return option;
        }));
      }
      loadedTemplates = true;
    } catch (error) {
      $("repository-section").hidden = false;
      repository.replaceChildren(node("p", "error", error.message), button(t("retry"), () => void loadTemplates()));
    } finally {
      repository.removeAttribute("aria-busy");
    }
  };
  templateMenu.addEventListener("toggle", () => {
    if (templateMenu.open) void loadTemplates();
  });
  $("commit-notes").addEventListener("click", async () => {
    const version = comparisonVersion;
    addingCommitNotes = true;
    updateSubmit();
    descriptionStatus("");
    try {
      const { text } = await request("commitNotes", pair());
      if (version !== comparisonVersion) return;
      if (text) appendDescription("## " + t("commits") + "\n\n" + text);
      else descriptionStatus(t("noCommitNotes"));
    } catch (error) {
      if (version === comparisonVersion) descriptionStatus(error.message, true);
    } finally {
      addingCommitNotes = false;
      updateSubmit();
    }
  });
}

function selectWorkItem(item) {
  workItems.set(item.id, item);
  renderChips("selected-work-items", workItems,
    (row) => [row.serialNumber, row.subject].filter(Boolean).join(" · "), () => $("work-item"));
}

function setFormDisabled(disabled) {
  $("fields").disabled = disabled;
  $("branches").inert = disabled;
  $("cancel").disabled = sending;
  $("back").disabled = sending;
  $("cancel").textContent = locked ? t("close") : t("cancel");
  updateSubmit();
}

function displayReceipt(result) {
  const created = Boolean(result.created);
  locked = created || Boolean(result.unconfirmed);
  $("submit").hidden = created;
  $("retry-labels").hidden = !result.labelError;
  $("open-created").hidden = !created || (!result.labelError && !result.wipUnconfirmed);
  if (created) {
    const lines = [t("created") + " !" + result.created];
    if (result.labelError) lines.push(t("labelFailure") + " · " + result.labelError);
    if (result.wipUnconfirmed) lines.push(t("wipUnconfirmed"));
    info(lines.join(" · "), lines.length > 1);
  } else {
    info(t("unconfirmed"), true);
  }
}

async function write(action, payload) {
  sending = true;
  setFormDisabled(true);
  $("retry-labels").disabled = true;
  $("open-created").disabled = true;
  $("creation").setAttribute("aria-busy", "true");
  try {
    let result = await request(action, payload);
    if (action === "submit" && result.labelsPending && !result.labelError) {
      locked = true;
      try {
        result = await request("attachLabels");
      } catch (error) {
        result = { ...result, labelError: error.message };
      }
    }
    displayReceipt(result);
  } catch (error) {
    const lostResponse = action === "submit" && error.message === t("timeout");
    if (lostResponse) locked = true;
    info(lostResponse ? t("unconfirmed") : error.message, true);
  } finally {
    $("creation").removeAttribute("aria-busy");
    const feedback = $("status").textContent;
    const isError = $("status").classList.contains("error");
    sending = false;
    setFormDisabled(locked);
    $("retry-labels").disabled = false;
    $("open-created").disabled = false;
    info(feedback, isError);
  }
}

function submit() {
  if ($("submit").disabled || !$("creation").reportValidity()) return;
  void write("submit", {
    draft: {
      ...pair(),
      title: $("title").value.trim(),
      description: $("description").value,
      reviewers: [...reviewers.keys()],
      wip: $("wip").checked,
      ai_review: $("ai-review").checked,
      labels: [...labels.keys()],
      work_items: [...workItems.keys()],
    },
  });
}

function preparePickers() {
  multiPicker("reviewers", reviewers, renderReviewers);
  multiPicker("labels", labels, () => renderChips("selected-labels", labels, row => row.name,
    () => $("label-picker").querySelector("button"), row => row.color));
  prepareResources(request, selectWorkItem, busy => {
    lookingUpWorkItem = busy;
    updateSubmit();
  });
}

async function start() {
  for (const id of ["back", "cancel"]) $(id).addEventListener("click", () => void openidea.tab.close());
  const scope = await initTab();
  document.title = t("heading");
  $("back").title = t("back");
  $("back").setAttribute("aria-label", t("back"));
  $("retry-check").addEventListener("click", () => void checkConflicts());
  for (const element of document.querySelectorAll("[data-text]")) element.textContent = t(element.dataset.text);
  $("title").placeholder = t("titleHint");
  $("description").placeholder = t("descriptionHint");
  $("work-item").placeholder = t("workItemHint");
  prepareDescription();
  $("repository").hidden = !scope.sample;
  $("repository").textContent = t("sample");
  $("branches").setAttribute("aria-label", t("branches"));
  document.querySelector(".tabs").setAttribute("aria-label", t("details"));
  function loadBranches(page, query) {
    if (page === 1 && query === "") {
      initialBranches ??= request("branches", { page, query }).catch((error) => {
        initialBranches = undefined;
        throw error;
      });
      return initialBranches;
    }
    return request("branches", { page, query });
  }

  const branchPickers = {};
  for (const side of ["source", "target"]) {
    renderHead(side);
    branchPickers[side] = picker($(side + "-picker"), side + "-label", t("chooseBranch"),
      t("branchSearch"), loadBranches, (row) => [row.name, row.defaultBranch ? t("defaultBranch") : ""],
      (row) => setBranch(side, row, branchPickers[side]));
  }
  fitReviewMenus = prepareReviewMenus([...document.querySelectorAll("#branches .picker-menu")], [$("files"), $("commit")]);
  void loadBranches(1, "").then(({ rows }) => {
    const defaultBranch = rows.find((row) => row.defaultBranch && row.name !== branches.source?.name);
    if (defaultBranch && !branches.target) setBranch("target", defaultBranch, branchPickers.target);
  }).catch(() => {});
  preparePickers();
  void loadRecentReviewers();
  $("retry-labels").addEventListener("click", () => void write("retryLabels"));
  $("open-created").addEventListener("click", () => void write("openCreated"));
  $("wip").addEventListener("change", () => setWip($("wip").checked));
  $("toggle-wip").onclick = () => {
    setWip(!$("wip").checked);
    $("title").focus();
  };
  const option = $("ai-option");
  setAiReview("chooseBoth");
  const reveal = () => option.classList.remove("dismissed");
  option.onpointerenter = reveal;
  option.addEventListener("focusin", reveal);
  option.onkeydown = event => {
    if (event.key === "Escape") {
      option.focus();
      option.classList.add("dismissed");
    }
  };
  $("ai-docs").onclick = async () => {
    try {
      await request("openAiReviewDocs");
    } catch (error) {
      info(error.message, true);
    }
  };

  tabs.forEach((name, index) => {
    $("tab-" + name).addEventListener("click", () => changeTab(name));
    $("tab-" + name).addEventListener("keydown", (event) => {
      const target = { ArrowRight: (index + 1) % tabs.length, ArrowLeft: (index + tabs.length - 1) % tabs.length,
        Home: 0, End: tabs.length - 1 }[event.key];
      if (target === undefined) return;
      event.preventDefault();
      changeTab(tabs[target], true);
    });
  });
  $("title").addEventListener("input", () => {
    titleEdited = true;
    updateSubmit();
  });
  $("description").addEventListener("input", () => {
    descriptionStatus("");
    updateSubmit();
  });
  $("creation").addEventListener("submit", event => event.preventDefault());
  $("submit").addEventListener("click", submit);
  updateSubmit();
}

void start().catch(() => info(t("broken"), true));
