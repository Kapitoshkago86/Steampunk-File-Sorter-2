"""Builds both arms of the Steampunk Gnome (H = 1.15 m master proportions):
- Right arm (viewer's LEFT, parented to anchors["arm_r_piv"]):
  smoothly sloping rolled olive-green shirt sleeve with double cloth cuff,
  muscular tanned forearm tapered behind the wrench, and tight anatomical
  5-fingered gripping fist aligned to the 0.052-wide brass wrench shaft (rot Y = -0.09).
- Left arm (viewer's RIGHT, parented to anchors["arm_l_piv"]):
  high-angled rolled olive sleeve forming the crisp triangular daylight gap,
  bare elbow peek, bold steampunk clockwork bracer/gauntlet (dark leather liner,
  buckled straps, beveled brass armor shell, rivets, coplanar meshing spoked gears
  on normal-aligned pivot empties, crisp ivory pressure gauge, curved copper steam
  pipe underneath, amber indicator jewel), and proud beveled brass dorsal hand guard
  with matching curved knuckle rim over a neatly parallel dark-leather gloved hand
  resting firmly on the left hip.
"""

import math
import bmesh
from mathutils import Matrix, Vector

from .common import (
    add_mesh,
    bm_box,
    bm_cylinder,
    bm_ellipsoid,
    bm_gear,
    bm_lathe,
    bm_sphere,
    bm_torus,
    bm_tube_along_points,
    make_empty,
)


def _catmull_rom(points, samples_per_seg=6):
    """Interpolates a smooth Catmull-Rom spline through 3D control points."""
    pts = [Vector(p) for p in points]
    if len(pts) < 2:
        return pts
    padded = [pts[0] + (pts[0] - pts[1])] + pts + [pts[-1] + (pts[-1] - pts[-2])]
    out = []
    for i in range(1, len(padded) - 2):
        p0, p1, p2, p3 = padded[i - 1], padded[i], padded[i + 1], padded[i + 2]
        for s in range(samples_per_seg):
            t = s / samples_per_seg
            t2, t3 = t * t, t * t * t
            q = 0.5 * (
                (2.0 * p1)
                + (-p0 + p2) * t
                + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
            )
            out.append(q)
    out.append(pts[-1])
    return out


def _interp_radii(key_radii, total_samples):
    """Smoothly interpolates a sequence of radii to match a sampled curve length."""
    if total_samples <= 1:
        return [key_radii[0]]
    n = len(key_radii) - 1
    out = []
    for i in range(total_samples):
        u = (i / (total_samples - 1)) * n
        idx = min(int(u), n - 1)
        f = u - idx
        sf = f * f * (3.0 - 2.0 * f)
        out.append(key_radii[idx] * (1.0 - sf) + key_radii[idx + 1] * sf)
    return out


def _basis_euler(x_axis, y_axis, z_axis):
    """Right-handed XYZ Euler rotation from three orthonormal basis vectors."""
    mat = Matrix((Vector(x_axis).normalized(), Vector(y_axis).normalized(), Vector(z_axis).normalized())).transposed()
    return mat.to_euler("XYZ")


def _transform_bm(bm, matrix):
    bmesh.ops.transform(bm, matrix=matrix, verts=bm.verts)
    return bm


def _append_bm(dst, src):
    """Copies geometry from src bmesh into dst bmesh and frees src."""
    src.verts.ensure_lookup_table()
    src.faces.ensure_lookup_table()
    vmap = [dst.verts.new(v.co) for v in src.verts]
    for f in src.faces:
        try:
            dst.faces.new([vmap[v.index] for v in f.verts])
        except ValueError:
            pass
    src.free()
    return dst


def _add_domed_rivet(dst, pos, normal, radius=0.0032, height=0.0023, segments=10):
    """Appends a domed rivet seated flush at `pos` pointing along `normal`."""
    n = Vector(normal).normalized()
    rot = Vector((0.0, 0.0, 1.0)).rotation_difference(n).to_matrix().to_4x4()
    bm_r = bm_sphere(radius, segments=segments, rings=6, scale=(1.0, 1.0, height / max(radius, 1e-4)))
    to_del = [v for v in bm_r.verts if v.co.z < -radius * 0.15]
    if to_del:
        bmesh.ops.delete(bm_r, geom=to_del, context="VERTS")
    _transform_bm(bm_r, Matrix.Translation(Vector(pos)) @ rot)
    _append_bm(dst, bm_r)


def _bm_sleeve_with_creases(ctrl_pts, ctrl_radii, segments=24, crease_amp=0.0042, crease_freq=2.8):
    """Creates an organic rolled shirt sleeve tube with soft woven fabric folds."""
    pts = _catmull_rom(ctrl_pts, samples_per_seg=6)
    radii = _interp_radii(ctrl_radii, len(pts))
    n = len(pts)

    tangents = []
    for i in range(n):
        t = (pts[1] - pts[0]) if i == 0 else (pts[-1] - pts[-2]) if i == n - 1 else (pts[i + 1] - pts[i - 1])
        tangents.append(t.normalized() if t.length > 1e-6 else Vector((0.0, 0.0, 1.0)))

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
    for i in range(n):
        s_frac = i / max(n - 1, 1)
        env = math.sin(s_frac * math.pi)
        fold_wave = math.sin(s_frac * math.tau * crease_freq) * crease_amp * env
        ni, bi = frames[i]
        ring = []
        for s in range(segments):
            ang = (s / segments) * math.tau
            wrinkle = 0.0024 * env * math.cos(ang * 3.0 + s_frac * 4.5)
            r = max(radii[i] + fold_wave + wrinkle, 0.008)
            ring.append(bm.verts.new(pts[i] + ni * (r * math.cos(ang)) + bi * (r * math.sin(ang) * 0.96)))
        rings.append(ring)

    for i in range(len(rings) - 1):
        r0, r1 = rings[i], rings[i + 1]
        for s in range(segments):
            ns = (s + 1) % segments
            bm.faces.new((r0[s], r0[ns], r1[ns], r1[s]))
    bm.faces.new(list(reversed(rings[0])))
    bm.faces.new(rings[-1])
    return bm


