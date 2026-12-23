"use strict";

const branchStrings = {
  searchBranches: ["Search branches", "搜索分支"],
  defaultBranch: ["Default", "默认"],
};

function branchPicker(side, { current, load, select, allLabel }) {
  const trigger = $(side + "-picker");
  const panel = node("div", "field-popup choice-popup branch-popup");
  panel.hidden = true;
  panel.setAttribute("role", "dialog");
  const search = pickerSearch(panel, t("searchBranches"));
  const results = node("div", "choices");
  panel.append(results);
  trigger.after(panel);
  panel.id = side + "-menu";
  trigger.setAttribute("aria-controls", panel.id);
  const label = trigger.getAttribute("aria-labelledby")?.split(" ")[0] || trigger.id;
  panel.setAttribute("aria-labelledby", label);
  results.id = side + "-options";
  results.setAttribute("aria-labelledby", label);
  const syncCursor = choiceKeys(search, results);

  function choose(branch) {
    popup.close();
    trigger.focus({ preventScroll: true });
    select(branch);
  }

  function option(branch, index) {
    const name = branch?.name;
    if (branch && !name) return;
    const selected = current()?.name === name;
    const row = pickerRow(name ?? allLabel, () => choose(branch), selected ? "check" : "branch");
    row.id = results.id + "-" + index;
    row.tabIndex = -1;
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(selected));
    if (branch?.defaultBranch) row.append(node("small", "branch-tag", t("defaultBranch")));
    row.dataset.id = name ?? "";
    return row;
  }

  const pages = pagedChoices(results, async (page, query) => {
    const data = await load(page, query);
    if (query || page !== 1) return data;
    const rows = [];
    if (allLabel) rows.push(null);
    const selected = current();
    if (selected) rows.push(data.rows.find(row => row.name === selected.name) || selected);
    return { ...data, rows: [...rows, ...data.rows] };
  }, option, () => {
    syncCursor(results.querySelector('[aria-selected="true"]'));
  }, branch => branch?.name);
  function filter(delay) {
    if (panel.hidden) return;
    pages.search(search.value, delay);
    syncCursor();
  }
  const popup = fieldPopup(trigger, panel, () => {
    search.value = "";
    search.focus({ preventScroll: true });
    filter(0);
  }, () => {
    pages.clear();
    syncCursor();
  });
  trigger.onclick = () => panel.hidden ? popup.open() : popup.close();
  openOnArrowDown(trigger);
  searchOnInput(search, () => filter(200));
  return popup;
}
