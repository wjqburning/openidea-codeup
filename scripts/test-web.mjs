// Run with Node and the matching OpenIDEA checkout's Playwright installation.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const requireHost = createRequire(resolve(process.argv[2] || "../openidea", "package.json"));
const { chromium } = requireHost("@playwright/test");
const browser = await chromium.launch({ channel: "chrome" });
const errors = [];

async function open(name, locale = "en", versions, source, visible = true, currentBranch) {
  const page = await browser.newPage();
  page.setDefaultTimeout(4000);
  page.on("pageerror", error => errors.push(error.stack));
  await page.addInitScript(({ locale, versions, source, visible, currentBranch }) => {
    const commit = { id: "a".repeat(40), authorName: "Alex", title: "Add receipt", canOpen: true, hasMessage: true };
    const overview = {
      title: "Review receipt", number: 1, author: "Alex", source: "feature", target: "main",
      active: true, canEditMetadata: true, state: "UNDER_REVIEW", stateLabel: "In review", latest: true,
      description: {}, reviewers: [], tree: { files: [], count: 0 }, comments: 0, unresolved: 0,
      versions: [{ id: "base", sha: "a".repeat(40), version: 1, source: false }, { id: "one", sha: "b".repeat(40), version: 1, source: true },
        { id: "two", sha: "c".repeat(40), version: 2, source: true }],
      sameRepo: true, canReviewWorktree: true, base: true, left: "base", right: "two", canMerge: true, fastForward: true, canReject: true, canApprove: true,
    };
    for (const patch of overview.versions) {
      const side = patch.source ? ["Source", "源"] : ["Target", "目标"];
      patch.label = side[locale.startsWith("zh") ? 1 : 0] + " v" + patch.version + " · " + patch.sha.slice(0, 8);
    }
    if (versions) {
      overview.versions = versions;
      overview.right = "three";
    }
    let revision = 1;
    window.sent = [];
    window.mounts = [];
    window.openidea = {
      tab: {
        get: async () => ({ params: JSON.stringify({ locale, source, currentBranch, window: [1,2,3,4] }), visible }),
        onChange(handler) { window.tabChanged = handler; },
        async close() { window.tabClosed = true; },
        async review(slot, revision, key) {
          if (slot === null) return void window.mounts.push(null);
          if (slot.childNodes.length || !slot.isConnected || !slot.clientWidth || !slot.clientHeight) {
            throw new Error("Invalid native review slot");
          }
          window.mounts.push([slot.id || slot.parentElement.id, revision, key ?? null]);
        },
      },
      onMessage: listener => { window.receive = listener; },
      postMessage(text) {
        const r = JSON.parse(text);
        window.sent.push(r);
        const reply = data => window.receive(JSON.stringify({ id: r.id, data }));
        if (window.reclaimed === r.action) {
          window.reclaimed = null;
          return window.receive(JSON.stringify({ id: r.id, restore: true }));
        }
        const picker = r.action === "picker" ? r.picker : r;
        if (picker?.action === "reviewerPage") {
          if (window.failMembers) {
            window.failMembers = false;
            return window.receive(JSON.stringify({id:r.id,error:"Members unavailable"}));
          }
          if (window.memberPage) return reply(window.memberPage(picker.query));
          const rows = ["Alex", "Lin", "Sam"].map(name => ({ id: name.toLowerCase(), name }));
          rows[0].username = "aliyun_ram:alex_1";
          return reply({ viewer:"alex", rows: rows.filter(row => row.id.includes(picker.query.toLowerCase())), more: false });
        }
        switch (r.action) {
          case "review": {
            const { kind, key, event } = r.command;
            if (kind === "lineOptions") return reply({left:"old",right:"new"});
            if (kind === "open") return reply(null);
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
              if (kind === "reply" && window.failAfterReply) return reply({rows:[],toolbar:[]});
              if (kind === "select") window.selectedThread = key;
              if (kind === "button" && ["resolve", "reopen"].includes(r.command.id)) {
                window.threadResolved = r.command.id === "resolve";
                window.selectedThread = window.threadResolved ? "thread:resolved" : "thread:sample";
              }
              const thread = window.threadResolved ? "thread:resolved" : "thread:sample";
              const rows = [{ key: thread, label: "L2  Check the total", parent: null, path: "src/a.rs" }];
              if (window.withGeneral) rows.unshift({ key: "thread:general", label: "General question", parent: null });
              const selected = window.selectedThread || rows[0].key;
              return reply({
                discussion: true, selected, rows, side: "right", line: 2, transcript: "Check the total",
                toolbar: selected === thread ? [
                  {id:"open-line", label:"Go to comment line"}, {id:"reply",label:"Reply"},
                  window.threadResolved ? {id:"reopen",label:"Reopen"} : {id:"resolve",label:"Resolve"},
                ] : [],
              });
            }
            const rows = [{ key: "src", label: "src", parent: null, expandable:true, expanded:!window.collapsed },
              ...["a.rs","b.rs"].map(key => ({key, parent:"src", path:"src/" + key, label:key, status:"modified", detail:"+2 −1"}))];
            return reply({rows, selected:window.nativeSelection, toolbar:[{id:"add-line-comment"}], status:"2 files"});
          }
          case "description": return reply(window.rawDescription ?? "**Receipt**");
          case "knownWorkItems": return reply(Object.keys(window.linkedItems || {}));
          case "linkedItem": return reply(window.linkedItems[r.itemId]);
          case "worktreeStatus": return reply(!!window.existingWorktree);
          case "checkDuplicate": return reply(window.duplicate || {partial:false});
          case "openExisting":
          case "reviewWorktree":
          case "archive":
          case "localCompare":
          case "web": return reply(null);
          case "picker":
            if (r.picker.action === "labels") return reply({ rows: [
              { id: "bug", name: "Bug", color: "#006AD4" },
              { id: "fix", name: "Improvement", color: "#2FA6A4" },
            ] });
            if (r.picker.action === "workItem") return reply({ id: r.picker.query, subject: "Receipt" });
            if (r.picker.action === "projects" || r.picker.action === "projectWorkItems") return reply({ rows: [] });
            throw new Error("Unexpected picker " + r.picker.action);
          case "workItemRelation": return reply({ relation: r.itemId === "fresh" ? null : "link" });
          case "drafts": return reply(window.myDrafts || []);
          case "editComment": return reply({ saved: true });
          case "selectBranch":
            if (window.holdSelection) {
              window.rejectSelection = () => window.receive(JSON.stringify({ id:r.id, error:"Branch changed" }));
              return;
            }
            return reply(null);
          case "branches": {
            if (currentBranch && r.query === currentBranch) {
              return window.receive(JSON.stringify({id:r.id,error:"Current branch unavailable"}));
            }
            if (window.branchSearch) return window.branchSearch(r, reply);
            const rows = [{ name: "main", defaultBranch: true }, { name: "feature", commit }];
            return reply({ rows: rows.filter(row => row.name.includes(r.query)) });
          }
          case "recentReviewers": return reply([]);
          case "projects": return reply({ rows: [{ id: "one", name: "Payments", customCode: "PAY" }] });
          case "projectWorkItems":
            return reply({ rows: [{ id: "two", subject: "Receipt", assignedTo: { name: "Alex" } }] });
          case "labels": return reply({ rows: [{ name: "Bug", id: "bug", description: "Needs a fix" }] });
          case "templateText":
            if (window.holdTemplate) {
              window.finishTemplate = () => reply({ text: "Repository checklist" });
              return;
            }
            return reply({ text: "Repository checklist" });
          case "listTemplates":
            return reply({ reference: "main", files: [{ path: ".aliyun/PULL_REQUEST_TEMPLATE/Checklist.md" }] });
          case "commitNotes": window.finishNotes = () => reply({ text: "- Fix receipt" }); return;
          case "markdown": window.finishPreview = () => reply({ html: "<p>Preview</p>" }); return;
          case "workItem": return reply({ id: r.query, subject: "Receipt" });
          case "previewCommit": return reply({ revision: 2 });
          case "load":
            if (window.failLoad) {
              window.failLoad = false;
              return window.receive(JSON.stringify({ id:r.id, error:"HTTP 503" }));
            }
            if (sessionStorage.getItem("detached")) {
              sessionStorage.removeItem("detached");
              return window.receive(JSON.stringify({id: r.id, error: "Reopen from list"}));
            }
            Object.assign(overview, window.updates);
            if (window.myActivity) overview.comments = window.myActivity.length;
            const remount = JSON.parse(sessionStorage.getItem("remount"));
            sessionStorage.removeItem("remount");
            const destination = JSON.parse(sessionStorage.getItem("destination"));
            sessionStorage.removeItem("destination");
            if (destination?.tree) overview.tree = destination.tree;
            const loaded = { revision, remount, ...destination, overview: { ...overview, tree: null } };
            if (window.holdLoad) {
              window.holdLoad = false;
              window.finishLoad = () => reply(loaded);
              return;
            }
            return reply(loaded);
          case "fileTree": {
            if (window.rejectTree) return window.receive(JSON.stringify({ id: r.id, error: "Data exceeds Codeup's size limit (HTTP 413)" }));
            const tree = overview.tree;
            if (window.holdTree) window.finishTree = () => reply(tree);
            else reply(tree);
            return;
          }
          case "compare":
            if (r.list) return reply({ revision, commits: 1, files: 2, rows: r.list === "commits" ? [commit] : [] });
            if (window.holdComparison) {
              window.holdComparison = false;
              window.finishComparison = () => window.receive(JSON.stringify({ id: r.id, error: "Stale comparison" }));
              return;
            }
            if (window.rejectComparison) return window.receive(JSON.stringify({ id: r.id, error: "Comparison failed" }));
            Object.assign(overview, { left: r.left, right: r.right, latest: r.left === "base" && r.right === (versions ? "three" : "two") });
            return reply({ revision: ++revision, overview });
          case "comments": window.discussion = true; return reply({ revision: ++revision });
          case "files": window.discussion = false; return reply({ revision, comparisonPrefix: `42:${revision}:` });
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
          case "copySha":
            if (window.blockCopy) return window.receive(JSON.stringify({ id: r.id, error: "Clipboard denied" }));
            return reply(null);
          case "localForm":
            if (sessionStorage.failRead) return window.receive(JSON.stringify({id:r.id,error:"Storage unavailable"}));
            return reply(sessionStorage.expired ? {expired:true} : JSON.parse(sessionStorage.getItem("localForm")));
          case "saveForm": {
            if (window.failSave) return window.receive(JSON.stringify({id:r.id,error:"Draft changed"}));
            const save = () => { sessionStorage.setItem("localForm",JSON.stringify(r.form)); reply(null); };
            if (!window.holdSave) return save();
            window.holdSave = false;
            window.finishSave = save;
            return;
          }
          case "sourceExists": return reply(!window.sourceGone);
          case "saveReading":
            if (r.update.kind === "mark" && window.holdMark) {
              window.finishMark = () => reply(null);
              return;
            }
            return reply(null);
          case "jumpLine":
            if (r.line === 999) return window.receive(JSON.stringify({id:r.id,error:"Line outside file"}));
            return reply(null);
          case "editorComment":
          case "jumpComment":
          case "copyReference": return reply(null);
          case "checkSource": return reply(null);
          case "openCheck": return reply(null);
          case "checks": if (window.checkReport) return reply(window.checkReport);
            window.finishChecks = () => reply({ tasks: [] }); return;
          case "activity":
            if (window.holdActivity) {
              window.finishActivity = () => reply([]);
              return;
            }
            return reply(window.myActivity || [{ author: "Alex", content: "Existing comment", resolved: false }]);
          case "attachedLabels": return reply(window.attached || []);
          case "change":
            if (r.change.kind === "reviewers" && window.holdReviewers) {
              window.finishReviewers = saved => {
                delete window.finishReviewers;
                if (!saved) return window.receive(JSON.stringify({ id: r.id, error: "Reviewer update rejected" }));
                window.updates.reviewers = r.change.ids.map(userId => ({
                  userId, name: userId[0].toUpperCase() + userId.slice(1),
                }));
                reply({ saved });
              };
              return;
            }
            return reply({ cancelled: true });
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
  }, { locale, versions, source, visible, currentBranch });
  await page.goto(new URL("../plugin/web/" + name + ".html", import.meta.url).href);
  return page;
}

async function controlSizes(page, name) {
  const fields = name === "create-mr" ? "#source-picker, #target-picker, .title-input, #work-item"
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

async function sharedMrControls() {
  const sizes = [];
  for (const name of ["create-mr", "mr-detail"]) {
    const p = await open(name);
    const create = name === "create-mr";
    const first = create ? "#tab-info" : "#tab-overview";
    const next = create ? "#tab-commits" : "#tab-files";
    await p.press(first, "ArrowRight");
    await p.waitForSelector(next + "[aria-selected=true]");
    await p.keyboard.press("Home");
    await p.waitForSelector(first + "[aria-selected=true]");
    assert.equal(await p.locator(".tabs [tabindex='0']").count(), 1);
    const anchor = create ? "#templates summary" : "#more";
    await p.press(anchor, "ArrowDown");
    const menu = create ? "#templates .picker-menu" : "#more-options";
    await p.waitForSelector(menu + " button:focus");
    if (!create) {
      assert(await p.isVisible("#web"));
      assert(await p.isVisible("#download"));
      assert.equal(await p.locator("#local-compare, #review-worktree, #timings, #generate, #ai-section").count(), 0);
      assert(!await p.evaluate(() => sent.some(r => r.action === "worktreeStatus")));
    }
    await p.keyboard.press("End");
    await p.keyboard.press("Escape");
    assert(await p.isHidden(menu));
    assert(await p.locator(anchor).evaluate(el => el === document.activeElement));
    if (!create) {
      for (const [index, file] of ["patch", "diff"].entries()) {
        await p.click("#more");
        await p.click("#download");
        const files = p.locator("#operation-content button");
        assert.deepEqual(await files.allTextContents(), ["Patch archive", "Diff archive"]);
        assert.doesNotMatch(await p.innerText("#operation-content"), /git (fetch|pull|checkout)/);
        await files.nth(index).click();
        assert.equal(await p.evaluate(() => sent.filter(r => r.action === "archive").at(-1).file), file);
      }
      await p.click("#more");
      await p.click("#web");
      assert.equal(await p.evaluate(() => sent.at(-1).action), "web");
      await p.press("#source-ref", "ArrowDown");
      await p.waitForSelector("#source-copy:focus");
      assert(await p.isVisible("#source-compare"));
      assert(await p.isVisible("#source-worktree"));
      await p.click("#source-worktree");
      const [worktree] = await p.evaluate(() => sent.filter(r => r.action === "reviewWorktree"));
      assert.equal(worktree.revision, 1);
      assert(!("path" in worktree || "sha" in worktree));
      await p.click("#source-ref");
      await p.click("#source-compare");
      assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "localCompare").map(r => r.revision)), [1]);
    }

    await p.press("#label-picker .add-choice", "ArrowDown");
    await p.waitForSelector("#label-menu .option");
    sizes.push(await p.locator("#label-menu .search-box").evaluate(el => [el.offsetWidth, el.offsetHeight]));
    await p.keyboard.press("ArrowDown");
    assert(await p.isVisible("#label-menu input[type=checkbox]:focus"));
    await p.keyboard.press("Escape");
    assert(await p.isHidden("#label-menu"));

    if (create) {
      const box = p.locator(".description-editor");
      const height = (await box.boundingBox()).height;
      await p.click("#preview-description");
      assert.equal((await box.boundingBox()).height, height);
      await p.click("#preview-description");
    } else {
      await p.click("#edit-title");
    }
    const title = p.locator(create ? "#title" : ".heading .inline-edit input");
    for (const length of [256, 257]) {
      await title.fill("😀".repeat(length));
      assert.equal([...(await title.inputValue())].length, length);
      assert.equal(await title.evaluate(el => el.checkValidity()), length === 256);
    }
    await p.close();
  }
  assert.deepEqual(sizes[0], sizes[1]);
}