def _add_rolled_cuff_ring(bm_target, center, axis, radius, tube_r=0.015, major_seg=26, minor_seg=12):
    """Appends a chunky folded cloth cuff torus oriented around `axis`."""
    ax = Vector(axis).normalized()
    rot = Vector((0.0, 0.0, 1.0)).rotation_difference(ax).to_matrix().to_4x4()
    bm_c = bm_torus(radius, tube_r, major_seg=major_seg, minor_seg=minor_seg)
    for v in bm_c.verts:
        ang = math.atan2(v.co.y, v.co.x)
        v.co.z += 0.0026 * math.sin(ang * 4.0)
        sr = 1.0 + 0.032 * math.cos(ang * 3.0 + 0.5)
        v.co.x *= sr
        v.co.y *= sr
    _transform_bm(bm_c, Matrix.Translation(Vector(center)) @ rot)
    _append_bm(bm_target, bm_c)


def _build_curved_arc_shell(
    r_inner_bot, r_inner_top, thickness, z_bot, z_top, ang_start, ang_end,
    arc_seg=24, z_seg=6, bevel=0.0016,
):
    """Solid curved tapered armor arc centered along local Z (0=+X T_side, pi/2=+Y N_face)."""
    bm = bmesh.new()
    outer_grid, inner_grid = [], []
    for iz in range(z_seg + 1):
        fz = iz / z_seg
        z = z_bot + (z_top - z_bot) * fz
        r_in = r_inner_bot + (r_inner_top - r_inner_bot) * fz
        r_out = r_in + thickness
        row_out, row_in = [], []
        for ia in range(arc_seg + 1):
            a = ang_start + (ang_end - ang_start) * (ia / arc_seg)
            ca, sa = math.cos(a), math.sin(a)
            row_in.append(bm.verts.new((r_in * ca, r_in * sa, z)))
            row_out.append(bm.verts.new((r_out * ca, r_out * sa, z)))
        inner_grid.append(row_in)
        outer_grid.append(row_out)

    for iz in range(z_seg):
        for ia in range(arc_seg):
            bm.faces.new((outer_grid[iz][ia], outer_grid[iz][ia + 1], outer_grid[iz + 1][ia + 1], outer_grid[iz + 1][ia]))
            bm.faces.new((inner_grid[iz][ia], inner_grid[iz + 1][ia], inner_grid[iz + 1][ia + 1], inner_grid[iz][ia + 1]))
    for ia in range(arc_seg):
        bm.faces.new((inner_grid[0][ia], inner_grid[0][ia + 1], outer_grid[0][ia + 1], outer_grid[0][ia]))
        bm.faces.new((inner_grid[z_seg][ia], outer_grid[z_seg][ia], outer_grid[z_seg][ia + 1], inner_grid[z_seg][ia + 1]))
    for iz in range(z_seg):
        bm.faces.new((inner_grid[iz][0], outer_grid[iz][0], outer_grid[iz + 1][0], inner_grid[iz + 1][0]))
        bm.faces.new((inner_grid[iz][arc_seg], inner_grid[iz + 1][arc_seg], outer_grid[iz + 1][arc_seg], outer_grid[iz][arc_seg]))

    if bevel > 0.0:
        sharp = [e for e in bm.edges if e.calc_face_angle(0.0) > 0.65]
        if sharp:
            bmesh.ops.bevel(bm, geom=sharp, offset=bevel, segments=2, affect="EDGES", clamp_overlap=True)
    return bm


def _add_buckle_on_frame(bm_brass, bm_dark, frame_mat, r_surf, z_pos, ang, width=0.025, height=0.017, depth=0.007):
    """Places a chunky rectangular brass buckle frame, tongue pin, and leather keeper loop."""
    ca, sa = math.cos(ang), math.sin(ang)
    radial = Vector((ca, sa, 0.0))
    tangent = Vector((-sa, ca, 0.0))
    up = Vector((0.0, 0.0, 1.0))
    local_rot = Matrix((tangent, radial, up)).transposed().to_4x4()
    # Seat deeply into the curved strap so even outer buckle corners and keeper have zero gap
    base = frame_mat @ Matrix.Translation(radial * (r_surf + depth * 0.25) + Vector((0.0, 0.0, z_pos))) @ local_rot

    bar_t = 0.0040
    for sz in (-height * 0.5, height * 0.5):
        b = bm_box(width, depth, bar_t, bevel=0.0009, bevel_segments=1)
        _transform_bm(b, base @ Matrix.Translation((0.0, 0.0, sz)))
        _append_bm(bm_brass, b)
    for sx in (-width * 0.5, width * 0.5):
        b = bm_box(bar_t, depth, height + bar_t, bevel=0.0009, bevel_segments=1)
        _transform_bm(b, base @ Matrix.Translation((sx, 0.0, 0.0)))
        _append_bm(bm_brass, b)
    pin = bm_box(width * 0.62, depth * 0.45, 0.0032, bevel=0.0007, bevel_segments=1)
    _transform_bm(pin, base @ Matrix.Translation((width * 0.10, depth * 0.25, 0.0)))
    _append_bm(bm_brass, pin)
    keeper = bm_box(0.0070, depth * 1.35, height + 0.0055, bevel=0.0014, bevel_segments=1)
    _transform_bm(keeper, base @ Matrix.Translation((-width * 0.72, -0.0022, 0.0)))
    _append_bm(bm_dark, keeper)


