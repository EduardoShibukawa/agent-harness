python3 - <<'PY'
import math
def wilson(s, n, z=1.96):
    p = s / n
    den = 1 + z*z/n
    c = (p + z*z/(2*n)) / den
    m = z/den * math.sqrt(p*(1-p)/n + z*z/(4*n*n))
    return c-m, c+m
print(wilson(3,5))
print(tuple(round(v,4) for v in wilson(3,5)))
PY