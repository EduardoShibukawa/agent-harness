"""Real-fixture tests: Playwright trace, L0/L1 structure, L2 pixel diff, L3 offline judge."""

from __future__ import annotations

import json
import subprocess
import threading
import zipfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from typing import Any

import pytest

from hkit_data import vision_judge
from hkit_data.verify_common import validate_payload, write_report
from hkit_data.verify_ui import (
    analyze_structure,
    extract_playwright_trace,
    pixel_diff,
    verify_ui,
    write_png,
)


def _canvas(width: int, height: int, rect: tuple[int, int, int, int] | None = None) -> list:
    rows = [bytearray(b"\xff" * (width * 3)) for _ in range(height)]
    if rect:
        x0, y0, w, h = rect
        for y in range(y0, y0 + h):
            rows[y][x0 * 3 : (x0 + w) * 3] = b"\xff\x00\x00" * w
    return rows


def _write_trace(path: Path) -> None:
    events: list[dict[str, Any]] = [
        {"type": "console", "messageType": "error", "text": "boom console"},
        {"type": "event", "method": "pageError", "params": {"error": {"message": "boom page"}}},
        {
            "type": "resource-snapshot",
            "snapshot": {
                "request": {"url": "https://example.test/api/checkout"},
                "response": {
                    "status": 500,
                    "headers": [{"name": "X-Request-Id", "value": "req-fixed-123"}],
                },
            },
        },
        {"type": "before", "method": "page.click(selector='#pay')"},
        {"type": "after", "method": "page.click(selector='#pay')", "error": {"message": "won"}},
    ]
    events.extend(
        {"type": "console", "messageType": "error", "text": "noise " + "x" * 190}
        for _ in range(100)
    )
    events.extend(
        {
            "type": "event",
            "method": "pageError",
            "params": {"error": {"message": "stack " + "y" * 190}},
        }
        for _ in range(12)
    )
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(
            "trace.trace",
            "\n".join(json.dumps(event) for event in events) + "\n",
        )
        archive.writestr("screenshots/frame-1.png", b"fake-png-bytes")


class TestTrace:
    def test_summary_extracts_failures_and_stays_under_4kb(self, tmp_path: Path) -> None:
        trace = tmp_path / "trace.zip"
        _write_trace(trace)

        summary = extract_playwright_trace(trace)

        assert "boom console" in summary["console_errors"]
        assert summary["console_count"] == 101
        assert "boom page" in summary["page_errors"]
        assert summary["http_errors"][0]["status"] == 500
        assert summary["http_errors"][0]["request_id"] == "req-fixed-123"
        assert summary["request_ids"] == ["req-fixed-123"]
        assert summary["action_count"] == 2
        assert summary["last_actions"][-1]["method"] == "page.click(selector='#pay')"
        assert summary["last_actions"][-1]["error"] is True
        assert summary["screenshots"] == ["screenshots/frame-1.png"]
        assert summary["truncated"] is True
        assert len(json.dumps(summary)) < 4096


