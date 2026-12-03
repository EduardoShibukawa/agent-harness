uv run python - <<'PY'
import contextlib, importlib, io, json, subprocess, tempfile
from pathlib import Path
from types import ModuleType

root = Path.cwd()
src = subprocess.check_output(["git", "show", "HEAD:harness/efficiency_eval.py"], text=True)
src = src.replace("ROOT = Path(__file__).resolve().parents[1]", f"ROOT = Path({str(root)!r})")
orig = ModuleType("orig_eval_check")
orig.__file__ = str(root / "harness" / "efficiency_eval.py")
exec(compile(src, orig.__file__, "exec"), orig.__dict__)
cur = importlib.import_module("harness.efficiency_eval")
with tempfile.TemporaryDirectory() as td:
    runs = Path(td) / "runs"
    for name, tokens in (("a", 1000), ("b", 3000)):
        d = runs / name
        d.mkdir(parents=True)
        export = {"info": {"id": "ses_" + name}, "messages": [{"info": {"role": "assistant"}, "tokens": {"input": tokens, "output": 0}}]}
        (d / "session_export.json").write_text(json.dumps(export), encoding="utf-8")
    outputs, files = [], []
    for i, mod in enumerate((orig, cur)):
        out_file = Path(td) / f"report_{i}.json"
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            mod.main(["--evaluate-runs-dir", str(runs), "--output", str(out_file)])
        outputs.append(buf.getvalue())
        files.append(out_file.read_text(encoding="utf-8"))
    assert outputs[0] == outputs[1], "stdout drift"
    assert files[0] == files[1], "output-file drift"
print("byte-identical default output: OK")
PY