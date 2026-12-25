"use strict";

// Drafts belong to the MR, not a file or comparison. Share an in-flight read,
// but never reuse a completed selection when opening the review dialog.
let draftRead, draftsPending = false;
function refreshDrafts() {
  draftsPending = false;
  const shortcut = $("draft-shortcut");
  const list = $("draft-list");
  const panel = $("draft-panel");
  const request = ask("drafts");
  draftRead = request;
  list.inert = true;
  list.setAttribute("aria-busy","true");
  if (!list.childElementCount) list.append(node("small","muted",t("loadingDrafts")));
  if (!shortcut.textContent) shortcut.textContent = t("drafts") + " …";
  shortcut.title = t("loadingDrafts");
  request.then(rows => {
    if (draftRead !== request) return;
    shortcut.textContent = t("drafts") + " " + rows.length;
    shortcut.classList.toggle("has-drafts", rows.length > 0);
    shortcut.title = t("myDrafts");
    list.replaceChildren();
    if (panel.open) {
      if (!rows.length) list.append(node("small","muted",t("noDrafts")));
      else for (const row of rows) list.append(commentRow(row, true));
    }
  }, error => {
    if (draftRead !== request) return;
    shortcut.classList.remove("has-drafts");
    shortcut.textContent = t("drafts") + " !";
    shortcut.title = error.message;
    list.replaceChildren(node("span","error",error.message), button(t("retry"), refreshDrafts));
  }).finally(() => {
    if (draftRead !== request) return;
    draftRead = undefined;
    list.inert = false;
    list.removeAttribute("aria-busy");
  });
  return request;
}

function prepareDrafts() {
  const panel = $("draft-panel");
  panel.ontoggle = () => {
    if (!panel.open) $("draft-list").replaceChildren();
    else if (!draftRead && !$("draft-list").childElementCount) refreshDrafts();
  };
  $("draft-shortcut").onclick = async () => {
    if (busy || savedNeedsRefresh) return;
    if (page !== "overview") await navigate("overview");
    if (page !== "overview") return;
    panel.open = true;
    if (!draftRead) refreshDrafts();
    panel.querySelector("summary").focus({preventScroll:true});
    panel.scrollIntoView({block:"start"});
  };
}

async function chooseDrafts(target, title) {
  const apply = $("apply");
  const dialog = $("operation");
  const active = () => target.isConnected && dialog.open;
  apply.disabled = true;
  target.setAttribute("aria-busy","true");
  target.replaceChildren(node("small","muted",t("loadingDrafts")));
  const update = () => {
    const n = target.querySelectorAll("input:checked").length;
    apply.textContent = title + " · " + t("publishing") + " " + n;
    apply.disabled = false;
  };
  try {
    const rows = await (draftRead || refreshDrafts());
    if (!active()) return;
    target.replaceChildren(rows.length ? node("strong","",t("includeDrafts")) : node("small","muted",t("noDrafts")));
    for (const c of rows) {
      const label = node("label", "checkbox");
      const box = node("input");
      box.type = "checkbox";
      box.value = c.key;
      box.onchange = update;
      label.append(box, node("span","plain",[locationLabel(c), c.content].filter(Boolean).join(" · ")));
      target.append(label);
    }
    update();
  } catch (error) {
    if (!active()) return;
    target.replaceChildren(node("span","error",error.message),
      button(t("retry"), () => chooseDrafts(target, title), "link"),
      button(t("skipDrafts"), () => {
        target.replaceChildren(node("span","muted",t("skipDrafts")));
        update();
      }, "link"));
  } finally {
    target.removeAttribute("aria-busy");
  }
}
