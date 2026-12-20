"""Forged antique brass double-ended open-jaw spanner for the 3D Steampunk Gnome.

Modeled closely after assets/gnome_assistant.png.
Parented to anchors["wrench_root"] (world (-0.38, -0.095, 0.565), default_rot (0.0, -0.09, 0.0)).

Local coordinate orientation:
  +Z : toward upper massive C-jaw (Z_local +0.11..+0.29 -> Z_world ~0.67..0.85, cheek/ear height)
  -Z : toward lower C-jaw (Z_local -0.53..-0.37 -> Z_world ~0.04..0.20, ~4 cm above floor, clear of right boot)
  -Y : front face (facing camera)
  +X : toward gnome's right boot / torso side
  -X : outward (viewer's LEFT)
"""

import math
import bmesh
from mathutils import Vector

from .common import add_mesh


def _smoothstep(edge0, edge1, x):
    if edge1 == edge0:
        return 0.0
    t = max(0.0, min(1.0, (x - edge0) / (edge1 - edge0)))
    return t * t * (3.0 - 2.0 * t)


def _lerp(a, b, t):
    return a + (b - a) * t


def _eval_cubic_bezier(p0, p1, p2, p3, t):
    mt = 1.0 - t
    return (
        mt * mt * mt * p0[0] + 3.0 * mt * mt * t * p1[0] + 3.0 * mt * t * t * p2[0] + t * t * t * p3[0],
        mt * mt * mt * p0[1] + 3.0 * mt * mt * t * p1[1] + 3.0 * mt * t * t * p2[1] + t * t * t * p3[1],
    )


def _shaft_profile_params(z):
    """Returns (cx, half_w, half_y, groove_t, web_half_w) for the dead-straight forged I-beam shaft.

    Visible shaft spans Z_local = -0.39..+0.13 (buried ends extend to -0.42..+0.155
    so both ends weld seamlessly inside the thicker C-jaw backs without poking out).
    Centerline is 100% straight (cx = 0.0 everywhere).
    """
    u_grip = _smoothstep(0.0, 0.142, z)   # 0 at grip/below, 1 at upper neck
    d_grip = _smoothstep(0.0, -0.405, z)  # 0 at grip/above, 1 at lower neck

    # Beefy forged waist at fist center (Z = 0.0), flaring smoothly into both jaw necks.
    flare_up = u_grip ** 1.45
    flare_dn = d_grip ** 2.05

    # Gentle taper inside buried cap zones so hidden corners stay strictly inside solid jaw cheeks.
    tuck_up = _smoothstep(0.125, 0.155, z)
    tuck_dn = _smoothstep(-0.388, -0.420, z)

    # Width 0.052 m at grip (half_w = 0.0260), flaring smoothly into both jaw necks.
    half_w = 0.0260 + 0.0128 * flare_up + 0.0082 * flare_dn
    half_w -= 0.0095 * (tuck_up ** 1.5) + 0.0076 * (tuck_dn ** 1.5)

    # Depth 0.032 m at grip (half_y = 0.0160), flaring subtly beneath both thick jaw cheeks.
    half_y = 0.0160 + 0.0046 * flare_up + 0.0028 * flare_dn
    half_y -= 0.0020 * tuck_up + 0.0018 * tuck_dn

    # 100% dead-straight rigid spanner spine.
    cx = 0.0

    # Deep recessed dark fuller scoop groove runs between Z_local = -0.340 and Z_local = +0.085.
    f_bot = -0.340
    f_top = 0.085
    scoop_len = 0.032

    if z <= f_bot or z >= f_top:
        groove_t = 0.0
        web_hw = 0.0028
    else:
        if z < f_bot + scoop_len:
            s = (z - f_bot) / scoop_len
            arch = math.sqrt(max(0.0, 1.0 - (1.0 - s) ** 2))
            groove_t = _smoothstep(0.0, 1.0, s)
        elif z > f_top - scoop_len:
            s = (f_top - z) / scoop_len
            arch = math.sqrt(max(0.0, 1.0 - (1.0 - s) ** 2))
            groove_t = _smoothstep(0.0, 1.0, s)
        else:
            arch = 1.0
            groove_t = 1.0

        # Fuller covers ~48% of width along the grip, widening gracefully into both shoulders.
        base_web = 0.0124 + 0.0062 * flare_up + 0.0038 * flare_dn
        web_hw = max(0.0028, base_web * arch)

    return cx, half_w, half_y, groove_t, web_hw


