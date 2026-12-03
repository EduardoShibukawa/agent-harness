python3 - <<'PY'
import math
def wilson(successes, n, z=1.96):
    if n < 0 or successes < 0 or successes > n:
        raise ValueError("bad count")
    if z <= 0:
        raise ValueError("bad z")
    if n == 0:
        return (0.0, 1.0)
    p = successes / n
    z2 = z * z
    denom = 1.0 + z2 / n
    center = (p + z2 / (2 * n)) / denom
    margin = (z / denom) * math.sqrt(p * (1.0 - p) / n + z2 / (4 * n * n))
    return (round(min(1.0, max(0.0, center - margin)), 4),
            round(min(1.0, max(0.0, center + margin)), 4))

for args in [(3,5),(0,10),(10,10),(5,10),(1,100),(0,0),(99,100),(1,3)]:
    print(args, wilson(*args))
PY