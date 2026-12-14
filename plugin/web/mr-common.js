"use strict";

const wipPrefix = /^(?:\[wip\]\s*)+/i;
const $ = (id) => document.getElementById(id);
let language = 0;
const t = (key) => strings[key][language];
const node = (tag, className, text) => {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text != null) element.textContent = text;
  return element;
};
const button = (label, onClick, className) => {
  const element = node("button", className, label);
  element.type = "button";
  element.addEventListener("click", onClick);
  return element;
};

let sequence = 0;
const pending = new Map();
function request(action, payload) {
  return new Promise((resolve, reject) => {
    const id = ++sequence;
    // Allow the host’s 60-second background task to finish and send its reply.
    const timeout = setTimeout(() => {
      pending.delete(id);
      reject(new Error(t("timeout")));
    }, 65_000);
    pending.set(id, ({ data, error }) => {
      clearTimeout(timeout);
      if (error) reject(new Error(error));
      else resolve(data);
    });
    openidea.postMessage(JSON.stringify({ ...payload, id, action }));
  });
}

// A native review is above the web frame. Reserve just the overlapping menu area.
function prepareReviewMenus(menus, panels) {
  function fit() {
    const panel = panels.find(p => !p.hidden);
    if (!panel) return;
    const menu = menus.find(m => !m.hidden && !m.closest("details:not([open])") && m.getClientRects().length);
    const slot = panel.querySelector(".native-review");
    if (!slot) return;
    if (!menu) {
      slot.style.marginTop = "";
      return;
    }
    const top = slot.getBoundingClientRect().top - parseFloat(getComputedStyle(slot).marginTop);
    slot.style.marginTop = Math.max(0, Math.ceil(menu.getBoundingClientRect().bottom + 6 - top)) + "px";
  }
  const observer = new ResizeObserver(fit);
  for (const el of [...menus, ...panels]) observer.observe(el);
  window.addEventListener("resize", fit);
  return fit;
}

function authorAvatar(name, count = 2) {
  const letters = Array.from(name.trim());
  const initials = count > 1 && /\p{Script=Han}/u.test(name) ? letters.slice(-count) : letters.slice(0, count);
  const avatar = node("span", "author-avatar", initials.join(""));
  avatar.setAttribute("aria-hidden", "true");
  const hue = letters.reduce((value, ch) => (value * 31 + ch.codePointAt(0)) % 360, 0);
  avatar.style.setProperty("--avatar-hue", hue);
  return avatar;
}

let sample;
async function initTab(onEvent) {
  const { params } = await openidea.tab.get();
  const scope = JSON.parse(params);
  sample = scope.sample;
  language = scope.locale?.startsWith("zh") ? 1 : 0;
  document.documentElement.lang = language ? "zh-CN" : "en";
  openidea.onMessage((text) => {
    const message = JSON.parse(text);
    if (message.event) return onEvent?.(message);
    const resolve = pending.get(message.id);
    if (resolve) {
      pending.delete(message.id);
      resolve(message);
    }
  });

  return scope;
}

const editorStrings = {
  copySha: ["Copy commit SHA", "复制提交 SHA"],
  copied: ["Copied", "已复制"],
  copyDenied: ["Select and copy the SHA manually, or allow clipboard access in plugin settings.", "可手动复制完整 SHA，或在插件设置中允许写入剪贴板。"],
  committedAt: ["Committed on", "提交于"],
  headingOne: ["Heading 1", "一级标题"],
  headingThree: ["Heading 3", "三级标题"],
  previewDescription: ["Preview", "预览"],
  markdownPreview: ["Markdown preview", "Markdown 预览"],
  formatting: ["Markdown formatting", "Markdown 格式"],
  bold: ["Bold", "加粗"],
  italic: ["Italic", "斜体"],
  headingFormat: ["Heading", "小标题"],
  listFormat: ["List", "列表"],
  numberedList: ["Numbered list", "编号列表"],
  linkFormat: ["Link", "链接"],
  unknownDate: ["Unknown date", "日期未知"],
  commitBack: ["Back to commits", "返回提交列表"],
  viewCommit: ["Open commit", "查看提交"],
  commitDetails: ["Commit details", "提交说明"],
};

function dateText(value) {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const pad = n => String(n).padStart(2, "0");
  return date.getFullYear() + "-" + pad(date.getMonth() + 1) + "-" + pad(date.getDate()) +
    " " + pad(date.getHours()) + ":" + pad(date.getMinutes());
}

