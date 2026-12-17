// Run with Node and the matching OpenIDEA checkout's Playwright installation.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const requireHost = createRequire(resolve(process.argv[2] || "../openidea", "package.json"));
const { chromium } = requireHost("@playwright/test");
const browser = await chromium.launch({ channel: "chrome" });
const errors = [];

async function open(name, locale = "en", versions) {
  const page = await browser.newPage();
  page.setDefaultTimeout(4000);
  page.on("pageerror", error => errors.push(error.stack));
  await page.addInitScript(({ locale, versions }) => {
    const commit = { id: "a".repeat(40), authorName: "Alex", title: "Add receipt", canOpen: true, hasMessage: true };
    const overview = {
      title: "Review receipt", number: 1, author: "Alex", source: "feature", target: "main",
      active: true, state: "UNDER_REVIEW", stateLabel: "In review", latest: true,
      description: {}, reviewers: [], files: [], count: 0, comments: 0, unresolved: 0,
      versions: [{ id: "base", sha: "a".repeat(40), version: 1, source: false }, { id: "one", sha: "b".repeat(40), version: 1, source: true },
        { id: "two", sha: "c".repeat(40), version: 2, source: true }],
      base: true, left: "base", right: "two", canMerge: true, fastForward: true, canReject: true, canApprove: true,
    };
    if (versions) {
      overview.versions = versions;
      overview.right = "three";
    }
    let revision = 1;
    window.sent = [];
    window.openidea = {
      tab: {
        get: async () => ({ params: JSON.stringify({ locale }) }),
        onChange() {},
      },
      onMessage: listener => { window.receive = listener; },
      postMessage(text) {
        const r = JSON.parse(text);
        window.sent.push(r);
        const reply = data => window.receive(JSON.stringify({ id: r.id, data }));
        switch (r.action) {
          case "review": {
            const { kind, key, event } = r.command;
            if (kind === "open" || kind === "native") return reply(null);
            if (kind === "preview") {
              const show = () => reply({
                path: "src/" + key, leftLabel: "Base", rightLabel: "Head",
                left: "a\nold\nc\n", right: "a\n<em>" + key + "</em>\nplus\nc\n",
                hunks: [[1, 2, 1, 3]],
              });
              if (window.hold === key) window.finish = show; else show();
              return;
            }
            if (event) window.collapsed = ["collapseAll", "collapse"].includes(event.kind);
            if (window.discussion) {
              const thread = "thread:sample";
              return reply({
                discussion: true, selected: thread, side: "right", line: 2, transcript: "Check the total",
                rows: [{ key: thread, label: "L2  Check the total", parent: null, path: "src/a.rs" }],
                toolbar: [{ id: "open-line", label: "Go to comment line" }],
              });
            }
            const rows = [{ key: "src", label: "src", parent: null, expandable:true, expanded:!window.collapsed },
              ...["a.rs","b.rs"].map(key => ({key, parent:"src", path:"src/" + key, label:key, status:"modified", detail:"+2 −1"}))];
            return reply({rows, toolbar:[{id:"add-line-comment"}], status:"2 files"});
          }
          case "description": return reply("**Receipt**");
          case "knownWorkItems": return reply(Object.keys(window.linkedItems || {}));
          case "linkedItem": return reply(window.linkedItems[r.itemId]);
          case "web": return reply(null);
          case "picker":
            if (r.picker.action === "labels") return reply({ rows: [
              { id: "bug", name: "Bug", color: "#006AD4" },
              { id: "fix", name: "Improvement", color: "#2FA6A4" },
            ] });
            if (r.picker.action === "workItem") return reply({ id: r.picker.query, subject: "Receipt" });
            if (r.picker.action === "projects" || r.picker.action === "projectWorkItems") return reply({ rows: [] });
            throw new Error("Unexpected picker " + r.picker.action);
          case "workItemRelation": return reply({ relation: "link" });
          case "drafts": return reply(window.myDrafts || []);
          case "editComment": return reply({ saved: true });
          case "branches": return reply({ rows: [{ name: "main", defaultBranch: true }, { name: "feature", commit }] });
          case "recentReviewers": return reply([]);
          case "projects": return reply({ rows: [{ id: "one", name: "Payments", customCode: "PAY" }] });
          case "projectWorkItems":
            return reply({ rows: [{ id: "two", subject: "Receipt", assignedTo: { name: "Alex" } }] });
          case "reviewers": return reply({ rows: [{ name: "Alex", userId: "alex" }] });
          case "labels": return reply({ rows: [{ name: "Bug", id: "bug", description: "Needs a fix" }] });
          case "templateText": return reply({ text: "Repository checklist" });
          case "listTemplates":
            return reply({ reference: "main", files: [{ path: ".aliyun/PULL_REQUEST_TEMPLATE/Checklist.md" }] });
          case "commitNotes": window.finishNotes = () => reply({ text: "- Fix receipt" }); return;
          case "markdown": window.finishPreview = () => reply({ html: "<p>Preview</p>" }); return;
          case "workItem": return reply({ id: r.query, subject: "Receipt" });
          case "previewCommit": return reply({ revision: 2 });
          case "load":
            if (sessionStorage.getItem("detached")) {
              sessionStorage.removeItem("detached");
              return window.receive(JSON.stringify({id: r.id, error: "Reopen from list"}));
            }
            Object.assign(overview, window.updates);
            if (window.myActivity) overview.comments = window.myActivity.length;
            return reply({ revision, overview });
          case "compare":
            if (r.list) return reply({ revision, commits: 1, files: 2, rows: r.list === "commits" ? [commit] : [] });
            if (window.rejectComparison) return window.receive(JSON.stringify({ id: r.id, error: "Comparison failed" }));
            Object.assign(overview, { left: r.left, right: r.right, latest: r.left === "base" && r.right === (versions ? "three" : "two") });
            return reply({ revision: ++revision, overview });
          case "comments": window.discussion = true; return reply({ revision: ++revision });
          case "files": window.discussion = false; return reply({ revision });
          case "commit":
          case "stepThread": return reply({ revision: ++revision });
          case "commits":
            if (window.holdCommits) {
              window.finishCommits = () => reply([commit]);
              return;
            }
            if (window.failCommits) return window.receive(JSON.stringify({ id: r.id, error: "History unavailable" }));
            return reply(window.historyRows ?? [commit]);
          case "commitDetails": return reply({ message: "More information" });
          case "checks": window.finishChecks = () => reply({ tasks: [] }); return;
          case "activity":
            if (window.holdActivity) {
              window.finishActivity = () => reply([]);
              return;
            }
            return reply(window.myActivity || [{ author: "Alex", content: "Existing comment", resolved: false }]);
          case "attachedLabels": return reply(window.attached || []);
          case "change": return reply({ cancelled: true });
          case "comment":
            if (r.publication === "draft" && window.myDrafts) {
              window.myDrafts.push({ author: "Alex", mine: true, key: "new", content: r.content, patch: 2 });
              return reply({ revision: ++revision, overview });
            }
            return window.receive(JSON.stringify({ id: r.id, error: "Rejected test write" }));
          case "submit":
            window.rejectSubmit = () => window.receive(JSON.stringify({ id: r.id, error: "Rejected test write" }));
            return;
          default: throw new Error("Unexpected request " + r.action);
        }
      },
    };
  }, { locale, versions });
  await page.goto(new URL("../plugin/web/" + name + ".html", import.meta.url).href);
  return page;
}

