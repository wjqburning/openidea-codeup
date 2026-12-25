"use strict";

const strings = {
  ...draftStrings, ...pickerStrings, ...mrStrings, ...branchStrings,
  heading: ["New merge request", "新建合并请求"],
  conflicts: ["Merge conflicts detected. You can still create the merge request.", "代码存在冲突，仍可创建合并请求。"],
  unchecked: ["Conflicts not checked", "未检测冲突"],
  duplicate: ["Open merge request already exists", "已有进行中的合并请求"],
  openExisting: ["Open existing MR", "打开已有 MR"],
  incomplete: ["Only part of the open list was checked.", "仅检查了部分进行中的合并请求。"],
  checkFailed: ["Could not check for duplicate requests.", "未能检查重复合并请求。"],
  missingTip: ["Select branches with full commit IDs.", "请选择包含完整提交 ID 的分支。"],
  back: ["Close new merge request", "关闭新建合并请求"],
  source: ["Source branch", "来源"],
  target: ["Target branch", "目标"],
  branches: ["Branches", "分支"],
  chooseBranch: ["Choose a branch", "选择分支"],
  noHead: ["No commit details", "无提交信息"],
  title: ["Title", "标题"],
  titleHint: ["Summarize the change", "简要概括本次改动"],
  descriptionHint: ["Summarize the change and how you tested it. Markdown is supported.", "直接输入描述或选择描述模板，支持 Markdown"],
  wip: ["Mark as work in progress (WIP)", "标记为开发中（WIP）"],
  viewDocs: ["View documentation", "查看文档"],
  noComparison: ["Could not check AI review limits. Retry the comparison on the Commits or Files tab.", "无法检查 AI 评审限制，请在提交列表或文件改动中重试。"],
  runAiReview: ["Run AI review after creation", "新建后立即执行 AI 评审"],
  aiReviewHint: ["Requires Yunxiao AI review to be enabled for your organization.", "需在云效组织开通 AI 评审，使用时可能消耗 AI 积分。"],
  moreTemplates: ["More templates", "更多模板"],
  builtInTemplate: ["Built-in template", "内置模板"],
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
  chooseBoth: ["Choose a source and target branch to preview the changes.", "选择源分支和目标分支后查看变更。"],
  sameBranch: ["Source and target must be different.", "源分支和目标分支必须不同。"],
  none: ["No changes in this comparison.", "这两个分支之间没有改动。"],
  created: ["Created merge request", "已创建合并请求"],
  unconfirmed: ["Creation could not be confirmed. Check Created by me before trying again.", "未能确认是否已创建。请先检查「我发起的」，再决定是否重试。"],
  broken: ["Could not open this form. Close the tab and reopen it from Codeup.", "表单加载失败。请关闭标签页，再从 Codeup 打开。"],
};

const branches = { source: null, target: null };
const reviewers = new Map();
let recentReviewers = [];
const labels = new Map();
const workItems = new Map();
let lookingUpWorkItem = false;
let selectingBranch = false;
let insertingDescription = false;
const loaded = new Set();
let active = "info";
let comparisonVersion = 0;
let conflictTimer;
let comparisonCommits;
let commitScroll = 0;
let sending = false;
let locked = false;
let titleEdited = false;

function info(text, error = false) {
  $("status").textContent = text;
  $("status").classList.toggle("error", error);
}

