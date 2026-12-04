import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

# Hand-held thruster, held like a sword. Origin = middle of the grip, long axis +Y,
# nose cone up (+Y), exhaust nozzle at the bottom (-Y). About 0.63 m long.
r = Rig("jet_booster", animated=False)
steel = mat("jb_steel", 0xaab2bd, rough=0.35, metal=0.8)
dark = mat("jb_dark", 0x3b4048, rough=0.4, metal=0.7)
red = mat("jb_red", 0xd8402c, rough=0.45, metal=0.3)
grip = mat("jb_grip", 0x23262b, rough=0.85)
glow = mat("jb_glow", 0xffa030, emit=3.0)
r.cone("x", (0, -0.035, 0), 0.062, 0.036, 0.08, dark, seg=16)        # nozzle bell, wide end down
r.cone("x", (0, -0.05, 0), 0.045, 0.045, 0.02, glow, seg=16)         # glowing nozzle throat
r.cone("x", (0, 0.065, 0), 0.03, 0.03, 0.13, grip, seg=12)           # grip
r.cone("x", (0, 0.155, 0), 0.068, 0.068, 0.045, dark, seg=16)        # collar / guard
r.cone("x", (0, 0.32, 0), 0.056, 0.056, 0.27, steel, seg=16)          # fuel tube
for y in (0.24, 0.40):
    r.cone("x", (0, y, 0), 0.062, 0.062, 0.025, red, seg=16)         # stripes
r.cone("x", (0, 0.51, 0), 0.056, 0.0, 0.1, red, seg=16)              # nose
for k in range(3):
    ang = k * TAU / 3
    x, z = 0.07 * S(ang), 0.07 * C(ang)
    r.box("x", (x, 0.2, z), (0.015, 0.09, 0.05), dark, bevel=0.005, seg=1, rot=(0, ang, 0))   # fins
r.build()
r.export(os.path.join(ROOT, "assets/models/items/jet_booster.glb"))
r.preview(cam=(0.8, 0.3, 1.0), suffix="_b")
