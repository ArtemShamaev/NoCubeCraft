import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("blaze")   # true size: ~1.8 m tall
rod_a = mat("bl_rod_a", 0xf0a21a, rough=0.5, emit=1.2)
rod_b = mat("bl_rod_b", 0xffd23a, rough=0.5, emit=1.6)
head_m = mat("bl_head", 0xe8b020, rough=0.6, emit=0.6)
head_d = mat("bl_head_d", 0x8a4a10, rough=0.7)
core = mat("bl_core", 0xff7a10, emit=4.0)
eye = mat("bl_eye", 0x1a0c04)

r.bone("root", (0, 0, 0))
r.bone("head", (0, 1.5, 0), "root")
ys = [0.3, 0.68, 1.06]
rad = [0.42, 0.5, 0.42]
for k in range(3):
    b = "ring%d" % k
    r.bone(b, (0, ys[k], 0), "root")
    for i in range(4):
        a = i * math.pi / 2 + k * 0.5
        x, z = rad[k] * S(a), rad[k] * C(a)
        r.seg(b, (x, ys[k] - 0.27, z), (x, ys[k] + 0.27, z), 0.05, 0.05, rod_a if (i + k) % 2 else rod_b, seg=8)
        r.box(b, (x, ys[k], z), (0.08, 0.1, 0.08), head_d, bevel=0.02, seg=1)  # ember band
r.ell("root", (0, 0.68, 0), (0.2, 0.34, 0.2), core, seg=12, ring=8)  # glowing core
r.box("head", (0, 1.52, 0), (0.46, 0.46, 0.46), head_m, bevel=0.11, seg=4)
for x in (0.11, -0.11):
    r.box("head", (x, 1.56, 0.225), (0.1, 0.06, 0.03), eye, bevel=0.012, seg=2, rot=(0, 0, -0.2 if x > 0 else 0.2))
r.ell("head", (0, 1.42, 0.228), (0.09, 0.03, 0.02), eye, seg=10, ring=5)
r.build()
r.height = None


def spin(k):
    return lambda t: {"ring0": {"r": (0, TAU * k * t, 0)}, "ring1": {"r": (0, -TAU * k * 0.7 * t, 0)},
                      "ring2": {"r": (0, TAU * k * 1.3 * t * 0 + TAU * k * t, 0)}}


def idle(t):
    d = spin(1)(t)
    d["head"] = {"r": (0.04 * S(t * TAU), 0, 0), "l": (0, 0.04 * S(t * TAU), 0)}
    d["root"] = {"l": (0, 0.05 * S(t * TAU), 0)}
    return d


def fly(k, tilt):
    def fn(t):
        d = spin(k)(t)
        d["head"] = {"r": (tilt, 0, 0.05 * S(t * TAU)), "l": (0, 0.05 * S(t * TAU * 2), 0)}
        d["root"] = {"l": (0, 0.08 * S(t * TAU * 2), 0), "r": (tilt, 0, 0)}
        return d
    return fn


def attack(t):
    k = pulse(t, 0, 1)
    d = spin(3)(t)
    for b in ("ring0", "ring1", "ring2"):
        d[b]["s"] = (1 + 0.5 * k, 1, 1 + 0.5 * k)
    d["head"] = {"r": (-0.25 * pulse(t, 0, 0.4) + 0.2 * pulse(t, 0.4, 1), 0, 0), "l": (0, 0, 0.35 * pulse(t, 0.3, 0.8))}
    return d


def hurt(t):
    k = pulse(t, 0, 1)
    d = spin(1)(t)
    d["root"] = {"r": (-0.3 * k, 0, 0.2 * k), "l": (0, 0, -0.15 * k)}
    d["head"] = {"r": (-0.3 * k, 0, 0)}
    return d


def death(t):
    k = smooth(t / 0.8)
    d = {}
    for i, b in enumerate(("ring0", "ring1", "ring2")):
        d[b] = {"r": (0, TAU * (1 - k) * t * 2 + 0.3 * k * i, 0), "s": (1 + 0.8 * k, 1, 1 + 0.8 * k), "l": (0, -0.05 * k, 0)}
    d["head"] = {"l": (0, -1.3 * k, 0), "r": (0.5 * k, 0, 0.4 * k)}
    d["root"] = {}
    return d


r.clip("Idle", 48, idle, samples=24, linear=True)
r.clip("Walk", 32, fly(1.0, 0.1), samples=16, linear=True)
r.clip("Run", 16, fly(2.0, 0.25), samples=16, linear=True)
r.clip("Attack", 30, attack, samples=15)
r.clip("Hurt", 12, hurt, samples=6)
r.clip("Death", 30, death, samples=10)
r.export(os.path.join(ROOT, "assets/models/mobs/blaze.glb"))
r.preview(clip="Walk")
