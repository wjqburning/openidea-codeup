"use strict";

// Only items explicitly picked for this MR can be checked. Projex exposes
// relations in the work item -> MR direction, so never scan the project.
function itemTitle(row) {
  return [row.serialNumber, row.subject].filter(Boolean).join(" · ");
}

function itemChange(row, relation) {
  return relation ? { kind: "unlinkWorkItem", id: row.id, relation } : { kind: "workItem", id: row.id };
}

function showItem(list, row, relation) {
  const item = node("div", "linked-item");
  item.dataset.item = row.id;
  const title = node("span", "", itemTitle(row));
  item.append(title);
  const details = [row.space?.name, row.assignedTo?.name].filter(Boolean).join(" · ");
  if (details) item.append(node("small", "muted", details));
  if (current.canEditMetadata) {
    const unlink = button("", () => operation(t("unlinkItem"), [contextLine(), node("p", "", itemTitle(row))],
      t("unlinkItem"), () => itemChange(row, relation)), "icon-button");
    unlink.append(iconNode("close"));
    unlink.title = t("unlinkItem");
    unlink.setAttribute("aria-label", unlink.title + " · " + itemTitle(row));
    item.append(unlink);
  }
  list.append(item);
}

let itemRequest = 0;
async function displayItems() {
  const token = ++itemRequest;
  const target = $("linked");
  const list = node("div");
  const active = () => token === itemRequest;
  const caption = node("small", "muted");
  list.append(caption);
  let ids;
  async function page() {
    if (!active()) return;
    target.inert = true;
    target.setAttribute("aria-busy", "true");
    try {
      ids ??= await ask("knownWorkItems");
      if (!active()) return;
      for (let n = 0; n < 3 && ids.length; n++) {
        const result = await ask("linkedItem", { itemId: ids[0] });
        if (!active()) return;
        ids.shift();
        if (result) showItem(list, result.row, result.relation);
      }
      if (ids.length) {
        const more = button(t("moreLinks"), () => { more.remove(); void page(); }, "link");
        list.append(more);
      }
      caption.textContent = t(list.childElementCount === 1 ? "noKnownItems" : "knownItems");
    } catch (error) {
      if (!active()) return;
      const reason = node("small", "error", error.message);
      const retry = button(t("retry"), () => { reason.remove(); retry.remove(); void page(); }, "link");
      list.append(reason, retry);
    } finally {
      if (active()) {
        if (!list.isConnected) target.replaceChildren(list);
        target.inert = false;
        target.removeAttribute("aria-busy");
      }
    }
  }
  await page();
}

function prepareItems() {
  const panel = $("work-item-picker");
  const status = $("work-item-status");
  async function select(row, active, close) {
    const at = revision;
    $("item-confirm")?.remove();
    status.hidden = true;
    const actions = node("div", "popup-actions");
    actions.id = "item-confirm";
    const caption = node("span", "ellipsis", itemTitle(row));
    caption.title = caption.textContent;
    actions.append(caption);
    panel.append(actions);
    try {
      const { relation } = await ask("workItemRelation", { itemId: row.id });
      if (!active() || at !== revision) return;
      if (relation) void displayItems();
      const submit = button(t(relation ? "unlinkItem" : "linkItem"), () => {
        if (active() && at === revision) saveSelection(panel, itemChange(row, relation), close);
      }, "primary");
      appendPickerActions(actions, close, submit);
      submit.focus({ preventScroll: true });
    } catch (error) {
      if (active() && at === revision) {
        actions.remove();
        status.hidden = false;
        status.textContent = error.message;
      }
    }
  }
  detailMenus.push(prepareResources(pick, select, () => {}, $("add-item")));
}
