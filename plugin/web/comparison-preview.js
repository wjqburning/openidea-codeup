"use strict";

const commitIcons = {
  "copy-icon": `<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="5.5" y="1.5" width="8" height="10" rx="1"/><path d="M3 4.5h-.5v10h8V14"/></svg>`,
  "open-commit-icon": `<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m5 4-4 4 4 4m6-8 4 4-4 4M9.5 3l-3 10"/></svg>`,
};

function iconButton(label, icon, click) {
  const control = button("", click, "icon-button");
  control.title = label;
  control.setAttribute("aria-label", label);
  if (commitIcons[icon]) control.innerHTML = commitIcons[icon];
  else control.append(iconNode(icon));
  return control;
}

function commitHash(id, send = request) {
  const group = node("div", "commit-id");
  const hash = node("details", "commit-hash");
  const short = node("summary", "", id.slice(0, 8));
  short.title = id;
  const full = node("code", "", id);
  const status = node("span", "copy-status");
  status.setAttribute("role", "status");
  hash.append(short, full);
  group.append(hash);
  if (sample || ![40, 64].includes(id.length)) return group;
  let timer;
  const copy = iconButton(t("copySha"), "copy-icon", async () => {
    clearTimeout(timer);
    copy.disabled = true;
    status.textContent = "";
    status.removeAttribute("title");
    try {
      await send("copySha", { sha: id });
      hash.open = false;
      status.textContent = t("copied");
      timer = setTimeout(() => { status.textContent = ""; }, 1600);
    } catch (error) {
      hash.open = true;
      status.textContent = t("copyDenied");
      status.title = error.message;
    } finally {
      copy.disabled = false;
    }
  });
  hash.addEventListener("toggle", () => {
    if (!hash.open && status.textContent === t("copyDenied")) status.textContent = "";
  });
  group.append(copy, status);
  return group;
}

class CommitListPreview {
  constructor(panel, send, open) {
    this.send = send;
    this.open = open;
    this.list = node("ul", "commit-rows");
    this.more = node("div", "preview-pagination");
    panel.append(this.list, this.more);
  }

  append(commits, more) {
    for (const commit of commits) this.list.append(this.row(commit));
    this.more.replaceChildren();
    if (more) loadAtEnd(this.more, more);
  }

  row(commit) {
    const row = node("li", "commit-row");
    const timestamp = dateText(commit.committedDate);
    const day = timestamp.slice(0, 10) || t("unknownDate");
    if (this.lastDay && day !== this.lastDay) row.classList.add("new-day");
    this.lastDay = day;
    const subject = node("div", "commit-subject");
    const title = node(commit.canOpen ? "button" : "span", "", commit.title || commit.id);
    subject.append(title);
    const meta = node("div", "commit-meta muted");
    if (commit.authorName) meta.append(authorAvatar(commit.authorName), node("span", "", commit.authorName));
    if (timestamp) meta.append(node("time", "", t("committedAt") + " " + timestamp));
    const content = node("div", "commit-content");
    content.append(subject, meta);
    const actions = node("div", "commit-actions");
    actions.append(commitHash(commit.id, this.send));
    const status = node("p", "error");
    status.setAttribute("role", "status");
    if (commit.canOpen) {
      const open = iconButton(t("viewCommit"), "open-commit-icon", async () => {
        open.disabled = title.disabled = true;
        status.textContent = "";
        try {
          await this.open(commit);
        } catch (error) {
          status.textContent = error.message;
        } finally {
          open.disabled = title.disabled = false;
        }
      });
      title.type = "button";
      title.addEventListener("click", () => open.click());
      actions.append(open);
    }
    if (commit.hasMessage) {
      const details = node("details", "commit-details");
      const body = node("pre");
      body.hidden = true;
      const toggle = node("summary", "", "•••");
      toggle.title = t("commitDetails");
      toggle.setAttribute("aria-label", toggle.title);
      details.append(toggle, body);
      let loaded = false;
      details.addEventListener("toggle", async () => {
        if (!details.open || loaded) return;
        loaded = true;
        details.setAttribute("aria-busy", "true");
        body.hidden = true;
        try {
          const { message } = await this.send("commitDetails", { sha: commit.id });
          body.textContent = message;
        } catch (error) {
          body.textContent = error.message;
          loaded = false;
        } finally {
          details.removeAttribute("aria-busy");
          body.hidden = false;
        }
      });
      subject.append(details);
    }
    content.append(status);
    row.append(node("time", "commit-day", day), content, actions);
    return row;
  }
}
