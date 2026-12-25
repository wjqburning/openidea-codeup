"use strict";

const readingStrings = {
  searchFiles: ["Find file or folder", "搜索文件或目录"],
  filterFiles: ["Filter files", "筛选文件"],
  anyFile: ["All files", "全部文件"], unread: ["Unread", "未读"], read: ["Read", "已读"],
  addedFiles: ["Added", "新增"], modifiedFiles: ["Modified", "修改"],
  renamedFiles: ["Renamed", "重命名"], deletedFiles: ["Deleted", "删除"],
  pendingFiles: ["Unresolved", "待解决"], noMatch: ["No matching files", "没有匹配的文件"],
  checkpoint: ["Remember this review version", "记为上次评审版本"],
  reviewUpdate: ["Changes since your last review", "自上次评审以来的改动"],
  sinceReview: ["Since review", "自上次评审"],
  markNext: ["Mark read and next", "已读并查看下一个"],
  markRead: ["Mark as read", "标为已读"], markUnread: ["Mark as unread", "标为未读"],
  copyPath: ["Copy path", "复制路径"],
  fileBefore: ["Previous file", "上一个文件"], fileAfter: ["Next file", "下一个文件"],
  editorLine: ["Open in editor", "在编辑器中打开"],
  jumpLine: ["Go to line in Diff", "定位到差异行"],
  moreText: ["Show more", "展开更多"], lessText: ["Collapse", "收起"],
  moreActivity: ["Show more activity", "加载更多动态"],
  onlyOriginal: ["Originally on this version", "原始评论版本"],
  readFailed: ["Unable to load discussion filter", "无法加载讨论筛选"],
};

const fileFilters = ["anyFile", "unread", "read", "pendingFiles", "addedFiles", "modifiedFiles", "renamedFiles", "deletedFiles"];
let restoreLayout, saveLayout;
let selectedFile;
let fileNavigation = {};
let readKeys = new Set();
const pendingMarks = new Map();
let baseline;
function saveReading(update) {
  return ask("saveReading", {update});
}
function copyReference(field, key) {
  return run(async () => {
    await ask("copyReference", {field,key});
    showCopied();
  });
}

function filterTree() {
  const tree = current?.tree;
  fileNavigation = {};
  if (!tree) return;
  const search = $("file-search").value.trim().toLowerCase();
  const filter = $("file-filter").value;
  const pending = new Set(discussions.filter(c => c.resolved === false && c.fileKey).map(c => c.fileKey));
  const root = $("paths");
  const shown = new Set();
  const folders = new Set();
  let position = 0;
  for (const entry of tree.files) {
    const file = entry.file;
    if (!file) continue;
    position++;
    if (entry.key === selectedFile) fileNavigation.position = position;
    if (!file.path.toLowerCase().includes(search)) continue;
    const match = filter === "anyFile" || (filter === "unread" && !readKeys.has(entry.key)) ||
      (filter === "read" && readKeys.has(entry.key)) || (filter === "pendingFiles" && pending.has(entry.key)) ||
      filter === file.status + "Files";
    if (!match) continue;
    shown.add(entry.key);
    folders.add(entry.parent);
  }
  // A read toggle can remove the selection from the filter. Keep its original
  // place in tree order, while a fresh search should start at its first hit.
  const anchored = shown.has(selectedFile) || (["unread","read"].includes(filter) &&
    tree.files.some(e => e.key === selectedFile && e.file?.path.toLowerCase().includes(search)));
  let after = !anchored;
  for (const entry of tree.files) {
    if (entry.key === selectedFile) after = true;
    else if (shown.has(entry.key)) {
      if (after) { fileNavigation.next = entry.key; break; }
      fileNavigation.previous = entry.key;
    }
  }
  for (let i=tree.files.length-1;i>=0;i--) {
    const entry = tree.files[i];
    if (!entry.file && folders.has(entry.key)) folders.add(entry.parent);
  }
  for (const row of root.querySelectorAll(".file-entry")) {
    const key = row.dataset.key;
    row.hidden = !shown.has(key);
    row.classList.toggle("selected", key === selectedFile);
    row.classList.toggle("has-thread", pending.has(key));
    const check = row.querySelector("input");
    check.checked = readKeys.has(key);
    check.disabled = pendingMarks.get(key) === tree;
    check.title = t(check.checked ? "markUnread" : "markRead");
    check.setAttribute("aria-label", check.title + " · " + row.querySelector(".path").title);
  }
  for (const folder of root.querySelectorAll("details")) {
    folder.hidden = !folders.has(folder.dataset.key);
    if (search || filter !== "anyFile") {
      if (!folder.hasAttribute("data-expanded")) folder.dataset.expanded = String(folder.open);
      if (!folder.hidden) folder.open = true;
    } else if (folder.hasAttribute("data-expanded")) {
      folder.open = folder.dataset.expanded === "true";
      delete folder.dataset.expanded;
    }
  }
  $("file-empty").hidden = !tree.count || !!shown.size;
  $("file-empty").textContent = filter === "pendingFiles" && !$("discussion").hasAttribute("aria-busy") && $("discussion").childElementCount
    ? t("readFailed") : t("noMatch");
  updateProgress();
}