async function controlSizes(page, name) {
  const fields = name === "create-mr" ? "#source-picker summary, #target-picker summary, .title-input, #work-item"
    : "#left, #right, #activity-filter";
  const buttons = name === "create-mr" ? "#submit, #cancel" : "#approve, #merge";
  const field = name === "create-mr" ? ".title-input" : "#left";
  for (const [height, small, radius, toolbar] of [[24, 24, 3, 4], [40, 24, 4, 6], [28, 26, 5, 7], [28, 24, 4, 6]]) {
    await page.evaluate(([height, small, radius, toolbar]) => {
      const style = document.documentElement.style;
      style.setProperty("--openidea-h-field", height + "px");
      style.setProperty("--openidea-h-button", height + "px");
      style.setProperty("--openidea-h-control", small + "px");
      style.setProperty("--openidea-radius-control", radius + "px");
      style.setProperty("--openidea-radius-toolbar-button", toolbar + "px");
    }, [height, small, radius, toolbar]);
    for (const [selector, expected] of [[fields, height], [buttons, height], ["#back", small]]) {
      const sizes = await page.locator(selector).evaluateAll(items => items.map(item => item.offsetHeight));
      assert.equal(sizes.length, selector.split(",").length);
      assert(sizes.every(size => size === expected), selector + " expected " + expected + ", saw " + sizes);
    }
    for (const [selector, expected] of [[field, radius], [buttons.split(",")[0], radius], ["#back", toolbar]]) {
      const corner = await page.locator(selector).evaluate(item => getComputedStyle(item).borderTopLeftRadius);
      assert.equal(corner, expected + "px", selector);
    }
  }
}

async function dropdownHeights() {
  for (const [name, menus] of [
    ["create-mr", [
      ["#source-picker summary", "#source-picker .option"],
      ["#target-picker summary", "#target-picker .option"],
      ["#templates summary", "#repository-templates button"],
      ["#more-templates summary", "#more-template-options button"],
      ["#reviewer-picker .add-choice", "#reviewer-picker .option"],
      ["#label-picker .add-choice", "#label-picker .option"],
      ["#work-item", ".resource-option"],
      ["#project-picker", "#work-item-picker .option:not(.resource-option)"],
    ]],
    ["mr-detail", [
      ["#left", "#left-options button"],
      ["#right", "#right-options button"],
      ["#activity-filter", "#activity-filter-options button"],
      ["#discussion-filter", "#discussion-options button"],
      ["#review-more", "#review-options button"],
      ["#more", "#more-options button"],
      ["#merge", "#merge-method"],
      ["#merge-method", "#merge-method-options button"],
    ]],
  ]) {
    const p = await open(name);
    await p.setViewportSize({ width: 860, height: 800 });
    await p.waitForSelector(menus[0][0]);
    await controlSizes(p, name);
    for (const [trigger, selector] of menus) {
      await p.click(trigger);
      await p.waitForSelector(selector);
      if (trigger === "#merge") continue;
      const rows = p.locator(selector + ":visible");
      for (const height of [24, 22, 36]) {
        await p.evaluate(h => document.documentElement.style.setProperty(
          "--openidea-list-row-height", h === 24 ? "" : h + "px"
        ), height);
        const sizes = await rows.evaluateAll(items => items.map(item => item.getBoundingClientRect().height));
        assert(sizes.length > 0 && sizes.every(size => size === height), selector + " expected " + height + ", saw " + sizes);
        if (trigger === "#templates summary") {
          assert.equal((await p.locator("#built-in-templates button").first().boundingBox()).height, height);
        }
      }
      if (trigger !== "#work-item") await p.keyboard.press("Escape");
    }
    await p.close();
  }
}

