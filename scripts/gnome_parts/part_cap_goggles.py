"""8-panel brown leather newsboy mechanic's cap and ornate steampunk brass goggles.

Modeled closely after assets/gnome_assistant.png in the `head_rig` local frame:
  +Z : up (brow ridge at Z_local ~ 0.188, cranium top ~ 0.275, ears at (+/-0.146, -0.005, 0.135))
  -Y : front (facing camera)
  +X : gnome's LEFT  (viewer's RIGHT)
  -X : gnome's RIGHT (viewer's LEFT)
"""

import math
import bmesh
from mathutils import Matrix, Vector

from .common import (
    add_mesh,
    bm_box,
    bm_capsule,
    bm_cylinder,
    bm_lathe,
    bm_sphere,
    bm_torus,
    bm_tube_along_points,
)

# Shared cap coordinate frame (tilted back ~5.5 deg in head_rig local space)
CAP_PIVOT = Vector((0.0, 0.008, 0.208))
CAP_TILT = math.radians(-5.5)
CAP_MAT = Matrix.Translation(CAP_PIVOT) @ Matrix.Rotation(CAP_TILT, 4, "X")

# Smooth profile stops for the taller, snugger 8-panel newsboy crown:
# (u, rx, ry, z_local_cap, y_shift_back)
_CROWN_STOPS = (
    (0.00, 0.141, 0.140, 0.012, 0.000),
    (0.12, 0.150, 0.152, 0.030, 0.005),
    (0.26, 0.162, 0.166, 0.055, 0.012),
    (0.42, 0.167, 0.171, 0.084, 0.018),
    (0.58, 0.161, 0.165, 0.113, 0.016),
    (0.73, 0.140, 0.143, 0.138, 0.011),
    (0.86, 0.102, 0.104, 0.157, 0.005),
    (0.95, 0.052, 0.053, 0.167, 0.002),
    (1.00, 0.003, 0.003, 0.170, 0.000),
)

# Goggle placement and compact scale in head_rig local space
GOGGLE_POS_X = 0.058
GOGGLE_POS_Y = -0.146
GOGGLE_POS_Z = 0.282
GOGGLE_YAW = math.radians(17.5)
GOGGLE_PITCH_BACK = math.radians(14.0)
GOGGLE_SCALE = 0.82


def _catmull_rom_tuple(stops, u):
    """Interpolates a sequence of tuples keyed by stop[0] in [0, 1]."""
    u = max(0.0, min(1.0, u))
    n = len(stops)
    seg = 0
    for i in range(n - 1):
        if stops[i][0] <= u <= stops[i + 1][0]:
            seg = i
            break
    else:
        seg = n - 2

    u0, u1 = stops[seg][0], stops[seg + 1][0]
    t = 0.0 if (u1 - u0) < 1e-6 else (u - u0) / (u1 - u0)
    t2 = t * t
    t3 = t2 * t

    p0 = stops[max(seg - 1, 0)]
    p1 = stops[seg]
    p2 = stops[seg + 1]
    p3 = stops[min(seg + 2, n - 1)]

    dims = len(p1) - 1
    out = []
    for d in range(1, dims + 1):
        v = 0.5 * (
            (2.0 * p1[d])
            + (-p0[d] + p2[d]) * t
            + (2.0 * p0[d] - 5.0 * p1[d] + 4.0 * p2[d] - p3[d]) * t2
            + (-p0[d] + 3.0 * p1[d] - 3.0 * p2[d] + p3[d]) * t3
        )
        out.append(v)
    return out


def _append_bm(dst, src, mat=None):
    """Copies all verts and faces from `src` into `dst` (optionally transformed) and frees `src`."""
    v_map = {}
    if mat is None:
        for v in src.verts:
            v_map[v] = dst.verts.new(v.co)
    else:
        for v in src.verts:
            v_map[v] = dst.verts.new(mat @ v.co)
    for f in src.faces:
        try:
            dst.faces.new([v_map[v] for v in f.verts])
        except ValueError:
            pass
    src.free()


def _crown_point_cap(theta, u, radial_offset=0.0):
    """Evaluates a point on the 8-panel scalloped newsboy crown in cap-local coordinates."""
    rx, ry, z_base, y_shift = _catmull_rom_tuple(_CROWN_STOPS, u)
    # 8 radial seams at k * (pi / 4); k=6 (-pi/2) sits dead center front behind the nose bridge
    s4 = abs(math.sin(4.0 * theta))
    puff = s4 ** 0.72
    crease = (1.0 - s4) ** 4
    env = math.sin(max(0.0, min(1.0, u)) * math.pi) ** 0.72

    # Subtle rounded side fullness matching the narrower dome silhouette
    side_boost = 1.0 + 0.04 * abs(math.cos(theta))
    r_puff = (0.0082 * puff - 0.0020 * crease) * env * side_boost + radial_offset
    z_puff = 0.0046 * puff * env

    ct, st = math.cos(theta), math.sin(theta)
    x = (rx + r_puff) * ct
    y = y_shift + (ry + r_puff) * st
    z = z_base + z_puff
    return Vector((x, y, z))


