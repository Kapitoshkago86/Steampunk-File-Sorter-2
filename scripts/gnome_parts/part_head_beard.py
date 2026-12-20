"""High-detail sculpted head, hand-painted warm smiling face, lifelike blinking
eyes, feathered bushy eyebrows, white side/nape hair tufts, richly layered fluffy
U/V beard, and sculpted handlebar mustache for the Steampunk Gnome Assistant,
modeled closely after assets/gnome_assistant.png.

Local coordinate space (parented to anchors["head_rig"], world (0.0, -0.01, 0.77)):
  +Z : up (cap starts around Z_local = 0.215; visor clears brow at ~0.195;
           overalls bib top sits around Z_local = -0.09 / world 0.68)
  -Y : front (facing camera)
  +X : gnome's LEFT  (viewer's RIGHT)
  -X : gnome's RIGHT (viewer's LEFT)
"""

import math
import bmesh
from mathutils import Matrix, Vector

from .common import add_mesh, bm_ellipsoid, bm_lathe, bm_tube_along_points, make_empty


def _smoothstep(edge0, edge1, x):
    if abs(edge1 - edge0) < 1e-8:
        return 0.0
    t = max(0.0, min(1.0, (x - edge0) / (edge1 - edge0)))
    return t * t * (3.0 - 2.0 * t)


def _gauss2(x, z, cx, cz, sx, sz):
    dx = (x - cx) / max(sx, 1e-5)
    dz = (z - cz) / max(sz, 1e-5)
    return math.exp(-(dx * dx + dz * dz))


def _gauss3(x, y, z, cx, cy, cz, sx, sy, sz):
    dx = (x - cx) / max(sx, 1e-5)
    dy = (y - cy) / max(sy, 1e-5)
    dz = (z - cz) / max(sz, 1e-5)
    return math.exp(-(dx * dx + dy * dy + dz * dz))


def _lerp3(c0, c1, t):
    t = max(0.0, min(1.0, t))
    return (c0[0] + (c1[0] - c0[0]) * t, c0[1] + (c1[1] - c0[1]) * t, c0[2] + (c1[2] - c0[2]) * t)


def _local_matrix(obj):
    sx, sy, sz = obj.scale
    return Matrix.Translation(obj.location) @ obj.rotation_euler.to_matrix().to_4x4() @ Matrix.Diagonal((sx, sy, sz, 1.0))


def _matrix_to_ancestor(obj, ancestor):
    """Exact transform from obj-local into ancestor-local space without depsgraph update."""
    mat = Matrix.Identity(4)
    cur = obj
    while cur is not None and cur != ancestor:
        mat = _local_matrix(cur) @ mat
        cur = cur.parent
    return mat


def _crows_feet_weight(ax, z):
    """Radial smiling crow's-feet creases fanning gently from outer eye corners."""
    dx = ax - 0.068
    if dx <= 0.0 or dx >= 0.039:
        return 0.0
    env = _smoothstep(0.001, 0.009, dx) * _smoothstep(0.038, 0.019, dx)
    w = 0.0
    for z0, slope, width in ((0.1625, 0.34, 0.0025), (0.1570, -0.06, 0.0024), (0.1510, -0.36, 0.0026)):
        w = max(w, math.exp(-((z - (z0 + slope * dx)) / width) ** 2))
    return w * env


def _nasolabial_weight(ax, z):
    """Curved nasolabial smile fold framing nostril wings toward mustache corners."""
    if z <= 0.076 or z >= 0.132:
        return 0.0
    fold_x = 0.034 + max(0.0, 0.124 - z) * 0.54
    env = _smoothstep(0.076, 0.094, z) * _smoothstep(0.132, 0.114, z)
    return math.exp(-((ax - fold_x) / 0.0068) ** 2) * env


def _face_tint_color(p):
    """Continuous head_rig-local hand-painted skin color field (linear RGB tuned
    for AgX) shared seamlessly across head, nose, eyelids, ears, lip, and neck."""
    x, y, z = p.x, p.y, p.z
    ax = abs(x)
    front_w = _smoothstep(0.025, -0.055, y)

    # Base warm tanned storybook skin
    col = (0.64, 0.37, 0.24)

    # Seamless rosy nose blush (warm coral-peach fading naturally up nose bridge)
    w_nose = _gauss3(x, y, z, 0.0, -0.162, 0.119, 0.044, 0.042, 0.032)
    w_bridge = 0.34 * _gauss3(x, y, z, 0.0, -0.144, 0.145, 0.024, 0.026, 0.024)
    col = _lerp3(col, (0.74, 0.27, 0.19), min(0.95, w_nose * 0.92 + w_bridge))

    # Subtle sunlit warmth on upper-front nose tip
    w_tip_hi = _gauss3(x, y, z, 0.0, -0.181, 0.125, 0.017, 0.017, 0.013)
    col = (col[0] + 0.030 * w_tip_hi, col[1] + 0.020 * w_tip_hi, col[2] + 0.014 * w_tip_hi)

    # Warm rosy apple cheeks + gentle ear lobe warmth + warm rosy lip tint
    col = _lerp3(col, (0.70, 0.30, 0.21), 0.88 * _gauss3(ax, y, z, 0.072, -0.118, 0.128, 0.048, 0.040, 0.030))
    col = _lerp3(col, (0.70, 0.30, 0.21), 0.38 * _gauss3(ax, y, z, 0.147, -0.005, 0.106, 0.022, 0.024, 0.024))
    col = _lerp3(col, (0.66, 0.28, 0.22), 0.86 * _gauss3(x, y, z, 0.0, -0.136, 0.069, 0.030, 0.022, 0.011))

    # Warm ambient shading (18–26%) in sockets, creases, folds, under-nose & ear bowls
    shade = (
        0.22 * _gauss3(ax, y, z, 0.048, -0.125, 0.162, 0.028, 0.024, 0.019)
        + 0.20 * _gauss3(ax, y, z, 0.048, -0.136, 0.174, 0.023, 0.014, 0.0055)
        + 0.14 * _gauss3(ax, y, z, 0.048, -0.132, 0.182, 0.032, 0.016, 0.0065)
        + 0.16 * _gauss3(ax, y, z, 0.0, -0.130, 0.188, 0.013, 0.018, 0.013)
        + 0.15 * _gauss3(ax, y, z, 0.0, -0.124, 0.199, 0.072, 0.026, 0.0046)
        + 0.10 * _gauss3(ax, y, z, 0.0, -0.121, 0.208, 0.062, 0.024, 0.0044)
        + 0.17 * front_w * _crows_feet_weight(ax, z)
        + 0.22 * front_w * _nasolabial_weight(ax, z)
        + 0.18 * _gauss3(ax, y, z, 0.029, -0.135, 0.112, 0.009, 0.012, 0.010)
        + 0.25 * _gauss3(x, y, z, 0.0, -0.148, 0.100, 0.026, 0.018, 0.012)
        + 0.25 * _gauss3(ax, y, z, 0.149, -0.004, 0.134, 0.015, 0.017, 0.022)
        + 0.21 * _smoothstep(0.066, 0.008, z)
    )
    s = min(0.30, shade)
    return (col[0] * (1.0 - s * 0.78), col[1] * (1.0 - s * 1.06), col[2] * (1.0 - s * 1.18))


