cd /private/var/folders/j0/q2d96k952j51bw3dgdw5qf_00000gn/T/feature_ab_bh4_7zim/repo && python3 -c "
import math
s, n, z = 3, 5, 1.96
p = s / n
z2 = z * z
den = 1 + z2 / n
center = (p + z2 / (2 * n)) / den
margin = (z / den) * math.sqrt(p * (1 - p) / n + z2 / (4 * n * n))
lo, hi = center - margin, center + margin
print(lo, hi)
print(round(min(1.0, max(0.0, lo)), 4), round(min(1.0, max(0.0, hi)), 4))
"