def _build_shaft(col, parent, mats):
    """Builds a watertight multi-material beefy forged I-beam shaft (brass rails + brass_dark fuller)."""
    # Dense stations across both rounded fuller scoop ends (-0.340..-0.308 and +0.053..+0.085).
    z_stations = [
        -0.420, -0.408, -0.396, -0.388, -0.376, -0.362, -0.350, -0.340,
        -0.336, -0.332, -0.327, -0.321, -0.315, -0.308,
        -0.285, -0.250, -0.210, -0.165, -0.115, -0.060,
        0.000, 0.030, 0.053,
        0.058, 0.064, 0.069, 0.074, 0.079, 0.082, 0.085,
        0.096, 0.108, 0.120, 0.130, 0.142, 0.155,
    ]

    bm = bmesh.new()
    rings = []
    ring_groove = []

    for z in z_stations:
        cx, hw, ry, groove_t, web_hw = _shaft_profile_params(z)
        # Deeper darker recessed fuller valley (recesses to 36% half-depth for bold forged shadow).
        wy = _lerp(ry, ry * 0.36, groove_t)

        # Ensure strict monotonic ordering along X across the entire flare/scoop range.
        outer_ch = min(0.0040, hw * 0.14)
        outer_mid = outer_ch * 0.42
        rail_min_space = outer_ch + 0.0050
        max_web = max(0.0032, hw - rail_min_space - 0.0040)
        xw = min(web_hw, max_web)

        draft_w = min(0.0042, (hw - outer_ch - xw) * 0.44)
        x_ri = xw + draft_w
        x_rt = hw - outer_ch
        if x_rt < x_ri + 0.0014:
            x_rt = x_ri + 0.0014
        x_ob = hw - outer_mid
        ey = ry * 0.60
        b1 = ry * 0.14

        # 22-vertex closed cross-section (CCW in XY viewed from +Z):
        pts_xy = [
            # Front (-Y) fuller floor
            (-xw, -wy),
            (0.0, -wy),
            (xw, -wy),
            # Front-right draft slope & chamfered raised rail
            (x_ri, -ry),
            (x_rt, -ry),
            (x_ob, -ry + b1),
            (hw, -ey),
            # Right outer forged edge
            (hw, ey),
            # Back-right chamfered rail & draft slope
            (x_ob, ry - b1),
            (x_rt, ry),
            (x_ri, ry),
            # Back (+Y) fuller floor
            (xw, wy),
            (0.0, wy),
            (-xw, wy),
            # Back-left draft slope & chamfered rail
            (-x_ri, ry),
            (-x_rt, ry),
            (-x_ob, ry - b1),
            (-hw, ey),
            # Left outer forged edge
            (-hw, -ey),
            # Front-left chamfered rail & draft slope
            (-x_ob, -ry + b1),
            (-x_rt, -ry),
            (-x_ri, -ry),
        ]

        ring = [bm.verts.new((cx + px, py, z)) for (px, py) in pts_xy]
        rings.append(ring)
        ring_groove.append(groove_t)

    # Recessed fuller floor quads around the 22-vert loop:
    # front floor: edges (0->1) and (1->2)
    # back floor:  edges (11->12) and (12->13)
    dark_quad_indices = {0, 1, 11, 12}

    n_pts = len(rings[0])
    for s in range(len(rings) - 1):
        r0 = rings[s]
        r1 = rings[s + 1]
        in_fuller = (ring_groove[s] > 0.08) and (ring_groove[s + 1] > 0.08)
        for i in range(n_pts):
            ni = (i + 1) % n_pts
            f = bm.faces.new((r0[i], r0[ni], r1[ni], r1[i]))
            f.material_index = 1 if (in_fuller and i in dark_quad_indices) else 0

    # Cap buried neck ends cleanly.
    f_bot = bm.faces.new(list(reversed(rings[0])))
    f_bot.material_index = 0
    f_top = bm.faces.new(rings[-1])
    f_top.material_index = 0

    obj = add_mesh("Wrench_Shaft", bm, col, mats["brass"], parent=parent, smooth=True)
    obj.data.materials.append(mats["brass_dark"])
    return obj