def _build_right_arm(col, parent, mats):
    """Builds the gnome's right arm (viewer's LEFT) holding the 0.052-wide brass wrench."""
    # 1. Smoothly sloping rolled olive shirt sleeve tucked cleanly into shoulder with rounded deltoid cap
    sleeve_pts = [
        (0.040, 0.008, -0.012),
        (0.002, 0.004, -0.014),
        (-0.048, -0.006, -0.058),
        (-0.090, -0.018, -0.108),
    ]
    sleeve_radii = [0.046, 0.064, 0.062, 0.054]
    bm_sleeve = _bm_sleeve_with_creases(sleeve_pts, sleeve_radii, segments=24, crease_amp=0.0042, crease_freq=2.8)
    bm_deltoid_r = bm_ellipsoid(0.064, 0.064, 0.056, segments=20, rings=14)
    _transform_bm(bm_deltoid_r, Matrix.Translation((0.012, 0.004, -0.010)))
    _append_bm(bm_sleeve, bm_deltoid_r)

    cuff_axis = Vector((-0.090, -0.018, -0.108)) - Vector((-0.062, -0.009, -0.072))
    _add_rolled_cuff_ring(bm_sleeve, (-0.092, -0.019, -0.111), cuff_axis, radius=0.051, tube_r=0.0140)
    _add_rolled_cuff_ring(bm_sleeve, (-0.078, -0.014, -0.094), cuff_axis, radius=0.056, tube_r=0.0122)
    add_mesh("Arm_R_Sleeve", bm_sleeve, col, mats["shirt_olive"], parent=parent, smooth=True)

    # 2. Bare muscular tanned forearm: elbow (-0.095, -0.020, -0.115) -> wrist (-0.155, -0.075, -0.090)
    fore_pts = _catmull_rom(
        [
            (-0.076, -0.013, -0.092),
            (-0.095, -0.020, -0.115),
            (-0.118, -0.039, -0.109),
            (-0.140, -0.058, -0.099),
            (-0.155, -0.073, -0.090),
        ],
        samples_per_seg=6,
    )
    # Taper wrist cleanly behind wrench back (+Y) so forearm never pokes through shaft front
    fore_radii = _interp_radii([0.040, 0.045, 0.044, 0.034, 0.023], len(fore_pts))
    bm_fore = bm_tube_along_points(fore_pts, fore_radii, segments=20, cap_ends=True, round_caps=True, cap_rings=3)

    bm_elb = bm_ellipsoid(0.044, 0.040, 0.040, segments=18, rings=12)
    _transform_bm(bm_elb, Matrix.Translation((-0.095, -0.020, -0.115)))
    _append_bm(bm_fore, bm_elb)

    bm_elb_rosy = bm_ellipsoid(0.027, 0.023, 0.021, segments=14, rings=10)
    _transform_bm(bm_elb_rosy, Matrix.Translation((-0.105, -0.016, -0.125)))
    add_mesh("Arm_R_Elbow_Blush", bm_elb_rosy, col, mats["skin_rosy"], parent=parent, smooth=True)

    # 3. Tight, anatomical 5-fingered gripping fist centered at (-0.175, -0.085, -0.085), rot Y = -0.09
    # Shaft width at grip Z=0 is 0.052 (x in [-0.026, +0.026]), depth 0.032 (y in [-0.016, +0.016])
    fist_origin = Vector((-0.175, -0.085, -0.085))
    hand_mat = Matrix.Translation(fist_origin) @ Matrix.Rotation(-0.09, 4, "Y")

    # Palm backing behind (+Y) and wrapping wrist/inside (+X) and outer (-X) flanks of shaft
    palm_pts = _catmull_rom(
        [
            (0.030, 0.019, -0.004),
            (0.020, 0.034, -0.001),
            (-0.008, 0.036, 0.001),
            (-0.029, 0.023, 0.001),
        ],
        samples_per_seg=4,
    )
    palm_radii = _interp_radii([0.024, 0.027, 0.026, 0.022], len(palm_pts))
    bm_palm = bm_tube_along_points(palm_pts, palm_radii, segments=18, cap_ends=True, round_caps=True, cap_rings=3)
    bmesh.ops.scale(bm_palm, vec=(1.0, 0.78, 1.48), verts=bm_palm.verts)
    _transform_bm(bm_palm, hand_mat)
    _append_bm(bm_fore, bm_palm)

    # Fleshy thenar pad bridging wrist to inner-front base of thumb
    bm_thenar = bm_ellipsoid(0.021, 0.020, 0.024, segments=16, rings=10)
    _transform_bm(bm_thenar, hand_mat @ Matrix.Translation((0.033, 0.005, 0.012)))
    _append_bm(bm_fore, bm_thenar)

    # 4 tightly touching, parallel horizontal curled fingers wrapping cleanly around -X and across -Y front
    # Pitch ~0.018 m < finger diameter ~0.023 m => soft continuous contact with zero dark gaps
    finger_specs = [
        (0.027, 0.0116, 0.022, -0.0262),   # Index
        (0.009, 0.0118, 0.023, -0.0268),   # Middle
        (-0.009, 0.0115, 0.020, -0.0264),  # Ring
        (-0.026, 0.0112, 0.016, -0.0256),  # Pinky
    ]
    for z_off, r0, tip_x, front_y in finger_specs:
        f_pts = _catmull_rom(
            [
                (-0.024, 0.020, z_off),
                (-0.037, 0.003, z_off),
                (-0.031, front_y + 0.001, z_off),
                (-0.004, front_y, z_off),
                (tip_x, front_y + 0.0045, z_off),
            ],
            samples_per_seg=5,
        )
        f_radii = _interp_radii([r0 * 1.02, r0 * 1.04, r0 * 1.01, r0 * 0.96, r0 * 0.88], len(f_pts))
        bm_f = bm_tube_along_points(f_pts, f_radii, segments=16, cap_ends=True, round_caps=True, cap_rings=4)
        _transform_bm(bm_f, hand_mat)
        _append_bm(bm_fore, bm_f)

    # Natural snug opposable thumb rising smoothly from thenar pad right across top of index finger
    thumb_pts = _catmull_rom(
        [
            (0.034, 0.006, 0.014),
            (0.036, -0.012, 0.032),
            (0.016, -0.027, 0.041),
            (-0.008, -0.027, 0.039),
        ],
        samples_per_seg=5,
    )
    thumb_radii = _interp_radii([0.0160, 0.0146, 0.0132, 0.0114], len(thumb_pts))
    bm_thumb = bm_tube_along_points(thumb_pts, thumb_radii, segments=16, cap_ends=True, round_caps=True, cap_rings=4)
    _transform_bm(bm_thumb, hand_mat)
    _append_bm(bm_fore, bm_thumb)

    add_mesh("Arm_R_Forearm_Hand", bm_fore, col, mats["skin"], parent=parent, smooth=True)


