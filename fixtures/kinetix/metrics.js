// Kinetix — Métricas & Timeline (KPIs, burndown, carga, gantt, donut, copilot)
(function () {
  "use strict";

  var store = window.KinetixStore;

  function esc(s) {
    return String(s == null ? "" : s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  // ---------- BURNDOWN ----------
  function burndownSvg() {
    var W = 600, H = 260, padL = 40, padR = 20, padT = 20, padB = 30;
    var plotW = W - padL - padR;
    var plotH = H - padT - padB;
    var days = 10;
    var total = store.totalPoints();
    var compDay = { done: 2, inprogress: 5, todo: 8, backlog: 11 };
    var series = [];
    for (var d = 0; d <= days; d++) {
      var completed = store.tasks.reduce(function (s, t) {
        if (compDay[t.status] !== undefined && compDay[t.status] <= d) return s + (t.points || 0);
        return s;
      }, 0);
      series.push(total - completed);
    }
    var ideal = [];
    for (var d2 = 0; d2 <= days; d2++) {
      ideal.push(total * (1 - d2 / days));
    }
    function x(d) { return padL + (d / days) * plotW; }
    function y(v) { return padT + (1 - v / total) * plotH; }
    var actualPath = series.map(function (v, i) {
      return (i === 0 ? "M" : "L") + x(i).toFixed(1) + "," + y(v).toFixed(1);
    }).join(" ");
    var areaPath = "M" + x(0).toFixed(1) + "," + y(series[0]).toFixed(1) + " " +
      series.map(function (v, i) {
        return "L" + x(i).toFixed(1) + "," + y(v).toFixed(1);
      }).join(" ") +
      " L" + x(days).toFixed(1) + "," + y(0).toFixed(1) + " L" + x(0).toFixed(1) + "," + y(0).toFixed(1) + " Z";
    var idealPath = ideal.map(function (v, i) {
      return (i === 0 ? "M" : "L") + x(i).toFixed(1) + "," + y(v).toFixed(1);
    }).join(" ");
    var grid = "";
    for (var g = 0; g <= 4; g++) {
      var gy = padT + (g / 4) * plotH;
      grid += '<line x1="' + padL + '" y1="' + gy.toFixed(1) + '" x2="' + (W - padR) + '" y2="' + gy.toFixed(1) + '" class="grid-line"/>';
    }
    return (
      '<svg viewBox="0 0 ' + W + ' ' + H + '" class="chart-svg" role="img" aria-label="Burndown da sprint">' +
        grid +
        '<path d="' + areaPath + '" class="burndown-area"/>' +
        '<path d="' + actualPath + '" class="burndown-line"/>' +
        '<path d="' + idealPath + '" class="burndown-ideal"/>' +
      "</svg>"
    );
  }

  // ---------- DONUT ----------
  function donutSvg() {
    var W = 200, H = 200, cx = 100, cy = 100, r = 70, stroke = 26;
    var counts = {};
    store.tasks.forEach(function (t) {
      if (t.tag) counts[t.tag] = (counts[t.tag] || 0) + 1;
    });
    var total = store.tasks.length;
    var colors = ["#6366F1", "#8B5CF6", "#10B981", "#F59E0B", "#EF4444", "#38BDF8", "#64748B"];
    var segments = [];
    var legend = "";
    var keys = Object.keys(counts);
    keys.forEach(function (tag, i) {
      var frac = counts[tag] / total;
      var color = colors[i % colors.length];
      if (frac >= 0.999) {
        segments.push('<circle cx="' + cx + '" cy="' + cy + '" r="' + r + '" fill="none" stroke="' + color + '" stroke-width="' + stroke + '"/>');
      } else {
        var start = -90;
        var end = start + frac * 360;
        var large = (end - start) > 180 ? 1 : 0;
        var x1 = cx + r * Math.cos(start * Math.PI / 180);
        var y1 = cy + r * Math.sin(start * Math.PI / 180);
        var x2 = cx + r * Math.cos(end * Math.PI / 180);
        var y2 = cy + r * Math.sin(end * Math.PI / 180);
        segments.push('<path d="M' + x1.toFixed(1) + ' ' + y1.toFixed(1) + ' A' + r + ' ' + r + ' 0 ' + large + ' 1 ' + x2.toFixed(1) + ' ' + y2.toFixed(1) + '" fill="none" stroke="' + color + '" stroke-width="' + stroke + '" stroke-linecap="butt"/>');
      }
      legend += '<div class="donut-legend"><span class="donut-swatch" style="background:' + color + '"></span>' + esc(tag) + " (" + counts[tag] + ")</div>";
    });
    return (
      '<svg viewBox="0 0 ' + W + ' ' + H + '" class="chart-svg" role="img" aria-label="Distribuição por categoria">' +
        segments.join("") +
      "</svg>" +
      '<div class="donut-legend-list">' + legend + "</div>"
    );
  }

  // ---------- WORKLOAD ----------
  function workloadHtml() {
    var max = 0;
    store.members.forEach(function (m) {
      var w = store.workload(m.id);
      if (w > max) max = w;
    });
    var html = "";
    store.members.forEach(function (m) {
      var w = store.workload(m.id);
      var pct = max > 0 ? Math.round((w / max) * 100) : 0;
      html += (
        '<div class="workload" data-testid="workload-' + esc(m.id) + '">' +
          '<div class="workload-head"><span class="avatar">' + esc(m.id) + '</span><span class="workload-name">' + esc(m.short) + '</span><span class="workload-value">' + w + ' pts</span></div>' +
          '<div class="workload-bar"><div class="workload-fill" style="width:' + pct + '%"></div></div>' +
        "</div>"
      );
    });
    return html;
  }

  // ---------- GANTT ----------
  function ganttHtml() {
    var bars = [
      { label: "Sprint 24", start: 0, end: 100, grad: "linear-gradient(90deg, #6366F1, #8B5CF6)" },
      { label: "Design System", start: 20, end: 70, grad: "linear-gradient(90deg, #8B5CF6, #10B981)" },
      { label: "Growth Sprint", start: 40, end: 90, grad: "linear-gradient(90deg, #10B981, #F59E0B)" }
    ];
    var html = "";
    bars.forEach(function (b) {
      html += (
        '<div class="gantt-row">' +
          '<span class="gantt-label">' + esc(b.label) + "</span>" +
          '<div class="gantt-track"><div class="gantt-bar" style="left:' + b.start + '%;width:' + (b.end - b.start) + '%;background:' + b.grad + '"></div></div>' +
        "</div>"
      );
    });
    return html;
  }

  // ---------- KPIs ----------
  function kpiHtml() {
    var total = store.totalPoints();
    var done = store.donePoints();
    var doneCount = store.doneCount();
    var totalTasks = store.tasks.length;
    // cycle time médio (dias) — aproximação determinística
    var cycle = Math.round((totalTasks / 10) * 1.4 * 10) / 10;
    // débito & bloqueios: tarefas urgentes ou em progresso com prioridade alta
    var blocked = store.tasks.filter(function (t) {
      return t.priority === "urgent" || (t.priority === "high" && t.status === "inprogress");
    }).length;
    return (
      '<div class="kpi-grid">' +
        '<div class="kpi"><span class="kpi-label">Velocidade da Sprint</span><span class="kpi-value" data-testid="kpi-velocity">' + done + " / " + total + " pts</span></div>" +
        '<div class="kpi"><span class="kpi-label">Cycle Time médio</span><span class="kpi-value" data-testid="kpi-cycle">' + cycle + " dias</span></div>" +
        '<div class="kpi"><span class="kpi-label">Tarefas Concluídas</span><span class="kpi-value" data-testid="kpi-done-tasks">' + doneCount + " de " + totalTasks + " tarefas</span>" +
          '<div class="kpi-bar"><div class="kpi-bar-fill" style="width:' + Math.round((doneCount / totalTasks) * 100) + '%"></div></div></div>' +
        '<div class="kpi"><span class="kpi-label">Débito &amp; Bloqueios</span><span class="kpi-value" data-testid="kpi-blocked">' + blocked + " itens</span></div>" +
      "</div>"
    );
  }

  function render() {
    var container = document.getElementById("metrics-content");
    if (!container) return;
    container.innerHTML = (
      '<div class="metrics-header"><h1>Métricas da Sprint &amp; Desempenho da Equipe</h1></div>' +
      kpiHtml() +
      '<div class="metrics-grid">' +
        '<div class="metric-card"><h3>Burndown</h3><div data-testid="chart-burndown">' + burndownSvg() + "</div></div>" +
        '<div class="metric-card"><h3>Carga da Equipe</h3><div class="workload-list">' + workloadHtml() + "</div></div>" +
        '<div class="metric-card"><h3>Timeline / Gantt</h3><div class="gantt">' + ganttHtml() + "</div></div>" +
        '<div class="metric-card"><h3>Distribuição por Categoria</h3><div data-testid="chart-donut">' + donutSvg() + "</div></div>" +
        '<div class="metric-card copilot"><h3>Kinetix AI Copilot • Insights</h3>' +
          '<p class="copilot-text">A sprint está em ritmo: ' + store.doneCount() + " de " + store.tasks.length + " tarefas concluídas. 'KTX-074' (8 pts) está em progresso e é o maior item em risco de atraso — priorize a entrega para manter a velocidade em " + store.donePoints() + " pts.</p>" +
        "</div>" +
      "</div>"
    );
  }

  window.KinetixMetrics = { render: render };
})();
