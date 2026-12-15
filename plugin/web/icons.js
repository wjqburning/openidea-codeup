"use strict";

// WebViews have no access to the host's icon registry. Only insert bundled
// markup, never a file path or SVG from a Codeup response.
const iconTemplates = new Map();
function iconNode(name) {
  let svg = iconTemplates.get(name);
  if (!svg) {
    const template = document.createElement("template");
    template.innerHTML = expui.get(name);
    svg = template.content.firstElementChild;
    iconTemplates.set(name, svg);
  }
  return svg.cloneNode(true);
}

function mountIcons(root) {
  for (const el of root.querySelectorAll("[data-ide-icon]")) {
    const svg = iconNode(el.dataset.ideIcon);
    if (el.localName === "i") el.replaceWith(svg);
    else el.replaceChildren(svg);
  }
}
mountIcons(document);
for (const template of document.querySelectorAll("template")) mountIcons(template.content);

function iconButton(label, icon, click) {
  const control = button("", click, "icon-button");
  control.title = label;
  control.setAttribute("aria-label", label);
  control.append(iconNode(icon));
  return control;
}

const fileIcons = new Map();
for (const [type, extensions] of Object.entries({
  ts: "ts mts cts", js: "js mjs cjs", json: "json jsonc json5", md: "md mdx markdown",
  html: "html htm", css: "css", xml: "xml", yaml: "yml yaml", toml: "toml", java: "java",
  python: "py pyi", sql: "sql", shell: "sh bash zsh", patch: "diff patch",
})) {
  for (const ext of extensions.split(" ")) fileIcons.set(ext, "file-" + type);
}

// Keep the change kind distinguishable without relying on file-name color.
function changeIcon(path, status) {
  const ext = /\.([^.\/]+)$/.exec(path)?.[1].toLowerCase();
  const icon = node("span", "change-icon");
  icon.append(iconNode(fileIcons.get(ext) || "file"));
  const badge = { added: "plus", deleted: "minus", renamed: "arrow-right", modified: "edit" }[status];
  if (badge) {
    icon.dataset.change = status;
    icon.append(iconNode(badge));
  }
  return icon;
}