async function descriptionTemplates() {
  const p = await open("create-mr", "zh-CN");
  const names = ["标准模板", "详细模板", "缺陷描述模板", "功能开发模板", "优化改进模板", "提交说明"];
  const editor = p.locator("#description");
  const shortcuts = p.locator("#template-shortcuts > button");
  await shortcuts.first().waitFor();
  assert.deepEqual(await shortcuts.locator("small").allTextContents(), Array(3).fill("内置模板"));
  await p.locator(".description-editor").screenshot({path:"target/description-templates.png"});
  await p.click("#reviewer-picker .add-choice");
  await p.locator("#reviewer-picker .option").first().waitFor();
  assert.match(await p.innerText("#reviewer-picker"), /推荐成员 · 1/);
  await p.keyboard.press("Escape");
  await p.click("#more-templates summary");
  const more = p.locator("#more-template-options button");
  assert.deepEqual(await more.allTextContents(), names.slice(3));
  assert(await more.last().isDisabled());
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "listTemplates")), false);
  await p.keyboard.press("Escape");
  assert(await more.first().isHidden());
  const markers = ["| 操作 | 预期 | 实测 |", "- [ ] 已覆盖异常输入与失败恢复", "## 最小复现", "## 用户场景", "## 效果对照"];
  for (const [index, marker] of markers.entries()) {
    await editor.fill("");
    if (index < 3) {
      await shortcuts.nth(index).click();
    } else {
      await p.click("#more-templates summary");
      await more.nth(index - 3).click();
    }
    const body = await editor.inputValue();
    assert(body.startsWith("\n## ") && body.includes(marker) && body.includes("<!--"), names[index]);
    assert(await p.isHidden("#template-shortcuts"));
    await editor.fill("Draft");
    await editor.press("Home");
    await p.click("#templates summary");
    const options = p.locator("#built-in-templates button");
    assert.deepEqual(await options.allTextContents(), names);
    await options.nth(index).click();
    assert.equal(await editor.inputValue(), "Draft" + body);
    assert(await options.first().isHidden());
  }
  await editor.fill("");
  await p.click("#templates summary");
  await p.click("#repository-templates button");
  assert.equal(await editor.inputValue(), "Repository checklist");
  await p.click("#source-picker summary");
  await p.getByRole("button", { name: "feature" }).click();
  await editor.fill("");
  await p.click("#more-templates summary");
  await more.last().click();
  await p.evaluate(() => finishNotes());
  assert.match(await editor.inputValue(), /Fix receipt/);
  await p.close();
}

async function creation() {
  const p = await open("create-mr");
  await p.click("#source-picker summary");
  await p.getByRole("button", { name: "feature" }).click();
  await p.waitForSelector("#tab-files .count");
  await p.evaluate(() => document.documentElement.style.setProperty("--openidea-h-field", "24px"));
  assert.equal((await p.locator("#source-head").boundingBox()).height, 24);
  await p.evaluate(() => document.documentElement.style.removeProperty("--openidea-h-field"));
  await p.press("#title", "Enter");
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "submit")), false);
  const reviewerTop = () => p.locator("#reviewer-picker").evaluate(el => el.offsetTop);
  const top = await reviewerTop();
  await p.click("#commit-notes");
  assert.equal(await reviewerTop(), top);
  assert(await p.isHidden("#description-status"));
  await p.evaluate(() => finishNotes());
  assert.match(await p.inputValue("#description"), /Fix receipt/);
  await p.click("#preview-description");
  assert(await p.isVisible("#description"));
  await p.fill("#description", "Edited while rendering");
  await p.evaluate(() => finishPreview());
  assert(await p.isHidden("#markdown-preview"));
  await p.click("#preview-description");
  await p.evaluate(() => finishPreview());
  assert.equal(await p.innerText("#markdown-preview"), "Preview");
  await p.fill("#work-item", "some text");
  await p.click("#title");
  assert.equal(await p.inputValue("#work-item"), "");
  assert(await p.isEnabled("#submit"));
  await p.fill("#work-item", "ITEM-1");
  await p.press("#work-item", "Enter");
  await p.waitForSelector("#selected-work-items button");
  await p.click("#tab-commits");
  await p.click(".commit-details summary");
  await p.click(".commit-subject button");
  await p.waitForSelector("#commit .review-pane");
  assert.equal(await p.getAttribute("#commit .review-pane", "data-revision"), "2");
  await p.waitForSelector("#commit .rv-source");
  await p.click(".commit-nav button");
  assert(await p.isVisible(".commit-details[open]"));
  await p.click("#tab-files");
  await p.waitForSelector("#files .review-pane");
  assert.equal(await p.getAttribute("#files .review-pane", "data-revision"), "1");
  await p.waitForSelector("#files .rv-source");
  await p.setViewportSize({ width: 635, height: 660 });
  const panelBeforeMenu = await p.locator("#files .review-pane").boundingBox();
  await p.click("#target-picker summary");
  await p.waitForSelector("#target-picker .option");
  await p.waitForFunction(() => {
    const menu = document.querySelector("#target-picker .picker-menu").getBoundingClientRect();
    const slot = document.querySelector("#files .review-pane").getBoundingClientRect();
    return slot.height > 0 && document.querySelector("#target-picker .picker-menu").contains(
      document.elementFromPoint(menu.left + 12, menu.bottom - 8));

  });
  assert.deepEqual(await p.locator("#files .review-pane").boundingBox(), panelBeforeMenu);
  await p.keyboard.press("Escape");
  const filePanel = p.locator("#files .review-pane");
  const before = await filePanel.boundingBox();
  await p.click("#submit");
  assert(await p.isDisabled("#submit"));
  assert.deepEqual(await filePanel.boundingBox(), before);
  await p.evaluate(() => rejectSubmit());
  assert.equal(await p.innerText("#status"), "Rejected test write");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "submit").map(r => r.draft.work_items)), [["ITEM-1"]]);
}

