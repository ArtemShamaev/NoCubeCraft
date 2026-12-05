import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

# A purple shell in two halves, hinged at the back, with a pale head inside.
# Attack is the whole peek: the lid opens, the head looks around, the lid shuts (2.5 s).
r = Rig("shulker")
shell = mat("sh_shell", 0x9a63a8, rough=0.55)
dark = mat("sh_dark", 0x6c3f80, rough=0.6)
light = mat("sh_light", 0xc79ad4, rough=0.5)
core = mat("sh_core", 0x3b2147, rough=0.8)
skin = mat("sh_skin", 0xe6d79a, rough=0.6)
pupil = mat("sh_pupil", 0x1b1224, rough=0.4)

W = 0.9
H = 0.45
r.bone("root", (0, 0, 0))
r.bone("head", (0, 0.3, 0), "root")
r.bone("lid", (0, H, -W / 2), "root")

# bottom half: a dark hollow under the rim, the shell outside
r.box("root", (0, H / 2, 0), (W, H, W), shell, bevel=0.07, seg=3)
r.box("root", (0, H - 0.02, 0), (W - 0.18, 0.05, W - 0.18), core, bevel=0.01, seg=1, flat=True)
r.box("root", (0, 0.05, 0), (W + 0.02, 0.1, W + 0.02), dark, bevel=0.04, seg=2)
r.box("root", (0, H - 0.05, 0), (W + 0.02, 0.1, W + 0.02), light, bevel=0.04, seg=2)
# lid: the same, with a raised boss and a latch on the front
r.box("lid", (0, H + H / 2, 0), (W, H, W), shell, bevel=0.07, seg=3)
r.box("lid", (0, H + 0.05, 0), (W + 0.02, 0.1, W + 0.02), light, bevel=0.04, seg=2)
r.box("lid", (0, 2 * H - 0.05, 0), (W + 0.02, 0.1, W + 0.02), dark, bevel=0.04, seg=2)
r.box("lid", (0, 2 * H - 0.02, 0), (0.46, 0.1, 0.46), light, bevel=0.04, seg=2)
r.box("lid", (0, H + 0.1, W / 2), (0.16, 0.14, 0.04), dark, bevel=0.02, seg=2)
# head: a pale cube with two dark eyes on its face
r.box("head", (0, 0.32, 0), (0.42, 0.42, 0.42), skin, bevel=0.1, seg=3)
for x in (0.1, -0.1):
    r.box("head", (x, 0.34, 0.205), (0.1, 0.12, 0.03), pupil, bevel=0.02, seg=2)
r.build()


def idle(t):
    s = S(t * TAU)
    return {"head": {"l": (0, -0.12 + 0.005 * s, 0)}}


def attack(t):
    # 0..0.12 opens, holds with the head looking round, 0.84..1 shuts again
    up = smooth(t / 0.12) if t < 0.5 else 1 - smooth((t - 0.84) / 0.16)
    look = S(t * TAU * 1.5) * 0.5 * up
    return {"lid": {"r": (-0.75 * up, 0, 0), "l": (0, 0.1 * up, 0)},
            "head": {"l": (0, -0.12 + 0.3 * up, 0), "r": (0, look, 0)}}


def hurt(t):
    k = pulse(t, 0, 1)
    return {"root": {"r": (0.12 * k * S(t * TAU * 2), 0, 0.1 * k * S(t * TAU * 3)), "l": (0, 0, 0)},
            "head": {"l": (0, -0.12, 0)}}


def death(t):
    k = smooth(t / 0.7)
    return {"lid": {"r": (-1.2 * k, 0, 0), "l": (0, 0.5 * k, 0.25 * k)},
            "head": {"l": (0, -0.12 + 0.12 * k, 0), "s": (1, 1 - 0.7 * k, 1)},
            "root": {"s": (1, 1 - 0.3 * k, 1)}}


r.clip("Idle", 48, idle, samples=12)
r.clip("Walk", 24, idle, samples=12)
r.clip("Run", 24, idle, samples=12)
r.clip("Attack", 60, attack, samples=30)
r.clip("Hurt", 12, hurt, samples=6)
r.clip("Death", 30, death, samples=10)
r.export(os.path.join(ROOT, "assets/models/mobs/shulker.glb"), preview=False)
r.preview(clip="Idle")
r.preview(clip="Attack", frame=26, suffix="_open")
r.preview(clip="Attack", frame=26, suffix="_open_front", cam=(0.1, -1.0, 0.45))
r.preview(clip="Death", frame=24)