def _paint_face_tint(obj, head_rig, color_fn=_face_tint_color):
    """Creates Blender 5.x POINT BYTE_COLOR `FaceTint` attribute evaluated in
    head_rig local space for seamless multi-mesh blush & warm skin shading."""
    mesh = obj.data
    attr = mesh.color_attributes.new(name="FaceTint", type="BYTE_COLOR", domain="POINT")
    mat = _matrix_to_ancestor(obj, head_rig)
    for i, v in enumerate(mesh.vertices):
        r, g, b = color_fn(mat @ v.co)
        attr.data[i].color = (max(0.0, min(1.0, r)), max(0.0, min(1.0, g)), max(0.0, min(1.0, b)), 1.0)
    return obj


def _add_face_mesh(name, bm, col, mats, head_rig, parent=None, location=(0.0, 0.0, 0.0), rotation=(0.0, 0.0, 0.0), scale=(1.0, 1.0, 1.0), smooth=True):
    obj = add_mesh(
        name, bm, col, mats["skin_face"],
        parent=head_rig if parent is None else parent,
        location=location, rotation=rotation, scale=scale, smooth=smooth,
    )
    return _paint_face_tint(obj, head_rig)


def _catmull_rom(points, samples_per_seg=4):
    """Samples a smooth open Catmull-Rom spline passing through all control points."""
    pts = [Vector(p) for p in points]
    n = len(pts)
    if n < 2:
        return pts
    if n == 2:
        steps = max(2, samples_per_seg)
        return [pts[0].lerp(pts[1], i / steps) for i in range(steps + 1)]
    ext = [pts[0] + (pts[0] - pts[1])] + pts + [pts[-1] + (pts[-1] - pts[-2])]
    out = []
    for i in range(1, n):
        p0, p1, p2, p3 = ext[i - 1], ext[i], ext[i + 1], ext[i + 2]
        for s in range(samples_per_seg):
            t = s / samples_per_seg
            t2, t3 = t * t, t * t * t
            out.append(0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3))
    out.append(pts[-1].copy())
    return out


def _append_bm(dst_bm, src_bm):
    """Copies geometry from src_bm into dst_bm and frees src_bm."""
    vert_map = {v: dst_bm.verts.new(v.co) for v in src_bm.verts}
    for f in src_bm.faces:
        try:
            dst_bm.faces.new([vert_map[v] for v in f.verts])
        except ValueError:
            pass
    src_bm.free()


def _make_lock_bm(ctrl_points, r_root, r_mid, r_tip, segments=9, samples_per_seg=4, flatten_y=0.70, peak_t=0.34, cap_rings=2):
    """Creates a smooth organic tapered hair lock along control points."""
    pts = _catmull_rom(ctrl_points, samples_per_seg=samples_per_seg)
    n = len(pts)
    radii = []
    for i in range(n):
        t = i / max(1, n - 1)
        if t <= peak_t:
            u = t / max(peak_t, 1e-4)
            r = r_root + (r_mid - r_root) * math.sin(u * math.pi * 0.5)
        else:
            u = (t - peak_t) / max(1.0 - peak_t, 1e-4)
            r = r_mid * (1.0 - u ** 1.32) + r_tip * (u ** 1.32)
        radii.append(max(r, 0.0010))
    return bm_tube_along_points(pts, radii, segments=segments, cap_ends=True, round_caps=True, cap_rings=cap_rings, flatten_y=flatten_y)