async function versionMenus() {
  const versions = [
    { id: "one", source: true, version: 1, date: "2026-12-09T22:46:08" },
    { id: "two", source: true, version: 2, date: "2026-12-10T15:26:56" },
    { id: "three", source: true, version: 3, date: "2026-12-10T20:20:14" },
    { id: "base", source: false, version: 2, date: "2026-12-10T20:20:14" },
  ].map(p => ({ ...p, sha: p.id.repeat(40).slice(0, 40) }));
  const p = await open("mr-detail", "zh-CN", versions);
  await p.clock.setFixedTime(new Date(2026, 11, 12, 0, 10));
  const options = async (side, expected) => {
    await p.click("#" + side);
    const menu = p.locator("#" + side + "-options");
    const pair = await p.locator(".version-pair").boundingBox();
    const box = await menu.boundingBox();
    assert(Math.abs(box.x - pair.x) < 1 && Math.abs(box.width - pair.width) < 1);
    assert.deepEqual(await menu.locator("button .choice-label").allTextContents(), expected);
    assert.equal(await menu.locator("[aria-selected=true]").count(), 1);
    assert.equal(await menu.locator("[data-icon=check]:visible").count(), 1);
    assert(await menu.locator("time").evaluateAll(times => times.every(t => t.scrollWidth <= t.clientWidth)));
    return menu;
  };
  const left = await options("left", ["版本2", "Base", "版本1"]);
  assert.deepEqual(await left.locator("time").allTextContents(), ["前天 15:26", "前天 20:20", "2026-12-09 22:46"]);
  await p.keyboard.press("Escape");
  for (let i = 0; i < 5; i++) await p.press("#splitter", "ArrowLeft");
  const right = await options("right", ["版本3", "版本2", "版本1"]);
  await right.getByRole("option", { name: /版本2/ }).click();
  assert.equal(await p.getAttribute("[data-page=overview]", "aria-selected"), "true");
  assert.equal(await p.innerText("#left"), "Base");
  await options("left", ["Base", "版本1"]);
  await left.getByRole("option", { name: /版本1/ }).click();
  await options("right", ["版本3", "版本2"]);
  await right.getByRole("option", { name: /版本3/ }).click();
  await options("left", ["版本2", "Base", "版本1"]);
  await left.getByRole("option", { name: /版本2/ }).click();
  await options("right", ["版本3"]);
  await p.keyboard.press("Escape");
  await p.click("[data-page=files]");
  await options("left", ["版本2", "Base", "版本1"]);
  await left.getByRole("option", { name: /Base/ }).click();
  await options("right", ["版本3", "版本2", "版本1"]);
  await right.getByRole("option", { name: /版本1/ }).click();
  await options("left", ["Base"]);
  await p.evaluate(() => { window.rejectComparison = true; });
  await options("right", ["版本3", "版本2", "版本1"]);
  await right.getByRole("option", { name: /版本2/ }).click();
  assert.equal(await p.innerText("#notice"), "Comparison failed");
  assert.equal(await p.innerText("#right"), "版本1");
  assert.equal(await p.getAttribute("[data-page=files]", "aria-selected"), "true");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "compare").map(r => [r.left, r.right])),
    [["base", "two"], ["one", "two"], ["one", "three"], ["two", "three"], ["base", "three"], ["base", "one"], ["base", "two"]]);
  await p.close();
}

async function mergedCommitCount() {
  const p = await open("mr-detail");
  await p.waitForSelector("#commit-count");
  const count = p.locator("#commit-count");
  const tab = p.locator("[data-page=commits]");
  const requests = () => p.evaluate(() => sent.filter(r => r.action === "commits").length);
  await p.evaluate(() => {
    window.updates = { state: "MERGED", active: false, ahead: 0, behind: 1 };
    window.holdCommits = true;
    return load();
  });
  assert(await count.isHidden());
  await p.evaluate(() => {
    window.holdCommits = false;
    window.historyRows = [{ id: "a".repeat(40) }, { id: "b".repeat(40) }];
    return load();
  });
  await count.filter({ hasText: /^2$/ }).waitFor();
  await p.evaluate(() => finishCommits());
  assert.equal(await count.textContent(), "2");
  const before = await requests();
  await tab.click();
  await p.waitForSelector("#commits .commit-row");
  assert.equal(await p.locator("#commits .commit-row").count(), 2);
  assert.equal(await requests(), before);
  await p.click("[data-page=overview]");
  await p.evaluate(() => {
    window.failCommits = true;
    return load();
  });
  assert(await count.isHidden());
  assert(await p.isVisible("#overview"));
  await p.evaluate(() => {
    window.failCommits = false;
    window.historyRows = [];
  });
  await tab.click();
  await p.getByText("No commits", { exact: true }).waitFor();
  assert.equal(await count.textContent(), "0");
  await p.close();
}

