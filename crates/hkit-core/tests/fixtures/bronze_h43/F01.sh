cd /private/var/folders/j0/q2d96k952j51bw3dgdw5qf_00000gn/T/feature_ab_fvoum5_t/repo && python3 - <<'PY'
src = "def big():\n"
for _ in range(40):
    src += "    x = 1\n"
src += "def deep():\n"
for level in range(1, 9):
    for _ in range(level * 4):
        src += " "
    src += "if True:\n"
lines = src.splitlines()

def indent_steps(line):
    trimmed = line.lstrip()
    leading = line[:len(line)-len(trimmed)]
    tabs = sum(1 for c in leading if c == '\t')
    spaces = sum(1 for c in leading if c == ' ')
    return tabs + spaces // 4

steps = [indent_steps(l) for l in lines]
maxlen = 0
for i, line in enumerate(lines):
    trimmed = line.strip()
    if not (trimmed.startswith("def ") or trimmed.startswith("async def ")):
        continue
    base = steps[i]
    length = 0
    levels = []
    for j in range(i+1, len(lines)):
        if not lines[j].strip():
            length += 1
            continue
        if steps[j] <= base:
            break
        length += 1
        levels.append(steps[j]-base)
    print("def at", i, "length", length, "levels", sorted(set(levels)))
    maxlen = max(maxlen, length)
print("max", maxlen)
print("total lines", len(lines), "steps tail", steps[41:45], steps[-5:])
PY