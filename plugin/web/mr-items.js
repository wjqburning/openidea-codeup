"use strict";

// Only items explicitly picked for this MR can be checked. Projex exposes
// relations in the work item -> MR direction, so never scan the project.
let itemSelection = 0;
function itemTitle(row) {
  return [row.serialNumber, row.subject].filter(Boolean).join(" · ");
}

function confirmItem(row, relation) {
  const title = t(relation ? "unlinkItem" : "linkItem");
  operation(title, [contextLine(), node("p", "", itemTitle(row))], title, () => relation
    ? { kind: "unlinkWorkItem", id: row.id, relation }
    : { kind: "workItem", id: row.id }, () => {
      document.querySelector(".work-item-field").hidden = true;
    });
}

function showItem(list, row, relation) {
  const item = node("div", "linked-item");
  item.dataset.item = row.id;
  const title = node("span", "", itemTitle(row));
  item.append(title);
  const details = [row.space?.name, row.assignedTo?.name].filter(Boolean).join(" · ");
  if (details) item.append(node("small", "muted", details));
  if (current.active) {
    const unlink = button("", () => confirmItem(row, relation), "icon-button");
    unlink.append(iconNode("close"));
    unlink.title = t("unlinkItem");
    unlink.setAttribute("aria-label", unlink.title + " · " + itemTitle(row));
    item.append(unlink);
  }
  list.append(item);
}

async function displayItems() {
  const target = $("linked");
  const list = node("div");
  target.replaceChildren(list);
  const active = () => list.isConnected;
  const caption = node("small", "muted");
  list.append(caption);
  let ids;
  async function page() {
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
    }
  }
  await page();
}

function prepareItems() {
  const field = document.querySelector(".work-item-field");
  $("add-item").onclick = () => {
    itemSelection++;
    field.hidden = !field.hidden;
    if (!field.hidden) $("work-item").focus();
  };
  $("work-item").placeholder = t("workItemHint");
  prepareResources(pick, async row => {
    const token = ++itemSelection;
    const at = revision;
    try {
      const { relation } = await ask("workItemRelation", { itemId: row.id });
      if (token !== itemSelection || at !== revision || $("operation").open) return;
      if (relation) void displayItems();
      confirmItem(row, relation);
    } catch (error) {
      if (token === itemSelection && at === revision) notice(error.message, true);
    }
  }, () => {});
}