def _crown_normal_cap(theta, u):
    """Approximate outward surface normal on the crown in cap-local space."""
    eps_t = 0.015
    eps_u = 0.015
    p = _crown_point_cap(theta, u)
    u_a = max(0.0, u - eps_u)
    u_b = min(1.0, u + eps_u)
    du = _crown_point_cap(theta, u_b) - _crown_point_cap(theta, u_a)
    dt = _crown_point_cap(theta + eps_t, u) - _crown_point_cap(theta - eps_t, u)
    n = dt.cross(du)
    if n.length < 1e-6:
        n = p - Vector((0.0, 0.0, 0.06))
    return n.normalized()


def _headband_radius_cap(z_c):
    """Returns (rx, ry) of the fitted leather headband at cap-local height `z_c`."""
    # z_c in [-0.012, +0.030]: slight upward flare cradling the snugly fitted crown
    t = max(0.0, min(1.0, (z_c + 0.012) / 0.042))
    flare = 0.0042 * (t * t) + 0.0014 * math.sin(t * math.pi)
    return 0.1440 + flare, 0.1420 + flare


def _headband_point_cap(theta, z_c, radial_offset=0.0):
    rx, ry = _headband_radius_cap(z_c)
    return Vector(((rx + radial_offset) * math.cos(theta), (ry + radial_offset) * math.sin(theta), z_c))