def _build_pressure_gauge(col, parent, mats, center_local, normal_axis, u_axis, t_axis):
    """Builds a bold, crisp ivory-faced round pressure gauge on the bracer front face."""
    rot_m = Matrix((u_axis, t_axis, normal_axis)).transposed().to_4x4()
    g_mat = Matrix.Translation(center_local) @ rot_m

    bm_brass = bmesh.new()
    bm_dark = bmesh.new()

    housing = bm_lathe(
        [
            (0.0172, -0.0048),
            (0.0176, -0.0005),
            (0.0170, 0.0034),
            (0.0158, 0.0056),
            (0.0134, 0.0058),
            (0.0124, 0.0040),
            (0.0122, 0.0006),
        ],
        segments=30,
        close_bottom=True,
        close_top=False,
    )
    _transform_bm(housing, g_mat)
    _append_bm(bm_brass, housing)

    ring = bm_torus(0.0146, 0.0017, major_seg=30, minor_seg=10)
    _transform_bm(ring, g_mat @ Matrix.Translation((0.0, 0.0, 0.0056)))
    _append_bm(bm_brass, ring)

    boss = bm_cylinder(0.0020, 0.0016, 0.0024, segments=12)
    _transform_bm(boss, g_mat @ Matrix.Translation((0.0, 0.0, 0.0034)))
    _append_bm(bm_dark, boss)

    bm_face = bm_cylinder(0.0126, 0.0126, 0.0014, segments=28)
    _transform_bm(bm_face, g_mat @ Matrix.Translation((0.0, 0.0, 0.0021)))
    add_mesh("Gauntlet_Gauge_Face", bm_face, col, mats["dial_face"], parent=parent, smooth=True)

    bm_ink = bmesh.new()
    for i in range(11):
        ang = math.radians(-135.0 + i * 27.0)
        is_major = (i % 5 == 0)
        tick_len = 0.0035 if is_major else 0.0023
        tick_w = 0.0010 if is_major else 0.00065
        r_mid = 0.0094 - (0.0005 if is_major else 0.0)
        t_bm = bm_box(tick_len, tick_w, 0.0006)
        _transform_bm(t_bm, g_mat @ Matrix.Rotation(ang, 4, "Z") @ Matrix.Translation((r_mid, 0.0, 0.0029)))
        _append_bm(bm_ink, t_bm)

    bm_needle = bm_box(0.0108, 0.00135, 0.0007, bevel=0.00014, bevel_segments=1)
    for v in bm_needle.verts:
        if v.co.x > 0.0:
            v.co.y *= 0.24
    _transform_bm(bm_needle, g_mat @ Matrix.Rotation(math.radians(52.0), 4, "Z") @ Matrix.Translation((0.0030, 0.0, 0.0035)))
    _append_bm(bm_ink, bm_needle)

    bm_ring_ink = bm_torus(0.0110, 0.00038, major_seg=26, minor_seg=6)
    _transform_bm(bm_ring_ink, g_mat @ Matrix.Translation((0.0, 0.0, 0.0030)))
    _append_bm(bm_ink, bm_ring_ink)

    add_mesh("Gauntlet_Gauge_Bezel", bm_brass, col, mats["brass"], parent=parent, smooth=True)
    add_mesh("Gauntlet_Gauge_Boss", bm_dark, col, mats["brass_dark"], parent=parent, smooth=True)
    add_mesh("Gauntlet_Gauge_Ink", bm_ink, col, mats["dial_ink"], parent=parent, smooth=False)