def _jaw_half_stations(
    outer_r_u,
    mouth_hw,
    v_tip_in,
    v_tip_out,
    v_flat_bot,
    v_hex_bot,
    v_back,
    hex_bot_ratio=0.50,
    tip_out_pad=0.025,
    chamfer_lead=0.006,
):
    """Generates matched (inner_uv, outer_uv) pairs for the RIGHT half (u >= 0) of a C-jaw,
    ordered smoothly from the back center (u = 0) up to the jaw tip.
    """
    hex_bot_u = mouth_hw * hex_bot_ratio
    tip_in_u = mouth_hw + chamfer_lead
    tip_out_u = mouth_hw + tip_out_pad

    # Inner right-half polyline (from hex bottom center u=0 up to right jaw tip):
    inner_pts = []
    # Hex bottom center to corner (3 points)
    for k in range(3):
        t = k / 2.0
        inner_pts.append((_lerp(0.0, hex_bot_u, t), v_hex_bot))
    # Angled hex shoulder (4 segments)
    for k in range(1, 5):
        t = k / 4.0
        inner_pts.append((_lerp(hex_bot_u, mouth_hw, t), _lerp(v_hex_bot, v_flat_bot, t)))
    # Straight flat gripping face (6 segments)
    v_lead_start = v_tip_in - chamfer_lead * 1.15
    for k in range(1, 7):
        t = k / 6.0
        inner_pts.append((mouth_hw, _lerp(v_flat_bot, v_lead_start, t)))
    # Lead-in chamfer into jaw tip (2 segments)
    for k in range(1, 3):
        t = k / 2.0
        inner_pts.append((_lerp(mouth_hw, tip_in_u, t), _lerp(v_lead_start, v_tip_in, t)))

    n_pairs = len(inner_pts)

    # Outer right-half bold rounded forged cheek curve (two joined cubic Beziers):
    # Lower back arc: bottom center -> widest rounded outer cheek belly
    p0 = (0.0, v_back)
    p1 = (outer_r_u * 0.72, v_back)
    p2 = (outer_r_u * 1.02, v_back * 0.42)
    p3 = (outer_r_u, v_back * -0.16)

    # Upper cheek arc: widest belly -> sturdy rounded outer jaw tip corner
    q0 = p3
    q1 = (outer_r_u * 1.01, v_tip_in * 0.48)
    q2 = (outer_r_u * 0.86, v_tip_out * 0.86)
    q3 = (tip_out_u, v_tip_out)

    n_lower = 7
    outer_pts = []
    for k in range(n_lower):
        t = k / (n_lower - 1)
        outer_pts.append(_eval_cubic_bezier(p0, p1, p2, p3, t))
    n_upper = n_pairs - n_lower + 1
    for k in range(1, n_upper):
        t = k / (n_upper - 1)
        outer_pts.append(_eval_cubic_bezier(q0, q1, q2, q3, t))

    return list(zip(inner_pts, outer_pts))


