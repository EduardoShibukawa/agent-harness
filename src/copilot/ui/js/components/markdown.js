import {el, table} from "../dom.js";

// Inline: **bold**, `code`, _italic_ (not snake_case) and bare http(s) URLs, which become links.
const INLINE_RE = /(\*\*[^*]+\*\*|`[^`]+`|(?<![\w*])_[^_\n]+_(?!\w)|https?:\/\/[^\s<>()]*[^\s<>().,;:!?'"])/g;
const LIST_RE = /^(?:[-*]|\d+[.)])\s+(.+)$/;

// Bold and italic may hold `code`, **bold** or links (UX-17): their text is parsed again, and
// `children` is set only when it holds more than plain text.
const nested = (type, text) => {
  const children = inlineTokens(text);
  return children.some(child => child.type !== "text") ? {type, text, children} : {type, text};
};

export function inlineTokens(text) {
  return String(text ?? "").split(INLINE_RE).map((part, index) => {
    if (index % 2 === 0) return {type: "text", text: part};
    if (part.startsWith("**")) return nested("strong", part.slice(2, -2));
    if (part.startsWith("`")) return {type: "code", text: part.slice(1, -1)};
    if (part.startsWith("_")) return nested("em", part.slice(1, -1));
    return {type: "link", text: part, href: part};
  }).filter(token => token.type !== "text" || token.text);
}

const cells = text => text.replace(/^\||\|$/g, "").split("|").map(cell => cell.trim());

// Blocks: tables, `- ` / `1. ` lists, `#` headings, `> ` quotes (as paragraphs) and paragraphs.
export function parseBlocks(text) {
  const lines = String(text ?? "").split("\n").map(line => line.trim());
  const blocks = [];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.startsWith("|") && /^\|?[\s\-:|]+$/.test(lines[i + 1] ?? "") && lines[i + 1].includes("---")) {
      const headings = cells(line);
      const rows = [];
      i += 2;
      while (lines[i]?.startsWith("|")) rows.push(cells(lines[i++]));
      i--;
      blocks.push({type: "table", headings, rows});
    } else if (LIST_RE.test(line)) {
      const ordered = /^\d/.test(line);
      const items = [];
      while (LIST_RE.test(lines[i] ?? "") && /^\d/.test(lines[i]) === ordered) items.push(lines[i++].match(LIST_RE)[1]);
      i--;
      blocks.push({type: "list", ordered, items});
    } else if (line) {
      const heading = line.match(/^#{1,6}\s+(.+)$/);
      blocks.push(heading ? {type: "heading", text: heading[1]} : {type: "paragraph", text: line.replace(/^>\s+/, "")});
    }
  }
  return blocks;
}

const render = tokens => tokens.map(token => {
  if (token.type === "strong") return el("strong", {}, token.children ? render(token.children) : token.text);
  if (token.type === "code") return el("code", {}, token.text);
  if (token.type === "em") return el("em", {}, token.children ? render(token.children) : token.text);
  if (token.type === "link") return el("a", {href: token.href, target: "_blank", rel: "noopener noreferrer"}, token.text);
  return token.text;
});
const inline = text => render(inlineTokens(text));

// A markdown table keeps its own scroll box and stays keyboard reachable: a phone scrolls the
// table instead of widening the message (UX-26, WCAG 2.1.1).
const scrollable = node => {
  node.setAttribute("tabindex", "0");
  node.setAttribute("role", "region");
  node.setAttribute("aria-label", "Scrollable table");
  return node;
};

export function markdown(text) {
  return el("div", {class: "markdown stack"}, parseBlocks(text).map(block => {
    if (block.type === "table") return scrollable(table(block.headings, block.rows.map(row => row.map(inline))));
    if (block.type === "list") return el(block.ordered ? "ol" : "ul", {}, block.items.map(item => el("li", {}, inline(item))));
    return el(block.type === "heading" ? "h3" : "p", {}, inline(block.text));
  }));
}