async function dropdownHeights() {
  for (const [name, menus] of [
    ["create-mr", [
      ["#source-picker", "#source-options .option"],
      ["#target-picker", "#target-options .option"],
      ["#templates summary", "#repository-templates button"],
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

async function memberProfiles() {
  const p = await open("create-mr", "zh-CN");
  await p.evaluate(() => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 48;
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = "#3471cb";
    ctx.fillRect(0, 0, 48, 48);
    ctx.fillStyle = "#fff";
    for (const [y, radius] of [[17, 9], [47, 17]]) {
      ctx.beginPath();
      ctx.arc(24, y, radius, 0, Math.PI * 2);
      ctx.fill();
    }
    const avatar = canvas.toDataURL();
    const repo = [
      {id:"one", name:"小林", username:"aliyun_ram:lin_123", accessLevel:30, avatar:"https://example.invalid/avatar"},
      {id:"two", name:"王宁", username:"aliyun_ram:ning_456", avatar},
      {id:"three", name:"王宁", email:"other@example.test"},
      {id:"four", name:"阿明", avatar:"data:image/png;base64,broken"},
    ];
    window.memberPage = query => ({viewer:"one", more:false, rows:!query ? repo :
      query === "王宁" ? [{id:"two", name:"王宁", email:"ning@example.test"}] : []});
  });
  await p.click("#reviewer-picker .add-choice");
  const menu = p.locator("#add-reviewers");
  const one = menu.locator("[data-id=one]"), two = menu.locator("[data-id=two]");
  await one.waitFor();
  assert.equal(await one.locator("small").count(), 0);
  assert.equal(await one.locator(".member-self").innerText(), "我");
  assert.equal(await one.getAttribute("title"), "小林\naliyun_ram:lin_123\n开发者");
  assert.equal(await one.locator("img").count(), 0);
  assert.equal(await one.locator(".author-avatar").innerText(), "小林");
  await two.locator(".author-avatar img").waitFor();
  assert.equal(await two.locator("small").innerText(), "ning_456");
  assert(await two.locator("small").isVisible());
  assert.equal(await menu.locator("[data-id=three] small").innerText(), "other@example.test");
  assert.equal(await menu.locator("[data-id=four] .author-avatar").innerText(), "阿明");
  await menu.screenshot({path:"target/member-picker.png"});
  const search = menu.getByRole("combobox");
  await search.fill("lin_123");
  assert.equal(await menu.getByRole("option").count(), 1);
  assert(!(await one.innerText()).includes("lin_123"));
  await search.fill("other@example.test");
  assert.equal(await menu.getByRole("option").count(), 1);
  assert.equal(await menu.getByRole("option").getAttribute("data-id"), "three");
  await search.fill("王宁");
  await two.getByText("ning@example.test", {exact:true}).waitFor();
  assert.equal(await two.getAttribute("title"), "王宁\nning@example.test\naliyun_ram:ning_456");
  await two.click();
  await search.fill("");
  await menu.locator(".primary").click();
  assert.equal(await p.innerText("#selected-reviewers"), "王宁");
  await p.click("#manage-reviewers");
  const saved = p.locator("#reviewer-menu [data-id=two]");
  await saved.waitFor();
  assert.equal(await saved.getAttribute("aria-selected"), "true");
  assert.equal(await saved.locator("small").innerText(), "ning@example.test");
  await p.close();
}

async function descriptionTemplates() {
  const p = await open("create-mr", "zh-CN");
  const names = ["标准模板", "详细模板", "缺陷描述模板", "功能开发模板", "优化改进模板"];
  const editor = p.locator("#description");
  await editor.waitFor();
  assert.equal(await p.locator("#template-shortcuts, #more-templates").count(), 0);
  assert(await p.isDisabled("#commit-notes"));
  const emptyHeight = (await editor.boundingBox()).height;
  await p.click("#reviewer-picker .add-choice");
  const additions = p.locator("#add-reviewers");
  await additions.locator("[data-id=alex]").waitFor();
  assert(await additions.locator(".primary").isDisabled());
  assert(await additions.getByRole("combobox").evaluate(input => document.activeElement === input));
  await additions.locator("[data-id=alex]").click();
  await additions.locator(".primary").click();
  await p.waitForSelector("#selected-reviewers .chip");
  await p.click("#reviewer-picker .add-choice");
  await additions.locator("[data-id=lin]").waitFor();
  assert.equal(await additions.locator("[data-id=alex]").count(), 0);
  await additions.locator(".member-selection button").click();
  assert.equal(await additions.locator(".member-selection span").innerText(), "已选 2 人");
  await additions.getByRole("button", {name:"关闭"}).click();
  assert(await additions.isHidden());
  assert.equal(await p.innerText("#selected-reviewers"), "Alex");
  const menu = p.locator("#reviewer-menu");
  await p.evaluate(() => { window.failMembers = true; });
  await p.click("#manage-reviewers");
  await menu.getByText("Members unavailable").waitFor();
  await menu.getByText("重试", {exact:true}).click();
  const search = menu.getByRole("combobox");
  await menu.locator("[data-id=sam]").waitFor();
  await search.fill("No such member");
  await menu.getByText("没有匹配结果").waitFor();
  await search.fill("");
  assert.equal(await menu.getByRole("option").count(), 3);
  assert.equal(await menu.locator(".choice-warning").innerText(), "");
  await menu.locator("[data-id=alex][aria-pressed=true]").waitFor();
  await menu.locator("input").fill("Lin");
  await menu.locator(".member-selection button").click();
  assert.equal(await menu.locator(".member-selection span").innerText(), "已选 2 人");
  await p.keyboard.press("Escape");
  assert.equal(await p.innerText("#selected-reviewers"), "Alex");
  await p.click("#manage-reviewers");
  await menu.locator(".member-selection button:enabled").click();
  assert.equal(await menu.locator(".member-selection span").innerText(), "已选 3 人");
  await p.screenshot({path:"target/reviewer-batch.png"});
  await menu.locator(".primary").click();
  assert.equal(await p.locator("#selected-reviewers .chip").count(), 3);
  await p.click("#manage-reviewers");
  await menu.locator('[data-id=""]:enabled').click();
  await menu.locator("[data-id=alex]").click();
  await menu.locator(".primary").click();
  assert.equal(await p.innerText("#selected-reviewers"), "Alex");
  await p.click("#selected-reviewers .chip");
  assert.equal(await p.locator("#selected-reviewers .chip").count(), 0);
  const options = p.locator("#built-in-templates button");
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "listTemplates")), false);
  await p.click("#templates summary");
  await p.waitForSelector("#repository-templates button");
  assert.deepEqual(await options.allTextContents(), names);
  await p.screenshot({path:"target/description-templates.png"});
  await p.keyboard.press("Escape");
  assert(await options.first().isHidden());
  const markers = ["| 操作 | 预期 | 实测 |", "- [ ] 已覆盖异常输入与失败恢复", "## 最小复现", "## 用户场景", "## 效果对照"];
  for (const [index, marker] of markers.entries()) {
    await editor.fill("");
    await p.click("#templates summary");
    await options.nth(index).click();
    const body = await editor.inputValue();
    assert(body.startsWith("\n## ") && body.includes(marker) && body.includes("<!--"), names[index]);
    assert.equal((await editor.boundingBox()).height, emptyHeight);
    await editor.fill("Draft");
    await editor.press("Home");
    await p.click("#templates summary");
    assert.deepEqual(await options.allTextContents(), names);
    await options.nth(index).click();
    assert.equal(await editor.inputValue(), "Draft" + body);
    assert(await options.first().isHidden());
  }
  await editor.fill("");
  await p.click("#templates summary");
  await p.click("#repository-templates button");
  assert.equal(await editor.inputValue(), "Repository checklist");
  await p.click("#source-picker");
  await p.getByRole("option", { name: "feature", exact: true }).click();
  await p.waitForFunction(() => document.querySelector("#source-value").textContent === "feature");
  await editor.fill("");
  assert.equal(await p.evaluate(() => sent.filter(r => r.action === "listTemplates").length), 1);
  await p.click("#commit-notes");
  await p.evaluate(() => finishNotes());
  assert.match(await editor.inputValue(), /Fix receipt/);
  await p.close();
}

async function branchCreation() {
  const source = { name: "fix/price-format", commit: { id: "b".repeat(40), title: "Fix receipt totals" } };
  const p = await open("create-mr", "en", undefined, source);
  await p.waitForFunction(() => document.querySelector("#target-value").textContent === "main");
  assert.equal(await p.textContent("#source-value"), source.name);
  assert.equal(await p.inputValue("#title"), source.commit.title);
  assert(await p.evaluate(() => sent.some(r => r.action === "compare" && r.source === "fix/price-format" && r.target === "main")));
  await p.locator("#branches").screenshot({ path: "target/branch-source.png" });
  await p.close();

  const same = await open("create-mr", "en", undefined, { name: "main" });
  await same.waitForFunction(() => sent.some(r => r.action === "branches"));
  assert.equal(await same.textContent("#source-value"), "main");
  assert.notEqual(await same.textContent("#target-value"), "main");
  assert(!await same.evaluate(() => sent.some(r => ["submit", "compare"].includes(r.action))));
  await same.close();

  const missing = await open("create-mr", "en", undefined, undefined, true, "feature/not-on-first-page");
  await missing.waitForFunction(() => sent.some(r => r.query === "feature/not-on-first-page"));
  assert.equal(await missing.textContent("#target-value"), "main");
  assert(!await missing.evaluate(() => sent.some(r => ["compare", "submit"].includes(r.action))));
  await missing.close();
}

async function branchDropdown() {
  const p = await open("create-mr", "zh-CN");
  await p.waitForFunction(() => document.querySelector("#target-value").textContent === "main");
  await p.evaluate(() => {
    window.branchSearch = ({query, id, page}, reply) => {
      if (query === "old") {
        window.finishOld = () => reply({rows:[{name:"old"}]});
        return;
      }
      if (query === "fail" && !window.retried) {
        window.retried = true;
        return receive(JSON.stringify({id, error:"Branch search failed"}));
      }
      if (query === "repeat") {
        const rows = [{ name:"repeat/fix" }];
        return reply(page < 3 ? { rows, more:true } : { rows:[{ name:"repeat/end" }] });
      }
      if (query === "more") {
        const rows = Array.from({length:20}, (_, i) => ({name:"more/" + i}));
        return reply(page === 1 ? {rows,more:true} : {rows:[rows[19],{name:"more/end"}]});
      }
      const rows = [{name:"main",defaultBranch:true},{name:"feature/checkout"},{name:"fix/price-format"},{name:"release"}];
      reply({rows:rows.filter(row => row.name.includes(query) || query === "fail")});
    };
  });
  const menu = p.locator("#target-menu");
  const search = menu.getByRole("combobox");
  await p.click("#target-picker");
  await menu.locator('[aria-selected="true"] [data-icon="check"]').waitFor();
  assert.equal(await menu.locator(".branch-tag").innerText(), "默认");
  assert(await search.evaluate(input => input === document.activeElement));
  const box = await menu.boundingBox();
  const anchor = await p.locator("#target-picker").boundingBox();
  assert.equal(box.width, 380);
  assert(Math.abs(box.x - anchor.x) < 1 && Math.abs(box.y - anchor.y - anchor.height - 4) < 1);
  await p.screenshot({path:"target/branch-dropdown.png",clip:{x:0,y:0,width:900,height:398}});
  await search.fill("old");
  await p.waitForFunction(() => window.finishOld);
  assert.deepEqual(await menu.boundingBox(), box);
  assert.equal(await menu.getByRole("option").count(), 0);
  await search.fill("fix/");
  await menu.getByText("fix/price-format").waitFor();
  await p.evaluate(() => finishOld());
  assert.deepEqual(await menu.locator("[role=option] .ellipsis").allTextContents(), ["fix/price-format"]);
  await search.fill("missing");
  await menu.getByText("没有匹配结果").waitFor();
  await search.fill("fail");
  await menu.getByText("重试").click();
  await menu.getByText("release").waitFor();
  await search.fill("more");
  await menu.getByText("more/19").scrollIntoViewIfNeeded();
  await menu.getByText("more/end").waitFor();
  assert.equal(await menu.getByRole("option").count(), 21);
  await search.fill("repeat");
  const more = menu.getByText("加载更多", {exact:true});
  await more.waitFor();
  assert.equal(await menu.getByRole("option").count(), 1);
  assert.deepEqual(await p.evaluate(() => sent.filter(r=>r.query === "repeat").map(r=>r.page)), [1,2]);
  await more.click();
  await menu.getByText("repeat/end").waitFor();
  assert.equal(await menu.getByRole("option").count(), 2);
  await p.click("#title");
  assert(await menu.isHidden());
  assert.equal(await p.textContent("#target-value"), "main");
  await p.fill("#title", "My draft");
  const sourceBox = await p.locator("#source-picker").boundingBox();
  await p.mouse.move(sourceBox.x + 60, sourceBox.y + sourceBox.height + 82);
  await p.press("#source-picker", "ArrowDown");
  await p.waitForSelector("#source-options .highlight");
  assert.equal(await p.textContent("#source-options .highlight .ellipsis"), "main");
  await p.keyboard.press("ArrowDown");
  assert.equal(await p.textContent("#source-options .highlight .ellipsis"), "feature/checkout");
  await p.keyboard.press("Enter");
  await p.waitForFunction(() => document.querySelector("#source-value").textContent === "feature/checkout");
  assert.equal(await p.inputValue("#title"), "My draft");
  assert.equal(await p.evaluate(() => document.activeElement.id), "source-picker");
  await p.setViewportSize({ width: 340, height: 540 });
  await p.click("#target-picker");
  await menu.getByText("release").waitFor();
  const narrow = await menu.boundingBox();
  assert(narrow.x >= 0 && narrow.x + narrow.width <= 340 && narrow.y + narrow.height <= 540);
  await menu.getByText("release").click();
  assert.equal(await p.textContent("#target-value"), "release");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "selectBranch").map(r => r.name)), ["feature/checkout","release"]);
  await p.evaluate(() => { window.holdSelection = true; });
  await p.click("#target-picker");
  await menu.getByText("fix/price-format").click();
  for (const id of ["source-picker", "target-picker", "submit", "commit-notes"]) assert(await p.isDisabled("#" + id));
  await p.evaluate(() => rejectSelection());
  assert.equal(await p.innerText("#status"), "Branch changed");
  assert.equal(await p.innerText("#target-value"), "release");
  assert(await p.isEnabled("#target-picker"));
  assert.equal(await p.inputValue("#title"), "My draft");
  await p.close();
}

async function creation() {
  const p = await open("create-mr");
  await p.click("#source-picker");
  await p.getByRole("option", { name: "feature", exact: true }).click();
  await p.waitForFunction(() => document.querySelector("#source-value").textContent === "feature");
  await p.waitForSelector("#tab-files .count");
  await p.evaluate(() => document.documentElement.style.setProperty("--openidea-h-field", "24px"));
  assert.equal((await p.locator("#source-head").boundingBox()).height, 24);
  await p.evaluate(() => document.documentElement.style.removeProperty("--openidea-h-field"));
  await p.press("#title", "Enter");
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "submit")), false);
  const reviewerTop = () => p.locator("#reviewer-picker").evaluate(el => el.offsetTop);
  const top = await reviewerTop();
  await p.check("#ai-review");
  await p.waitForSelector("#conflict-status[data-state=unchecked] #retry-check");
  assert.equal(await reviewerTop(), top);
  assert(await p.isEnabled("#submit"));
  await p.click("#commit-notes");
  assert(await p.isDisabled("#submit"));
  assert.equal(await reviewerTop(), top);
  assert(await p.isHidden("#description-status"));
  await p.evaluate(() => finishNotes());
  assert.match(await p.inputValue("#description"), /Fix receipt/);
  assert(await p.isEnabled("#submit"));
  await p.evaluate(() => { window.holdTemplate = true; });
  await p.click("#templates summary");
  await p.click("#repository-templates button");
  assert(await p.isDisabled("#submit"));
  await p.evaluate(() => finishTemplate());
  assert.match(await p.inputValue("#description"), /Fix receipt[\s\S]*Repository checklist/);
  assert(await p.isEnabled("#submit"));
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
  await p.dblclick(".commit-details pre");
  await p.click(".commit-subject button");
  await p.waitForSelector("#commit .review-pane");
  assert.equal(await p.getAttribute("#commit .review-pane", "data-revision"), "2");
  assert.deepEqual(await p.evaluate(() => mounts.at(-1)), ["commit", 2, null]);
  await p.getByRole("button", { name: "Back to commits" }).click();
  assert(await p.isVisible("#tab-commits:focus"));
  assert(await p.isVisible(".commit-details[open]"));
  await p.dblclick(".commit-meta");
  await p.waitForSelector("#commit .review-pane");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "previewCommit").map(r => r.sha)), ["a".repeat(40), "a".repeat(40)]);
  await p.getByRole("button", { name: "Back to commits" }).click();
  await p.click("#tab-files");
  await p.waitForSelector("#files .review-pane");
  assert.equal(await p.getAttribute("#files .review-pane", "data-revision"), "1");
  assert.deepEqual(await p.evaluate(() => mounts.at(-1)), ["files", 1, null]);
  await p.click("#tab-commits");
  await p.click(".commit-subject button");
  await p.waitForFunction(() => mounts.at(-1)?.[0] === "commit");
  await p.click("#tab-files");
  assert.deepEqual(await p.evaluate(() => mounts.at(-1)), ["files", 1, null]);
  await p.setViewportSize({ width: 635, height: 660 });
  const panelBeforeMenu = await p.locator("#files .review-pane").boundingBox();
  assert.equal(await p.locator("#files > .text-action").count(), 0);
  await p.click("#target-picker");
  await p.waitForSelector("#target-options .option");
  assert.equal(await p.getAttribute("#target-picker", "aria-expanded"), "true");
  assert(await p.isVisible("#files .native-review"));
  const menu = await p.locator("#target-menu").boundingBox();
  assert(menu.y + menu.height <= panelBeforeMenu.y && menu.x + menu.width <= 635);
  await p.keyboard.press("Escape");
  await p.waitForSelector('#target-picker[aria-expanded="false"]');
  assert.equal(await p.innerText("#target-value"), "main");
  assert.deepEqual(await p.locator("#files .review-pane").boundingBox(), panelBeforeMenu);
  const filePanel = p.locator("#files .review-pane");
  const before = await filePanel.boundingBox();
  await p.click("#submit");
  assert(await p.isDisabled("#submit"));
  assert.deepEqual(await filePanel.boundingBox(), before);
  assert.equal(await p.evaluate(() => sent.find(r => r.action === "submit").draft.ai_review), true);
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
  await p.evaluate(() => { window.rejectComparison = false; window.holdComparison = true; });
  await options("right", ["版本3", "版本2", "版本1"]);
  await right.getByRole("option", { name: /版本2/ }).click();
  await p.waitForFunction(() => !!window.finishComparison);
  await p.click("#right");
  await right.getByRole("option", { name: /版本3/ }).click();
  await p.waitForFunction(() => !document.body.hasAttribute("aria-busy"));
  await p.evaluate(() => finishComparison());
  assert.equal(await p.innerText("#right"), "版本3");
  assert(await p.isHidden("#notice"));
  await p.close();
}

async function externalFileNavigation() {
  const p = await open("mr-detail");
  const tree = {count:1,files:[{parent:null,key:"a",label:"cart.ts",file:{path:"src/cart.ts",status:"modified"}}]};
  const target = {path:"src/cart.ts",side:"right",line:2};
  const openFile = async target => {
    await p.evaluate(({tree,target}) => {
      sessionStorage.destination = JSON.stringify({destination:"files",target,tree});
      sessionStorage.remount = JSON.stringify({page:"overview"});
    }, {tree,target});
    await p.reload();
  };
  await openFile({path:"missing.ts"});
  await p.waitForSelector("#notice:has-text('File not found')");
  assert(await p.isVisible("#overview"));
  assert(await p.evaluate(() => ["drafts","commits"].every(action => sent.some(r => r.action === action))));
  await openFile({...target,line:999});
  await p.waitForSelector("#notice:has-text('Line outside file')");
  assert(await p.isVisible("#compose-line"));
  assert(await p.evaluate(() => ["drafts","commits"].every(action => sent.some(r => r.action === action))));
  await p.evaluate(() => compare("base","one"));
  await p.waitForFunction(() => !busy && current.right === "one");
  await p.evaluate(target => {
    window.updates = {latest:true,base:true,left:"base",right:"two"};
    $("operation").showModal();
    onTabEvent({event:"navigate",page:"commits"});
    onTabEvent({event:"navigate",page:"files",target});
  },target);
  assert.equal(await p.evaluate(() => current.right),"one");
  await p.evaluate(() => $("operation").close());
  await p.waitForFunction(() => !busy && sent.some(r => r.action === "jumpLine" && r.line === 2));
  assert.equal(await p.evaluate(() => current.right),"two");
  assert.equal(await p.evaluate(() => sent.filter(r => r.action === "jumpLine").length),2);
  await p.evaluate(() => { window.rejectTree = true; return onTabEvent({event:"navigate",page:"files",target:{path:"src/cart.ts"}}); });
  await p.waitForSelector("#file-error:has-text('413')");
  assert(!await p.isVisible("#notice"));
  await p.close();
}

