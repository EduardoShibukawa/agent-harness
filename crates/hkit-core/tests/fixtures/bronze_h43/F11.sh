python3 -c "
import math
s, n, z = 3, 5, 1.96
p = s / n
den = 1 + z*z/n
center = (p + z*z/(2*n)) / den
margin = (z / den) * math.sqrt(p*(1-p)/n + z*z/(4*n*n))
print(repr(center), repr(margin), repr(center-margin), repr(center+margin))
print(round(center-margin, 4), round(center+margin, 4))
"