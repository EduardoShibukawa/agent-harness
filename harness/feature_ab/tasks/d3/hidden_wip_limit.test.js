// Hidden oracle for the Kinetix WIP-limit task. Never visible to the agent.

import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const ROOT = join(import.meta.dir, "..");

function boot(storageSeed) {
  const data = new Map(storageSeed ? Object.entries(storageSeed) : []);
  const localStorage = {
    getItem: (key) => (data.has(key) ? data.get(key) : null),
    setItem: (key, value) => data.set(key, String(value)),
    removeItem: (key) => data.delete(key),
  };
  const window = {};
  const source =
    readFileSync(join(ROOT, "seed.js"), "utf8") +
    "\n" +
    readFileSync(join(ROOT, "store.js"), "utf8");
  new Function("window", "localStorage", source)(window, localStorage);
  return { store: window.KinetixStore, data };
}

function boardHtml(store) {
  const nodes = {};
  const document = {
    getElementById: (id) =>
      (nodes[id] ||= {
        id,
        innerHTML: "",
        querySelectorAll: () => [],
      }),
  };
  const window = { KinetixStore: store };
  new Function("window", "document", readFileSync(join(ROOT, "board.js"), "utf8"))(
    window,
    document,
  );
  window.KinetixBoard.render();
  return nodes["board-columns"].innerHTML;
}

describe("WIP limits", () => {
  test("limits only the in-progress column", () => {
    const { store } = boot();
    expect(store.wipLimits).toEqual({ backlog: null, todo: null, inprogress: 3, done: null });
    expect(store.columnCapacity("inprogress")).toEqual({ count: 3, limit: 3, full: true });
    expect(store.columnCapacity("done")).toEqual({ count: 3, limit: null, full: false });
    expect(store.columnCapacity("backlog")).toEqual({ count: 4, limit: null, full: false });
  });

  test("a full column refuses a move and mutates nothing", () => {
    const { store, data } = boot();
    let notified = 0;
    store.on(() => {
      notified += 1;
    });
    const before = data.get("kinetix.tasks.v1");
    expect(store.moveTask("KTX-101", "inprogress")).toBe(false);
    expect(store.getTask("KTX-101").status).toBe("backlog");
    expect(store.byStatus("inprogress").length).toBe(3);
    expect(store.byStatus("backlog").length).toBe(4);
    expect(data.get("kinetix.tasks.v1")).toBe(before);
    expect(notified).toBe(0);
  });

  test("unlimited columns still accept moves", () => {
    const { store } = boot();
    expect(store.moveTask("KTX-101", "done")).toBe(true);
    expect(store.byStatus("done").length).toBe(4);
    expect(store.doneCount()).toBe(4);
  });

  test("freeing a slot reopens the limited column and persists", () => {
    const { store, data } = boot();
    expect(store.moveTask("KTX-074", "done")).toBe(true);
    expect(store.columnCapacity("inprogress")).toEqual({ count: 2, limit: 3, full: false });
    expect(store.moveTask("KTX-101", "inprogress")).toBe(true);
    expect(store.columnCapacity("inprogress")).toEqual({ count: 3, limit: 3, full: true });
    const reloaded = boot(Object.fromEntries(data));
    expect(reloaded.store.getTask("KTX-101").status).toBe("inprogress");
    expect(reloaded.store.byStatus("inprogress").length).toBe(3);
  });

  test("a same-column move reports false and changes nothing", () => {
    const { store } = boot();
    expect(store.moveTask("KTX-074", "inprogress")).toBe(false);
    expect(store.byStatus("inprogress").length).toBe(3);
  });

  test("the board header shows count/limit only for the limited column", () => {
    const { store } = boot();
    const html = boardHtml(store);
    expect(html).toContain('data-testid="count-inprogress">3/3<');
    expect(html).toContain('data-testid="count-done">3<');
  });
});