def _build_head_and_neck(col, head_rig, mats):
    """Sculpts the high-res gnome head (56x42) with brow ridge, forehead
    wrinkles, deeper-set eye sockets, smiling radial crow's-feet creases,
    rosy apple cheeks, deep warm nasolabial smile folds, and neck."""
    cz = 0.135
    rx, ry, rz = 0.142, 0.138, 0.140

    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=56, v_segments=42, radius=1.0)
    for v in bm.verts:
        nx, ny, nz = v.co.x, v.co.y, v.co.z
        x, y, z = nx * rx, ny * ry, cz + nz * rz
        ax = abs(x)
        front_w = _smoothstep(0.035, -0.045, y)

        # Narrow temples gently so the leather cap seats cleanly at Z_local = 0.215
        temple_w = _smoothstep(0.168, 0.225, z) * _smoothstep(0.060, 0.128, ax)
        x *= 1.0 - 0.085 * temple_w

        # Fuller lower cheeks & stout jaw beneath cheekbones
        jaw_w = _smoothstep(0.155, 0.085, z) * _smoothstep(0.025, 0.125, z)
        x *= 1.0 + 0.048 * jaw_w
        if y < 0.0:
            y -= 0.007 * jaw_w * _smoothstep(0.115, 0.018, ax)
        if y > 0.045:
            y = 0.045 + (y - 0.045) * 0.94

        if front_w > 0.0:
            # Prominent brow ridge (clears visor ~0.195) + glabella dip
            brow_band = math.exp(-((z - 0.188) / 0.015) ** 2)
            brow_lat = _smoothstep(0.108, 0.056, ax)
            brow_mid_dip = 1.0 - 0.25 * math.exp(-(ax / 0.023) ** 2)
            y -= 0.0148 * front_w * brow_band * brow_lat * brow_mid_dip
            y += 0.0040 * front_w * _gauss2(ax, z, 0.0, 0.188, 0.012, 0.014)

            # Two natural sculpted horizontal forehead creases below visor rim
            f_lat = _smoothstep(0.082, 0.018, ax)
            y += 0.0038 * front_w * f_lat * math.exp(-((z - 0.199) / 0.0040) ** 2)
            y -= 0.0026 * front_w * f_lat * math.exp(-((z - 0.204) / 0.0045) ** 2)
            y += 0.0024 * front_w * _smoothstep(0.070, 0.016, ax) * math.exp(-((z - 0.208) / 0.0038) ** 2)

            # Deeper-set warm eye sockets around (±0.048, 0.162)
            y += 0.0142 * front_w * (_gauss2(x, z, 0.048, 0.162, 0.027, 0.020) + _gauss2(x, z, -0.048, 0.162, 0.027, 0.020))

            # Plump integrated apple cheek mounds + smiling under-eye cushion
            chk_l = _gauss2(x, z, 0.075, 0.118, 0.040, 0.031)
            chk_r = _gauss2(x, z, -0.075, 0.118, 0.040, 0.031)
            y -= 0.0132 * front_w * (chk_l + chk_r)
            x += (0.0058 * chk_l - 0.0058 * chk_r) * front_w
            y -= 0.0048 * front_w * (_gauss2(x, z, 0.049, 0.1435, 0.024, 0.009) + _gauss2(x, z, -0.049, 0.1435, 0.024, 0.009))

            # Sculpted radial smiling crow's-feet creases (zero protruding meshes!)
            cf_w = _crows_feet_weight(ax, z)
            if cf_w > 0.0:
                y += 0.0024 * front_w * cf_w

            # Deeper sculpted nasolabial smile folds + soft cheek overhang ridge
            fold_w = _nasolabial_weight(ax, z)
            if fold_w > 0.0:
                y += 0.0050 * front_w * fold_w
            if 0.078 < z < 0.130:
                ridge_x = 0.046 + max(0.0, 0.124 - z) * 0.54
                ridge_env = _smoothstep(0.078, 0.095, z) * _smoothstep(0.130, 0.112, z)
                y -= 0.0026 * front_w * ridge_env * math.exp(-((ax - ridge_x) / 0.010) ** 2)

        # Gentle chin tuck below Z=0.045 so beard wraps cleanly around jaw
        if z < 0.045:
            tuck = _smoothstep(0.045, -0.005, z)
            x *= 1.0 - 0.16 * tuck
            y *= 1.0 - 0.12 * tuck
        v.co = Vector((x, y, z))

    _add_face_mesh("Head_Main", bm, col, mats, head_rig)

    # Chunky warm neck connecting cleanly into olive shirt collar
    neck_prof = [(0.092, -0.072), (0.095, -0.042), (0.089, -0.005), (0.085, 0.028), (0.092, 0.062)]
    bm_neck = bm_lathe(neck_prof, segments=28, close_bottom=True, close_top=True)
    for v in bm_neck.verts:
        v.co.y += 0.010
        v.co.x *= 1.03
    _add_face_mesh("Head_Neck", bm_neck, col, mats, head_rig)


def _build_nose_and_lip(col, head_rig, mats):
    """Builds the plump sculpted nose with seamless vertex-blended rosy blush,
    organic bridge, nostril wings, dark recessed nostril openings underneath,
    and warm smiling lower lip."""
    # Main plump nose tip centered at (0.0, -0.152, 0.120)
    bm_nose = bm_ellipsoid(0.0385, 0.0350, 0.0275, segments=32, rings=24)
    for v in bm_nose.verts:
        if v.co.z < -0.006:
            v.co.z = -0.006 + (v.co.z + 0.006) * 0.62
        if v.co.y < 0.0:
            v.co.x *= 1.0 + 0.09 * _smoothstep(-0.004, -0.026, v.co.y)
        if v.co.z > 0.007:
            v.co.x *= 1.0 - 0.18 * _smoothstep(0.007, 0.026, v.co.z)
    _add_face_mesh("Nose_Main", bm_nose, col, mats, head_rig, location=(0.0, -0.152, 0.120), rotation=(0.12, 0.0, 0.0))

    # Smooth organic nose bridge tapering gracefully between eyes into tip
    bridge_ctrl = [(0.0, -0.127, 0.175), (0.0, -0.136, 0.156), (0.0, -0.146, 0.136), (0.0, -0.153, 0.122)]
    bridge_pts = _catmull_rom(bridge_ctrl, samples_per_seg=4)
    n_bp = len(bridge_pts)
    bridge_radii = [
        0.0175 - 0.0022 * math.sin((i / max(1, n_bp - 1)) * math.pi) + 0.0105 * ((i / max(1, n_bp - 1)) ** 1.55)
        for i in range(n_bp)
    ]
    bm_bridge = bm_tube_along_points(bridge_pts, bridge_radii, segments=20, cap_ends=True, round_caps=True, cap_rings=3, flatten_y=0.78)
    _add_face_mesh("Nose_Bridge", bm_bridge, col, mats, head_rig)

    # Rounded nostril wings + subtle dark recessed nostril openings underneath
    for side, tag in ((1.0, "L"), (-1.0, "R")):
        bm_wing = bm_ellipsoid(0.0170, 0.0188, 0.0142, segments=22, rings=16)
        _add_face_mesh(
            f"Nose_Nostril_{tag}", bm_wing, col, mats, head_rig,
            location=(side * 0.0255, -0.139, 0.111), rotation=(0.12, side * 0.18, -side * 0.28),
        )
        # Subtle dark recessed nostril opening tucked on the nose underside
        bm_hole = bm_ellipsoid(0.0062, 0.0082, 0.0030, segments=16, rings=10)
        add_mesh(
            f"Nose_NostrilHole_{tag}", bm_hole, col, mats["dark_leather"], parent=head_rig,
            location=(side * 0.0155, -0.144, 0.1030), rotation=(0.14, side * 0.12, -side * 0.34), smooth=True,
        )

    # Rounded septum underside bridging between nostril openings
    bm_septum = bm_ellipsoid(0.0135, 0.0150, 0.0092, segments=18, rings=12)
    _add_face_mesh("Nose_Septum", bm_septum, col, mats, head_rig, location=(0.0, -0.144, 0.102))

    # Warm upper-lip skin cushion tucked snugly behind mustache center parting
    bm_ulip = bm_ellipsoid(0.030, 0.011, 0.0085, segments=24, rings=14)
    for v in bm_ulip.verts:
        nx = v.co.x / 0.030
        v.co.y += 0.0090 * (nx * nx)
        if v.co.y < -0.002 and v.co.z < -0.0015:
            v.co.y += 0.0018 * _smoothstep(-0.0015, -0.0055, v.co.z) * (1.0 - 0.45 * (nx * nx))
    _add_face_mesh("UpperLip_Cushion", bm_ulip, col, mats, head_rig, location=(0.0, -0.134, 0.0785))

    # Warm smiling lower lip tucked cleanly beneath center mustache parting
    bm_lip = bmesh.new()
    bmesh.ops.create_uvsphere(bm_lip, u_segments=28, v_segments=18, radius=1.0)
    for v in bm_lip.verts:
        nx, ny, nz = v.co.x, v.co.y, v.co.z
        taper = 1.0 - 0.50 * (nx * nx)
        x = nx * 0.0285
        y = ny * 0.0108 * (0.72 + 0.28 * taper) + 0.0095 * (nx * nx)
        z_local = nz * 0.0065 * taper
        if nz > 0.0:
            z_local = z_local * 0.85 - 0.0007 * math.exp(-((nx / 0.24) ** 2)) * nz
        v.co = Vector((x, y, z_local + 0.0062 * (nx * nx)))
    _add_face_mesh("LowerLip", bm_lip, col, mats, head_rig, location=(0.0, -0.136, 0.069))


