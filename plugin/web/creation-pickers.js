"use strict";

const pickerStrings = {
  description: ["Description", "描述"],
  addReviewer: ["Add reviewers", "添加评审人"],
  reviewerSearch: ["Search by name", "按姓名搜索"],
  markWip: ["Mark as WIP", "标记为 WIP"],
  cancelWip: ["Remove WIP", "取消 WIP"],
  aiReview: ["AI review", "AI 评审"],
  addLabels: ["Add labels", "添加类标"],
  searchLabels: ["Search repository labels", "搜索代码库类标"],
  workItems: ["Linked resources", "关联资源"],
  workItemHint: ["Enter a title, ID or Projex link", "请输入标题或ID以关联"],
  invalidWorkItemLink: ["Enter a Yunxiao work item link or ID.", "请输入云效工作项链接或 ID。"],
  lookupId: ["Link by ID", "按 ID 关联"],
  addMembers: ["Add members", "添加成员"],
  keyword: ["Enter a keyword", "请输入关键字"],
  recommended: ["Recommended members", "推荐成员"],
  selectAll: ["Select all", "全选"],
  unselect: ["Deselect all", "取消全选"],
  confirm: ["Confirm", "确定"],
  newLabel: ["New", "新建"],
  manage: ["Manage", "管理"],
  backToSelection: ["Back", "返回"],
  edit: ["Edit", "编辑"],
  labelName: ["Label name", "类标名称"],
  save: ["Save", "保存"],
  labelNotice: ["Saving updates the repository immediately.", "保存后立即更新仓库类标。"],
  newLabelTitle: ["New repository label", "新建仓库类标"],
  editLabel: ["Edit repository label", "编辑仓库类标"],
  related: ["Recently related to me", "最近与我相关的"],
  results: ["Search results", "搜索结果"],
  projex: ["Can't find it? Open Projex", "没有需要的工作项？前往 Projex"],
  switchProject: ["Switch project", "切换项目"],
  chooseProject: ["Choose project", "选择项目"],
  searchProjects: ["Search project names", "搜索项目名称"],
  empty: ["No matches", "没有匹配结果"],
  cancel: ["Cancel", "取消"],
  close: ["Close", "关闭"],
};

