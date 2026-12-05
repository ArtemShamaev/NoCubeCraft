import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("piglin_brute", height=2.15)
skin = mat("pb_skin", 0xd8837a)
skin_d = mat("pb_skin_d", 0xa8564e)
snout = mat("pb_snout", 0xc4685f)
hole = mat("pb_hole", 0x45201e)
tusk = mat("pb_tusk", 0xf4ecd2)
eye = mat("pb_eye", 0x120808)
iris = mat("pb_iris", 0xe03a20, emit=0.8)
armor = mat("pb_armor", 0x24201f, rough=0.55, metal=0.5)
cloth = mat("pb_cloth", 0x1c1216)
fur = mat("pb_fur", 0x2e1c16)
gold = mat("pb_gold", 0xf2c230, rough=0.3, metal=0.9)
wood = mat("pb_wood", 0x4a2f1a)

for n, p, par in [("root", (0, 0, 0), None), ("body", (0, 1.0, 0), "root"), ("head", (0, 1.8, 0.0), "body"),
                  ("armL", (0.5, 1.72, 0), "body"), ("armR", (-0.5, 1.72, 0), "body"),
                  ("legL", (0.18, 1.0, 0), "root"), ("legR", (-0.18, 1.0, 0), "root")]:
    r.bone(n, p, par)
# heavy legs in dark greaves
for n, x in (("legL", 0.18), ("legR", -0.18)):
    r.seg(n, (x, 0.98, 0), (x, 0.18, 0.0), 0.15, 0.125, cloth)
    r.box(n, (x, 0.6, 0.05), (0.26, 0.3, 0.3), armor, bevel=0.05)       # knee guard
    r.box(n, (x, 0.07, 0.07), (0.26, 0.15, 0.4), fur, bevel=0.05)
    r.box(n, (x, 0.2, 0.0), (0.28, 0.05, 0.28), gold, bevel=0.015)
# massive torso: black breastplate with gold trim
r.box("body", (0, 1.38, 0), (0.86, 0.9, 0.44), skin, bevel=0.12)
r.box("body", (0, 1.34, 0.0), (0.92, 0.7, 0.5), armor, bevel=0.08)
r.box("body", (0, 1.3, 0.255), (0.5, 0.5, 0.03), gold, bevel=0.012)    # gold crest plate
r.box("body", (0, 1.3, 0.275), (0.2, 0.2, 0.02), armor, bevel=0.01)
r.box("body", (0, 1.04, 0), (0.92, 0.12, 0.5), gold, bevel=0.03)        # belt
r.box("body", (0, 0.9, 0.0), (0.84, 0.3, 0.44), cloth, bevel=0.06)
r.box("body", (0, 1.72, 0.0), (1.0, 0.14, 0.52), fur, bevel=0.05)       # fur mantle
for x in (0.52, -0.52):
    r.ell("body", (x, 1.76, 0), (0.2, 0.15, 0.22), armor, seg=12, ring=8)   # pauldrons
    r.ell("body", (x, 1.84, 0), (0.05, 0.08, 0.05), gold, seg=6, ring=4)
# arms
for n, x in (("armL", 0.5), ("armR", -0.5)):
    r.seg(n, (x, 1.72, 0), (x, 0.95, 0), 0.125, 0.105, skin)
    r.ell(n, (x, 0.9, 0), (0.125, 0.125, 0.125), skin_d)
    r.seg(n, (x, 1.55, 0), (x, 1.15, 0), 0.14, 0.13, cloth)
    r.seg(n, (x, 1.12, 0), (x, 0.98, 0), 0.115, 0.115, armor)             # vambrace
# head: broad, scowling, long snout and big tusks
r.ell("head", (0, 2.02, 0.0), (0.34, 0.29, 0.3), skin)
r.ell("head", (0, 1.94, 0.3), (0.23, 0.15, 0.14), snout, seg=14, ring=9)
for x in (0.05, -0.05):
    r.ell("head", (x, 1.935, 0.435), (0.04, 0.05, 0.02), hole, seg=8, ring=5)
for x in (0.125, -0.125):
    r.ell("head", (x, 2.12, 0.23), (0.09, 0.04, 0.07), skin_d, rot=(0, 0, 0.35 if x > 0 else -0.35), seg=10, ring=6)
    r.ell("head", (x, 2.05, 0.27), (0.045, 0.045, 0.03), eye, seg=8, ring=5)
    r.ell("head", (x, 2.05, 0.295), (0.02, 0.022, 0.01), iris, seg=6, ring=4)
    r.cone("head", (x * 1.5, 1.92, 0.4), 0.035, 0.0, 0.16, tusk, seg=6)
for x in (0.34, -0.34):
    s = 1 if x > 0 else -1
    r.ell("head", (x * 1.2, 2.1, -0.02), (0.17, 0.06, 0.1), skin_d, rot=(0, 0, 0.5 * s), seg=12, ring=8)  # torn ears
    r.ell("head", (x * 1.5, 2.04, -0.02), (0.03, 0.06, 0.06), gold, seg=8, ring=6)
r.box("head", (0, 2.2, -0.02), (0.46, 0.08, 0.46), armor, bevel=0.025)   # black skullcap
r.box("head", (0, 2.24, -0.02), (0.1, 0.05, 0.4), gold, bevel=0.015)
# golden axe in the right hand: a long haft with a broad blade
r.seg("armR", (-0.5, 1.0, 0.0), (-0.5, 0.18, 0.0), 0.035, 0.035, wood, seg=8)
r.box("armR", (-0.5, 0.2, 0.0), (0.07, 0.07, 0.07), gold, bevel=0.02)
r.box("armR", (-0.5, 0.58, 0.11), (0.05, 0.38, 0.2), gold, bevel=0.02, seg=2)
r.cone("armR", (-0.5, 0.58, 0.28), 0.19, 0.01, 0.12, gold, rot=(1.5708, 0, 0), seg=4)
r.box("armR", (-0.5, 0.58, -0.07), (0.05, 0.12, 0.09), gold, bevel=0.015)
r.build()

biped_clips(r, arm0=-0.15, arm_amp=0.35, leg_amp=0.5, atk="swing", thick=0.2)
r.export(os.path.join(ROOT, "assets/models/mobs/piglin_brute.glb"))
r.preview(clip="Attack")