def _transform_uv(u, v, center_xz, tilt_rad, flip_180=False):
    """Maps jaw-local (u, v) into wrench-local (x, z).
    When viewing from -Y toward +Y: +X is right, +Z is up.
    Positive `tilt_rad` rotates +Z counter-clockwise toward -X (outward).
    """
    if flip_180:
        u = -u
        v = -v
    ct = math.cos(tilt_rad)
    st = math.sin(tilt_rad)
    x = center_xz[0] + u * ct - v * st
    z = center_xz[1] + u * st + v * ct
    return x, z


def _build_open_jaw(
    name,
    col,
    parent,
    mat,
    center_xz,
    tilt_rad,
    flip_180,
    outer_r_u,
    mouth_hw,
    v_tip_in,
    v_tip_out,
    v_flat_bot,
    v_hex_bot,
    v_back,
    half_y,
    tip_out_pad,
    chamfer_lead,
):
    """Builds a heavy, bold, rounded drop-forged C-jaw using pure quad-strip topology."""
    right_pairs = _jaw_half_stations(
        outer_r_u=outer_r_u,
        mouth_hw=mouth_hw,
        v_tip_in=v_tip_in,
        v_tip_out=v_tip_out,
        v_flat_bot=v_flat_bot,
        v_hex_bot=v_hex_bot,
        v_back=v_back,
        tip_out_pad=tip_out_pad,
        chamfer_lead=chamfer_lead,
    )

    # Mirror right half to form full symmetric left-tip -> back-center -> right-tip strip.
    left_pairs = [((-ip[0], ip[1]), (-op[0], op[1])) for (ip, op) in reversed(right_pairs[1:])]
    all_pairs = left_pairs + right_pairs
    n_stat = len(all_pairs)

    bm = bmesh.new()
    rings = []

    for i, (in_uv, out_uv) in enumerate(all_pairs):
        # Normalized distance from back center (0 at back, 1 at jaw tips)
        s = abs(i - (n_stat - 1) * 0.5) / ((n_stat - 1) * 0.5)
        # Forged thickness swell: proud heavy back curve, gracefully tapered sturdy tips.
        hy = half_y * (1.06 - 0.14 * (s ** 1.4))

        ix, iz = _transform_uv(in_uv[0], in_uv[1], center_xz, tilt_rad, flip_180)
        ox, oz = _transform_uv(out_uv[0], out_uv[1], center_xz, tilt_rad, flip_180)

        dx = ox - ix
        dz = oz - iz
        length = math.hypot(dx, dz)
        if length < 1e-5:
            length = 1e-5

        # Rounded forged rim bevels carefully clamped so every support loop stays ordered.
        bo_r = min(0.0074, length * 0.24)
        bi_r = min(0.0032, length * 0.13)
        by = min(0.0068, hy * 0.29)
        bi_y = min(0.0030, hy * 0.15)
        flat_span = max(0.0, length - bo_r - bi_r)
        supp = min(0.0035, flat_span * 0.25)

        # (radial distance in [0..length], local y) — 18-vert closed profile for smooth rounded cheeks:
        prof = [
            # Inner machined gripping flat & crisp bevel
            (0.0, -hy + bi_y),
            (bi_r * 0.45, -hy + bi_y * 0.28),
            (bi_r, -hy),
            (bi_r + supp, -hy),
            # Front flat cheek support & smooth 2-step rounded forged outer rim bevel
            (length - bo_r - supp, -hy),
            (length - bo_r, -hy),
            (length - bo_r * 0.46, -hy + by * 0.18),
            (length - bo_r * 0.14, -hy + by * 0.56),
            (length, -hy + by),
            # Outer rounded brass edge thickness
            (length, hy - by),
            # Back smooth 2-step rounded forged outer rim bevel & flat cheek support
            (length - bo_r * 0.14, hy - by * 0.56),
            (length - bo_r * 0.46, hy - by * 0.18),
            (length - bo_r, hy),
            (length - bo_r - supp, hy),
            (bi_r + supp, hy),
            (bi_r, hy),
            (bi_r * 0.45, hy - bi_y * 0.28),
            (0.0, hy - bi_y),
        ]

        ring = []
        for r_dist, py in prof:
            frac = r_dist / length
            ring.append(bm.verts.new((ix + dx * frac, py, iz + dz * frac)))
        rings.append(ring)

    n_prof = len(rings[0])
    for i in range(n_stat - 1):
        r0 = rings[i]
        r1 = rings[i + 1]
        for j in range(n_prof):
            nj = (j + 1) % n_prof
            bm.faces.new((r0[j], r1[j], r1[nj], r0[nj]))

    # Slightly recessed chamfered end caps on both jaw tips so tips catch clean highlights.
    def _cap_tip(end_ring, prev_ring, reverse_cap):
        end_center = sum((v.co for v in end_ring), Vector((0.0, 0.0, 0.0))) / len(end_ring)
        prev_center = sum((v.co for v in prev_ring), Vector((0.0, 0.0, 0.0))) / len(prev_ring)
        out_dir = end_center - prev_center
        if out_dir.length > 1e-6:
            out_dir.normalize()
        else:
            out_dir = Vector((0.0, 0.0, 1.0))

        cap_ring = []
        for v in end_ring:
            p = end_center + (v.co - end_center) * 0.84 + out_dir * 0.0022
            cap_ring.append(bm.verts.new(p))

        for j in range(n_prof):
            nj = (j + 1) % n_prof
            if reverse_cap:
                bm.faces.new((end_ring[nj], end_ring[j], cap_ring[j], cap_ring[nj]))
            else:
                bm.faces.new((end_ring[j], end_ring[nj], cap_ring[nj], cap_ring[j]))

        cap_verts = list(reversed(cap_ring)) if reverse_cap else cap_ring
        bm.faces.new(cap_verts)

    _cap_tip(rings[0], rings[1], reverse_cap=True)
    _cap_tip(rings[-1], rings[-2], reverse_cap=False)

    return add_mesh(name, bm, col, mat, parent=parent, smooth=True)


