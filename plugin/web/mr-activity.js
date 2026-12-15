"use strict";

const activityStrings = {
  requestActivity: ["Request and review actions", "操作记录"],
  createdRequest: ["created the merge request", "创建了合并请求"],
  approvedRequest: ["approved the request", "通过了评审"],
  rejectedRequest: ["requested changes", "评审不通过"],
  editedComment: ["edited a comment", "编辑了评论"],
  resolvedDiscussion: ["resolved a discussion", "解决了讨论"],
  reopenedDiscussion: ["reopened a discussion", "重新打开了讨论"],
  edited: ["Edited", "已编辑"], resolved: ["Resolved", "已解决"],
};

function prepareActivityFilter(value) {
  setChoices($("activity-filter"), [
    { value: "all", label: t("allActivity") },
    { value: "actions", label: t("requestActivity") },
    { value: "versions", label: t("versions") },
    { value: "comments", label: t("comments") },
    { value: "unresolved", label: t("unresolved") },
  ], value, renderTimeline);
}

function renderTimeline() {
  const filter = $("activity-filter").value;
  const timeline = $("timeline");
  const m = current;
  const entries = [];
  const actions = filter === "all" || filter === "actions";
  const latest = new Map();
  if (actions) {
    function event(date, author, message, icon, comment) {
      if (!date || !Number.isFinite(Date.parse(date))) return;
      const row = node("div", "event");
      const marker = node("span", "event-icon");
      marker.append(iconNode(icon));
      marker.setAttribute("aria-hidden", "true");
      row.append(marker);
      if (author) row.append(node("span", "", author));
      row.append(node("span", "muted", t(message)));
      if (comment) {
        const subject = locationLabel(comment) || comment.content.slice(0, 70);
        const jump = button(subject || t("comments"), () => {
          prepareActivityFilter("all");
          renderTimeline();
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
    for (const c of discussions) commentActions(c);
  }
  for (const p of m.versions) {
    if (!latest.has(p.source) || p.version > latest.get(p.source).version) latest.set(p.source, p);
  }
  for (const patch of filter === "all" || filter === "versions" ? m.versions : []) {
    const row = node("div", "event");
    const marker = node("span", "event-icon");
    marker.setAttribute("aria-hidden", "true");
    marker.append(iconNode(patch.source ? "commit" : "branch"));
    row.append(marker);
    const name = (patch.source ? t("version") : t("base")) + patch.version;
    const opposite = latest.get(!patch.source);
    const link = button(name, () => patch.source ? compare(opposite.id, patch.id) : compare(patch.id, opposite.id), "link");
    row.append(node("span", "muted", patch.source ? t("added") : t("changed")), link, node("code", "muted", patch.sha.slice(0, 8)));
    if (patch.date) row.append(node("time", "muted", dateText(patch.date)));
    entries.push({ row, date: patch.date });
  }
  if (filter !== "versions" && filter !== "actions") {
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

function locationLabel(c) {
  return [c.patch ? t("version") + c.patch : "", c.path ? c.path + (c.line ? ":" + c.line : "") : ""].filter(Boolean).join(" · ");
}

function commentRow(c, draft = false, reply = false) {
  const row = node("article", "comment");
  if (!sample && c.key) {
    row.dataset.key = c.key;
    row.tabIndex = -1;
  }
  const heading = person(c.author, locationLabel(c));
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
  for (const child of c.replies || []) row.append(commentRow(child, draft, true));
  return row;
}
