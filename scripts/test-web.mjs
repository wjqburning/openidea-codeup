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
      description: {}, reviewers: [], labels: [], files: [], count: 0, comments: 0, unresolved: 0,
      versions: [{ id: "base", sha: "a".repeat(40), version: 1, source: false }, { id: "one", sha: "b".repeat(40), version: 1, source: true },
        { id: "two", sha: "c".repeat(40), version: 2, source: true }],
      base: true, left: "base", right: "two", canMerge: true, fastForward: true, canReject: true,
    };
    if (versions) {
      overview.versions = versions;
      overview.right = "three";
    }
    let revision = 1;
    window.sent = [];
    window.openidea = {
      tab: {
        get: async () => ({ params: JSON.stringify({ locale, sample: false }) }),
        onChange() {},
        review: async (slot, revision) => { window.review = slot && { revision, panel: slot.parentElement.id }; },
      },
      onMessage: listener => { window.receive = listener; },
      postMessage(text) {
        const r = JSON.parse(text);
        window.sent.push(r);
        const reply = data => window.receive(JSON.stringify({ id: r.id, data }));
        switch (r.action) {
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
          case "load": return reply({ revision, overview });
          case "compare":
            if (r.list) return reply({ revision, commits: 1, files: 2, rows: r.list === "commits" ? [commit] : [] });
            if (window.rejectComparison) return window.receive(JSON.stringify({ id: r.id, error: "Comparison failed" }));
            Object.assign(overview, { left: r.left, right: r.right, latest: r.left === "base" && r.right === (versions ? "three" : "two") });
            return reply({ revision: ++revision, overview });
          case "files": return reply({ revision });
          case "commit":
          case "stepThread": return reply({ revision: ++revision });
          case "commits": return reply([commit]);
          case "commitDetails": return reply({ message: "More information" });
          case "checks": window.finishChecks = () => reply({ tasks: [] }); return;
          case "activity":
            if (window.holdActivity) {
              window.finishActivity = () => reply([]);
              return;
            }
            return reply([{ author: "Alex", content: "Existing comment", resolved: false }]);
          case "attachedLabels": return reply([]);
          case "change": return reply({ cancelled: true });
          case "comment": return window.receive(JSON.stringify({ id: r.id, error: "Rejected test write" }));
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
  for (const height of [24, 40, 28]) {
    await page.evaluate(h => {
      for (const key of ["field", "button"]) {
        document.documentElement.style.setProperty("--openidea-" + key + "-height", h === 28 ? "" : h + "px");
      }
    }, height);
    for (const [selector, expected] of [[fields, height], [buttons, height], ["#back", 24]]) {
      const sizes = await page.locator(selector).evaluateAll(items => items.map(item => item.offsetHeight));
      assert.equal(sizes.length, selector.split(",").length);
      assert(sizes.every(size => size === expected), selector + " expected " + expected + ", saw " + sizes);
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
  assert.deepEqual(await shortcuts.locator("small").allTextContents(), Array(3).fill("来自云效官方推荐"));
  await p.click("#more-templates summary");
  const more = p.locator("#more-template-options button");
  assert.deepEqual(await more.allTextContents(), names.slice(3));
  assert(await more.last().isDisabled());
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "listTemplates")), false);
  await p.keyboard.press("Escape");
  assert(await more.first().isHidden());
  const markers = ["| 之前 | 之后", "* [ ] UT", "* [ ] Critical", "## 需求概括", "* [ ] 代码重构"];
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
  await p.evaluate(() => document.documentElement.style.setProperty("--openidea-field-height", "24px"));
  assert.equal((await p.locator("#source-head").boundingBox()).height, 24);
  await p.evaluate(() => document.documentElement.style.removeProperty("--openidea-field-height"));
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
  await p.waitForSelector("#commit .native-review");
  assert.deepEqual(await p.evaluate(() => review), { revision: 2, panel: "commit" });
  await p.click(".commit-nav button");
  assert(await p.isVisible(".commit-details[open]"));
  await p.click("#tab-files");
  await p.waitForSelector("#files .native-review");
  assert.deepEqual(await p.evaluate(() => review), { revision: 1, panel: "files" });
  await p.setViewportSize({ width: 635, height: 660 });
  await p.click("#target-picker summary");
  await p.waitForSelector("#target-picker .option");
  await p.waitForFunction(() => {
    const menu = document.querySelector("#target-picker .picker-menu").getBoundingClientRect();
    const slot = document.querySelector("#files .native-review").getBoundingClientRect();
    return slot.height > 0 && slot.top >= menu.bottom;
  });
  await p.keyboard.press("Escape");
  await p.waitForFunction(() => !document.querySelector("#files .native-review").style.marginTop);
  const filePanel = p.locator("#files .native-review");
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
    assert.deepEqual(await menu.locator("button").evaluateAll(items => items.map(b => b.firstChild.textContent)), expected);
    assert.equal(await menu.locator("[aria-selected=true]").count(), 1);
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

async function detail() {
  const p = await open("mr-detail");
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
  assert.equal(await p.evaluate(() => sent.find(r => r.action === "comment").patch), "two");
  assert.equal(await p.inputValue("#content"), "Second patch");
  await tab("files");
  const diffBox = await p.locator("#native").boundingBox();
  await p.click("#left");
  const menuBox = await p.locator("#left-options").boundingBox();
  assert(menuBox.y >= 0 && menuBox.y + menuBox.height <= diffBox.y);
  assert.deepEqual(await p.locator("#native").boundingBox(), diffBox);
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
  assert(await p.isVisible("#native"));
  await p.keyboard.press("Escape");
  await p.evaluate(() => receive(JSON.stringify({
    event: "discussionChanged", revision: review.revision, comments: 1, unresolved: 1,
  })));
  assert.equal(await p.textContent("#pending-count"), "1");
  await p.evaluate(() => receive(JSON.stringify({
    event: "discussionChanged", revision: review.revision - 1, comments: 0, unresolved: 0,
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
  const positions = () => p.locator("#nav, #comparison, #native").evaluateAll(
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

try {
  await dropdownHeights();
  await descriptionTemplates();
  await creation();
  await versionMenus();
  await detail();
  assert.deepEqual(errors, []);
  console.log("Creation and detail interactions passed");
} finally {
  await browser.close();
}
