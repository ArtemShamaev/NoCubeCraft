import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("ender_dragon", length=16.0)   # nose-to-tail-tip length; wings span roughly the same
skin = mat("ed_skin", 0x2e2740, rough=0.6)
skin_l = mat("ed_skin_l", 0x54476e, rough=0.6)
belly = mat("ed_belly", 0x6a5888, rough=0.7)
wing_m = mat("ed_wing", 0x4a3868, rough=0.7)
eye = mat("ed_eye", 0xe040ff, emit=5.0)
tooth = mat("ed_tooth", 0xdcd0e8)

r.bone("root", (0, 0, 0))
r.bone("body", (0, 3.0, 0), "root")
r.ell("body", (0, 3.0, 0), (1.15, 1.05, 2.7), skin)
r.ell("body", (0, 2.55, 0.1), (0.85, 0.6, 2.3), belly)
for i in range(5):    # back spines
    z = 1.8 - i * 0.9
    r.cone("body", (0, 4.05 - 0.04 * i, z), 0.14, 0.0, 0.5, skin_l, seg=6)

# neck
neck = [(0, 3.4, 2.4), (0, 3.8, 3.4), (0, 4.2, 4.4), (0, 4.3, 5.4), (0, 4.0, 6.3)]
rad = [0.78, 0.66, 0.56, 0.5, 0.46]
prev = "body"
for i in range(4):
    b = "neck%d" % i
    r.bone(b, neck[i], prev)
    r.seg(b, neck[i], neck[i + 1], rad[i], rad[i + 1], skin, seg=14)
    r.cone(b, ((neck[i][0] + neck[i + 1][0]) / 2, (neck[i][1] + neck[i + 1][1]) / 2 + rad[i] * 0.9, (neck[i][2] + neck[i + 1][2]) / 2),
           0.12, 0.0, 0.42, skin_l, seg=6)
    prev = b
# head (pivot at the neck end), jaw child
r.bone("head", neck[4], "neck3")
r.bone("jaw", (0, 3.9, 6.9), "head")
r.ell("head", (0, 4.15, 7.0), (0.62, 0.5, 0.95), skin)            # skull
r.ell("head", (0, 4.0, 8.05), (0.38, 0.3, 0.8), skin)             # snout
r.ell("head", (0, 3.82, 7.7), (0.46, 0.12, 1.1), belly)           # palate
r.ell("jaw", (0, 3.62, 7.55), (0.4, 0.14, 1.0), skin)             # lower jaw
for x in (0.17, -0.17):
    r.ell("head", (x, 4.05, 8.75), (0.05, 0.04, 0.05), eye, seg=6, ring=4)       # nostrils
    r.cone("head", (x * 1.4, 4.55, 6.7), 0.12, 0.0, 1.1, skin_l, rot=(-1.9, 0, 0.2 if x > 0 else -0.2), seg=7)  # horns
    r.ell("head", (x * 2.3, 4.25, 7.4), (0.08, 0.1, 0.14), eye, seg=8, ring=5)   # eyes (glow)
    for k in range(3):
        r.cone("head", (x * 0.9, 3.78, 7.7 + k * 0.35), 0.04, 0.0, 0.2, tooth, rot=(math.pi, 0, 0), seg=5)
        r.cone("jaw", (x * 0.85, 3.74, 7.5 + k * 0.4), 0.04, 0.0, 0.2, tooth, seg=5)
r.ell("head", (0, 4.5, 7.0), (0.14, 0.3, 0.55), skin_l, rot=(0.0, 0, 0))   # brow ridge crest

# tail
tail = [(0, 3.0, -2.4), (0, 2.9, -3.7), (0, 2.7, -5.0), (0, 2.5, -6.3), (0, 2.4, -7.4), (0, 2.4, -8.4), (0, 2.5, -9.2)]
trad = [0.85, 0.7, 0.55, 0.42, 0.3, 0.2, 0.06]
prev = "body"
for i in range(6):
    b = "tail%d" % i
    r.bone(b, tail[i], prev)
    r.seg(b, tail[i], tail[i + 1], trad[i], trad[i + 1], skin, seg=12)
    r.cone(b, ((tail[i][0] + tail[i + 1][0]) / 2, (tail[i][1] + tail[i + 1][1]) / 2 + trad[i] * 0.85, (tail[i][2] + tail[i + 1][2]) / 2),
           0.1, 0.0, 0.34, skin_l, seg=6)
    prev = b
