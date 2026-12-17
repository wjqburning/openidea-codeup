"use strict";

const actionStrings = {
  myDrafts: ["My draft comments", "我的评论草稿"], saveDraft: ["Save draft", "保存草稿"],
  noDrafts: ["No draft comments", "暂无评论草稿"], includeDrafts: ["Publish selected drafts with this review", "随评审发布勾选的草稿"],
  richEdit: ["Saving replaces the original rich formatting with Markdown.", "保存后将使用 Markdown 替换原有富文本格式。"],
  editComment: ["Edit comment", "编辑评论"], deleteComment: ["Delete comment", "删除评论"],
  resolveThread: ["Resolve discussion", "解决讨论"], reopenThread: ["Reopen discussion", "重新打开讨论"],
  unlinkItem: ["Unlink work item", "解除工作项关联"], manageItem: ["Link or unlink work item", "关联或解除关联工作项"],
  editTitle: ["Edit title", "编辑标题"], editDescription: ["Edit description", "编辑描述"],
  addDescription: ["Add description", "点击添加"], generate: ["Generate in Codeup", "生成描述"],
  assistant: ["Yunxiao AI", "云效 AI 助手"], requestReview: ["Request review", "请求评审"],
  linkedItems: ["Work items", "关联工作项"], linkItem: ["Link work item", "关联工作项"],
  viewItems: ["View in Codeup", "在云效查看全部"], reviewOptions: ["Review options", "评审选项"],
  more: ["More actions", "更多操作"], mergeNow: ["Merge", "合并"], mergeTip: ["Merge requirements not met", "未达到合并要求"],
  closeRequest: ["Close merge request", "关闭合并请求"], reopen: ["Reopen merge request", "重新打开合并请求"],
  reviewComment: ["Review comment (optional)", "评审意见（选填）"], mergeMessage: ["Merge message (optional)", "合并提交信息（选填）"],
  keep: ["The source branch will be kept.", "合并后保留源分支。"], method: ["Merge method", "合并方式"],
  normal: ["Merge commit", "普通合并"], squash: ["Squash", "压缩合并"], rebase: ["Rebase", "变基合并"],
  fast: ["Fast-forward only", "仅快进合并"], latestOnly: ["Use the latest target and source versions.", "请切换到最新目标版本和源版本。"],
  download: ["Download merge request", "下载合并请求"], newBranch: ["Check out a new branch", "下载并检出到新分支"],
  detached: ["Check out the commit", "下载并检出到提交号"], pull: ["Pull into current branch", "下载并拉取到当前分支"],
  patch: ["Patch archive", "补丁（Patches）文件"], diff: ["Diff archive", "差异（Diff）文件"],
  local: ["Resolve in OpenIDEA", "在本地解决冲突"],
  fork: ["Local resolution requires both branches in the same repository.", "本地解决仅支持同一仓库内的分支。"],
  finish: ["Resolve conflicts in Git, then commit and push the source branch.", "请在 Git 中解决冲突，完成后提交并推送源分支。"],
  external: ["Continue on the Codeup overview page", "在云效概览页继续操作"],
  savedReload: ["Saved, but refresh failed. Refresh before continuing.", "已保存，但刷新失败。请刷新后继续。"],
  attach: ["Attach labels", "关联类标"], removeLabels: ["Remove in Codeup", "在云效移除类标"],
  knownItems: ["Links verified from this device", "本机已核对的关联"],
  noKnownItems: ["No links recorded on this device", "本机暂无关联记录"],
  moreLinks: ["Check more links", "核对更多关联"],
  membersChange: ["Update reviewers", "更新评审人"], clear: ["Remove all reviewers", "移除全部评审人"],
  noReview: ["Review unavailable for this account or state", "当前账号或状态无法进行此项评审"],
};

let savedNeedsRefresh = false;
const selectedMembers = new Map();
const newLabels = new Map();
const attachedLabels = new Map();
const pick = (action, args) => ask("picker", { picker: { action, ...args } });

