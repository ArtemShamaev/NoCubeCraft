import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

# Origin is the CENTRE of the crystal (it floats and spins around it). About 1.0 m across.
r = Rig("end_crystal", animated=False)
frame = mat("ec_frame", 0x4a3868, rough=0.45, metal=0.5)
frame_l = mat("ec_frame_l", 0x7a62a8, rough=0.4, metal=0.5)
pink = mat("ec_pink", 0xff4fd0, rough=0.2, emit=2.5)
core = mat("ec_core", 0xfff0ff, rough=0.2, emit=5.0)
H = 0.44
for sx in (-1, 1):
    for sy in (-1, 1):
        for sz in (-1, 1):
            r.ell("x", (sx * H, sy * H, sz * H), (0.085, 0.085, 0.085), frame_l, seg=12, ring=8)
for a in (-1, 1):
    for b in (-1, 1):
        r.seg("x", (-H, a * H, b * H), (H, a * H, b * H), 0.04, 0.04, frame, caps=False, seg=10)
        r.seg("x", (a * H, -H, b * H), (a * H, H, b * H), 0.04, 0.04, frame, caps=False, seg=10)
        r.seg("x", (a * H, b * H, -H), (a * H, b * H, H), 0.04, 0.04, frame, caps=False, seg=10)
r.box("x", (0, 0, 0), (0.46, 0.46, 0.46), pink, bevel=0.07, rot=(0.6155, 0.7854, 0))
r.box("x", (0, 0, 0), (0.24, 0.24, 0.24), core, bevel=0.05, rot=(0.3, 0.2, 0.7854))
r.build()
r.export(os.path.join(ROOT, "assets/models/items/end_crystal.glb"))