def _build_newsboy_cap(col, head_rig, mats):
    """Constructs the 8-panel brown leather newsboy cap, stitching, button, headband, and visor."""
    # 1. Puffy 8-panel crown (80 x 24 clean quad grid aligned strictly to the 8 seam columns)
    segs = 80
    rings = 24
    bm_crown = bmesh.new()
    grid = []
    for j in range(rings + 1):
        u = j / rings
        row = []
        for i in range(segs):
            theta = (i / segs) * math.tau
            p = _crown_point_cap(theta, u)
            row.append(bm_crown.verts.new(CAP_MAT @ p))
        grid.append(row)

    for j in range(rings):
        r0, r1 = grid[j], grid[j + 1]
        for i in range(segs):
            ni = (i + 1) % segs
            bm_crown.faces.new((r0[i], r0[ni], r1[ni], r1[i]))

    # Cap apex and bottom ring so the crown mesh is watertight
    apex_pt = CAP_MAT @ _crown_point_cap(0.0, 1.0)
    apex_v = bm_crown.verts.new(Vector((apex_pt.x, apex_pt.y, apex_pt.z + 0.001)))
    top_row = grid[-1]
    for i in range(segs):
        ni = (i + 1) % segs
        bm_crown.faces.new((top_row[i], top_row[ni], apex_v))
    bm_crown.faces.new(list(reversed(grid[0])))
    add_mesh("Cap_Crown", bm_crown, col, mats["cap_leather"], parent=head_rig, smooth=True)

    # 2. Inner dark leather lining sealing the underside of the headband
    bm_lining = bmesh.new()
    l_segs = 40
    l_rings = 5
    l_rows = []
    for j in range(l_rings):
        t = j / (l_rings - 1)
        scale_r = 1.0 - 0.12 * t
        z_c = -0.009 + 0.033 * t
        rx, ry = _headband_radius_cap(z_c)
        row = []
        for i in range(l_segs):
            theta = (i / l_segs) * math.tau
            p = Vector((rx * 0.96 * scale_r * math.cos(theta), ry * 0.96 * scale_r * math.sin(theta), z_c))
            row.append(bm_lining.verts.new(CAP_MAT @ p))
        l_rows.append(row)
    for j in range(l_rings - 1):
        r0, r1 = l_rows[j], l_rows[j + 1]
        for i in range(l_segs):
            ni = (i + 1) % l_segs
            bm_lining.faces.new((r0[i], r0[ni], r1[ni], r1[i]))
    bm_lining.faces.new(list(reversed(l_rows[0])))
    bm_lining.faces.new(l_rows[-1])
    add_mesh("Cap_Inner_Lining", bm_lining, col, mats["dark_leather"], parent=head_rig, smooth=True)

    # 3. Eight radial raised stitched seam ribs + flanking gold stitch dashes
    bm_piping = bmesh.new()
    bm_stitches = bmesh.new()
    seam_samples = 22
    dash_count = 12
    for k in range(8):
        theta = k * (math.tau / 8.0)
        pts = []
        radii = []
        for s in range(seam_samples):
            u = 0.02 + 0.93 * (s / (seam_samples - 1))
            p_cap = _crown_point_cap(theta, u, radial_offset=0.0008)
            n_cap = _crown_normal_cap(theta, u)
            pts.append(CAP_MAT @ (p_cap + n_cap * 0.0007))
            radii.append(0.0023 * (1.0 - 0.24 * u))
        bm_cord = bm_tube_along_points(pts, radii, segments=8, cap_ends=True, round_caps=True, cap_rings=2)
        _append_bm(bm_piping, bm_cord)

        # Refined flanking gold stitch dashes running neatly along both sides of each gore seam
        for side in (-1.0, 1.0):
            for d in range(dash_count):
                ua = 0.06 + 0.80 * (d / dash_count)
                ub = ua + 0.036
                if ub > 0.93:
                    continue
                d_theta = side * (0.024 + 0.014 * (1.0 - ua))
                pa_cap = _crown_point_cap(theta + d_theta, ua, radial_offset=0.0007)
                pb_cap = _crown_point_cap(theta + d_theta, ub, radial_offset=0.0007)
                na = _crown_normal_cap(theta + d_theta, ua)
                nb = _crown_normal_cap(theta + d_theta, ub)
                pa = CAP_MAT @ (pa_cap + na * 0.0006)
                pb = CAP_MAT @ (pb_cap + nb * 0.0006)
                _append_bm(bm_stitches, bm_capsule(pa, pb, 0.00080, segments=6, rings=2))

    add_mesh("Cap_Seam_Piping", bm_piping, col, mats["dark_leather"], parent=head_rig, smooth=True)
    add_mesh("Cap_Crown_Stitches", bm_stitches, col, mats["stitch_gold"], parent=head_rig, smooth=True)

    # 4. Covered leather crown button + collar ring + circular stitch ring
    btn_base_mat = CAP_MAT @ Matrix.Translation((0.0, 0.0, 0.168))
    bm_btn_collar = bm_lathe(
        [(0.003, -0.0025), (0.024, -0.0025), (0.025, 0.0018), (0.019, 0.0052), (0.003, 0.0052)],
        segments=28,
    )
    add_mesh("Cap_Button_Base", bm_btn_collar, col, mats["dark_leather"], parent=head_rig,
             location=btn_base_mat.translation, rotation=btn_base_mat.to_euler(), smooth=True)

    bm_btn = bm_lathe(
        [(0.003, 0.0018), (0.0185, 0.0018), (0.022, 0.0068), (0.021, 0.0125),
         (0.016, 0.0170), (0.0085, 0.0188), (0.002, 0.0194)],
        segments=28,
    )
    add_mesh("Cap_Button", bm_btn, col, mats["cap_leather"], parent=head_rig,
             location=btn_base_mat.translation, rotation=btn_base_mat.to_euler(), smooth=True)

    bm_btn_stitch = bmesh.new()
    for s in range(12):
        a0 = (s / 12.0) * math.tau
        a1 = a0 + 0.30
        p0 = btn_base_mat @ Vector((0.0222 * math.cos(a0), 0.0222 * math.sin(a0), 0.0044))
        p1 = btn_base_mat @ Vector((0.0222 * math.cos(a1), 0.0222 * math.sin(a1), 0.0044))
        _append_bm(bm_btn_stitch, bm_capsule(p0, p1, 0.00070, segments=6, rings=2))
    add_mesh("Cap_Button_Stitch", bm_btn_stitch, col, mats["stitch_gold"], parent=head_rig, smooth=True)

    # 5. Fitted leather headband with rolled top/bottom piping & fine gold topstitching
    bm_band = bmesh.new()
    b_segs = 64
    b_profile = [
        (-0.012, -0.0038), (-0.011, 0.0010), (-0.007, 0.0023), (0.008, 0.0027),
        (0.022, 0.0020), (0.029, 0.0004), (0.030, -0.0042), (0.028, -0.0088), (-0.009, -0.0088),
    ]
    b_rows = []
    for z_c, dr in b_profile:
        row = []
        for i in range(b_segs):
            theta = (i / b_segs) * math.tau
            row.append(bm_band.verts.new(CAP_MAT @ _headband_point_cap(theta, z_c, radial_offset=dr)))
        b_rows.append(row)
    for j in range(len(b_rows)):
        r0 = b_rows[j]
        r1 = b_rows[(j + 1) % len(b_rows)]
        for i in range(b_segs):
            ni = (i + 1) % b_segs
            bm_band.faces.new((r0[i], r0[ni], r1[ni], r1[i]))
    add_mesh("Cap_Headband", bm_band, col, mats["cap_leather"], parent=head_rig, smooth=True)

    # Rolled top and bottom leather welt cords around the headband
    bm_band_piping = bmesh.new()
    for z_c, dr in ((-0.0108, 0.0019), (0.0282, 0.0014)):
        pts = [
            CAP_MAT @ _headband_point_cap((i / b_segs) * math.tau, z_c, radial_offset=dr)
            for i in range(b_segs + 1)
        ]
        _append_bm(bm_band_piping, bm_tube_along_points(pts, 0.0019, segments=8, cap_ends=True))
    add_mesh("Cap_Headband_Piping", bm_band_piping, col, mats["dark_leather"], parent=head_rig, smooth=True)

    # Refined dashed gold stitching along upper and lower headband edges
    bm_band_stitch = bmesh.new()
    for z_c, dr in ((-0.0062, 0.0028), (0.0232, 0.0023)):
        n_dash = 40
        for i in range(n_dash):
            a0 = (i / n_dash) * math.tau
            a1 = a0 + 0.095
            p0 = CAP_MAT @ _headband_point_cap(a0, z_c, radial_offset=dr)
            p1 = CAP_MAT @ _headband_point_cap(a1, z_c, radial_offset=dr)
            _append_bm(bm_band_stitch, bm_capsule(p0, p1, 0.00070, segments=6, rings=2))
    add_mesh("Cap_Headband_Stitches", bm_band_stitch, col, mats["stitch_gold"], parent=head_rig, smooth=True)

    # Small brass side clasp/buckle details near the temples
    bm_clasps = bmesh.new()
    for side in (-1.0, 1.0):
        theta = 0.0 if side > 0 else math.pi
        theta_fwd = theta - side * 0.24
        base_cap = _headband_point_cap(theta_fwd, 0.004, radial_offset=0.0038)
        out_dir = Vector((math.cos(theta_fwd), math.sin(theta_fwd), 0.0)).normalized()
        tan_dir = Vector((-math.sin(theta_fwd), math.cos(theta_fwd), 0.0)).normalized()
        rot_3 = Matrix((out_dir, tan_dir, Vector((0.0, 0.0, 1.0)))).transposed().to_4x4()
        clasp_mat = CAP_MAT @ Matrix.Translation(base_cap) @ rot_3
        _append_bm(bm_clasps, bm_box(0.0052, 0.0155, 0.0138, bevel=0.0015, bevel_segments=2), clasp_mat)
        stud_mat = clasp_mat @ Matrix.Translation((0.0032, 0.0, 0.0)) @ Matrix.Rotation(math.pi * 0.5, 4, "Y")
        _append_bm(bm_clasps, bm_cylinder(0.0038, 0.0032, 0.0030, segments=14), stud_mat)
    add_mesh("Cap_Side_Clasps", bm_clasps, col, mats["brass"], parent=head_rig, smooth=True)

    # 6. Curved front leather visor / bill with beveled rounded lip, welt piping, and stitched rim
    _build_visor(col, head_rig, mats)


