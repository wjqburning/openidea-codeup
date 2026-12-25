"use strict";
const strings = {
  ...sharedPickerStrings, retry: mrStrings.retry, timeout: mrStrings.timeout,
  org: ["Organization", "组织"], search: ["Search repositories", "搜索代码库"],
  protocol: ["Clone protocol", "克隆协议"], refresh: ["Refresh", "刷新"],
  repos: ["Codeup repositories", "云效代码库"], archived: ["Archived", "已归档"],
  loading: ["Loading…", "正在加载…"], login: ["Sign in to Yunxiao", "登录云效"],
  signIn: ["Sign in to browse your Codeup repositories.", "登录云效后即可浏览代码库。"],
  noOrg: ["No organizations found for this account.", "当前账号没有可用组织。"],
  choose: ["Select a repository to clone.", "请选择要克隆的代码库。"],
  selected: ["Selected", "已选择"], loaded: ["{n} loaded", "已加载 {n}"],
  total: ["{n} of {total} repositories", "已加载 {n} / {total} 个代码库"],
};
inboxWindow = Array.from(crypto.getRandomValues(new Uint32Array(4)));
listenForReplies();
window.addEventListener("pagehide", () => {
  openidea.postMessage(JSON.stringify({ action: "release", id: 0, window: inboxWindow }));
});
const list = $("repos"), org = $("org"), search = $("query"), protocol = $("protocol");
let selected;

// The host owns the destination directory and the confirmation button. Keep
// the actual selection visible even when a search filters that row out.
function pick(repo, clone = false) {
  selected = repo;
  for (const el of list.querySelectorAll(".option")) {
    el.setAttribute("aria-selected", String(el.dataset.path === repo.path));
  }
  const url = repo[protocol.value];
  $("picked").textContent = t("selected") + " · " + repo.caption;
  $("picked").title = url;
  openidea.postMessage(JSON.stringify({op:"clone-url", url, clone}));
}
function row(repo, index) {
  const el = button("", () => pick(repo), "option");
  el.dataset.path = repo.path;
  el.tabIndex = index === 0 ? 0 : -1;
  el.setAttribute("role", "option");
  el.setAttribute("aria-selected", String(selected?.path === repo.path));
  const prefix = org.value + "/";
  const label = repo.path.startsWith(prefix) ? repo.path.slice(prefix.length) : repo.path;
  el.append(iconNode("branch"), node("span", "path", label));
  repo.caption = org.selectedOptions[0].text + " / " + label;
  if (repo.archived) el.append(node("span", "muted", t("archived")));
  el.title = repo.path;
  el.ondblclick = () => pick(repo, true);
  el.onfocus = () => {
    const previous = list.querySelector('.option[tabindex="0"]');
    if (previous) previous.tabIndex = -1;
    el.tabIndex = 0;
  };
  return el;
}
const pages = pagedChoices(list,
  (page, query) => request("repositories", { org:org.value, query, page }),
  row, ({total}) => {
    const count = list.querySelectorAll(".option").length;
    $("total").textContent = t(total == null ? "loaded" : "total")
      .replace("{n}", count).replace("{total}", total);
  }, repo => repo.path);

function reload(delay = 0) {
  $("total").textContent = "";
  org.title = org.selectedOptions[0].text;
  pages.search(search.value, delay);
}
search.oninput = () => reload(250);
org.onchange = () => reload();
protocol.onchange = () => { if (selected) pick(selected); };
list.onkeydown = event => {
  const current = event.target.closest(".option");
  if (!current) return;
  const next = moveRow(list, [...list.querySelectorAll(".option")], current, event.key);
  if (next) {
    event.preventDefault();
    next.focus();
    next.click();
  }
};
search.onkeydown = event => {
  if (event.key === "ArrowDown" || event.key === "Enter") {
    event.preventDefault();
    const first = list.querySelector(".option");
    first?.focus();
    first?.click();
  }
};

function notice(message, retry = false, login = false) {
  const panel = $("notice");
  panel.replaceChildren(node("p", "muted", message));
  if (retry) panel.append(button(t("retry"), () => load()));
  if (login) panel.append(button(t("login"), () => load(true), "primary"));
}
async function load(login = false) {
  pages.clear();
  $("actions").hidden = list.hidden = true;
  $("total").textContent = "";
  notice(t("loading"));
  try {
    const status = await request("status");
    setLocale(status.locale);
    if (login) {
      notice(t("loading"));
      await request("login", {}, 180_000);
    } else if (!status.signedIn) {
      notice(t("signIn"), true, true);
      return;
    }
    notice(t("loading"));
    const rows = await request("organizations");
    if (!rows.length) {
      notice(t("noOrg"), true);
      return;
    }
    const prior = org.value;
    org.replaceChildren(...rows.map(({name,id}) => new Option(name, id)));
    if (rows.some(o => o.id === prior)) org.value = prior;
    $("notice").replaceChildren();
    org.setAttribute("aria-label",t("org"));
    protocol.setAttribute("aria-label",t("protocol"));
    list.setAttribute("aria-label",t("repos"));
    list.dataset.loading = t("loading");
    search.placeholder = t("search");
    search.setAttribute("aria-label",t("search"));
    $("refresh").title = t("refresh");
    $("refresh").setAttribute("aria-label",t("refresh"));
    if (!selected) $("picked").textContent = t("choose");
    $("actions").hidden = list.hidden = $("footer").hidden = false;
    reload();
  } catch (e) {
    notice(e.message, true, true);
  }
}
$("refresh").onclick = () => load();
void load();
