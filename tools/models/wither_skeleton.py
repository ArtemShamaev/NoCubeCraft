import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("wither_skeleton", height=2.4)
bone = mat("ws_bone", 0x55555c, rough=0.6)
bone_l = mat("ws_bone_l", 0x84848c, rough=0.6)
void = mat("ws_void", 0x050507)
blade = mat("ws_blade", 0x3c3c46, rough=0.5, metal=0.4)
grip = mat("ws_grip", 0x4a3524)
ember = mat("ws_ember", 0xd8e6ff, emit=2.0)

for n, p, par in [("root", (0, 0, 0), None), ("body", (0, 1.15, 0), "root"), ("head", (0, 1.95, 0), "body"),
                  ("armL", (0.3, 1.9, 0), "body"), ("armR", (-0.3, 1.9, 0), "body"),
                  ("legL", (0.13, 1.1, 0), "root"), ("legR", (-0.13, 1.1, 0), "root")]:
    r.bone(n, p, par)
for n, x in (("legL", 0.13), ("legR", -0.13)):
    r.seg(n, (x, 1.1, 0), (x, 0.62, 0.02), 0.055, 0.045, bone)   # thigh
    r.seg(n, (x, 0.62, 0.02), (x, 0.08, 0), 0.04, 0.04, bone_l)  # shin
    r.ell(n, (x, 0.62, 0.025), (0.06, 0.06, 0.06), bone_l)      # knee
    r.box(n, (x, 0.04, 0.06), (0.12, 0.08, 0.26), bone, bevel=0.03)
# pelvis + spine + ribs
r.ell("body", (0, 1.12, 0), (0.22, 0.09, 0.1), bone)
r.seg("body", (0, 1.15, -0.02), (0, 1.9, -0.02), 0.04, 0.045, bone_l)
for i in range(6):
    y = 1.3 + i * 0.1
    w = 0.21 + 0.015 * i - 0.004 * i * i * 0.5
    r.ell("body", (0, y, 0), (w, 0.022, 0.12), bone, seg=14, ring=6)
r.ell("body", (0, 1.88, 0), (0.34, 0.04, 0.11), bone_l)  # collar / shoulders
r.seg("body", (0, 1.62, 0.105), (0, 1.34, 0.105), 0.03, 0.03, bone_l)  # sternum
for n, x in (("armL", 0.3), ("armR", -0.3)):
    r.ell(n, (x, 1.88, 0), (0.07, 0.07, 0.07), bone_l)
    r.seg(n, (x, 1.88, 0), (x, 1.4, 0), 0.045, 0.04, bone)
    r.seg(n, (x, 1.4, 0), (x, 0.92, 0), 0.04, 0.035, bone_l)
    r.ell(n, (x, 1.4, 0), (0.05, 0.05, 0.05), bone)
    r.ell(n, (x, 0.88, 0), (0.06, 0.06, 0.06), bone)
# skull
r.box("head", (0, 2.12, 0.0), (0.4, 0.36, 0.38), bone, bevel=0.12, seg=4)
r.box("head", (0, 1.98, 0.06), (0.3, 0.1, 0.24), bone_l, bevel=0.04)  # jaw
for x in (0.09, -0.09):
    r.ell("head", (x, 2.14, 0.185), (0.06, 0.055, 0.03), void, seg=10, ring=6)
    r.ell("head", (x, 2.14, 0.2), (0.015, 0.015, 0.01), ember, seg=6, ring=4)
r.ell("head", (0, 2.04, 0.19), (0.03, 0.045, 0.02), void, seg=8, ring=5)   # nose
for x in (-0.09, -0.03, 0.03, 0.09):
    r.box("head", (x, 1.985, 0.19), (0.03, 0.04, 0.02), void, bevel=0.005, seg=1)  # teeth gaps
# stone sword in right hand, along the forearm
r.seg("armR", (-0.3, 0.96, 0.0), (-0.3, 0.84, 0.0), 0.025, 0.025, grip, seg=8)
r.box("armR", (-0.3, 0.8, 0.0), (0.22, 0.05, 0.06), blade, bevel=0.02)
r.box("armR", (-0.3, 0.5, 0.0), (0.09, 0.58, 0.03), blade, bevel=0.012, seg=2)
r.cone("armR", (-0.3, 0.16, 0.0), 0.0, 0.045, 0.1, blade, seg=4)
r.build()
biped_clips(r, arm0=-0.1, arm_amp=0.55, leg_amp=0.6, atk="swing", thick=0.12)
r.export(os.path.join(ROOT, "assets/models/mobs/wither_skeleton.glb"))
r.preview(clip="Walk")