def _visor_point_cap(alpha, s, z_off=0.0):
    """Evaluates a point on the curved front visor midline in cap-local space.
    `alpha` in [-max_a, +max_a] (0 = dead front -Y); `s` in [0, 1] (0 = root, 1 = front lip).
    """
    max_a = math.radians(70.0)
    a_norm = alpha / max_a
    rx_root, ry_root = _headband_radius_cap(-0.006)
    x_root = (rx_root - 0.002) * math.sin(alpha)
    y_root = -(ry_root - 0.002) * math.cos(alpha)

    # Compact rounded newsboy visor extending cleanly to Y_local ~ -0.215
    width_t = max(0.0, math.cos(a_norm * math.pi * 0.5)) ** 0.72
    length = 0.006 + 0.074 * width_t

    # Fan outward slightly along the front forehead curvature
    dir_x = math.sin(alpha * 0.82)
    dir_y = -math.cos(alpha * 0.82)

    x = x_root + dir_x * (length * s)
    y = y_root + dir_y * (length * s)

    # Horseshoe downward arch toward temples + gentle front camber above brows
    arch_z = -0.012 * (a_norm ** 2) * (0.45 + 0.55 * s)
    droop_z = -0.024 * (s ** 1.25) * width_t
    camber_z = 0.007 * math.sin(s * math.pi) * (1.0 - 0.35 * (a_norm ** 2))
    z = -0.002 + arch_z + droop_z + camber_z + z_off
    return Vector((x, y, z))


def _build_visor(col, head_rig, mats):
    max_a = math.radians(70.0)
    n_a = 36
    # Cross-section loop offsets around the visor midline (s, z_offset)
    loop_prof = [
        (0.00, 0.0066),
        (0.22, 0.0072),
        (0.50, 0.0066),
        (0.76, 0.0054),
        (0.92, 0.0042),
        (0.985, 0.0023),
        (1.00, 0.0000),
        (0.985, -0.0025),
        (0.92, -0.0042),
        (0.74, -0.0050),
        (0.45, -0.0054),
        (0.18, -0.0058),
        (0.00, -0.0058),
    ]
    n_p = len(loop_prof)
    bm_visor = bmesh.new()
    rings = []
    for i in range(n_a + 1):
        alpha = -max_a + (2.0 * max_a) * (i / n_a)
        row = []
        for s, dz in loop_prof:
            row.append(bm_visor.verts.new(CAP_MAT @ _visor_point_cap(alpha, s, z_off=dz)))
        rings.append(row)

    for i in range(n_a):
        r0, r1 = rings[i], rings[i + 1]
        for j in range(n_p):
            nj = (j + 1) % n_p
            bm_visor.faces.new((r0[j], r1[j], r1[nj], r0[nj]))
    bm_visor.faces.new(list(reversed(rings[0])))
    bm_visor.faces.new(rings[-1])
    add_mesh("Cap_Visor", bm_visor, col, mats["cap_leather"], parent=head_rig, smooth=True)

    # Dark leather edge binding / welt along the entire curved outer lip
    welt_pts = [
        CAP_MAT @ _visor_point_cap(-max_a + (2.0 * max_a) * (i / 40), 0.995, z_off=0.0)
        for i in range(41)
    ]
    bm_welt = bm_tube_along_points(welt_pts, 0.0026, segments=10, cap_ends=True, round_caps=True, cap_rings=2)
    add_mesh("Cap_Visor_Welt", bm_welt, col, mats["dark_leather"], parent=head_rig, smooth=True)

    # Refined double gold topstitch dash lines inset neatly from the front lip
    bm_v_stitch = bmesh.new()
    for s_row in (0.87, 0.77):
        n_dash = 24
        for i in range(n_dash):
            t0 = (i + 0.15) / n_dash
            t1 = (i + 0.72) / n_dash
            a0 = -max_a * 0.92 + (2.0 * max_a * 0.92) * t0
            a1 = -max_a * 0.92 + (2.0 * max_a * 0.92) * t1
            p0 = CAP_MAT @ _visor_point_cap(a0, s_row, z_off=0.0052)
            p1 = CAP_MAT @ _visor_point_cap(a1, s_row, z_off=0.0052)
            _append_bm(bm_v_stitch, bm_capsule(p0, p1, 0.00068, segments=6, rings=2))
    add_mesh("Cap_Visor_Stitches", bm_v_stitch, col, mats["stitch_gold"], parent=head_rig, smooth=True)


