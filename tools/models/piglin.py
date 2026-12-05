import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("piglin", height=1.9)
skin = mat("pg_skin", 0xf2a496)
skin_d = mat("pg_skin_d", 0xd9806f)
snout = mat("pg_snout", 0xe88f82)
hole = mat("pg_hole", 0x5a2a28)
tusk = mat("pg_tusk", 0xf4ecd2)
eye = mat("pg_eye", 0x1b0e0c)
iris = mat("pg_iris", 0xe8b030, emit=0.4)
fur = mat("pg_fur", 0x4a2f22)
tunic = mat("pg_tunic", 0x7a4a2c)
cloth = mat("pg_cloth", 0x36231a)
gold = mat("pg_gold", 0xf2c230, rough=0.3, metal=0.9)
wood = mat("pg_wood", 0x5a3a1a)

for n, p, par in [("root", (0, 0, 0), None), ("body", (0, 0.9, 0), "root"), ("head", (0, 1.58, 0.0), "body"),
                  ("armL", (0.37, 1.5, 0), "body"), ("armR", (-0.37, 1.5, 0), "body"),
                  ("legL", (0.14, 0.9, 0), "root"), ("legR", (-0.14, 0.9, 0), "root")]:
    r.bone(n, p, par)
# legs: dark trousers, gold-strapped boots
for n, x in (("legL", 0.14), ("legR", -0.14)):
    r.seg(n, (x, 0.88, 0), (x, 0.16, 0.0), 0.115, 0.1, cloth)
    r.box(n, (x, 0.06, 0.06), (0.2, 0.14, 0.32), fur, bevel=0.05)
    r.box(n, (x, 0.2, 0.0), (0.22, 0.05, 0.22), gold, bevel=0.015)
# torso: broad pink chest under a leather tunic with a golden belt and buckle
r.box("body", (0, 1.24, 0), (0.64, 0.74, 0.34), skin, bevel=0.1)
r.box("body", (0, 1.2, 0.0), (0.68, 0.5, 0.38), tunic, bevel=0.07)
r.box("body", (0, 1.5, 0.0), (0.72, 0.1, 0.4), fur, bevel=0.04)      # fur collar
r.box("body", (0, 0.98, 0), (0.7, 0.1, 0.38), gold, bevel=0.03)       # belt
r.box("body", (0, 0.98, 0.2), (0.12, 0.12, 0.04), gold, bevel=0.015)  # buckle
r.box("body", (0, 0.82, 0.0), (0.62, 0.32, 0.34), cloth, bevel=0.06)  # loincloth top
r.box("body", (0, 0.66, 0.17), (0.34, 0.34, 0.03), tunic, bevel=0.02)  # front flap
# arms: pink, golden bracers
for n, x in (("armL", 0.37), ("armR", -0.37)):
    r.seg(n, (x, 1.5, 0), (x, 0.84, 0), 0.1, 0.085, skin)
    r.ell(n, (x, 0.8, 0), (0.1, 0.1, 0.1), skin_d)
    r.seg(n, (x, 1.5, 0), (x, 1.2, 0), 0.125, 0.115, fur)        # sleeve
    r.seg(n, (x, 1.0, 0), (x, 0.9, 0), 0.098, 0.098, gold)       # bracer
# head: wide, with a big flat snout and floppy ears
r.ell("head", (0, 1.8, 0.0), (0.3, 0.26, 0.27), skin)
r.ell("head", (0, 1.73, 0.27), (0.2, 0.13, 0.12), snout, seg=14, ring=9)
r.ell("head", (0.045, 1.725, 0.385), (0.035, 0.045, 0.02), hole, seg=8, ring=5)
r.ell("head", (-0.045, 1.725, 0.385), (0.035, 0.045, 0.02), hole, seg=8, ring=5)
for x in (0.11, -0.11):
    r.ell("head", (x, 1.88, 0.2), (0.07, 0.035, 0.06), skin_d, seg=10, ring=6)   # brow
    r.ell("head", (x, 1.82, 0.235), (0.04, 0.045, 0.03), eye, seg=8, ring=5)
    r.ell("head", (x, 1.82, 0.26), (0.016, 0.02, 0.01), iris, seg=6, ring=4)
for x in (0.3, -0.3):
    s = 1 if x > 0 else -1
    r.ell("head", (x * 1.2, 1.9, -0.02), (0.2, 0.07, 0.11), skin_d, rot=(0, 0, 0.35 * s), seg=12, ring=8)  # ears
    r.ell("head", (x * 1.15, 1.9, -0.01), (0.15, 0.04, 0.08), snout, rot=(0, 0, 0.35 * s), seg=10, ring=6)
for x in (0.13, -0.13):
    r.cone("head", (x, 1.68, 0.36), 0.025, 0.0, 0.1, tusk, seg=6)       # tusks
for x in (0.5, -0.5):
    r.ell("head", (x, 1.84, -0.02), (0.03, 0.06, 0.06), gold, seg=8, ring=6)   # earrings
# golden spiked club in the right hand
r.seg("armR", (-0.37, 0.88, 0.0), (-0.37, 0.7, 0.0), 0.03, 0.03, wood, seg=8)
r.seg("armR", (-0.37, 0.7, 0.0), (-0.37, 0.22, 0.0), 0.045, 0.1, gold)
r.ell("armR", (-0.37, 0.2, 0.0), (0.105, 0.09, 0.105), gold)
for dx, dz in ((0.1, 0), (-0.1, 0), (0, 0.1), (0, -0.1)):
    r.cone("armR", (-0.37 + dx, 0.24, dz), 0.03, 0.0, 0.07, gold, rot=(dz * 8, 0, -dx * 8), seg=6)
r.build()

biped_clips(r, arm0=-0.1, arm_amp=0.4, leg_amp=0.55, atk="swing", thick=0.16)
r.export(os.path.join(ROOT, "assets/models/mobs/piglin.glb"))
r.preview(clip="Attack")