function setWip(enabled) {
  const title = $("title");
  title.value = (enabled ? "[WIP]" : "") + title.value.trimStart().replace(wipPrefix, "");
  updateSubmit();
  editedForm();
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
  const tooLong = validateMrText($("title"), "title");
  const longDescription = validateMrText($("description"), "description");
  const same = branches.source && branches.target && branches.source.name === branches.target.name;
  $("source-picker").disabled = $("target-picker").disabled = selectingBranch;
  $("submit").disabled = sample || sending || locked || selectingBranch || insertingDescription || lookingUpWorkItem ||
    !branches.source || !branches.target || same || !title.replace(wipPrefix, "") || tooLong || longDescription ||
    ($("ai-review").checked && $("ai-review").disabled);
  for (const option of document.querySelectorAll("[data-commit-notes]")) {
    option.disabled = insertingDescription || selectingBranch || !branches.source || !branches.target || same;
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
  $("retry-check").disabled = true;
  $("branches").setAttribute("aria-busy", "true");
  try {
    const result = await request("checkConflicts", { ...pair(), sourceSha, targetSha });
    if (version === comparisonVersion) showCheck(result.conflicts ? "conflicts" : "");
  } catch (error) {
    if (version === comparisonVersion) showCheck("unchecked", error.message);
  } finally {
    if (version === comparisonVersion) {
      $("retry-check").disabled = false;
      $("branches").removeAttribute("aria-busy");
    }
  }
}

let duplicateTimer;
async function checkDuplicate(version) {
  const refs = pair();
  const banner = $("duplicate");
  const current = () => version === comparisonVersion && !locked;
  try {
    const { existing, partial } = await request("checkDuplicate", refs);
    if (!current()) return;
    if (existing) {
      const open = button(t("openExisting"), async () => {
        open.disabled = true;
        try {
          if (await flushForm() && current()) await request("openExisting", { ...refs, number: existing.number });
        } catch (error) {
          if (current()) info(error.message, true);
        } finally { open.disabled = false; }
      }, "text-action");
      const label = node("span", "ellipsis", t("duplicate") + " !" + existing.number + " · " + existing.title);
      label.title = label.textContent;
      banner.replaceChildren(label, open);
    } else if (partial) banner.replaceChildren(t("incomplete"));
    else { banner.hidden = true; return; }
  } catch (error) {
    if (!current()) return;
    const retry = button(t("retry"), () => {
      retry.disabled = true;
      void checkDuplicate(version);
    }, "text-action");
    retry.title = error.message;
    banner.replaceChildren(t("checkFailed"), retry);
  }
  banner.hidden = false;
}

function setBranch(side, branch) {
  branches[side] = branch;
  descriptionStatus("");
  const value = $(side + "-value");
  value.textContent = value.title = branch.name;
  if (side === "source" && !titleEdited) {
    const title = branch.commit?.title || "";
    $("title").value = $("wip").checked && !wipPrefix.test(title) ? "[WIP]" + title : title;
  }
  renderHead(side);
  const canCompare = branches.source && branches.target && branches.source.name !== branches.target.name;
  setAiReview(canCompare ? "loading" : "chooseBoth");
  comparisonVersion++;
  clearTimeout(duplicateTimer);
  $("duplicate").hidden = true;
  $("duplicate").replaceChildren();
  if (canCompare && !sample) duplicateTimer = setTimeout(checkDuplicate, 350, comparisonVersion);
  if (active !== "commit" && document.querySelector(".native-review[data-revision]")) void openidea.tab.review(null).catch(e => info(e.message, true));
  clearTimeout(conflictTimer);
  $("retry-check").disabled = false;
  $("branches").removeAttribute("aria-busy");
  showCheck("");
  if (!sample && canCompare) {
    conflictTimer = setTimeout(checkConflicts, 250);
  }
  if (active === "commit") changeTab("commits");
  loaded.clear();
  comparisonCommits = undefined;
  commitScroll = 0;
  for (const list of ["commits", "files"]) {
    setCount($("tab-" + list).querySelector(".count"), null);
    $(list).removeAttribute("aria-busy");
    $(list).replaceChildren();
  }
  if (active !== "info") void renderComparison(active);
  else if (canCompare) {
    // Populate both counts from the same comparison used by the two tabs.
    void renderComparison("commits");
  }
}

async function mountComparison(slot, revision) {
  slot.dataset.revision = revision;
  if (slot.isConnected && !slot.closest("[hidden]")) await openidea.tab.review(slot, revision);
}

function changeTab(next) {
  if (active === "commits") commitScroll = document.querySelector(".scroll").scrollTop;
  if (active === "commit") {
    if ($("commit").querySelector(".native-review[data-revision]")) void openidea.tab.review(null).catch(e => info(e.message, true));
    $("commit").replaceChildren();
  }
  active = next;
  selectTab(next === "commit" ? "commits" : next);
  $("tab-commits").setAttribute("aria-controls", next === "commit" ? "commit" : "commits");
  for (const panel of document.querySelectorAll(".details > [role=tabpanel]")) {
    panel.hidden = panel.id !== next;
  }
  if (next === "files") {
    const slot = $("files").querySelector(".native-review[data-revision]");
    if (slot) void mountComparison(slot, Number(slot.dataset.revision)).catch(e => info(e.message, true));
  }
  if (next === "commits" && comparisonCommits) document.querySelector(".scroll").scrollTop = commitScroll;
  if (next !== "info" && next !== "commit" && !loaded.has(next)) void renderComparison(next);
}

async function previewCommit(refs, commit) {
  const panel = $("commit");
  const nav = node("div", "commit-nav");
  const slot = node("div", "review-pane native-review");
  const back = commitBackButton(changeTab);
  nav.append(back, node("code", "", commit.id.slice(0, 8)));
  const web = button(t("web"), async () => {
    try {
      await request("openCommit", { ...refs, sha: commit.id });
    } catch (error) {
      if (nav.isConnected) info(error.message, true);
    }
  }, "text-action");
  web.append(iconNode("external-link"));
  nav.append(web);
  changeTab("commit");
  panel.replaceChildren(nav, slot);
  slot.setAttribute("aria-busy", "true");
  back.focus();
  try {
    const result = await request("previewCommit", { ...refs, sha: commit.id });
    if (!nav.isConnected) return;
    await mountComparison(slot, result.revision);
  } catch (error) {
    if (!nav.isConnected) return;
    slot.replaceWith(node("p", "message error", error.message));
  } finally {
    slot.removeAttribute("aria-busy");
  }
}

// Commit notes and both tabs share one comparison. Only the first request
// needs to fetch it, even if several consumers start while it is loading.
let comparisonRequest;
async function requestComparison(version, action, payload) {
  while (comparisonRequest?.version === version) await comparisonRequest.pending;
  if (version !== comparisonVersion) return;
  const pending = request(action, payload);
  comparisonRequest = { version, pending };
  try {
    return await pending;
  } finally {
    if (comparisonRequest?.pending === pending) comparisonRequest = undefined;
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
  const slot = list === "files" ? node("div", "review-pane native-review") : null;
  if (slot) panel.append(slot);
  const owner = slot || feedback;
  owner.setAttribute("aria-busy", "true");
  try {
    const result = await requestComparison(version, "compare", { ...refs, list, offset });
    if (version !== comparisonVersion || !owner.isConnected) return;
    if (!offset) setAiReview(result.aiReviewLimit ? "limited" : "ready", result.aiReviewLimit);
    for (const name of ["commits", "files"]) {
      setCount($("tab-" + name).querySelector(".count"), result[name]);
    }
    if (slot) {
      if (result.files) {
        await mountComparison(slot, result.revision);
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

function renderChips(container, items, render, focus, onRemove) {
  editedForm();
  $(container).replaceChildren(...[...items.entries()].map(([id, item]) => render(item, () => {
    items.delete(id);
    renderChips(container, items, render, focus, onRemove);
    onRemove?.();
    focus().focus();
  })));
}

function renderReviewers() {
  renderChips("selected-reviewers", reviewers, (row, remove) => mrChip(row.name, remove),
    () => $("reviewer-picker").querySelector(".add-choice"), renderRecentReviewers);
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
      $("reviewer-picker").querySelector(".add-choice").focus();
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
  if ([...description.value + tail + text].length > mrLimits.description) {
    descriptionStatus(t("descriptionLength"), true);
    return;
  }
  showMarkdownPreview(false);
  description.setRangeText(tail + text, description.value.length, description.value.length, "end");
  editedForm();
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
  for (const { name, text, icon } of builtInTemplates) {
    const insert = () => {
      templateMenu.open = more.open = false;
      appendDescription(text);
    };
    $("built-in-templates").append(button(name[language], insert));
    if (icon) {
      const shortcut = button("", insert, "template-card");
      const symbol = node("span", "template-icon");
      symbol.append(iconNode(icon));
      symbol.setAttribute("aria-hidden", "true");
      const label = node("span", "", name[language]);
      label.append(node("small", "muted", t("builtInTemplate")));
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
    bindMenu(menu.querySelector("summary"), menu.querySelector(".picker-menu"));
  }
  const repository = $("repository-templates");
  let loadedTemplates = false;
  // Don't submit a partial description while the requested text is in flight.
  async function insertDescription(file) {
    if (sending || locked || insertingDescription) return;
    const version = comparisonVersion;
    insertingDescription = true;
    repository.inert = true;
    updateSubmit();
    descriptionStatus("");
    try {
      if (file) {
        const { text } = await request("templateText", { path: file.path });
        appendDescription(text);
      } else {
        const result = await requestComparison(version, "commitNotes", pair());
        if (version !== comparisonVersion) return;
        const { text } = result;
        if (text) appendDescription("## " + t("commits") + "\n\n" + text);
        else descriptionStatus(t("noCommitNotes"));
      }
    } catch (error) {
      if (file) loadedTemplates = false;
      if (file || version === comparisonVersion) descriptionStatus(error.message, true);
    } finally {
      insertingDescription = false;
      repository.inert = repository.hasAttribute("aria-busy");
      updateSubmit();
    }
  }
  const loadTemplates = async () => {
    if (loadedTemplates || repository.hasAttribute("aria-busy")) return;
    repository.setAttribute("aria-busy", "true");
    repository.inert = true;
    try {
      const { reference, files } = await request("listTemplates");
      $("repository-section").hidden = !files.length;
      if (files.length) {
        repository.replaceChildren(...files.map((file) => {
          const name = file.path.split("/").at(-1);
          const option = button(name, () => {
            templateMenu.open = false;
            void insertDescription(file);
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
      repository.inert = insertingDescription;
      repository.removeAttribute("aria-busy");
    }
  };
  templateMenu.addEventListener("toggle", () => {
    if (templateMenu.open) void loadTemplates();
  });
  $("commit-notes").onclick = () => insertDescription();
}

function selectWorkItem(item) {
  workItems.set(item.id, item);
  renderWorkItems();
}

function renderWorkItems() {
  renderChips("selected-work-items", workItems,
    (row, remove) => mrChip([row.serialNumber, row.subject].filter(Boolean).join(" · "), remove), () => $("work-item"));
}

function setFormDisabled(disabled) {
  $("fields").disabled = disabled;
  $("branches").inert = disabled;
  $("discard-local").disabled = sending || locked;
  $("cancel").disabled = sending;
  $("back").disabled = sending;
  $("cancel").textContent = locked ? t("close") : t("cancel");
  updateSubmit();
}

function displayReceipt(result) {
  const created = Boolean(result.created);
  locked = created || Boolean(result.unconfirmed);
  if (locked) { $("discard-local").hidden = true; draftNotice(""); }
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
  if (sending) return;
  sending = true;
  setFormDisabled(true);
  $("retry-labels").disabled = true;
  $("open-created").disabled = true;
  $("creation").setAttribute("aria-busy", "true");
  try {
    if (action === "submit" && !await flushForm()) return;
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

// Opening the menu during initialization can share the default-branch request.
let firstBranchPage;
function loadBranches(page, query) {
  if (page !== 1 || query) return request("branches", { page, query });
  return firstBranchPage ??= request("branches", { page, query }).finally(() => {
    firstBranchPage = undefined;
  });
}

async function selectBranch(side, branch) {
  if (selectingBranch || sending || locked) return;
  const current = branches[side];
  if (current?.name === branch.name && current.commit?.id === branch.commit?.id) return;
  const trigger = $(side + "-picker");
  selectingBranch = true;
  updateSubmit();
  try {
    await request("selectBranch", { name: branch.name, sha: branch.commit?.id });
    selectingBranch = false;
    setBranch(side, branch);
    editedForm();
  } catch (error) {
    selectingBranch = false;
    updateSubmit();
    info(error.message, true);
  }
  if (document.activeElement === document.body) trigger.focus({ preventScroll: true });
}

function preparePickers() {
  editMembers("reviewer-menu", t("membersChange"), $("reviewer-picker"), () => [...reviewers.values()], request, (selected, close) => {
    reviewers.clear();
    for (const [userId, person] of selected) {
      reviewers.set(userId, { userId, name: person.name, username: person.detail });
    }
    close();
    renderReviewers();
  });
  reviewerPicker(request, () => reviewers.keys(), (members, close) => {
    for (const member of members) reviewers.set(member.userId, member);
    close();
    renderReviewers();
  });
  labelPicker(labels, renderLocalLabels);
  prepareResources(request, selectWorkItem, busy => {
    lookingUpWorkItem = busy;
    updateSubmit();
  });
}

async function start() {
  for (const id of ["back", "cancel"]) $(id).addEventListener("click", () => void closeForm(false));
  const dialog = $("discard-confirm");
  $("discard-local").onclick = () => {
    dialog.returnValue = "";
    dialog.showModal();
  };
  dialog.onclose = () => { if (dialog.returnValue === "discard") void closeForm(true); };
  const { source, currentBranch, repository } = await initTab();
  document.title = t("heading");
  $("back").title = t("back");
  $("back").setAttribute("aria-label", t("back"));
  $("retry-check").addEventListener("click", () => void checkConflicts());
  for (const element of document.querySelectorAll("[data-text]")) element.textContent = t(element.dataset.text);
  if (repository) document.querySelector("h1").textContent += " · " + repository;
  $("title").placeholder = t("titleHint");
  $("description").placeholder = t("descriptionHint");
  prepareDescription();
  $("branches").setAttribute("aria-label", t("branches"));
  bindTabs(changeTab);
  for (const side of ["source", "target"]) {
    renderHead(side);
    branchPicker(side, {
      current: () => branches[side],
      load: loadBranches,
      select: branch => selectBranch(side, branch),
    });
  }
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
  $("fields").inert = true;
  const restored = await restoreForm(source);
  $("fields").inert = false;
  if (!restored) {
    if (source) setBranch("source", source);
    void loadBranches(1, "").then(async ({ rows }) => {
      const suggested = !source && currentBranch && !branches.source ? currentBranch : null;
      const defaultBranch = rows.find(row => row.defaultBranch && row.name !== (branches.source?.name ?? suggested));
      if (defaultBranch && !branches.target) setBranch("target", defaultBranch);
      if (suggested) {
        const match = rows.find(row => row.name === suggested) ||
          (await loadBranches(1, suggested)).rows.find(row => row.name === suggested);
        if (match && !branches.source && !selectingBranch && !locked) setBranch("source", match);
      }
    }).catch(error => info(error.message, true));
  }
  for (const id of ["title","description"]) $(id).addEventListener("input",editedForm);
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