function actionMenu(id) {
  const anchor = $(id);
  const menu = $(anchor.getAttribute("aria-controls"));
  const group = anchor.parentElement;
  window.addEventListener("blur", () => toggle(false));
  function toggle(open) {
    if (open === !menu.hidden) return;
    menu.hidden = !open;
    anchor.setAttribute("aria-expanded", String(open));
  }
  anchor.onclick = () => toggle(menu.hidden);
  menu.addEventListener("click", () => toggle(false));
  group.addEventListener("keydown", event => {
    if (event.key === "Escape") { toggle(false); anchor.focus(); }
    if (event.key === "ArrowDown" && event.target === anchor) {
      toggle(true);
      menu.querySelector("button:enabled:not([hidden])")?.focus();
    }
  });
  for (const event of ["pointerdown", "focusin"]) {
    document.addEventListener(event, e => { if (!group.contains(e.target)) toggle(false); });
  }
}

function setChoices(anchor, options, value, onChange) {
  const label = node("span", "picker-value");
  label.id = anchor.id + "-value";
  anchor.replaceChildren(label, iconNode("toolbar-expand"));
  anchor.classList.add("choice-trigger");
  anchor.setAttribute("aria-haspopup", "listbox");
  anchor.setAttribute("aria-expanded", "false");
  anchor.setAttribute("aria-describedby", label.id);

  function display(option) {
    anchor.value = option.value;
    label.textContent = option.label;
    anchor.title = option.title || option.label;
  }
  display(options.find(option => option.value === value));
  anchor.onclick = () => {
    if (anchor.getAttribute("aria-expanded") === "true") return;
    openChoices(anchor, options, option => {
      if (option.value === anchor.value) return;
      display(option);
      onChange?.();
    });
  };
  anchor.onkeydown = event => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    anchor.click();
  };
}

