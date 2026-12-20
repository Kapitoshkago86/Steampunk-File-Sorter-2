"""Shared coordinate spec, Blender 5.x-safe procedural PBR materials, and bmesh utilities
for the modular high-detail 3D Steampunk Gnome modeled after assets/gnome_assistant.png.

Coordinate system:
  +Z : up (ground plane at Z = 0.0)
  -Y : front (facing camera)
  +X : gnome's LEFT  (viewer's RIGHT — clockwork gauntlet & belt gear buckle)
  -X : gnome's RIGHT (viewer's LEFT  — giant brass double-ended spanner)
Character height: ~1.15 m (boot soles at Z = 0.00 to cap button at Z ~ 1.15).
"""

import math
import bmesh
import bpy
from mathutils import Matrix, Vector

# Shared anchor specification (matches empties created by the assembler)
ANCHORS = {
    "root": {"world": (0.0, 0.0, 0.0), "note": "Ground origin. Parent for boots and pant cuffs."},
    "body_rig": {
        "parent": "root",
        "local": (0.0, 0.0, 0.30),
        "world": (0.0, 0.0, 0.30),
        "note": "Parent for olive shirt, charcoal overalls, straps, bib pocket, belt, belt gear.",
    },
    "head_rig": {
        "parent": "body_rig",
        "local": (0.0, -0.01, 0.47),
        "world": (0.0, -0.01, 0.77),
        "note": "Parent for head, rosy nose, cheeks, ears, eyes, eyebrows, beard, mustache, cap, goggles.",
    },
    "arm_r_piv": {
        "parent": "body_rig",
        "local": (-0.205, -0.01, 0.35),
        "world": (-0.205, -0.01, 0.65),
        "note": "Right shoulder (viewer's LEFT). Parent for right sleeve, forearm, gripping hand.",
    },
    "wrench_root": {
        "parent": "arm_r_piv",
        "local": (-0.175, -0.085, -0.085),
        "world": (-0.38, -0.095, 0.565),
        "default_rot": (0.0, -0.09, 0.0),
        "note": "Center of right gripping fist. Parent for giant straight brass double-ended spanner.",
    },
    "arm_l_piv": {
        "parent": "body_rig",
        "local": (0.205, -0.01, 0.35),
        "world": (0.205, -0.01, 0.65),
        "note": "Left shoulder (viewer's RIGHT). Parent for left sleeve, forearm, steampunk clockwork gauntlet.",
    },
}


def link_obj(obj, col):
    for c in list(obj.users_collection):
        c.objects.unlink(obj)
    col.objects.link(obj)


def make_empty(name, col, parent=None, location=(0.0, 0.0, 0.0), rotation=(0.0, 0.0, 0.0), size=0.10):
    e = bpy.data.objects.new(name, None)
    e.empty_display_type = "ARROWS"
    e.empty_display_size = size
    e.location = location
    e.rotation_euler = rotation
    link_obj(e, col)
    if parent is not None:
        e.parent = parent
    return e


def add_mesh(
    name,
    bm,
    col,
    mat,
    parent=None,
    location=(0.0, 0.0, 0.0),
    rotation=(0.0, 0.0, 0.0),
    scale=(1.0, 1.0, 1.0),
    smooth=True,
    auto_recalc=True,
):
    if auto_recalc and bm.faces:
        bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
    else:
        bm.normal_update()
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    if smooth:
        for p in mesh.polygons:
            p.use_smooth = True
    obj = bpy.data.objects.new(name, mesh)
    obj.location = location
    obj.rotation_euler = rotation
    obj.scale = scale
    if mat is not None:
        obj.data.materials.append(mat)
    link_obj(obj, col)
    if parent is not None:
        obj.parent = parent
    return obj


def _set_input(node, name, value):
    if name in node.inputs:
        node.inputs[name].default_value = value