function markdownControls(editor, preview, send, emptyText) {
  const controls = editor.closest(".description-editor").querySelector(".description-controls");
  controls.innerHTML = `
    <button type="button" class="preview-toggle" aria-pressed="false">
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1 8Q8 -2 15 8Q8 18 1 8Z"/><circle cx="8" cy="8" r="2"/></svg>

    </button>
    <div class="formatting" role="group" aria-label="Markdown formatting">
      <button type="button" data-format="bold"><b>B</b></button>
      <button type="button" data-format="italic"><i>I</i></button>
      <button type="button" data-format="headingOne">H<sub>1</sub></button>
      <button type="button" data-format="headingFormat">H<sub>2</sub></button>
      <button type="button" data-format="headingThree">H<sub>3</sub></button>
      <button type="button" data-format="linkFormat">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 10l4-4M7 5l2.5-2.5a3 3 0 0 1 4.2 4.2L11 9.4M9 11l-2.5 2.5a3 3 0 0 1-4.2-4.2L5 6.6"/></svg>
      </button>
      <button type="button" data-format="numberedList">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1.5 3L3 2v4M1.5 10a1.4 1.4 0 1 1 2.4 1L1.5 14H4M7 4h7M7 12h7"/></svg>
      </button>
      <button type="button" data-format="listFormat">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2 3h.5M2 8h.5M2 13h.5M6 3h8M6 8h8M6 13h8"/></svg>
      </button>
    </div>`;
  const toggle = controls.querySelector(".preview-toggle");
  toggle.id = "preview-" + editor.id;
  toggle.setAttribute("aria-controls", preview.id);
  const buttons = controls.querySelector(".formatting");
  buttons.setAttribute("aria-label", t("formatting"));
  preview.setAttribute("aria-label", t("markdownPreview"));
  toggle.title = t("previewDescription");
  toggle.setAttribute("aria-label", t("previewDescription"));
  toggle.addEventListener("click", () => void toggleMarkdownPreview());
  const delimiters = {
    bold: ["**", "**"], italic: ["*", "*"], headingOne: ["# ", ""], headingFormat: ["## ", ""], headingThree: ["### ", ""],
    listFormat: ["- ", ""], numberedList: ["1. ", ""], linkFormat: ["[", "](https://)"],
  };
  for (const format of buttons.querySelectorAll("[data-format]")) {
    const label = format.dataset.format;
    const [before, after] = delimiters[label];
    format.addEventListener("click", () => {
      const { selectionStart, selectionEnd } = editor;
      const selected = editor.value.slice(selectionStart, selectionEnd);
      editor.setRangeText(before + selected + after, selectionStart, selectionEnd);
      editor.focus();
      if (label === "linkFormat" && selected) {
        const linkStart = selectionStart + before.length + selected.length + 2;
        editor.setSelectionRange(linkStart, linkStart + 8);
      } else {
        editor.setSelectionRange(selectionStart + before.length, selectionEnd + before.length);
      }
      editor.dispatchEvent(new Event("input", { bubbles: true }));
    });
    format.title = t(label);
    format.setAttribute("aria-label", t(label));
  }

  let previewRequest = 0;
  function showMarkdownPreview(show) {
    previewRequest++;
    toggle.removeAttribute("aria-busy");
    toggle.setAttribute("aria-pressed", String(show));
    editor.hidden = show;
    buttons.hidden = show;
    preview.hidden = !show;
  }

  async function toggleMarkdownPreview() {
    if (!preview.hidden || toggle.hasAttribute("aria-busy")) {
      showMarkdownPreview(false);
      editor.focus();
      return;
    }
    const text = editor.value;
    if (!text.trim()) {
      preview.replaceChildren(node("p", "muted", emptyText));
      showMarkdownPreview(true);
      return;
    }
    const token = ++previewRequest;
    toggle.setAttribute("aria-busy", "true");
    try {
      const { html } = await send("markdown", { text });
      // The component renderer strips user HTML, network resources and navigation.
      if (token === previewRequest && text === editor.value) preview.innerHTML = html;
    } catch (error) {
      if (token === previewRequest && text === editor.value) preview.replaceChildren(node("p", "error", error.message));
    } finally {
      if (token === previewRequest) showMarkdownPreview(text === editor.value);
    }
  }

  editor.addEventListener("invalid", () => showMarkdownPreview(false));
  return showMarkdownPreview;
}