async function confirmedWriteRefresh() {
  const p = await open("mr-detail");
  await p.waitForSelector("#title:has-text('Review receipt')");
  const changed = () => p.evaluate(() => receive(JSON.stringify({event:"mrChanged"})));
  const loads = () => p.evaluate(() => sent.filter(r => r.action === "load").length);
  await p.click("#draft-panel summary");
  await p.waitForSelector("#draft-list:has-text('No draft comments')");
  await p.evaluate(() => {
    window.myDrafts = [{author:"Alex",mine:true,key:"draft",content:"Private draft"}];
    receive(JSON.stringify({event:"mrChanged"}));
    receive(JSON.stringify({event:"mrChanged"}));
  });
  await p.waitForSelector("#draft-list .comment");
  assert.equal(await loads(), 2);
  await p.click("#edit-title");
  await p.fill(".inline-edit input", "Do not replace");
  await p.evaluate(() => { window.myDrafts = []; });
  await changed();
  await p.waitForTimeout(220);
  assert.equal(await p.inputValue(".inline-edit input"), "Do not replace");
  assert.equal(await loads(), 2);
  await p.press(".inline-edit input", "Escape");
  await p.waitForSelector("#draft-shortcut:has-text('0')");
  assert.equal(await loads(), 3);
  await p.fill("#content", "Unsent text");
  await changed();
  await p.waitForTimeout(220);
  assert.equal(await loads(), 3);
  await p.evaluate(() => tabChanged({visible:false}));
  await p.fill("#content", "");
  await p.evaluate(() => { window.updates = {title:"Published elsewhere"}; });
  await changed();
  await p.waitForTimeout(220);
  assert.equal(await loads(), 3);
  await p.evaluate(() => tabChanged({visible:true}));
  await p.waitForSelector("#title:has-text('Published elsewhere')");
  assert.equal(await loads(), 4);
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "probe")), false);
  await p.evaluate(() => {
    window.failLoad = true;
    window.myDrafts = [{author:"Alex",mine:true,key:"new",content:"Retry this read"}];
  });
  await changed();
  await p.waitForSelector("#notice:has-text('503') button");
  await p.waitForTimeout(320);
  assert.equal(await loads(),5);
  await p.evaluate(() => { tabChanged({visible:false}); tabChanged({visible:true}); });
  await p.waitForSelector("#draft-list:has-text('Retry this read')");
  assert.equal(await loads(),6);
  await p.evaluate(() => { window.holdLoad = true; });
  await changed();
  await p.waitForFunction(() => !!window.finishLoad);
  await p.evaluate(() => {
    window.updates = {title:"Second concurrent change"};
    receive(JSON.stringify({event:"mrChanged"}));
    window.finishLoad();
  });
  await p.waitForSelector("#title:has-text('Second concurrent change')");
  assert.equal(await loads(),8);
  await p.close();
}

async function returningToReviews() {
  const p = await open("mr-detail");
  await p.waitForSelector("#title:has-text('Review receipt')");
  await p.evaluate(() => {
    const original = openidea.postMessage;
    const now = Date.now;
    let offset = 0;
    Date.now = () => now() + offset;
    window.returnToTab = () => {
      offset += 16_000;
      tabChanged({visible:false});
      tabChanged({visible:true});
      window.dispatchEvent(new Event("focus"));
      receive(JSON.stringify({event:"revisit"}));
    };
    openidea.postMessage = text => {
      const {id, action} = JSON.parse(text);
      if (action !== "probe") return original(text);
      sent.push({action});
      window.finishProbe = changed => {
        delete window.finishProbe;
        receive(JSON.stringify({id, data:changed}));
      };
    };
    window.dispatchEvent(new Event("focus"));
  });
  const count = action => p.evaluate(key => sent.filter(r => r.action === key).length, action);
  const probe = async () => {
    await p.evaluate(() => returnToTab());
    await p.waitForFunction(() => !!window.finishProbe);
  };
  await p.waitForTimeout(420);
  assert.equal(await count("probe"), 0);
  await probe();
  await p.evaluate(() => finishProbe(false));
  assert.equal(await count("probe"), 1);
  assert.equal(await count("load"), 1);
  await probe();
  await p.click("#edit-title");
  await p.fill(".inline-edit input", "Keep my title");
  await p.evaluate(() => finishProbe(true));
  assert.equal(await p.inputValue(".inline-edit input"), "Keep my title");
  assert.equal(await count("load"), 1);
  await p.press(".inline-edit input", "Escape");
  await p.fill("#content", "Keep this comment");
  await p.evaluate(() => returnToTab());
  await p.waitForTimeout(460);
  assert.equal(await count("probe"), 2);
  assert.equal(await p.inputValue("#content"), "Keep this comment");
  await p.fill("#content", "");
  await probe();
  await p.evaluate(() => {
    tabChanged({visible:false});
    finishProbe(true);
  });
  assert.equal(await count("load"), 1);
  await probe();
  await p.evaluate(() => {
    window.updates = {title:"Updated elsewhere",state:"CLOSED",stateLabel:"Closed",active:false};
    finishProbe(true);
  });
  await p.waitForSelector("#title:has-text('Updated elsewhere')");
  assert.equal(await count("load"), 2);
  await p.close();
}

async function stableRefresh() {
  const tabs = p => p.locator(".tabs button").evaluateAll(nodes => nodes.map(tab => {
    const {x,y,width,height} = tab.getBoundingClientRect();
    return [x,y,width,height];
  }));
  const form = await open("create-mr");
  await form.waitForFunction(() => document.querySelector("#target-value").textContent === "main");
  const initial = await tabs(form);
  await form.evaluate(() => {
    const original = openidea.postMessage;
    openidea.postMessage = text => {
      const {action,id} = JSON.parse(text);
      if (action !== "compare") return original(text);
      window.finishCompare = () => receive(JSON.stringify({id,data:{commits:0,files:123,rows:[]}}));
    };
  });
  await form.click("#source-picker");
  await form.getByRole("option", {name:"feature",exact:true}).click();
  await form.waitForFunction(() => !!window.finishCompare);
  assert.deepEqual(await tabs(form), initial);
  await form.evaluate(() => finishCompare());
  assert.deepEqual(await form.locator(".tabs .count").allTextContents(), ["0","99+"]);
  assert.deepEqual(await tabs(form), initial);
  await form.close();

  const p = await open("mr-detail");
  await p.waitForSelector("#commit-count");
  await p.evaluate(() => {
    window.updates = {tree:{count:1,totals:{added:17,deleted:4},files:[
      {key:"src",parent:null,label:"src"},
      {key:"a",parent:"src",label:"a.rs",file:{path:"src/a.rs",status:"modified"}}
    ]}};
    window.myDrafts = [{author:"Alex",mine:true,key:"draft",content:"Keep the receipt"}];
    window.attached = [{id:"bug", name:"Bug", color:"#006AD4"}];
    window.linkedItems = {x:{row:{id:"x",subject:"Review total"},relation:"first"}};
    return load();
  });
  await p.click("#draft-panel summary");
  await p.waitForSelector("#draft-list .comment");
  await p.click("#paths summary");
  const before = await tabs(p);
  const fields = p.locator("#change-totals, #paths, #labels, #linked, #draft-list, #publish");
  const layout = () => fields.evaluateAll(nodes => nodes.map(el => [el.id, el.offsetTop, el.offsetHeight, el.textContent]));
  const previous = await layout();
  await p.evaluate(() => {
    window.holdTree = window.holdCommits = true;
    const delayed = [];
    const original = openidea.postMessage;
    openidea.postMessage = text => {
      if (["attachedLabels", "knownWorkItems", "drafts"].includes(JSON.parse(text).action)) delayed.push(text);
      else original(text);
    };
    window.completeFacts = () => {
      openidea.postMessage = original;
      window.attached = [];
      window.linkedItems = {};
      window.myDrafts = [];
      delayed.forEach(original);
    };
    return load();
  });
  assert.deepEqual(await tabs(p), before);
  assert.deepEqual(await layout(), previous);
  assert.deepEqual(await p.locator(".tabs .count").allTextContents(), ["1","1"]);
  assert(await p.locator("#paths").evaluate(el => el.inert));
  await p.screenshot({path:"target/inbox-audit/refresh.png"});
  await p.evaluate(() => { finishTree(); finishCommits(); completeFacts(); });
  await p.waitForFunction(() => !document.querySelector("#linked").inert);
  assert.equal(await p.locator("#paths details[open], #labels .chip, #linked .linked-item, #draft-list .comment").count(), 0);
  assert(!await p.locator("#paths").evaluate(el => el.inert));
  await p.click("#tab-commits");
  await p.waitForSelector(".commit-row");
  await p.evaluate(() => { window.finishCommits = null; void load(); });
  await p.waitForFunction(() => !!window.finishCommits);
  assert(await p.isVisible(".commit-row"));
  await p.evaluate(() => finishCommits());
  await p.waitForFunction(() => !document.body.hasAttribute("aria-busy"));
  assert.equal(await p.locator("#commits .commit-row").count(), 1);
  await p.close();
}

async function collapsedFacts() {
  const p = await open("mr-detail");
  await p.setViewportSize({width:800,height:700});
  await p.locator("#info-side").waitFor({state:"hidden"});
  await p.evaluate(() => { sent.length = 0; return load(); });
  const facts = () => p.evaluate(() => sent.filter(r => ["knownWorkItems", "attachedLabels"].includes(r.action)).length);
  assert.equal(await facts(), 0);
  await p.click("#info-toggle");
  assert.equal(await facts(), 2);
  await p.click("#info-toggle");
  await p.click("#info-toggle");
  assert.equal(await facts(), 2);
  await p.close();
}

async function independentReviewSections() {
  const p = await open("mr-detail", "en", undefined, undefined, false);
  await p.waitForFunction(() => !!window.tabChanged);
  assert.deepEqual(await p.evaluate(() => sent), []);
  assert(!await p.evaluate(() => sent.some(r => r.action === "files")));
  const extras = () => p.evaluate(() => sent.filter(r =>
    ["commits", "attachedLabels", "knownWorkItems"].includes(r.action)).map(r => r.action));
  assert.deepEqual(await extras(), []);
  await p.evaluate(() => { tabChanged({visible:true}); tabChanged({visible:true}); });
  await p.waitForSelector("#overview");
  assert.equal(await p.evaluate(() => sent.filter(r => r.action === "load").length), 1);
  assert(!await p.evaluate(() => sent.some(r => r.action === "files")));
  assert.deepEqual((await extras()).sort(), ["attachedLabels", "commits", "knownWorkItems"]);
  await p.evaluate(async () => {
    tabChanged({visible:false});
    sent.length = 0;
    await load();
  });
  assert.deepEqual(await extras(), []);
  await p.evaluate(() => tabChanged({visible:true}));
  await p.evaluate(() => {
    window.holdTree = true;
    window.updates = {right:"one", tree:{files:[], count:0, totals:{added:0, deleted:0}}};
    return load();
  });
  await p.waitForFunction(() => !!window.finishTree);
  assert(await p.isHidden("#file-count"));
  await p.click("#tab-commits");
  await p.waitForSelector("#commits .commit-row");
  await p.click("#tab-overview");
  await p.evaluate(() => {
    window.holdTree = false;
    window.rejectTree = true;
    window.updates = {description:{text:"Keep the receipt visible when the file comparison exceeds the limit."}};
    return load();
  });
  await p.locator("#paths").getByText(/HTTP 413/).waitFor();
  await p.evaluate(() => finishTree());
  assert(await p.isVisible("#overview"));
  assert(await p.isHidden("#notice"));
  assert(await p.isHidden("#file-count"));
  assert(await p.isHidden("#change-totals"));
  assert.equal(await p.locator("#ai, #generate").count(), 0);
  assert.match(await p.innerText("#markdown-preview"), /Keep the receipt/);
  await p.screenshot({path:"target/mr-file-limit.png"});
  await p.locator("#paths").getByText("Open in Codeup").click();
  assert.equal(await p.evaluate(() => sent.at(-1).action), "web");
  await p.click("#tab-files");
  await p.locator("#file-error").getByText(/HTTP 413/).waitFor();
  assert(await p.isHidden("#embedded"));
  assert.equal(await p.evaluate(() => mounts.at(-1)), null);
  await p.click("#tab-commits");
  await p.waitForSelector("#commits .commit-row");
  await p.click("#tab-files");
  await p.evaluate(() => { window.rejectTree = false; sent.length = 0; });
  await p.locator("#file-error").getByText("Retry").click();
  await p.waitForSelector("#embedded");
  assert.equal(await p.innerText("#file-count"), "0");
  assert.equal(await p.evaluate(() => sent.filter(r => ["fileTree", "load", "commits"].includes(r.action)).map(r => r.action).join()), "fileTree");
  assert.equal(await p.evaluate(() => mounts.at(-1)[0]), "embedded");
  await p.click("#tab-overview");
  await p.evaluate(() => { window.failCommits = true; return load(); });
  await p.click("#tab-commits");
  await p.locator("#commits").getByText("History unavailable").waitFor();
  await p.evaluate(() => { window.failCommits = false; });
  await p.locator("#commits").getByText("Retry").click();
  await p.waitForSelector("#commits .commit-row");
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
    window.historyRows = [
      { id: "a".repeat(40), title: "Update receipt layout", canOpen: true, hasMessage: true },
      { id: "b".repeat(40), title: "Fix rounding", authorName: "Alex", canOpen: true },
    ];
    return load();
  });
  await count.filter({ hasText: /^2$/ }).waitFor();
  await p.evaluate(() => finishCommits());
  assert.equal(await count.textContent(), "2");
  const before = await requests();
  await tab.click();
  await p.waitForSelector("#commits .commit-row");
  const rows = p.locator("#commits .commit-row");
  assert.equal(await rows.count(), 2);
  assert.equal(await requests(), before);
  await rows.first().locator(".commit-hash summary").dblclick();
  await rows.last().click({ position: { x: 8, y: 10 } });
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "commit")), []);
  await rows.last().dblclick({ position: { x: 8, y: 10 } });
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "commit").map(r => r.sha)), ["b".repeat(40)]);
  await p.waitForFunction(() => mounts.at(-1)?.[0] === "embedded");
  assert(await p.locator("#source-compare").evaluate(button => button.hidden));
  assert(await p.locator("#source-worktree").evaluate(button => button.hidden));
  await p.getByRole("button", { name: "Back to commits" }).click();
  assert(await rows.last().isVisible());
  assert(await p.locator("#source-compare").evaluate(button => !button.hidden));
  assert(await p.locator("#source-worktree").evaluate(button => !button.hidden));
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

async function idleRecovery() {
  const p = await open("mr-detail");
  await p.waitForSelector("#title");
  await p.fill("#content", "Keep my draft");
  await p.evaluate(() => { window.reclaimed = "files"; });
  await p.click("[data-page=files]");
  await p.waitForFunction(() => document.querySelector("#tab-files").getAttribute("aria-selected") === "true");
  const loads = await p.evaluate(() => sent.filter(r => r.action === "load"));
  assert.equal(loads.length, 2);
  assert.deepEqual(loads[1].window, [1,2,3,4]);
  await p.click("[data-page=overview]");
  assert.equal(await p.inputValue("#content"), "Keep my draft");
  await p.evaluate(() => { window.reclaimed = "comment"; });
  await p.click("#publish .primary");
  await p.getByText("Request refreshed. Review it before trying again.").waitFor();
  assert.equal(await p.evaluate(() => sent.filter(r => r.action === "comment").length), 1);
  assert.equal(await p.inputValue("#content"), "Keep my draft");

  // OpenIDEA remounts review WebViews when the Wasm activation changes.
  await p.evaluate(() => sessionStorage.setItem("remount", JSON.stringify({ page: "files" })));
  await p.reload();
  await p.waitForFunction(() => window.mounts.some(slot => slot?.[0] === "embedded"));
  assert.equal(await p.getAttribute("#tab-files", "aria-selected"), "true");
  await p.evaluate(() => sessionStorage.setItem("remount", JSON.stringify({
    interrupted: true, draft: "Review before sending", patch: "two",
  })));
  await p.reload();
  await p.getByText("Request refreshed. Review it before trying again.").waitFor();
  assert.equal(await p.inputValue("#content"), "Review before sending");
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "comment")), false);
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
  assert.equal(await p.isChecked("#remove-source"), false);
  await p.check("#remove-source");
  await p.click("#merge-method");
  await p.keyboard.press("Escape");
  assert(await p.isVisible("#operation"));
  assert(await p.isHidden("#merge-method-options"));
  await p.click("#merge-method");
  await p.getByRole("option", { name: "Squash" }).click();
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "change")), false);
  await p.click("#apply");
  assert.equal(await p.evaluate(() => sent.find(r => r.action === "change").change.strategy), "squash");
  assert.equal(await p.evaluate(() => sent.find(r => r.action === "change").change.removeSourceBranch), true);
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
    event: "discussionChanged", revision: mounts.at(-1)[1], comments: 1, unresolved: 1,
  })));
  assert.equal(await p.textContent("#pending-count"), "1");
  await p.evaluate(() => receive(JSON.stringify({
    event: "discussionChanged", revision: mounts.at(-1)[1] - 1, comments: 0, unresolved: 0,
  })));
  assert.equal(await p.textContent("#pending-count"), "1");
  await p.click("#next");
  assert.equal(await p.getAttribute("[data-page=files]", "aria-selected"), "true");
  await tab("commits");
  await p.click(".commit-details summary");
  await p.click(".commit-subject button");
  await p.getByRole("button", { name: "Back to commits" }).click();
  assert(await p.isVisible("#tab-commits:focus"));
  assert(await p.isVisible(".commit-details[open]"));
  await tab("files");
  assert.equal(await p.getByRole("button", {name:"Show in sidebar"}).count(), 0);
  assert.equal(await p.evaluate(() => mounts.at(-1)[0]), "embedded");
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
  const requests = () => p.evaluate(() => sent.filter(r=>r.action==="activity").length);
  const loaded = await requests();
  await tab("files");
  await tab("overview");
  assert.equal(await requests(), loaded);
  await p.clock.fastForward(31_000);
  await p.evaluate(() => { window.holdActivity = true; });
  await tab("files");
  await tab("overview");
  assert.deepEqual(await editor.boundingBox(), original);
  assert(await p.isVisible(".comment"));
  assert.equal(await requests(),loaded+1);
  await p.evaluate(() => finishActivity());
  assert(await p.isHidden(".comment"));
}