def _build_procedural_mat(
    name,
    col_a,
    col_b=None,
    metallic=0.0,
    rough_a=0.5,
    rough_b=None,
    noise_scale=28.0,
    noise_detail=6.0,
    noise_roughness=0.6,
    bump_strength=0.0,
    bump_distance=0.004,
    sss_weight=0.0,
    coat_weight=0.0,
    coat_roughness=0.08,
    emission=None,
    emission_strength=0.0,
    specular_ior=0.5,
    stretch=(1.0, 1.0, 1.0),
):
    mat = bpy.data.materials.new(name=name)
    # Set Blender Viewport Display colors so the model appears fully colored even in Solid shading mode
    mat.diffuse_color = (*col_a, 1.0)
    mat.metallic = metallic
    mat.roughness = rough_a
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    out.location = (620, 0)
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.location = (300, 0)
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    _set_input(bsdf, "Metallic", metallic)
    _set_input(bsdf, "Specular IOR Level", specular_ior)
    if sss_weight > 0.0:
        _set_input(bsdf, "Subsurface Weight", sss_weight)
        _set_input(bsdf, "Subsurface Scale", 0.02)
    if coat_weight > 0.0:
        _set_input(bsdf, "Coat Weight", coat_weight)
        _set_input(bsdf, "Coat Roughness", coat_roughness)
    if emission is not None and emission_strength > 0.0:
        _set_input(bsdf, "Emission Color", (*emission, 1.0))
        _set_input(bsdf, "Emission Strength", emission_strength)

    need_noise = (col_b is not None) or (rough_b is not None) or (bump_strength > 0.0)
    if not need_noise:
        _set_input(bsdf, "Base Color", (*col_a, 1.0))
        _set_input(bsdf, "Roughness", rough_a)
        return mat

    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    tex_coord.location = (-740, 0)
    mapping = nt.nodes.new("ShaderNodeMapping")
    mapping.location = (-560, 0)
    mapping.inputs["Scale"].default_value = stretch
    nt.links.new(tex_coord.outputs["Object"], mapping.inputs["Vector"])

    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.location = (-360, 0)
    noise.inputs["Scale"].default_value = noise_scale
    noise.inputs["Detail"].default_value = noise_detail
    noise.inputs["Roughness"].default_value = noise_roughness
    nt.links.new(mapping.outputs["Vector"], noise.inputs["Vector"])

    if col_b is not None:
        mix_col = nt.nodes.new("ShaderNodeMix")
        mix_col.data_type = "RGBA"
        mix_col.location = (-40, 220)
        mix_col.inputs["A"].default_value = (*col_a, 1.0)
        mix_col.inputs["B"].default_value = (*col_b, 1.0)
        nt.links.new(noise.outputs["Fac"], mix_col.inputs["Factor"])
        nt.links.new(mix_col.outputs["Result"], bsdf.inputs["Base Color"])
    else:
        _set_input(bsdf, "Base Color", (*col_a, 1.0))

    if rough_b is not None:
        mr = nt.nodes.new("ShaderNodeMapRange")
        mr.location = (-40, -10)
        mr.inputs["From Min"].default_value = 0.25
        mr.inputs["From Max"].default_value = 0.75
        mr.inputs["To Min"].default_value = rough_a
        mr.inputs["To Max"].default_value = rough_b
        nt.links.new(noise.outputs["Fac"], mr.inputs["Value"])
        nt.links.new(mr.outputs["Result"], bsdf.inputs["Roughness"])
    else:
        _set_input(bsdf, "Roughness", rough_a)

    if bump_strength > 0.0:
        bump = nt.nodes.new("ShaderNodeBump")
        bump.location = (40, -230)
        bump.inputs["Strength"].default_value = bump_strength
        bump.inputs["Distance"].default_value = bump_distance
        nt.links.new(noise.outputs["Fac"], bump.inputs["Height"])
        nt.links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def _build_face_blush_mat(name):
    """Skin material driven by per-vertex `FaceTint` color attribute for seamless hand-painted
    rosy nose/cheek/lip blush and socket warmth with zero sharp geometry color seams."""
    mat = bpy.data.materials.new(name=name)
    mat.diffuse_color = (0.68, 0.40, 0.27, 1.0)
    mat.metallic = 0.0
    mat.roughness = 0.48
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    out.location = (640, 0)
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.location = (320, 0)
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    _set_input(bsdf, "Metallic", 0.0)
    _set_input(bsdf, "Specular IOR Level", 0.45)
    _set_input(bsdf, "Subsurface Weight", 0.16)
    _set_input(bsdf, "Subsurface Scale", 0.018)

    attr = nt.nodes.new("ShaderNodeAttribute")
    attr.attribute_name = "FaceTint"
    attr.location = (-340, 240)

    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    tex_coord.location = (-720, -100)
    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.location = (-440, -100)
    noise.inputs["Scale"].default_value = 52.0
    noise.inputs["Detail"].default_value = 7.0
    noise.inputs["Roughness"].default_value = 0.62
    nt.links.new(tex_coord.outputs["Object"], noise.inputs["Vector"])

    # Subtle skin pore tonal variation layered gently over vertex FaceTint
    mix_pore = nt.nodes.new("ShaderNodeMix")
    mix_pore.data_type = "RGBA"
    mix_pore.blend_type = "MULTIPLY"
    mix_pore.location = (20, 200)
    mix_pore.inputs["Factor"].default_value = 0.12
    nt.links.new(attr.outputs["Color"], mix_pore.inputs["A"])

    pore_col = nt.nodes.new("ShaderNodeMix")
    pore_col.data_type = "RGBA"
    pore_col.location = (-180, 60)
    pore_col.inputs["A"].default_value = (0.86, 0.78, 0.74, 1.0)
    pore_col.inputs["B"].default_value = (1.0, 0.98, 0.96, 1.0)
    nt.links.new(noise.outputs["Fac"], pore_col.inputs["Factor"])
    nt.links.new(pore_col.outputs["Result"], mix_pore.inputs["B"])
    nt.links.new(mix_pore.outputs["Result"], bsdf.inputs["Base Color"])

    mr = nt.nodes.new("ShaderNodeMapRange")
    mr.location = (-80, -80)
    mr.inputs["From Min"].default_value = 0.25
    mr.inputs["From Max"].default_value = 0.75
    mr.inputs["To Min"].default_value = 0.42
    mr.inputs["To Max"].default_value = 0.58
    nt.links.new(noise.outputs["Fac"], mr.inputs["Value"])
    nt.links.new(mr.outputs["Result"], bsdf.inputs["Roughness"])

    bump = nt.nodes.new("ShaderNodeBump")
    bump.location = (60, -240)
    bump.inputs["Strength"].default_value = 0.045
    bump.inputs["Distance"].default_value = 0.0018
    nt.links.new(noise.outputs["Fac"], bump.inputs["Height"])
    nt.links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])
    return mat


