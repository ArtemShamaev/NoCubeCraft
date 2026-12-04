import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("magma_cube")   # large cube, 1.0 m, true size
rock = mat("mc_rock", 0x4a2418, rough=0.95)
crust = mat("mc_crust", 0x5e2c1c, rough=0.95)
lava = mat("mc_lava", 0xff6a10, emit=3.5)
yel = mat("mc_yellow", 0xffd040, emit=4.0)

r.bone("root", (0, 0, 0))
r.bone("body", (0, 0, 0), "root")
r.box("body", (0, 0.5, 0), (1.0, 1.0, 1.0), rock, bevel=0.3, seg=6)
# glowing lava bands wrapped around the shell, slightly proud of it
for y0, y1 in ((0.13, 0.27), (0.72, 0.86)):
    r.band("body", (0, 0.5, 0), (1.03, 1.03, 1.03), y0 - 0.5, y1 - 0.5, lava)
for c, rr in (((0.3, 0.9, 0.2), (0.22, 0.03, 0.2)), ((-0.25, 0.9, -0.2), (0.2, 0.03, 0.2)), ((0.51, 0.45, 0.25), (0.03, 0.18, 0.2)), ((-0.51, 0.6, -0.2), (0.03, 0.2, 0.16))):
    r.ell("body", c, rr, crust, seg=10, ring=6)
# face
for x in (0.2, -0.2):
    r.box("body", (x, 0.62, 0.505), (0.17, 0.13, 0.03), yel, bevel=0.02, seg=2)
r.box("body", (0, 0.42, 0.505), (0.4, 0.07, 0.03), yel, bevel=0.02, seg=2)
r.build()


def sq(y, xz, ly=0, lz=0):
    return {"body": {"s": (xz, y, xz), "l": (0, ly, lz)}}


def idle(t):
    s = S(t * TAU)
    return sq(1 - 0.04 * s, 1 + 0.025 * s)


def hop(h, f):
    def fn(t):
        if t < 0.25:    # crouch
            k = smooth(t / 0.25); return sq(1 - 0.25 * k, 1 + 0.12 * k)
        if t < 0.6:     # launch and fly
            u = (t - 0.25) / 0.35
            return sq(1 + 0.14 * S(u * math.pi), 1 - 0.07 * S(u * math.pi), h * S(u * math.pi), 0.0)
        if t < 0.75:    # land squash
            k = S((t - 0.6) / 0.15 * math.pi); return sq(1 - 0.28 * k, 1 + 0.14 * k)
        k = smooth((t - 0.75) / 0.25)
        return sq(0.9 + 0.1 * k, 1.05 - 0.05 * k)
    return fn


def attack(t):
    if t < 0.35:
        k = smooth(t / 0.35); return sq(1 - 0.35 * k, 1 + 0.2 * k, 0, -0.1 * k)
    if t < 0.6:
        u = (t - 0.35) / 0.25; return sq(0.65 + 0.6 * S(u * 1.5708), 1.2 - 0.3 * S(u * 1.5708), 0.35 * S(u * math.pi), 0.9 * S(u * 1.5708))
    k = smooth((t - 0.6) / 0.4)
    return sq(lerp(1.25, 1, k), lerp(0.9, 1, k), 0, lerp(0.9, 0, k))


def hurt(t):
    k = pulse(t, 0, 1)
    d = sq(1 - 0.3 * k, 1 + 0.15 * k, 0, -0.12 * k)
    d["body"]["r"] = (-0.1 * k, 0, 0.15 * S(t * TAU * 2) * k)
    return d


def death(t):
    k = smooth(t / 0.7)
    return sq(1 - 0.85 * k, 1 + 0.55 * k)


r.clip("Idle", 40, idle, samples=12)
r.clip("Walk", 28, hop(0.35, 28), samples=14)
r.clip("Run", 18, hop(0.5, 18), samples=18)
r.clip("Attack", 30, attack, samples=15)
r.clip("Hurt", 12, hurt, samples=6)
r.clip("Death", 30, death, samples=10)
r.export(os.path.join(ROOT, "assets/models/mobs/magma_cube.glb"))
r.preview(clip="Idle")
