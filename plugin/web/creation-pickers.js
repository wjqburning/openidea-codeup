"use strict";

const pickerStrings = {
  ...sharedPickerStrings,
  addReviewer: ["Add reviewers", "添加评审人"],
  addMembers: ["Add members", "添加成员"],
  memberKeyword: ["Enter a keyword", "请输入关键字"],
  suggestedMembers: ["Suggested members", "推荐成员"],
  allMembers: ["Select all members", "全选成员"],
  addMembersConfirm: ["Add", "添加"],
  membersChange: ["Edit reviewers", "编辑评审人"],
  searchReviewers: ["Search organization members", "搜索组织成员"],
  clearReviewers: ["Clear selection", "清空选择"],
  markWip: ["Mark as WIP", "标记为 WIP"],
  cancelWip: ["Remove WIP", "取消 WIP"],
  aiReview: ["AI review", "AI 评审"],
  addLabels: ["Add labels", "添加类标"],
  workItems: ["Linked resources", "关联资源"],
  workItemHint: ["Enter a title, ID or Projex link", "请输入标题或ID以关联"],
  invalidWorkItemLink: ["Enter a Yunxiao work item link or ID.", "请输入云效工作项链接或 ID。"],
  lookupId: ["Link by ID", "按 ID 关联"],
  backToSelection: ["Back", "返回"],
  edit: ["Edit", "编辑"],
  related: ["Recently related to me", "最近与我相关的"],
  results: ["Search results", "搜索结果"],
  projex: ["Can't find it? Open Projex", "没有需要的工作项？前往 Projex"],
  switchProject: ["Switch project", "切换项目"],
  chooseProject: ["Choose project", "选择项目"],
  searchProjects: ["Search project names", "搜索项目名称"],
  close: ["Close", "关闭"],
};

// The creation and detail tabs share these static controls. Dynamic text is set with textContent.
document.body.insertAdjacentHTML("beforeend", `  <template id="label-options">
    <button type="button" class="add-choice" aria-expanded="false" aria-haspopup="dialog" aria-controls="label-menu">
      ${expui.get("plus")}
    </button>
    <div class="field-popup choice-popup" id="label-menu" role="dialog" hidden>
      <div class="choices"></div>
      <div class="popup-actions"></div>
    </div>
  </template>

`);
document.querySelector(".work-item-field").innerHTML = `
  <input id="work-item" type="search" autocomplete="off" maxlength="512" aria-controls="work-item-picker" aria-expanded="false">
  <div id="work-item-picker" class="field-popup choice-popup" role="dialog" hidden>
    <div class="resource-heading">
      <span class="muted"></span>
      <button type="button" id="project-picker" class="text-action ellipsis"></button>
    </div>
    <div class="choices"></div>
    <div class="popup-actions">
      <button type="button" id="projex" class="text-action" data-text="projex"></button>
      <button type="button" id="change-project" class="text-action"></button>
    </div>
  </div>
  <div id="selected-work-items" class="chips"></div>
  <p id="work-item-status" class="error" role="status" hidden></p>
`;

function workItemId(text) {
  if (/^[A-Za-z0-9_-]{1,128}$/.test(text)) return text;
  try {
    const url = new URL(text);
    if (url.origin === "https://devops.aliyun.com" && url.pathname.startsWith("/projex/")) {
      const id = url.pathname.match(/\/(?:item|workitem|workitems)\/([^/]+)\/?$/)?.[1] ||
        new URLSearchParams(url.hash.slice(1)).get("openWorkitemIdentifier");
      if (/^[A-Za-z0-9_-]{1,128}$/.test(id || "")) return id;
    }
  } catch {
    return undefined;
  }
}

function mrChip(name, remove, label) {
  const chip = remove ? button("", remove, "chip") : node("span", "chip");
  chip.title = [name, label?.description].filter(Boolean).join(" · ");
  if (label) chip.append(labelDot(label.color));
  chip.append(node("span", "ellipsis", name));
  if (remove) {
    chip.append(iconNode("close"));
    chip.setAttribute("aria-label", language ? "移除 " + name : "Remove " + name);
  }
  return chip;
}

