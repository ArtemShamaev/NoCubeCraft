import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("zombie_pigman", height=1.9)
skin = mat("zp_skin", 0xd98f86)
skin_d = mat("zp_skin_d", 0x9c6b5c)
rag = mat("zp_rag", 0x6a4a36)
gold = mat("zp_gold", 0xf2c230, rough=0.35, metal=0.8)
eye = mat("zp_eye", 0x1a0d0d)
snout = mat("zp_snout", 0xc87a78)
tusk = mat("zp_tusk", 0xeee5cc)
hi = mat("zp_green", 0x6f8f4a)

for n, p, par in [("root", (0, 0, 0), None), ("body", (0, 0.9, 0), "root"), ("head", (0, 1.58, 0.0), "body"),
                  ("armL", (0.34, 1.5, 0), "body"), ("armR", (-0.34, 1.5, 0), "body"),
                  ("legL", (0.13, 0.9, 0), "root"), ("legR", (-0.13, 0.9, 0), "root")]:
    r.bone(n, p, par)
# legs
for n, x in (("legL", 0.13), ("legR", -0.13)):
    r.seg(n, (x, 0.88, 0), (x, 0.1, 0.0), 0.1, 0.085, rag)
    r.box(n, (x, 0.05, 0.05), (0.17, 0.1, 0.28), skin_d, bevel=0.04)
# torso
r.box("body", (0, 1.22, 0), (0.56, 0.72, 0.3), skin, bevel=0.1)
r.box("body", (0, 0.95, 0), (0.58, 0.18, 0.32), rag, bevel=0.06)
r.box("body", (0, 1.4, 0.0), (0.6, 0.12, 0.34), hi, bevel=0.05)  # ragged shoulder band
r.ell("body", (0, 1.15, 0.155), (0.15, 0.17, 0.02), gold)       # gold chest plate boss
# arms (rest hanging, animation raises them)
for n, x, sx in (("armL", 0.34, 1), ("armR", -0.34, -1)):
    r.seg(n, (x, 1.5, 0), (x, 0.82, 0), 0.085, 0.07, skin)
    r.ell(n, (x, 0.78, 0), (0.09, 0.09, 0.09), skin_d)
    r.seg(n, (x, 1.5, 0), (x, 1.22, 0), 0.105, 0.095, hi)   # sleeve
# head
r.ell("head", (0, 1.78, 0.0), (0.27, 0.25, 0.26), skin)
r.ell("head", (0, 1.73, 0.27), (0.14, 0.1, 0.09), snout, seg=12, ring=8)
for x in (0.05, -0.05):
    r.ell("head", (x, 1.73, 0.355), (0.025, 0.035, 0.02), eye, seg=8, ring=5)
for x in (0.19, -0.19):
    r.ell("head", (x, 1.74, 0.17), (0.04, 0.05, 0.03), eye, seg=8, ring=5)      # eyes
    r.ell("head", (x * 1.12, 1.97, -0.02), (0.1, 0.15, 0.035), skin_d, rot=(0, 0, -0.5 if x > 0 else 0.5))  # ears
    r.ell("head", (x * 0.6, 1.64, 0.3), (0.025, 0.07, 0.025), tusk, rot=(-0.3, 0, 0), seg=8, ring=5)
# golden sword in right hand (armR); points along the forearm so it sticks out when the arm is raised
r.seg("armR", (-0.34, 0.86, 0.0), (-0.34, 0.74, 0.0), 0.025, 0.025, mat("zp_hilt", 0x5a3a1a), seg=8)
r.box("armR", (-0.34, 0.7, 0.0), (0.2, 0.04, 0.05), gold, bevel=0.015)
r.box("armR", (-0.34, 0.35, 0.0), (0.06, 0.66, 0.018), gold, bevel=0.007, seg=2)
r.build()

biped_clips(r, arm0=-1.35, arm_amp=0.25, leg_amp=0.6, atk="swing", thick=0.16)
r.export(os.path.join(ROOT, "assets/models/mobs/zombie_pigman.glb"))
r.preview(clip="Attack")