def _goggle_matrix(side):
    """Returns the 4x4 transform in `head_rig` space for a goggle (local +Z faces out the lens).
    `side = +1` for gnome's LEFT (+X, viewer's right), `-1` for gnome's RIGHT (-X, viewer's left).
    """
    pos = Vector((side * GOGGLE_POS_X, GOGGLE_POS_Y, GOGGLE_POS_Z))
    rot = (
        Matrix.Rotation(side * GOGGLE_YAW, 4, "Z")
        @ Matrix.Rotation(math.pi * 0.5 - GOGGLE_PITCH_BACK, 4, "X")
    )
    return Matrix.Translation(pos) @ rot


def _build_goggles(col, head_rig, mats):
    """Builds compact stepped antique-brass goggles, amber domed lenses, bridge, lugs, and straps."""
    s = GOGGLE_SCALE
    bm_cups_dark = bmesh.new()
    bm_bezels_brass = bmesh.new()
    bm_rivets_brass = bmesh.new()
    bm_vents_copper = bmesh.new()
    bm_lenses = bmesh.new()
    bm_lugs_copper = bmesh.new()

    cup_dark_profile = [(r * s, z * s) for r, z in (
        (0.003, -0.044), (0.046, -0.044), (0.047, -0.024), (0.049, -0.020), (0.049, -0.008),
        (0.0465, -0.004), (0.0465, 0.009), (0.043, 0.011), (0.0365, 0.011), (0.0365, 0.022),
        (0.0352, 0.022), (0.0348, 0.006), (0.003, 0.006),
    )]
    bezel_brass_profile = [(r * s, z * s) for r, z in (
        (0.0372, 0.0235), (0.0388, 0.0258), (0.0428, 0.0262), (0.0465, 0.0245), (0.0498, 0.0218),
        (0.0508, 0.0180), (0.0506, 0.0125), (0.0482, 0.0098), (0.0450, 0.0098), (0.0450, 0.0145),
        (0.0410, 0.0145), (0.0385, 0.0182), (0.0372, 0.0190),
    )]
    # Secondary antique-brass retaining band around the middle of each cylindrical cup
    mid_ring_profile = [(r * s, z * s) for r, z in (
        (0.0462, -0.018), (0.0506, -0.017), (0.0510, -0.013), (0.0506, -0.009), (0.0462, -0.008),
    )]

    lug_anchors = {}
    inner_bridge_anchors = {}

    for side in (-1.0, 1.0):
        gmat = _goggle_matrix(side)
        _append_bm(bm_cups_dark, bm_lathe(cup_dark_profile, segments=40), gmat)
        _append_bm(bm_bezels_brass, bm_lathe(bezel_brass_profile, segments=40), gmat)
        _append_bm(bm_bezels_brass, bm_lathe(mid_ring_profile, segments=40), gmat)

        # Warm amber-brown spherical dome glass lens sitting cleanly inside the inner bezel wall
        bm_lens = bmesh.new()
        l_segs, l_rings = 32, 12
        dome_r, dome_h, lens_z0 = 0.0366 * s, 0.021 * s, 0.013 * s
        l_rows = []
        for j in range(l_rings):
            phi = (j / (l_rings - 1)) * (math.pi * 0.49)
            cr, cz = dome_r * math.cos(phi), lens_z0 + dome_h * math.sin(phi)
            l_rows.append([bm_lens.verts.new((cr * math.cos((i / l_segs) * math.tau), cr * math.sin((i / l_segs) * math.tau), cz)) for i in range(l_segs)])
        for j in range(l_rings - 1):
            r0, r1 = l_rows[j], l_rows[j + 1]
            for i in range(l_segs):
                ni = (i + 1) % l_segs
                bm_lens.faces.new((r0[i], r0[ni], r1[ni], r1[i]))
        apex_v = bm_lens.verts.new((0.0, 0.0, lens_z0 + dome_h + 0.0004))
        for i in range(l_segs):
            bm_lens.faces.new((l_rows[-1][i], l_rows[-1][(i + 1) % l_segs], apex_v))
        bm_lens.faces.new(list(reversed(l_rows[0])))
        _append_bm(bm_lenses, bm_lens, gmat)

        # 8 domed brass rivets around the stepped front bezel face
        for k in range(8):
            a = (k / 8.0) * math.tau + (math.pi / 8.0)
            r_pos = Vector((0.0452 * s * math.cos(a), 0.0452 * s * math.sin(a), 0.0246 * s))
            _append_bm(bm_rivets_brass, bm_sphere(0.0028 * s, 12, 8, (1.0, 1.0, 0.65)), gmat @ Matrix.Translation(r_pos))

        # Outer cylindrical vent caps (6 studs around the housing rim, skipping nose bridge and hinge lug)
        for deg in (52.0, 92.0, 132.0, -52.0, -92.0, -132.0):
            a = math.radians(deg)
            radial = Vector((math.cos(a), math.sin(a), 0.0))
            v_pos = radial * (0.0488 * s) + Vector((0.0, 0.0, 0.0015 * s))
            v_rot = radial.to_track_quat("Z", "Y").to_matrix().to_4x4()
            _append_bm(bm_vents_copper, bm_cylinder(0.0044 * s, 0.0038 * s, 0.0075 * s, 12), gmat @ Matrix.Translation(v_pos) @ v_rot)
            _append_bm(bm_rivets_brass, bm_cylinder(0.0025 * s, 0.0022 * s, 0.0035 * s, 10), gmat @ Matrix.Translation(v_pos + radial * (0.0038 * s)) @ v_rot)

        # Outer temporal copper & brass strap hinge lug
        lug_mat = gmat @ Matrix.Translation((side * 0.050 * s, 0.0, -0.004 * s))
        _append_bm(bm_lugs_copper, bm_box(0.015 * s, 0.032 * s, 0.018 * s, bevel=0.0024 * s, bevel_segments=2), lug_mat)
        for dy in (-0.0135 * s, 0.0135 * s):
            cheek_mat = lug_mat @ Matrix.Translation((side * 0.0075 * s, dy, -0.002 * s))
            _append_bm(bm_lugs_copper, bm_box(0.014 * s, 0.0065 * s, 0.014 * s, bevel=0.0015 * s, bevel_segments=2), cheek_mat)
            _append_bm(bm_rivets_brass, bm_sphere(0.0031 * s, 10, 7), lug_mat @ Matrix.Translation((side * 0.003 * s, dy, 0.0085 * s)))
        pin_mat = lug_mat @ Matrix.Translation((side * 0.0115 * s, 0.0, -0.002 * s)) @ Matrix.Rotation(math.pi * 0.5, 4, "X")
        _append_bm(bm_rivets_brass, bm_cylinder(0.0032 * s, 0.0032 * s, 0.036 * s, segments=14), pin_mat)

        # Save head_rig anchor points for nose bridge and leather strap
        lug_anchors[side] = gmat @ Vector((side * 0.061 * s, 0.0, -0.0055 * s))
        inner_bridge_anchors[side] = gmat @ Vector((-side * 0.047 * s, 0.0, 0.002 * s))

    # Build riveted leather & brass nose bridge between the two goggle cups
    _build_nose_bridge(col, head_rig, mats, inner_bridge_anchors, bm_rivets_brass, bm_lugs_copper)

    # Add combined goggle meshes
    add_mesh("Goggles_Cups_Dark", bm_cups_dark, col, mats["brass_dark"], parent=head_rig, smooth=True)
    add_mesh("Goggles_Bezels_Brass", bm_bezels_brass, col, mats["brass"], parent=head_rig, smooth=True)
    add_mesh("Goggles_Rivets_Pins", bm_rivets_brass, col, mats["brass"], parent=head_rig, smooth=True)
    add_mesh("Goggles_Vents_Copper", bm_vents_copper, col, mats["copper"], parent=head_rig, smooth=True)
    add_mesh("Goggles_Hinge_Lugs", bm_lugs_copper, col, mats["copper"], parent=head_rig, smooth=True)
    add_mesh("Goggles_Lenses", bm_lenses, col, mats["goggle_lens"], parent=head_rig, smooth=True)

    # Build dark leather straps wrapping tightly around the cap headband + brass slider buckles
    _build_goggle_straps(col, head_rig, mats, lug_anchors)


