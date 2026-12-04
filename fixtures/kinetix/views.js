// Kinetix — views (lista, gaveta, modal, navegação, teclado, busca)
(function () {
  "use strict";

  var store = window.KinetixStore;

  var PRIORITY_LABEL = {
    urgent: "Urgente",
    high: "Alta",
    medium: "Média",
    low: "Baixa"
  };

  function esc(s) {
    return String(s == null ? "" : s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function memberById(id) {
    if (!id) return null;
    for (var i = 0; i < store.members.length; i++) {
      if (store.members[i].id === id) return store.members[i];
    }
    return null;
  }

  function avatarHtml(member) {
    if (!member) return '<span class="avatar avatar-none">—</span>';
    return '<span class="avatar" title="' + esc(member.name) + '">' + esc(member.id) + "</span>";
  }

  // ---------- LIST ----------
  function rowHtml(t) {
    var m = memberById(t.assignee);
    var done = t.status === "done";
    return (
      '<div class="list-row' + (done ? " is-done" : "") + '" data-testid="row-' + esc(t.id) + '" data-id="' + esc(t.id) + '">' +
        '<div class="cell cell-check"><input type="checkbox" data-testid="check-' + esc(t.id) + '" data-id="' + esc(t.id) + '" ' + (done ? "checked" : "") + '></div>' +
        '<div class="cell cell-id"><span class="row-id">' + esc(t.id) + "</span></div>" +
        '<div class="cell cell-title"><span class="row-title">' + esc(t.title) + "</span>" + (t.tag ? '<span class="tag">' + esc(t.tag) + "</span>" : "") + "</div>" +
        '<div class="cell cell-assignee">' + avatarHtml(m) + '<span class="assignee-name">' + (m ? esc(m.short) : "—") + "</span></div>" +
        '<div class="cell cell-priority"><span class="priority-pill priority-pill-' + esc(t.priority) + '">' + esc(PRIORITY_LABEL[t.priority] || "—") + "</span></div>" +
        '<div class="cell cell-status"><span class="status-pill status-pill-' + esc(t.status) + '">' + esc(store.statusLabel[t.status]) + "</span></div>" +
        '<div class="cell cell-due">' + esc(t.due || "") + "</div>" +
        '<div class="cell cell-est">' + (t.points || 0) + " pts</div>" +
      "</div>"
    );
  }

  function renderList() {
    var container = document.getElementById("list-content");
    if (!container) return;
    var tasks = store.tasks;
    var q = (store.search || "").trim().toLowerCase();
    var visibleCount = 0;
    var html = "";
    html += '<div class="list-header"><h1>Tarefas da Sprint</h1><span class="list-count">' + tasks.length + " itens cadastrados</span></div>";
    html += '<div class="list-toolbar">';
    html += '<input type="text" class="list-search" placeholder="Buscar nas ' + tasks.length + ' tarefas…" value="' + esc(store.search) + '" data-testid="list-search">';
    html += '<label class="group-by">Agrupar por: <select id="list-group"><option value="status" selected>Status</option></select></label>';
    html += '<button class="btn-ghost" id="list-export" title="Exportar lista">Exportar</button>';
    html += '<button class="btn-primary" id="list-new-row">Nova Linha</button>';
    html += "</div>";
    html += '<div class="list-table">';
    html += '<div class="list-row list-row-head">';
    html += '<div class="cell cell-check"></div>';
    html += '<div class="cell cell-id">ID</div>';
    html += '<div class="cell cell-title">Título</div>';
    html += '<div class="cell cell-assignee">Responsável</div>';
    html += '<div class="cell cell-priority">Prioridade</div>';
    html += '<div class="cell cell-status">Status</div>';
    html += '<div class="cell cell-due">Prazo</div>';
    html += '<div class="cell cell-est">Estimativa</div>';
    html += "</div>";
    for (var i = 0; i < store.statusOrder.length; i++) {
      var status = store.statusOrder[i];
      var groupTasks = store.byStatus(status);
      var visible = groupTasks.filter(function (t) {
        if (!q) return true;
        return (t.title + " " + t.id).toLowerCase().indexOf(q) !== -1;
      });
      visibleCount += visible.length;
      var points = groupTasks.reduce(function (s, t) {
        return s + (t.points || 0);
      }, 0);
      html += '<div class="list-group" data-status="' + esc(status) + '">';
      html += '<div class="list-group-head">';
      html += '<span class="dot dot-' + esc(status) + '"></span>';
      html += '<span class="list-group-title">' + esc(store.statusLabel[status]) + "</span>";
      html += '<span class="list-group-count">' + groupTasks.length + " · " + points + " pts</span>";
      html += '<button class="icon-btn list-group-toggle" aria-label="Recolher">▾</button>';
      html += "</div>";
      html += '<div class="list-group-body">';
      for (var j = 0; j < visible.length; j++) {
        html += rowHtml(visible[j]);
      }
      html += "</div>";
      html += "</div>";
    }
    html += "</div>";
    html += '<div class="list-footer">';
    html += '<span>Exibindo ' + visibleCount + " de " + tasks.length + " tarefas</span>";
    html += '<span>Velocidade: ' + store.donePoints() + " / " + store.totalPoints() + " pts</span>";
    html += '<span>Taxa de conclusão: ' + Math.round((store.doneCount() / tasks.length) * 100) + "%</span>";
    html += "</div>";
    container.innerHTML = html;
    bindList();
  }

  function bindList() {
    var container = document.getElementById("list-content");
    if (!container) return;

    var search = container.querySelector('[data-testid="list-search"]');
    if (search) {
      search.addEventListener("input", function () {
        store.search = search.value;
        store.notify();
      });
    }

    var checkboxes = container.querySelectorAll('[data-testid^="check-"]');
    for (var i = 0; i < checkboxes.length; i++) {
      (function (cb) {
        cb.addEventListener("change", function () {
          var id = cb.dataset.id;
          if (cb.checked) store.moveTask(id, "done");
          else store.moveTask(id, "todo");
        });
      })(checkboxes[i]);
    }

    var rows = container.querySelectorAll('[data-testid^="row-"]');
    for (var r = 0; r < rows.length; r++) {
      (function (row) {
        row.addEventListener("click", function (e) {
          if (e.target.closest("input[type=checkbox]")) return;
          window.KinetixViews.openDrawer(row.dataset.id);
        });
      })(rows[r]);
    }

    var newRow = container.querySelector("#list-new-row");
    if (newRow) newRow.addEventListener("click", function () { window.KinetixViews.openModal(); });

    var exportBtn = container.querySelector("#list-export");
    if (exportBtn) exportBtn.addEventListener("click", function () {
      try {
        var csv = ["id,title,status,priority,assignee,points,due"];
        store.tasks.forEach(function (t) {
          csv.push([t.id, t.title, t.status, t.priority, t.assignee || "", t.points || 0, t.due || ""].join(","));
        });
        var blob = new Blob([csv.join("\n")], { type: "text/csv" });
        var url = URL.createObjectURL(blob);
        var a = document.createElement("a");
        a.href = url;
        a.download = "kinetix-sprint.csv";
        document.body.appendChild(a);
        a.click();
        document.body.removeChild(a);
        URL.revokeObjectURL(url);
      } catch (e) {
        /* ignore */
      }
    });

    var groups = container.querySelectorAll(".list-group");
    for (var g = 0; g < groups.length; g++) {
      (function (group) {
        var toggle = group.querySelector(".list-group-toggle");
        if (toggle) {
          toggle.addEventListener("click", function () {
            var body = group.querySelector(".list-group-body");
            if (!body) return;
            var collapsed = body.classList.toggle("collapsed");
            toggle.textContent = collapsed ? "▸" : "▾";
          });
        }
      })(groups[g]);
    }
  }

  // ---------- DRAWER ----------
  function drawerBodyHtml(t) {
    var m = memberById(t.assignee);
    var subtasks = "";
    var total = t.subTotal || 0;
    if (total > 0) {
      subtasks = '<div class="subtask-list">';
      for (var i = 0; i < total; i++) {
        var done = i < (t.subDone || 0);
        subtasks += '<div class="subtask' + (done ? " is-done" : "") + '"><input type="checkbox" ' + (done ? "checked" : "") + '> ' + (done ? "Concluída" : "Pendente") + "</div>";
      }
      subtasks += "</div>";
    }
    return (
      '<div class="drawer-status-row">' +
        '<label>Status <select data-testid="drawer-status">' +
          store.statusOrder.map(function (s) {
            return '<option value="' + s + '" ' + (t.status === s ? "selected" : "") + '">' + esc(store.statusLabel[s]) + "</option>";
          }).join("") +
        "</select></label>" +
      "</div>" +
      '<div class="drawer-title-row"><input type="text" class="drawer-title" data-testid="drawer-title" value="' + esc(t.title) + '" aria-label="Título da tarefa"></div>' +
      '<div class="drawer-section"><h3>Descrição &amp; Especificação</h3><p class="drawer-desc">' + esc(t.desc || "") + "</p></div>" +
      '<div class="drawer-section"><h3>Metadados da tarefa</h3><div class="meta-grid">' +
        '<div class="meta"><span class="meta-label">Responsável</span><span class="meta-value">' + avatarHtml(m) + (m ? esc(m.name) : "—") + "</span></div>" +
        '<div class="meta"><span class="meta-label">Prioridade</span><span class="meta-value"><span class="priority-pill priority-pill-' + esc(t.priority) + '">' + esc(PRIORITY_LABEL[t.priority] || "—") + "</span></span></div>" +
        '<div class="meta"><span class="meta-label">Sprint</span><span class="meta-value">Sprint 24</span></div>' +
        '<div class="meta"><span class="meta-label">Estimativa</span><span class="meta-value">' + (t.points || 0) + " pts</span></div>" +
      "</div></div>" +
      '<div class="drawer-section"><h3>Subtarefas</h3>' + (subtasks || '<p class="drawer-desc">Sem subtarefas.</p>') + "</div>"
    );
  }

  function renderDrawer() {
    var body = document.getElementById("drawer-body");
    var id = document.getElementById("drawer-id");
    if (!body) return;
    var t = store.getTask(store.selectedId);
    if (!t) {
      body.innerHTML = '<p class="drawer-empty">Nenhuma tarefa selecionada.</p>';
      if (id) id.textContent = "—";
      return;
    }
    if (id) id.textContent = t.id;
    body.innerHTML = drawerBodyHtml(t);

    var statusSel = body.querySelector('[data-testid="drawer-status"]');
    if (statusSel) {
      statusSel.addEventListener("change", function () {
        store.moveTask(t.id, statusSel.value);
      });
    }
    var titleInput = body.querySelector('[data-testid="drawer-title"]');
    if (titleInput) {
      titleInput.addEventListener("blur", function () {
        if (titleInput.value !== t.title) store.updateTask(t.id, { title: titleInput.value });
      });
      titleInput.addEventListener("keydown", function (e) {
        if (e.key === "Enter") titleInput.blur();
      });
    }
  }

  function openDrawer(id) {
    if (id) store.selectedId = id;
    var t = store.getTask(store.selectedId);
    if (!t) return;
    renderDrawer();
    var drawer = document.getElementById("task-drawer");
    var backdrop = document.getElementById("drawer-backdrop");
    if (drawer) drawer.classList.add("open");
    if (backdrop) backdrop.classList.add("open");
  }

  function closeDrawer() {
    var drawer = document.getElementById("task-drawer");
    var backdrop = document.getElementById("drawer-backdrop");
    if (drawer) drawer.classList.remove("open");
    if (backdrop) backdrop.classList.remove("open");
  }

  // ---------- MODAL ----------
  function openModal() {
    var modal = document.getElementById("task-modal");
    var backdrop = document.getElementById("modal-backdrop");
    if (!modal) return;
    // reset fields
    var title = modal.querySelector('[data-testid="task-title"]');
    var points = modal.querySelector('[data-testid="task-points"]');
    var tag = modal.querySelector('[data-testid="task-tag"]');
    var priority = modal.querySelector('[data-testid="task-priority"]');
    var assignee = modal.querySelector('[data-testid="task-assignee"]');
    if (title) title.value = "";
    if (points) points.value = "1";
    if (tag) tag.value = "";
    if (priority) priority.value = "medium";
    if (assignee) assignee.value = "";
    if (backdrop) backdrop.classList.add("open");
    if (modal) modal.classList.add("open");
    if (title) title.focus();
  }

  function closeModal() {
    var modal = document.getElementById("task-modal");
    var backdrop = document.getElementById("modal-backdrop");
    if (modal) modal.classList.remove("open");
    if (backdrop) backdrop.classList.remove("open");
  }

  function bindModal() {
    var modal = document.getElementById("task-modal");
    if (!modal) return;
    var submit = modal.querySelector('[data-testid="task-submit"]');
    if (submit) {
      submit.addEventListener("click", function () {
        var title = modal.querySelector('[data-testid="task-title"]');
        var priority = modal.querySelector('[data-testid="task-priority"]');
        var assignee = modal.querySelector('[data-testid="task-assignee"]');
        var points = modal.querySelector('[data-testid="task-points"]');
        var tag = modal.querySelector('[data-testid="task-tag"]');
        var task = {
          title: (title ? title.value.trim() : "") || "Nova tarefa",
          priority: priority ? priority.value : "medium",
          assignee: assignee ? assignee.value : "",
          points: parseInt(points ? points.value : "1", 10) || 0,
          tag: tag ? tag.value.trim() : "",
          due: "",
          desc: "",
          subDone: 0,
          subTotal: 0
        };
        if (task.assignee === "") task.assignee = null;
        store.addTask(task);
        closeModal();
      });
    }
    var cancel = modal.querySelector('[data-testid="task-cancel"]');
    if (cancel) cancel.addEventListener("click", closeModal);
    var close = modal.querySelector('[data-testid="task-modal-close"]');
    if (close) close.addEventListener("click", closeModal);
    var backdrop = document.getElementById("modal-backdrop");
    if (backdrop) backdrop.addEventListener("click", closeModal);
  }

  // ---------- NAVIGATION ----------
  function setView(view) {
    store.view = view;
    var views = document.querySelectorAll(".view");
    for (var i = 0; i < views.length; i++) {
      views[i].classList.toggle("active", views[i].dataset.testid === "view-" + view);
    }
    var navs = document.querySelectorAll("[data-testid^='nav-']");
    for (var n = 0; n < navs.length; n++) {
      navs[n].classList.toggle("active", navs[n].dataset.testid === "nav-" + view);
    }
    if (view === "board") window.KinetixBoard.render();
    if (view === "list") renderList();
    if (view === "metrics") window.KinetixMetrics.render();
  }

  function bindNav() {
    var navs = document.querySelectorAll("[data-testid^='nav-']");
    for (var i = 0; i < navs.length; i++) {
      (function (nav) {
        nav.addEventListener("click", function () {
          var testid = nav.dataset.testid;
          if (testid === "nav-detail") {
            // abre a última tarefa selecionada ou a primeira em progresso
            var id = store.selectedId;
            if (!store.getTask(id)) {
              var inprog = store.byStatus("inprogress");
              id = inprog.length ? inprog[0].id : null;
            }
            if (id) openDrawer(id);
            return;
          }
          setView(testid.replace("nav-", ""));
        });
      })(navs[i]);
    }
  }

  // ---------- SEARCH + KEYBOARD ----------
  function bindSearch() {
    var search = document.getElementById("search");
    if (!search) return;
    search.addEventListener("input", function () {
      store.search = search.value;
      store.notify();
    });
  }

  function bindKeyboard() {
    document.addEventListener("keydown", function (e) {
      if ((e.metaKey || e.ctrlKey) && (e.key === "k" || e.key === "K")) {
        e.preventDefault();
        var search = document.getElementById("search");
        if (search) search.focus();
        return;
      }
      if (e.key === "Escape") {
        var modal = document.getElementById("task-modal");
        var drawer = document.getElementById("task-drawer");
        if (modal && modal.classList.contains("open")) {
          closeModal();
          return;
        }
        if (drawer && drawer.classList.contains("open")) {
          closeDrawer();
        }
      }
    });
  }

  // ---------- INIT ----------
  function init() {
    bindNav();
    bindSearch();
    bindKeyboard();
    bindModal();
    var newTask = document.querySelector('[data-testid="new-task"]');
    if (newTask) newTask.addEventListener("click", openModal);
    // drawer copy link
    var copy = document.getElementById("drawer-copy");
    if (copy) {
      copy.addEventListener("click", function () {
        var t = store.getTask(store.selectedId);
        if (!t) return;
        var text = "https://kinetix.app/tasks/" + t.id;
        try {
          if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(text).catch(function () {});
          }
        } catch (e) {
          /* ignore */
        }
      });
    }
    var close = document.getElementById("drawer-close");
    if (close) close.addEventListener("click", closeDrawer);
    var backdrop = document.getElementById("drawer-backdrop");
    if (backdrop) backdrop.addEventListener("click", closeDrawer);

    setView("board");
  }

  window.KinetixViews = {
    renderList: renderList,
    openDrawer: openDrawer,
    closeDrawer: closeDrawer,
    openModal: openModal,
    closeModal: closeModal,
    setView: setView,
    init: init
  };
})();
