#!/usr/bin/env node
// Writes CHANGELOG.md into the promo page's Changelog dialog (docs/index.html, between the
// `changelog:start` and `changelog:end` markers), every released version newest first.
// An "Unreleased" section is left out. scripts/release.sh runs this after updating the version.
//
//   node scripts/changelog-html.mjs [CHANGELOG.md] [docs/index.html]

import { readFileSync, writeFileSync } from "node:fs";

const [changelogPath = "CHANGELOG.md", pagePath = "docs/index.html"] = process.argv.slice(2);
const START = "<!-- changelog:start -->";
const END = "<!-- changelog:end -->";

const escape = (text) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** `code`, **bold** and [links](url), on escaped text. */
function inline(text) {
  return escape(text)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
    .replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g, '<a href="$2">$1</a>');
}

const MONTHS = [
  "January", "February", "March", "April", "May", "June",
  "July", "August", "September", "October", "November", "December",
];

/** "2026-12-02" → "2 December 2026"; anything else as it is. */
function longDate(date) {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date.trim());
  if (!match) return date.trim();
  const [, year, month, day] = match;
  return `${Number(day)} ${MONTHS[Number(month) - 1]} ${year}`;
}

/** The versions of CHANGELOG.md: heading, date and the lines under it. */
function versions(markdown) {
  const result = [];
  let current = null;
  for (const line of markdown.split(/\r?\n/)) {
    const heading = /^## (.+)$/.exec(line);
    if (heading) {
      const [version, date = ""] = heading[1].split(/\s+[—–-]\s+/);
      current = /^unreleased$/i.test(version.trim())
        ? null
        : { version: version.trim(), date, lines: [] };
      if (current) result.push(current);
      continue;
    }
    current?.lines.push(line);
  }
  return result;
}

/** A version's notes: "### Added" kinds, bullet lists and paragraphs. */
function body(lines) {
  const out = [];
  let list = null;
  let paragraph = [];
  const flush = () => {
    if (paragraph.length) out.push(`<p>${inline(paragraph.join(" "))}</p>`);
    paragraph = [];
    if (list) out.push(`<ul>${list.map((item) => `<li>${inline(item)}</li>`).join("")}</ul>`);
    list = null;
  };
  for (const raw of lines) {
    const line = raw.trimEnd();
    const kind = /^### (.+)$/.exec(line);
    const item = /^[-*] (.+)$/.exec(line);
    if (kind) {
      flush();
      const name = kind[1].trim();
      out.push(`<h4 class="cl-kind" data-kind="${escape(name.toLowerCase())}">${inline(name)}</h4>`);
    } else if (item) {
      if (paragraph.length) flush();
      list ??= [];
      list.push(item[1]);
    } else if (/^\s+\S/.test(line) && list) {
      // A bullet carried on to the next line.
      list[list.length - 1] += ` ${line.trim()}`;
    } else if (line.trim() === "") {
      flush();
    } else {
      if (list) flush();
      paragraph.push(line.trim());
    }
  }
  flush();
  return out.join("\n");
}

const all = versions(readFileSync(changelogPath, "utf8"));
if (all.length === 0) {
  console.error(`${changelogPath} has no released version.`);
  process.exit(1);
}
const html = all
  .map(
    ({ version, date, lines }, index) => `<section class="cl-version" id="v${escape(version)}">
<h3>${escape(version)}${index === 0 ? ' <span class="cl-latest">Latest</span>' : ""}${date ? ` <span class="cl-date">${escape(longDate(date))}</span>` : ""}</h3>
${body(lines)}
</section>`,
  )
  .join("\n");

const page = readFileSync(pagePath, "utf8");
const start = page.indexOf(START);
const end = page.indexOf(END);
if (start < 0 || end < start) {
  console.error(`${pagePath} has no ${START} … ${END} block.`);
  process.exit(1);
}
writeFileSync(pagePath, `${page.slice(0, start + START.length)}\n${html}\n${page.slice(end)}`);
console.log(`Changelog on the page: ${all.map((v) => v.version).join(", ")}`);