def create_materials():
    """Creates all shared procedural PBR materials tuned to match gnome_assistant.png."""
    return {
        "skin": _build_procedural_mat(
            "Mat_Skin",
            (0.66, 0.38, 0.25),
            (0.52, 0.27, 0.17),
            rough_a=0.48,
            rough_b=0.62,
            noise_scale=42.0,
            bump_strength=0.05,
            bump_distance=0.002,
            sss_weight=0.14,
        ),
        "skin_face": _build_face_blush_mat("Mat_SkinFace"),
        "skin_rosy": _build_procedural_mat(
            "Mat_SkinRosy",
            (0.64, 0.23, 0.16),
            (0.50, 0.16, 0.11),
            rough_a=0.42,
            rough_b=0.54,
            noise_scale=48.0,
            bump_strength=0.05,
            bump_distance=0.002,
            sss_weight=0.18,
        ),
        "sclera": _build_procedural_mat(
            "Mat_Sclera",
            (0.92, 0.89, 0.84),
            rough_a=0.10,
            coat_weight=0.9,
            coat_roughness=0.03,
        ),
        "iris": _build_procedural_mat(
            "Mat_Iris",
            (0.15, 0.075, 0.028),
            (0.28, 0.14, 0.048),
            rough_a=0.12,
            noise_scale=72.0,
            coat_weight=1.0,
            coat_roughness=0.02,
        ),
        "pupil": _build_procedural_mat(
            "Mat_Pupil",
            (0.02, 0.015, 0.015),
            rough_a=0.05,
            coat_weight=1.0,
            coat_roughness=0.02,
        ),
        "beard": _build_procedural_mat(
            "Mat_Beard",
            (0.80, 0.77, 0.71),
            (0.54, 0.51, 0.46),
            rough_a=0.70,
            rough_b=0.88,
            noise_scale=58.0,
            noise_detail=8.0,
            bump_strength=0.24,
            bump_distance=0.005,
            stretch=(2.6, 2.6, 0.55),
        ),
        "cap_leather": _build_procedural_mat(
            "Mat_CapLeather",
            (0.21, 0.105, 0.048),
            (0.11, 0.052, 0.022),
            rough_a=0.46,
            rough_b=0.68,
            noise_scale=36.0,
            noise_detail=7.0,
            bump_strength=0.22,
            bump_distance=0.0035,
        ),
        "dark_leather": _build_procedural_mat(
            "Mat_DarkLeather",
            (0.11, 0.052, 0.022),
            (0.055, 0.025, 0.011),
            rough_a=0.40,
            rough_b=0.60,
            noise_scale=38.0,
            noise_detail=7.0,
            bump_strength=0.20,
            bump_distance=0.0035,
        ),
        "boot_sole": _build_procedural_mat(
            "Mat_BootSole",
            (0.04, 0.032, 0.026),
            (0.07, 0.054, 0.042),
            rough_a=0.80,
            rough_b=0.94,
            noise_scale=45.0,
            bump_strength=0.24,
            bump_distance=0.004,
        ),
        "shirt_olive": _build_procedural_mat(
            "Mat_ShirtOlive",
            (0.24, 0.25, 0.115),
            (0.14, 0.15, 0.068),
            rough_a=0.78,
            rough_b=0.92,
            noise_scale=68.0,
            noise_detail=7.0,
            bump_strength=0.18,
            bump_distance=0.0035,
        ),
        "overalls_charcoal": _build_procedural_mat(
            "Mat_OverallsCharcoal",
            (0.065, 0.068, 0.074),
            (0.055, 0.045, 0.036),
            rough_a=0.82,
            rough_b=0.95,
            noise_scale=52.0,
            noise_detail=8.0,
            bump_strength=0.22,
            bump_distance=0.0035,
        ),
        "stitch_gold": _build_procedural_mat(
            "Mat_StitchGold",
            (0.36, 0.25, 0.11),
            (0.24, 0.16, 0.07),
            rough_a=0.78,
            noise_scale=40.0,
        ),
        "brass": _build_procedural_mat(
            "Mat_Brass",
            (0.74, 0.49, 0.15),
            (0.48, 0.30, 0.08),
            metallic=0.92,
            rough_a=0.26,
            rough_b=0.42,
            noise_scale=30.0,
            noise_detail=7.0,
            bump_strength=0.09,
            bump_distance=0.002,
        ),
        "brass_dark": _build_procedural_mat(
            "Mat_BrassDark",
            (0.36, 0.22, 0.065),
            (0.20, 0.12, 0.035),
            metallic=0.90,
            rough_a=0.34,
            rough_b=0.52,
            noise_scale=32.0,
            bump_strength=0.12,
            bump_distance=0.0025,
        ),
        "copper": _build_procedural_mat(
            "Mat_Copper",
            (0.72, 0.31, 0.14),
            (0.48, 0.19, 0.08),
            metallic=0.92,
            rough_a=0.22,
            rough_b=0.38,
            noise_scale=32.0,
            bump_strength=0.07,
            bump_distance=0.002,
        ),
        "copper_embroidery": _build_procedural_mat(
            "Mat_CopperEmbroidery",
            (0.88, 0.44, 0.20),
            (0.60, 0.25, 0.10),
            metallic=0.94,
            rough_a=0.18,
            rough_b=0.34,
            noise_scale=220.0,
            noise_detail=8.0,
            bump_strength=0.22,
            bump_distance=0.0014,
            coat_weight=0.35,
            coat_roughness=0.14,
            stretch=(1.2, 1.2, 5.0),
        ),
        "goggle_lens": _build_procedural_mat(
            "Mat_GoggleLens",
            (0.22, 0.095, 0.025),
            (0.40, 0.18, 0.045),
            metallic=0.35,
            rough_a=0.04,
            rough_b=0.08,
            noise_scale=12.0,
            coat_weight=1.0,
            coat_roughness=0.02,
            emission=(0.45, 0.19, 0.04),
            emission_strength=0.08,
        ),
        "dial_face": _build_procedural_mat(
            "Mat_DialFace",
            (0.90, 0.84, 0.68),
            (0.80, 0.72, 0.56),
            rough_a=0.35,
            noise_scale=25.0,
            coat_weight=0.6,
            coat_roughness=0.05,
        ),
        "dial_ink": _build_procedural_mat(
            "Mat_DialInk",
            (0.08, 0.06, 0.05),
            rough_a=0.45,
        ),
        "steel": _build_procedural_mat(
            "Mat_Steel",
            (0.42, 0.44, 0.47),
            (0.28, 0.30, 0.33),
            metallic=0.94,
            rough_a=0.28,
            rough_b=0.44,
            noise_scale=34.0,
            bump_strength=0.06,
            bump_distance=0.002,
        ),
    }


