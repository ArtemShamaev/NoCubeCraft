"""Shared helpers for generating the low-poly creature/item models.

Run a generator with:  nice -n 19 blender -b --python tools/models/<name>.py

Authoring coordinates are glTF-style: +X right, +Y up, +Z forward (the way the
model faces).  They are converted to Blender axes internally, so exported files
face +Z with real-world metre units.

Bones all rest pointing "up" with identity-like axes, so pose angles/locations
given to Rig.clip() are in glTF axes:  rx > 0 swings a hanging limb backwards
(-Z), rx < 0 forwards; ry turns left (about Y); rz rolls about the Z axis.
"""
import bpy, bmesh, math, json, struct, os, sys
from mathutils import Vector, Matrix, Quaternion, Euler

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PREVIEW_DIR = os.environ.get(
    "PREVIEW_DIR",
    "/tmp/claude-1000/-home-artem-Barnocraft-WE/4d867ac7-7aff-4d43-830b-639bf0ded25c/scratchpad/models")
CLIPS = ["Idle", "Walk", "Run", "Attack", "Hurt", "Death"]
FPS = 24


def B(p):
    """glTF-space point -> Blender space."""
    return Vector((p[0], -p[2], p[1]))


def hexc(h):
    r, g, b = ((h >> 16) & 255) / 255, ((h >> 8) & 255) / 255, (h & 255) / 255
    f = lambda c: c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    return (f(r), f(g), f(b), 1.0)


_mats = {}


def mat(name, color, rough=0.75, emit=0.0, metal=0.0):
    if name in _mats:
        return _mats[name]
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    n = next(x for x in m.node_tree.nodes if x.type == "BSDF_PRINCIPLED")
    c = hexc(color)
    n.inputs["Base Color"].default_value = c
    n.inputs["Roughness"].default_value = rough
    n.inputs["Metallic"].default_value = metal
    if emit > 0:
        n.inputs["Emission Color"].default_value = c
        n.inputs["Emission Strength"].default_value = emit
    m.diffuse_color = c
    _mats[name] = m
    return m


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    _mats.clear()


