"use strict";

// Codeup discussions and draft line comments need controls outside the read-only host surface.
const reviewText = {
  expand: ["Expand all", "全部展开"], collapse: ["Collapse all", "全部折叠"],
  flat: ["Flat list", "平铺列表"], folders: ["Group by directory", "按目录分组"],
  locate: ["Locate file", "定位文件"], files: ["Files", "文件"],
  prev: ["Previous change", "上一处改动"], next: ["Next change", "下一处改动"],
  inline: ["Unified", "统一视图"], split: ["Side by side", "并排视图"],
  draft: ["Line comment / draft", "行评与草稿"],
  back: ["Back to native review", "返回原生评审"],
  native: ["Open in IDE Diff", "在 IDE Diff 中打开"], empty: ["Empty file", "空文件"],
  line: ["Add line comment", "添加行内评论"], retry: ["Retry", "重试"],
  reply: ["Publish reply", "发布回复"], number: ["Line number", "行号"],
  left: ["Left", "左侧"], right: ["Right", "右侧"],
  missingLine: ["Line not found in this file", "当前文件中没有这一行"],
  newline: ["No newline at end of file", "文件末尾无换行"],
};
const reviewLabel = key => reviewText[key][language];

async function showDiscussion(slot, revision, initialKey) {
  const pane = new ReviewPane(slot, revision);
  await pane.load(initialKey);
}

class ReviewPane {
  constructor(slot, revision) {
    this.revision = revision;
    this.tree = node("div", "rv-list");
    this.tools = node("div", "rv-tools");
    this.heading = node("div", "rv-tools");
    this.message = node("div", "rv-message");
    this.message.setAttribute("role", "alert");
    this.transcript = node("div", "rv-transcript");
    this.body = node("div", "rv-code");
    this.body.tabIndex = 0;
    this.selection = 0;
    this.split = slot.clientWidth >= 920;
    const side = node("div", "rv-side");
    const search = node("output", "rv-search");
    side.append(this.tools, this.tree, search);
    this.finder = quickSearch(this.tree, search, "button.rv-row", row => this.activate(row));
    this.tree.addEventListener("keydown", event => this.treeKey(event));
    const main = node("div", "rv-main");
    main.append(this.heading, this.message, this.transcript, this.body);
    slot.replaceChildren(side, main);
    this.body.onscroll = () => this.draw?.();
    const observer = new ResizeObserver(() => {
      if (!main.isConnected) observer.disconnect();
      else this.draw?.();
    });
    observer.observe(main);
  }

  send(kind, args = {}) {
    return request("review", { revision: this.revision, command: { kind, ...args } });
  }

  async load(key) {
    try {
      const data = await this.send("tree");
      if (!this.tree.isConnected) return;
      this.render(data);
      if (!data.discussion && data.selected) key = data.selected;
      const first = key || data.selected || data.rows.find(row => row.path || this.isThread(row))?.key;
      if (first) {
        if (key) await this.navigate("locate", key);
        await this.select(first);
      }
    } catch (error) {
      this.error(error, () => this.load(key));
    }
  }

  error(error, retry) {
    this.message.replaceChildren(node("span", "", error.message));
    if (retry) this.message.append(button(reviewLabel("retry"), retry, "link"));
  }

  activate(element) {
    const key = element.dataset.key;
    const row = this.data.rows.find(item => item.key === key);
    if (!row?.path) return element.click();
    return this.open(key);
  }