def bm_sphere(radius, segments=24, rings=16, scale=(1.0, 1.0, 1.0)):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=segments, v_segments=rings, radius=radius)
    if scale != (1.0, 1.0, 1.0):
        bmesh.ops.scale(bm, vec=scale, verts=bm.verts)
    return bm


def bm_ellipsoid(rx, ry, rz, segments=24, rings=16):
    return bm_sphere(1.0, segments=segments, rings=rings, scale=(rx, ry, rz))


def bm_cylinder(radius1, radius2, depth, segments=24):
    bm = bmesh.new()
    bmesh.ops.create_cone(
        bm,
        cap_ends=True,
        cap_tris=False,
        segments=segments,
        radius1=radius1,
        radius2=radius2,
        depth=depth,
    )
    return bm


def bm_capsule(p0, p1, r0, r1=None, segments=16, rings=5):
    """Builds a smooth tapered capsule connecting 3D points p0 and p1."""
    if r1 is None:
        r1 = r0
    v0 = Vector(p0)
    v1 = Vector(p1)
    diff = v1 - v0
    length = diff.length
    if length < 1e-6:
        return bm_sphere(max(r0, r1), segments=segments, rings=10)
    pts = [v0, v1]
    radii = [r0, r1]
    return bm_tube_along_points(pts, radii, segments=segments, cap_ends=True, round_caps=True, cap_rings=rings)