function openChoices(anchor, options, choose) {
  const menu = node("div", "picker-menu choice-menu");
  menu.id = anchor.id + "-options";
  menu.setAttribute("role", "listbox");
  menu.setAttribute("aria-label", anchor.getAttribute("aria-label"));
  const dialog = anchor.closest("dialog");
  const events = new AbortController();
  const { signal } = events;
  function close(restoreFocus) {
    events.abort();
    menu.remove();
    anchor.removeAttribute("aria-controls");
    anchor.setAttribute("aria-expanded", "false");
    if (restoreFocus) anchor.focus({ preventScroll: true });
  }
  for (const option of options) {
    const item = button("", () => {
      close(true);
      choose(option);
    });
    item.append(iconNode("check"), node("span", "choice-label", option.label));
    item.tabIndex = -1;
    item.setAttribute("role", "option");
    item.setAttribute("aria-selected", String(option.value === anchor.value));
    if (option.title) item.title = option.title;
    if (option.date) {
      const time = node("time", "muted", versionDate(option.date));
      time.dateTime = option.date;
      time.title = dateText(option.date);
      item.append(time);
    }
    menu.append(item);
  }
  anchor.setAttribute("aria-expanded", "true");
  anchor.setAttribute("aria-controls", menu.id);
  (dialog || document.body).append(menu);

  const pair = anchor.closest(".version-pair");
  const box = (pair || anchor).getBoundingClientRect();
  menu.style.width = (pair ? box.width : Math.max(box.width, menu.offsetWidth)) + "px";
  const below = innerHeight - box.bottom - 12;
  const above = box.top - 12;
  const up = anchor.closest("#comparison") || (below < menu.offsetHeight && above > below);
  menu.style.maxHeight = Math.max(0, up ? above : below) + "px";
  menu.style.left = Math.max(8, Math.min(box.left, innerWidth - menu.offsetWidth - 8)) + "px";
  if (up) menu.style.bottom = innerHeight - box.top + 4 + "px";
  else menu.style.top = box.bottom + 4 + "px";

  function focus(item) {
    item.focus({ preventScroll: true });
    item.scrollIntoView({ block: "nearest" });
  }
  focus(menu.querySelector('[aria-selected="true"]'));
  menu.onkeydown = event => {
    if (event.key === "Tab") return close(true);
    const item = event.target;
    switch (event.key) {
      case "ArrowDown": focus(item.nextElementSibling || menu.firstElementChild); break;
      case "ArrowUp": focus(item.previousElementSibling || menu.lastElementChild); break;
      case "Home": focus(menu.firstElementChild); break;
      case "End": focus(menu.lastElementChild); break;
      case "Escape": close(true); break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
  };
  const outside = event => {
    if (!menu.contains(event.target) && !anchor.contains(event.target)) close(false);
  };
  anchor.addEventListener("click", () => close(true), { signal });
  document.addEventListener("pointerdown", outside, { signal });
  document.addEventListener("focusin", outside, { signal });
  document.addEventListener("scroll", outside, { capture: true, signal });
  window.addEventListener("resize", () => close(false), { signal });
  window.addEventListener("blur", () => close(false), { signal });
  dialog?.addEventListener("close", () => close(false), { signal });
}

function operation(title, fields, action, change, done) {
  if (busy || savedNeedsRefresh) return;
  const dialog = $("operation");
  const submit = $("apply");
  const cancel = $("dismiss");
  const error = $("operation-error");
  const at = revision;
  $("operation-heading").textContent = title;
  $("operation-content").replaceChildren(...fields);
  error.textContent = "";
  submit.hidden = !change;
  submit.textContent = action;
  cancel.textContent = t(change ? "cancel" : "close");
  cancel.onclick = () => dialog.close();
  dialog.oncancel = e => { if (busy) e.preventDefault(); };
  dialog.querySelector("form").onsubmit = event => {
    event.preventDefault();
    if (!change || busy || at !== revision) return;
    const data = change();
    if (!data) return;
    void run(async () => {
      submit.disabled = cancel.disabled = true;
      $("operation-content").inert = true;
      error.textContent = "";
      try {
        const result = data.edit ? await ask("editComment", data) : await ask("change", { change: data });
        if (result.cancelled) return;
        if (!result.saved) throw new Error(t("timeout"));
        savedNeedsRefresh = true;
        dialog.close();
        done?.();
        try {
          await reloadPage();
        } catch (e) {
          throw new Error(t("savedReload") + " " + e.message);
        }
      } catch (e) {
        if (!dialog.open) throw e;
        error.textContent = e.message;
      } finally {
        submit.disabled = cancel.disabled = false;
        $("operation-content").inert = false;
      }
    });
  };
  dialog.showModal();
}

function textField(label, value = "", single = false) {
  const input = node(single ? "input" : "textarea");
  input.value = value;
  input.placeholder = label;
  input.setAttribute("aria-label", label);
  input.maxLength = single ? 256 : 10000;
  input.required = single;
  if (!single) input.rows = 5;
  return input;
}

function markdownField(input, emptyText) {
  const editor = node("div", "description-editor");
  const toolbar = node("div", "description-toolbar");
  toolbar.append(node("div", "description-controls"));
  const preview = node("div", "markdown-body");
  input.id = "operation-input";
  preview.id = "operation-preview";
  preview.tabIndex = 0;
  preview.hidden = true;
  editor.append(toolbar, input, preview);
  markdownControls(input, preview, ask, emptyText);
  return editor;
}

function contextLine() {
  return node("p", "muted", "#" + current.number + " · " + current.source + " → " + current.target);
}

function review(opinion) {
  const title = t(opinion === "PASS" ? "approve" : "reject");
  const input = textField(t("reviewComment"));
  const drafts = node("div", "review-drafts");
  operation(title, [contextLine(), markdownField(input, t("emptyComment")), drafts], title, () => ({
    kind: "review", opinion, comment: input.value,
    drafts: [...drafts.querySelectorAll("input:checked")].map(box => box.value),
  }));
  if (drafts.isConnected) void loadDrafts(drafts, true);
}

function changeComment(c, draft, action) {
  const editing = action === "editComment";
  const field = editing ? textField(t(action), c.content) : node("p", "plain", c.content);
  if (editing) {
    field.required = true;
    field.maxLength = 65535;
  }
  const fields = [contextLine()];
  if (editing && c.rich) fields.push(node("p", "muted", t("richEdit")));
  fields.push(editing ? markdownField(field, t("emptyComment")) : field);
  operation(t(action), fields, editing ? t("save") : t(action), () => {
    const edit = editing ? { operation: "edit", content: field.value }
      : action === "deleteComment" ? { operation: "delete" }
      : { operation: "resolve", resolved: action === "resolveThread" };
    return { key: c.key, draft, edit };
  });
}

function mergeRequest() {
  const method = node("button");
  method.id = "merge-method";
  method.type = "button";
  method.setAttribute("aria-label", t("method"));
  const options = [
    { value: "no-fast-forward", label: t("normal") },
    { value: "squash", label: t("squash") },
    { value: "rebase", label: t("rebase") },
  ];
  if (current.fastForward) options.push({ value: "ff-only", label: t("fast") });
  setChoices(method, options, options[0].value);
  const input = textField(t("mergeMessage"));
  operation(t("mergeNow"), [contextLine(), method, input, node("p", "muted", t("keep"))], t("mergeNow"),
    () => ({ kind: "merge", strategy: method.value, message: input.value }));
}

function editTitle(toggle) {
  const value = toggle ? (current.wip ? current.title.replace(wipPrefix, "") : "[WIP]" + current.title) : current.title;
  const title = t(toggle ? (current.wip ? "cancelWip" : "markWip") : "editTitle");
  const field = textField(title, value, true);
  operation(title, [field], t("save"), () => ({ kind: "title", title: field.value }));
}

async function editDescription() {
  if (busy || savedNeedsRefresh) return;
  const at = revision;
  try {
    const raw = await ask("description");
    if (revision !== at || $("operation").open) return;
    const field = textField(t("description"), raw || "");
    field.rows = 12;
    operation(t("editDescription"), [markdownField(field, t("noDescription"))], t("save"), () => ({ kind: "description", description: field.value }));
  } catch (e) { notice(e.message, true); }
}

function downloads() {
  const fields = [];
  const source = current.versions.find(p => p.id === current.right && p.source);
  if (source) {
    const ref = "origin refs/changes/" + current.number + "/" + source.version;
    for (const [name, cmd] of [
      ["newBranch", "git fetch " + ref + " && git checkout -b change-" + current.number + " FETCH_HEAD"],
      ["detached", "git fetch " + ref + " && git checkout FETCH_HEAD"],
      ["pull", "git pull " + ref],
    ]) fields.push(node("span", "", t(name)), node("pre", "command", cmd));
  }
  for (const file of ["patch", "diff"]) {
    const download = button(t(file), () => {
      $("operation").close();
      void run(() => ask("archive", { file }));
    }, "link");
    download.append(iconNode("external-link"));
    fields.push(download);
  }
  operation(t("download"), fields);
}

let resolvingLocally = false;

function conflictWarning(m) {
  const warning = node("span");
  const blocked = node("b", "error");
  blocked.append(iconNode("review-non-mergeable"), t("blocked"));
  warning.append(blocked, node("span", "", t("conflict")));
  if (m.active) {
    const local = button(t("local"), () => run(async () => {
      const result = await ask("resolveConflicts");
      if (result.opened) {
        resolvingLocally = true;
        local.title = t("finish");
        warning.querySelector("span").textContent = t("finish");
      }
    }), "link");
    local.id = "resolve-local";
    local.disabled = !m.latest || !m.sameRepo;
    local.title = !m.latest ? t("latestOnly") : !m.sameRepo ? t("fork") : t("local");
    warning.append(local);
  }
  return warning;
}

function actionVisibility(m, name) {
  const live = !sample && name !== "commit";
  if ($("resolve-local")) $("resolve-local").hidden = !live;
  $("edit-title").hidden = !(live && m.active);
  $("review-actions").hidden = $("merge-tip").hidden = !(live && m.active);
  $("more-actions").hidden = sample;
  $("download").hidden = !live;
  $("lifecycle").hidden = !live || (!m.active && m.state !== "CLOSED");
  $("lifecycle").textContent = t(m.state === "CLOSED" ? "reopen" : "closeRequest");
  $("wip").hidden = !live || !m.active;
  $("wip").textContent = t(m.wip ? "cancelWip" : "markWip");
}

function displayActions(m) {
  actionVisibility(m, page);
  $("approve").disabled = !m.canApprove;
  $("reject").disabled = !m.canReject;
  $("review-more").disabled = !m.canReject;
  $("review-actions").title = !m.latest ? t("latestOnly") : !m.canApprove ? t("noReview") : "";
  $("merge").disabled = !m.canMerge;
  $("merge-tip").title = !m.latest ? t("latestOnly") : m.canMerge ? "" :
    m.conflicts === "HAS_CONFLICT" ? t("conflict") : m.wip ? t("draftBlocked") :
    m.requirements === false ? t("mergeTip") : t("unavailable");
  const editable = !sample && m.active;
  $("edit-description").hidden = $("generate").hidden = !editable;
  $("edit-description").textContent = t(m.description.html || m.description.text ? "editDescription" : "addDescription");
  $("ai-section").hidden = $("add-item").hidden = $("label-picker").hidden = !editable;
  $("reviewer-picker").hidden = !editable || !m.reviewers.every(r => r.userId);
  $("ai").disabled = !m.latest || !!m.aiLimit;
  $("ai-reason").textContent = !m.latest ? t("latestOnly") : m.aiLimit || "";
  $("ai-tip").title = $("ai-reason").textContent || t("external");
  selectedMembers.clear();
  for (const r of m.reviewers) selectedMembers.set(r.userId, r);
  newLabels.clear();
}

function renderLabels() {
  const labels = $("labels");
  labels.replaceChildren();
  for (const label of attachedLabels.values()) {
    const chip = node("span", "chip");
    chip.title = [label.name, label.description].filter(Boolean).join(" · ");
    chip.append(labelDot(label.color), node("span", "ellipsis", label.name));
    labels.append(chip);
  }
  if (!attachedLabels.size) labels.append(node("span", "muted", t("noLabels")));
  $("remove-labels").hidden = !current.active || !attachedLabels.size;
}

let labelRequest = 0;
async function displayLabels() {
  const token = ++labelRequest;
  const labels = $("labels");
  $("remove-labels").hidden = true;
  const trigger = $("label-picker").querySelector(".add-choice");
  trigger.disabled = true;
  try {
    const list = await ask("attachedLabels");
    if (token !== labelRequest) return;
    attachedLabels.clear();
    for (const label of list) attachedLabels.set(label.id, label);
    renderLabels();
    trigger.disabled = false;
  } catch (error) {
    if (token === labelRequest) labels.replaceChildren(node("small", "error", error.message),
      button(t("retry"), displayLabels, "link"));
  }
}

function prepareActions() {
  openidea.tab.onChange(({ visible }) => {
    if (visible && resolvingLocally && !busy && !$("operation").open) void load();
  });
  actionMenu("review-more");
  actionMenu("more");
  $("approve").onclick = () => review("PASS");
  $("reject").onclick = () => review("NOT_PASS");
  $("merge").onclick = mergeRequest;
  $("lifecycle").onclick = () => {
    const kind = current.state === "CLOSED" ? "reopen" : "close";
    const label = $("lifecycle").textContent;
    operation(label, [contextLine(), node("strong", "", current.title)], label, () => ({ kind }));
  };
  $("wip").onclick = () => editTitle(true);
  $("edit-title").onclick = () => editTitle(false);
  $("edit-description").onclick = editDescription;
  $("download").onclick = downloads;
  for (const id of ["generate", "ai", "view-items", "remove-labels"]) {
    $(id).append(iconNode("external-link"));
    $(id).title = t("external");
    $(id).onclick = () => $("web").click();
  }
  multiPicker("reviewers", selectedMembers, () => {
    const ids = [...selectedMembers.keys()];
    const names = [...selectedMembers.values()].map(p => p.name);
    selectedMembers.clear();
    for (const member of current.reviewers) selectedMembers.set(member.userId, member);
    if (ids.length === current.reviewers.length && ids.every(id => selectedMembers.has(id))) return;
    operation(t("membersChange"), [node("p", "", names.join(" · ") || t("clear"))], t("save"), () => ({ kind: "reviewers", ids }));
  }, pick);
  multiPicker("labels", newLabels, () => {
    const additions = [...newLabels.values()].filter(label => !attachedLabels.has(label.id));
    newLabels.clear();
    if (!additions.length) return;
    operation(t("attach"), [node("p", "", additions.map(p => p.name).join(" · "))], t("confirm"),
      () => ({ kind: "labels", ids: additions.map(p => p.id) }));
  }, async (action, args) => {
    const label = await pick(action, args);
    if (action === "saveLabel" && attachedLabels.has(label.id)) {
      attachedLabels.set(label.id, label);
      renderLabels();
    }
    return label;
  }, attachedLabels);
  prepareItems();
}