r.ell("tail5", (0, 2.5, -9.1), (0.5, 0.06, 0.4), wing_m, seg=10, ring=5)   # small tail fin

# legs
for n, x, z in (("legFL", 0.95, 1.6), ("legFR", -0.95, 1.6), ("legBL", 1.0, -1.5), ("legBR", -1.0, -1.5)):
    r.bone(n, (x, 2.7, z), "body")
    big = z < 0
    s = 1.15 if big else 1.0
    r.seg(n, (x, 2.7, z), (x * 1.12, 1.5, z - 0.35 if big else z + 0.15), 0.5 * s, 0.32 * s, skin, seg=12)
    r.seg(n, (x * 1.12, 1.5, z - 0.35 if big else z + 0.15), (x * 1.15, 0.32, z + (0.2 if big else 0.55)), 0.3 * s, 0.2 * s, skin, seg=10)
    r.ell(n, (x * 1.15, 0.2, z + (0.55 if big else 0.85)), (0.28 * s, 0.2, 0.5 * s), skin_l)
    for k in (-1, 0, 1):
        r.cone(n, (x * 1.15 + 0.12 * k, 0.17, z + (1.0 if big else 1.3)), 0.07, 0.0, 0.25, tooth, rot=(math.pi / 2 + 0.2, 0, 0), seg=5)

# wings
for side, sg in (("L", 1), ("R", -1)):
    w1, w2 = "wing%s1" % side, "wing%s2" % side
    sh, el, wr = (0.95 * sg, 4.0, 1.0), (4.4 * sg, 4.7, 0.3), (8.4 * sg, 4.2, -0.6)
    r.bone(w1, sh, "body")
    r.bone(w2, el, w1)
    r.ell(w1, sh, (0.5, 0.45, 0.5), skin)
    r.seg(w1, sh, el, 0.3, 0.22, skin, seg=10)
    r.seg(w2, el, wr, 0.22, 0.12, skin, seg=10)
    tips = [(9.5 * sg, 3.5, -2.3), (7.7 * sg, 3.2, -4.0), (5.7 * sg, 3.6, -4.3)]
    for t in tips:
        r.seg(w2, wr, t, 0.1, 0.035, skin_l, seg=8)
    inner = [(1.0 * sg, 3.6, 0.8), el, (4.5 * sg, 4.3, -2.6), (1.0 * sg, 3.2, -2.2)]
    r.poly(w1, inner, wing_m, thick=0.06)
    outer = [el, wr, tips[0], (8.4 * sg, 3.5, -3.3), tips[1], (6.6 * sg, 3.5, -4.3), tips[2], (4.5 * sg, 4.3, -2.6)]
    r.poly(w2, outer, wing_m, thick=0.06)
    r.cone(w2, (wr[0], wr[1] + 0.05, wr[2] + 0.1), 0.06, 0.0, 0.4, tooth, rot=(math.pi / 2, 0, -sg * 1.2), seg=5)  # wing claw
r.build()

NECK = ["neck%d" % i for i in range(4)]
TAIL = ["tail%d" % i for i in range(6)]


def flap(ph, amp, base=0.12):
    """Wing pose; ph in turns."""
    d = {}
    for side, sg in (("L", 1), ("R", -1)):
        d["wing%s1" % side] = {"r": (0, 0, sg * (base + amp * S(ph * TAU)))}
        d["wing%s2" % side] = {"r": (0, 0, sg * (0.15 * amp + 0.9 * amp * S((ph - 0.12) * TAU)))}
    return d


def chain(ph, amp, bones, k=0.12, lag=0.1):
    return {b: {"r": (0, amp * S((ph - i * lag) * TAU) * (1 + k * i), 0)} for i, b in enumerate(bones)}


def legs_tuck(d, a):
    for n in ("legFL", "legFR"):
        d[n] = {"r": (-a, 0, 0)}
    for n in ("legBL", "legBR"):
        d[n] = {"r": (a * 0.6, 0, 0)}


def idle(t):
    d = flap(t, 0.1, 0.05)
    d.update(chain(t, 0.07, TAIL))
    for i, b in enumerate(NECK):
        d[b] = {"r": (0.03 * S((t - i * 0.08) * TAU), 0.05 * S((t - i * 0.1) * TAU), 0)}
    d["jaw"] = {"r": (0.05 + 0.04 * S(t * TAU), 0, 0)}
    d["body"] = {"l": (0, 0.1 * S(t * TAU), 0)}
    return d


