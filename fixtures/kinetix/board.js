// Kinetix — Board view (colunas + cards + drag & drop)
(function () {
  "use strict";

  var store = window.KinetixStore;

  var PRIORITY_LABEL = {
    urgent: "Urgente",
    high: "!",
    medium: "—",
    low: "↓"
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
    if (!member) return '<span class="avatar avatar-none" title="Sem responsável">—</span>';
    return '<span class="avatar" title="' + esc(member.name) + '">' + esc(member.id) + "</span>";
  }

  function priorityHtml(priority) {
    return '<span class="priority priority-' + esc(priority) + '">' + esc(PRIORITY_LABEL[priority] || "—") + "</span>";
  }

  function subtaskHtml(t) {
    var total = t.subTotal || 0;
    var done = t.subDone || 0;
    if (!total) return "";
    var pct = Math.round((done / total) * 100);
    return (
      '<div class="card-subtasks"><span class="subtask-count">' + done + "/" + total + "</span>" +
      '<span class="progress"><span class="progress-fill" style="width:' + pct + '%"></span></span></div>'
    );
  }

  function cardHtml(t) {
    var m = memberById(t.assignee);
    return (
      '<div class="card" data-testid="card-' + esc(t.id) + '" data-id="' + esc(t.id) + '" tabindex="0">' +
        '<div class="card-top">' +
          '<span class="card-id">' + esc(t.id) + "</span>" +
          priorityHtml(t.priority) +
        "</div>" +
        '<div class="card-title">' + esc(t.title) + "</div>" +
        subtaskHtml(t) +
        '<div class="card-footer">' +
          (t.tag ? '<span class="tag">' + esc(t.tag) + "</span>" : "") +
          '<span class="due">' + esc(t.due || "") + "</span>" +
          '<span class="points">' + (t.points || 0) + " pts</span>" +
          avatarHtml(m) +
        "</div>" +
      "</div>"
    );
  }

  function columnHtml(status) {
    var tasks = store.byStatus(status);
    var cards = tasks.map(cardHtml).join("");
    return (
      '<div class="column" data-testid="column-' + esc(status) + '" data-status="' + esc(status) + '">' +
        '<div class="column-header">' +
          '<span class="dot dot-' + esc(status) + '"></span>' +
          '<span class="column-title">' + esc(store.statusLabel[status]) + "</span>" +
          '<span class="column-count" data-testid="count-' + esc(status) + '">' + tasks.length + "</span>" +
          '<div class="column-actions">' +
            '<button class="icon-btn" title="Nova tarefa" aria-label="Nova tarefa">+</button>' +
            '<button class="icon-btn" title="Opções" aria-label="Opções">⋯</button>' +
          "</div>" +
        "</div>" +
        '<div class="column-body">' + cards + "</div>" +
      "</div>"
    );
  }

  function render() {
    var container = document.getElementById("board-columns");
    if (!container) return;
    var html = "";
    for (var i = 0; i < store.statusOrder.length; i++) {
      html += columnHtml(store.statusOrder[i]);
    }
    container.innerHTML = html;
    applySearch();
  }

  function applySearch() {
    var q = (store.search || "").trim().toLowerCase();
    var container = document.getElementById("board-columns");
    if (!container) return;
    var cards = container.querySelectorAll(".card");
    for (var i = 0; i < cards.length; i++) {
      var card = cards[i];
      var t = store.getTask(card.dataset.id);
      if (!t) continue;
      var hay = (t.title + " " + t.id).toLowerCase();
      card.classList.toggle("is-hidden", q !== "" && hay.indexOf(q) === -1);
    }
  }

  function init() {
    var board = document.getElementById("view-board");
    if (!board) return;

    // Custom mouse-based drag & drop (robust across browsers and test environments).
    var drag = null; // { card, id, startX, startY, moved, targetCol }
    var suppressClick = false;

    board.addEventListener("mousedown", function (e) {
      var card = e.target.closest(".card");
      if (!card) return;
      suppressClick = false;
      drag = { card: card, id: card.dataset.id, startX: e.clientX, startY: e.clientY, moved: false, targetCol: null };
    });

    document.addEventListener("mousemove", function (e) {
      if (!drag) return;
      var dx = e.clientX - drag.startX;
      var dy = e.clientY - drag.startY;
      if (!drag.moved && Math.abs(dx) < 5 && Math.abs(dy) < 5) return;
      drag.moved = true;
      drag.card.classList.add("dragging");
      // Prevent the card from intercepting elementFromPoint while dragging.
      drag.card.style.pointerEvents = "none";
      var el = document.elementFromPoint(e.clientX, e.clientY);
      var col = el ? el.closest(".column") : null;
      if (drag.targetCol && drag.targetCol !== col) drag.targetCol.classList.remove("drag-over");
      drag.targetCol = col;
      if (col) col.classList.add("drag-over");
    });

    document.addEventListener("mouseup", function (e) {
      if (!drag) return;
      var d = drag;
      drag = null;
      d.card.style.pointerEvents = "auto";
      d.card.classList.remove("dragging");
      if (d.targetCol) d.targetCol.classList.remove("drag-over");
      if (d.moved && d.targetCol) {
        store.moveTask(d.id, d.targetCol.dataset.status);
        suppressClick = true;
      }
    });

    board.addEventListener("click", function (e) {
      if (suppressClick) { suppressClick = false; return; }
      var card = e.target.closest(".card");
      if (card) {
        window.KinetixViews.openDrawer(card.dataset.id);
        return;
      }
      var plus = e.target.closest(".column-actions .icon-btn");
      if (plus && plus.textContent.trim() === "+") {
        window.KinetixViews.openModal();
      }
    });

    board.addEventListener("keydown", function (e) {
      if (e.key === "Enter" || e.key === " ") {
        var card = e.target.closest(".card");
        if (card) {
          e.preventDefault();
          window.KinetixViews.openDrawer(card.dataset.id);
        }
      }
    });

    store.on(render);
  }

  window.KinetixBoard = { render: render, init: init };
})();