async function reviewSafeguards() {
  const p = await open("mr-detail", "zh-CN");
  await p.waitForSelector("#content");
  await p.evaluate(() => {
    window.myDrafts = [{key:"one",author:"Alex",mine:true,content:"核对金额"}];
    const send = openidea.postMessage;
    openidea.postMessage = text => {
      const {id,action} = JSON.parse(text);
      if (action !== "drafts") return send(text);
      window.answer = ok => ok ? send(text) : receive(JSON.stringify({id,error:"Offline"}));
    };
  });
  await p.click("#approve");
  await p.waitForFunction(() => !!window.answer);
  assert(await p.isDisabled("#apply"));
  await p.evaluate(() => {
    document.querySelector("#operation form").requestSubmit();
    answer(false);
  });
  await p.waitForSelector(".review-drafts .error");
  assert(await p.isDisabled("#apply"));
  assert(!await p.evaluate(()=>sent.some(r=>r.action==="change")));
  await p.locator(".review-drafts button").first().click();
  await p.evaluate(()=>answer(true));
  await p.waitForSelector(".review-drafts input");
  assert(await p.isEnabled("#apply"));
  assert.equal(await p.locator(".review-drafts input:checked").count(),0);
  await p.check(".review-drafts input");
  assert.match(await p.innerText("#apply"),/1/);
  await p.click("#dismiss");
  await p.click("#approve");
  await p.evaluate(()=>answer(false));
  await p.getByRole("button",{name:"本次不附带草稿"}).click();
  assert(await p.isEnabled("#apply"));
  assert.match(await p.innerText("#apply"), /将发布草稿 0/);
  assert.equal(await p.locator(".review-drafts input").count(),0);
  await p.click("#dismiss");
  await p.evaluate(()=>{ refreshDrafts(); });
  await p.click("#tab-files");
  await p.evaluate(()=>answer(true));
  await p.waitForFunction(()=>document.querySelector("#draft-shortcut").textContent === "草稿 1");
  await p.click("#draft-shortcut");
  await p.waitForSelector("#draft-list[aria-busy=true]");
  await p.evaluate(()=>answer(true));
  await p.waitForSelector("#draft-list .comment");
  await p.close();
}

async function continuousReading() {
  const p = await open("mr-detail", "zh-CN");
  await p.waitForSelector("#left");
  await p.evaluate(()=>{
    window.updates = {tree:{count:4,files:["a","b","c","d"].map(key=>({
      parent:null,key,label:key+".ts",file:{path:key+".ts",status:"modified"}
    }))}};
    return load();
  });
  await p.click("#file-filter");
  await p.getByRole("option",{name:"未读",exact:true}).click();
  await p.click('.file-entry[data-key=b] .path');
  await p.click("#mark-selected");
  await p.waitForFunction(()=>readKeys.has("b"));
  await p.click("#file-after");
  await p.waitForFunction(()=>mounts.at(-1)?.[2]?.endsWith(":c"));
  assert.match(await p.innerText("#file-position"), /3\s*\/\s*4/);
  await p.evaluate(()=>{ window.holdMark = true; });
  await p.click("#mark-next");
  await p.waitForFunction(()=>!!window.finishMark);
  assert(await p.isDisabled("#mark-next"));
  assert.equal(await p.evaluate(()=>selectedFile),"c");
  await p.evaluate(()=>finishMark());
  await p.waitForFunction(()=>mounts.at(-1)?.[2]?.endsWith(":d"));
  assert(await p.isDisabled("#file-after"));
  assert(await p.isDisabled("#mark-next"));
  await p.keyboard.press("Alt+ArrowUp");
  await p.waitForFunction(()=>mounts.at(-1)?.[2]?.endsWith(":a"));
  await p.close();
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
  assert.match(await p.innerText("#draft-shortcut"),/2/);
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
  await p.locator("#operation").screenshot({path:"target/codeup-draft-review.png"});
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
  await p.click("#change-project");
  assert(await p.isHidden("#work-item") && await p.isVisible("#project-search"));
  await p.click("#change-project");
  await p.fill("#work-item", "item");
  await p.press("#work-item", "Enter");
  await p.waitForSelector("#item-confirm .primary");
  assert.equal(await p.innerText("#item-confirm .primary"), "Unlink work item");
  assert(await p.isHidden("#operation"));
  const lookup = await p.evaluate(() => sent.find(r => r.action === "workItemRelation"));
  assert.equal(typeof lookup.id, "number");
  assert.equal(lookup.itemId, "item");
  await p.click("#item-confirm .primary");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    { kind: "unlinkWorkItem", id: "item", relation: "link" });
  await p.click("#item-confirm .cancel-selection");
  await p.click("#add-item");
  await p.fill("#work-item", "fresh");
  await p.press("#work-item", "Enter");
  assert.equal(await p.innerText("#item-confirm .primary"), "Link work item");
  await p.click("#item-confirm .primary");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    { kind: "workItem", id: "fresh" });
  await p.close();
}

async function requestActivity() {
  const p = await open("mr-detail", "zh-CN");
  await p.waitForSelector("#title");
  await p.evaluate(() => {
    window.updates = {
      state: "MERGED", stateLabel: "已合并", active: false, canMerge: false, canApprove: false, canReject: false,
      createdAt: "2026-10-06T08:00:00Z", updatedAt: "2026-10-08T11:00:00Z", mergedRevision: "d".repeat(40),
      description: { text: "Show two decimal places in the receipt total." },
      versions: [
        { id: "base", sha: "a".repeat(40), version: 1, source: false, date: "2026-10-06T08:01:00Z" },
        { id: "one", sha: "b".repeat(40), version: 1, source: true, date: "2026-10-06T08:02:00Z" },
        { id: "two", sha: "c".repeat(40), version: 2, source: true, date: "2026-10-06T09:00:00Z" },
        { id: "target2", sha: "e".repeat(40), version: 2, source: false, date: "2026-10-06T09:10:00Z" },
      ],
      reviewers: [{ userId: "sam", name: "Sam", reviewed: true, status: "PASS", reviewedAt: "2026-10-06T10:00:00Z" }],
    };
    window.myActivity = [{ author: "Lin", key: "question", content: "Looks good.", resolved: true,
      date: "2026-10-06T09:30:00Z", resolutionAt: "2026-10-06T09:45:00Z", resolutionBy: "Sam" }];
    return load();
  });
  const filter = async name => {
    await p.click("#activity-filter");
    await p.getByRole("option", {name, exact: true}).click();
  };
  const timeline = p.locator("#timeline");
  const outcome = timeline.locator(".request-outcome");
  await timeline.getByText("解决了讨论").waitFor();
  assert(await timeline.getByText("初始基线").isVisible());
  assert.equal(await outcome.locator("time").getAttribute("datetime"), "2026-10-08T11:00:00Z");
  assert.match(await outcome.locator("time").innerText(), /^合并请求最后更新于 /);
  assert.equal(await outcome.locator(".ref").innerText(), "main");
  assert.equal(await outcome.locator("summary").innerText(), "dddddddd");
  await filter("精简动态");
  assert.equal(await timeline.getByText("初始基线").count(), 0);
  assert.equal(await timeline.getByText("解决了讨论").count(), 0);
  for (const label of ["创建了合并请求", "版本2", "更新目标分支", "通过了评审", "已合并至"]) {
    assert(await timeline.getByText(label, { exact: true }).isVisible(), label);
  }
  assert.equal(await timeline.locator(".comment").count(), 1);
  await p.screenshot({path:"target/mr-activity.png"});
  await outcome.getByRole("button").click();
  assert.equal(await p.evaluate(() => sent.filter(r => r.action === "copySha").at(-1).sha), "d".repeat(40));
  await p.evaluate(() => { window.blockCopy = true; });
  await outcome.getByRole("button").click();
  await outcome.locator(".commit-hash[open] code").waitFor();
  assert.equal(await outcome.locator("code").innerText(), "d".repeat(40));
  await p.setViewportSize({ width: 835, height: 800 });
  await p.evaluate(() => {
    window.updates.target = "feature/really-long-name-branch-123456789";
    return load();
  });
  await outcome.getByRole("button").click();
  await outcome.locator(".commit-hash[open] code").waitFor();
  assert(await p.locator(".feed").evaluate(feed => feed.scrollWidth <= feed.clientWidth));
  await filter("版本动态");
  assert.equal(await outcome.count(), 0);
  assert.equal(await timeline.locator(".event").count(), 4);
  await filter("操作记录");
  assert(await outcome.isVisible());
  await p.evaluate(() => {
    Object.assign(window.updates, { state: "CLOSED", stateLabel: "已关闭", mergedRevision: null, updatedAt: null });
    return load();
  });
  await outcome.getByText("合并请求已关闭").waitFor();
  assert.equal(await outcome.locator("time, .commit-id").count(), 0);
  await p.evaluate(() => {
    Object.assign(window.updates, { state: "UNDER_REVIEW", stateLabel: "评审中", active: true });
    return load();
  });
  assert.equal(await outcome.count(), 0);
  await p.close();
}

async function branchShortcuts() {
  const create = await open("create-mr", "zh-CN", undefined, {name:"feature"});
  await create.evaluate(() => { window.duplicate = { existing:{ number:42, title:"统一购物车与结算页金额" } }; });
  await create.waitForSelector("#duplicate button");
  assert.match(await create.innerText("#duplicate"), /!42/);
  await create.fill("#title", "Keep the draft");
  await create.locator("#branches").screenshot({path:"target/codeup-duplicate.png"});
  await create.click("#duplicate button");
  await create.waitForFunction(() => sent.some(r=>r.action==="openExisting" && r.number===42));
  assert.equal(await create.evaluate(()=>JSON.parse(sessionStorage.localForm).title), "Keep the draft");
  assert(!await create.evaluate(()=>sent.some(r=>r.action==="submit") || window.tabClosed));
  await create.close();

  const p = await open("mr-detail","zh-CN");
  await p.waitForSelector("#source-ref");
  await p.evaluate(() => {
    window.existingWorktree = true;
    window.updates = {viewer:"sam",reviewers:[{userId:"sam",name:"Sam",reviewed:false}],
      tree:{count:1,files:[{parent:null,key:"a",label:"cart.ts",file:{path:"src/cart.ts",status:"modified"}}]}};
    return load();
  });
  assert(await p.isVisible("#approve.primary"));
  assert(!await p.isVisible("#merge.primary"));
  await p.press("#source-ref","ArrowDown");
  await p.waitForSelector("#source-copy:focus");
  assert.equal(await p.innerText("#source-worktree"),"打开已有工作树…");
  await p.click("#source-worktree");
  assert.equal(await p.evaluate(()=>sent.filter(r=>r.action==="reviewWorktree").length),1);
  await p.evaluate(() => { window.updates.isAuthor=true; return load(); });
  assert(await p.isVisible("#merge.primary"));
  await p.evaluate(()=>onTabEvent({event:"navigate",page:"files"}));
  await p.evaluate(()=>onTabEvent({event:"navigate",page:"files",target:{path:"src/cart.ts",line:2,side:"left"}}));
  assert(await p.evaluate(()=>sent.some(r=>r.action==="files" && r.locate==="a")));
  assert(await p.evaluate(()=>sent.some(r=>r.action==="jumpLine" && r.key==="a" && r.side==="left" && r.line===2)));
  await p.evaluate(()=>rememberFile("a"));
  await p.click("#compose-line");
  await p.waitForSelector("#review-compose input[type=number]");
  assert.equal(await p.locator(".line-options button").count(),2);
  assert(await p.isVisible("#embedded"));
  await p.close();
}

async function draftRestore() {
  const p = await open("create-mr", "zh-CN", undefined, {name:"feature"});
  await p.waitForFunction(()=>document.querySelector("#target-value").textContent==="main");
  await p.evaluate(() => { window.holdSave = true; });
  await p.fill("#title", "Older");
  await p.waitForFunction(() => !!window.finishSave);
  await p.fill("#title", "Work in progress");
  await p.fill("#description", "**Local** text");
  await p.evaluate(() => {
    window.dispatchEvent(new Event("pagehide"));
    window.dispatchEvent(new Event("pagehide"));
    finishSave();
  });
  await p.getByText("草稿已保存到本机").waitFor();
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "saveForm").map(r => r.form.title)), ["Older","Work in progress"]);
  await p.evaluate(() => { sessionStorage.expired = "1"; });
  await p.reload();
  await p.getByText(/此标签页已失效/).waitFor();
  assert(await p.isDisabled("#submit"));
  assert(await p.isDisabled("#title"));
  await p.click("#cancel");
  await p.waitForFunction(() => window.tabClosed);
  assert.equal(await p.evaluate(() => JSON.parse(sessionStorage.localForm).title), "Work in progress");
  assert(!await p.evaluate(() => sent.some(r => ["saveForm","submit","branches"].includes(r.action))));
  await p.evaluate(() => { delete sessionStorage.expired; sessionStorage.failRead = "1"; });
  await p.reload();
  await p.getByText(/Storage unavailable/).waitFor();
  await p.locator("footer").screenshot({path:"target/draft-read-retry.png"});
  assert(await p.isDisabled("#title"));
  assert(await p.isDisabled("#submit"));
  assert(await p.evaluate(() => document.querySelector("#branches").inert));
  assert(!await p.evaluate(()=>sent.some(r => ["saveForm","submit","branches"].includes(r.action))));
  await p.locator("#templates summary").click({force:true});
  assert(!await p.evaluate(() => $("templates").open || sent.some(r => r.action === "listTemplates")));
  await p.evaluate(() => { delete sessionStorage.failRead; });
  await p.click("#retry-draft");
  await p.getByText("已恢复本地草稿").waitFor();
  assert(await p.isEnabled("#title"));
  assert.equal(await p.evaluate(() => sent.filter(r=>r.action==="localForm").length), 2);
  await p.click("#templates summary");
  await p.waitForSelector("#repository-templates button");
  await p.keyboard.press("Escape");
  assert.equal(await p.inputValue("#title"),"Work in progress");
  assert.equal(await p.inputValue("#description"),"**Local** text");
  assert.equal(await p.innerText("#source-value"),"feature");
  assert.equal(await p.innerText("#target-value"),"main");
  assert(!await p.isChecked("#ai-review"));
  await p.evaluate(() => { window.failSave = true; });
  await p.fill("#title", "Unsaved");
  await p.click("#submit");
  await p.waitForSelector("#draft-state.error");
  assert.match(await p.innerText("#draft-state"), /Draft changed/);
  assert.equal(await p.inputValue("#title"), "Unsaved");
  assert(!await p.evaluate(()=>sent.some(r=>r.action==="submit")));
  await p.evaluate(() => { window.failSave = false; });
  await p.click("#discard-local");
  await p.keyboard.press("Escape");
  assert(await p.evaluate(()=>!!JSON.parse(sessionStorage.localForm)));
  await p.click("#discard-local");
  await p.click('#discard-confirm [value="discard"]');
  await p.waitForFunction(()=>window.tabClosed && JSON.parse(sessionStorage.localForm)===null);
  await p.close();
}

async function readingFlow() {
  const p=await open("mr-detail","zh-CN");
  await p.waitForSelector("#left");
  await p.evaluate(()=>{
    window.updates = {title:"统一购物车与结算页金额",stateLabel:"评审中",source:"feature/cart-total",reading:{baseline:"one"},unresolved:1,description:{html:"<h2>变更摘要</h2><p>购物车和结算页统一使用订单金额，切换优惠券后同步更新明细。</p><h3>本次改动</h3><ul><li>更新购物车商品计数</li><li>刷新结算页时保留优惠信息</li></ul><h3>验证结果</h3><p>已覆盖空购物车、优惠券失效和商品数量变化。</p>" + Array.from({length:16},(_,i)=>"<p>"+(["检查不同币种的显示精度。","检查优惠券切换后的金额。","确认折扣明细与付款金额一致。","确认切换商品后重新计算运费。"][i] ?? "结算流程回归测试 · "+(i+1))+"</p>").join("")},
      tree:{count:2,files:[{parent:null,key:"dir",label:"src"},
        {parent:"dir",key:"a",label:"cart.ts",file:{path:"src/cart.ts",status:"modified"}},
        {parent:"dir",key:"b",label:"checkout.ts",file:{path:"src/checkout.ts",status:"added"}}]}};
    window.myActivity = [{key:"thread",fileKey:"a",jump:true,editor:true,author:"Alex",content:"Check this line",resolved:false,
      patchId:"one",currentVersion:true,relocated:{path:"src/cart.ts",line:3},date:"2026-01-01T00:00:00Z"},
      ...Array.from({length:45},(_,i)=>({key:String(i),author:"Sam",content:"Comment "+i,resolved:true}))];
    return load();
  });
  await p.waitForSelector("#more-activity");
  await p.press("#source-ref","ArrowDown");
  await p.waitForSelector("#source-copy:focus");
  await p.screenshot({path:"target/codeup-comparison-menu.png"});
  await p.keyboard.press("Escape");
  assert(await p.isHidden("#source-options"));
  assert.match(await p.innerText("#review-update"), /自上次评审以来的改动 · 源 v1 · bbbbbbbb → 源 v2 · cccccccc/);
  assert(await p.locator("#timeline .comment").count()<46);
  await p.click("#more-activity");
  assert.equal(await p.locator("#timeline .comment").count(),46);
  await p.click("#description-box .fold-button");
  assert(!await p.locator("#markdown-preview").evaluate(el=>el.classList.contains("folded")));
  await p.click("#activity-filter");
  await p.getByRole("option",{name:"当前版本",exact:true}).click();
  assert.equal(await p.locator("#timeline .comment").count(),1);
  await p.getByRole("button",{name:"在编辑器中打开"}).click();
  assert.equal(await p.evaluate(()=>sent.find(r=>r.action==="editorComment").key),"thread");
  await p.getByRole("button",{name:"定位到差异行"}).click();
  assert.equal(await p.evaluate(()=>sent.find(r=>r.action==="jumpComment").key),"thread");
  await p.fill("#file-search","src/cart");
  assert.equal(await p.locator(".file-entry:visible").count(),1);
  await p.fill("#file-search","");
  await p.evaluate(() => {
    window.holdMark = true;
    rememberFile("b");
  });
  await p.check('.file-entry[data-key=b] input');
  await p.waitForFunction(() => !!window.finishMark);
  assert(await p.isDisabled("#mark-selected"));
  await p.evaluate(() => {
    document.querySelector("#mark-selected").click();
    window.holdMark = false;
    finishMark();
  });
  await p.locator("#read-progress").filter({ hasText: /^已读 1\/2$/ }).waitFor();
  assert.match(await p.innerText("#file-position"), /已读 1\/2/);
  assert(await p.isEnabled("#mark-selected"));
  assert.equal(await p.evaluate(() => sent.filter(r=>r.update?.kind==="mark").length), 1);
  await p.click("#description-box .fold-button");
  await p.mouse.move(500,100);
  await p.screenshot({path:"target/reading-flow.png"});
  await p.click("#file-filter");
  await p.getByRole("option",{name:"待解决",exact:true}).click();
  assert.deepEqual(await p.locator(".file-entry:visible").evaluateAll(rows=>rows.map(el=>el.dataset.key)),["a"]);
  await p.hover('.file-entry[data-key=a]');
  await p.locator('.file-entry[data-key=a] .icon-button').click();
  assert.equal(await p.evaluate(()=>sent.find(r=>r.action==="copyReference").key),"a");
  await p.keyboard.press("Alt+ArrowDown");
  await p.waitForFunction(()=>mounts.at(-1)?.[2]?.endsWith(":a"));
  await p.click("#tab-overview");
  await p.click("#since-review");
  await p.waitForFunction(()=>sent.some(r=>r.action==="compare"&&r.left==="one"&&r.right==="two"));
  await p.evaluate(()=>{window.checkReport={tasks:[{name:"CI",state:"success",details:"passed"}]};});
  await p.click("#tab-checks");
  await p.click("#report summary");
  await p.click("#tab-overview");
  await p.click("#tab-checks");
  assert.equal(await p.evaluate(()=>sent.filter(r=>r.action==="checks").length),1);
  assert(await p.isVisible("#report details[open]"));
  await p.clock.install();
  await p.evaluate(()=>{window.checkReport={tasks:[{name:"CI",state:"running",details:"running"}]};return load();});
  await p.waitForFunction(()=>current.checks?.running);
  const checkCount = () => p.evaluate(()=>sent.filter(r=>r.action==="checks").length);
  const before = await checkCount();
  await p.clock.fastForward(16000);
  await p.waitForFunction(()=>!busy);
  assert.equal(await checkCount(),before+1);
  await p.evaluate(()=>tabChanged({visible:false}));
  await p.clock.fastForward(18000);
  assert.equal(await checkCount(),before+1);
  await p.evaluate(()=>tabChanged({visible:true}));
  await p.evaluate(()=>{window.sourceGone=true;window.updates={state:"MERGED",active:false,left:"base",right:"two",latest:true};return load();});
  await p.click("#more");
  await p.waitForFunction(()=>sent.some(r=>r.action==="sourceExists"));
  assert(await p.isHidden("#delete-source"));
  await p.close();
}

