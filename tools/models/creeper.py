import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("creeper", height=1.7)
green = mat("cr_green", 0x58b043)
dark = mat("cr_dark", 0x3c8a2e)
light = mat("cr_light", 0x7ccb5c)
face = mat("cr_face", 0x101810, rough=0.9)

r.bone("root", (0, 0, 0))
r.bone("body", (0, 0.5, 0), "root")
r.bone("head", (0, 1.15, 0), "body")
legs = {"legFL": (0.19, 0.27), "legFR": (-0.19, 0.27), "legBL": (0.19, -0.27), "legBR": (-0.19, -0.27)}
for n, (x, z) in legs.items():
    r.bone(n, (x, 0.5, z), "root")
    r.seg(n, (x, 0.46, z), (x, 0.12, z), 0.14, 0.15, green)
    r.ell(n, (x, 0.07, z + 0.01), (0.16, 0.08, 0.17), dark)

r.box("body", (0, 0.93, 0), (0.52, 0.78, 0.36), green, bevel=0.12)
r.box("head", (0, 1.43, 0), (0.58, 0.56, 0.56), green, bevel=0.13)
# mottled patches
for c, rr, m in [((0.1, 0.85, 0.185), (0.1, 0.12, 0.02), dark), ((-0.13, 1.1, 0.185), (0.08, 0.08, 0.02), light),
                 ((0.0, 0.7, 0.185), (0.12, 0.07, 0.02), dark), ((-0.2, 0.9, -0.185), (0.1, 0.14, 0.02), dark),
                 ((0.15, 1.12, -0.185), (0.1, 0.09, 0.02), light)]:
    r.ell("body", c, rr, m, seg=10, ring=6)
for c, rr, m in [((-0.2, 1.6, 0.28), (0.1, 0.07, 0.02), dark), ((0.19, 1.3, 0.28), (0.08, 0.08, 0.02), light),
                 ((0.25, 1.55, 0.0), (0.02, 0.1, 0.12), dark), ((0.0, 1.66, -0.1), (0.14, 0.02, 0.1), dark)]:
    r.ell("head", c, rr, m, seg=10, ring=6)
# face
for x in (0.14, -0.14):
    r.box("head", (x, 1.5, 0.285), (0.13, 0.13, 0.04), face, bevel=0.02, seg=2)
r.box("head", (0, 1.34, 0.285), (0.1, 0.12, 0.04), face, bevel=0.02, seg=2)
r.box("head", (0, 1.27, 0.285), (0.18, 0.12, 0.04), face, bevel=0.02, seg=2)
for x in (0.1, -0.1):
    r.box("head", (x, 1.17, 0.285), (0.08, 0.1, 0.04), face, bevel=0.02, seg=2)
r.build()


def legs_anim(ph, amp):
    d = {}
    for n, s in (("legFL", 1), ("legBR", 1), ("legFR", -1), ("legBL", -1)):
        d[n] = {"r": (s * amp * S(ph * TAU), 0, 0)}
    return d


def idle(t):
    return {"head": {"r": (0.03 * S(t * TAU), 0.05 * S(t * TAU), 0)}, "body": {"s": (1, 1 + 0.015 * S(t * TAU), 1)}}


def walk(t):
    d = legs_anim(t, 0.6)
    d["body"] = {"l": (0, 0.01 * abs(S(t * TAU * 2)), 0)}
    return d


def run(t):
    d = legs_anim(t, 0.95)
    d["body"] = {"l": (0, 0.03 * abs(S(t * TAU * 2)), 0), "r": (0.12, 0, 0)}
    return d


def attack(t):  # swell and shake, the creeper fuse
    k = smooth(t / 0.8) if t < 0.8 else 1 - smooth((t - 0.8) / 0.2)
    sc = 1 + 0.4 * k
    sh = 0.02 * k * S(t * TAU * 10)
    return {"body": {"s": (sc, 1 + 0.15 * k, sc), "l": (sh, 0, 0)}, "head": {"r": (0, sh * 3, 0)}}


def hurt(t):
    k = pulse(t, 0, 1)
    return {"root": {"r": (-0.35 * k, 0, 0.1 * k), "l": (0, 0, -0.05 * k)}, "head": {"r": (-0.2 * k, 0, 0)}}


def death(t):
    k = smooth(t / 0.7)
    return {"root": {"r": (0, 0, 1.5708 * k), "l": (-0.2 * k, 0.26 * k, 0)}}


r.clip("Idle", 48, idle, samples=12)
r.clip("Walk", 24, walk)
r.clip("Run", 14, run)
r.clip("Attack", 30, attack, samples=15)
r.clip("Hurt", 12, hurt, samples=6)
r.clip("Death", 30, death, samples=10)
r.export(os.path.join(ROOT, "assets/models/mobs/creeper.glb"))
r.preview(clip="Walk")