class TestStructure:
    @pytest.mark.parametrize(
        ("elements", "expected_rule"),
        [
            (
                [
                    {
                        "selector": "a#missing",
                        "tag": "a",
                        "href": "",
                        "x": 10,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    }
                ],
                "HG-UI-DEAD-LINK",
            ),
            (
                [
                    {
                        "selector": "a#js",
                        "tag": "a",
                        "href": "javascript:void(0)",
                        "text": "click",
                        "x": 10,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    }
                ],
                "HG-UI-DEAD-LINK",
            ),
            (
                [
                    {
                        "selector": "a#jump",
                        "tag": "a",
                        "href": "#nowhere",
                        "x": 10,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    }
                ],
                "HG-UI-DEAD-ANCHOR",
            ),
            (
                [
                    {
                        "selector": "#hero",
                        "tag": "section",
                        "text": "Lorem ipsum dolor sit amet",
                        "x": 10,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    }
                ],
                "HG-UI-PLACEHOLDER",
            ),
            (
                [
                    {
                        "selector": "#legal",
                        "tag": "p",
                        "text": "Call JANE DOE at example.com",
                        "x": 10,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    }
                ],
                "HG-UI-PLACEHOLDER",
            ),
            (
                [
                    {
                        "selector": "#card",
                        "tag": "p",
                        "text": "TODO: refine this copy; TBD owner",
                        "x": 10,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    },
                    {
                        "selector": "a#ok",
                        "tag": "a",
                        "href": "/docs",
                        "x": 50,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    },
                    {
                        "selector": "#target",
                        "id": "docs",
                        "x": 90,
                        "y": 10,
                        "width": 20,
                        "height": 10,
                    },
                ],
                None,
            ),
        ],
    )
    def test_web_anti_slop_rules_fire_only_on_offending_elements(
        self, elements: list[dict[str, Any]], expected_rule: str | None
    ) -> None:
        findings, metrics = analyze_structure(
            {"viewport": {"width": 1280, "height": 800}, "elements": elements}
        )
        rule_ids = {item["rule_id"] for item in findings}

        assert (expected_rule in rule_ids) if expected_rule else (rule_ids == set())
        assert metrics["dead_links"] == int(expected_rule == "HG-UI-DEAD-LINK")
        assert metrics["dead_anchors"] == int(expected_rule == "HG-UI-DEAD-ANCHOR")
        assert metrics["placeholders"] == int(expected_rule == "HG-UI-PLACEHOLDER")

    def test_legacy_snapshot_without_element_fields_keeps_pass_and_reports_info(
        self, tmp_path: Path
    ) -> None:
        snapshot = tmp_path / "snapshot.json"
        snapshot.write_text(
            json.dumps(
                {
                    "viewport": {"width": 40, "height": 30},
                    "elements": [{"selector": "#panel", "x": 8, "y": 8, "width": 20, "height": 12}],
                }
            ),
            encoding="utf-8",
        )

        report = verify_ui(repo=tmp_path, snapshot=snapshot)

        assert report["verdict"] == "PASS"
        info = [item for item in report["findings"] if item["rule_id"] == "HG-UI-FIELDS-MISSING"]
        assert len(info) == 1
        assert info[0]["severity"] == "info"
        assert report["metrics"]["dead_links"] == 0
        assert report["metrics"]["dead_anchors"] == 0
        assert report["metrics"]["placeholders"] == 0

    def test_flags_errors_overflow_collision_and_axe(self) -> None:
        snapshot = {
            "viewport": {"width": 1280, "height": 800},
            "console_errors": ["Uncaught TypeError"],
            "page_errors": ["Error: hydration failed"],
            "responses": [{"status": 503, "url": "https://example.test/api"}],
            "axe_violations": [
                {"id": "color-contrast", "impact": "critical"},
                {"id": "region", "impact": "minor"},
            ],
            "elements": [
                {"selector": "#a", "x": 10, "y": 10, "width": 100, "height": 50},
                {"selector": "#b", "x": 60, "y": 20, "width": 100, "height": 50},
                {"selector": "#wide", "x": 1200, "y": 0, "width": 200, "height": 50},
            ],
        }

        findings, metrics = analyze_structure(snapshot)

        rule_ids = {item["rule_id"] for item in findings}
        assert {
            "HG-UI-CONSOLE",
            "HG-UI-PAGEERROR",
            "HG-UI-HTTP-5XX",
            "HG-UI-OVERFLOW",
            "HG-UI-AABB-COLLISION",
            "HG-UI-AXE",
        } <= rule_ids
        assert metrics["aabb_collisions"] == 1
        assert metrics["axe_critical"] == 1
        spatial = {entry["selector"] for entry in json.loads(metrics["spatial_map"])}
        assert spatial == {"#a", "#b", "#wide"}
        for value in metrics.values():
            assert value is None or isinstance(value, (str, int, float, bool))


class TestPixelDiff:
    def test_artifacts_ratio_and_bbox(self, tmp_path: Path) -> None:
        before = tmp_path / "before.png"
        after = tmp_path / "after.png"
        write_png(before, 40, 30, _canvas(40, 30))
        write_png(after, 40, 30, _canvas(40, 30, (8, 8, 20, 12)))

        metrics, findings = pixel_diff(before, after, tmp_path / "l2")

        assert findings == []
        assert (tmp_path / "l2" / "diff.png").exists()
        assert (tmp_path / "l2" / "contact_sheet.png").exists()
        assert metrics["diff_ratio"] == 0.2
        assert metrics["diff_pixels"] == 240
        assert metrics["bbox"] == [8, 8, 27, 19]

    def test_changed_bbox_maps_to_dom_selector(self, tmp_path: Path) -> None:
        before = tmp_path / "before.png"
        after = tmp_path / "after.png"
        write_png(before, 40, 30, _canvas(40, 30))
        write_png(after, 40, 30, _canvas(40, 30, (8, 8, 20, 12)))
        snapshot = tmp_path / "snapshot.json"
        snapshot.write_text(
            json.dumps(
                {
                    "viewport": {"width": 40, "height": 30},
                    "elements": [
                        {"selector": "#panel", "x": 8, "y": 8, "width": 20, "height": 12},
                        {"selector": "#footer", "x": 0, "y": 25, "width": 40, "height": 5},
                    ],
                }
            ),
            encoding="utf-8",
        )

        report = verify_ui(repo=tmp_path, snapshot=snapshot, before=before, after=after)

        assert report["verdict"] == "PASS"
        assert report["metrics"]["affected_selectors"] == '["#panel"]'
        work = tmp_path / ".storage" / "verify-ui" / report["run_id"]
        l2 = json.loads((work / "l2.json").read_text(encoding="utf-8"))
        assert l2["affected_selectors"] == ["#panel"]
        assert (work / "diff.png").exists()
        assert (work / "contact_sheet.png").exists()


