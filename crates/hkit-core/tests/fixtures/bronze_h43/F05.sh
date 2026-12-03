python3 -c "
import math
def wilson_interval(successes, n, z=1.96):
    if n < 0 or successes < 0 or successes > n:
        raise ValueError
    if z <= 0:
        raise ValueError
    if n == 0:
        return (0.0, 1.0)
    p = successes / n
    z2 = z * z
    denom = 1.0 + z2 / n
    center = (p + z2 / (2 * n)) / denom
    margin = (z / denom) * math.sqrt(p * (1.0 - p) / n + z2 / (4 * n * n))
    lower = min(1.0, max(0.0, center - margin))
    upper = min(1.0, max(0.0, center + margin))
    return (round(lower, 4), round(upper, 4))
for args in [(3,5),(50,100),(0,5),(5,5),(1,1000),(500,1000),(3,5,1.0),(1,2),(7,10)]:
    print(args, wilson_interval(*args))
"