async function detail() {
  const p = await open("mr-detail");
  await p.evaluate(() => sessionStorage.setItem("detached", "1"));
  await p.reload();
  await p.getByText("Reopen from list").waitFor();
  const reconnect = () => p.evaluate(() => receive(JSON.stringify({event: "reconnected"})));
  await reconnect();
  await p.locator("#title").filter({hasText: "Review receipt"}).waitFor();
  await reconnect();
  assert.equal(await p.evaluate(() => sent.filter(r => r.action === "load").length), 2);
  const tab = name => p.click("[data-page=" + name + "]");
  await p.click("#activity-filter");
  await p.getByRole("option", { name: "Comments" }).click();
  assert.equal(await p.locator(".event").count(), 0);
  await p.click("#activity-filter");
  await p.keyboard.press("Home");
  await p.keyboard.press("Enter");
  assert.equal(await p.locator(".event").count(), 3);
  await p.click("#merge");
  assert.equal(await p.innerText("#merge-method"), "Merge commit");
  await p.click("#merge-method");
  await p.keyboard.press("Escape");
  assert(await p.isVisible("#operation"));
  assert(await p.isHidden("#merge-method-options"));
  await p.click("#merge-method");
  await p.getByRole("option", { name: "Squash" }).click();
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "change")), false);
  await p.click("#apply");
  assert.equal(await p.evaluate(() => sent.find(r => r.action === "change").change.strategy), "squash");
  await p.click("#dismiss");
  await p.fill("#content", "Second patch");
  assert.equal(await p.locator("select").count(), 0);
  assert.equal(await p.innerText("#left"), "Base");
  await p.click("#right");
  assert.equal(await p.innerText('[role=option][aria-selected=true]'), "Version 2");
  await p.keyboard.press("ArrowUp");
  await p.keyboard.press("Enter");
  assert.equal(await p.innerText("#right"), "Version 1");
  await tab("overview");
  assert.equal(await p.inputValue("#content"), "");
  await p.fill("#content", "First patch");
  await p.click("#right");
  await p.getByRole("option", { name: "Version 2" }).click();
  await tab("overview");
  assert.equal(await p.inputValue("#content"), "Second patch");
  await p.click("#publish .primary");
  assert.equal(await p.innerText("#notice"), "Rejected test write");
  assert.equal(await p.evaluate(() => sent.find(r => r.action === "comment").publication), "publish");
  assert.equal(await p.evaluate(() => sent.find(r => r.action === "comment").patch), "two");
  assert.equal(await p.inputValue("#content"), "Second patch");
  await tab("files");
  const diffBox = await p.locator("#embedded").boundingBox();
  await p.click("#left");
  const menuBox = await p.locator("#left-options").boundingBox();
  assert(menuBox.y >= 0 && menuBox.y + menuBox.height <= diffBox.y);
  assert.deepEqual(await p.locator("#embedded").boundingBox(), diffBox);
  await p.click("#left");
  assert(await p.isHidden("#left-options"));
  await p.focus("#right");
  await p.keyboard.press("ArrowDown");
  await p.keyboard.press("Escape");
  assert.equal(await p.evaluate(() => document.activeElement.id), "right");
  await p.click("#left");
  await p.click("#comparison");
  assert(await p.isHidden("#left-options"));
  await p.click("#left");
  assert.deepEqual(await p.locator("#left-options button").allTextContents(), ["Version 1", "Base"]);
  await p.getByRole("option", { name: "Version 1" }).click();
  assert.equal(await p.innerText("#right"), "Version 2");
  assert.equal(await p.innerText("#left"), "Version 1");
  assert.equal(await p.getAttribute("[data-page=files]", "aria-selected"), "true");
  await p.click("#right");
  assert.deepEqual(await p.locator("#right-options button").allTextContents(), ["Version 2"]);
  await p.keyboard.press("Escape");
  await p.click("#left");
  await p.getByRole("option", { name: "Base" }).click();
  assert.equal(await p.innerText("#right"), "Version 2");
  assert.equal(await p.innerText("#left"), "Base");
  await p.click("#discussion-filter");
  assert(await p.isVisible("#embedded"));
  await p.keyboard.press("Escape");
  await p.evaluate(() => receive(JSON.stringify({
    event: "discussionChanged", revision: Number(document.querySelector("#embedded").dataset.revision), comments: 1, unresolved: 1,
  })));
  assert.equal(await p.textContent("#pending-count"), "1");
  await p.evaluate(() => receive(JSON.stringify({
    event: "discussionChanged", revision: Number(document.querySelector("#embedded").dataset.revision) - 1, comments: 0, unresolved: 0,
  })));
  assert.equal(await p.textContent("#pending-count"), "1");
  await p.click("#next");
  assert.equal(await p.getAttribute("[data-page=files]", "aria-selected"), "true");
  await tab("commits");
  await p.click(".commit-details summary");
  await p.click(".commit-subject button");
  await p.click("#comparison button");
  assert(await p.isVisible(".commit-details[open]"));
  await tab("files");
  const positions = () => p.locator("#nav, #comparison, #embedded").evaluateAll(
    elements => elements.map(el => el.getBoundingClientRect().top)
  );
  const before = await positions();
  assert.equal(before.length, 3);
  await p.clock.install();
  await tab("checks");
  await p.clock.fastForward(46_000);
  assert.equal(await p.getAttribute("body", "aria-busy"), "true");
  assert.deepEqual(await positions(), before);
  assert(await p.isHidden("#notice"));
  await tab("files");
  await tab("overview");
  await p.evaluate(() => finishChecks());
  await p.waitForSelector("#overview");
  assert.equal(await p.getAttribute("[data-page=overview]", "aria-selected"), "true");
  await p.waitForSelector(".comment");
  const editor = p.locator("#publish");
  const original = await editor.boundingBox();
  await p.evaluate(() => { window.holdActivity = true; });
  await tab("files");
  await tab("overview");
  assert.deepEqual(await editor.boundingBox(), original);
  assert(await p.isVisible(".comment"));
  await p.evaluate(() => finishActivity());
  assert(await p.isHidden(".comment"));
}