def _build_ears(col, head_rig, mats):
    """Builds chunky stylized ears aligned at (±0.146, -0.005, 0.135) using the
    seamless FaceTint shader for natural warm inner-bowl occlusion."""
    for side, tag in ((1.0, "L"), (-1.0, "R")):
        ear_root = make_empty(
            f"EarRig_{tag}", col, parent=head_rig,
            location=(side * 0.146, -0.005, 0.135), rotation=(0.08, -side * 0.12, -side * 0.34), size=0.028,
        )
        bm_shell = bm_ellipsoid(0.016, 0.027, 0.039, segments=22, rings=16)
        for v in bm_shell.verts:
            if v.co.z < 0.0:
                v.co.y *= 1.0 - 0.24 * _smoothstep(0.0, -0.039, v.co.z)
            if v.co.y < 0.0:
                v.co.x -= side * 0.0045 * _gauss2(v.co.y, v.co.z, -0.0035, 0.002, 0.016, 0.023)
        _add_face_mesh(f"Ear_Shell_{tag}", bm_shell, col, mats, head_rig, parent=ear_root)

        helix_pts = [
            (-side * 0.007, -0.011, 0.029), (side * 0.007, 0.001, 0.036), (side * 0.014, 0.018, 0.027),
            (side * 0.016, 0.023, 0.007), (side * 0.012, 0.018, -0.016), (side * 0.007, 0.004, -0.032),
            (-side * 0.004, -0.009, -0.029),
        ]
        helix_radii = [0.0058, 0.0075, 0.0084, 0.0082, 0.0080, 0.0096, 0.0084]
        helix_samples = _catmull_rom(helix_pts, samples_per_seg=4)
        last_i = len(helix_radii) - 1
        sampled_radii = [
            helix_radii[min(last_i, idx // 4)] * (1.0 - (idx % 4) / 4.0)
            + helix_radii[min(last_i, min(last_i, idx // 4) + 1)] * ((idx % 4) / 4.0)
            for idx in range(len(helix_samples))
        ]
        bm_helix = bm_tube_along_points(helix_samples, sampled_radii, segments=12, cap_ends=True, round_caps=True, cap_rings=2)
        _add_face_mesh(f"Ear_Helix_{tag}", bm_helix, col, mats, head_rig, parent=ear_root)

        bm_bowl = bm_ellipsoid(0.007, 0.0135, 0.0185, segments=16, rings=12)
        _add_face_mesh(f"Ear_Bowl_{tag}", bm_bowl, col, mats, head_rig, parent=ear_root, location=(side * 0.005, -0.001, -0.001))

        anti_pts = [(side * 0.0035, 0.0025, 0.021), (side * 0.010, 0.011, 0.007), (side * 0.009, 0.008, -0.011), (side * 0.0035, -0.002, -0.016)]
        bm_anti = _make_lock_bm(anti_pts, 0.0040, 0.0052, 0.0036, segments=8, samples_per_seg=3, flatten_y=0.9)
        _add_face_mesh(f"Ear_AntiHelix_{tag}", bm_anti, col, mats, head_rig, parent=ear_root)

        bm_tragus = bm_ellipsoid(0.0052, 0.0062, 0.0072, segments=12, rings=8)
        _add_face_mesh(f"Ear_Tragus_{tag}", bm_tragus, col, mats, head_rig, parent=ear_root, location=(side * 0.0045, -0.0135, -0.005))


def _build_eyes_and_brows(col, head_rig, mats):
    """Builds expressive lifelike chestnut-brown eyes with local-Z blink handles,
    limbal ring, dual glossy catchlights, crisp tapered upper lash arch, pink
    inner tear-duct caruncle, sculpted hooded lids + crease fold, smiling lower
    lids, and 10-tuft feathered bushy eyebrows."""
    blink_handles = {}

    for side, tag in ((1.0, "L"), (-1.0, "R")):
        ex, ey, ez = side * 0.048, -0.125, 0.162
        eye_rig = make_empty(f"EyeBlink_{tag}", col, parent=head_rig, location=(ex, ey, ez), size=0.025)
        blink_handles["eye_l" if side > 0 else "eye_r"] = eye_rig

        # Glossy warm sclera, dark limbal ring, dark chestnut-brown iris & deep pupil
        add_mesh(f"Eye_Sclera_{tag}", bm_ellipsoid(0.0185, 0.0168, 0.0175, segments=26, rings=20), col, mats["sclera"], parent=eye_rig, smooth=True)
        add_mesh(
            f"Eye_LimbalRing_{tag}", bm_ellipsoid(0.0112, 0.0052, 0.0112, segments=24, rings=14),
            col, mats["pupil"], parent=eye_rig, location=(-side * 0.0004, -0.0124, -0.0005), smooth=True,
        )
        add_mesh(
            f"Eye_Iris_{tag}", bm_ellipsoid(0.0104, 0.0058, 0.0104, segments=24, rings=14),
            col, mats["iris"], parent=eye_rig, location=(-side * 0.0004, -0.0129, -0.0005), smooth=True,
        )
        add_mesh(
            f"Eye_Pupil_{tag}", bm_ellipsoid(0.0056, 0.0036, 0.0056, segments=20, rings=12),
            col, mats["pupil"], parent=eye_rig, location=(-side * 0.0004, -0.0157, -0.0005), smooth=True,
        )

        # Dual glossy catchlights: primary upper-left + tiny soft lower-right bounce
        add_mesh(
            f"Eye_Catchlight_{tag}", bm_ellipsoid(0.0024, 0.0013, 0.0024, segments=12, rings=8),
            col, mats["sclera"], parent=eye_rig, location=(-0.0036, -0.0181, 0.0035), smooth=True,
        )
        add_mesh(
            f"Eye_CatchlightBounce_{tag}", bm_ellipsoid(0.0011, 0.0009, 0.0011, segments=10, rings=6),
            col, mats["sclera"], parent=eye_rig, location=(0.0038, -0.0180, -0.0034), smooth=True,
        )

        # Crisp dark-brown upper lash arch (fuller toward outer corner) + slim lower lash accent
        lash_pts = [
            (-side * 0.0182, -0.0102, 0.0032), (-side * 0.0080, -0.0165, 0.0084),
            (side * 0.0058, -0.0166, 0.0083), (side * 0.0160, -0.0132, 0.0054), (side * 0.0205, -0.0088, 0.0024),
        ]
        bm_lash = _make_lock_bm(lash_pts, 0.0016, 0.0036, 0.0018, segments=8, samples_per_seg=4, flatten_y=0.68, peak_t=0.58)
        add_mesh(f"Eye_LashLine_{tag}", bm_lash, col, mats["dark_leather"], parent=eye_rig, smooth=True)

        lo_lash_pts = [(-side * 0.0040, -0.0156, -0.0086), (side * 0.0082, -0.0148, -0.0076), (side * 0.0182, -0.0094, -0.0022)]
        bm_lo_lash = _make_lock_bm(lo_lash_pts, 0.0009, 0.0016, 0.0011, segments=6, samples_per_seg=3, flatten_y=0.65, peak_t=0.55)
        add_mesh(f"Eye_LowerLash_{tag}", bm_lo_lash, col, mats["dark_leather"], parent=eye_rig, smooth=True)

        # Subtle pink inner tear-duct caruncle tucked cleanly at inner eye corner
        add_mesh(
            f"Eye_Caruncle_{tag}", bm_ellipsoid(0.0036, 0.0032, 0.0026, segments=12, rings=8),
            col, mats["skin_rosy"], parent=head_rig, location=(ex - side * 0.0168, ey - 0.0095, ez - 0.0018), smooth=True,
        )

        # Sculpted hooded upper eyelid + upper eyelid crease fold (FaceTint)
        up_lid_pts = [
            (ex - side * 0.0215, ey - 0.0052, ez + 0.0024), (ex - side * 0.0090, ey - 0.0142, ez + 0.0118),
            (ex + side * 0.0048, ey - 0.0146, ez + 0.0122), (ex + side * 0.0158, ey - 0.0112, ez + 0.0090),
            (ex + side * 0.0225, ey - 0.0032, ez + 0.0014),
        ]
        bm_up_lid = _make_lock_bm(up_lid_pts, 0.0044, 0.0068, 0.0044, segments=10, samples_per_seg=4, flatten_y=0.78, peak_t=0.50)
        fold_pts = [
            (ex - side * 0.0195, ey - 0.0068, ez + 0.0085), (ex - side * 0.0065, ey - 0.0138, ez + 0.0164),
            (ex + side * 0.0085, ey - 0.0134, ez + 0.0160), (ex + side * 0.0210, ey - 0.0060, ez + 0.0082),
        ]
        _append_bm(bm_up_lid, _make_lock_bm(fold_pts, 0.0032, 0.0054, 0.0034, segments=8, samples_per_seg=4, flatten_y=0.72, peak_t=0.52))
        _add_face_mesh(f"Eye_UpperLid_{tag}", bm_up_lid, col, mats, head_rig)

        # Fuller smiling lower eyelid cushion pushing up warmly from rosy cheeks
        lo_lid_pts = [
            (ex - side * 0.0205, ey - 0.0055, ez - 0.0032), (ex - side * 0.0085, ey - 0.0140, ez - 0.0108),
            (ex + side * 0.0055, ey - 0.0140, ez - 0.0106), (ex + side * 0.0168, ey - 0.0098, ez - 0.0072),
            (ex + side * 0.0218, ey - 0.0026, ez - 0.0018),
        ]
        bm_lo_lid = _make_lock_bm(lo_lid_pts, 0.0044, 0.0070, 0.0042, segments=10, samples_per_seg=4, flatten_y=0.78, peak_t=0.50)
        _add_face_mesh(f"Eye_LowerLid_{tag}", bm_lo_lid, col, mats, head_rig)

        # Richly sculpted feathered bushy white eyebrows (10 slim layered tufts per brow)
        bm_brow = bmesh.new()
        brow_specs = [
            ((0.017, 0.038, 0.061, 0.080), (0.181, 0.190, 0.189, 0.179), (-0.136, -0.135, -0.126, -0.114), 0.0058, 0.0092, 0.0022),
            ((0.020, 0.042, 0.065, 0.084), (0.186, 0.193, 0.190, 0.179), (-0.135, -0.134, -0.124, -0.111), 0.0050, 0.0076, 0.0019),
            ((0.016, 0.033, 0.052, 0.070), (0.178, 0.186, 0.186, 0.180), (-0.135, -0.136, -0.129, -0.119), 0.0048, 0.0070, 0.0018),
            ((0.013, 0.022, 0.032), (0.177, 0.186, 0.192), (-0.134, -0.137, -0.135), 0.0038, 0.0056, 0.0016),
            ((0.018, 0.030, 0.042), (0.182, 0.191, 0.194), (-0.135, -0.137, -0.132), 0.0036, 0.0054, 0.0016),
            ((0.025, 0.041, 0.057), (0.189, 0.195, 0.193), (-0.134, -0.132, -0.125), 0.0036, 0.0054, 0.0015),
            ((0.038, 0.055, 0.073), (0.191, 0.192, 0.184), (-0.134, -0.128, -0.118), 0.0038, 0.0058, 0.0015),
            ((0.026, 0.046, 0.066), (0.183, 0.189, 0.185), (-0.138, -0.137, -0.126), 0.0036, 0.0056, 0.0015),
            ((0.050, 0.068, 0.086), (0.189, 0.185, 0.176), (-0.130, -0.123, -0.109), 0.0036, 0.0054, 0.0014),
            ((0.056, 0.074, 0.089), (0.185, 0.180, 0.172), (-0.128, -0.119, -0.106), 0.0032, 0.0046, 0.0013),
        ]
        for xs, zs, ys, rr, rm, rt in brow_specs:
            pts = [(side * px, py, pz) for px, py, pz in zip(xs, ys, zs)]
            _append_bm(bm_brow, _make_lock_bm(pts, rr, rm, rt, segments=8, samples_per_seg=4, flatten_y=0.62, peak_t=0.34))
        add_mesh(f"Eyebrow_{tag}", bm_brow, col, mats["beard"], parent=head_rig, smooth=True)

    return blink_handles


def _build_hair_tufts(col, head_rig, mats):
    """Builds soft fluffy white hair tufts peeking beneath the cap rim
    (~Z_local = 0.215) above/behind both ears and a layered wavy nape curtain."""
    for side, tag in ((1.0, "L"), (-1.0, "R")):
        bm_side = bmesh.new()
        side_locks = [
            ([(0.094, -0.090, 0.210), (0.120, -0.064, 0.202), (0.138, -0.026, 0.188), (0.146, 0.010, 0.172)], 0.011, 0.015, 0.0030),
            ([(0.104, -0.078, 0.200), (0.130, -0.050, 0.191), (0.144, -0.016, 0.174), (0.151, 0.020, 0.153)], 0.010, 0.014, 0.0028),
            ([(0.114, -0.062, 0.186), (0.135, -0.038, 0.177), (0.146, -0.010, 0.160)], 0.009, 0.012, 0.0025),
            ([(0.120, -0.060, 0.174), (0.133, -0.048, 0.146), (0.138, -0.040, 0.116), (0.135, -0.038, 0.088)], 0.010, 0.013, 0.0032),
            ([(0.123, 0.024, 0.206), (0.143, 0.038, 0.174), (0.156, 0.046, 0.136), (0.163, 0.054, 0.102)], 0.012, 0.017, 0.0032),
            ([(0.112, 0.048, 0.208), (0.132, 0.066, 0.172), (0.146, 0.076, 0.132), (0.152, 0.080, 0.092)], 0.013, 0.018, 0.0032),
            ([(0.128, 0.018, 0.170), (0.147, 0.032, 0.140), (0.158, 0.042, 0.108), (0.156, 0.054, 0.085)], 0.010, 0.014, 0.0028),
            ([(0.119, 0.042, 0.148), (0.136, 0.058, 0.116), (0.142, 0.060, 0.082), (0.132, 0.046, 0.054)], 0.010, 0.014, 0.0028),
        ]
        for pts, rr, rm, rt in side_locks:
            spts = [(side * p[0], p[1], p[2]) for p in pts]
            _append_bm(bm_side, _make_lock_bm(spts, rr, rm, rt, segments=9, samples_per_seg=4, flatten_y=0.72, peak_t=0.32))
        add_mesh(f"Hair_SideTufts_{tag}", bm_side, col, mats["beard"], parent=head_rig, smooth=True)

    bm_nape = bmesh.new()
    bm_nape_core = bm_ellipsoid(0.130, 0.082, 0.094, segments=26, rings=18)
    for v in bm_nape_core.verts:
        v.co.y += 0.064
        v.co.z += 0.136
        if v.co.y < 0.016:
            v.co.y = 0.016 + (v.co.y - 0.016) * 0.4
        if v.co.z > 0.216:
            v.co.z = 0.216
    _append_bm(bm_nape, bm_nape_core)

    n_nape = 15
    for i in range(n_nape):
        u = (i / (n_nape - 1)) * 2.0 - 1.0
        ang = u * 1.12
        bx, by = math.sin(ang), math.cos(ang)
        len_drop = 0.140 + 0.022 * math.cos(u * math.pi * 0.9) + 0.010 * math.sin(i * 2.3)
        swirl = 0.016 * math.sin(i * 1.7 + 0.6)
        r_top, r_mid = 0.125, 0.141 + 0.007 * math.cos(i * 1.9)
        r_bot = 0.133 + 0.010 * (1.0 - abs(u))
        pts = [
            (bx * r_top, 0.008 + by * r_top, 0.212),
            ((bx + swirl * 0.2) * r_mid, 0.008 + by * r_mid, 0.164),
            ((bx + swirl * 0.8) * (r_mid + 0.004), 0.008 + by * (r_mid + 0.004), 0.114),
            ((bx - swirl * 0.4) * r_bot, 0.008 + by * r_bot, 0.212 - len_drop),
        ]
        _append_bm(bm_nape, _make_lock_bm(pts, 0.015, 0.021 + 0.003 * math.cos(i * 2.1), 0.0032, segments=9, samples_per_seg=4, flatten_y=0.72, peak_t=0.30))
    add_mesh("Hair_Nape", bm_nape, col, mats["beard"], parent=head_rig, smooth=True)


def _build_beard(col, head_rig, mats):
    """Builds a lush, 100%-layered sculpted gnome beard with recessed opaque
    inner backing (zero smooth play-doh wall under mustache!), a fine upper-cheek
    & sub-mustache flowing hair tier, and 3 rich overlapping lower tiers
    rounding gracefully at Z_local = -0.088."""
    # 1. Recessed opaque inner backing (shifted +0.009 m inward in +Y so ONLY
    #    sculpted hair strands are visible from front/3/4 close-up views)
    bm_core = bmesh.new()
    bmesh.ops.create_uvsphere(bm_core, u_segments=36, v_segments=26, radius=1.0)
    for v in bm_core.verts:
        nx, ny, nz = v.co.x, v.co.y, v.co.z
        t_z = (nz + 1.0) * 0.5
        z = -0.074 + t_z * 0.184
        width_profile = math.sin(min(1.0, t_z * 1.12) * math.pi * 0.5) ** 0.56
        depth_profile = math.sin(min(1.0, t_z * 1.18) * math.pi * 0.5) ** 0.62
        jaw_fill = 0.012 * math.exp(-((t_z - 0.34) / 0.24) ** 2)
        upper_hug = 1.0 - 0.11 * _smoothstep(0.65, 1.0, t_z)
        x = nx * (0.138 * width_profile + 0.012 + jaw_fill) * upper_hug
        y = -0.035 + ny * (0.098 * depth_profile + 0.012)

        if ny < 0.0:
            y -= 0.012 * (1.0 - abs(nx)) * _smoothstep(0.0, 0.45, t_z)
            if z > 0.032:
                y += 0.016 * _smoothstep(0.032, 0.085, z)
            if z > 0.044:
                lip_tuck = _gauss2(x, z, 0.0, 0.072, 0.060, 0.038)
                y = y * (1.0 - lip_tuck) + max(y, -0.106) * lip_tuck
            if z > 0.054 and abs(x) > 0.040:
                y += 0.014 * _smoothstep(0.054, 0.095, z)
        if ny > 0.0:
            y = min(y, 0.046)
        if z > 0.054 and ny < -0.15:
            z -= 0.036 * _gauss2(x, 0.0, 0.0, 0.0, 0.054, 1.0)
        v.co = Vector((x, y, z))
    add_mesh("Beard_Core", bm_core, col, mats["beard"], parent=head_rig, smooth=True)

    # 2. Dense multi-tier layered locks (94 sculpted strands covering 100% of beard)
    bm_locks = bmesh.new()

    def _add_lock(x0, y0, z0, xe, ye, ze, bulge_out, wave_x, rr, rm, rt, flat_y=0.66, peak_t=0.40, segs=8):
        z_span = z0 - ze
        sgn = math.copysign(1.0, x0) if abs(x0) > 0.020 else 0.0
        p0 = (x0, y0, z0)
        p1 = (
            x0 + (xe - x0) * 0.26 + wave_x * 0.55 + sgn * bulge_out * 0.55,
            y0 * 0.55 + ye * 0.45 - 0.008 - 0.004 * (1.0 - min(1.0, abs(x0) / 0.150)),
            z0 - z_span * 0.32,
        )
        p2 = (x0 + (xe - x0) * 0.68 - wave_x * 0.42 + sgn * bulge_out * 0.38, (y0 + ye) * 0.5 - 0.010, z0 - z_span * 0.68)
        p3 = (xe, ye, ze)
        _append_bm(bm_locks, _make_lock_bm([p0, p1, p2, p3], rr, rm, rt, segments=segs, samples_per_seg=4, flatten_y=flat_y, peak_t=peak_t, cap_rings=2))

    # Tier U: Fine Upper-Cheek & Sub-Mustache Layer (24 overlapping curved strands
    # emerging directly from beneath the lower lip, mustache, and cheek edges!)
    n_upper = 24
    for i in range(n_upper):
        u = (i / (n_upper - 1)) * 2.0 - 1.0
        au = abs(u)
        x0 = u * 0.126
        lip_clear = _smoothstep(0.14, 0.34, au)
        z0 = 0.062 + 0.014 * lip_clear + 0.036 * (au ** 1.55)
        y0 = -0.128 + 0.044 * (au ** 1.85)
        xe = u * 0.124 + 0.005 * math.sin(i * 2.3) + (0.004 * math.copysign(1.0, u) if au > 0.35 else 0.0)
        ye = -0.130 + 0.046 * (au ** 1.75)
        ze = -0.014 + 0.042 * (au ** 1.65) + 0.005 * math.sin(i * 3.1 + 0.5)
        wave = 0.0046 * math.sin(i * 2.7 + 0.4)
        rm = 0.0086 + 0.0014 * math.cos(i * 2.1) + 0.0010 * (1.0 - au)
        _add_lock(x0, y0, z0, xe, ye, ze, 0.006 * (0.25 + 0.75 * au), wave, 0.0046, rm, 0.0022, flat_y=0.60, peak_t=0.36, segs=7)

    # Delicate upper-cheek feather fringe tucking cheekbones organically into beard (6 strands)
    for side in (1.0, -1.0):
        for j, (fx0, fy0, fz0, fxe, fye, fze) in enumerate((
            (0.084, -0.114, 0.090, 0.104, -0.112, 0.034),
            (0.106, -0.096, 0.102, 0.128, -0.088, 0.040),
            (0.122, -0.074, 0.116, 0.144, -0.056, 0.048),
        )):
            _add_lock(side * fx0, fy0, fz0, side * fxe, fye, fze, 0.007, side * 0.0035 * math.sin(j * 2.1), 0.0038, 0.0076, 0.0020, flat_y=0.58, peak_t=0.38, segs=7)

    # Tier A: Lush Outer Side & Lower-Jaw Fluff (20 locks, 10 per side)
    for side in (1.0, -1.0):
        for i in range(10):
            t = i / 9.0
            x0, y0, z0 = side * (0.136 - 0.032 * t), -0.020 - 0.074 * t, 0.110 - 0.030 * t
            xe, ye, ze = side * (0.160 - 0.050 * t), -0.008 - 0.076 * t, 0.014 - 0.066 * t + 0.005 * math.sin(i * 2.1)
            _add_lock(x0, y0, z0, xe, ye, ze, 0.014 * (1.0 - 0.35 * t), side * (0.0055 * math.sin(i * 2.4 + 0.4)), 0.0068, 0.0152 + 0.0018 * math.cos(i * 1.9), 0.0032, flat_y=0.72, peak_t=0.42)

    # Tier B: Full Soft Mid Curtain (22 plush overlapping locks)
    for i in range(22):
        u = (i / 21.0) * 2.0 - 1.0
        au = abs(u)
        uv_drop = 1.0 - (au ** 1.85)
        x0, y0, z0 = u * 0.122, -0.116 + 0.030 * (au ** 1.8), 0.066 + 0.026 * (au ** 1.3)
        xe, ye, ze = u * 0.106 + 0.006 * uv_drop, -0.122 + 0.034 * (au ** 1.7), -0.026 - 0.058 * uv_drop + 0.0045 * math.sin(i * 2.5)
        rm = 0.0144 + 0.0020 * math.cos(i * 1.8) + 0.0018 * uv_drop
        _add_lock(x0, y0, z0, xe, ye, ze, 0.009 * (0.40 + 0.60 * au), 0.0058 * math.sin(i * 2.2 + 0.5), 0.0062, rm, 0.0032, flat_y=0.66, peak_t=0.44)

    # Tier C: Soft Feathered Front S-Wave Layer (22 plush locks rounding at Z = -0.088)
    for i in range(22):
        u = (i / 21.0) * 2.0 - 1.0
        au = abs(u)
        uv_drop = 1.0 - (au ** 1.78)
        x0, y0, z0 = u * 0.102, -0.124 + 0.022 * (au ** 1.6), 0.060 + 0.020 * (au ** 1.25)
        right_curl = 0.010 * math.exp(-((u - 0.02) / 0.30) ** 2)
        xe, ye = u * 0.086 + right_curl + 0.0035 * math.sin(i * 1.9), -0.133 + 0.026 * (au ** 1.6)
        ze = max(-0.088, -0.022 - 0.066 * uv_drop + 0.0052 * math.sin(i * 2.9 + 0.6) + 0.0024 * math.cos(i * 4.7))
        rm = 0.0120 + 0.0018 * math.cos(i * 2.1) + 0.0016 * uv_drop
        _add_lock(x0, y0, z0, xe, ye, ze, 0.006 * (0.35 + 0.65 * au), 0.0052 * math.sin(i * 2.5 + 1.1), 0.0048, rm, 0.0028, flat_y=0.64, peak_t=0.44)

    add_mesh("Beard_Locks", bm_locks, col, mats["beard"], parent=head_rig, smooth=True)


def _build_mustache(col, head_rig, mats):
    """Builds the richly feathered sweeping handlebar mustache (10 slim tapered
    locks per side with wispy upturned curling tips) lifted cleanly under the
    nose with a clear center parting exposing the smiling lower lip."""
    for side, tag in ((1.0, "L"), (-1.0, "R")):
        bm_m = bmesh.new()
        specs = [
            ([(0.005, -0.148, 0.091), (0.034, -0.158, 0.081), (0.070, -0.150, 0.069), (0.104, -0.128, 0.072), (0.125, -0.112, 0.090)], 0.0092, 0.0138, 0.0018, 0.70, 0.28),
            ([(0.005, -0.146, 0.095), (0.032, -0.155, 0.088), (0.066, -0.147, 0.078), (0.098, -0.126, 0.079), (0.119, -0.110, 0.095)], 0.0076, 0.0110, 0.0016, 0.66, 0.34),
            ([(0.012, -0.145, 0.087), (0.042, -0.153, 0.075), (0.076, -0.145, 0.066), (0.102, -0.126, 0.068), (0.118, -0.112, 0.079)], 0.0070, 0.0106, 0.0016, 0.70, 0.36),
            ([(0.012, -0.154, 0.091), (0.042, -0.162, 0.080), (0.075, -0.152, 0.071), (0.105, -0.131, 0.075), (0.124, -0.114, 0.091)], 0.0056, 0.0086, 0.0014, 0.58, 0.36),
            ([(0.008, -0.152, 0.095), (0.036, -0.160, 0.086), (0.068, -0.151, 0.076), (0.099, -0.130, 0.079), (0.121, -0.112, 0.096)], 0.0048, 0.0072, 0.0013, 0.56, 0.34),
            ([(0.022, -0.152, 0.084), (0.052, -0.156, 0.073), (0.084, -0.144, 0.067), (0.110, -0.124, 0.073), (0.127, -0.110, 0.086)], 0.0050, 0.0078, 0.0014, 0.60, 0.38),
            ([(0.003, -0.148, 0.093), (0.020, -0.157, 0.086), (0.042, -0.159, 0.077)], 0.0064, 0.0086, 0.0018, 0.68, 0.38),
            ([(0.066, -0.146, 0.070), (0.094, -0.133, 0.065), (0.115, -0.119, 0.069), (0.128, -0.109, 0.079)], 0.0054, 0.0072, 0.0013, 0.62, 0.30),
            ([(0.082, -0.141, 0.075), (0.105, -0.126, 0.078), (0.121, -0.113, 0.089), (0.127, -0.108, 0.100)], 0.0044, 0.0058, 0.0012, 0.58, 0.32),
            ([(0.056, -0.135, 0.079), (0.086, -0.124, 0.074), (0.114, -0.098, 0.075), (0.130, -0.078, 0.080)], 0.0084, 0.0114, 0.0024, 0.78, 0.36),
        ]
        for pts, rr, rm, rt, flat_y, pk in specs:
            spts = [(side * p[0], p[1], p[2]) for p in pts]
            _append_bm(bm_m, _make_lock_bm(spts, rr, rm, rt, segments=9, samples_per_seg=4, flatten_y=flat_y, peak_t=pk))
        add_mesh(f"Mustache_{tag}", bm_m, col, mats["beard"], parent=head_rig, smooth=True)

    # Small pinched center philtrum bridge high under septum (preserves clear parting!)
    add_mesh("Mustache_CenterBridge", bm_ellipsoid(0.0098, 0.0092, 0.0064, segments=16, rings=12), col, mats["beard"], parent=head_rig, location=(0.0, -0.146, 0.094), smooth=True)


def build(col, anchors, mats) -> dict:
    """Builds the sculpted gnome head, hand-painted warm face, ears, blinking
    eyes, feathered brows, hair tufts, 100%-layered U/V beard, and feathered
    handlebar mustache parented to anchors["head_rig"].

    Returns {"eye_l": EyeBlink_L, "eye_r": EyeBlink_R} where scaling local Z
    cleanly blinks each eye.
    """
    head_rig = anchors["head_rig"]

    _build_head_and_neck(col, head_rig, mats)
    _build_nose_and_lip(col, head_rig, mats)
    _build_ears(col, head_rig, mats)
    blink_handles = _build_eyes_and_brows(col, head_rig, mats)
    _build_hair_tufts(col, head_rig, mats)
    _build_beard(col, head_rig, mats)
    _build_mustache(col, head_rig, mats)

    return blink_handles