async function reviewExtras() {
  const p = await open("mr-detail", "zh-CN");
  await p.waitForSelector("#title");
  await p.evaluate(() => {
    window.updates = {viewer:"me", subscribers:[{name:"Lin",userId:"lin"}],
      reviewers:[{name:"Sam",userId:"sam",commented:true}],
      state:"MERGED", stateLabel:"已合并", active:false, hasReverted:true, canRevertOrCherryPick:false};
    window.myActivity = [
      {author:"Alex", key:"1", content:"Review totals", resolved:true, patchId:"one", currentFile:true, outdated:true,
        reactions:[{emoji:"👍",count:2,names:["Sam","Lin"]}], relocated:{path:"receipt.ts",line:4}},
      {author:"Sam", key:"2", content:"Current patch", patchId:"two", resolved:false},
    ];
    return load();
  });
  await p.waitForSelector(".reaction");
  assert.match(await p.innerText("#reviewers"), /已评论，未表态/);
  assert.match(await p.innerText(".request-outcome"), /已回滚/);
  assert.match(await p.innerText("#timeline"), /已过期/);
  assert.equal(await p.getAttribute(".reaction","title"), "Sam, Lin");
  await p.screenshot({path:"target/review-extras.png"});
  for (const [name,key] of [["当前文件","1"],["当前版本","2"],["已解决","1"]]) {
    await p.click("#activity-filter");
    await p.getByRole("option",{name,exact:true}).click();
    assert.deepEqual(await p.locator("#timeline .comment").evaluateAll(rows=>rows.map(r=>r.dataset.key)),[key]);
  }
  await p.click("#subscribe");
  assert.deepEqual(await p.evaluate(()=>sent.filter(r=>r.action==="change").at(-1).change),{kind:"subscribers",ids:["lin","me"]});
  await p.click("#edit-description");
  await p.fill("#description-input", "核对 **收据** 和本次提交的金额。");
  await p.click("#manage-subscribers");
  const subscriber = p.locator("#subscriber-menu [data-id=alex]");
  await subscriber.waitFor();
  assert.equal(await subscriber.locator("small").count(), 0);
  assert.equal(await subscriber.getAttribute("title"), "Alex\naliyun_ram:alex_1");
  await subscriber.click();
  assert(await p.isHidden("#operation"));
  await p.screenshot({path:"target/inline-edit.png"});
  await p.click("#subscriber-menu .primary");
  assert.deepEqual(await p.evaluate(()=>sent.filter(r=>r.action==="change").at(-1).change),{kind:"subscribers",ids:["lin","alex"]});
  await p.click("#subscriber-menu .cancel-selection");
  await p.evaluate(() => load());
  await p.click(".inline-edit .primary");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    {kind:"description",description:"核对 **收据** 和本次提交的金额。"});
  await p.evaluate(() => { window.rawDescription = "Edited elsewhere"; return load(); });
  const changes = () => p.evaluate(() => sent.filter(r => r.action === "change").length);
  const before = await changes();
  await p.click(".inline-edit .primary");
  await p.waitForSelector(".inline-edit .error:not(:empty)");
  assert.equal(await changes(), before);
  assert.equal(await p.inputValue("#description-input"), "核对 **收据** 和本次提交的金额。");
  await p.click(".inline-edit .actions button[type=button]");
  await p.click("#more");
  await p.click("#delete-source");
  await p.click("#apply");
  assert.deepEqual(await p.evaluate(()=>sent.filter(r=>r.action==="change").at(-1).change),{kind:"deleteSource"});
  await p.click("#dismiss");
  await p.evaluate(() => { window.checkReport = {summary:"CI",tasks:[
    {name:"Build",tag:"Check Run",state:"success",link:0,details:"Triggered by Sam"},
    {name:"Old",tag:"已失效",state:"FAIL",invalid:true}
  ]}; });
  await p.click("[data-page=checks]");
  await p.getByRole("button", {name:"构建详情"}).click();
  assert.equal(await p.evaluate(()=>sent.filter(r=>r.action==="openCheck").at(-1).index),0);
  assert(await p.isVisible(".check-row .muted:text-is('FAIL')"));
  await p.close();
}

async function finishedRequestMetadata() {
  const p = await open("mr-detail");
  await p.waitForSelector("#edit-title");
  const controls = ["#edit-title", "#edit-description", "#manage-reviewers", "#label-picker .add-choice",
    "#remove-labels", "#add-item", ".linked-item button"];
  for (const state of ["MERGED", "CLOSED"]) {
    await p.evaluate(state => {
      window.updates = { state, stateLabel: state === "MERGED" ? "Merged" : "Closed",
        active: false, canApprove: false, canReject: false, canMerge: false,
        description: { text: "Show two decimal places in the receipt total." },
        reviewers: [{ userId: "lin", name: "Lin" }] };
      window.attached = [{ id: "bug", name: "Bug", color: "#006AD4" }];
      window.linkedItems = { item: { row: { id: "item", subject: "Receipt totals" }, relation: "link" } };
      return load();
    }, state);
    await p.waitForSelector(".linked-item button");
    for (const selector of controls) assert(await p.isVisible(selector), state + " " + selector);
    assert(await p.isHidden("#review-actions"));
    assert(await p.isHidden("#merge"));
    await p.click("#more");
    assert(await p.isHidden("#wip"));
    assert.equal(await p.isVisible("#lifecycle"), state === "CLOSED");
    assert.equal(await p.isVisible("#delete-source"), state === "MERGED");
    await p.keyboard.press("Escape");
    if (state === "MERGED") await p.screenshot({path:"target/merged-metadata.png"});
    for (const [kind, value] of [["title", "Updated title"], ["description", "Updated **receipt**"]]) {
      await p.click("#edit-" + kind);
      await p.fill(".inline-edit " + (kind === "title" ? "input" : "textarea"), value);
      await p.click(".inline-edit .primary");
      assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
        { kind, [kind]: value });
      await p.click(".inline-edit .actions button[type=button]");
    }
    await p.click("#reviewer-picker .add-choice");
    const menu = p.locator("#add-reviewers");
    await menu.locator("[data-id=alex]").waitFor();
    assert.equal(await menu.locator("[data-id=lin]").count(), 0);
    assert.equal(await menu.locator("[data-id=alex] .member-self").innerText(), "You");
    assert.equal(await menu.locator("[data-id=alex] small").count(), 0);
    const anchor = await p.locator("#reviewer-picker .add-choice").boundingBox();
    const box = await menu.boundingBox();
    assert(Math.abs(box.y - (anchor.y + anchor.height)) <= 5);
    assert(box.x >= 0 && box.x + box.width <= p.viewportSize().width);
    const bulkCheck = await menu.locator(".member-selection [data-icon=check]").boundingBox();
    const rowCheck = await menu.locator("[data-id=alex] [data-icon=check]").boundingBox();
    assert.equal(bulkCheck.x, rowCheck.x);
    await menu.getByRole("combobox").press("Enter");
    await menu.locator('[data-id="alex"][aria-selected="true"]').waitFor();
    if (state === "MERGED") await p.screenshot({path:"target/add-reviewers.png"});
    await menu.getByRole("combobox").fill("Sam");
    await menu.getByText("Search results").waitFor();
    await p.waitForFunction(() => sent.some(r => r.picker?.action === "reviewerPage" && r.picker.query === "Sam"));
    await menu.locator(".member-selection button").click();
    assert.equal(await menu.locator(".member-selection span").innerText(), "2 selected");
    await p.keyboard.press("Escape");
    assert(await menu.isHidden());
    assert(!await p.evaluate(() => sent.some(r => r.change?.kind === "reviewers")));
    await p.click("#manage-reviewers");
    await p.waitForSelector("#reviewer-menu .member-selection button:enabled");
    await p.click("#reviewer-menu .cancel-selection");
    if (state === "CLOSED") {
      await p.evaluate(() => { window.holdReviewers = true; });
      await p.click("#reviewer-picker .add-choice");
      await menu.locator("[data-id=alex]").click();
      await menu.locator(".primary").click();
      await p.waitForSelector("#reviewer-picker[inert]");
      await p.evaluate(() => window.finishReviewers(false));
      await p.getByText("Reviewer update rejected").waitFor();
      assert(await menu.locator('[data-id=alex][aria-selected=true]').isVisible());
      await menu.locator(".primary").click();
      await p.evaluate(() => window.finishReviewers(true));
      await p.locator("#reviewers").getByText("Alex", { exact: true }).waitFor();
      assert(await p.locator("#reviewers").getByText("Lin", { exact: true }).isVisible());
      assert(await menu.isHidden());
      await p.waitForSelector("#linked:not([inert]) .linked-item button");
    }
    await p.click(".linked-item button");
    assert.equal(await p.innerText("#operation-heading"), "Unlink work item");
    await p.click("#dismiss");
  }
  await p.evaluate(() => {
    window.updates = { state: "UNKNOWN", canEditMetadata: false };
    return load();
  });
  await p.waitForSelector("#linked:not([aria-busy]):not([inert])");
  for (const selector of controls) assert(await p.isHidden(selector), selector);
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
  assert.equal(await p.inputValue("#description-input"), "**Receipt**");
  await p.fill("#description-input", "Preview");
  await p.locator("#description-input").selectText();
  await p.click("#description-box .inline-edit [data-format=bold]");
  assert.equal(await p.inputValue("#description-input"), "**Preview**");
  const editor = p.locator("#description-box .inline-edit .description-editor");
  const editHeight = (await editor.boundingBox()).height;
  await p.click("#preview-description-input");
  await p.evaluate(() => finishPreview());
  assert.equal(await p.innerText("#description-preview"), "Preview");
  assert.equal((await editor.boundingBox()).height, editHeight);
  assert(await p.isVisible("#content"));
  await p.click(".inline-edit .primary");
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    {kind:"description",description:"**Preview**"});
  await p.click(".inline-edit .actions button[type=button]");
  await p.locator("#timeline").getByRole("button",{name:"Edit comment"}).click();
  assert.equal(await p.inputValue("#operation-input"), "**Question**");
  assert(await p.isVisible("#operation .formatting"));
  await p.click("#dismiss");
  assert.match(await p.getAttribute("#labels .chip", "title"), /Needs a fix/);
  assert.deepEqual(await p.locator("#labels .label-dot").evaluate(dot => {
    const { width, height } = dot.getBoundingClientRect();
    return [width, height, getComputedStyle(dot).backgroundColor];
  }), [8, 8, "rgb(0, 106, 212)"]);
  await p.click("#reviewer-picker .add-choice");
  const checkedReviewers = async () => {
    await p.waitForSelector("#reviewer-menu .member-selection button:enabled");
    return (await p.locator("#reviewer-menu .option[aria-pressed=true] span.ellipsis").allTextContents()).sort();
  };
  const additions = p.locator("#add-reviewers");
  await additions.locator("[data-id=alex]").waitFor();
  assert.equal(await additions.getByRole("option").count(), 1);
  await additions.locator("[data-id=alex]").click();
  await additions.locator(".primary").click();
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    { kind: "reviewers", ids: ["sam", "lin", "alex"] });
  await p.keyboard.press("Escape");
  await p.click("#manage-reviewers");
  assert.deepEqual(await checkedReviewers(), ["Lin", "Sam"]);
  await p.fill("#reviewer-menu input", "Sam");
  await p.click("#reviewer-menu .member-selection button");
  assert.deepEqual(await checkedReviewers(), ["Lin"]);
  await p.click("#reviewer-menu .cancel-selection");
  await p.click("#label-picker .add-choice");
  const attached = p.locator("#label-picker input[aria-label=Bug]");
  assert(await attached.isChecked() && await attached.isDisabled());
  await p.click("#label-picker input[aria-label=Improvement]");
  await p.click("#label-picker .primary");
  assert(await p.isHidden("#operation"));
  assert.deepEqual(await p.evaluate(() => sent.filter(r => r.action === "change").at(-1).change),
    {kind:"labels",ids:["fix"]});
  await p.click("#label-menu .cancel-selection");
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
  await p.evaluate(() => { window.withGeneral = true; });
  await p.click("[data-page=files]");
  await p.click("#discussion-filter");
  await p.click("[data-page=comments]");
  const selected = id => p.locator(`.rv-row[data-key="thread:${id}"][aria-pressed="true"]`).waitFor();
  await selected("general");
  await p.locator('.rv-row[data-key="thread:sample"]').click();
  await p.waitForSelector(".rv-source");
  assert.equal(await p.evaluate(() => mounts.at(-1)), null);
  await p.getByRole("button", { name: "Go to comment line" }).click();
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command),
    { kind: "button", id: "open-line", key: "thread:sample" });
  assert.equal(await p.locator('[aria-label="Open in IDE Diff"]').count(), 0);
  await p.locator('.rv-row[data-key="thread:sample"]').dblclick();
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command), { kind: "open", key: "thread:sample" });
  await p.screenshot({path:"target/comment-line.png"});
  await p.getByRole("button", { name: "Reply", exact:true }).click();
  await p.fill("#review-note-input", "Checked");
  await p.click("#review-compose .primary");
  assert.deepEqual(await p.evaluate(() => sent.find(r => r.command?.kind === "reply").command),
    {kind:"reply", key:"thread:sample", content:"Checked"});
  await p.locator("#review-compose").waitFor({state:"detached"});
  await selected("sample");
  await p.getByRole("button", {name:"Resolve", exact:true}).click();
  await selected("resolved");
  await p.getByRole("button", {name:"Reopen", exact:true}).click();
  await selected("sample");
  await p.evaluate(() => { window.failAfterReply = true; });
  await p.getByRole("button", { name: "Reply", exact:true }).click();
  await p.fill("#review-note-input", "Another reply");
  await p.click("#review-compose .primary");
  await p.locator(".rv-message").getByText(/Saved, but refresh failed/).waitFor();
  assert.equal(await p.locator(".rv-row, #review-compose").count(), 0);
  await p.locator(".rv-message").getByText("Retry").click();
  await p.waitForSelector(".rv-source");
  assert.equal(await p.evaluate(() => sent.filter(r => r.command?.kind === "reply").length), 2);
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
    window.updates = {tree:{files:[{label:"b.rs", key:"b.rs",parent:null,file:{path:"src/b.rs",status:"modified"}}],count:1}};
    return load();
  });
  await p.waitForSelector('#paths [data-change="modified"] [data-icon="edit"]');
  await p.click("#paths button");
  await p.waitForFunction(() => mounts.at(-1)?.[2] === "42:1:b.rs");
  assert.deepEqual(await p.evaluate(() => mounts.at(-1)), ["embedded", 1, "42:1:b.rs"]);
  assert.equal(await p.evaluate(() => sent.some(r => r.action === "review")), false);
  await p.evaluate(() => receive(JSON.stringify({event:"composeLine",key:"b.rs",revision:1,
    preview:{path:"src/b.rs",left:"a",right:"a"}})));
  await p.fill("#review-compose input[type=number]", "2");
  await p.fill("#review-note-input", "Check this");
  assert(await p.isDisabled("#review-compose .primary"));
  await p.locator(".line-options button").last().click();
  await p.click("#review-compose .primary");
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command), {kind:"line",publication:"publish",content:"Check this",
    target:{rowKey:"b.rs",comparisonKey:"b.rs",side:"right",line:1}});
  await p.getByRole("button", { name: "行评与草稿" }).click();
  await p.waitForSelector(".rv-source");
  assert(await p.locator(".rv-source").first().isVisible());
  for (const name of ["folder", "locate", "expand-all", "collapse-all", "diff", "diff-unified", "arrow-up", "arrow-down"]) {
    assert(await p.locator(`.review-pane [data-icon="${name}"]`).first().isVisible(), name);
  }
  assert.equal(await p.getAttribute("[data-page=files]","aria-selected"),"true");
  assert.match(await p.innerText(".rv-row[aria-pressed=true]"), /b.rs/);
  await p.locator('.rv-row[title="src/a.rs"]').focus();
  await p.keyboard.press("ArrowDown");
  assert.equal(await p.getAttribute(".rv-row:focus","title"), "src/b.rs");
  await p.keyboard.press("Home");
  assert.equal(await p.getAttribute(".rv-row:focus","title"), "src");
  await p.keyboard.type("brs");
  assert.equal(await p.getAttribute(".rv-row:focus","title"), "src/b.rs");
  await p.keyboard.press("F4");
  assert.deepEqual(await p.evaluate(()=>sent.at(-1).command), {kind:"open",key:"b.rs"});
  assert(await p.locator(".rv-row .change-icon").evaluateAll(icons => icons.length === 2 && icons.every(icon => {
    const [file, change] = [...icon.children].map(svg => svg.getBoundingClientRect());
    return file.width === 16 && change.width > 0 && change.right <= file.left &&
      change.left >= icon.closest(".rv-row").getBoundingClientRect().left;
  })));
  assert.equal(await p.locator(".rv-code em").count(), 0);
  assert.match(await p.innerText(".rv-code"), /<em>b.rs/);
  await p.locator(".rv-cell.add button").last().click();
  await p.fill("#review-note-input", "Check sum");
  await p.screenshot({path:"target/line-compose.png"});
  await p.locator(".rv-cell.del button").first().click();
  assert.equal(await p.inputValue("#review-note-input"), "");
  await p.locator(".rv-cell.add button").last().click();
  assert.equal(await p.inputValue("#review-note-input"), "Check sum");
  await p.click("#review-compose .primary");
  assert.equal(await p.evaluate(() => sent.at(-1).command.publication), "publish");
  assert.deepEqual(await p.evaluate(() => sent.at(-1).command.target),
    {rowKey:"b.rs",comparisonKey:"b.rs",side:"right",line:2});
  await p.click('[aria-label="统一视图"]');
  assert(await p.locator('[aria-label="并排视图"] [data-icon="diff-side-by-side"]').isVisible());
  await p.locator(".rv-cell.del button").click();
  await p.fill("#review-note-input", "Pending");
  await p.getByRole("button",{name:"保存草稿",exact:true}).click();
  assert.equal(await p.evaluate(() => sent.at(-2).command.publication), "draft");
  assert.equal(await p.evaluate(() => sent.at(-2).command.target.side),"left");
  assert.equal(await p.evaluate(() => sent.at(-1).action), "drafts");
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
  await p.getByRole("button", { name: "返回原生评审" }).click();
  await p.waitForFunction(() => mounts.at(-1)?.[2] === "42:1:b.rs");
  await p.evaluate(() => { window.nativeSelection = "a.rs"; window.hold = null; });
  await p.getByRole("button", { name: "行评与草稿" }).click();
  await p.waitForSelector(".rv-source");
  assert.match(await p.innerText(".rv-row[aria-pressed=true]"), /a.rs/);
  await p.getByRole("button", { name: "返回原生评审" }).click();
  await p.waitForFunction(() => mounts.at(-1)?.[2] === "42:1:a.rs");
  await p.evaluate(() => { window.nativeSelection = undefined; });
  await p.getByRole("button", { name: "行评与草稿" }).click();
  await p.waitForSelector(".rv-source");
  assert.match(await p.innerText(".rv-row[aria-pressed=true]"), /a.rs/);
  await p.getByRole("button", { name: "返回原生评审" }).click();
  await p.evaluate(() => { window.updates = { latest:false,base:true,active:true,right:"one" }; return load(); });
  await p.click("[data-page=files]");
  assert.equal(await p.getByRole("button",{name:"行评与草稿"}).count(), 0);
  await p.close();
}

