import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

# Folded elytra worn on the back. Origin = top centre between the shoulder blades, wings hang
# down (-Y) to about -1.0 m and sit behind (-Z) the origin, facing +Z like the wearer.
r = Rig("elytra", animated=False)
a = mat("ey_a", 0xc4bfd2, rough=0.55)
b = mat("ey_b", 0x8f89a6, rough=0.55)
ridge = mat("ey_ridge", 0x5d5873, rough=0.5, metal=0.3)
for sg in (1, -1):
    r.ell("x", (sg * 0.2, -0.5, -0.1), (0.21, 0.5, 0.04), a, rot=(0.05, 0, sg * 0.1), seg=18, ring=12)
    r.ell("x", (sg * 0.36, -0.6, -0.15), (0.17, 0.4, 0.035), b, rot=(0.05, 0, sg * 0.3), seg=16, ring=10)
    r.ell("x", (sg * 0.12, -0.78, -0.13), (0.1, 0.22, 0.03), b, rot=(0.05, 0, sg * 0.05), seg=12, ring=8)
    r.seg("x", (sg * 0.02, -0.01, -0.07), (sg * 0.36, -0.12, -0.12), 0.035, 0.03, ridge, seg=8)   # leading spar
    r.seg("x", (sg * 0.1, -0.07, -0.09), (sg * 0.27, -0.92, -0.14), 0.02, 0.012, ridge, seg=6)     # centre spine
r.ell("x", (0, -0.03, -0.07), (0.1, 0.06, 0.05), ridge, seg=12, ring=8)   # harness knot
r.build()
r.export(os.path.join(ROOT, "assets/models/items/elytra.glb"))
r.preview(cam=(0.6, 1.0, 0.4), suffix="_back")