def _build_nose_bridge(col, head_rig, mats, inner_anchors, bm_rivets_brass, bm_lugs_copper):
    s = GOGGLE_SCALE
    p_r = inner_anchors[-1.0]
    p_l = inner_anchors[+1.0]

    # Arch slightly forward (-Y) and upward (+Z) between the two cups
    bridge_pts = []
    n_pts = 11
    for i in range(n_pts):
        t = i / (n_pts - 1)
        p = p_r.lerp(p_l, t)
        arch = math.sin(t * math.pi)
        p.y -= 0.0105 * s * arch
        p.z += 0.0055 * s * arch
        bridge_pts.append(p)

    # Leather bridge strip (slightly flattened front-to-back)
    bm_bridge_leather = bmesh.new()
    b_rings = []
    sec_w = 0.0050 * s  # depth in Y
    sec_h = 0.0128 * s  # height in Z
    sec_pts = [
        (-sec_w, -sec_h), (sec_w, -sec_h), (sec_w * 1.15, -sec_h * 0.5), (sec_w * 1.15, sec_h * 0.5),
        (sec_w, sec_h), (-sec_w, sec_h), (-sec_w * 1.15, sec_h * 0.5), (-sec_w * 1.15, -sec_h * 0.5),
    ]
    for i, p in enumerate(bridge_pts):
        if i == 0:
            tang = (bridge_pts[1] - bridge_pts[0]).normalized()
        elif i == n_pts - 1:
            tang = (bridge_pts[-1] - bridge_pts[-2]).normalized()
        else:
            tang = (bridge_pts[i + 1] - bridge_pts[i - 1]).normalized()
        up = Vector((0.0, 0.0, 1.0))
        fwd = tang.cross(up).normalized()
        if fwd.y > 0.0:
            fwd = -fwd
        up = fwd.cross(tang).normalized()
        if up.z < 0.0:
            up = -up
        ring = [bm_bridge_leather.verts.new(p + fwd * sy + up * sz) for sy, sz in sec_pts]
        b_rings.append(ring)

    np = len(sec_pts)
    for i in range(n_pts - 1):
        r0, r1 = b_rings[i], b_rings[i + 1]
        for j in range(np):
            nj = (j + 1) % np
            bm_bridge_leather.faces.new((r0[j], r1[j], r1[nj], r0[nj]))
    bm_bridge_leather.faces.new(list(reversed(b_rings[0])))
    bm_bridge_leather.faces.new(b_rings[-1])
    add_mesh("Goggles_Nose_Bridge_Leather", bm_bridge_leather, col, mats["dark_leather"], parent=head_rig, smooth=True)

    # Brass center clamp sleeve, decorative ring, and flanking side rivets/brackets
    mid = bridge_pts[n_pts // 2]
    bm_bridge_brass = bmesh.new()
    _append_bm(bm_bridge_brass, bm_box(0.0155 * s, 0.0145 * s, 0.0305 * s, bevel=0.0022 * s, bevel_segments=2), Matrix.Translation(mid))
    _append_bm(bm_bridge_brass, bm_torus(0.0115 * s, 0.0022 * s, major_seg=18, minor_seg=10),
               Matrix.Translation(mid + Vector((0.0, -0.0045 * s, 0.0))) @ Matrix.Rotation(math.pi * 0.5, 4, "X"))
    add_mesh("Goggles_Nose_Bridge_Brass", bm_bridge_brass, col, mats["brass"], parent=head_rig, smooth=True)
    for side in (-1.0, 1.0):
        rp = bridge_pts[2 if side < 0 else n_pts - 3]
        _append_bm(bm_rivets_brass, bm_sphere(0.0033 * s, 12, 8, (1.0, 0.65, 1.0)), Matrix.Translation(rp + Vector((0.0, -0.0056 * s, 0.0))))
        tab_p = inner_anchors[side]
        _append_bm(bm_lugs_copper, bm_box(0.010 * s, 0.015 * s, 0.024 * s, bevel=0.0018 * s, bevel_segments=2),
                   Matrix.Translation(tab_p + Vector((side * 0.0015 * s, -0.001 * s, 0.0))))


def _cap_strap_surface_point(theta, z_c, extra_r=0.0042):
    """Returns a point hugging tightly around the exterior of the cap crown/headband in head_rig space."""
    p_band = _headband_point_cap(theta, min(z_c, 0.029), radial_offset=extra_r)
    u = max(0.0, min(0.45, (z_c - 0.012) / 0.158))
    p_crown = _crown_point_cap(theta, u, radial_offset=extra_r)
    if z_c <= 0.022:
        p_cap = p_band
    elif z_c >= 0.044:
        p_cap = p_crown
    else:
        t = (z_c - 0.022) / (0.044 - 0.022)
        s = t * t * (3.0 - 2.0 * t)
        p_cap = p_band.lerp(p_crown, s)
        # Ensure the strap stays outside both profiles with no leather poke-through
        r_band = math.hypot(p_band.x, p_band.y)
        r_crown = math.hypot(p_crown.x, p_crown.y)
        r_cur = math.hypot(p_cap.x, p_cap.y)
        r_min = max(r_band * (1.0 - s) + r_crown * s, max(r_band, r_crown) * s)
        if r_cur > 1e-5 and r_cur < r_min:
            scale = r_min / r_cur
            p_cap.x *= scale
            p_cap.y *= scale
    return CAP_MAT @ p_cap


def _build_goggle_straps(col, head_rig, mats, lug_anchors):
    bm_straps = bmesh.new()
    bm_buckles = bmesh.new()
    bm_stitches = bmesh.new()

    strap_h = 0.0125  # half-height (~2.5 cm wide leather band proportional to compact goggles)
    strap_t = 0.0030  # half-thickness

    # Rectangular beveled strap cross-section in (radial_out, up)
    sec_loop = [
        (-strap_t, -strap_h * 0.90),
        (0.0, -strap_h),
        (strap_t * 0.90, -strap_h * 0.88),
        (strap_t, -strap_h * 0.38),
        (strap_t, strap_h * 0.38),
        (strap_t * 0.90, strap_h * 0.88),
        (0.0, strap_h),
        (-strap_t, strap_h * 0.90),
    ]
    n_sec = len(sec_loop)

    cap_inv = CAP_MAT.inverted()

    for side in (-1.0, 1.0):
        # Start smoothly at the goggle hinge lug in cap-local azimuth
        lug_cap = cap_inv @ lug_anchors[side]
        theta_start = math.atan2(lug_cap.y, lug_cap.x)
        # End at center back (+Y, pi/2) with a slight overlap
        theta_end = math.pi * 0.5 - side * 0.06
        if side > 0 and theta_end < theta_start:
            theta_end += math.tau
        if side < 0 and theta_end > theta_start:
            theta_end -= math.tau

        z_start = max(0.010, min(0.056, lug_cap.z))
        z_end = 0.010  # sits snugly along center of headband at the rear

        n_steps = 28
        centers = []
        normals = []
        for i in range(n_steps + 1):
            t = i / n_steps
            theta = theta_start + (theta_end - theta_start) * t
            # Smooth S-curve descending from hinge lug down onto the headband line
            smooth_t = t * t * (3.0 - 2.0 * t)
            z_c = z_start + (z_end - z_start) * smooth_t
            extra = 0.0042 + (0.0016 if (side > 0 and t > 0.84) else 0.0)
            p_surf = _cap_strap_surface_point(theta, z_c, extra_r=extra)
            # Blend first 3 steps cleanly to the hinge lug pin
            if i < 4:
                blend = (4 - i) / 4.0
                p_surf = p_surf.lerp(lug_anchors[side], blend * blend * 0.85)
            centers.append(p_surf)
            rad_dir = (CAP_MAT.to_3x3() @ Vector((math.cos(theta), math.sin(theta), 0.0))).normalized()
            normals.append(rad_dir)

        rings = []
        for i in range(n_steps + 1):
            c = centers[i]
            n_out = normals[i]
            up_dir = (CAP_MAT.to_3x3() @ Vector((0.0, 0.0, 1.0))).normalized()
            ring = [bm_straps.verts.new(c + n_out * dr + up_dir * dz) for dr, dz in sec_loop]
            rings.append(ring)

        for i in range(n_steps):
            r0, r1 = rings[i], rings[i + 1]
            for j in range(n_sec):
                nj = (j + 1) % n_sec
                bm_straps.faces.new((r0[j], r0[nj], r1[nj], r1[j]))
        bm_straps.faces.new(list(reversed(rings[0])))
        bm_straps.faces.new(rings[-1])

        # Refined gold edge stitching dashes along the top and bottom borders of each strap
        up_dir = (CAP_MAT.to_3x3() @ Vector((0.0, 0.0, 1.0))).normalized()
        for dz_s in (-strap_h * 0.72, strap_h * 0.72):
            for i in range(2, n_steps - 1, 2):
                p0 = centers[i] + normals[i] * (strap_t + 0.00045) + up_dir * dz_s
                p1 = centers[i + 1] + normals[i + 1] * (strap_t + 0.00045) + up_dir * dz_s
                _append_bm(bm_stitches, bm_capsule(p0, p1, 0.00065, segments=6, rings=2))

        # Ornate framed brass slider buckle seated flush near each temple (strictly right-handed frame)
        b_idx = 11
        b_pos = centers[b_idx] + normals[b_idx] * (strap_t * 0.5)
        b_tan = (centers[b_idx + 1] - centers[b_idx - 1]).normalized()
        b_norm = normals[b_idx].normalized()
        b_up = b_norm.cross(b_tan).normalized()
        if b_up.z < 0.0:
            b_tan = -b_tan
            b_up = b_norm.cross(b_tan).normalized()
        b_norm = b_tan.cross(b_up).normalized()
        b_rot = Matrix((b_norm, b_tan, b_up)).transposed().to_4x4()
        b_mat = Matrix.Translation(b_pos) @ b_rot
        _append_bm(bm_buckles, _bm_slider_buckle(height=strap_h * 2.45, width=0.019), b_mat)

    # Rear center overlapping strap keeper clip at +Y
    back_pos = _cap_strap_surface_point(math.pi * 0.5, 0.010, extra_r=0.0062)
    back_rot = Matrix((Vector((0.0, 1.0, 0.0)), Vector((-1.0, 0.0, 0.0)), Vector((0.0, 0.0, 1.0)))).transposed().to_4x4()
    _append_bm(
        bm_buckles,
        _bm_slider_buckle(height=strap_h * 2.50, width=0.021),
        Matrix.Translation(back_pos) @ back_rot,
    )

    add_mesh("Goggles_Straps", bm_straps, col, mats["dark_leather"], parent=head_rig, smooth=True)
    add_mesh("Goggles_Strap_Buckles", bm_buckles, col, mats["brass"], parent=head_rig, smooth=True)
    add_mesh("Goggles_Strap_Stitches", bm_stitches, col, mats["stitch_gold"], parent=head_rig, smooth=True)


def _bm_slider_buckle(height=0.031, width=0.019):
    """Creates a chunky beveled brass strap slider buckle (local +X points outward)."""
    bm = bmesh.new()
    bar_t = 0.0044
    bar_w = 0.0039
    hy = width * 0.5
    hz = height * 0.5
    # Top and bottom rails
    for sz in (-hz, hz):
        _append_bm(
            bm,
            bm_box(bar_t, width + bar_w * 0.8, bar_w, bevel=0.0009, bevel_segments=2),
            Matrix.Translation((0.0010, 0.0, sz)),
        )
    # Left, center divider, and right bars
    for sy in (-hy, 0.0, hy):
        _append_bm(
            bm,
            bm_box(bar_t * 1.15 if sy == 0.0 else bar_t, bar_w, height + bar_w * 0.6, bevel=0.0009, bevel_segments=2),
            Matrix.Translation((0.0015 if sy == 0.0 else 0.0010, sy, 0.0)),
        )
    # Tiny raised pin stud on the center bar
    _append_bm(
        bm,
        bm_sphere(0.0022, segments=10, rings=7),
        Matrix.Translation((0.0039, 0.0, 0.0)),
    )
    return bm


def build(col, anchors, mats) -> dict:
    """Builds the 8-panel leather newsboy cap and ornate brass goggles under `anchors['head_rig']`."""
    head_rig = anchors["head_rig"]
    _build_newsboy_cap(col, head_rig, mats)
    _build_goggles(col, head_rig, mats)
    return {}