async function cloneSource() {
  const p = await browser.newPage({viewport:{width:560,height:320},deviceScaleFactor:2});
  p.setDefaultTimeout(4000);
  p.on("pageerror", error => errors.push(error.stack));
  await p.addInitScript(() => {
    let signedIn = false;
    window.picks = [];
    window.openidea = {onMessage:cb=>window.receive=cb,postMessage:text=>{
      const msg = JSON.parse(text);
      if (msg.op === "clone-url") return window.picks.push(msg);
      const {action,id,org,query,page} = msg;
      const reply = data => window.receive(JSON.stringify({id,window:msg.window,data}));
      if (action === "status") {
        window.receive(JSON.stringify({id,window:msg.window.map(n=>n^1),error:"stale mount"}));
        return reply({locale:"zh-CN",signedIn});
      }
      if (action === "login") { signedIn = true; return reply(null); }
      if (action === "organizations") return reply([{id:"shop",name:"示例团队"},{id:"tools",name:"开发工具"}]);
      if (action !== "repositories") return;
      const row = name => ({path:org+"/"+name,ssh:"git@codeup.aliyun.com:"+org+"/"+name+".git",
        https:"https://codeup.aliyun.com/"+org+"/"+name+".git",archived:name==="legacy"});
      if (query === "late") {
        window.finishOld = () => reply({rows:[row("obsolete")]});
        return;
      }
      if (query === "none") return reply({rows:[],total:0});
      if (query === "retry" && !window.retried) {
        window.retried = true;
        return window.receive(JSON.stringify({id,error:"HTTP 429"}));
      }
      if (org === "tools") return reply({rows:[row("tooling")],total:1});
      const names = ["client","server","docs","legacy","web","checkout","ui","reports","mobile","billing","help","examples"];
      reply({rows:(page === 1 ? names : ["examples","last"]).map(row),more:page===1,total:13});
    }};
  });
  await p.goto(new URL("../plugin/web/clone.html",import.meta.url).href);
  await p.getByRole("button",{name:"登录云效"}).click();
  await p.locator("#query").press("ArrowDown");
  await p.waitForSelector('.option[aria-selected="true"]');
  assert.equal(await p.locator(".option").first().innerText(),"client");
  assert.equal(await p.locator("#total").innerText(),"已加载 12 / 13 个代码库");
  await p.screenshot({path:"target/codeup-clone.png"});
  assert.deepEqual(await p.evaluate(()=>picks),[{op:"clone-url",url:"git@codeup.aliyun.com:shop/client.git",clone:false}]);
  await p.locator("#protocol").selectOption("https");
  assert.equal(await p.evaluate(()=>picks.at(-1).url),"https://codeup.aliyun.com/shop/client.git");
  await p.locator("#repos").evaluate(el=>el.scrollTop=el.scrollHeight);
  await p.waitForSelector('[data-path="shop/last"]');
  assert.equal(await p.locator(".option").count(),13);
  assert.equal(await p.locator("#total").innerText(),"已加载 13 / 13 个代码库");
  await p.locator('[data-path="shop/last"]').dblclick();
  assert.deepEqual(await p.evaluate(()=>picks.at(-1)),{op:"clone-url",url:"https://codeup.aliyun.com/shop/last.git",clone:true});
  await p.fill("#query","late");
  await p.waitForFunction(()=>!!window.finishOld);
  await p.locator("#org").selectOption("tools");
  await p.fill("#query","tool");
  await p.waitForSelector('[data-path="tools/tooling"]');
  await p.evaluate(()=>finishOld());
  assert.equal(await p.locator(".option").count(),1);
  assert.equal(await p.locator("#picked").innerText(),"已选择 · 示例团队 / last");
  await p.fill("#query","none");
  await p.getByText("没有匹配结果").waitFor();
  await p.fill("#query","retry");
  await p.getByRole("button",{name:"重试"}).click();
  await p.waitForSelector('[data-path="tools/tooling"]');
  await p.setViewportSize({width:288,height:200});
  assert(await p.evaluate(()=>document.body.scrollWidth<=innerWidth && document.body.scrollHeight<=innerHeight));
  await p.close();
}

async function inboxRepositories() {
  const p = await browser.newPage({viewport:{width:420,height:384},deviceScaleFactor:2});
  p.setDefaultTimeout(4000);
  p.on("pageerror", error => errors.push(error.stack));
  await p.addInitScript(() => {
    const repositories = ["cart","orders"].map(id=>({id,label:"shop/"+id,path:"sample/shop/"+id,directory:id}));
    let checkout = "cart";
    window.attached = [];
    window.stateChanges = [];
    window.mrSearches = [];
    window.openidea = {onMessage:cb=>window.receive=cb,postMessage:text=>{
      const {id,action,key} = JSON.parse(text);
      if (action === "attach") {
        window.attached.push(checkout);
        return receive(JSON.stringify({id,data:null}));
      }
      if (action === "repository") checkout = key || "cart";
      if (action === "search") window.mrSearches.push([checkout, key]);
      if (action === "button" && key.startsWith("openidea.choice.")) window.stateChanges.push([checkout, key]);
      const states = ["已开启","已合并","已关闭","全部"].map((label,i)=>({
        id:"openidea.choice."+(i===0?"on.":"off.")+i,label,count:[2,10,1,13][i],selected:!i,enabled:true
      }));
      const rows = ["Fix receipt totals","Update checkout summary"].map((label,i)=>({
        key:"mr:7:"+i,label:"!"+(41+i)+" "+label,detail:"Alex · "+checkout
      }));
      const toolbar = [["refresh","刷新","refresh"],["new-mr","新建 MR","plus"],["search","搜索","search"]]
        .map(([id,label,icon])=>({id,label,icon,enabled:true}));
      if (action === "scope") { window.lastScope = [checkout, key]; window.scopeCalls = (window.scopeCalls || 0) + 1; }
      const scopes = [{id:"mine",label:"我发起的",selected:true}];
      const reply = () => receive(JSON.stringify({id,data:{scopes,locale:"zh-CN",repositories,checkout,
        review:{states,toolbar,rows,connectionError:window.offline ? "HTTP 503" : undefined,
          listId:checkout==="cart"?1:2,resume:{tag:window.accountTag || checkout,query:{}}}}}));
      if (action === "load") window.finishInitialLoad = reply;
      else if (action === "repository" && window.holdSwitch) {
        window.holdSwitch = false;
        window.finishSwitch = reply;
      } else reply();
    }};
  });
  await p.goto(new URL("../plugin/web/inbox.html",import.meta.url).href);
  const selector = p.locator("#repository");
  const focus = checkout=>p.evaluate(checkout=>receive(JSON.stringify({event:"editorRepository",checkout})),checkout);
  await focus("orders");
  await p.waitForTimeout(240);
  await p.evaluate(() => finishInitialLoad());
  await p.waitForSelector("#repository:has-text('orders')");
  // Return to the original editor while the previous switch is still in flight.
  await p.evaluate(() => { window.holdSwitch = true; });
  await focus("cart");
  await p.waitForFunction(() => window.finishSwitch);
  await p.getByRole("tab", { name: /已合并/ }).click();
  await focus("orders");
  await p.waitForTimeout(240);
  await p.evaluate(() => finishSwitch());
  assert.deepEqual(await p.evaluate(() => window.stateChanges), []);
  await p.waitForSelector("#repository:has-text('orders')");
  assert.match(await p.innerText("#requests"), /Alex · orders/);
  await focus("cart");
  await p.waitForSelector("#repository:has-text('cart')");
  await selector.click();
  const input = p.locator("#options input[type=search]");
  assert.equal(await input.getAttribute("placeholder"),"搜索代码库");
  await p.screenshot({path:"target/codeup-repositories.png"});
  await p.evaluate(()=>receive(JSON.stringify({event:"restore",window:[1,2,3,4],checkout:"orders"})));
  assert.deepEqual(await p.evaluate(()=>window.attached),[]);
  await input.fill("orders");
  await input.press("Enter");
  await p.waitForSelector("#repository:has-text('orders')");
  assert.deepEqual(await p.evaluate(()=>window.attached),["orders"]);
  await focus("cart");
  await p.waitForTimeout(240);
  assert.equal(await selector.textContent(),"orders");
  await selector.click();
  await p.locator("#options").getByText("跟随当前文件").click();
  await p.waitForSelector("#repository:has-text('cart')");
  await focus("orders");
  await p.waitForSelector("#repository:has-text('orders')");
  await focus("cart");
  await focus(null);
  await p.waitForTimeout(240);
  assert.equal(await selector.textContent(),"orders");
  for (const width of [240,320,420,580,920]) {
    await p.setViewportSize({width,height:384});
    assert(await p.evaluate(()=>document.body.scrollWidth<=innerWidth && (
      document.getElementById("selectors").getBoundingClientRect().right <= document.getElementById("tools").getBoundingClientRect().left + 1 ||
      (innerWidth < 260 && document.getElementById("selectors").getBoundingClientRect().bottom <= document.getElementById("tools").getBoundingClientRect().top))));
  }
  const refresh = p.locator('[data-control="refresh"]');
  const before = await p.innerText("#requests");
  await p.evaluate(() => { window.offline = true; });
  await refresh.click();
  await p.getByText(/正在显示上次结果.*503/).waitFor();
  await p.setViewportSize({width:420,height:280});
  await p.screenshot({path:"target/inbox-offline.png"});
  assert.equal(await p.innerText("#requests"), before);
  assert(await p.evaluate(() => $("requests").inert && document.querySelector('[data-control="new-mr"]').inert));
  const pending = () => p.evaluate(() => receive(JSON.stringify({event:"command",action:"scope",key:"pending",checkout:"orders"})));
  await pending();
  await pending();
  await p.getByText(/恢复连接后将打开待评审/).waitFor();
  await p.screenshot({path:"target/inbox-notification-retry.png"});
  await refresh.click();
  await p.getByText(/恢复连接后将打开待评审/).waitFor();
  assert(!await p.evaluate(() => window.lastScope));
  await p.evaluate(() => { window.offline = false; });
  await refresh.click();
  await p.waitForFunction(() => !$("requests").inert && !$("summary").classList.contains("offline"));
  await p.waitForFunction(() => window.lastScope);
  assert.deepEqual(await p.evaluate(() => window.lastScope), ["orders", "pending"]);
  assert.equal(await p.evaluate(() => window.scopeCalls), 1);
  await p.evaluate(() => { window.lastScope = null; window.offline = true; });
  await refresh.click();
  await p.getByText(/正在显示上次结果.*503/).waitFor();
  await pending();
  await p.getByText(/恢复连接后将打开待评审/).waitFor();
  await p.evaluate(() => { window.offline = false; window.accountTag = "another-account"; });
  await refresh.click();
  await p.waitForFunction(() => !$("requests").inert && !$("error").textContent);
  assert.equal(await p.evaluate(() => window.scopeCalls), 1);
  await p.evaluate(() => receive(JSON.stringify({event:"command", action:"scope", key:"pending", checkout:"cart"})));
  await p.waitForFunction(() => window.lastScope);
  assert.deepEqual(await p.evaluate(() => window.lastScope), ["cart", "pending"]);

  // A link or MCP request must wait for its checkout, even for identical MR numbers.
  const link = "https://codeup.aliyun.com/sample/shop/orders/change/41/diffs";
  await p.evaluate(key => {
    window.finishSwitch = null;
    window.holdSwitch = true;
    receive(JSON.stringify({event:"command", action:"search", key, checkout:"orders"}));
  }, link);
  await p.waitForFunction(() => window.finishSwitch);
  assert.deepEqual(await p.evaluate(() => window.mrSearches), []);
  await p.evaluate(() => finishSwitch());
  await p.waitForFunction(() => window.mrSearches.length);
  assert.deepEqual(await p.evaluate(() => window.mrSearches), [["orders", link]]);
  await p.close();
}

