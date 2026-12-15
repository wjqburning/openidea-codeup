// Regenerate with --write after reviewing changes to Cargo.lock or bundled icons.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const { packages } = JSON.parse(execFileSync("cargo", [
  "metadata", "--locked", "--offline", "--format-version", "1",
  "--filter-platform", "wasm32-wasip2",
], { cwd: root, encoding: "utf8" }));

const header = `Codeup for OpenIDEA

The plugin and its built-in merge request templates are distributed under
the Apache License 2.0. See LICENSE for the full text.

OpenIDEA
Copyright 2026 OpenIDEA contributors

This product includes the OpenIDEA Rust plugin SDK and selected expUI icons
from https://github.com/l0ng-ai/openidea/tree/v0.1.60 (Apache License 2.0).
The plugin adapts SVG markup and colors for inline use in themed WebViews.
Individual icon credits appear in web/expui.js.

This product includes software and icons developed by JetBrains s.r.o. and
contributors as part of the IntelliJ Platform (https://github.com/JetBrains/intellij-community,
https://github.com/JetBrains/intellij-plugins), licensed under the Apache License 2.0.
Copyright 2000-2026 JetBrains s.r.o. and contributors.

OpenIDEA is not affiliated with, endorsed by or sponsored by JetBrains s.r.o.
IntelliJ and IntelliJ IDEA are trademarks of JetBrains s.r.o.

Additional notices for the Rust dependency graph (including build tools)
follow. Where offered as an alternative, Apache License 2.0 is used.`;

const apache = new Set([
  "Apache-2.0", "MIT OR Apache-2.0", "Apache-2.0 OR MIT", "MIT/Apache-2.0",
  "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
]);
const texts = new Map();
const read = path => readFileSync(path, "utf8").replaceAll("\r\n", "\n").trimEnd();
for (const { name, version, license, manifest_path } of packages) {
  if (apache.has(license)) continue;
  const files = {
    "MIT": ["LICENSE-MIT", "LICENSE"],
    "Unlicense OR MIT": ["LICENSE-MIT"],
    "Zlib": ["LICENSE"],
    "(MIT OR Apache-2.0) AND Unicode-3.0": ["LICENSE-UNICODE"],
  }[license];
  if (!files) throw new Error(`Review the license for ${name} ${version} (${license})`);
  const dir = dirname(manifest_path);
  const file = files.find(file => existsSync(join(dir, file)));
  if (!file) throw new Error(`Missing license text for ${name} ${version}`);
  const text = read(join(dir, file));
  if (!texts.has(text)) texts.set(text, []);
  texts.get(text).push(`${name} ${version}`);
}

const sections = Array.from(texts, ([text, crates]) => crates.sort().join(", ") + "\n\n" + text);
const notice = [header, ...sections.sort()].join("\n\n------------------------------------------------------------\n\n");
const path = join(root, "plugin/NOTICE");
if (process.argv[2] === "--write") writeFileSync(path, notice + "\n");
else if (read(path) !== notice) throw new Error("Review and regenerate plugin/NOTICE with node scripts/notices.mjs --write");
