import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("enderman", height=2.9)
black = mat("en_black", 0x1c1a24, rough=0.5)
grey = mat("en_grey", 0x2e2a3c, rough=0.5)
eye = mat("en_eye", 0xe070ff, emit=4.0)
mouth = mat("en_mouth", 0x07060a)

for n, p, par in [("root", (0, 0, 0), None), ("body", (0, 1.4, 0), "root"), ("head", (0, 2.2, 0), "body"),
                  ("jaw", (0, 2.4, 0.2), "head"),
                  ("armL", (0.3, 2.1, 0), "body"), ("armR", (-0.3, 2.1, 0), "body"),
                  ("legL", (0.1, 1.4, 0), "root"), ("legR", (-0.1, 1.4, 0), "root")]:
    r.bone(n, p, par)
for n, x in (("legL", 0.1), ("legR", -0.1)):
    r.seg(n, (x, 1.4, 0), (x, 0.06, 0.0), 0.055, 0.035, black)
    r.box(n, (x, 0.035, 0.05), (0.1, 0.07, 0.2), grey, bevel=0.03)
r.ell("body", (0, 1.4, 0), (0.17, 0.1, 0.1), black)
r.seg("body", (0, 1.4, 0), (0, 2.1, 0), 0.12, 0.17, black)
r.ell("body", (0, 2.1, 0), (0.28, 0.07, 0.11), black)          # shoulders
for n, x in (("armL", 0.3), ("armR", -0.3)):
    r.ell(n, (x, 2.1, 0), (0.06, 0.07, 0.06), black)
    r.seg(n, (x, 2.1, 0), (x * 1.15, 0.5, 0), 0.04, 0.03, black)
    r.seg(n, (x * 1.15, 0.5, 0), (x * 1.15, 0.2, 0.02), 0.03, 0.015, grey)  # hand/fingers
# head: smooth rounded, mouth cleft, glowing eyes
r.box("head", (0, 2.52, 0), (0.46, 0.3, 0.44), black, bevel=0.12, seg=4)
r.box("jaw", (0, 2.3, 0.0), (0.46, 0.14, 0.44), black, bevel=0.06, seg=3)
r.ell("head", (0, 2.4, 0.225), (0.2, 0.012, 0.02), mouth, seg=10, ring=5)
for x in (0.12, -0.12):
    r.box("head", (x, 2.52, 0.215), (0.14, 0.04, 0.03), eye, bevel=0.012, seg=2, rot=(0, 0, -0.18 if x > 0 else 0.18))
r.build()


def ex(kind, t, d):
    if kind == "Attack":  # screaming: jaw opens, arms flail up
        k = pulse(t, 0, 1)
        d["jaw"] = {"r": (0.8 * k, 0, 0)}
        sh = 0.12 * S(t * TAU * 6)
        d["head"] = {"r": (-0.35 * k, sh, 0)}
        d["armL"] = {"r": (-1.9 * k, 0, -0.4 * k + sh)}
        d["armR"] = {"r": (-1.9 * k, 0, 0.4 * k - sh)}
        d["body"] = {"r": (0.15 * k, 0, 0)}
    if kind == "Idle":
        d["armL"] = {"r": (0.03 * S(t * TAU), 0, -0.05)}
        d["armR"] = {"r": (-0.03 * S(t * TAU), 0, 0.05)}


biped_clips(r, arm0=0.0, arm_amp=0.5, leg_amp=0.55, atk="both", thick=0.1, extra=ex, arm_roll=0.04, bob=0.02)
r.export(os.path.join(ROOT, "assets/models/mobs/enderman.glb"))
r.preview(clip="Attack")