class TestOfflineJudge:
    def test_judge_skips_offline_and_keeps_l2_artifacts(self, tmp_path: Path) -> None:
        before = tmp_path / "before.png"
        after = tmp_path / "after.png"
        write_png(before, 40, 30, _canvas(40, 30))
        write_png(after, 40, 30, _canvas(40, 30, (8, 8, 20, 12)))

        report = verify_ui(repo=tmp_path, before=before, after=after, judge=True, offline=True)

        assert report["verdict"] == "PASS"
        assert report["metrics"]["judge_status"] == "SKIPPED_OFFLINE"
        assert report["metrics"]["judge_triggered"] is True
        work = tmp_path / ".storage" / "verify-ui" / report["run_id"]
        verdict = json.loads((work / "visual_judge.json").read_text(encoding="utf-8"))
        assert verdict["status"] == "SKIPPED_OFFLINE"
        validate_payload("visual_judge_verdict.schema.json", verdict)
        validate_payload("verify_report.schema.json", report)
        assert (work / "diff.png").exists()
        assert (work / "contact_sheet.png").exists()
        target = write_report(report, tmp_path / "report.json", tmp_path)
        assert json.loads(target.read_text(encoding="utf-8"))["schema_version"] == "verify/2"


class TestLiveJudge:
    def _request(self, sheet: str = "sheet.png") -> dict[str, Any]:
        return vision_judge.build_visual_judge_request(
            sheet, 0.2, ["#panel"], ["HG-UI-CONSOLE: boom"]
        )

    def _live_env(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setenv("HKIT_JUDGE_LIVE", "1")
        monkeypatch.delenv("HKIT_DETERMINISTIC", raising=False)
        monkeypatch.setattr("hkit_data.vision_judge.shutil.which", lambda _: "/bin/opencode")
        monkeypatch.setattr(vision_judge, "_resolve_vision_model", lambda _repo: "offline:model")

    def test_live_valid_json_validates_and_passes(self, monkeypatch: pytest.MonkeyPatch) -> None:
        self._live_env(monkeypatch)
        events = (
            '{"type":"text","text":"thinking"}\n'
            '{"type":"text","text":"{\\"status\\":\\"PASS\\",'
            '\\"confidence\\":0.9,\\"failure_modes\\":[],'
            '\\"corrective_feedback\\":\\"ok\\"}"}\n'
        )
        seen: dict[str, Any] = {}

        def fake_run(args: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
            seen["args"] = args
            seen["timeout"] = kwargs.get("timeout")
            return subprocess.CompletedProcess(args, 0, stdout=events, stderr="")

        monkeypatch.setattr(subprocess, "run", fake_run)
        verdict = vision_judge.run_visual_judge(
            self._request(),
            repo=Path("."),
            offline=False,
            affected=["#panel"],
            failures=["HG-UI-CONSOLE: boom"],
        )

        assert seen["args"][:8] == [
            "opencode",
            "run",
            "-m",
            "offline:model",
            "-f",
            "sheet.png",
            "--format",
            "json",
        ]
        assert seen["timeout"] == vision_judge.LIVE_TIMEOUT_SECS
        assert verdict["status"] == "PASS"
        assert verdict["confidence"] == 0.9
        assert verdict["affected_selectors"] == ["#panel"]
        assert verdict["model_used"] == "offline:model"
        validate_payload("visual_judge_verdict.schema.json", verdict)

    def test_live_garbage_fails_closed(self, monkeypatch: pytest.MonkeyPatch) -> None:
        self._live_env(monkeypatch)
        monkeypatch.setattr(
            subprocess,
            "run",
            lambda args, **kwargs: subprocess.CompletedProcess(
                args, 0, stdout="not json", stderr=""
            ),
        )

        verdict = vision_judge.run_visual_judge(
            self._request(), repo=Path("."), offline=False, affected=[], failures=[]
        )

        assert verdict["status"] == "FAIL"
        assert verdict["confidence"] == 0.0
        validate_payload("visual_judge_verdict.schema.json", verdict)

    def test_default_env_skips_offline_without_calling_subprocess(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.delenv("HKIT_JUDGE_LIVE", raising=False)
        monkeypatch.setattr(vision_judge, "_resolve_vision_model", lambda _repo: "unresolved")
        monkeypatch.setattr(
            subprocess,
            "run",
            lambda *a, **k: pytest.fail("must not invoke subprocess in default env"),
        )

        verdict = vision_judge.run_visual_judge(
            self._request(), repo=Path("."), offline=False, affected=[], failures=[]
        )

        assert verdict["status"] == "SKIPPED_OFFLINE"
        assert verdict["confidence"] == 0.0
        validate_payload("visual_judge_verdict.schema.json", verdict)


class TestLocalVisionJudge:
    def _request(self, sheet: str) -> dict[str, Any]:
        return vision_judge.build_visual_judge_request(
            sheet, 0.2, ["#panel"], ["HG-UI-CONSOLE: boom"]
        )

    def test_llamacpp_local_mock_returns_pass_validated_against_schema(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        sheet = tmp_path / "contact_sheet.png"
        sheet.write_bytes(b"\x89PNG\r\n\x1a\nlocal-sheet")
        seen: dict[str, Any] = {}

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self) -> None:
                length = int(self.headers.get("Content-Length") or 0)
                body = json.loads(self.rfile.read(length))
                seen["body"] = body
                reply = {
                    "choices": [
                        {
                            "message": {
                                "content": (
                                    '{"status":"PASS","confidence":0.9,"failure_modes":[],'
                                    '"corrective_feedback":"ok"}'
                                )
                            }
                        }
                    ]
                }
                out = json.dumps(reply).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(out)))
                self.end_headers()
                self.wfile.write(out)

            def log_message(self, *args: Any) -> None:
                pass

        server = HTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            url = f"http://127.0.0.1:{server.server_port}/v1/chat/completions"
            monkeypatch.setenv(vision_judge.LOCAL_VISION_URL_ENV, url)
            monkeypatch.delenv("LLM_MODE", raising=False)
            monkeypatch.setattr(
                vision_judge, "_resolve_vision_model", lambda _repo: "llamacpp/inkling-2-mini"
            )

            verdict = vision_judge.run_visual_judge(
                self._request(str(sheet)),
                repo=tmp_path,
                offline=False,
                affected=["#panel"],
                failures=["HG-UI-CONSOLE: boom"],
            )
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=5)

        content = seen["body"]["messages"][0]["content"]
        assert seen["body"]["temperature"] == 0
        assert seen["body"]["model"] == "llamacpp/inkling-2-mini"
        assert any(part.get("type") == "image_url" for part in content)
        assert verdict["status"] == "PASS"
        assert verdict["confidence"] == 0.9
        assert verdict["model_used"] == "llamacpp/inkling-2-mini"
        assert verdict["affected_selectors"] == ["#panel"]
        validate_payload("visual_judge_verdict.schema.json", verdict)

    def test_unreachable_local_endpoint_skips_offline_cleanly(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        # Reserve a port, then release it so nothing answers on it.
        probe = HTTPServer(("127.0.0.1", 0), BaseHTTPRequestHandler)
        dead_port = probe.server_port
        probe.server_close()
        monkeypatch.setenv(
            vision_judge.LOCAL_VISION_URL_ENV,
            f"http://127.0.0.1:{dead_port}/v1/chat/completions",
        )
        monkeypatch.delenv("LLM_MODE", raising=False)
        monkeypatch.setattr(
            vision_judge, "_resolve_vision_model", lambda _repo: "llamacpp/inkling-2-mini"
        )

        verdict = vision_judge.run_visual_judge(
            self._request("sheet.png"),
            repo=tmp_path,
            offline=False,
            affected=["#panel"],
            failures=["HG-UI-CONSOLE: boom"],
        )

        assert verdict["status"] == "SKIPPED_OFFLINE"
        assert verdict["confidence"] == 0.0
        assert "unreachable" in verdict["corrective_feedback"]
        assert "refused" not in json.dumps(verdict).lower()
        assert "error" not in json.dumps(verdict).lower()
        validate_payload("visual_judge_verdict.schema.json", verdict)
