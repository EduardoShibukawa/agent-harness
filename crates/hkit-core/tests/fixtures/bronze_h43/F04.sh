uv run python - <<'PY'
import contextlib, importlib, io, json, subprocess, tempfile
from pathlib import Path
from types import ModuleType

root = Path.cwd()
source = subprocess.check_output(["git", "show", "HEAD:harness/efficiency_eval.py"], text=True)
source = source.replace("ROOT = Path(__file__).resolve().parents[1]", f"ROOT = Path({str(root)!r})")
previous = ModuleType("previous_eval")
exec(compile(source, "previous_eval", "exec"), previous.__dict__)
current = importlib.import_module("harness.efficiency_eval")
with tempfile.TemporaryDirectory() as td:
    runs = Path(td) / "runs"
    for name, tokens in (("a", 1000), ("b", 3000)):
        d = runs / name
        d.mkdir(parents=True)
        export = {"info": {"id": "s" + name}, "messages": [{"info": {"role": "assistant"}, "tokens": {"input": tokens, "output": 0}}]}
        (d / "session_export.json").write_text(json.dumps(export), encoding="utf-8")
    logs, files = [], []
    for i, module in enumerate((previous, current)):
        destination = Path(td) / f"report_{i}.json"
        capture = io.StringIO()
        with contextlib.redirect_stdout(capture):
            module.main(["--evaluate-runs-dir", str(runs), "--output", str(destination)])
        logs.append(capture.getvalue())
        files.append(destination.read_text(encoding="utf-8"))
    assert logs[0] == logs[1], "stdout drift"
    assert files[0] == files[1], "output-file drift"
print("byte-identical default output: OK")
PY