async function collaboration() {
  const p = await open("mr-detail");
  await p.waitForSelector("#content");
  await p.evaluate(() => {
    window.myDrafts = [{ author: "Alex", mine: true, key: "line", content: "Check total", path: "a.ts", line: 3 }];
  });
  await p.fill("#content", "One more");
  await p.click("#save-draft");
  await p.waitForSelector("#draft-list .comment");
  assert.equal(await p.locator("#draft-list .comment").count(), 2);
  assert.equal(await p.inputValue("#content"), "");
  assert.equal(await p.locator("#timeline .comment").count(), 0);
  await p.click("#approve");
  await p.waitForSelector(".review-drafts input");
  assert.equal(await p.locator(".review-drafts input:checked").count(), 0);
  assert(await p.locator(".review-drafts label").evaluateAll(rows => rows.every(row => {
    const box = row.querySelector("input").getBoundingClientRect();
    const text = row.querySelector("span").getBoundingClientRect();
    return box.width === 16 && box.height === 16 && box.right < text.left &&
      text.width > 0 && text.right <= row.getBoundingClientRect().right;
  })));
  await p.locator(".review-drafts label").filter({ hasText: "One more" }).click();
  await p.click("#apply");
  assert.deepEqual(await p.evaluate(() => sent.find(r => r.action === "change").change.drafts), ["new"]);
  await p.click("#dismiss");
  await p.evaluate(() => {
    window.myActivity = [{ author: "Sam", key: "root", content: "Question", resolved: true,
      replies: [{ author: "Alex", key: "reply", mine: true, rich: true, content: "Answer" }] }];
  });
  await p.click("#refresh");
  await p.waitForSelector("#timeline .comment");
  assert.equal(await p.locator("#timeline .comment > .person button").count(), 3);
  const action = label => p.locator("#timeline").getByRole("button", { name: label }).click();
  await action("Edit comment");
  assert.match(await p.innerText("#operation"), /replaces the original rich formatting/);
  assert.equal(await p.inputValue("#operation textarea"), "Answer");
  await p.fill("#operation textarea", "Updated");
  await p.click("#apply");
  await action("Delete comment");
  await p.click("#dismiss");
  await action("Reopen discussion");
  await p.click("#apply");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "editComment").map(r => [r.key, r.edit])),
    [["reply", { operation: "edit", content: "Updated" }], ["root", { operation: "resolve", resolved: false }]]);
  await p.click("#add-item");
  await p.fill("#work-item", "item");
  await p.press("#work-item", "Enter");
  await p.waitForSelector("#operation[open]");
  assert.equal(await p.innerText("#operation-heading"), "Unlink work item");
  const lookup = await p.evaluate(() => sent.find(r => r.action === "workItemRelation"));
  assert.equal(typeof lookup.id, "number");
  assert.equal(lookup.itemId, "item");
  await p.click("#apply");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    { kind: "unlinkWorkItem", id: "item", relation: "link" });
  await p.close();
}

async function requestOverview() {
  const p = await open("mr-detail");
  await p.waitForSelector("#content");
  await p.evaluate(() => {
    window.myActivity = [{ author: "Sam", key: "thread", mine: true, content: "**Question**", html: "<p><strong>Question</strong></p>",
      date: "2026-10-06T09:00:00Z", resolved: true, resolutionAt: "2026-10-06T10:00:00Z", resolutionBy: "Lin",
      replies: [{ author: "Alex", key: "child", content: "Answer", html: "<p><em>Answer</em></p>",
        editedAt: "2026-10-06T09:30:00Z", editedBy: "Alex" }] }];
    window.updates = { createdAt: "2026-10-06T08:00:00Z", reviewers: [
      { userId: "sam", name: "Sam", reviewed: true, status: "PASS", reviewedAt: "2026-10-06T11:00:00Z" },
      { userId: "lin", name: "Lin", status: "NOT_PASS", reviewed: false, reviewedAt: "2026-10-06T10:30:00Z" },
    ] };
    window.attached = [{ id: "bug", name: "Bug", description: "Needs a fix", color: "#006AD4" }];
    window.linkedItems = {
      x: { row: {id:"x", serialNumber:"PAY-2", subject:"Receipt", space:{name:"Payments"}}, relation:"first" },
      y: null, z: null, w: { row: {id:"w", subject:"Refund"}, relation:"last" },
    };
  });
  await p.click("#refresh");
  await p.waitForSelector("#timeline strong");
  assert.equal(await p.innerText("#timeline em"), "Answer");
  await p.click("#activity-filter");
  await p.getByRole("option", {name:"Request and review actions"}).click();
  const events = await p.locator("#timeline .event").allTextContents();
  assert.equal(events.length, 4);
  for (const [index, text] of ["created", "edited", "resolved", "approved"].entries()) assert(events[index].includes(text));
  await p.locator("#timeline .event-ref").first().click();
  assert.equal(await p.innerText("#activity-filter-value"), "All activity");
  assert.equal(await p.evaluate(() => document.activeElement.dataset.key), "child");

  await p.click("#edit-description");
  assert.equal(await p.inputValue("#operation-input"), "**Receipt**");
  await p.fill("#operation-input", "Preview");
  await p.locator("#operation-input").selectText();
  await p.click("#operation [data-format=bold]");
  assert.equal(await p.inputValue("#operation-input"), "**Preview**");
  await p.click("#preview-operation-input");
  await p.evaluate(() => finishPreview());
  assert.equal(await p.innerText("#operation-preview"), "Preview");
  assert(await p.isVisible("#content"));
  await p.click("#apply");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    {kind:"description",description:"**Preview**"});
  await p.click("#dismiss");
  await p.locator("#timeline").getByRole("button",{name:"Edit comment"}).click();
  assert.equal(await p.inputValue("#operation-input"), "**Question**");
  assert(await p.isVisible("#operation .formatting"));
  await p.click("#dismiss");
  assert.match(await p.getAttribute("#labels .chip", "title"), /Needs a fix/);
  assert.deepEqual(await p.locator("#labels .label-dot").evaluate(dot => {
    const { width, height } = dot.getBoundingClientRect();
    return [width, height, getComputedStyle(dot).backgroundColor];
  }), [8, 8, "rgb(0, 106, 212)"]);
  await p.click("#label-picker .add-choice");
  const attached = p.locator("#label-picker input[aria-label=Bug]");
  assert(await attached.isChecked() && await attached.isDisabled());
  await p.click("#label-picker input[aria-label=Improvement]");
  await p.click("#label-picker .primary");
  await p.click("#apply");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    {kind:"labels",ids:["fix"]});
  await p.click("#dismiss");
  await p.click("#remove-labels");
  assert.equal(await p.evaluate(() => sent.at(-1).action), "web");
  assert.equal(await p.locator(".linked-item").count(), 1);
  assert.equal(await p.evaluate(() => sent.filter(r => r.action === "linkedItem").length), 3);
  await p.getByRole("button",{name:"Check more links"}).click();
  await p.waitForSelector('[data-item="w"]');
  await p.click('[data-item="x"] button');
  assert.match(await p.innerText("#operation-content"), /PAY-2/);
  await p.click("#apply");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    {kind:"unlinkWorkItem",id:"x",relation:"first"});
  await p.close();
}