  treeKey(event) {
    if (event.isComposing || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    const row = this.data.rows.find(item => item.key === event.target.dataset.key);
    if (!row) return;
    event.preventDefault();
    const right = event.key === "ArrowRight";
    if (row.expandable && Boolean(row.expanded) !== right) return event.target.click();
    const key = right ? this.data.rows.find(item => item.parent === row.key)?.key : row.parent;
    this.treeRows.get(key)?.focus();
  }

  async navigate(kind, key) {
    if (this.navigating) return;
    this.navigating = true;
    try {
      this.render(await this.send("navigate", { event: { kind, key } }));
      if (kind === "locate" || kind === "setGrouping") this.reveal();
    } catch (error) {
      this.error(error);
    } finally {
      this.navigating = false;
    }
  }

  isThread(row) {
    return this.data.discussion && row.key.startsWith("thread:");
  }

  render(data) {
    const focusKey = this.tree.contains(document.activeElement) ? document.activeElement.dataset.key : null;
    this.data = data;
    this.tools.replaceChildren();
    if (!data.discussion) this.tools.append(
      iconButton(reviewLabel(data.flat ? "folders" : "flat"), data.flat ? "folder" : "list", () => this.navigate("setGrouping", !data.flat))
    );
    if (data.rows.some(row => row.expandable)) this.tools.append(
      iconButton(reviewLabel("locate"), "locate", () => this.key && this.navigate("locate", this.key)),
      iconButton(reviewLabel("expand"), "expand-all", () => this.navigate("expandAll")),
      iconButton(reviewLabel("collapse"), "collapse-all", () => this.navigate("collapseAll"))
    );
    const status = node("span", "rv-caption", data.status);
    status.title = data.status || "";
    this.tools.append(status);
    this.allowLine = data.toolbar.some(b => b.id === "add-line-comment");
    this.treeRows = new Map();
    const fragment = document.createDocumentFragment();
    const children = new Map([[null, 0]]);
    for (const row of data.rows) {
      const depth = children.get(row.parent);
      if (depth == null) continue;
      if (row.expanded) children.set(row.key, depth + 1);
      const actionable = row.path || this.isThread(row);
      const el = row.expandable || actionable ? button("", event => {
        if (event.detail > 1 || this.writing) return;
        if (row.expandable) return this.navigate(row.expanded ? "collapse" : "expand", row.key);
        if (row.key !== this.key) void this.select(row.key);
      }, "rv-row") :
        node("div", "rv-row");
      el.style.setProperty("--row-indent", 7 + depth * 13 + "px");
      el.title = row.path || row.label;
      if (row.expandable) el.setAttribute("aria-expanded", String(row.expanded));
      el.dataset.key = row.key;
      if (actionable) {
        el.setAttribute("aria-pressed", String(row.key === this.key));
        if (row.path) el.ondblclick = () => this.activate(el);
      }
      if (row.expandable) {
        el.append(iconNode(row.expanded ? "chevron-down" : "chevron-right"), iconNode("folder"));
      } else if (this.isThread(row)) {
        el.append(iconNode("review-comment"));
      } else if (row.path) {
        el.append(changeIcon(row.path, row.status));
      } else if (expui.has(row.icon)) {
        el.append(iconNode(row.icon));
      }
      el.append(node("span", "rv-name find-text", row.label));
      if (row.detail) el.append(node("span", "rv-detail", row.detail));
      this.treeRows.set(row.key, el);
      fragment.append(el);
    }
    this.tree.replaceChildren(fragment);
    this.finder.refresh();
    if (focusKey) this.treeRows.get(focusKey)?.focus({ preventScroll: true });
  }

  reveal() {
    this.treeRows.get(this.key)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  async open(key) {
    try { await this.send("open", { key }); }
    catch (error) { this.error(error); }
  }

  async action(kind, args) {
    if (this.writing) return;
    this.writing = true;
    const ticket = this.selection;
    try {
      const data = await this.send(kind, args);
      if (ticket !== this.selection || !this.tree.isConnected) return;
      this.message.replaceChildren();
      if (kind === "button" && ["resolve", "reopen"].includes(args.id)) {
        await this.refreshDiscussion(data);
      }
    } catch (error) {
      if (ticket === this.selection) this.error(error);
    } finally {
      this.writing = false;
    }
  }

  compose(key, target) {
    const row = this.data.rows.find(r => r.key === key);
    if (!row || this.writing || key !== this.key) return;
    composeReview({key, target, path:row.path, reply:!target, send: async command => {
      if (key !== this.key || !this.tree.isConnected || this.writing) throw new Error(t("editStale"));
      this.writing = true;
      try {
        const result = await this.send(command.kind, command);
        if (command.kind === "reply") await this.refreshDiscussion(result);
      } finally { this.writing = false; }
    }});
  }

  async refreshDiscussion(data) {
    if (!this.tree.isConnected) return;
    if (!data.discussion) {
      // The write succeeded but the host fell back to Files. Retry only the read.
      this.draw = null;
      for (const el of [this.tree, this.tools, this.heading, this.transcript, this.body]) el.replaceChildren();
      this.error(new Error(t("savedReload")), () => navigate(page));
      return;
    }
    this.render(data);
    await this.select(data.selected || data.rows.find(row => this.isThread(row) || row.path)?.key);
  }

  async select(key) {
    closeComposer();
    const ticket = ++this.selection;
    this.treeRows.get(this.key)?.setAttribute("aria-pressed", "false");
    this.key = key;
    this.treeRows.get(key)?.setAttribute("aria-pressed", "true");
    this.reveal();
    this.message.replaceChildren();
    this.heading.replaceChildren();
    this.transcript.replaceChildren();
    this.body.replaceChildren();
    this.draw = null;
    const row = this.data.rows.find(r => r.key === key);
    if (!row) return;
    try {
      if (this.isThread(row)) {
        const data = await this.send("select", { key });
        if (ticket !== this.selection) return;
        // Selection updates the transcript and actions, not the tree. Keep the
        // actual button alive for the second click of a double-click.
        this.data = data;
        this.transcript.textContent = data.transcript || row.label;
        this.transcript.scrollTop = 0;
        for (const action of data.toolbar) {
          const activate = action.id === "reply" ? () => this.compose(key) : () => this.action("button", { id: action.id, key });
          this.heading.append(button(action.label, activate, "rv-tool"));
        }
      }
      if (!row.path) return;
      const name = node("span", "rv-caption", row.path);
      name.title = row.path;
      this.heading.append(name);
      if (!this.data.toolbar.some(action => action.id === "open-line")) {
        this.heading.append(iconButton(reviewLabel("native"), "diff", () => this.open(key)));
      }
      const file = await this.send("preview", { key });
      if (ticket !== this.selection || !this.body.isConnected) return;
      const layout = button("", () => {
        this.split = !this.split;
        display();
      }, "icon-button");
      const display = () => {
        layout.replaceChildren(iconNode(this.split ? "diff-unified" : "diff-side-by-side"));
        layout.title = reviewLabel(this.split ? "inline" : "split");
        layout.setAttribute("aria-label", layout.title);
        this.display(file);
      };
      const range = file.leftLabel + " → " + file.rightLabel;
      name.title += "\n" + range;
      name.append(node("span", "rv-range", "  ·  " + range));
      if (file.hunks.length) this.heading.append(
        iconButton(reviewLabel("prev"), "arrow-up", () => this.jump(-1)), iconButton(reviewLabel("next"), "arrow-down", () => this.jump(1))
      );
      this.heading.append(layout);
      display();
    } catch (error) {
      if (ticket === this.selection) this.error(error, () => this.select(key));
    }
  }

  jump(direction) {
    const top = Math.round(this.body.scrollTop / this.height);
    const current = this.current;
    const position = current && Math.abs(this.body.scrollTop - current.top) < 1 ? current.line : top;
    const target = direction > 0 ? this.offsets.find(n => n > position) ?? this.offsets[0] :
      this.offsets.findLast(n => n < position) ?? this.offsets.at(-1);
    this.body.scrollTop = Math.max(0, target - 3) * this.height;
    this.current = { line: target, top: this.body.scrollTop };
    this.draw(true);
  }

  display(file) {
    const lines = text => text?.match(/[^\n]*\n|[^\n]+$/g) || [];
    const left = lines(file.left), right = lines(file.right);
    const bands = [];
    let count = 0, previous = 0;
    this.offsets = [];
    let anchor;
    const add = (a, b, n, m, changed) => {
      const size = Math.max(n, m);
      if (!size) return;
      const old = this.data.side === "left";
      const delta = this.data.line - 1 - (old ? a : b);
      if (delta >= 0 && delta < (old ? n : m)) anchor = count + delta;
      bands.push({ start: count, end: count + size, a, b, n, m, changed });
      count += size;
    };
    for (const [a, end, b, after] of file.hunks) {
      const same = a - previous;
      add(previous, b - same, same, same, false);
      this.offsets.push(count);
      if (this.split) add(a, b, end - a, after - b, true);
      else {
        add(a, b, end - a, 0, true);
        add(end, b, 0, after - b, true);
      }
      previous = end;
    }
    const tail = left.length - previous;
    add(previous, right.length - tail, tail, tail, false);
    if (!count) {
      this.body.replaceChildren(node("p", "rv-empty", reviewLabel("empty")));
      return;
    }

    // Use a fixed-height window so large files never create a DOM node per line.
    this.height = parseFloat(getComputedStyle(this.body).lineHeight);
    const canvas = node("div", "rv-canvas");
    canvas.style.height = count * this.height + "px";
    const block = node("div", this.split ? "rv-block rv-split" : "rv-block");
    canvas.append(block);
    this.body.replaceChildren(canvas);
    this.body.scrollLeft = 0;
    this.body.scrollTop = Math.max(0, (anchor ?? this.offsets[0] ?? 0) - 4) * this.height;
    let drawn;
    this.current = { line: anchor ?? this.offsets[0] ?? 0, top: this.body.scrollTop };
    this.draw = (force = false) => {
      const start = Math.max(0, Math.floor(this.body.scrollTop / this.height) - 12);
      const end = Math.min(count, start + Math.ceil(this.body.clientHeight / this.height) + 24);
      if (!force && drawn === start + ":" + end) return;
      drawn = start + ":" + end;
      block.style.top = start * this.height + "px";
      const fragment = document.createDocumentFragment();
      for (const band of bands) {
        if (band.end <= start) continue;
        if (band.start >= end) break;
        for (let i = Math.max(start, band.start); i < Math.min(end, band.end); i++) {
          const d = i - band.start;
          const a = d < band.n ? band.a + d : null, b = d < band.m ? band.b + d : null;
          const row = node("div", "rv-line" + (i === this.current.line && (anchor != null || this.offsets.length) ? " rv-anchor" : ""));
          const old = this.number("left", a);
          const next = this.number("right", b);
          if (this.split) {
            row.append(this.cell(a == null ? null : left[a], band.changed ? "del" : "", old),
              this.cell(b == null ? null : right[b], band.changed ? "add" : "", next));
          } else {
            row.append(this.cell(b == null ? left[a] : right[b], !band.changed ? "" : b == null ? "del" : "add", old, next));
          }
          fragment.append(row);
        }
      }
      block.replaceChildren(fragment);
    };
    this.draw();
  }

  number(side, line) {
    if (line == null) return node("span", "rv-number");
    if (!this.allowLine) return node("span", "rv-number", line + 1);
    const key = this.key;
    const el = button(line + 1, () => this.compose(key, {
      rowKey: key, comparisonKey: key, side, line,
    }), "rv-number");
    el.prepend(iconNode("plus"));
    el.title = reviewLabel("line") + " · " + side + " " + (line + 1);
    return el;
  }

  cell(text, mark, ...numbers) {
    const el = node("div", "rv-cell " + (text == null ? "pad" : mark));
    el.append(...numbers);
    if (text != null) {
      el.append(node("span", "rv-sign", mark === "add" ? "+" : mark === "del" ? "−" : " "));
      const content = node("span", "rv-source", text.replace(/\r?\n$/, ""));
      el.append(content);
      if (!text.endsWith("\n")) {
        const eol = node("span", "rv-eol");
        eol.append(iconNode("new-line"), reviewLabel("newline"));
        el.append(eol);
      } else if (mark && text.endsWith("\r\n")) el.append(node("span", "rv-eol", " CRLF"));
    }
    return el;
  }
}
