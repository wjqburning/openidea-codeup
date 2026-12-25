"use strict";

const activityStrings = {
  requestActivity: ["Request and review actions", "操作记录"],
  compactActivity: ["Key activity", "精简动态"],
  outdatedComment: ["Outdated", "已过期"], unlocated: ["No current location", "无法定位到当前版本"],
  onlyFile: ["Current file", "当前文件"], onlyVersion: ["Current version", "当前版本"],
  fileHelp: ["No matching comments. Select a file in Files to filter discussions.", "暂无匹配的评论，可在文件改动中选择文件后再查看。"],
  reverted: ["Reverted", "已回滚"], notReverted: ["Not reverted", "尚未回滚"],
  canPick: ["Revert or cherry-pick available in Codeup", "可在云效执行 Revert 或 Cherry-pick"],
  cannotPick: ["Revert and cherry-pick unavailable", "不可执行 Revert 或 Cherry-pick"],
  initialTarget: ["Initial baseline", "初始基线"],
  mergedInto: ["Merged into", "已合并至"],
  requestClosed: ["Merge request closed", "合并请求已关闭"],
  lastRequestUpdate: ["MR last updated {time}", "合并请求最后更新于 {time}"],
  createdRequest: ["created the merge request", "创建了合并请求"],
  approvedRequest: ["approved the request", "通过了评审"],
  rejectedRequest: ["requested changes", "评审不通过"],
  editedComment: ["edited a comment", "编辑了评论"],
  resolvedDiscussion: ["resolved a discussion", "解决了讨论"],
  reopenedDiscussion: ["reopened a discussion", "重新打开了讨论"],
  edited: ["Edited", "已编辑"], resolved: ["Resolved", "已解决"],
};

let activityLimit = 40;
function prepareActivityFilter(value) {
  const options = [
    { value: "all", label: t("allActivity") },
    { value: "compact", label: t("compactActivity") },
    { value: "actions", label: t("requestActivity") },
    { value: "versions", label: t("versions") },
    { value: "comments", label: t("comments") },
    { value: "unresolved", label: t("unresolved") },
    { value: "resolved", label: t("resolved") },
    { value: "file", label: t("onlyFile") },
    { value: "version", label: t("onlyVersion") },
    { value: "original", label: t("onlyOriginal") },
  ];
  setChoices($("activity-filter"), options, options.some(o=>o.value===value) ? value : "all", () => {
    activityLimit = 40;
    renderTimeline();
    saveLayout();
  });
}

function activityRow(icon) {
  const row = node("div", "event");
  const marker = node("span", "event-icon");
  marker.append(iconNode(icon));
  marker.setAttribute("aria-hidden", "true");
  row.append(marker);
  return row;
}

// OpenAPI provides a current state. Updating metadata after merge or close also changes updateTime.
function requestOutcome(m) {
  const merged = m.state === "MERGED";
  const row = activityRow(merged ? "branch" : "close");
  row.classList.add("request-outcome");
  if (merged) {
    row.append(node("span", "", t("mergedInto")), ref(m.target));
    if (m.mergedRevision) row.append(commitHash(m.mergedRevision, ask));
    if (typeof m.hasReverted === "boolean") row.append(node("span", "muted", t(m.hasReverted ? "reverted" : "notReverted")));
    if (typeof m.canRevertOrCherryPick === "boolean") {
      row.append(m.canRevertOrCherryPick ? button(t("canPick"), () => $("web").click(), "link") : node("span", "muted", t("cannotPick")));
    }
  } else {
    row.append(node("span", "", t("requestClosed")));
  }
  if (m.updatedAt && Number.isFinite(Date.parse(m.updatedAt))) {
    const time = node("time", "muted", t("lastRequestUpdate").replace("{time}", dateText(m.updatedAt)));
    time.dateTime = m.updatedAt;
    row.append(time);
  }
  return row;
}

