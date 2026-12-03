uv run python - <<'PY'
import contextlib, importlib, io, json, subprocess, tempfile
from pathlib import Path

root = Path.cwd()
orig_path = root / "harness" / "_orig_eval_check.py"
orig_path.write_text(subprocess.check_output(["git", "show", "HEAD:harness/efficiency_eval.py"], text=True), encoding="utf-8")
try:
    orig = importlib.import_module("harness._orig_eval_check")
    cur = importlib.import_module("harness.efficiency_eval")
    with tempfile.TemporaryDirectory() as td:
        runs = Path(td) / "runs"
        for name, tokens in (("a", 1000), ("b", 3000)):
            d = runs / name
            d.mkdir(parents=True)
            export = {"info": {"id": "ses_" + name}, "messages": [{"info": {"role": "assistant"}, "tokens": {"input": tokens, "output": 0}}]}
            (d / "session_export.json").write_text(json.dumps(export), encoding="utf-8")
        outs = []
        files = []
        for i, mod in enumerate((orig, cur)):
            out_file = Path(td) / f"report_{i}.json"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                mod.main(["--evaluate-runs-dir", str(runs), "--output", str(out_file)])
            outs.append(buf.getvalue())
            files.append(out_file.read_text(encoding="utf-8"))
        assert outs[0] == outs[1], "stdout drift"
        assert files[0] == files[1], "output-file drift"
        print("byte-identical default output: OK")
finally:
    orig_path.unlink(missing_ok=True)
PY