def _build_left_arm_gauntlet(col, parent, mats):
    """Builds the gnome's left arm (viewer's RIGHT) with daylight triangle & hero gauntlet."""
    # 1. Rolled olive sleeve angled smoothly outward from shoulder to elbow (+0.145, -0.010, -0.068)
    sleeve_pts = [
        (-0.040, 0.008, -0.012),
        (0.012, 0.005, -0.008),
        (0.082, -0.002, -0.026),
        (0.134, -0.008, -0.058),
    ]
    sleeve_radii = [0.046, 0.064, 0.062, 0.054]
    bm_sleeve = _bm_sleeve_with_creases(sleeve_pts, sleeve_radii, segments=24, crease_amp=0.0040, crease_freq=2.6)
    bm_deltoid_l = bm_ellipsoid(0.064, 0.064, 0.056, segments=20, rings=14)
    _transform_bm(bm_deltoid_l, Matrix.Translation((-0.012, 0.004, -0.010)))
    _append_bm(bm_sleeve, bm_deltoid_l)

    cuff_axis = Vector((0.134, -0.008, -0.058)) - Vector((0.088, -0.002, -0.026))
    _add_rolled_cuff_ring(bm_sleeve, (0.136, -0.009, -0.061), cuff_axis, radius=0.052, tube_r=0.0142)
    _add_rolled_cuff_ring(bm_sleeve, (0.121, -0.006, -0.049), cuff_axis, radius=0.058, tube_r=0.0124)
    add_mesh("Arm_L_Sleeve", bm_sleeve, col, mats["shirt_olive"], parent=parent, smooth=True)

    # 2. Bare upper elbow crease peeking cleanly into the bracer collar
    skin_pts = _catmull_rom(
        [
            (0.122, -0.006, -0.052),
            (0.145, -0.010, -0.068),
            (0.132, -0.026, -0.082),
            (0.110, -0.048, -0.098),
        ],
        samples_per_seg=5,
    )
    skin_radii = _interp_radii([0.043, 0.046, 0.045, 0.043], len(skin_pts))
    bm_skin = bm_tube_along_points(skin_pts, skin_radii, segments=20, cap_ends=True, round_caps=True, cap_rings=3)
    bm_elb = bm_ellipsoid(0.045, 0.041, 0.041, segments=16, rings=10)
    _transform_bm(bm_elb, Matrix.Translation((0.146, -0.010, -0.068)))
    _append_bm(bm_skin, bm_elb)
    add_mesh("Arm_L_Forearm_Skin", bm_skin, col, mats["skin"], parent=parent, smooth=True)

    bm_elb_rosy = bm_ellipsoid(0.026, 0.022, 0.021, segments=12, rings=8)
    _transform_bm(bm_elb_rosy, Matrix.Translation((0.155, -0.010, -0.079)))
    add_mesh("Arm_L_Elbow_Blush", bm_elb_rosy, col, mats["skin_rosy"], parent=parent, smooth=True)

    # 3. Bold steampunk clockwork bracer frame sweeping diagonally inward/down to wrist
    p_wrist = Vector((0.022, -0.120, -0.175))
    p_top = Vector((0.114, -0.044, -0.094))
    bracer_vec = p_top - p_wrist
    bracer_len = bracer_vec.length  # ~0.144 m
    u_axis = bracer_vec.normalized()  # Local +Z of bracer (up toward elbow)

    hint_n = Vector((0.38, -0.90, 0.22)).normalized()
    n_face = (hint_n - u_axis * hint_n.dot(u_axis)).normalized()  # Local +Y (camera-facing armor normal)
    t_side = n_face.cross(u_axis).normalized()  # Local +X (+T = inner/LEFT on screen, -T = outer/RIGHT pipe side)

    frame_rot = Matrix((t_side, n_face, u_axis)).transposed().to_4x4()
    frame_mat = Matrix.Translation(p_wrist) @ frame_rot

    r_in_bot, r_in_top = 0.044, 0.058
    leather_t = 0.0060
    r_sh_bot, r_sh_top = r_in_bot + leather_t, r_in_top + leather_t

    def _r_leather_at(z):
        fz = max(0.0, min(1.0, z / bracer_len))
        return r_sh_bot + (r_sh_top - r_sh_bot) * fz

    def _r_shell_at(z):
        return _r_leather_at(z) + 0.0062

    # 4. Thick dark leather inner cuff & buckled straps
    bm_leather = bm_lathe(
        [
            (r_in_bot - 0.007, -0.011),
            (r_sh_bot + 0.001, -0.011),
            (r_sh_bot + 0.003, -0.002),
            (r_sh_bot, 0.006),
            (r_sh_top, bracer_len - 0.006),
            (r_sh_top + 0.0042, bracer_len + 0.004),
            (r_sh_top + 0.0026, bracer_len + 0.011),
            (r_in_top - 0.005, bracer_len + 0.009),
        ],
        segments=28,
        close_bottom=True,
        close_top=True,
    )
    _transform_bm(bm_leather, frame_mat)

    bm_brass = bmesh.new()
    bm_brass_dark = bmesh.new()
    bm_copper = bmesh.new()

    strap_specs = [
        (0.122, 0.018, 0.0060, math.radians(66.0), True),
        (0.072, 0.015, 0.0066, math.radians(36.0), False),
        (0.019, 0.016, 0.0056, math.radians(52.0), True),
    ]
    for sz, sh, st, b_ang, full_wrap in strap_specs:
        rl = _r_leather_at(sz)
        a0, a1 = (0.0, math.tau) if full_wrap else (math.radians(-55.0), math.radians(150.0))
        extra = 0.0012 if full_wrap else 0.0
        s_bm = _build_curved_arc_shell(
            rl - 0.0008, rl + 0.0012, st + extra, sz - sh * 0.5, sz + sh * 0.5,
            a0, a1, arc_seg=30 if full_wrap else 18, z_seg=2, bevel=0.0012,
        )
        _transform_bm(s_bm, frame_mat)
        _append_bm(bm_leather, s_bm)
        _add_buckle_on_frame(
            bm_brass, bm_leather, frame_mat, rl + st + extra, sz, b_ang,
            width=0.024 if full_wrap else 0.020, height=0.016, depth=0.0066,
        )

    # 5. Beveled forged brass armor bracer shell + collar rims (wraps past pipe side to 176 deg)
    ang_a, ang_b = math.radians(-118.0), math.radians(176.0)
    shell = _build_curved_arc_shell(
        r_sh_bot - 0.0006, r_sh_top - 0.0006, 0.0065, 0.006, bracer_len - 0.004,
        ang_a, ang_b, arc_seg=32, z_seg=6, bevel=0.0017,
    )
    _transform_bm(shell, frame_mat)
    _append_bm(bm_brass, shell)

    for z_rim, h_rim in ((0.009, 0.010), (bracer_len - 0.009, 0.011)):
        rr = _r_leather_at(z_rim) + 0.0052
        rim_bm = _build_curved_arc_shell(
            rr, rr + 0.0006, 0.0046, z_rim - h_rim * 0.5, z_rim + h_rim * 0.5,
            ang_a - 0.04, ang_b + 0.04, arc_seg=32, z_seg=2, bevel=0.0012,
        )
        _transform_bm(rim_bm, frame_mat)
        _append_bm(bm_brass, rim_bm)

    # Clockwork recessed mounting plate framing both gears, gauge, and indicator jewel
    plate_z_mid = 0.072
    plate_n_dist = _r_shell_at(plate_z_mid) + 0.0015
    gear_plane_n = plate_n_dist + 0.0052  # Exact coplanar plane for both meshing gears

    # Deeply tapered cast brass mounting housing: front face at plate_n_dist + 0.0022,
    # back face pulled cleanly inside the curved bracer core so zero edge overhangs in 360 deg
    pocket_outer = bm_box(0.088, 0.0440, 0.106, bevel=0.0026, bevel_segments=2)
    for v in pocket_outer.verts:
        if v.co.y < -0.004:
            v.co.x *= 0.66
    _transform_bm(pocket_outer, frame_mat @ Matrix.Translation((-0.010, plate_n_dist - 0.0198, plate_z_mid)))
    _append_bm(bm_brass, pocket_outer)

    pocket_well = bm_box(0.078, 0.0054, 0.096, bevel=0.0014, bevel_segments=1)
    _transform_bm(pocket_well, frame_mat @ Matrix.Translation((-0.010, plate_n_dist + 0.0008, plate_z_mid)))
    _append_bm(bm_brass_dark, pocket_well)

    brow_pos = frame_mat @ Vector((0.000, plate_n_dist + 0.0030, 0.095))
    brow_rot = Matrix((u_axis, t_side, n_face)).transposed().to_4x4()
    bm_brow = bm_torus(0.0298, 0.0028, major_seg=24, minor_seg=8, arc=math.pi * 1.25)
    _transform_bm(bm_brow, Matrix.Translation(brow_pos) @ brow_rot @ Matrix.Rotation(math.radians(-112.0), 4, "Z"))
    _append_bm(bm_brass, bm_brow)

    # Perimeter rivets seated cleanly into rims and clockwork plate flanks
    for z_riv in (0.010, bracer_len - 0.010):
        rr = _r_shell_at(z_riv) + 0.0030
        for k in range(12):
            a = ang_a + (ang_b - ang_a) * (k / 11.0)
            wpos = frame_mat @ Vector((rr * math.cos(a), rr * math.sin(a), z_riv))
            wnrm = (frame_rot @ Vector((math.cos(a), math.sin(a), 0.0))).normalized()
            _add_domed_rivet(bm_copper if (k % 3 == 1) else bm_brass, wpos, wnrm, radius=0.0032, height=0.0024)

    for z_riv in (0.026, 0.056, 0.088, 0.118):
        for t_riv in (-0.0485, 0.0285):
            wpos = frame_mat @ Vector((t_riv, plate_n_dist + 0.0018, z_riv))
            _add_domed_rivet(bm_copper if z_riv in (0.056, 0.088) else bm_brass, wpos, n_face, radius=0.0030, height=0.0022)

    # 6. Two coplanar meshing spoked clockwork gears (local +Z = n_face => zero wobble!)
    gear_eul = _basis_euler(u_axis, t_side, n_face)

    u_main, t_main = 0.095, 0.000
    main_outer, main_root, main_teeth = 0.0275, 0.0220, 10
    small_outer, small_root, small_teeth = 0.0170, 0.0128, 7
    mesh_dist = 0.5 * (main_outer + main_root) + 0.5 * (small_outer + small_root)
    alpha = math.radians(-125.0)  # Below-right visually in world (X, Z) toward copper pipe
    u_small = u_main + mesh_dist * math.cos(alpha)
    t_small = t_main + mesh_dist * math.sin(alpha)

    main_piv = make_empty(
        "Gauntlet_Gear_Main", col, parent=parent,
        location=frame_mat @ Vector((t_main, gear_plane_n, u_main)), rotation=gear_eul, size=0.045,
    )
    small_piv = make_empty(
        "Gauntlet_Gear_Small", col, parent=parent,
        location=frame_mat @ Vector((t_small, gear_plane_n, u_small)), rotation=gear_eul, size=0.031,
    )

    phase_m = alpha - (0.75 * math.pi / main_teeth)
    phase_s = (alpha + math.pi) - (1.75 * math.pi / small_teeth)

    bm_gm = bm_gear(main_outer, main_root, inner_r=0.0050, thickness=0.0066, teeth=main_teeth, spokes=5, hub_r=0.0098, bevel=0.00065)
    add_mesh("Gauntlet_Gear_Main_Mesh", bm_gm, col, mats["brass"], parent=main_piv, rotation=(0.0, 0.0, phase_m), smooth=False)
    bm_gm_cap = bm_lathe([(0.0062, -0.0044), (0.0066, 0.0038), (0.0048, 0.0058), (0.0005, 0.0066)], segments=16)
    add_mesh("Gauntlet_Gear_Main_Cap", bm_gm_cap, col, mats["brass_dark"], parent=main_piv, smooth=True)

    bm_gs = bm_gear(small_outer, small_root, inner_r=0.0036, thickness=0.0066, teeth=small_teeth, spokes=4, hub_r=0.0066, bevel=0.00055)
    add_mesh("Gauntlet_Gear_Small_Mesh", bm_gs, col, mats["brass"], parent=small_piv, rotation=(0.0, 0.0, phase_s), smooth=False)
    bm_gs_cap = bm_lathe([(0.0044, -0.0042), (0.0046, 0.0036), (0.0032, 0.0056), (0.0005, 0.0062)], segments=14)
    add_mesh("Gauntlet_Gear_Small_Cap", bm_gs_cap, col, mats["brass_dark"], parent=small_piv, smooth=True)

    # 7. Crisp ivory pressure gauge tucked below-LEFT (+t_side, lower u) of main gear
    gauge_pos = frame_mat @ Vector((0.012, plate_n_dist + 0.0024, 0.042))
    _build_pressure_gauge(col, parent, mats, gauge_pos, n_face, u_axis, t_side)

    # Amber indicator jewel stud nestled below gauge & pinion
    jewel_pos = frame_mat @ Vector((-0.013, plate_n_dist + 0.0030, 0.027))
    jewel_rot = Matrix((u_axis, t_side, n_face)).transposed().to_4x4()
    bm_jc = bm_lathe([(0.0062, -0.0042), (0.0062, 0.0026), (0.0048, 0.0038), (0.0044, 0.0022)], segments=16)
    _transform_bm(bm_jc, Matrix.Translation(jewel_pos) @ jewel_rot)
    _append_bm(bm_brass, bm_jc)
    bm_jewel = bm_sphere(0.0045, segments=14, rings=8, scale=(1.0, 1.0, 0.65))
    _transform_bm(bm_jewel, Matrix.Translation(jewel_pos) @ jewel_rot @ Matrix.Translation((0.0, 0.0, 0.0024)))
    add_mesh("Gauntlet_Indicator_Jewel", bm_jewel, col, mats["goggle_lens"], parent=parent, smooth=True)

    # 8. Curved copper steam pipe looping cleanly from the lower-outer armored wall (160 deg,
    # well inside shell ang_b=176 deg) with brass flange collars & pipe ends seated deep inside the bracer
    pipe_ang = math.radians(160.0)
    p_dir = Vector((math.cos(pipe_ang), math.sin(pipe_ang), 0.0))
    z_pipe_top, z_pipe_bot = 0.084, 0.030
    r_surf_top = _r_shell_at(z_pipe_top)
    r_surf_bot = _r_shell_at(z_pipe_bot)
    p_start = p_dir * r_surf_top + Vector((0.0, 0.0, z_pipe_top))
    p_end = p_dir * r_surf_bot + Vector((0.0, 0.0, z_pipe_bot))
    pipe_pts = _catmull_rom(
        [
            p_dir * (r_surf_top - 0.012) + Vector((0.0, 0.0, z_pipe_top)),
            p_dir * (r_surf_top + 0.008) + Vector((0.0, 0.0, z_pipe_top)),
            p_dir * (r_surf_top + 0.022) + Vector((0.0, 0.0, z_pipe_top - 0.008)),
            p_dir * (0.5 * (r_surf_top + r_surf_bot) + 0.025) + Vector((0.0, 0.0, 0.5 * (z_pipe_top + z_pipe_bot))),
            p_dir * (r_surf_bot + 0.021) + Vector((0.0, 0.0, z_pipe_bot + 0.008)),
            p_dir * (r_surf_bot + 0.008) + Vector((0.0, 0.0, z_pipe_bot)),
            p_dir * (r_surf_bot - 0.012) + Vector((0.0, 0.0, z_pipe_bot)),
        ],
        samples_per_seg=6,
    )
    bm_pipe = bm_tube_along_points(pipe_pts, 0.0062, segments=14, cap_ends=True)
    _transform_bm(bm_pipe, frame_mat)
    _append_bm(bm_copper, bm_pipe)

    flange_rot = Vector((0.0, 0.0, 1.0)).rotation_difference(p_dir).to_matrix().to_4x4()
    for fp in (p_start, p_end):
        bm_fl = bm_lathe(
            [
                (0.0118, -0.0150),
                (0.0120, 0.0028),
                (0.0092, 0.0046),
                (0.0090, 0.0098),
                (0.0068, 0.0112),
            ],
            segments=16,
            close_bottom=True,
            close_top=True,
        )
        _transform_bm(bm_fl, frame_mat @ Matrix.Translation(fp) @ flange_rot)
        _append_bm(bm_brass, bm_fl)

    for idx_frac in (0.37, 0.63):
        idx = int(idx_frac * (len(pipe_pts) - 1))
        tan = (pipe_pts[min(idx + 1, len(pipe_pts) - 1)] - pipe_pts[max(idx - 1, 0)]).normalized()
        rr_rot = Vector((0.0, 0.0, 1.0)).rotation_difference(tan).to_matrix().to_4x4()
        bm_band = bm_torus(0.0067, 0.0020, major_seg=14, minor_seg=8)
        _transform_bm(bm_band, frame_mat @ Matrix.Translation(pipe_pts[idx]) @ rr_rot)
        _append_bm(bm_brass, bm_band)

    # 9. Proud beveled brass dorsal hand guard & parallel dark-leather gloved hand on left hip
    hand_center = Vector((-0.015, -0.135, -0.215))
    h_down = (hand_center - p_wrist).normalized()
    h_front = (n_face - h_down * n_face.dot(h_down)).normalized()
    h_side = h_front.cross(h_down).normalized()
    h_rot = Matrix((h_side, h_front, h_down)).transposed().to_4x4()
    hand_mat = Matrix.Translation(p_wrist) @ h_rot

    palm_pts = _catmull_rom([(0.0, 0.0, -0.008), (0.0, 0.0, 0.025), (-0.002, -0.001, 0.054)], samples_per_seg=4)
    bm_palm = bm_tube_along_points(
        palm_pts, _interp_radii([0.040, 0.046, 0.042], len(palm_pts)),
        segments=18, cap_ends=True, round_caps=True, cap_rings=3, flatten_y=0.68,
    )
    _transform_bm(bm_palm, hand_mat)
    _append_bm(bm_leather, bm_palm)

    # Curved brass dorsal guard seated snugly over bm_palm with zero distal air pocket
    d_sx, d_sy = 1.06, 0.94
    d_r_bot, d_r_top, d_thick = 0.0305, 0.0325, 0.0102
    d_z_bot, d_z_top = 0.004, 0.053
    dorsal = _build_curved_arc_shell(
        d_r_bot, d_r_top, d_thick, d_z_bot, d_z_top,
        math.radians(24.0), math.radians(156.0), arc_seg=22, z_seg=4, bevel=0.0018,
    )
    bmesh.ops.scale(dorsal, vec=(d_sx, d_sy, 1.0), verts=dorsal.verts)
    _transform_bm(dorsal, hand_mat)
    _append_bm(bm_brass, dorsal)

    # Curved knuckle rim seated seamlessly along the distal front rim of dorsal (z = 0.053)
    knuckle_bar = _build_curved_arc_shell(
        0.0405, 0.0405, 0.0052, 0.0475, 0.0560,
        math.radians(26.0), math.radians(154.0), arc_seg=22, z_seg=2, bevel=0.0014,
    )
    bmesh.ops.scale(knuckle_bar, vec=(d_sx, d_sy, 1.0), verts=knuckle_bar.verts)
    _transform_bm(knuckle_bar, hand_mat)
    _append_bm(bm_brass, knuckle_bar)

    # Neat domed brass rivets seated flush into dorsal's exact outer elliptical surface
    for rz, is_distal in ((0.013, False), (0.043, True)):
        fz = (rz - d_z_bot) / (d_z_top - d_z_bot)
        r_surf = d_r_bot + (d_r_top - d_r_bot) * fz + d_thick - 0.0006
        for rx_deg in (42.0, 74.0, 106.0, 138.0):
            ang = math.radians(rx_deg)
            lp = Vector((r_surf * d_sx * math.cos(ang), r_surf * d_sy * math.sin(ang), rz))
            ln = Vector((math.cos(ang) / d_sx, math.sin(ang) / d_sy, 0.0)).normalized()
            _add_domed_rivet(
                bm_brass if is_distal else bm_copper,
                hand_mat @ lp, (h_rot.to_3x3() @ ln).normalized(),
                radius=0.0033 if is_distal else 0.0029, height=0.0024,
            )

    # 4 neatly parallel dark-leather gloved fingers curving smoothly downward/inward onto the hip
    glove_finger_specs = [
        (-0.027, 0.0120, 0.085, 0.019),   # Index (inner/waist side)
        (-0.009, 0.0126, 0.089, 0.021),   # Middle
        (0.009, 0.0124, 0.087, 0.021),    # Ring
        (0.027, 0.0118, 0.082, 0.018),    # Pinky (outer side)
    ]
    for fx, r0, f_len, curl_in in glove_finger_specs:
        arch_y = 0.004 * (1.0 - (fx / 0.030) ** 2)
        gf_pts = _catmull_rom(
            [
                (fx, 0.013 + arch_y, 0.048),
                (fx * 0.98, 0.019 + arch_y, 0.062),
                (fx * 0.95, 0.007 + arch_y * 0.5, 0.075),
                (fx * 0.92, -curl_in, f_len),
            ],
            samples_per_seg=5,
        )
        bm_gf = bm_tube_along_points(
            gf_pts, _interp_radii([r0, r0 * 1.03, r0 * 0.95, r0 * 0.84], len(gf_pts)),
            segments=14, cap_ends=True, round_caps=True, cap_rings=3,
        )
        _transform_bm(bm_gf, hand_mat)
        _append_bm(bm_leather, bm_gf)

        # Subtle brass knuckle stud aligned directly on top of each finger's MCP joint
        stud_y = (0.0185 + arch_y) + r0 * 0.94
        stud_n = Vector((fx * 6.0, 0.92, 0.36)).normalized()
        _add_domed_rivet(
            bm_brass,
            hand_mat @ Vector((fx * 0.985, stud_y, 0.060)),
            (h_rot.to_3x3() @ stud_n).normalized(),
            radius=0.0044, height=0.0026,
        )

    # Curled gloved thumb tucked neatly along inner/back side toward overalls waist
    gthumb_pts = _catmull_rom(
        [
            (-0.034, 0.002, 0.026),
            (-0.046, -0.008, 0.044),
            (-0.040, -0.022, 0.058),
            (-0.026, -0.030, 0.064),
        ],
        samples_per_seg=4,
    )
    bm_gt = bm_tube_along_points(
        gthumb_pts, _interp_radii([0.0164, 0.0156, 0.0142, 0.0122], len(gthumb_pts)),
        segments=14, cap_ends=True, round_caps=True, cap_rings=3,
    )
    _transform_bm(bm_gt, hand_mat)
    _append_bm(bm_leather, bm_gt)

    add_mesh("Gauntlet_Leather", bm_leather, col, mats["dark_leather"], parent=parent, smooth=True)
    add_mesh("Gauntlet_Brass_Armor", bm_brass, col, mats["brass"], parent=parent, smooth=True)
    add_mesh("Gauntlet_Brass_Dark", bm_brass_dark, col, mats["brass_dark"], parent=parent, smooth=True)
    add_mesh("Gauntlet_Copper_Pipe", bm_copper, col, mats["copper"], parent=parent, smooth=True)

    return {
        "gauntlet_gear_main": main_piv,
        "gauntlet_gear_small": small_piv,
    }


def build(col, anchors, mats) -> dict:
    """Constructs right arm/gripping hand and left arm/clockwork gauntlet."""
    _build_right_arm(col, anchors["arm_r_piv"], mats)
    return _build_left_arm_gauntlet(col, anchors["arm_l_piv"], mats)