function renderTimeline(revealKey) {
  const feed = document.querySelector(".feed");
  const top = feed.scrollTop;
  const expanded = new Set([...$("timeline").querySelectorAll('.comment > .fold-button[aria-expanded="true"]')].map(el=>el.parentNode.dataset.key));
  const filter = $("activity-filter").value;
  const timeline = $("timeline");
  const m = current;
  const entries = [];
  const compact = filter === "compact";
  const combined = filter === "all" || compact;
  const actions = combined || filter === "actions";
  const latest = new Map();
  if (actions) {
    function event(date, author, message, icon, comment) {
      if (!date || !Number.isFinite(Date.parse(date))) return;
      const row = activityRow(icon);
      if (author) row.append(node("span", "", author));
      row.append(node("span", "muted", t(message)));
      if (comment) {
        const subject = locationLabel(comment) || comment.content.slice(0, 70);
        const jump = button(subject || t("comments"), () => {
          prepareActivityFilter("all");
          renderTimeline(comment.key);
          const target = [...timeline.querySelectorAll(".comment")].find(el => el.dataset.key === comment.key);
          if (target) {
            target.focus({ preventScroll: true });
            target.scrollIntoView({ block: "center" });
          }
        }, "link event-ref");
        row.append(jump);
      }
      row.append(node("time", "muted", dateText(date)));
      entries.push({ row, date });
    }
    event(m.createdAt, m.author, "createdRequest", "toolwindow-pull-requests");
    for (const reviewer of m.reviewers) {
      if (reviewer.reviewed === false) continue;
      if (reviewer.status === "PASS") event(reviewer.reviewedAt, reviewer.name, "approvedRequest", "github-review-accepted");
      if (reviewer.status === "NOT_PASS") event(reviewer.reviewedAt, reviewer.name, "rejectedRequest", "github-review-rejected");
    }
    function commentActions(c) {
      event(c.editedAt, c.editedBy, "editedComment", "edit", c.key ? c : null);
      if (typeof c.resolved === "boolean") {
        event(c.resolutionAt, c.resolutionBy, c.resolved ? "resolvedDiscussion" : "reopenedDiscussion",
          c.resolved ? "check" : "undo", c.key ? c : null);
      }
      for (const reply of c.replies || []) commentActions(reply);
    }
    if (!compact) for (const c of discussions) commentActions(c);
  }
  for (const p of m.versions) {
    if (!latest.has(p.source) || p.version > latest.get(p.source).version) latest.set(p.source, p);
  }
  for (const patch of combined || filter === "versions" ? m.versions : []) {
    const initialTarget = !patch.source && patch.version === 1;
    if (compact && initialTarget) continue;
    const row = activityRow(patch.source ? "commit" : "branch");
    const name = (patch.source ? t("version") : t("base")) + patch.version;
    const opposite = latest.get(!patch.source);
    const link = button(name, () => patch.source ? compare(opposite.id, patch.id) : compare(patch.id, opposite.id), "link");
    const action = patch.source ? "added" : initialTarget ? "initialTarget" : "changed";
    row.append(node("span", "muted", t(action)), link, node("code", "muted", patch.sha.slice(0, 8)));
    if (patch.date) row.append(node("time", "muted", dateText(patch.date)));
    entries.push({ row, date: patch.date });
  }
  if (filter !== "versions" && filter !== "actions") {
    for (const c of discussions) {
      if (filter === "unresolved" && c.resolved !== false) continue;
      if (filter === "resolved" && c.resolved !== true) continue;
      if (filter === "file" && !(c.fileKey ? c.fileKey === selectedFile : c.currentFile)) continue;
      if (filter === "version" && !(c.currentVersion ?? (c.patchId === m.right))) continue;
      if (filter === "original" && c.patchId !== m.right) continue;
      entries.push({ comment:c, date:c.date });
    }
  }
  for (const entry of entries) {
    const time = Date.parse(entry.date);
    entry.time = Number.isFinite(time) ? time : Infinity;
  }
  entries.sort((a, b) => a.time - b.time);
  if (actions && (m.state === "MERGED" || m.state === "CLOSED")) {
    entries.push({ row: requestOutcome(m) });
  }
  if (revealKey) {
    const contains = c => c.key === revealKey || c.replies?.some(contains);
    activityLimit = Math.max(activityLimit, 1 + entries.findIndex(e => e.comment && contains(e.comment)));
  }
  const outcomeOpen = timeline.querySelector(".request-outcome details")?.open;
  const more = button("", () => {
    activityLimit += 40;
    appendBatch();
  }, "link");
  more.id = "more-activity";
  let offset = 0;
  function appendBatch() {
    more.remove();
    const end = Math.min(entries.length, activityLimit);
    const batch = document.createDocumentFragment();
    while (offset < end) {
      const entry = entries[offset++];
      batch.append(entry.row || commentRow(entry.comment,false,false,expanded));
    }
    timeline.append(batch);
    if (offset < entries.length) {
      more.textContent = t("moreActivity") + " (" + (entries.length-offset) + ")";
      timeline.append(more);
    }
  }
  timeline.replaceChildren();
  appendBatch();
  const outcome = timeline.querySelector(".request-outcome details");
  if (outcome && outcomeOpen) outcome.open = true;
  feed.scrollTop = top;
  if (!entries.length && !$("discussion").childElementCount && !$("discussion").hasAttribute("aria-busy")) timeline.append(node("p", "muted", t(filter === "file" ? "fileHelp" : "noActivity")));
}

