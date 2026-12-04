// Visible behavior suite for the Kinetix fixture (bun test).
//
// The app scripts are browser IIFEs; each test boots them against a fresh
// in-memory localStorage so no browser or network is needed.

import { beforeEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const ROOT = join(import.meta.dir, "..");
const SOURCE =
  readFileSync(join(ROOT, "seed.js"), "utf8") +
  "\n" +
  readFileSync(join(ROOT, "store.js"), "utf8");

function memoryStorage(seed) {
  const data = new Map(seed ? Object.entries(seed) : []);
  return {
    data,
    localStorage: {
      getItem: (key) => (data.has(key) ? data.get(key) : null),
      setItem: (key, value) => data.set(key, String(value)),
      removeItem: (key) => data.delete(key),
    },
  };
}

function boot(seed) {
  const { data, localStorage } = memoryStorage(seed);
  const window = {};
  new Function("window", "localStorage", SOURCE)(window, localStorage);
  return { store: window.KinetixStore, data };
}

function counts(store) {
  const out = {};
  for (const status of store.statusOrder) out[status] = store.byStatus(status).length;
  return out;
}

describe("store", () => {
  let store;

  beforeEach(() => {
    store = boot().store;
  });

  test("seed state is grouped by status", () => {
    expect(counts(store)).toEqual({ backlog: 4, todo: 3, inprogress: 3, done: 3 });
  });

  test("derived metrics follow the task state", () => {
    expect(store.totalPoints()).toBe(65);
    expect(store.donePoints()).toBe(13);
    expect(store.doneCount()).toBe(3);
    expect(store.workload("MS")).toBe(16);
    expect(store.tags()).toContain("Backend");
  });

  test("moveTask moves a card between columns and updates counters", () => {
    store.moveTask("KTX-101", "done");
    expect(store.getTask("KTX-101").status).toBe("done");
    expect(counts(store)).toEqual({ backlog: 3, todo: 3, inprogress: 3, done: 4 });
    expect(store.donePoints()).toBe(16);
    expect(store.doneCount()).toBe(4);
  });

  test("moving a card to its current status is a no-op", () => {
    store.moveTask("KTX-101", "backlog");
    expect(counts(store)).toEqual({ backlog: 4, todo: 3, inprogress: 3, done: 3 });
  });

  test("addTask assigns the next sequential id and lands in backlog", () => {
    const task = store.addTask({ title: "Nova tarefa", priority: "high", points: 2 });
    expect(task.id).toBe("KTX-116");
    expect(task.status).toBe("backlog");
    expect(counts(store).backlog).toBe(5);
  });

  test("state survives a reload through localStorage", () => {
    const first = boot();
    first.store.addTask({ title: "Persistente", points: 1 });
    const second = boot(Object.fromEntries(first.data));
    expect(second.store.tasks.length).toBe(14);
    expect(second.store.tasks.some((task) => task.title === "Persistente")).toBe(true);
  });

  test("listeners run on every mutation", () => {
    let seen = 0;
    store.on(() => {
      seen += 1;
    });
    store.moveTask("KTX-101", "todo");
    store.addTask({ title: "Outra" });
    expect(seen).toBe(2);
  });
});
