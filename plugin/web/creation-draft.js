"use strict";

const draftStrings = {
  expiredForm: ["This tab expired. Close it and reopen New MR from the same repository and branch to restore any saved draft.", "此标签页已失效。请关闭后回到原仓库和分支，再点「新建 MR」，恢复已保存的草稿。"],
  localSaved: ["Draft saved locally", "草稿已保存到本机"],
  localRestored: ["Restored local draft", "已恢复本地草稿"],
  localFailed: ["Local draft unavailable", "本地草稿读写失败"],
  missingBranch: ["Reselect the unavailable branch", "请重新选择不可用的分支"],
  discardLocal: ["Discard draft and close", "丢弃草稿并关闭"],
  confirmDiscard: ["Discard this local draft?", "丢弃本地草稿？"],
};

let autosave = false;
let saveTimer;
let saving;
let dirtyForm = false;
function editedForm() {
  if (!autosave || sending || locked) return;
  dirtyForm = true;
  clearTimeout(saveTimer);
  saveTimer = setTimeout(flushForm, 350);
}

function draftNotice(message, failed = false) {
  $("draft-state").textContent = message;
  $("draft-state").classList.toggle("error", failed);
}

function localForm() {
  const choices = rows => Array.from(rows, ([id, item]) => ({
    id, name: item.name ?? [item.serialNumber, item.subject].filter(Boolean).join(" · "), color: item.color,
  }));
  return { ...pair(), title: $("title").value, description: $("description").value,
    reviewers: choices(reviewers), labels: choices(labels), items: choices(workItems) };
}

function flushForm() {
  clearTimeout(saveTimer);
  // Visibility changes, closing and submitting must all wait for the same
  // writer, including any edits made while its previous save was pending.
  saving ??= saveChanges().finally(() => { saving = undefined; });
  return saving;
}

async function saveChanges() {
  while (dirtyForm && autosave && !locked) {
    dirtyForm = false;
    try {
      await request("saveForm", {form:localForm()});
    } catch (error) {
      dirtyForm = true;
      draftNotice(t("localFailed") + " · " + error.message, true);
      return false;
    }
    $("discard-local").hidden = false;
    if (!dirtyForm) draftNotice(t("localSaved"));
  }
  return !dirtyForm;
}

async function closeForm(discard) {
  if (sending) return;
  sending = true;
  setFormDisabled(true);
  clearTimeout(saveTimer);
  try {
    if (!locked && discard) {
      if (saving) await saving;
      await request("saveForm", {form:null});
      dirtyForm = false;
    } else if (!locked && !await flushForm()) return;
    await openidea.tab.close();
  } catch (error) {
    draftNotice(error.message, true);
  } finally {
    sending = false;
    setFormDisabled(locked);
  }
}

function renderLocalLabels() {
  renderChips("selected-labels", labels, (row, remove) => mrChip(row.name, remove, row),
    () => $("label-picker").querySelector("button"));
}

async function restoreForm(source) {
  if (sample) return false;
  let data;
  const retry = $("retry-draft");
  for (;;) {
    try {
      data = await request("localForm");
      break;
    } catch (e) {
      draftNotice(t("localFailed") + " · " + e.message, true);
      retry.hidden = false;
      await new Promise(resolve => retry.addEventListener("click", resolve, {once:true}));
      retry.hidden = true;
      draftNotice("");
    }
  }
  if (data?.expired) {
    locked = true;
    setFormDisabled(true);
    info(t("expiredForm"), true);
    return;
  }
  if (data) {
    $("discard-local").hidden = false;
    titleEdited = true;
    $("title").value = data.title;
    $("description").value = data.description;
    for (const row of data.reviewers) reviewers.set(row.id, {userId:row.id, name:row.name});
    renderReviewers();
    for (const row of data.labels) labels.set(row.id, row);
    renderLocalLabels();
    for (const item of data.items) workItems.set(item.id, {id:item.id, subject:item.name});
    renderWorkItems();
    const missing = [];
    for (const side of ["source", "target"]) {
      const name = data[side];
      if (!name) continue;
      try {
        const branch = side === "source" && source?.name === name ? source :
          (await loadBranches(1, name)).rows.find(row => row.name === name);
        if (!branch) { missing.push(name); continue; }
        await request("selectBranch", { name, sha: branch.commit?.id });
        setBranch(side, branch);
      } catch (e) { missing.push(name + " · " + e.message); }
    }
    const notices = [t("localRestored")];
    if (missing.length) notices.push(t("missingBranch") + " · " + missing.join(", "));
    if (data.unconfirmed) notices.push(t("unconfirmed"));
    draftNotice(notices.join(" · "), !!missing.length || data.unconfirmed);
  }
  autosave = true;
  const saveHidden = () => { if (!sending) void flushForm(); };
  document.addEventListener("visibilitychange", () => { if (document.hidden) saveHidden(); });
  window.addEventListener("pagehide", saveHidden);
  openidea.tab.onChange(({visible}) => { if (!visible) saveHidden(); });
  return !!data;
}