function memberPopup(id, title, populate, root = $("reviewer-picker")) {
  const adding = id === "add-reviewers";
  const trigger = iconButton(adding ? t("addReviewer") : title, adding ? "plus" : "edit",
    () => panel.hidden ? menu.open() : menu.close());
  if (adding) trigger.classList.add("add-choice");
  else trigger.id = id === "reviewer-menu" ? "manage-reviewers" : "manage-subscribers";
  const panel = node("div", "field-popup choice-popup reviewer-options");
  panel.id = id;
  panel.hidden = true;
  panel.setAttribute("role", "dialog");
  panel.setAttribute("aria-label", title);
  trigger.setAttribute("aria-haspopup", "dialog");
  trigger.setAttribute("aria-controls", id);
  trigger.setAttribute("aria-expanded", "false");
  openOnArrowDown(trigger);
  const menu = fieldPopup(trigger, panel, () => {
    const close = () => {
      menu.close();
      trigger.focus({ preventScroll: true });
    };
    populate(panel, close);
    const heading = node("div", "member-heading");
    heading.append(node("strong", "", title), iconButton(t("close"), "close", close));
    panel.prepend(heading);
    panel.querySelector("input").focus();
  }, () => panel.replaceChildren());
  root.append(trigger, panel);
  return menu;
}

function loadReviewerChoices(panel, send, options) {
  const load = (page, query) => send("reviewerPage", { page, query });
  const { start, list } = multiChoices(panel, { ...options, members: true, editing: true, load });
  load(1, "").catch(error => ({ rows: [], error: error.message })).then(page => {
    if (list.isConnected) start(page);
  });
}

// Adding never replaces an existing selection. Only the edit action can remove people.
function reviewerPicker(send, existing, add) {
  return memberPopup("add-reviewers", t("addMembers"), (panel, close) => {
    const selected = new Map();
    const input = pickerSearch(panel, t("memberKeyword"));
    const group = node("div", "member-group", t("suggestedMembers"));
    panel.append(group);
    const submit = button(t("addMembersConfirm"), apply, "primary");
    submit.disabled = true;
    function apply() {
      if (submit.disabled || !panel.isConnected || !panel.contains(input)) return;
      const members = Array.from(selected.values(), row => ({ userId: row.id, name: row.name, username: row.detail }));
      add(members, close);
    }
    loadReviewerChoices(panel, send, {
      input, selected, apply, exclude: new Set(existing()),
      onSelection(bulk, checked, query) {
        group.textContent = t(query ? "results" : "suggestedMembers");
        bulk.textContent = t(checked ? "clearMatches" : query ? "selectMatches" : "allMembers");
        bulk.prepend(iconNode("check"));
        bulk.setAttribute("aria-pressed", String(checked));
        submit.disabled = !selected.size;
      },
    });
    const actions = node("div", "popup-actions");
    actions.append(submit);
    panel.append(actions);
  });
}

function editMembers(id, title, root, people, send, save) {
  return memberPopup(id, title, (panel, close) => {
    const selected = new Map(people().map(person => [person.userId, {
      id: person.userId, name: person.name, detail: person.username,
    }]));
    const input = pickerSearch(panel, t("searchReviewers"));
    function apply() {
      if (panel.contains(input)) save(selected, close);
    }
    loadReviewerChoices(panel, send, { input, selected, clearLabel: t("clearReviewers"), apply });
    const actions = node("div", "popup-actions");
    appendPickerActions(actions, close, button(t("confirm"), apply, "primary"));
    panel.append(actions);
  }, root);
}