def walk(t):
    d = flap(t, 0.5, 0.1)
    d.update(chain(t, 0.12, TAIL))
    for i, b in enumerate(NECK):
        d[b] = {"r": (0.05 * S((t - 0.2 - i * 0.05) * TAU), 0.04 * S(t * TAU), 0)}
    d["body"] = {"l": (0, 0.35 * S((t + 0.25) * TAU), 0), "r": (0.03, 0, 0)}
    legs_tuck(d, 0.4)
    d["jaw"] = {"r": (0.05, 0, 0)}
    return d


def run(t):
    d = flap(t, 0.75, 0.12)
    d.update(chain(t, 0.2, TAIL))
    for i, b in enumerate(NECK):
        d[b] = {"r": (0.08 + 0.06 * S((t - 0.2 - i * 0.05) * TAU), 0.0, 0)}
    d["body"] = {"l": (0, 0.5 * S((t + 0.25) * TAU), 0), "r": (0.14, 0, 0)}
    legs_tuck(d, 0.8)
    d["jaw"] = {"r": (0.12, 0, 0)}
    return d


def attack(t):
    wind = pulse(t, 0.0, 0.4)
    strike = pulse(t, 0.35, 0.85)
    d = flap(t, 0.3, 0.25 * (wind + strike))
    d.update(chain(t, 0.1, TAIL))
    for i, b in enumerate(NECK):
        d[b] = {"r": (-0.3 * wind + 0.45 * strike, 0, 0)}
    d["head"] = {"r": (-0.2 * wind + 0.15 * strike, 0, 0)}
    d["jaw"] = {"r": (0.9 * pulse(t, 0.3, 0.9), 0, 0)}
    d["body"] = {"l": (0, 0, 1.0 * strike - 0.4 * wind), "r": (0.1 * strike - 0.1 * wind, 0, 0)}
    return d


def hurt(t):
    k = pulse(t, 0, 1)
    d = flap(t, 0.15, 0.3 * k)
    for b in NECK:
        d[b] = {"r": (-0.28 * k, 0, 0.05 * S(t * TAU * 3) * k)}
    d["head"] = {"r": (-0.35 * k, 0, 0)}
    d["jaw"] = {"r": (0.7 * k, 0, 0)}
    d["body"] = {"r": (-0.12 * k, 0, 0.08 * k), "l": (0, -0.3 * k, -0.7 * k)}
    d.update({b: {"r": (0, 0.2 * k, 0)} for b in TAIL})
    return d


def death(t):
    k = smooth(t / 0.85)
    d = {}
    for side, sg in (("L", 1), ("R", -1)):
        d["wing%s1" % side] = {"r": (0, 0, sg * (0.1 - 1.2 * k))}
        d["wing%s2" % side] = {"r": (0, 0, sg * (-0.6 * k))}
    for i, b in enumerate(NECK):
        d[b] = {"r": (0.35 * k, 0, 0.05 * k)}
    d["head"] = {"r": (0.3 * k, 0.3 * k, 0.2 * k)}
    d["jaw"] = {"r": (0.8 * k, 0, 0)}
    for i, b in enumerate(TAIL):
        d[b] = {"r": (0, 0.25 * k, 0)}
    legs_tuck(d, -0.3 * k)
    d["body"] = {"l": (0, -1.75 * k, 0), "r": (0, 0, 0.15 * k)}
    return d


r.clip("Idle", 96, idle, samples=16)
r.clip("Walk", 48, walk, samples=16)
r.clip("Run", 24, run, samples=16)
r.clip("Attack", 42, attack, samples=21)
r.clip("Hurt", 16, hurt, samples=8)
r.clip("Death", 48, death, samples=12)
r.export(os.path.join(ROOT, "assets/models/mobs/ender_dragon.glb"), preview=False)
r.preview(cam=(0.9, -0.8, 0.9), clip="Idle")
r.preview(cam=(0.0, -1.0, 0.25), clip="Idle", suffix="_front")
r.preview(cam=(0.0, -0.1, 1.0), clip="Idle", suffix="_top")
r.preview(cam=(0.0, -0.1, 1.0), clip="Walk", suffix="_top", frame=7)