async function inboxNavigation() {
  // Start with room for more than a page of two-line rows to exercise auto-fill.
  const p = await browser.newPage({viewport:{width:700,height:1200}});
  p.setDefaultTimeout(4000);
  p.on("pageerror", error => errors.push(error.stack));
  await p.addInitScript(() => {
    const scopes = [{id:"mine",label:"我发起的",selected:true},{id:"all",label:"全部合并请求"}];
    const states = ["已开启","已合并","已关闭","全部"].map((label,i) =>
      ({id:"status"+i,label,count:[55,109,9,173][i],selected:i===0,enabled:true}));
    const controls = [["refresh","刷新","refresh"],["new-mr","新建 MR","plus"],["search","搜索","search"],["reset","重置筛选","undo"],
      ["openidea.filter.reviewer","评审人：全部"],["openidea.filter.kinds","类型：全部"],["openidea.filter.target","目标分支：全部"]]
      .map(([id,label,icon])=>({id,label,icon,enabled:true}));
    const people = Array.from({length:24}, (_,i) => ({id:String(i),name:"Alex " + i}));
    people[0].username = "aliyun_ram:alex_0";
    let size = 20, listId = 1, attempts = 0;
    window.sent = [];
    window.openidea = {onMessage:cb=>window.receive=cb,postMessage:text=>{
      const {id,action,key} = JSON.parse(text);
      sent.push({action,key});
      const reply = data => receive(JSON.stringify({id,data}));
      if (action === "scope") scopes.forEach(s => s.selected = s.id === key);
      if (action === "filter") {
        if (window.retryFilter) {
          if (window.retryFilter === "fail") return receive(JSON.stringify({id,error:"Offline"}));
          return reply({selected:[people[0]],rows:people});
        }
        if (key === "kinds") return reply({selected:[],rows:[{id:"draft",name:"开发中"},{id:"review",name:"评审中"}]});
        return reply({selected:[],rows:people,more:true,viewer:"0"});
      }
      if (action === "lookup") return reply({rows:key.query ? [] : [{id:"24",name:"Sam"}]});
      const mine = scopes[0].selected;
      const publish = () => {
        const toolbar = [...controls];
        if (mine && size < 60) toolbar.push({id:"openidea.loadMore",label:"加载更多",enabled:true});
        const titles = ["调整结算页的优惠展示并补充金额边界校验", "购物车空状态", "修正订单金额精度", "新增配送方式", "同步会员积分", "完善退款校验", "更新文档", "订单列表分页", "Repair checkout", "折扣明细", "新增发票入口", "更新账单样式", "优化搜索", "本地化日期"];
        const rows = Array.from({length:mine ? size : 50}, (_,i) => ({
          key:"mr:7:" + i, label:"!" + (80-i) + " " + (titles[i] || "Update price"),
          detail:"评审中 · 评论 2", author:["Lin","Alex","Sam"][i%3],
          source:["feature/checkout","ui/cart","fix/price","feature/delivery"][i%4], target:"main",
          state:"评审中", updated:new Date(Date.UTC(2026,11,25,9,10-i*21)).toISOString(),
          unresolved:i===0 ? 2 : i===3 ? 1 : 0, conflict:i===0
        }));
        const review = {rows,toolbar,states,listId:mine ? listId : 9};
        window.updateFromDetail = () => receive(JSON.stringify({event:"updated", review}));
        reply({scopes,locale:"zh-CN",review});
      };
      if (action === "button" && key === "refresh") {
        window.finishRefresh = () => { listId++; publish(); };
        return;
      }
      if (action === "button" && key === "openidea.loadMore") {
        if (size === 20) {
          window.nextPage = () => { size += 20; publish(); };
          return;
        }
        if (++attempts === 1) return publish();
        return reply({review:{
          rows:[{key:"error",label:"Timeout"}],toolbar:[{id:"retry-page",label:"重试",enabled:true}],states,listId
        }});
      }
      if (key === "retry-page") size = 60;
      publish();
    }};
  });
  await p.goto(new URL("../plugin/web/inbox.html",import.meta.url).href);
  await p.addStyleTag({content:":root{--openidea-corner-inset-width:64px;--openidea-corner-inset-height:34px}"});
  const list = p.locator("#requests");
  const rows = list.locator("[data-request]");
  const scroll = y => list.evaluate((el,top) => el.scrollTop = top, y);
  const top = () => list.evaluate(el => el.scrollTop);
  const pages = () => p.evaluate(() => sent.filter(r => r.key === "openidea.loadMore").length);
  const scope = async label => {
    await p.click("#scope");
    await p.locator("#options").getByText(label,{exact:true}).click();
  };
  await p.waitForFunction(() => !!window.nextPage);
  await p.setViewportSize({width:700,height:760});
  await p.evaluate(() => nextPage());
  assert.equal(await rows.count(),40);
  for (const width of [320,420,500,640]) {
    await p.setViewportSize({width,height:760});
    assert(await rows.first().evaluate(row => {
      const rect = selector => row.querySelector(selector).getBoundingClientRect();
      const title = rect(".request-title"), meta = rect(".request-meta"), flag = rect(".request-flags");
      return title.width > 60 && title.right <= flag.left && flag.right <= row.getBoundingClientRect().right &&
        meta.width > 80 && meta.top >= title.bottom && /2/.test(row.querySelector(".request-flags").textContent);
    }));
    if (width===420) await p.screenshot({path:"target/codeup-request-rows.png"});
  }
  await p.setViewportSize({width:700,height:760});
  assert.equal(await pages(),1);
  const bounds = await p.evaluate(() => ["scope","states","tools"].map(id => {
    const el = document.getElementById(id);
    return {...el.getBoundingClientRect().toJSON(),overflow:el.scrollWidth-el.clientWidth};
  }));
  assert(bounds[0].right <= bounds[1].left && bounds[1].right <= bounds[2].left);
  assert.equal(bounds[1].overflow,0);
  assert.equal(bounds[1].y,0);
  assert((await p.locator("#tools button").last().boundingBox()).x + 24 <= 700-64);
  await p.setViewportSize({width:420,height:380});
  await scroll(580);
  await scope("全部合并请求");
  assert.equal(await top(),0);
  await p.setViewportSize({width:560,height:380});
  await p.evaluate(() => document.querySelectorAll("#states .count").forEach(el => setCount(el,123)));
  assert(await p.locator("#states").evaluate(el => el.scrollWidth === el.clientWidth && el.offsetTop === 0));
  assert((await p.locator("#tools button").last().boundingBox()).x + 24 <= 560-64);
  await p.setViewportSize({width:420,height:380});
  await scroll(175);
  await scope("我发起的");
  assert.equal(await top(),580);
  await scope("全部合并请求");
  assert.equal(await top(),175);
  await rows.first().focus();
  await p.keyboard.press("PageDown");
  assert(await rows.nth(1).evaluate(el => el.compareDocumentPosition(document.activeElement) & Node.DOCUMENT_POSITION_FOLLOWING));
  await p.keyboard.press("PageUp");
  assert(await rows.first().evaluate(el => el === document.activeElement));
  const before = await p.evaluate(()=>sent.length);
  await p.keyboard.type("repair");
  assert.equal(await list.locator(":focus").getAttribute("data-request"), "mr:7:8");
  assert.equal(await p.evaluate(()=>sent.length),before);
  await p.keyboard.press("Escape");
  assert(await p.isHidden("#quick-find"));
  await p.keyboard.type("rpr");
  assert.equal(await list.locator("[data-request]:focus mark").count(),3);
  await p.click("#quick-find button");
  assert.equal(await list.locator("[data-request]:visible").count(),1);
  await p.screenshot({path:"target/inbox-quick-find.png"});
  await p.keyboard.type("z");
  assert.equal(await list.locator("[data-request]:visible").count(), 0);
  assert.match(await p.innerText("#quick-find"), /没有匹配结果/);
  await p.keyboard.press("Enter");
  assert.equal(await p.evaluate(()=>sent.length),before);
  await p.keyboard.press("Backspace");
  assert.equal(await list.locator(":focus").getAttribute("data-request"), "mr:7:8");
  await p.keyboard.type("z");
  await p.keyboard.press("Escape");
  assert.equal(await list.locator(":focus").getAttribute("data-request"), "mr:7:8");
  assert.equal(await list.locator("[data-request]:visible").count(),50);
  await p.evaluate(() => {
    const data = new DataTransfer();
    data.setData("text/plain","repair");
    document.activeElement.dispatchEvent(new ClipboardEvent("paste",{clipboardData:data,bubbles:true,cancelable:true}));
  });
  assert.equal(await p.innerText("#quick-find span"),"repair");
  await p.keyboard.press("Escape");
  assert.equal(await p.evaluate(()=>sent.length),before);
  for (const key of ["F4","Meta+ArrowDown","Enter"]) {
    await p.keyboard.press(key);
    assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"select",key:"mr:7:8"});
  }
  await scope("我发起的");
  await p.click('[data-control="refresh"]');
  await p.waitForFunction(()=>document.getAnimations().some(a=>a.animationName==="inbox-refresh"));
  await p.emulateMedia({reducedMotion:"reduce"});
  assert.equal(await p.evaluate(()=>document.getAnimations().length),0);
  await p.evaluate(()=>finishRefresh());
  assert.equal(await top(),0);
  assert.equal(await p.locator("#tools [aria-busy]").count(),0);
  await p.setViewportSize({width:700,height:2100});
  await p.waitForFunction(() => sent.filter(r => r.key === "openidea.loadMore").length === 2);
  await p.click(".inbox-more");
  await p.waitForSelector('[data-control="retry-page"]');
  assert.equal(await pages(),3);
  await p.click(".inbox-more");
  assert.equal(await rows.count(),60);
  await p.setViewportSize({width:700,height:500});
  await p.click('[data-control="openidea.filter.reviewer"]');
  const options = p.locator("#options");
  await options.locator("input").press("PageDown");
  assert(await options.locator("input").evaluate(el => el === document.activeElement));
  assert(Number(await options.locator(".highlight").getAttribute("data-id")) > 1);
  await options.locator("input").press("PageUp");
  const self = options.locator('[data-id="0"]');
  assert.equal(await self.locator(".member-self").innerText(), "我");
  assert.equal(await self.getAttribute("title"), "Alex 0\naliyun_ram:alex_0");
  assert.equal(await self.locator("small").count(), 0);
  await self.click();
  await options.locator(".choices").evaluate(el => el.scrollTop = el.scrollHeight);
  await options.getByText("Sam",{exact:true}).waitFor();
  assert.equal(await options.locator(".option").last().getAttribute("data-id"),"24");
  assert.equal(await p.evaluate(()=>sent.filter(r=>r.action==="lookup").length),1);
  await options.locator("input").fill("Alex 2");
  await p.evaluate(() => updateFromDetail());
  assert(await options.isVisible());
  assert.equal(await options.locator("input").inputValue(), "Alex 2");
  assert(await options.locator("input").evaluate(el => el === document.activeElement));
  assert.equal(await options.locator('[data-id="0"]').getAttribute("aria-pressed"), "true");
  await options.getByText("全选匹配项").click();
  assert.equal(await options.locator(".member-selection span").innerText(),"已选 6 人");
  await p.waitForFunction(() => !document.querySelector("#options .choices[aria-busy]"));
  await p.screenshot({path:"target/inbox-wide.png"});
  await options.getByText("取消全选").click();
  assert.equal(await options.locator(".member-selection span").innerText(),"已选 1 人");
  await options.locator("input").press("Control+Enter");
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"apply",key:["0"]});
  for (const exit of ["Escape","Enter","outside"]) {
    await p.click('[data-control="openidea.filter.kinds"]');
    await p.keyboard.press("ArrowDown");
    await p.keyboard.press("Space");
    if (exit === "outside") await p.mouse.click(3,3);
    else await p.keyboard.press(exit);
    assert(await options.isHidden());
    const last = await p.evaluate(()=>sent.at(-1));
    if (exit === "Escape") assert.equal(last.action,"filter");
    else assert.deepEqual(last,{action:"apply",key:["draft"]});
  }
  await p.evaluate(() => { window.retryFilter = "fail"; });
  await p.click('[data-control="openidea.filter.reviewer"]');
  await options.getByText("Offline").waitFor();
  await options.locator("input").fill("Alex 2");
  await p.evaluate(() => { window.retryFilter = "ready"; });
  await options.getByText("重试").click();
  await options.locator('[data-id="2"]').waitFor();
  assert.equal(await options.locator("input").inputValue(), "Alex 2");
  assert.equal(await options.locator('[data-id="0"]').getAttribute("aria-pressed"), "true");
  assert.equal(await options.locator('[data-id="1"]').count(), 0);
  await p.close();
}

async function inboxStatusCache() {
  const p = await browser.newPage({viewport:{width:520,height:380}});
  p.setDefaultTimeout(4000);
  p.on("pageerror", error => errors.push(error.stack));
  await p.addInitScript(() => {
    const scopes = [{id:"mine",label:"我发起的",selected:true}];
    const names = ["opened","merged","closed","all"];
    let ticket = 101;
    window.refreshes = [];
    window.contextReads = 0;
    window.openidea = {onMessage:cb=>window.receive=cb,postMessage:text=>{
      const {id,action,key} = JSON.parse(text);
      const state = action === "button" ? key.split(".").at(-1) : "opened";
      const states = names.map(name=>({
        id:"openidea.choice."+(name===state?"on.":"off.")+name, label:name,
        count:40,selected:name===state,enabled:true
      }));
      const rows = Array.from({length:40},(_,i)=>({key:"mr:1:"+i,label:state+" cached "+i,detail:"Sam"}));
      const review = {listId:names.indexOf(state)+1,rows,states,
        toolbar:[{id:"openidea.filter.target",label:"目标分支：全部",enabled:true}],resume:{tag:state,query:{}}};
      const reply = data=>receive(JSON.stringify({id,data}));
      if (action === "revalidate") {
        refreshes.push(key);
        if (refreshes.length === 1) return reply({more:true});
        window.finish = () => {
          rows[0].label = "refreshed";
          reply({review});
        };
        return;
      }
      if (action === "confirmMcp") return reply({status: key});
      if (action === "context") window.contextReads++;
      if (action === "revisit") window.revisits++;
      if (action === "tick" || action === "revisit" || (state === "opened" && action === "button")) {
        review.refreshTicket = ++ticket;
      }
      reply({scopes,locale:"zh-CN",review,automatic:true,connected:true});
    }};
  });
  await p.goto(new URL("../plugin/web/inbox.html",import.meta.url).href);
  const top = () => p.locator("#requests").evaluate(el=>el.scrollTop);
  const scroll = y => p.locator("#requests").evaluate((el,y)=>el.scrollTop=y,y);
  const tab = name => p.locator("#states button").filter({hasText:name}).click();
  const first = p.locator("[data-request]").first();
  await first.waitFor();
  await scroll(320);
  await tab("merged");
  assert.equal(await top(),0);
  await scroll(147);
  await tab("opened");
  assert.equal(await top(),320);
  assert.match(await first.textContent(),/opened cached/);
  await p.waitForFunction(()=>!!window.finish);
  await tab("merged");
  await p.evaluate(()=>{ finish(); window.finish = null; });
  assert.match(await first.textContent(),/merged cached/);
  assert.equal(await top(),147);
  await tab("opened");
  await p.waitForFunction(()=>!!window.finish);
  await p.evaluate(()=>finish());
  assert.match(await first.textContent(),/refreshed/);
  assert.equal(await top(),320);
  assert.deepEqual(await p.evaluate(()=>refreshes),[102,102,103]);
  assert.equal(await p.evaluate(()=>{
    window.finish = null;
    receive(JSON.stringify({event:"reviewDue",window:inboxWindow.map(n=>n+1)}));
    return refreshTimer;
  }),undefined);
  await p.evaluate(()=>receive(JSON.stringify({event:"reviewDue",window:inboxWindow})));
  await p.waitForFunction(()=>!!window.finish);
  await p.evaluate(()=>finish());
  assert.deepEqual(await p.evaluate(()=>refreshes),[102,102,103,104]);
  assert.equal(await top(),320);
  await p.evaluate(() => {
    window.revisits = 0;
    const now = Date.now;
    Date.now = () => now() + 16_000;
    for (let i=0; i<3; i++) receive(JSON.stringify({event:"contextChanged"}));
    receive(JSON.stringify({event:"windowFocused"}));
  });
  await p.waitForFunction(() => window.contextReads > 0);
  assert.equal(await p.evaluate(() => window.contextReads),1);
  assert.equal(await p.evaluate(() => revisits),0);
  // A partial receipt still represents a new MR. Refresh without losing scroll position.
  for (const [key, expected] of [["partial", 2], ["applied", 3]]) {
    await p.evaluate(key => receive(JSON.stringify({event:"command",action:"confirmMcp",key})), key);
    await p.waitForFunction(n => window.contextReads === n, expected);
    assert.equal(await top(),320);
  }
  assert.equal(await top(),320);
  await p.evaluate(() => {
    window.revisits = 0;
    const now = Date.now;
    Date.now = () => now() + 16_000;
    window.dispatchEvent(new Event("focus"));
    window.dispatchEvent(new Event("focus"));
    receive(JSON.stringify({event:"revisit", window:inboxWindow}));
    receive(JSON.stringify({event:"windowFocused"}));
  });
  await p.waitForFunction(() => refreshes.length === 5);
  assert.equal(await p.evaluate(() => revisits),1);
  assert.equal(await top(),320);
  await p.evaluate(() => finish());
  assert.equal(await top(),320);
  await p.evaluate(() => {
    receive(JSON.stringify({event:"windowFocused"}));
    const now = Date.now;
    Date.now = () => now() + 16_000;
    quickFind.hidden = false;
    receive(JSON.stringify({event:"windowFocused"}));
  });
  await p.waitForTimeout(450);
  assert.equal(await p.evaluate(() => revisits),1);
  await p.evaluate(() => {
    quickFind.hidden = true;
    receive(JSON.stringify({event:"windowFocused"}));
    receive(JSON.stringify({event:"windowFocused"}));
  });
  await p.waitForFunction(() => refreshes.length === 6);
  assert.equal(await p.evaluate(() => revisits),2);
  await p.evaluate(() => finish());
  assert.equal(await top(),320);
  await p.close();
}