async function commentLine() {
  const p = await open("mr-detail");
  await p.click("[data-page=files]");
  await p.click("#discussion-filter");
  await p.click("[data-page=comments]");
  await p.waitForSelector(".rv-source");
  await p.getByRole("button", { name: "Go to comment line" }).click();
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command),
    { kind: "button", id: "open-line", key: "thread:sample" });
  await p.click('[aria-label="Open in IDE Diff"]');
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command), { kind: "open", key: "thread:sample" });
  await p.screenshot({path:"target/comment-line.png"});
  await p.close();
}

async function embeddedReview() {
  const p = await open("mr-detail", "zh-CN");
  await p.waitForSelector("#left");
  const invalid = await p.evaluate(() => [...expui.keys()].filter(name => {
    const svg = iconNode(name);
    return svg.localName !== "svg" || svg.dataset.icon !== name || !svg.childElementCount ||
      svg.getAttribute("aria-hidden") !== "true" || svg.querySelector("script, foreignObject, [id], [href]");
  }));
  assert.deepEqual(invalid, []);
  await p.evaluate(() => {
    window.updates = {files:[{label:"b.rs", key:"b.rs",parent:null,file:{path:"src/b.rs",status:"modified"}}],count:1};
    return load();
  });
  await p.waitForSelector('#paths [data-change="modified"] [data-icon="edit"]');
  await p.click("#paths button");
  await p.waitForSelector(".rv-source");
  await p.click(".rv-native");
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command), {kind:"native"});
  assert(await p.locator(".rv-source").first().isVisible());
  for (const name of ["folder", "locate", "expand-all", "collapse-all", "diff", "diff-unified", "arrow-up", "arrow-down"]) {
    assert(await p.locator(`.review-pane [data-icon="${name}"]`).first().isVisible(), name);
  }
  assert.equal(await p.getAttribute("[data-page=files]","aria-selected"),"true");
  assert.match(await p.innerText(".rv-row[aria-pressed=true]"), /b.rs/);
  assert(await p.locator(".rv-row .change-icon").evaluateAll(icons => icons.length === 2 && icons.every(icon => {
    const [file, change] = [...icon.children].map(svg => svg.getBoundingClientRect());
    return file.width === 16 && change.width > 0 && change.right <= file.left &&
      change.left >= icon.closest(".rv-row").getBoundingClientRect().left;
  })));
  assert.equal(await p.locator(".rv-code em").count(), 0);
  assert.match(await p.innerText(".rv-code"), /<em>b.rs/);
  await p.locator(".rv-cell.add button").last().click();
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command.target),
    {rowKey:"b.rs",comparisonKey:"b.rs",side:"right",line:2});
  await p.click('[aria-label="统一视图"]');
  assert(await p.locator('[aria-label="并排视图"] [data-icon="diff-side-by-side"]').isVisible());
  await p.locator(".rv-cell.del button").click();
  assert.equal(await p.evaluate(() => sent.at(-1).command.target.side),"left");
  await p.click('[aria-label="在 IDE Diff 中打开"]');
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command),{kind:"open",key:"b.rs"});
  await p.click(".rv-row[aria-expanded=true]");
  assert.equal(await p.locator(".rv-row").count(),1);
  await p.click('[aria-label="定位文件"]');
  await p.evaluate(() => {window.hold="a.rs";});
  await p.click('[title="src/a.rs"]');
  await p.click('.rv-row[title="src/b.rs"]');
  await p.waitForSelector(".rv-source");
  await p.evaluate(() => window.finish());
  assert.match(await p.innerText(".rv-code"), /<em>b.rs/);
  await p.screenshot({path:"target/embedded.png"});
  await p.setViewportSize({width:510,height:760});
  await p.evaluate(() => {
    const root = document.documentElement;
    root.dataset.theme = "dark";
    root.style.setProperty("--openidea-bg", "#1e1f22");
    root.style.setProperty("--openidea-fg", "#dfe1e5");
    root.style.setProperty("--openidea-fg-strong", "#dfe1e5");
    root.style.setProperty("--openidea-bg-selected", "#2e436e");
    root.style.setProperty("--openidea-border", "#44464c");
  });
  const treeBox = await p.locator(".rv-side").boundingBox();
  const codeBox = await p.locator(".rv-code").boundingBox();
  assert(treeBox.height > 0 && codeBox.height > 0 && treeBox.y + treeBox.height <= codeBox.y);
  await p.screenshot({path:"target/embedded-dark.png"});
  await p.close();
}