function locationLabel(c) {
  return [c.patch ? t("version") + c.patch : "", c.path ? c.path + (c.line ? ":" + c.line : "") : ""].filter(Boolean).join(" · ");
}

function commentRow(c, draft = false, reply = false, expanded) {
  const row = node("article", "comment");
  if (!sample && c.key) {
    row.dataset.key = c.key;
    row.tabIndex = -1;
  }
  const heading = person(c.author, locationLabel(c));
  if (c.relocated) heading.append(node("small", "muted", "→ " + c.relocated.path + ":" + c.relocated.line));
  if (!draft && c.jump && c.key) heading.append(iconButton(t("jumpLine"),"locate",
    () => run(()=>ask("jumpComment",{key:c.key}))));
  if (!draft && c.editor && c.key) heading.append(button(t("editorLine"),
    () => run(()=>ask("editorComment",{key:c.key})), "link"));
  if (c.outdated) heading.append(node("small", "muted", t("outdatedComment")));
  if (c.path && c.locatable === false) heading.append(node("small", "muted", t("unlocated")));
  if (c.editedAt) heading.append(node("small", "muted", t("edited")));
  if (c.resolved && !reply) heading.append(node("small", "resolved", t("resolved")));
  if (c.date) heading.append(node("time", "muted", dateText(c.date)));
  if (!sample && c.key) {
    const add = action => heading.append(button(t(action), () => changeComment(c, draft, action), "link"));
    if (c.mine) {
      add("editComment");
      add("deleteComment");
    }
    if (!draft && !reply && typeof c.resolved === "boolean") add(c.resolved ? "reopenThread" : "resolveThread");
  }
  const body = node("div", "markdown-body");
  // HTML is generated by the same Rust renderer as the description preview.
  if (c.html != null) body.innerHTML = c.html;
  else body.append(node("p", "plain", c.content));
  row.append(heading, body);
  if (body.textContent.length > 900 || body.querySelectorAll("p,li,pre,tr").length > 16)
    foldMarkdown(body, !!c.key && expanded?.has(c.key));
  if (c.reactions?.length) {
    const reactions = node("div", "chips reactions");
    for (const reaction of c.reactions) {
      const tag = node("span", "reaction", reaction.emoji + " " + reaction.count);
      tag.title = reaction.names.join(", ");
      if (tag.title) tag.setAttribute("aria-label", tag.textContent + " · " + tag.title);
      reactions.append(tag);
    }
    row.append(reactions);
  }
  for (const child of c.replies || []) row.append(commentRow(child, draft, true, expanded));
  return row;
}