def bm_box(sx, sy, sz, bevel=0.0, bevel_segments=2):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    bmesh.ops.scale(bm, vec=(sx, sy, sz), verts=bm.verts)
    if bevel > 0.0:
        bmesh.ops.bevel(
            bm,
            geom=list(bm.edges),
            offset=bevel,
            segments=bevel_segments,
            affect="EDGES",
            clamp_overlap=True,
        )
    return bm


def bm_torus(major_r, minor_r, major_seg=28, minor_seg=14, arc=math.tau, scale_y=1.0):
    bm = bmesh.new()
    closed = abs(arc - math.tau) < 1e-4
    count = major_seg if closed else major_seg + 1
    rings = []
    for i in range(count):
        theta = (i / major_seg) * arc
        ct, st = math.cos(theta), math.sin(theta)
        ring = []
        for j in range(minor_seg):
            phi = (j / minor_seg) * math.tau
            cp, sp = math.cos(phi), math.sin(phi)
            r = major_r + minor_r * cp
            ring.append(bm.verts.new((r * ct, r * st * scale_y, minor_r * sp)))
        rings.append(ring)
    seg_end = major_seg if closed else major_seg
    for i in range(seg_end):
        ni = (i + 1) % count
        for j in range(minor_seg):
            nj = (j + 1) % minor_seg
            bm.faces.new((rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]))
    if not closed:
        bm.faces.new(list(reversed(rings[0])))
        bm.faces.new(rings[-1])
    return bm


