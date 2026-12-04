import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("warden", height=2.9)
skin = mat("wd_skin", 0x14434f, rough=0.9)
skin_l = mat("wd_skin_l", 0x23707a, rough=0.9)
skin_d = mat("wd_skin_d", 0x0a2630, rough=0.9)
glow = mat("wd_glow", 0x7ffff0, emit=3.5)
bone = mat("wd_bone", 0xb7c7bd, rough=0.7)

for n, p, par in [("root", (0, 0, 0), None), ("body", (0, 1.15, 0), "root"), ("head", (0, 2.35, 0.05), "body"),
                  ("armL", (0.78, 2.3, 0), "body"), ("armR", (-0.78, 2.3, 0), "body"),
                  ("foreL", (0.9, 1.5, 0.0), "armL"), ("foreR", (-0.9, 1.5, 0.0), "armR"),
                  ("legL", (0.28, 1.0, 0), "root"), ("legR", (-0.28, 1.0, 0), "root")]:
    r.bone(n, p, par)
for n, x in (("legL", 0.28), ("legR", -0.28)):
    r.seg(n, (x, 1.0, 0), (x * 1.05, 0.16, 0.0), 0.22, 0.17, skin, seg=14)
    r.box(n, (x * 1.05, 0.09, 0.09), (0.32, 0.18, 0.5), skin_d, bevel=0.07)
# torso
r.ell("body", (0, 1.3, 0), (0.42, 0.4, 0.34), skin_d)                 # waist
r.ell("body", (0, 1.95, 0.0), (0.68, 0.55, 0.45), skin)               # barrel chest
r.ell("body", (0, 2.2, -0.05), (0.78, 0.25, 0.4), skin_l)             # shoulders / back hump
for i in range(3):                                                    # glowing ribcage slits
    r.ell("body", (0, 1.7 + i * 0.2, 0.42), (0.3 - 0.04 * i, 0.04, 0.04), glow, seg=12, ring=5)
r.ell("body", (0, 1.75, 0.43), (0.04, 0.3, 0.035), glow, seg=8, ring=6)
for x in (0.5, -0.5):                                                 # shoulder sculk growths
    for k, (dz, hh) in enumerate([(-0.1, 0.18), (0.1, 0.13)]):
        r.cone("body", (x, 2.58 + 0.02 * k, dz), 0.07, 0.0, hh, glow, seg=6)
# arms
for n, f, x in (("armL", "foreL", 1), ("armR", "foreR", -1)):
    r.ell(n, (0.78 * x, 2.3, 0), (0.25, 0.25, 0.25), skin_l)
    r.seg(n, (0.78 * x, 2.3, 0), (0.9 * x, 1.5, 0), 0.2, 0.17, skin)
    r.seg(f, (0.9 * x, 1.5, 0), (0.92 * x, 0.7, 0.05), 0.17, 0.15, skin)
    r.ell(f, (0.92 * x, 0.55, 0.06), (0.22, 0.2, 0.22), skin_d)          # fist
    for k in (-1, 0, 1):
        r.ell(f, (0.92 * x + 0.07 * k, 0.4, 0.14), (0.05, 0.08, 0.05), bone, seg=8, ring=5)  # claws
# head: wide, flat, no eyes, two ear plates with glowing tendrils
r.box("head", (0, 2.62, 0.0), (0.8, 0.5, 0.6), skin, bevel=0.16, seg=4)
r.ell("head", (0, 2.55, 0.28), (0.2, 0.06, 0.06), skin_d)              # nostril-like brow
r.ell("head", (0, 2.47, 0.31), (0.2, 0.02, 0.02), glow, seg=10, ring=5)  # mouth line
for x in (0.38, -0.38):
    r.ell("head", (x * 1.15, 2.75, -0.02), (0.05, 0.3, 0.26), skin_l, rot=(0, 0, -0.3 if x > 0 else 0.3))
    r.ell("head", (x * 1.0, 3.05, -0.02), (0.03, 0.1, 0.08), glow, seg=8, ring=5)
    r.ell("head", (x * 0.7, 2.52, 0.3), (0.1, 0.1, 0.04), glow, seg=8, ring=5)
r.build()


def ex(kind, t, d):
    for f, a in (("foreL", "armL"), ("foreR", "armR")):
        rx = d.get(a, {}).get("r", (0, 0, 0))[0]
        d[f] = {"r": (max(-1.2, -0.2 + 0.6 * min(0, rx)), 0, 0)}
    if kind == "Attack":  # heavy slam
        k = pulse(t, 0.0, 1.0)
        d["body"] = {"r": ((-0.25 if t < 0.35 else 0.35) * k, 0, 0), "l": (0, 0, 0.2 * k if t > 0.35 else 0)}


biped_clips(r, arm0=-0.15, arm_amp=0.35, leg_amp=0.45, atk="swing", thick=0.3, extra=ex, arm_roll=0.04, bob=0.04, lean=0.12)
r.export(os.path.join(ROOT, "assets/models/mobs/warden.glb"))
r.preview(clip="Attack")