function labelPicker(selected, apply, send = request, attached) {
  const root = $("label-picker");
  root.append($("label-options").content.cloneNode(true));
  const trigger = root.querySelector(".add-choice");
  const panel = root.querySelector(".field-popup");
  const search = pickerSearch(panel, t("searchLabels"));
  const results = panel.querySelector(".choices");
  const actions = panel.querySelector(".popup-actions");
  const title = t("addLabels");
  trigger.title = title;
  trigger.setAttribute("aria-label", title);
  panel.setAttribute("aria-label", title);
  let draft;
  let managing = false;
  let colors;
  function save(label) {
    editLabel(label, colors, saved => {
      if (!label || draft.has(saved.id)) draft.set(saved.id, saved);
      if (selected?.has(saved.id)) {
        selected.set(saved.id, saved);
        apply();
      }
      managing = false;
      search.value = "";
      reload();
    }, send);
  }
  function option(row) {
    const id = row.id;
    if (!id || !row.name) return;
    const item = managing ? button("", () => save(row), "option") : node("label", "option checkbox");
    if (!managing) {
      const input = node("input");
      input.type = "checkbox";
      input.disabled = attached?.has(id) || false;
      input.checked = input.disabled || draft.has(id);
      input.setAttribute("aria-label", row.name);
      input.onchange = () => {
        if (input.checked) draft.set(id, row);
        else draft.delete(id);
      };
      item.append(input);
    }
    item.append(labelDot(row.color));
    item.title = [row.name, row.description].filter(Boolean).join(" · ");
    item.append(node("span", "choice-name ellipsis", row.name));
    if (row.description) item.append(node("small", "muted ellipsis", row.description));
    if (managing) item.append(node("span", "text-action", t("edit")));
    return item;
  }
  const pages = pagedChoices(results, (page, query) => send("labels", { page, query }), option, response => {
    colors = response.colors;
    create.disabled = !colors?.length;
  });
  function reload(delay) {
    manage.textContent = t(managing ? "backToSelection" : "manage");
    confirm.hidden = managing;
    pages.search(search.value, delay);
  }
  const popup = fieldPopup(trigger, panel, () => {
    draft = new Map(selected);
    managing = false;
    search.value = "";
    reload();
    search.focus({ preventScroll: true });
  }, pages.clear);
  const dismiss = () => { popup.close(); trigger.focus({ preventScroll: true }); };
  trigger.onclick = () => panel.hidden ? popup.open() : popup.close();
  openOnArrowDown(trigger);
  searchOnInput(search, () => reload(250));
  search.onkeydown = event => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    results.querySelector(".option:not(:has(input:disabled))")?.click();
  };
  const confirm = button(t("confirm"), () => {
    if (attached) return apply(draft, dismiss);
    selected.clear();
    for (const [id, row] of draft) selected.set(id, row);
    apply();
    dismiss();
  }, "primary");
  const create = button(t("newLabel"), () => save(null), "text-action");
  create.disabled = true;
  const manage = button("", () => { managing = !managing; reload(); }, "text-action");
  actions.append(create, manage);
  appendPickerActions(actions, dismiss, confirm);
  return popup;
}