async function inbox() {
  const p = await browser.newPage({viewport:{width:430,height:640}});
  p.setDefaultTimeout(4000);
  p.on("pageerror", error => errors.push(error.stack));
  await p.addInitScript(() => {
    const scopes=[{id:"mine",label:"我发起的",selected:true},{id:"all",label:"全部合并请求"}];
    const review={rows:[{key:"mr:1:3",label:"!3 Review",detail:"Alex"}],toolbar:
      [["refresh","刷新","refresh"],["new-mr","新建 MR","plus"],["search","搜索","search"],["reset","重置","undo"],
       ["openidea.choice.on.opened","已开启 1"],["openidea.filter.reviewer","评审人：全部"],["openidea.loadMore","加载更多"]]
        .map(([id,label,icon])=>({id,label,icon,enabled:true}))};
    window.sent=[];
    window.openidea={onMessage:cb=>window.receive=cb,postMessage:text=>{
      const {id,action,key,window:pane}=JSON.parse(text);
      window.pane ??= pane;
      if (pane?.length !== 4 || JSON.stringify(window.pane) !== JSON.stringify(pane)) throw new Error("Missing or inconsistent inbox key");
      window.sent.push({action,key});
      if(action==="search") {
        if (key==="timeout") return;
        review.search = key;
      }
      if(action==="scope") scopes.forEach(s=>s.selected=s.id===key);
      const data=action==="filter"?{selected:[],rows:[{id:"a",name:"Alex"}]}:
        action==="lookup"?{rows:[{id:"b",name:"Sam"}]}:{review,scopes,locale:"zh-CN"};
      receive(JSON.stringify({id,data}));
    }};
  });
  await p.goto(new URL("../plugin/web/inbox.html",import.meta.url).href);
  assert.match(await p.innerText("#scope"),/我发起的/);
  await p.evaluate(() => receive(JSON.stringify({event:"reviewMounted",key:"mount-1"})));
  assert.deepEqual(await p.evaluate(() => sent.at(-1)), {action:"bind",key:"mount-1"});
  await p.clock.install();
  for (const [id, label] of [["refresh","刷新"],["new-mr","新建 MR"],["search","搜索"],["reset","重置"]]) {
    const control = p.getByRole("button", {name:label, exact:true});
    const icon = control.locator("svg[aria-hidden=true]");
    assert.equal(await icon.isVisible(), true);
    assert.equal((await icon.boundingBox()).width, 16);
    const before = await p.evaluate(() => sent.length);
    await control.click();
    if (id === "search") {
      const input = p.getByRole("searchbox", {name:"搜索"});
      assert(await input.isVisible());
      await p.screenshot({path:"target/inbox-search.png"});
      await input.fill("Review");
      await p.clock.fastForward(90_000);
      assert.equal(await p.evaluate(() => sent.length), before);
      assert.equal(await p.innerText("#error"), "");
      await input.press("Enter");
      assert.deepEqual(await p.evaluate(() => sent.at(-1)), {action:"search",key:"Review"});
      await control.click();
      assert.equal(await input.inputValue(), "Review");
      await input.press("Escape");
      assert(await input.isHidden());
      assert.equal(await p.evaluate(() => sent.length), before + 1);
      await control.click();
      await input.fill("timeout");
      await p.click("#options .primary");
      await p.clock.fastForward(66_000);
      assert.match(await p.innerText("#error"), /请求超时/);
      assert.equal(await p.evaluate(() => pending.size), 0);
      continue;
    }
    assert.deepEqual(await p.evaluate(()=>sent.at(-1)), {action:"button",key:id});
  }
  assert(await p.locator("#requests [data-icon=toolwindow-pull-requests]").isVisible());
  await p.click("#scope");
  assert(await p.locator("#options [aria-pressed=true] [data-icon=check]").isVisible());
  await p.getByText("全部合并请求").click();
  await p.click("#filters button");
  await p.getByText("Alex",{exact:false}).last().click();
  await p.fill("#options input","Sam");
  await p.getByText("Sam").click();
  await p.screenshot({path:"target/inbox.png"});
  await p.click("#options .primary");
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"apply",key:["a","b"]});
  await p.click(".inbox-more");
  assert.equal(await p.evaluate(()=>sent.at(-1).key),"openidea.loadMore");
  await p.click("#requests button:first-child");
  assert.equal(await p.evaluate(()=>sent.at(-1).key),"mr:1:3");
  const rows = [{key:"mr:1:3",label:"!3 Review",detail:"Alex"},{key:"mr:1:4",label:"!4 Update",detail:"Sam"}];
  const showRows = (rows, selected) => p.evaluate(
    review => receive(JSON.stringify({event:"updated",review})), {rows,selected,toolbar:[]});
  const select = key => p.evaluate(selected => receive(JSON.stringify({event:"selection",selected})), key);
  const pressed = p.locator("#requests [aria-pressed=true]");
  await showRows(rows, "mr:1:3");
  assert.match(await pressed.innerText(), /!3 Review/);
  await p.locator("#requests button").first().focus();
  await select("mr:1:4");
  assert.match(await pressed.innerText(), /!4 Update/);
  assert.equal(await p.locator("#requests button:focus").count(), 1);
  await select("mr:1:3");
  assert.match(await pressed.innerText(), /!3 Review/);
  await showRows(rows.slice(1), "mr:1:3");
  assert.equal(await pressed.count(), 0);
  await showRows(rows, "mr:1:3");
  assert.match(await pressed.innerText(), /!3 Review/);
  await select(null);
  assert.equal(await pressed.count(), 0);

  assert.equal(await p.evaluate(async () => {
    const post = openidea.postMessage;
    try {
      openidea.postMessage = () => { throw new Error("disconnected"); };
      await request("load");
    } catch (error) {
      if (error.message !== "disconnected") throw error;
      return pending.size;
    } finally {
      openidea.postMessage = post;
    }
  }), 0);

  await p.evaluate(() => {
    receive(JSON.stringify({event:"updated", review:{rows:[], toolbar:[
      {id:"login", label:"登录云效", enabled:true},
    ]}}));
    openidea.postMessage = text => {
      const {id} = JSON.parse(text);
      window.finishLogin = () => receive(JSON.stringify({id, data:{review:{rows:[],toolbar:[],status:"Connected"}}}));
    };
  });
  await p.getByRole("button", {name:"登录云效"}).click();
  await p.clock.fastForward(120_000);
  assert.equal(await p.getAttribute("body","aria-busy"), "true");
  assert.equal(await p.innerText("#error"), "");
  await p.evaluate(() => finishLogin());
  assert.equal(await p.innerText("#summary"), "Connected");
  await p.close();
}

try {
  await inbox();
  await embeddedReview();
  await commentLine();
  await dropdownHeights();
  await descriptionTemplates();
  await creation();
  await versionMenus();
  await mergedCommitCount();
  await detail();
  await collaboration();
  await requestOverview();
  assert.deepEqual(errors, []);
  console.log("Inbox, creation and detail interactions passed");
} finally {
  await browser.close();
}
