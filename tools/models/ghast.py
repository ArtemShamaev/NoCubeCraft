import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

r = Rig("ghast")   # no fit: body is a 4 m rounded cube hovering over the tentacles
white = mat("gh_white", 0xf1f1ee, rough=0.9)
grey = mat("gh_grey", 0xd2d2d0, rough=0.9)
dark = mat("gh_dark", 0x2a2222, rough=0.9)
mouth_m = mat("gh_mouth", 0x5a1a18, rough=0.9)

r.bone("root", (0, 0, 0))
r.bone("body", (0, 4.0, 0), "root")
r.bone("mouth", (0, 3.3, 2.0), "body")
r.box("body", (0, 4.0, 0), (4, 4, 4), white, bevel=1.0, seg=6)
# face on +Z: sad closed eyes, small round mouth
for x in (1.05, -1.05):
    r.ell("body", (x, 4.35, 1.95), (0.5, 0.1, 0.12), dark, rot=(0, 0, 0.35 if x > 0 else -0.35), seg=12, ring=6)
r.ell("mouth", (0, 3.3, 1.97), (0.36, 0.3, 0.12), mouth_m, seg=12, ring=8)
# subtle shading patches
for c, rr in [((1.2, 5.5, 0.8), (0.9, 0.05, 0.7)), ((-1.1, 5.5, -0.5), (0.8, 0.05, 0.8)), ((1.95, 3.6, -0.6), (0.05, 0.9, 0.9))]:
    r.ell("body", c, rr, grey, seg=10, ring=6)
tent = []
spots = [(-1.15, -1.15, 2.0), (0, -1.2, 1.7), (1.15, -1.15, 1.9),
         (-1.2, 0, 1.6), (0, 0, 1.95), (1.2, 0, 1.8),
         (-1.15, 1.15, 1.9), (0, 1.2, 1.6), (1.15, 1.15, 2.0)]
for i, (x, z, L) in enumerate(spots):
    n = "t%d" % i
    r.bone(n, (x, 2.2, z), "body")
    r.seg(n, (x, 2.1, z), (x, 2.1 - L, z), 0.34, 0.12, white, seg=10)
    tent.append(n)
# lift so the longest tentacle tip is at y = 0 (done by shifting everything in Rig.build via fit? -> do explicitly)
r.build()
mn = min(v.co.z for v in r.mesh.data.vertices)
print("ghast min z", mn)

def tent_wave(t, amp, spd=1, bias=0.0):
    d = {}
    for i, n in enumerate(tent):
        ph = t * TAU * spd + i * 0.9
        d[n] = {"r": (amp * S(ph) + bias, 0, amp * 0.7 * C(ph))}
    return d

def idle(t):
    d = tent_wave(t, 0.14)
    d["body"] = {"l": (0, 0.12 * S(t * TAU), 0), "r": (0.02 * S(t * TAU), 0, 0)}
    return d

def fly(amp, bob, spd):
    def fn(t):
        d = tent_wave(t, amp, spd, 0.2 if spd > 1 else 0.0)
        d["body"] = {"l": (0, bob * S(t * TAU * 2), 0), "r": (0.1 if spd > 1 else 0.04, 0, 0.04 * S(t * TAU))}
        return d
    return fn

def attack(t):
    k = pulse(t, 0.0, 1.0)
    wind = pulse(t, 0.0, 0.5)
    d = tent_wave(t, 0.2, 2, 0)
    d["body"] = {"r": (-0.35 * wind + 0.25 * (k - wind), 0, 0), "l": (0, 0.2 * wind, 0.5 * max(0, k - wind))}
    d["mouth"] = {"s": (1 + 1.2 * k, 1 + 2.0 * k, 1 + 0.5 * k)}
    return d

def hurt(t):
    k = pulse(t, 0, 1)
    d = tent_wave(t, 0.3, 2)
    d["body"] = {"r": (-0.2 * k, 0, 0.18 * S(t * TAU * 3) * k), "l": (0, 0, -0.35 * k)}
    d["mouth"] = {"s": (1 + 0.6 * k, 1 + 1.0 * k, 1)}
    return d

def death(t):
    k = smooth(t / 0.8)
    d = {}
    for n in tent:
        d[n] = {"r": (0.5 * k, 0, 0.3 * k), "s": (1, 1 - 0.8 * k, 1)}
    d["body"] = {"r": (0.25 * k, 0, 0.5 * k), "l": (0, -2.0 * k, 0)}
    d["mouth"] = {"s": (1 + 0.8 * k, 1 + 1.5 * k, 1)}
    return d

r.clip("Idle", 72, idle, samples=12)
r.clip("Walk", 48, fly(0.18, 0.12, 1), samples=12)
r.clip("Run", 30, fly(0.3, 0.2, 2), samples=12)
r.clip("Attack", 36, attack, samples=18)
r.clip("Hurt", 14, hurt, samples=7)
r.clip("Death", 36, death, samples=12)
r.export(os.path.join(ROOT, "assets/models/mobs/ghast.glb"))
r.preview(clip="Attack")