class Rig:
    def __init__(self, name, animated=True, height=None, length=None):
        reset()
        self.height, self.length, self.fit = height, length, 1.0
        self.name = name
        self.animated = animated
        self.bones = {}      # name -> (pivot, parent)
        self.parts = []      # (obj, bone)
        self.acts = {}

    # ---------------------------------------------------------------- bones
    def bone(self, name, pivot, parent=None):
        self.bones[name] = (tuple(pivot), parent)

    # ---------------------------------------------------------------- parts
    def _finish(self, obj, bone, material, smooth=True, angle=50):
        obj.data.materials.append(material)
        if smooth:
            for p in obj.data.polygons:
                p.use_smooth = True
        self.parts.append((obj, bone))
        return obj

    def _mesh(self, bm, name):
        me = bpy.data.meshes.new(name)
        bm.to_mesh(me)
        bm.free()
        ob = bpy.data.objects.new(name, me)
        bpy.context.scene.collection.objects.link(ob)
        return ob

    def _xform(self, bm, c, rot, scale=(1, 1, 1)):
        """scale (glTF axes), rotate (glTF euler XYZ), translate."""
        s = Matrix.Diagonal((scale[0], scale[2], scale[1], 1))  # blender axes
        bmat = Matrix.Translation(B(c))
        if rot != (0, 0, 0):
            q = Euler(rot, "XYZ").to_matrix().to_4x4()
            # rotation expressed in glTF axes -> conjugate by axis swap
            sw = Matrix(((1, 0, 0, 0), (0, 0, -1, 0), (0, 1, 0, 0), (0, 0, 0, 1)))
            q = sw @ q @ sw.inverted()
            bmat = bmat @ q
        bmesh.ops.transform(bm, matrix=bmat @ s, verts=bm.verts)

    def ell(self, bone, c, r, m, rot=(0, 0, 0), seg=14, ring=9):
        """Ellipsoid, radii r=(rx,ry,rz)."""
        bm = bmesh.new()
        bmesh.ops.create_uvsphere(bm, u_segments=seg, v_segments=ring, radius=1.0)
        self._xform(bm, c, rot, r)
        return self._finish(self._mesh(bm, "ell"), bone, m)

    def box(self, bone, c, size, m, bevel=0.06, rot=(0, 0, 0), seg=3, flat=False):
        """Rounded box, full size (sx,sy,sz); bevel in metres."""
        bm = bmesh.new()
        bmesh.ops.create_cube(bm, size=1.0)
        self._xform(bm, c, rot, size)
        ob = self._mesh(bm, "box")
        bev = ob.modifiers.new("b", "BEVEL")
        bev.width = bevel
        bev.segments = seg
        bev.limit_method = "NONE"
        bev.affect = "EDGES"
        bpy.context.view_layer.objects.active = ob
        bpy.ops.object.modifier_apply(modifier="b")
        return self._finish(ob, bone, m, smooth=not flat)

    def band(self, bone, c, size, y0, y1, m, bevel=0.3, seg=5):
        """Horizontal slice [y0, y1] (glTF Y, relative to c) of a rounded box: a ring that hugs a shell."""
        bm = bmesh.new()
        bmesh.ops.create_cube(bm, size=1.0)
        self._xform(bm, c, (0, 0, 0), size)
        ob = self._mesh(bm, "band")
        bev = ob.modifiers.new("b", "BEVEL")
        bev.width, bev.segments, bev.limit_method = bevel, seg, "NONE"
        bpy.context.view_layer.objects.active = ob
        bpy.ops.object.modifier_apply(modifier="b")
        bm = bmesh.new()
        bm.from_mesh(ob.data)
        for z, keep_above in ((c[1] + y0, True), (c[1] + y1, False)):
            g = bm.verts[:] + bm.edges[:] + bm.faces[:]
            bmesh.ops.bisect_plane(bm, geom=g, plane_co=(0, 0, z), plane_no=(0, 0, 1),
                                   clear_inner=keep_above, clear_outer=not keep_above)
        bm.to_mesh(ob.data)
        bm.free()
        return self._finish(ob, bone, m)

    def cone(self, bone, c, r0, r1, h, m, rot=(0, 0, 0), seg=14):
        """Cylinder/cone along Y, bottom radius r0, top radius r1."""
        bm = bmesh.new()
        bmesh.ops.create_cone(bm, cap_ends=True, segments=seg, radius1=r0, radius2=r1, depth=h)
        # create_cone runs along Blender Z, which is glTF Y
        self._xform(bm, c, rot)
        return self._finish(self._mesh(bm, "cone"), bone, m)

    def seg(self, bone, p0, p1, r0, r1, m, caps=True, seg=12):
        """Tapered limb between two glTF points with round ends."""
        a, b = B(p0), B(p1)
        d = b - a
        L = d.length
        bm = bmesh.new()
        bmesh.ops.create_cone(bm, cap_ends=True, segments=seg, radius1=r0, radius2=r1, depth=L)
        q = d.to_track_quat("Z", "Y")
        bmesh.ops.transform(bm, matrix=Matrix.Translation((a + b) / 2) @ q.to_matrix().to_4x4(), verts=bm.verts)
        ob = self._mesh(bm, "seg")
        self._finish(ob, bone, m)
        if caps:
            if r0 > 0.001:
                self.ell(bone, p0, (r0,) * 3, m, seg=seg, ring=6)
            if r1 > 0.001:
                self.ell(bone, p1, (r1,) * 3, m, seg=seg, ring=6)
        return ob

    def poly(self, bone, pts, m, thick=0.04):
        """Flat glTF-space polygon (convex fan from pts[0]) with thickness, e.g. membranes."""
        bm = bmesh.new()
        vs = [bm.verts.new(B(p)) for p in pts]
        bm.faces.new(vs)
        bmesh.ops.triangulate(bm, faces=bm.faces[:])
        ob = self._mesh(bm, "poly")
        s = ob.modifiers.new("s", "SOLIDIFY")
        s.thickness = thick
        s.offset = 0
        bpy.context.view_layer.objects.active = ob
        bpy.ops.object.modifier_apply(modifier="s")
        return self._finish(ob, bone, m, smooth=False)

    # ---------------------------------------------------------------- build
    def build(self):
        bpy.ops.object.select_all(action="DESELECT")
        # vertex groups then join
        for ob, bone in self.parts:
            if self.animated:
                vg = ob.vertex_groups.new(name=bone)
                vg.add(list(range(len(ob.data.vertices))), 1.0, "REPLACE")
        objs = [o for o, _ in self.parts]
        for o in objs:
            o.select_set(True)
        bpy.context.view_layer.objects.active = objs[0]
        bpy.ops.object.join()
        mesh = bpy.context.view_layer.objects.active
        mesh.name = self.name
        # weld duplicate verts left by overlapping primitives is not needed; keep as is
        self.mesh = mesh
        zs = [v.co.z for v in mesh.data.vertices]
        ys = [v.co.y for v in mesh.data.vertices]
        if self.height:
            self.fit = self.height / (max(zs) - min(zs))      # Blender Z = glTF up
        elif self.length:
            self.fit = self.length / (max(ys) - min(ys))      # Blender Y = glTF depth
        if self.fit != 1.0:
            mesh.data.transform(Matrix.Scale(self.fit, 4))
            self.bones = {n: (tuple(c * self.fit for c in p), par) for n, (p, par) in self.bones.items()}
        if not self.animated:
            return
        arm_d = bpy.data.armatures.new("Armature")
        arm = bpy.data.objects.new("Armature", arm_d)
        bpy.context.scene.collection.objects.link(arm)
        bpy.context.view_layer.objects.active = arm
        bpy.ops.object.mode_set(mode="EDIT")
        eb = {}
        for n, (p, par) in self.bones.items():
            b = arm_d.edit_bones.new(n)
            b.head = B(p)
            b.tail = B(p) + Vector((0, 0, 0.1))
            b.roll = 0
            eb[n] = b
        for n, (p, par) in self.bones.items():
            if par:
                eb[n].parent = eb[par]
        bpy.ops.object.mode_set(mode="OBJECT")
        mesh.parent = arm
        mod = mesh.modifiers.new("Armature", "ARMATURE")
        mod.object = arm
        self.arm = arm
        for pb in arm.pose.bones:
            pb.rotation_mode = "XYZ"

    # ---------------------------------------------------------------- anim
    def clip(self, name, frames, fn, loop=True, samples=None, linear=False):
        """fn(t) -> {bone: {'r':(rx,ry,rz), 'l':(x,y,z), 's':(sx,sy,sz)}}, t in [0,1]."""
        arm = self.arm
        act = bpy.data.actions.new(name)
        act.use_fake_user = True
        if arm.animation_data is None:
            arm.animation_data_create()
        arm.animation_data.action = act
        n = samples or max(8, min(16, frames // 2))
        ed = bpy.context.preferences.edit
        ed.keyframe_new_interpolation_type = "LINEAR" if linear else "BEZIER"
        for i in range(n + 1):
            t = i / n
            fr = 1 + round(t * frames)
            st = fn(t)
            for bn, pb in ((b.name, b) for b in arm.pose.bones):
                d = st.get(bn, {})
                pb.rotation_euler = d.get("r", (0, 0, 0))
                pb.location = tuple(c * self.fit for c in d.get("l", (0, 0, 0)))
                pb.scale = d.get("s", (1, 1, 1))
                pb.keyframe_insert("rotation_euler", frame=fr)
                pb.keyframe_insert("location", frame=fr)
                if "s" in d:
                    pb.keyframe_insert("scale", frame=fr)
        self.acts[name] = act

    # --------------------------------------------------------------- export
    def export(self, path, preview=True):
        if self.animated:
            bpy.context.scene.frame_set(1)
            for b in self.arm.pose.bones:
                b.rotation_euler = (0, 0, 0); b.location = (0, 0, 0); b.scale = (1, 1, 1)
        bpy.ops.object.select_all(action="SELECT")
        kw = dict(filepath=path, export_format="GLB", use_selection=False,
                  export_yup=True, export_apply=False, export_cameras=False,
                  export_lights=False)
        if self.animated:
            kw.update(export_animations=True, export_animation_mode="ACTIONS",
                      export_force_sampling=True, export_optimize_animation_size=False)
        else:
            kw.update(export_animations=False)
        bpy.ops.export_scene.gltf(**kw)
        if self.animated:
            reorder(path)
        report(path)
        if preview:
            self.preview()

    # ------------------------------------------------------------- preview
    def preview(self, cam=None, clip=None, suffix="", frame=None):
        sc = bpy.context.scene
        if self.animated:
            self.arm.animation_data.action = self.acts.get(clip or "Idle")
            sc.frame_set(frame or (1 + (6 if clip else 0)))
        mesh = self.mesh
        pts = [mesh.matrix_world @ Vector(c) for c in mesh.bound_box]
        mn = Vector((min(p.x for p in pts), min(p.y for p in pts), min(p.z for p in pts)))
        mx = Vector((max(p.x for p in pts), max(p.y for p in pts), max(p.z for p in pts)))
        ctr = (mn + mx) / 2
        size = max((mx - mn).length, 0.1)
        sc.render.engine = "BLENDER_WORKBENCH"
        sc.display.shading.light = "STUDIO"
        sc.display.shading.color_type = "MATERIAL"
        sc.display.shading.show_shadows = True
        sc.display.shading.show_cavity = False
        sc.render.resolution_x = sc.render.resolution_y = 640
        sc.render.film_transparent = False
        w = bpy.data.worlds.new("w"); w.color = (0.55, 0.62, 0.7); sc.world = w
        cd = bpy.data.cameras.new("c")
        cd.type = "ORTHO"
        cd.ortho_scale = size * 0.95
        co = bpy.data.objects.new("c", cd)
        sc.collection.objects.link(co)
        sc.camera = co
        # 3/4 view from front-right-above (front = glTF +Z = Blender -Y)
        d = Vector((0.75, -1.0, 0.55)).normalized() if cam is None else Vector(cam).normalized()
        co.location = ctr + d * size * 2
        co.rotation_euler = (ctr - co.location).to_track_quat("-Z", "Y").to_euler()
        os.makedirs(PREVIEW_DIR, exist_ok=True)
        tag = ("" if not clip else "_" + clip.lower()) + suffix
        sc.render.filepath = os.path.join(PREVIEW_DIR, self.name + tag + ".png")
        bpy.ops.render.render(write_still=True)


# ------------------------------------------------------------------ glb utils
def _read(path):
    d = open(path, "rb").read()
    jl = struct.unpack("<I", d[12:16])[0]
    j = json.loads(d[20:20 + jl])
    off = 20 + jl
    rest = d[off:]  # BIN chunk (header + data)
    return j, rest


def _write(path, j, rest):
    js = json.dumps(j, separators=(",", ":")).encode()
    js += b" " * ((4 - len(js) % 4) % 4)
    total = 12 + 8 + len(js) + len(rest)
    open(path, "wb").write(b"glTF" + struct.pack("<II", 2, total) + struct.pack("<I", len(js)) + b"JSON" + js + rest)


def reorder(path):
    """Put animations in the canonical order Idle..Death and strip any extras."""
    j, rest = _read(path)
    anims = {a["name"].split("|")[-1].split(".")[0]: a for a in j.get("animations", [])}
    j["animations"] = [anims[n] for n in CLIPS]
    for a in j["animations"]:
        a["name"] = a["name"].split("|")[-1].split(".")[0]
    _write(path, j, rest)


def report(path):
    j, rest = _read(path)
    import struct as st
    tris = 0
    for m in j["meshes"]:
        for p in m["primitives"]:
            tris += j["accessors"][p["indices"]]["count"] // 3
    # bbox from POSITION accessors, using mesh min/max (skinned meshes: rest pose, node transforms)
    mn = [1e9] * 3; mx = [-1e9] * 3
    nodes = j["nodes"]
    parent = {}
    for i, n in enumerate(nodes):
        for c in n.get("children", []):
            parent[c] = i

    def world(i):
        import math as m
        n = nodes[i]
        M = Matrix.Identity(4)
        if "matrix" in n:
            M = Matrix([n["matrix"][r::4] for r in range(4)])
        else:
            t = n.get("translation", [0, 0, 0]); r = n.get("rotation", [0, 0, 0, 1]); s = n.get("scale", [1, 1, 1])
            M = Matrix.Translation(t) @ Quaternion((r[3], r[0], r[1], r[2])).to_matrix().to_4x4() @ Matrix.Diagonal((*s, 1))
        return world(parent[i]) @ M if i in parent else M

    for i, n in enumerate(nodes):
        if "mesh" in n:
            W = world(i)
            for p in j["meshes"][n["mesh"]]["primitives"]:
                a = j["accessors"][p["attributes"]["POSITION"]]
                for cx in (a["min"][0], a["max"][0]):
                    for cy in (a["min"][1], a["max"][1]):
                        for cz in (a["min"][2], a["max"][2]):
                            v = W @ Vector((cx, cy, cz))
                            for k in range(3):
                                mn[k] = min(mn[k], v[k]); mx[k] = max(mx[k], v[k])
    print("GLB", os.path.basename(path), "nodes", len(nodes), "meshes", len(j["meshes"]),
          "tris", tris, "bbox_min", [round(x, 2) for x in mn], "bbox_max", [round(x, 2) for x in mx],
          "size", [round(mx[k] - mn[k], 2) for k in range(3)],
          "anims", [a["name"] for a in j.get("animations", [])])


# ----------------------------------------------------------------- anim utils
S = math.sin
C = math.cos
TAU = math.tau


def smooth(t):
    t = max(0.0, min(1.0, t))
    return t * t * (3 - 2 * t)


def pulse(t, a, b):
    """0 -> 1 -> 0 bump over [a, b]."""
    if t <= a or t >= b:
        return 0.0
    x = (t - a) / (b - a)
    return math.sin(x * math.pi)


def lerp(a, b, k):
    return a + (b - a) * k


def biped_clips(r, arm0=0.0, arm_amp=0.6, leg_amp=0.7, atk="swing", thick=0.15, lean=0.2,
                walk_f=24, run_f=14, extra=None, arm_roll=0.0, bob=0.03):
    """Standard humanoid clips for bones root/body/head/armL/armR/legL/legR.
    extra(kind, t, d) may edit the pose dict d in place."""
    ex = extra or (lambda kind, t, d: None)

    def pose(kind, t, d):
        ex(kind, t, d)
        return d

    def idle(t):
        s = S(t * TAU)
        return pose("Idle", t, {"body": {"s": (1, 1 + 0.012 * s, 1)}, "head": {"r": (0.03 * s, 0.04 * s, 0)},
                "armL": {"r": (arm0 + 0.05 * s, 0, -arm_roll)}, "armR": {"r": (arm0 - 0.05 * s, 0, arm_roll)}})

    def gait(k_leg, k_arm, ln, f):
        def fn(t):
            s = S(t * TAU)
            d = {"legL": {"r": (k_leg * s, 0, 0)}, "legR": {"r": (-k_leg * s, 0, 0)},
                 "armL": {"r": (arm0 - k_arm * s, 0, -arm_roll)}, "armR": {"r": (arm0 + k_arm * s, 0, arm_roll)},
                 "body": {"r": (ln, 0.06 * s * (k_leg / leg_amp), 0), "l": (0, bob * abs(S(t * TAU * 2)) * (k_leg / leg_amp), 0)},
                 "head": {"r": (-ln * 0.6, 0, 0)}}
            return pose("Walk" if f == walk_f else "Run", t, d)
        return fn

    def attack(t):
        if atk == "swing":
            if t < 0.35:
                a = lerp(arm0, -2.6, smooth(t / 0.35)); ln = -0.15 * smooth(t / 0.35)
            elif t < 0.55:
                k = smooth((t - 0.35) / 0.2); a = lerp(-2.6, -0.4, k); ln = lerp(-0.15, 0.4, k)
            else:
                k = smooth((t - 0.55) / 0.45); a = lerp(-0.4, arm0, k); ln = lerp(0.4, 0, k)
            d = {"armR": {"r": (a, 0, 0)}, "armL": {"r": (arm0 + 0.2, 0, -arm_roll)},
                 "body": {"r": (ln, 0.2 * (1 - smooth(t / 0.5)) if t < 0.5 else 0, 0)}, "head": {"r": (ln * 0.5, 0, 0)}}
        else:  # both arms lunge
            k = pulse(t, 0, 1)
            sw = 0.25 * S(t * TAU * 3)
            d = {"armR": {"r": (arm0 - 0.5 * k + sw, 0, arm_roll)}, "armL": {"r": (arm0 - 0.5 * k - sw, 0, -arm_roll)},
                 "body": {"r": (0.35 * k, 0, 0), "l": (0, 0, 0.12 * k)}, "head": {"r": (0.1 * k, 0, 0)}}
        return pose("Attack", t, d)

    def hurt(t):
        k = pulse(t, 0, 1)
        return pose("Hurt", t, {"root": {"r": (-0.2 * k, 0, 0), "l": (0, 0, -0.08 * k)}, "body": {"r": (-0.25 * k, 0, 0)},
                "head": {"r": (-0.3 * k, 0.2 * k, 0)},
                "armL": {"r": (arm0 + 0.5 * k, 0, -arm_roll - 0.3 * k)}, "armR": {"r": (arm0 + 0.5 * k, 0, arm_roll + 0.3 * k)}})

    def death(t):
        k = smooth(t / 0.75)
        return pose("Death", t, {"root": {"r": (-1.5708 * k, 0, 0), "l": (0, thick * k, -0.2 * k)},
                "armL": {"r": (arm0 * (1 - k) - 1.2 * k, 0, -0.5 * k)}, "armR": {"r": (arm0 * (1 - k) - 1.2 * k, 0, 0.5 * k)},
                "head": {"r": (-0.2 * k, 0, 0)}})

    r.clip("Idle", 48, idle, samples=12)
    r.clip("Walk", walk_f, gait(leg_amp, arm_amp, 0.0, walk_f))
    r.clip("Run", run_f, gait(leg_amp * 1.4, arm_amp * 1.5, lean, run_f))
    r.clip("Attack", 30, attack, samples=15)
    r.clip("Hurt", 12, hurt, samples=6)
    r.clip("Death", 30, death, samples=10)