def build(col, anchors, mats) -> dict:
    """Builds the giant antique brass double-ended spanner parented to anchors['wrench_root']."""
    parent = anchors["wrench_root"]

    _build_shaft(col, parent, mats)

    # Bold sculpted upper open-end C-jaw centered squarely on X_local = 0.0:
    # Z_local ~ +0.115..+0.289 -> Z_world ~ 0.678..0.854 (cheek/ear height, right alongside face)
    # Width ~0.196 m, thickness ~0.045 m, classic 18 deg CCW mouth tilt.
    _build_open_jaw(
        name="Wrench_Jaw_Upper",
        col=col,
        parent=parent,
        mat=mats["brass"],
        center_xz=(0.0, 0.194),
        tilt_rad=math.radians(18.0),
        flip_180=False,
        outer_r_u=0.0980,
        mouth_hw=0.0380,
        v_tip_in=0.083,
        v_tip_out=0.070,
        v_flat_bot=0.017,
        v_hex_bot=-0.012,
        v_back=-0.076,
        half_y=0.0225,
        tip_out_pad=0.024,
        chamfer_lead=0.006,
    )

    # Slightly smaller lower open-end C-jaw centered squarely on X_local = 0.0:
    # Z_local ~ -0.527..-0.374 -> Z_world ~ 0.040..0.193 (~4 cm floor clearance, generous boot clearance)
    # Width ~0.156 m, thickness ~0.040 m, classic 20 deg down-right mouth tilt.
    _build_open_jaw(
        name="Wrench_Jaw_Lower",
        col=col,
        parent=parent,
        mat=mats["brass"],
        center_xz=(0.0, -0.444),
        tilt_rad=math.radians(20.0),
        flip_180=True,
        outer_r_u=0.0780,
        mouth_hw=0.0300,
        v_tip_in=0.073,
        v_tip_out=0.062,
        v_flat_bot=0.015,
        v_hex_bot=-0.011,
        v_back=-0.068,
        half_y=0.0198,
        tip_out_pad=0.020,
        chamfer_lead=0.005,
    )

    return {}