async function inbox() {
  const p = await browser.newPage({viewport:{width:430,height:640}});
  p.setDefaultTimeout(4000);
  p.on("pageerror", error => errors.push(error.stack));
  await p.addInitScript(() => {
    const scopes=[{id:"mine",label:"我发起的",selected:true},{id:"all",label:"全部合并请求"}];
    const review={listId:17,resume:{query:{reviewers:[{id:"a",name:"Alex"}]},tag:"list"},rows:[{key:"mr:1:3",worktree:true,label:"!3 Review",detail:"评审中 · 评论 1",author:"Alex",source:"feature/checkout",target:"main",state:"评审中"}],
      unread:["mr:1:3"],history:[{tag:"cart",label:"我发起的 · 已开启 · cart · 目标分支 main"},
        {tag:"fix",label:"全部合并请求 · 已合并 · fix"}],
      states:[["opened","已开启",1],["merged","已合并",123],["closed","已关闭",0],["all","全部",124]]
        .map(([key,label,count]) => ({id:"openidea.choice."+(key==="opened"?"on.":"off.")+key,
          label, count, selected:key==="opened", enabled:true})), toolbar:
      [["refresh","刷新","refresh"],["new-mr","新建 MR","plus"],["search","搜索","search"],["reset","重置筛选","undo"],
       ["openidea.filter.reviewer","评审人：全部"]]
        .map(([id,label,icon])=>({id,label,icon,enabled:true}))};
    window.publishTotals = counts => receive(JSON.stringify({event:"updated",review:{
      ...review, states:review.states.map((state,i) => ({...state,count:counts[i]}))
    }}));
    window.sent=[];
    window.openidea={onMessage:cb=>window.receive=cb,postMessage:text=>{
      const {id,action,key,window:pane}=JSON.parse(text);
      if (action === "check") return receive(JSON.stringify({id,data:{}}));
      if (action === "association") return receive(JSON.stringify({id,data:"mr:1:3"}));
      window.pane ??= pane;
      if (pane?.length !== 4 || JSON.stringify(window.pane) !== JSON.stringify(pane)) throw new Error("Missing or inconsistent inbox key");
      window.sent.push({action,key});
      if (action === "reference" || action === "reviewWorktree") return receive(JSON.stringify({id,data:null}));
      if(action==="mark") review.unread=key.read?[]:[key.row];
      if(action==="button" && key==="clear-history") review.history=[];
      if (action==="button" && key==="clear-reviewer") {
        review.resume.query.reviewers=[];
        review.listId++;
      }
      if(action==="search") {
        if (key==="timeout") return;
        review.search = key;
        review.listId++;
      }
      if (action==="button" && key.startsWith("openidea.choice.")) {
        for (const state of review.states) {
          state.selected = state.id === key;
          state.id = "openidea.choice." + (state.selected ? "on." : "off.") + state.id.split(".").at(-1);
        }
      }
      if(action==="scope") scopes.forEach(s=>s.selected=s.id===key);
      const data=action==="filter"?{selected:[],rows:[{id:"a",name:"Alex"}]}:
        action==="lookup"?{rows:[{id:"b",name:"Sam"}]}:{review,scopes,connected:true,locale:"zh-CN"};
      receive(JSON.stringify({id,data:action==="preload"?null:data}));
    }};
  });
  await p.goto(new URL("../plugin/web/inbox.html",import.meta.url).href);
  assert.match(await p.innerText("#scope"),/我发起的/);
  const row = p.locator('[data-request="mr:1:3"]');
  await row.hover();
  await p.waitForFunction(()=>sent.some(m=>m.action==="preload"&&m.key.list===17&&m.key.row==="mr:1:3"));
  assert(!await p.evaluate(()=>sent.some(m=>m.action==="select")));
  await p.click("#scope");
  await p.waitForSelector("#options .choices");
  assert.doesNotMatch(await p.innerText("#options"), /耗时报告|插件权限/);
  await p.keyboard.press("Escape");
  await p.waitForSelector("#options", {state:"hidden"});
  await p.click("[data-control=clear-reviewer]");
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"button",key:"clear-reviewer"});
  assert(!await p.isVisible("[data-control=clear-reviewer]"));
  await row.click({button:"right"});
  await p.getByText("在右侧打开", {exact:true}).waitFor();
  assert.deepEqual(await p.locator("#options .choices button > .ellipsis").allTextContents(),
    ["在右侧打开","在云效打开","复制 MR 链接","复制源分支","复制目标分支","在独立工作树中评审…","标为已读"]);
  await row.locator(".branch-badge").waitFor();
  await p.screenshot({path:"target/codeup-split.png"});
  await p.getByText("在独立工作树中评审…",{exact:true}).click();
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)), {action:"reviewWorktree",key:{row:"mr:1:3",list:18}});
  await row.press("Shift+F10");
  await p.keyboard.press("ArrowDown");
  await p.keyboard.press("Enter");
  assert.deepEqual(await p.evaluate(() => sent.at(-1)),{action:"reference",key:{row:"mr:1:3",operation:"web"}});
  for (const [label,operation] of [["复制 MR 链接","link"],["复制源分支","source"],["复制目标分支","target"]]) {
    await row.press("Shift+F10");
    await p.getByText(label, {exact:true}).click();
    assert.deepEqual(await p.evaluate(() => sent.at(-1)),{action:"reference",key:{row:"mr:1:3",operation}});
    assert.equal(await p.innerText("#copy-status"),"已复制");
    assert(await row.evaluate(el => document.activeElement === el));
  }
  await row.press("Shift+F10");
  await p.keyboard.press("Escape");
  assert(await p.isHidden("#options"));
  await row.click({button:"right"});
  await p.getByText("在右侧打开", {exact:true}).click();
  assert.deepEqual(await p.evaluate(() => sent.at(-1)),{action:"beside",key:"mr:1:3"});
  await row.press("Alt+Enter");
  assert.equal(await p.evaluate(() => sent.filter(m=>m.action==="beside").length),2);
  for (const [text,read] of [["标为已读",true],["标为未读",false]]) {
    await row.press("Shift+F10");
    await p.getByText(text,{exact:true}).click();
    assert.deepEqual(await p.evaluate(() => sent.at(-1)), {action:"mark",key:{row:"mr:1:3",read}});
    assert.equal(await row.evaluate(el=>el.classList.contains("unread")),!read);
  }
  await p.click("[data-control=search]");
  await p.getByText("最近搜索与筛选").waitFor();
  await p.locator("#copy-status").waitFor({state:"hidden"});
  await p.screenshot({path:"target/codeup-history.png"});
  await p.keyboard.press("ArrowDown");
  await p.keyboard.press("Enter");
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"recall",key:"cart"});
  await p.click("[data-control=search]");
  await p.getByText("清空历史").click();
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"button",key:"clear-history"});
  await p.click("#scope");
  await p.getByText("查找当前分支的 MR").click();
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"button",key:"current-branch"});
  await p.click("#scope");
  await p.click("[data-control=list-options]");
  await p.click("[data-order=createdAsc]");
  await p.fill("[name=createdFrom]", "2026-11-02");
  await p.fill("[name=createdThrough]", "2026-11-03");
  await p.locator("#options").screenshot({ path: "target/inbox-dates.png" });
  await p.click(".list-options [type=submit]");
  assert.deepEqual(await p.evaluate(() => {
    const {action,key} = sent.at(-1);
    return [action,key.order,new Date(key.from).getDate(),new Date(key.through).getHours()];
  }), ["options","createdAsc",2,23]);
  // The host overlays Options and Hide on the top right of the loaded frame.
  await p.addStyleTag({ content: ":root { --openidea-corner-inset-width: 64px; --openidea-corner-inset-height: 34px; }" });
  const checkHeader = async () => {
    const bar = await p.locator("#inbox-bar").boundingBox();
    const scope = await p.locator("#scope").boundingBox();
    const tools = await p.locator("#tools button").evaluateAll(buttons =>
      buttons.map(button => button.getBoundingClientRect().toJSON()));
    assert.equal(bar.y, 0);
    assert(bar.height >= 34);
    assert.equal(tools.length, 3);
    assert.equal(await p.locator("#tools [data-control=reset]").count(), 0);
    assert(scope.x + scope.width <= tools[0].left);
    for (const tool of tools) {
      assert.equal(tool.y + tool.height / 2, scope.y + scope.height / 2);
      assert(tool.right <= bar.width - 64);
    }
  };
  await checkHeader();
  const tabs = p.getByRole("tab");
  assert.equal(await tabs.count(), 4);
  assert.deepEqual(await tabs.locator(".count").allTextContents(), ["1","99+","0","99+"]);
  assert.equal(await tabs.nth(1).locator(".count").getAttribute("title"), "123");
  const positions = () => tabs.evaluateAll(nodes => nodes.map(tab => {
    const {x,y,width,height} = tab.getBoundingClientRect();
    return [x,y,width,height];
  }));
  const initialTabs = await positions();
  await p.evaluate(() => publishTotals([1,null,null,null]));
  assert(await tabs.nth(1).locator(".count").isHidden());
  const partial = await positions();
  assert.deepEqual(partial[0], initialTabs[0]);
  assert(partial[1][2] < initialTabs[1][2]);
  await p.evaluate(() => publishTotals([99,0,101,200]));
  assert.deepEqual(await tabs.locator(".count").allTextContents(), ["99","0","99+","99+"]);
  const updated = await positions();
  assert(updated[0][2] > initialTabs[0][2]);
  assert(updated[1][2] < initialTabs[1][2]);
  assert(updated[2][2] > initialTabs[2][2]);
  await p.evaluate(() => publishTotals([1,123,33,157]));
  const gaps = await tabs.evaluateAll(nodes => nodes.slice(1).map((tab, i) =>
    tab.getBoundingClientRect().left - nodes[i].querySelector(".count").getBoundingClientRect().right));
  assert(Math.max(...gaps) - Math.min(...gaps) < 1);
  await p.locator("#states").screenshot({path:"target/inbox-status.png"});
  await p.evaluate(() => publishTotals([1,123,0,124]));
  assert.deepEqual(await positions(), initialTabs);
  await tabs.first().press("ArrowRight");
  assert.deepEqual(await p.evaluate(() => sent.at(-1)), {action:"button",key:"openidea.choice.off.merged"});
  assert.deepEqual(await positions(), initialTabs);
  assert(await tabs.nth(1).evaluate(el => el === document.activeElement && el.getAttribute("aria-selected") === "true"));
  await p.keyboard.press("Home");
  assert(await tabs.first().evaluate(el => el === document.activeElement && el.tabIndex === 0));
  await p.setViewportSize({width:260,height:500});
  assert(await p.locator("#states").evaluate(el => el.scrollWidth === el.clientWidth));
  assert((await tabs.last().boundingBox()).y > (await tabs.first().boundingBox()).y);
  const narrowTabs = await positions();
  await p.evaluate(() => publishTotals([0,null,null,null]));
  assert.deepEqual(await positions(), narrowTabs);
  await p.setViewportSize({width:430,height:640});
  await p.getByRole("button",{name:"评审人：全部"}).press("ArrowDown");
  assert(await p.isVisible("#options input:focus"));
  await p.keyboard.press("Escape");
  // Rapid switches, including returning to the selected tab, use fresh action IDs.
  await p.evaluate(() => {
    const post = openidea.postMessage;
    window.holdStatus = () => {
      openidea.postMessage = text => {
        openidea.postMessage = post;
        window.releaseStatus = () => post(text);
      };
    };
    holdStatus();
    sent.length = 0;
  });
  await tabs.nth(1).click();
  await tabs.nth(2).click();
  await tabs.first().click();
  await p.waitForFunction(() => !document.body.hasAttribute("aria-busy"));
  assert.deepEqual(await p.evaluate(() => sent.map(r => r.key)),
    ["openidea.choice.off.closed","openidea.choice.off.opened"]);
  await p.evaluate(() => releaseStatus());
  assert.equal(await tabs.nth(1).getAttribute("aria-selected"), "false");
  assert.equal(await tabs.first().getAttribute("aria-selected"), "true");
  await p.evaluate(() => holdStatus());
  await tabs.nth(2).click();
  await p.getByRole("button",{name:"评审人：全部"}).click();
  await p.evaluate(() => releaseStatus());
  await p.waitForSelector("#options input:focus");
  await p.keyboard.press("Escape");
  await tabs.first().click();
  await p.evaluate(() => {
    window.badgeReplies = {};
    const original = openidea.postMessage;
    openidea.postMessage = text => {
      const {action, key, id} = JSON.parse(text);
      if (action === "counts") {
        badgeReplies[key] = count => receive(JSON.stringify({id, data:{
          status:String(count), states:[{id:"openidea.choice.on.opened",count}]
        }}));
      } else original(text);
    };
    window.publishList = countTicket => receive(JSON.stringify({event:"updated", review:{
      countTicket, rows:[{key:"mr:1:3",label:"!3 Review",detail:"Alex"}],
      toolbar:[], states:[{id:"openidea.choice.on.opened", label:"已开启",enabled:true,selected:true}]
    }}));
    publishList(99);
    publishList(1);
  });
  await p.waitForFunction(() => !!badgeReplies[1]);
  assert.deepEqual(await p.evaluate(() => Object.keys(badgeReplies)), ["1"]);
  await p.locator("#requests button").focus();
  assert.match(await p.innerText("#requests"), /!3 Review/);
  await p.evaluate(() => publishList(2));
  await p.waitForFunction(() => !!badgeReplies[2]);
  assert.equal(await p.evaluate(() => document.activeElement.dataset.request), "mr:1:3");
  assert(await p.isHidden("#states .count"));
  await p.evaluate(() => { badgeReplies[2](2); badgeReplies[1](1); });
  assert.equal(await p.innerText("#states .count"), "2");
  assert.match(await p.innerText("#states"), /已开启/);
  assert.equal(await p.evaluate(() => document.activeElement.dataset.request),"mr:1:3");
  await p.evaluate(() => act("load"));
  await p.clock.install();
  for (const [id, label] of [["refresh","刷新"],["new-mr","新建 MR"],["search","云端搜索"],["reset","重置筛选"]]) {
    if (id === "reset") await p.click("#scope");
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
  await p.setViewportSize({width:260,height:500});
  await p.click("#scope");
  assert(await p.locator("#options [aria-pressed=true] [data-icon=check]").isVisible());
  await p.getByText("全部合并请求").click();
  assert.equal(await p.getAttribute("#scope","title"), "全部合并请求");
  await checkHeader();
  await p.setViewportSize({width:225,height:500});
  const scopeBox = await p.locator("#scope").boundingBox();
  assert((await p.locator("#tools").boundingBox()).y >= scopeBox.y + scopeBox.height);
  assert(await p.locator("#scope").evaluate(el => el.scrollWidth <= el.clientWidth));
  await p.setViewportSize({width:430,height:640});
  await p.click("#filters button");
  await p.getByText("Alex",{exact:false}).last().click();
  const menuBeforeSearch = await p.locator("#options").boundingBox();
  await p.fill("#options input","Sam");
  assert.deepEqual(await p.locator("#options").boundingBox(), menuBeforeSearch);
  assert.doesNotMatch(await p.innerText("#options"), /没有匹配结果/);
  await p.press("#options input","Enter");
  assert.equal(await p.locator('#options [data-id="a"]').getAttribute("aria-pressed"),"true");
  await p.getByText("Sam").waitFor();
  await p.press("#options input","Enter");
  assert.equal(await p.locator('#options [data-id="b"]').getAttribute("aria-pressed"),"true");
  await p.screenshot({path:"target/inbox.png"});
  await p.click("#options .primary");
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"apply",key:["a","b"]});
  assert(await p.isVisible("#filters button:focus"));
  await p.click("#requests button:first-child");
  assert.equal(await p.evaluate(()=>sent.at(-1).key),"mr:1:3");
  const rows = [{key:"mr:1:3",label:"!3 Review",detail:"Alex"},{key:"mr:1:4",label:"!4 Update",detail:"Sam"}];
  const showRows = (rows, selected) => p.evaluate(
    review => receive(JSON.stringify({event:"updated",review})), {rows,selected,toolbar:[]});
  const select = key => p.evaluate(selected => receive(JSON.stringify({event:"selection",selected})), key);
  const pressed = p.locator("#requests [aria-pressed=true]");
  await showRows(rows, "mr:1:3");
  assert.match(await pressed.innerText(), /!3 Review/);
  await p.locator("#requests button").first().press("ArrowDown");
  assert.equal(await p.evaluate(() => document.activeElement.dataset.request),"mr:1:4");
  assert.match(await pressed.innerText(), /!3 Review/);
  await p.keyboard.press("Home");
  assert.equal(await p.evaluate(() => document.activeElement.dataset.request),"mr:1:3");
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
    receive(JSON.stringify({event:"updated", review:{rows:[{key:"no-repository", label:"当前项目未检测到 Codeup 远端"}], toolbar:[
      {id:"refresh", label:"刷新",icon:"refresh",enabled:true}
    ]}}));
  });
  await p.screenshot({path:"target/inbox-settings.png"});
  assert.equal(await p.getByRole("button",{name:"配置代码库"}).count(), 0);
  await p.getByRole("button",{name:"刷新",exact:true}).click();
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"button",key:"refresh"});
  await p.setViewportSize({width:260,height:500});
  await p.evaluate(() => {
    const original = openidea.postMessage;
    let target;
    const review = {rows:[], toolbar:[{id:"openidea.filter.target",label:"目标分支",enabled:true}]};
    openidea.postMessage = text => {
      const {id,action,key} = JSON.parse(text);
      const reply = data => receive(JSON.stringify({id,data}));
      if (action === "filter" && key === "target") {
        reply({selected:target ? [{name:target}] : [], rows:[{name:"main",defaultBranch:true},{name:"release"}]});
      } else if (action === "lookup") {
        reply({rows:[{name:key.query + "checkout"}]});
      } else if (action === "apply") {
        sent.push({action,key});
        target = key[0];
        if (target) reply({review});
        else window.finishClear = () => reply({review});
      } else original(text);
    };
    receive(JSON.stringify({event:"updated",review}));
  });
  const target = p.locator("#target-picker");
  const menu = p.locator("#target-menu");
  const search = menu.getByRole("combobox");
  await target.click();
  const bounds = await menu.boundingBox();
  assert(bounds.x >= 0 && bounds.x + bounds.width <= 260 && bounds.y + bounds.height <= 500);
  assert.equal(await menu.locator('[aria-selected="true"]').innerText(), "全部");
  assert.equal(await menu.locator(".branch-tag").innerText(), "默认");
  assert.equal(await menu.getByRole("button").count(), 0);
  await p.clock.fastForward(90_000);
  assert.equal(await p.getAttribute("body","aria-busy"), null);
  await search.fill("feature/");
  await p.clock.fastForward(250);
  assert.deepEqual(await menu.getByRole("option").locator(".ellipsis").allTextContents(), ["feature/checkout"]);
  await search.press("Escape");
  assert(await menu.isHidden());
  assert.equal(await p.evaluate(() => deferListUpdate()), false);
  assert(await target.evaluate(el => document.activeElement === el));
  await target.press("ArrowDown");
  assert.equal(await p.evaluate(() => deferListUpdate()), true);
  await search.fill("feature/");
  await p.clock.fastForward(250);
  await search.press("Enter");
  assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:"apply",key:["feature/checkout"]});
  await target.click();
  assert.equal(await menu.locator('[aria-selected="true"]').innerText(), "feature/checkout");
  await menu.getByText("全部").click();
  assert.equal(await p.getAttribute("body","aria-busy"),"true");
  await p.evaluate(() => {
    receive(JSON.stringify({event:"command", action:"scope", key:"mine"}));
    finishClear();
  });
  assert.deepEqual(await p.evaluate(()=>sent.slice(-2)),[{action:"apply",key:[]},{action:"scope",key:"mine"}]);
  assert.equal(await p.innerText("#error"),"");

  await p.evaluate(() => {
    const toolbar = [["author","发起人"],["reviewer","评审人"],["kinds","类型"],["target","目标分支"],["label","类标"]]
      .map(([id,label]) => ({id:"openidea.filter." + id,label,enabled:true}));
    const original = openidea.postMessage;
    openidea.postMessage = text => {
      const {id,action,key} = JSON.parse(text);
      if (action === "saveLabel") {
        sent.push({action,key});
        return receive(JSON.stringify({id,data:{id:"new",...key}}));
      }
      if (action !== "filter" || key !== "label") return original(text);
      receive(JSON.stringify({id,data:{selected:[],colors:["#006AD4","#2FA6A4"],rows:[
        {id:"bug",name:"Bug",color:"#ff0000",detail:"Label description"}
      ]}}));
    };
    receive(JSON.stringify({event:"updated",review:{toolbar,rows:[]}}));
  });
  const geometry = panel => panel.evaluate(el => {
    const row = el.querySelector(".option");
    const input = el.querySelector("input");
    const rect = el.getBoundingClientRect();
    const style = getComputedStyle(el);
    return {
      width:rect.width, radius:style.borderRadius, background:style.backgroundColor,
      height:row.getBoundingClientRect().height,
      inset:row.querySelector(".ellipsis").getBoundingClientRect().left - rect.left,
      search:input && [el.querySelector(".search-box").getBoundingClientRect().height,
        getComputedStyle(input).paddingInlineStart, getComputedStyle(input).boxShadow]
    };
  });
  await target.click();
  const reference = await geometry(menu);
  assert.equal(reference.search[2], "none");
  const options = p.locator("#options");
  for (const name of ["发起人","评审人","类型","类标"]) {
    const trigger = p.getByRole("button", {name,exact:true});
    await trigger.click();
    await options.locator(".option").first().waitFor();
    assert(await menu.isHidden());
    assert.deepEqual(await geometry(options), name === "类型" ? {...reference,search:null} : reference);
    assert.equal(await trigger.getAttribute("aria-expanded"), "true");
    if (name !== "类型") {
      assert(await options.locator(".search-box [data-icon=search]").isVisible());
      const input = options.getByRole("combobox");
      await input.press("ArrowDown");
      const cursor = await input.getAttribute("aria-activedescendant");
      await p.keyboard.press("Enter");
      assert(await input.evaluate(el => el === document.activeElement));
      assert.equal(await options.locator("#" + cursor).getAttribute("aria-selected"), "true");
      assert.equal(await options.locator("#" + cursor).getAttribute("aria-pressed"), "true");
    } else {
      await p.keyboard.press("ArrowDown");
      await p.keyboard.press("Space");
      assert.equal(await options.locator(".option:focus").getAttribute("aria-pressed"), "true");
    }
    if (name === "类标") {
      assert(await options.getByText("管理").isVisible());
      assert(await options.getByText("Label description").isVisible());
      assert.equal(await options.locator(".label-dot").evaluate(el => getComputedStyle(el).backgroundColor), "rgb(255, 0, 0)");
      await options.getByText("新建").click();
      const dialog = p.locator("#label-editor");
      assert(await dialog.isVisible());
      await dialog.locator("[name=labelName]").fill("Fix");
      await dialog.locator("[name=description]").fill("Repair");
      await dialog.getByRole("radio").last().click();
      await dialog.getByRole("button", {name:"保存",exact:true}).click();
      assert.deepEqual(await p.evaluate(() => sent.at(-1)), {
        action:"saveLabel", key:{name:"Fix",description:"Repair",color:"#2FA6A4"}
      });
      assert(await options.locator('[data-id="new"][aria-pressed=true]').isVisible());
    }
    const footer = await options.locator(".popup-actions").boundingBox();
    if (name === "类型") assert.equal(footer, null);
    else assert(footer.x >= 0 && footer.x + footer.width <= 260 && footer.y + footer.height <= 500);
    await p.keyboard.press("Escape");
    assert(await options.isHidden());
    assert.equal(await trigger.getAttribute("aria-expanded"), "false");
    assert(await trigger.evaluate(el => document.activeElement === el));
  }
  assert.deepEqual(await p.evaluate(()=>sent.filter(r => r.action==="apply").at(-1)),{action:"apply",key:[]});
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
  await memberProfiles();
  await returningToReviews();
  await confirmedWriteRefresh();
  await externalFileNavigation();
  await cloneSource();
  await inboxRepositories();
  await inbox();
  await inboxNavigation();
  await inboxStatusCache();
  await embeddedReview();
  await commentLine();
  await sharedMrControls();
  await dropdownHeights();
  await descriptionTemplates();
  await branchCreation();
  await branchDropdown();
  await creation();
  await versionMenus();
  await stableRefresh();
  await collapsedFacts();
  await mergedCommitCount();
  await independentReviewSections();
  await idleRecovery();
  await detail();
  await reviewSafeguards();
  await continuousReading();
  await collaboration();
  await requestOverview();
  await finishedRequestMetadata();
  await requestActivity();
  await reviewExtras();
  await readingFlow();
  await branchShortcuts();
  await draftRestore();
  assert.deepEqual(errors, []);
  console.log("Inbox, creation and detail interactions passed");
} finally {
  await browser.close();
}