def bm_lathe(profile_rz, segments=28, close_bottom=True, close_top=True):
    """Revolves a list of (radius, z) tuples around the local Z axis."""
    bm = bmesh.new()
    rings = []
    for r, z in profile_rz:
        rr = max(r, 1e-4)
        ring = []
        for s in range(segments):
            a = (s / segments) * math.tau
            ring.append(bm.verts.new((rr * math.cos(a), rr * math.sin(a), z)))
        rings.append(ring)
    for i in range(len(rings) - 1):
        r0, r1 = rings[i], rings[i + 1]
        for s in range(segments):
            ns = (s + 1) % segments
            bm.faces.new((r0[s], r0[ns], r1[ns], r1[s]))
    if close_bottom and len(rings) > 0:
        bm.faces.new(list(reversed(rings[0])))
    if close_top and len(rings) > 0:
        bm.faces.new(rings[-1])
    return bm


def bm_tube_along_points(
    points,
    radii,
    segments=12,
    cap_ends=True,
    round_caps=False,
    cap_rings=3,
    flatten_y=1.0,
):
    """Sweeps a smooth circular (or slightly elliptical) tube along 3D polyline points.
    `radii` may be a float or a sequence matching `len(points)`.
    Uses parallel transport frames so tubes never twist violently on curves.
    """
    pts = [Vector(p) for p in points]
    n = len(pts)
    if n < 2:
        return bm_sphere(radii if isinstance(radii, (int, float)) else radii[0], segments=segments)
    if isinstance(radii, (int, float)):
        rlist = [float(radii)] * n
    else:
        rlist = [float(r) for r in radii]

    # Compute tangents
    tangents = []
    for i in range(n):
        if i == 0:
            t = pts[1] - pts[0]
        elif i == n - 1:
            t = pts[-1] - pts[-2]
        else:
            t = pts[i + 1] - pts[i - 1]
        if t.length < 1e-6:
            t = Vector((0.0, 0.0, 1.0))
        else:
            t.normalize()
        tangents.append(t)

    # Initial frame
    t0 = tangents[0]
    ref = Vector((0.0, 1.0, 0.0)) if abs(t0.y) < 0.85 else Vector((1.0, 0.0, 0.0))
    normal = t0.cross(ref).normalized()
    binormal = t0.cross(normal).normalized()

    frames = [(normal, binormal)]
    for i in range(1, n):
        rot = tangents[i - 1].rotation_difference(tangents[i])
        normal = (rot @ normal).normalized()
        binormal = tangents[i].cross(normal).normalized()
        frames.append((normal, binormal))

    bm = bmesh.new()
    rings = []

    if round_caps and rlist[0] > 1e-4:
        t0 = tangents[0]
        n0, b0 = frames[0]
        for k in range(cap_rings, 0, -1):
            ang = (k / cap_rings) * (math.pi * 0.48)
            cr = rlist[0] * math.cos(ang)
            cz = -rlist[0] * math.sin(ang)
            center = pts[0] + t0 * cz
            ring = []
            for s in range(segments):
                a = (s / segments) * math.tau
                off = n0 * (cr * math.cos(a)) + b0 * (cr * math.sin(a) * flatten_y)
                ring.append(bm.verts.new(center + off))
            rings.append(ring)

    for i in range(n):
        c = pts[i]
        r = max(rlist[i], 1e-4)
        ni, bi = frames[i]
        ring = []
        for s in range(segments):
            a = (s / segments) * math.tau
            off = ni * (r * math.cos(a)) + bi * (r * math.sin(a) * flatten_y)
            ring.append(bm.verts.new(c + off))
        rings.append(ring)

    if round_caps and rlist[-1] > 1e-4:
        tn = tangents[-1]
        nn, bn = frames[-1]
        for k in range(1, cap_rings + 1):
            ang = (k / cap_rings) * (math.pi * 0.48)
            cr = rlist[-1] * math.cos(ang)
            cz = rlist[-1] * math.sin(ang)
            center = pts[-1] + tn * cz
            ring = []
            for s in range(segments):
                a = (s / segments) * math.tau
                off = nn * (cr * math.cos(a)) + bn * (cr * math.sin(a) * flatten_y)
                ring.append(bm.verts.new(center + off))
            rings.append(ring)

    for i in range(len(rings) - 1):
        r0, r1 = rings[i], rings[i + 1]
        for s in range(segments):
            ns = (s + 1) % segments
            bm.faces.new((r0[s], r0[ns], r1[ns], r1[s]))

    if cap_ends and rings:
        bm.faces.new(list(reversed(rings[0])))
        bm.faces.new(rings[-1])
    return bm


