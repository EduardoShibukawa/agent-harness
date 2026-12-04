// Kinetix — store (estado global + persistência em localStorage)
// Exponde window.KinetixStore. Carregue seed.js ANTES deste arquivo.
(function () {
  "use strict";

  var STORAGE_KEY = "kinetix.tasks.v1";
  var STATUS_ORDER = ["backlog", "todo", "inprogress", "done"];

  function cloneTasks() {
    return JSON.parse(JSON.stringify(window.SEED.tasks));
  }

  function loadTasks() {
    try {
      var raw = localStorage.getItem(STORAGE_KEY);
      if (raw) {
        var parsed = JSON.parse(raw);
        if (Array.isArray(parsed) && parsed.length > 0) {
          return parsed;
        }
      }
    } catch (e) {
      /* ignore */
    }
    return cloneTasks();
  }

  function nextIdNumber(tasks) {
    var max = 0;
    for (var i = 0; i < tasks.length; i++) {
      var m = String(tasks[i].id).match(/(\d+)$/);
      if (m) {
        var n = parseInt(m[1], 10);
        if (n > max) max = n;
      }
    }
    return max + 1;
  }

  var store = {
    members: window.SEED.members,
    tasks: loadTasks(),
    selectedId: null,
    search: "",
    view: "board",

    getTask: function (id) {
      for (var i = 0; i < this.tasks.length; i++) {
        if (this.tasks[i].id === id) return this.tasks[i];
      }
      return null;
    },

    addTask: function (task) {
      task = task || {};
      task.id = "KTX-" + nextIdNumber(this.tasks);
      task.status = task.status || "backlog";
      task.priority = task.priority || "medium";
      task.points = task.points || 0;
      task.subDone = task.subDone || 0;
      task.subTotal = task.subTotal || 0;
      this.tasks.push(task);
      this.save();
      this.notify();
      return task;
    },

    moveTask: function (id, status) {
      var t = this.getTask(id);
      if (!t || t.status === status) return;
      t.status = status;
      this.save();
      this.notify();
    },

    updateTask: function (id, patch) {
      var t = this.getTask(id);
      if (!t) return;
      for (var k in patch) {
        if (Object.prototype.hasOwnProperty.call(patch, k)) t[k] = patch[k];
      }
      this.save();
      this.notify();
    },

    save: function () {
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(this.tasks));
      } catch (e) {
        /* ignore */
      }
    },

    notify: function () {
      for (var i = 0; i < this.listeners.length; i++) {
        this.listeners[i]();
      }
    },

    listeners: [],
    on: function (fn) {
      this.listeners.push(fn);
    },
    off: function (fn) {
      this.listeners = this.listeners.filter(function (f) {
        return f !== fn;
      });
    },

    // ---- calculados ----
    byStatus: function (status) {
      return this.tasks.filter(function (t) {
        return t.status === status;
      });
    },
    totalPoints: function () {
      return this.tasks.reduce(function (s, t) {
        return s + (t.points || 0);
      }, 0);
    },
    donePoints: function () {
      return this.tasks
        .filter(function (t) {
          return t.status === "done";
        })
        .reduce(function (s, t) {
          return s + (t.points || 0);
        }, 0);
    },
    doneCount: function () {
      return this.tasks.filter(function (t) {
        return t.status === "done";
      }).length;
    },
    workload: function (id) {
      return this.tasks
        .filter(function (t) {
          return t.assignee === id;
        })
        .reduce(function (s, t) {
          return s + (t.points || 0);
        }, 0);
    },
    tags: function () {
      var seen = {};
      var out = [];
      this.tasks.forEach(function (t) {
        if (t.tag && !seen[t.tag]) {
          seen[t.tag] = true;
          out.push(t.tag);
        }
      });
      return out;
    },
    statusOrder: STATUS_ORDER,
    statusLabel: {
      backlog: "Backlog",
      todo: "A Fazer · Sprint 24",
      inprogress: "Em Progresso",
      done: "Concluído"
    }
  };

  window.KinetixStore = store;
})();
