import {button, el} from "../dom.js";

let serial = 0;

export function dialog(title, {side, wide, onClose} = {}) {
  const id = `dialog-${++serial}`;
  const node = el("dialog", {"aria-labelledby": id, class: side ? `drawer ${side}` : null, "data-ui": wide ? "wide" : null});
  const close = button("Close", () => node.close(), {autofocus: true});
  const content = el("div", {class: "dialog-content stack"});
  node.append(el("header", {class: "dialog-content row spread"}, el("h2", {id}, title), close), content);
  node.addEventListener("keydown", event => {
    if (event.key !== "Tab" || event.defaultPrevented) return;
    const targets = [...node.querySelectorAll("a[href], button, input, select, textarea, summary, [tabindex]")]
      .filter(item => (item.tabIndex >= 0 || item.tagName === "SUMMARY") &&
        !item.matches(":disabled") && item.getClientRects().length);
    if (!targets.length) return;
    const atBoundary = document.activeElement === (event.shiftKey ? targets[0] : targets.at(-1));
    if (atBoundary) {
      event.preventDefault();
      (event.shiftKey ? targets.at(-1) : targets[0]).focus();
    }
  });
  node.addEventListener("close", () => {
    node.remove();
    onClose?.();
  }, {once: true});
  return {node, content, show() { document.body.append(node); node.showModal(); }};
}

export function closeDialogs() {
  document.querySelectorAll("dialog[open]").forEach(node => node.close());
}