def bm_gear(
    outer_r=0.06,
    root_r=None,
    inner_r=0.02,
    thickness=0.014,
    teeth=8,
    spokes=0,
    hub_r=None,
    bevel=0.0015,
):
    """Creates a detailed gear aligned with local Z as its rotation axis.
    Optionally adds a raised rim/hub and spokes (e.g., spokes=4 or spokes=6).
    """
    if root_r is None:
        root_r = outer_r * 0.78
    bm = bmesh.new()
    steps = teeth * 4
    hz = thickness * 0.5
    ring_f_out, ring_f_in, ring_b_out, ring_b_in = [], [], [], []
    rim_in = inner_r if spokes == 0 else root_r * 0.76
    for i in range(steps):
        a = (i / steps) * math.tau
        r = outer_r if (i % 4 in (1, 2)) else root_r
        ca, sa = math.cos(a), math.sin(a)
        ring_f_out.append(bm.verts.new((r * ca, r * sa, hz)))
        ring_b_out.append(bm.verts.new((r * ca, r * sa, -hz)))
        ring_f_in.append(bm.verts.new((rim_in * ca, rim_in * sa, hz)))
        ring_b_in.append(bm.verts.new((rim_in * ca, rim_in * sa, -hz)))
    for i in range(steps):
        j = (i + 1) % steps
        bm.faces.new((ring_f_in[i], ring_f_out[i], ring_f_out[j], ring_f_in[j]))
        bm.faces.new((ring_b_out[i], ring_b_in[i], ring_b_in[j], ring_b_out[j]))
        bm.faces.new((ring_f_out[i], ring_b_out[i], ring_b_out[j], ring_f_out[j]))
        bm.faces.new((ring_b_in[i], ring_f_in[i], ring_f_in[j], ring_b_in[j]))

    if spokes > 0:
        hr = hub_r if hub_r is not None else max(inner_r * 1.45, root_r * 0.34)
        # Hub ring
        h_segs = 18
        h_fo, h_fi, h_bo, h_bi = [], [], [], []
        h_thick = thickness * 1.18
        hzh = h_thick * 0.5
        for i in range(h_segs):
            a = (i / h_segs) * math.tau
            ca, sa = math.cos(a), math.sin(a)
            h_fo.append(bm.verts.new((hr * ca, hr * sa, hzh)))
            h_bo.append(bm.verts.new((hr * ca, hr * sa, -hzh)))
            h_fi.append(bm.verts.new((inner_r * ca, inner_r * sa, hzh)))
            h_bi.append(bm.verts.new((inner_r * ca, inner_r * sa, -hzh)))
        for i in range(h_segs):
            j = (i + 1) % h_segs
            bm.faces.new((h_fi[i], h_fo[i], h_fo[j], h_fi[j]))
            bm.faces.new((h_bo[i], h_bi[i], h_bi[j], h_bo[j]))
            bm.faces.new((h_fo[i], h_bo[i], h_bo[j], h_fo[j]))
            bm.faces.new((h_bi[i], h_fi[i], h_fi[j], h_bi[j]))

        spoke_w = max(thickness * 0.72, outer_r * 0.14)
        spoke_len = max(rim_in - hr + 0.008, 0.005)
        spoke_mid = (rim_in + hr) * 0.5
        for s in range(spokes):
            a = (s / spokes) * math.tau
            mat = Matrix.Rotation(a, 4, "Z") @ Matrix.Translation((spoke_mid, 0.0, 0.0))
            mat = mat @ Matrix.Diagonal((spoke_len, spoke_w, thickness * 0.80, 1.0))
            bmesh.ops.create_cube(bm, size=1.0, matrix=mat)

    if bevel > 0.0:
        sharp_edges = [e for e in bm.edges if e.calc_face_angle(0.0) > 0.7]
        if sharp_edges:
            bmesh.ops.bevel(
                bm,
                geom=sharp_edges,
                offset=bevel,
                segments=1,
                affect="EDGES",
                clamp_overlap=True,
            )
    return bm