function prepareResources(send, selectWorkItem, onInput, trigger) {
  let generation = 0;
  function select(row) {
    if (trigger) {
      const ticket = ++generation;
      return selectWorkItem(row, () => ticket === generation, () => {
        popup.close();
        trigger.focus({ preventScroll: true });
      });
    }
    selectWorkItem(row);
    input.value = "";
    onInput(lookingUpWorkItem);
    input.focus({ preventScroll: true });
    popup.close();
  }
  let lookingUpWorkItem = false;
  async function addWorkItem(query) {
    const input = $("work-item");
    const status = $("work-item-status");
    if (!query) {
      status.textContent = t("invalidWorkItemLink");
      status.hidden = false;
      return;
    }
    if (lookingUpWorkItem) return;
    const ticket = generation;
    lookingUpWorkItem = true;
    input.readOnly = true;
    onInput(lookingUpWorkItem);
    status.hidden = true;
    try {
      const item = await send("workItem", { query });
      if (trigger && ticket !== generation) return;
      if (trigger) await select(item);
      else { selectWorkItem(item); input.value = ""; }
    } catch (error) {
      if (trigger && ticket !== generation) return;
      status.textContent = error.message;
      status.hidden = false;
    } finally {
      lookingUpWorkItem = false;
      input.readOnly = false;
      onInput(lookingUpWorkItem);
    }
  }

  const input = $("work-item");
  const panel = $("work-item-picker");
  input.placeholder = t("workItemHint");
  input.setAttribute("aria-label", t("workItems"));
  input.setAttribute("aria-haspopup", "dialog");
  panel.setAttribute("aria-label", t("workItems"));
  const search = pickerSearch(panel, t("searchProjects"));
  search.id = "project-search";
  const results = panel.querySelector(".choices");
  const heading = panel.querySelector(".resource-heading span");
  const projectButton = $("project-picker");
  const change = $("change-project");
  let project;
  let choosing = false;
  let initial;
  function projects(page, query) {
    if (page !== 1 || query) return send("projects", { page, query });
    initial ??= send("projects", { page, query }).catch(error => {
      initial = undefined;
      throw error;
    });
    return initial;
  }
  async function load(page, query) {
    if (choosing) return projects(page, query);
    if (!project) {
      const list = await projects(1, "");
      project ??= list.rows.find(row => row.id && row.name);
    }
    if (!project) return { rows: [] };
    return send("projectWorkItems", { page, query, project: project.id });
  }
  function option(row) {
    if (choosing) {
      const pick = button("", () => {
        project = row;
        showItems();
        input.focus({ preventScroll: true });
      }, "option");
      pick.title = [row.name, row.customCode].filter(Boolean).join(" · ");
      pick.append(node("span", "ellipsis", row.name));
      if (row.customCode) pick.append(node("small", "muted ellipsis", row.customCode));
      return pick;
    }
    const pick = button("", () => select(row), "option resource-option");
    pick.title = [row.serialNumber, row.subject, row.assignedTo?.name, row.space?.name].filter(Boolean).join(" · ");
    const subject = node("span", "ellipsis", row.subject);
    const icon = iconNode(row.categoryId === "Bug" ? "debug" : "file");
    pick.append(icon, subject);
    if (row.categoryId === "Bug") pick.classList.add("bug");
    const owner = node("span", "owner");
    if (row.assignedTo?.name) owner.append(authorAvatar(row.assignedTo.name, 1), node("span", "ellipsis", row.assignedTo.name));
    pick.append(owner, node("span", "ellipsis", row.space?.name || project.name));
    return pick;
  }
  function updateProject() {
    projectButton.textContent = project?.name || t("chooseProject");
    change.textContent = t(project ? "switchProject" : "chooseProject");
  }
  const pages = pagedChoices(results, load, option, () => {
    if (!choosing) updateProject();
  });
  const popup = fieldPopup(trigger || input, panel, () => {
    showItems();
    if (trigger) input.focus({preventScroll:true});
  }, () => {
    generation++;
    pages.clear();
    input.value = "";
  });
  function lookup() {
    const query = workItemId(input.value.trim());
    if (!trigger) popup.close();
    void addWorkItem(query);
  }
  function showItems(delay) {
    generation++;
    $("item-confirm")?.remove();
    choosing = false;
    if (trigger) input.parentElement.hidden = false;
    search.parentElement.hidden = true;
    projectButton.hidden = false;
    updateProject();
    const query = input.value.trim();
    heading.textContent = t(query ? "results" : "related");
    const direct = workItemId(query);
    const link = query.includes("://");
    if (link) pages.clear();
    else pages.search(query, delay);
    if (direct || link) {
      results.prepend(button(t("lookupId") + " · " + (direct || query), lookup, "option lookup-id"));
    }
  }
  function chooseProject() {
    if (choosing) {
      showItems();
      input.focus({ preventScroll: true });
      return;
    }
    generation++;
    $("item-confirm")?.remove();
    choosing = true;
    if (trigger) {
      input.parentElement.hidden = true;
      $("work-item-status").hidden = true;
    }
    search.parentElement.hidden = false;
    search.value = "";
    heading.textContent = t("chooseProject");
    projectButton.hidden = true;
    change.textContent = t("cancel");
    search.focus({ preventScroll: true });
    pages.search("");
  }
  projectButton.onclick = change.onclick = chooseProject;
  searchOnInput(search, () => pages.search(search.value, 250));
  search.onkeydown = event => {
    if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      results.querySelector(".option")?.click();
    }
  };
  $("projex").onclick = async () => {
    try {
      await send("openProjex");
      popup.close();
    } catch (error) {
      $("work-item-status").hidden = false;
      $("work-item-status").textContent = error.message;
    }
  };
  if (trigger) {
    trigger.setAttribute("aria-controls", panel.id);
    trigger.setAttribute("aria-haspopup", "dialog");
    trigger.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-controls");
    input.removeAttribute("aria-haspopup");
    input.removeAttribute("aria-expanded");
    const box = node("label", "search-box");
    box.append(iconNode("search"), input);
    panel.prepend(box);
    panel.append($("work-item-status"));
    trigger.onclick = () => {
      $("work-item-status").hidden = true;
      if (panel.hidden) popup.open();
      else popup.close();
    };
    openOnArrowDown(trigger);
  }
  input.onfocus = input.onclick = () => {
    if (lookingUpWorkItem) return;
    if (panel.hidden) popup.open();
    else if (choosing) showItems();
  };
  searchOnInput(input, () => {
    $("work-item-status").hidden = true;
    if (panel.hidden) popup.open();
    else showItems(250);
  });
  input.onkeydown = event => {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      const query = input.value.trim();
      if (workItemId(query) || query.includes("://")) lookup();
      else results.querySelector(".resource-option")?.click();
    } else if (event.key === "ArrowDown" && panel.hidden) {
      popup.open();
    }
  };
  return popup;
}