function updateProgress() {
  const count = current.tree?.count || 0;
  $("read-progress").textContent = t("read") + " " + readKeys.size + "/" + count;
  $("checkpoint").hidden = !current.latest || baseline === current.right;
  const previous = current.versions.find(p => p.source && p.id === baseline);
  const latest = current.versions.filter(p=>p.source).sort((a,b)=>b.version-a.version)[0];
  const since = $("since-review");
  since.hidden = !previous || !latest || previous.version >= latest.version;
  const update = $("review-update");
  update.hidden = since.hidden || (current.left === previous.id && current.right === latest.id);
  if (!since.hidden) {
    since.title = previous.label + " → " + latest.label;
    update.textContent = t("reviewUpdate") + " · " + since.title;
    update.onclick = since.onclick = () => compare(previous.id, latest.id, "overview");
  }
  const { position, next } = fileNavigation;
  const progress = $("read-progress").textContent;
  $("file-position").textContent = (position ? position + "/" + count + " · " : "") + progress;
  $("file-before").disabled = !fileNavigation.previous;
  $("file-after").disabled = !next;
  const saving = pendingMarks.get(selectedFile) === current.tree;
  $("mark-selected").disabled = !position || saving;
  $("mark-next").disabled = !next || !position || saving || readKeys.has(selectedFile);
  $("mark-selected").textContent = t(readKeys.has(selectedFile) ? "markUnread" : "markRead");
}

async function markFile(key, read) {
  const tree = current.tree;
  if (!tree || pendingMarks.get(key) === tree) return;
  pendingMarks.set(key, tree);
  updateProgress();
  try {
    await saveReading({kind:"mark",key,read});
    if (tree !== current.tree) return;
    if (read) readKeys.add(key); else readKeys.delete(key);
    tree.read = [...readKeys];
    return true;
  } catch (e) {
    if (current.tree === tree) notice(e.message, true);
  } finally {
    if (pendingMarks.get(key) === tree) pendingMarks.delete(key);
    if (current.tree === tree) filterTree();
  }
}

function fileStep(delta) {
  const key = delta < 0 ? fileNavigation.previous : fileNavigation.next;
  if (key && !busy) navigate("files", {rowKey:key});
}

function decorateFile(entry, row) {
  const box = node("div","file-entry");
  box.dataset.key = entry.key;
  const check = node("input");
  check.type = "checkbox";
  check.onchange = () => {
    check.disabled = true;
    void markFile(entry.key, check.checked);
  };
  box.append(row);
  if (!sample) box.append(iconButton(t("copyPath"),"copy",()=>copyReference("path",entry.key)));
  const mark = node("span","checkbox");
  mark.append(check);
  box.append(mark);
  return box;
}

function prepareReading(layout) {
  restoreLayout(layout);
  const filter = fileFilters.includes(layout?.filter) ? layout.filter : "anyFile";
  setChoices($("file-filter"), fileFilters.map(value=>({value,label:t(value)})), filter, () => {
    filterTree();
    saveLayout();
  });
  $("file-search").oninput = filterTree;
  $("checkpoint").onclick = () => run(async () => {
    await saveReading({kind:"checkpoint"});
    baseline = current.right;
    updateProgress();
  });
  $("file-before").onclick = () => fileStep(-1);
  $("file-after").onclick = () => fileStep(1);
  $("mark-next").onclick = async () => {
    if (busy || savedNeedsRefresh) return;
    const key = selectedFile;
    const at = revision;
    const next = fileNavigation.next;
    if (await markFile(key, true) && at === revision && page === "files" &&
        selectedFile === key && next === fileNavigation.next) fileStep(1);
  };
  $("mark-selected").onclick = () => { if (selectedFile) void markFile(selectedFile,!readKeys.has(selectedFile)); };
  for (const field of ["link","source","target"]) $("copy-" + field).onclick = () => copyReference(field);
  document.addEventListener("keydown", e => {
    if (e.defaultPrevented || e.isComposing || e.repeat || !current || busy || document.querySelector("dialog[open],.picker-menu:not([hidden])")) return;
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && e.target === $("content") && !$("publish").hidden) {
      e.preventDefault();
      $("publish").querySelector(".primary").click();
      return;
    }
    if (e.target.closest("input,textarea,select,[contenteditable=true]") || e.ctrlKey || e.metaKey || !e.altKey) return;
    if (!["ArrowDown","ArrowUp"].includes(e.key)) return;
    const backward = e.key === "ArrowUp";
    if (e.shiftKey) {
      const step = $(backward ? "previous" : "next");
      if (step.disabled) return;
      step.click();
    } else if (["overview","files"].includes(page)) fileStep(backward ? -1 : 1);
    else return;
    e.preventDefault();
  });
}

function foldMarkdown(body, expanded = false) {
  body.classList.toggle("folded", !expanded);
  const toggle = button(t(expanded ? "lessText" : "moreText"), () => {
    const folded = body.classList.toggle("folded");
    toggle.textContent = t(folded ? "moreText" : "lessText");
    toggle.setAttribute("aria-expanded", String(!folded));
    if (folded) body.scrollIntoView({block:"nearest"});
  }, "link fold-button");
  toggle.setAttribute("aria-expanded", String(expanded));
  body.after(toggle);
}