// The creation and detail tabs share these static controls. Dynamic text is set with textContent.
document.body.insertAdjacentHTML("beforeend", `  <dialog id="label-editor" aria-labelledby="label-heading">
    <form>
      <strong id="label-heading"></strong>
      <label><span data-text="labelName"></span><input name="labelName" required autocomplete="off"></label>
      <label><span data-text="description"></span><input name="description" autocomplete="off"></label>
      <div class="colors"></div>
      <p class="muted" data-text="labelNotice"></p>
      <p role="alert" class="error"></p>
      <div class="actions">
        <button type="button" data-text="cancel"></button>
        <button type="submit" class="primary" data-text="save"></button>
      </div>
    </form>
  </dialog>
  <template id="multi-picker">
    <button type="button" class="add-choice" aria-expanded="false" aria-haspopup="dialog">
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 3v10M3 8h10"/></svg>
    </button>
    <div class="field-popup" role="dialog" hidden>
      <div class="popup-title">
        <strong data-text="addMembers"></strong>
        <button class="icon-button" type="button"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="m3 3 10 10M3 13 13 3"/></svg></button>
      </div>
      <div class="search-box">
        <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="6.5" cy="6.5" r="4.5"/><path d="m10 10 4 4"/></svg>
        <input type="search" autocomplete="off">
      </div>
      <p class="choice-caption muted"></p>
      <div class="choices"></div>
      <div class="popup-actions"></div>
    </div>
  </template>
  <template id="bug-icon">
    <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="4" y="3.5" width="8" height="11" rx="4"/><path d="m5 1 2 2m4-2-2 2M2 6h2m-2 3h2m-2 3h2m8-6h2m-2 3h2m-2 3h2M7 7h2m-2 3h2"/></svg>
  </template>
  <template id="file-icon">
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 1.5h6L13 5.5v9H3ZM9 1.5v4h4M6 9h4M6 11.5h3"/></svg>
  </template>
`);
document.querySelector(".work-item-field").innerHTML = `
  <input id="work-item" type="search" autocomplete="off" maxlength="512" aria-controls="work-item-picker" aria-expanded="false">
  <div id="work-item-picker" class="field-popup" hidden>
    <input id="project-search" type="search" autocomplete="off" hidden>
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

// Each page owns one trigger. Removing a picker, comparison or patch also
// disconnects its observer, including while the trigger is off screen.
customElements.define("page-end", class extends HTMLElement {
  connectedCallback() {
    this.observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting || !this.isConnected || !this.getClientRects().length) return;
      this.remove();
      this.load();
    });
    this.observer.observe(this);
  }

  disconnectedCallback() {
    this.observer.disconnect();
  }
});

function loadAtEnd(container, load) {
  const marker = node("page-end");
  marker.load = load;
  container.append(marker);
}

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



// Search, retry and scroll paging share one generation per open picker.
function pagedChoices(results, load, render, onPage) {
  let generation = 0;
  let timer;
  function clear() {
    generation++;
    clearTimeout(timer);
    results.removeAttribute("aria-busy");
    results.replaceChildren();
    results.scrollTop = 0;
  }
  async function fetchPage(page, query, token) {
    if (generation !== token) return;
    results.setAttribute("aria-busy", "true");
    try {
      const response = await load(page, query);
      if (generation !== token) return;
      for (const row of response.rows) {
        const option = render(row);
        if (option) results.append(option);
      }
      onPage?.(response, query);
      if (response.more && response.rows.length) {
        loadAtEnd(results, () => fetchPage(page + 1, query, token));
      } else if (!results.querySelector(".option")) {
        results.append(node("p", "muted", t("empty")));
      }
    } catch (error) {
      if (generation !== token) return;
      const failure = node("p", "muted", error.message);
      const retry = button(t("retry"), () => {
        failure.remove();
        retry.remove();
        void fetchPage(page, query, token);
      });
      results.append(failure, retry);
    } finally {
      if (generation === token) results.removeAttribute("aria-busy");
    }
  }
  function search(value, delay = 0) {
    clear();
    const token = generation;
    const run = () => void fetchPage(1, value.trim(), token);
    if (delay) timer = setTimeout(run, delay);
    else run();
  }
  return { search, clear };
}

// Open above a field near the footer, keeping the controls outside the scrolling list.
function fieldPopup(anchor, panel, onOpen, onClose) {
  const scroll = anchor.closest(".scroll, .facts");
  function place() {
    if (panel.hidden) return;
    const box = anchor.getBoundingClientRect();
    const bounds = scroll.getBoundingClientRect();
    if (box.bottom < bounds.top || box.top > bounds.bottom) return close();
    const below = bounds.bottom - box.bottom - 10;
    const above = box.top - bounds.top - 10;
    const up = below < 312 && above > below;
    panel.style.maxHeight = Math.max(0, up ? above : below) + "px";
    panel.style.top = up ? "auto" : box.bottom + 4 + "px";
    panel.style.bottom = up ? innerHeight - box.top + 4 + "px" : "auto";
    panel.style.left = Math.max(8, Math.min(box.left, innerWidth - panel.offsetWidth - 8)) + "px";
  }
  function close() {
    if (panel.hidden) return;
    panel.hidden = true;
    anchor.setAttribute("aria-expanded", "false");
    scroll.removeEventListener("scroll", place);
    window.removeEventListener("resize", place);
    onClose();
  }
  function open() {
    if (!panel.hidden) return;
    panel.hidden = false;
    anchor.setAttribute("aria-expanded", "true");
    scroll.addEventListener("scroll", place);
    window.addEventListener("resize", place);
    place();
    onOpen();
  }
  const inside = target => anchor.contains(target) || panel.contains(target);
  document.addEventListener("pointerdown", event => {
    if (!inside(event.target) && !event.target.closest("dialog")) close();
  });
  document.addEventListener("focusin", event => {
    if (!inside(event.target) && !event.target.closest("dialog")) close();
  });
  anchor.parentElement.addEventListener("keydown", event => {
    if (panel.hidden || event.isComposing || !inside(event.target)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      anchor.focus();
      close();
    } else if (event.key === "ArrowDown" && event.target.type === "search") {
      event.preventDefault();
      panel.querySelector(".choices :is(button, input)")?.focus();
    }
  });
  return { open, close };
}

function editLabel(label, colors, onSaved, send) {
  const dialog = $("label-editor");
  const form = dialog.querySelector("form");
  const name = form.elements.labelName;
  const description = form.elements.description;
  const error = form.querySelector(".error");
  $("label-heading").textContent = t(label ? "editLabel" : "newLabelTitle");
  error.textContent = "";
  name.value = label?.name || "";
  description.value = label?.description || "";
  form.querySelector(".colors").replaceChildren(...colors.map(color => {
    const radio = node("input");
    radio.type = "radio";
    radio.name = "color";
    radio.value = radio.title = color;
    radio.setAttribute("aria-label", color);
    radio.checked = color === (label?.color?.toUpperCase() || colors[0]);
    radio.required = true;
    radio.style.backgroundColor = color;
    return radio;
  }));
  const cancel = form.querySelector('[type="button"]');
  cancel.onclick = () => dialog.close();
  dialog.oncancel = event => { if (cancel.disabled) event.preventDefault(); };
  form.onsubmit = async event => {
    event.preventDefault();
    if (cancel.disabled || !name.value.trim()) return;
    const data = { labelId: label?.id, name: name.value, description: description.value, color: form.elements.color.value };
    for (const control of form.elements) control.disabled = true;
    error.textContent = "";
    try {
      const saved = await send("saveLabel", data);
      dialog.close();
      onSaved(saved);
    } catch (reason) {
      error.textContent = reason.message;
    } finally {
      for (const control of form.elements) control.disabled = false;
    }
  };
  dialog.showModal();
  name.focus();
}

function labelDot(color) {
  const dot = node("span", "label-dot");
  if (/^#[0-9a-f]{6}$/i.test(color)) dot.style.backgroundColor = color;
  return dot;
}

function multiPicker(kind, selected, apply, send = request, attached) {
  const members = kind === "reviewers";
  const root = $(members ? "reviewer-picker" : "label-picker");
  root.append($("multi-picker").content.cloneNode(true));
  const trigger = root.querySelector(".add-choice");
  const panel = root.querySelector(".field-popup");
  const search = panel.querySelector("input");
  const caption = panel.querySelector(".choice-caption");
  const results = panel.querySelector(".choices");
  const actions = panel.querySelector(".popup-actions");
  const title = t(members ? "addReviewer" : "addLabels");
  trigger.title = title;
  trigger.setAttribute("aria-label", title);
  panel.setAttribute("aria-label", title);
  panel.querySelector(".popup-title").hidden = !members;
  panel.querySelector("strong").textContent = t("addMembers");
  search.placeholder = t(members ? "keyword" : "searchLabels");
  search.setAttribute("aria-label", t(members ? "reviewerSearch" : "searchLabels"));
  const rowId = row => members ? row.userId : row.id;
  let draft;
  let managing = false;
  let colors;
  const shown = new Map();

  function sync() {
    for (const [id, { input }] of shown) input.checked = input.disabled || draft.has(id);
    all.disabled = !shown.size;
    all.textContent = t(shown.size && [...shown.keys()].every(id => draft.has(id)) ? "unselect" : "selectAll");
  }
  function save(label) {
    editLabel(label, colors, saved => {
      if (!label || draft.has(saved.id)) draft.set(saved.id, saved);
      if (selected.has(saved.id)) {
        selected.set(saved.id, saved);
        apply();
      }
      managing = false;
      search.value = "";
      reload();
    }, send);
  }
  function option(row) {
    const id = rowId(row);
    if (!id || !row.name || shown.has(id)) return;
    const item = managing ? button("", () => save(row), "option") : node("label", "option checkbox");
    const input = node("input");
    input.type = "checkbox";
    input.disabled = attached?.has(id) || false;
    input.checked = input.disabled || draft.has(id);
    input.setAttribute("aria-label", row.name);
    input.onchange = () => {
      if (input.checked) draft.set(id, row);
      else draft.delete(id);
      sync();
    };
    if (!managing) item.append(input);
    shown.set(id, { input, row });
    if (members) {
      item.append(authorAvatar(row.name, 1));
      item.title = [row.name, row.username].filter(Boolean).join(" · ");
    } else {
      item.append(labelDot(row.color));
      item.title = [row.name, row.description].filter(Boolean).join(" · ");
    }
    item.append(node("span", "choice-name ellipsis", row.name));
    if (!members && row.description) item.append(node("small", "muted ellipsis", row.description));
    if (managing) item.append(node("span", "text-action", t("edit")));
    return item;
  }
  const pages = pagedChoices(results, (page, query) => send(kind, { page, query }), option,
    (response, query) => {
      if (members && !query) caption.textContent = t("recommended") + " · " + shown.size;
      if (!members) {
        colors = response.colors;
        create.disabled = !colors?.length;
      }
      sync();
    });
  function reload(delay) {
    shown.clear();
    all.disabled = true;
    caption.textContent = "";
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
  const close = panel.querySelector(".popup-title button");
  close.setAttribute("aria-label", t("close"));
  close.onclick = dismiss;
  trigger.onclick = () => panel.hidden ? popup.open() : popup.close();
  search.oninput = () => reload(250);
  search.onkeydown = event => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    results.querySelector(".option:not(:has(input:disabled))")?.click();
  };
  const all = button("", () => {
    const remove = [...shown.keys()].every(id => draft.has(id));
    for (const [id, { row }] of shown) {
      if (remove) draft.delete(id);
      else draft.set(id, row);
    }
    sync();
  }, "text-action");
  const confirm = button(t("confirm"), () => {
    selected.clear();
    for (const [id, row] of draft) selected.set(id, row);
    apply();
    dismiss();
  }, "primary");
  const create = button(t("newLabel"), () => save(null), "text-action");
  create.disabled = true;
  const manage = button("", () => { managing = !managing; reload(); }, "text-action");
  if (members) actions.append(all);
  else {
    if (!sample) actions.append(create, manage);
    actions.append(button(t("cancel"), dismiss, "cancel-selection"));
  }
  actions.append(confirm);
}

function prepareResources(send, selectWorkItem, onInput) {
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
    lookingUpWorkItem = true;
    input.readOnly = true;
    onInput(lookingUpWorkItem);
    status.hidden = true;
    try {
      const item = await send("workItem", { query });
      selectWorkItem(item);
      input.value = "";
    } catch (error) {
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
  const search = $("project-search");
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
    const pick = button("", () => {
      selectWorkItem(row);
      input.value = "";
      onInput(lookingUpWorkItem);
      input.focus({ preventScroll: true });
      popup.close();
    }, "option resource-option");
    pick.title = [row.serialNumber, row.subject, row.assignedTo?.name, row.space?.name].filter(Boolean).join(" · ");
    const subject = node("span", "ellipsis", row.subject);
    const icon = $(row.categoryId === "Bug" ? "bug-icon" : "file-icon").content.cloneNode(true);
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
  const popup = fieldPopup(input, panel, () => showItems(), () => {
    pages.clear();
    input.value = "";
  });
  function lookup() {
    const query = workItemId(input.value.trim());
    popup.close();
    void addWorkItem(query);
  }
  function showItems(delay) {
    choosing = false;
    search.hidden = true;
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
    choosing = true;
    search.hidden = false;
    search.value = "";
    heading.textContent = t("chooseProject");
    projectButton.hidden = true;
    change.textContent = t("cancel");
    search.focus({ preventScroll: true });
    pages.search("");
  }
  projectButton.onclick = change.onclick = chooseProject;
  search.placeholder = t("searchProjects");
  search.setAttribute("aria-label", t("searchProjects"));
  search.oninput = () => pages.search(search.value, 250);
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
  input.onfocus = input.onclick = () => {
    if (lookingUpWorkItem) return;
    if (panel.hidden) popup.open();
    else if (choosing) showItems();
  };
  input.oninput = () => {
    $("work-item-status").hidden = true;
    if (panel.hidden) popup.open();
    else showItems(250);
  };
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
}
