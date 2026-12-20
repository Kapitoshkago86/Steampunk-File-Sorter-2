"""Torso, olive-green work shirt, charcoal mechanic overalls, straps, brass clasps,
bib pocket, waistband belt, and animated 8-tooth spoked brass gear belt buckle.

Parented to `anchors["body_rig"]` (world `(0.0, 0.0, 0.30)`).
All coordinates below are in `body_rig` local space unless noted otherwise.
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
    bm_sphere,
    bm_tube_along_points,
    make_empty,
)
from .pocket_embroidery import build_pocket


# ---------------------------------------------------------------------------
# Parametric body surface helpers (shared by shirt, overalls, bib, belt, gear)
# ---------------------------------------------------------------------------

def _smoothstep(edge0, edge1, x):
    t = max(0.0, min(1.0, (x - edge0) / (edge1 - edge0)))
    return t * t * (3.0 - 2.0 * t)


def _lerp(a, b, t):
    return a + (b - a) * t


def _interp_profile(z, keys):
    """Piecewise smoothstep interpolation across sorted (z, tuple_vals) keys."""
    if z <= keys[0][0]:
        return keys[0][1]
    if z >= keys[-1][0]:
        return keys[-1][1]
    for i in range(len(keys) - 1):
        z0, v0 = keys[i]
        z1, v1 = keys[i + 1]
        if z0 <= z <= z1:
            t = _smoothstep(z0, z1, z)
            return tuple(_lerp(a, b, t) for a, b in zip(v0, v1))
    return keys[-1][1]


# Cross-section profile keys: (z_local, (cy, rx, ry, superellipse_power))
# Front is -Y, back is +Y. body_rig is at world Z = 0.30 (H = 1.15 m).
#   - Belt center: Z_local = 0.140 (world 0.440)
#   - Arm pivots:  (±0.205, -0.010, 0.350) (world 0.650)
#   - Bib top:     Z_local = 0.366 center dip .. 0.380 corners (world 0.666..0.680)
#   - Collar:      Z_local = 0.415..0.435 (world 0.715..0.735)
#   - Head rig:    (0.0, -0.010, 0.470) (world 0.770; beard tip world ~0.68 -> local ~0.38)
_SHIRT_PROFILE = [
    (0.115, (-0.005, 0.206, 0.150, 2.25)),
    (0.140, (-0.005, 0.212, 0.152, 2.28)),
    (0.205, (-0.006, 0.216, 0.154, 2.30)),
    (0.270, (-0.005, 0.218, 0.152, 2.34)),
    (0.315, (-0.003, 0.214, 0.146, 2.36)),
    (0.348, (0.000, 0.204, 0.138, 2.30)),
    (0.374, (0.002, 0.184, 0.126, 2.20)),
    (0.394, (0.003, 0.154, 0.114, 2.12)),
    (0.410, (0.003, 0.122, 0.100, 2.05)),
    (0.422, (0.002, 0.098, 0.088, 2.02)),
    (0.435, (0.002, 0.086, 0.078, 2.00)),
]

# Lower overalls pelvis/hips profile (Z_local = +0.010..+0.155, sturdy broad dwarf hip fullness)
# Tuned so at z=0.140, x=0.074 -> outer belt face sits near y = -0.162, gear center y = -0.168
_OVERALLS_PROFILE = [
    (0.010, (0.005, 0.194, 0.138, 2.10)),
    (0.042, (0.000, 0.216, 0.151, 2.20)),
    (0.085, (-0.003, 0.224, 0.156, 2.26)),
    (0.118, (-0.004, 0.221, 0.156, 2.27)),
    (0.140, (-0.005, 0.218, 0.156, 2.28)),
    (0.155, (-0.005, 0.219, 0.157, 2.30)),
]


def _superellipse_normal_xy(x, y_rel, rx, ry, p):
    ax = min(max(abs(x) / max(rx, 1e-5), 0.0), 1.5)
    ay = min(max(abs(y_rel) / max(ry, 1e-5), 0.0), 1.5)
    nx = math.copysign(ax ** (p - 1.0), x) / max(rx, 1e-5)
    ny = math.copysign(ay ** (p - 1.0), y_rel) / max(ry, 1e-5)
    v = Vector((nx, ny))
    if v.length < 1e-6:
        return 0.0, -1.0
    v.normalize()
    return v.x, v.y


def _superellipse_pt(theta, cy, rx, ry, p, offset=0.0):
    c, s = math.cos(theta), math.sin(theta)
    exp = 2.0 / p
    x = math.copysign(abs(c) ** exp, c) * rx
    y_rel = math.copysign(abs(s) ** exp, s) * ry
    y = cy + y_rel
    if offset != 0.0:
        nx, ny = _superellipse_normal_xy(x, y_rel, rx, ry, p)
        x += nx * offset
        y += ny * offset
    return Vector((x, y))


def _surface_pt_x(x, z, keys, offset=0.0, front=True):
    """Returns (point_3d, normal_3d) on the front (-Y) or back (+Y) superellipse surface."""
    cy, rx, ry, p = _interp_profile(z, keys)
    xc = max(-rx * 0.96, min(rx * 0.96, x))
    y_abs = (max(0.0, 1.0 - (abs(xc) / rx) ** p) ** (1.0 / p)) * ry
    y_rel = -y_abs if front else y_abs
    nx2, ny2 = _superellipse_normal_xy(xc, y_rel, rx, ry, p)

    dz = 0.004
    cy_p, rx_p, ry_p, p_p = _interp_profile(z + dz, keys)
    cy_m, rx_m, ry_m, p_m = _interp_profile(z - dz, keys)
    sgn_y = -1.0 if front else 1.0
    xp = max(-rx_p * 0.96, min(rx_p * 0.96, x))
    xm = max(-rx_m * 0.96, min(rx_m * 0.96, x))
    yp = cy_p + sgn_y * (max(0.0, 1.0 - (abs(xp) / rx_p) ** p_p) ** (1.0 / p_p)) * ry_p
    ym = cy_m + sgn_y * (max(0.0, 1.0 - (abs(xm) / rx_m) ** p_m) ** (1.0 / p_m)) * ry_m
    tan_z = Vector((0.0, yp - ym, 2.0 * dz))
    tan_x = Vector((1.0, -nx2 / ny2 if abs(ny2) > 0.08 else 0.0, 0.0))
    n = tan_z.cross(tan_x) if front else tan_x.cross(tan_z)
    n = (n if n.length >= 1e-6 else Vector((nx2, ny2, 0.0))).normalized()
    if (front and n.y > 0.0) or ((not front) and n.y < 0.0):
        n.negate()
    return Vector((xc, cy + y_rel, z)) + n * offset, n


def _shirt_pt(x, z, offset=0.0, front=True):
    return _surface_pt_x(x, z, _SHIRT_PROFILE, offset=offset, front=front)


def _overalls_pt(x, z, offset=0.0, front=True):
    return _surface_pt_x(x, z, _OVERALLS_PROFILE, offset=offset, front=front)


# ---------------------------------------------------------------------------
# Reusable bmesh builders
# ---------------------------------------------------------------------------

def _split_sharp(bm, angle_deg=42.0):
    thresh = math.radians(angle_deg)
    edges = [e for e in bm.edges if len(e.link_faces) == 2 and e.calc_face_angle(0.0) > thresh]
    if edges:
        bmesh.ops.split_edges(bm, edges=edges)


def _basis_from_normal(normal, up_hint=Vector((0.0, 0.0, 1.0))):
    """Returns a 3x3 rotation matrix whose local +Z aligns with `normal`."""
    z_axis = normal.normalized()
    if abs(z_axis.dot(up_hint)) > 0.96:
        up_hint = Vector((0.0, 1.0, 0.0))
    x_axis = up_hint.cross(z_axis).normalized()
    y_axis = z_axis.cross(x_axis).normalized()
    return Matrix((
        (x_axis.x, y_axis.x, z_axis.x),
        (x_axis.y, y_axis.y, z_axis.y),
        (x_axis.z, y_axis.z, z_axis.z),
    ))


def _bm_solid_loft(rings, close_bottom=True, close_top=True):
    bm = bmesh.new()
    bm_rings = [[bm.verts.new(p) for p in ring] for ring in rings]
    segs = len(bm_rings[0])
    for i in range(len(bm_rings) - 1):
        r0, r1 = bm_rings[i], bm_rings[i + 1]
        for s in range(segs):
            ns = (s + 1) % segs
            bm.faces.new((r0[s], r0[ns], r1[ns], r1[s]))
    if close_bottom:
        bm.faces.new(list(reversed(bm_rings[0])))
    if close_top:
        bm.faces.new(bm_rings[-1])
    return bm


def _bm_curved_panel(
    eval_fn,
    u_steps,
    v_steps,
    base_offset,
    thickness,
    corner_radius=0.0,
    bevel_edge=0.0020,
):
    front_grid, back_grid = [], []
    for iv in range(v_steps + 1):
        v = iv / v_steps
        f_row, b_row = [], []
        for iu in range(u_steps + 1):
            u = iu / u_steps
            x, z, is_front = eval_fn(u, v)
            pt, n = _shirt_pt(x, z, offset=base_offset, front=is_front)
            taper = 1.0
            if corner_radius > 0.0:
                edge_d = min(u, 1.0 - u, v, 1.0 - v)
                if edge_d < corner_radius:
                    taper = 0.78 + 0.22 * math.sin((edge_d / corner_radius) * (math.pi * 0.5))
            b_row.append(pt - n * 0.0024)
            f_row.append(pt + n * (thickness * taper))
        back_grid.append(b_row)
        front_grid.append(f_row)

    bm = bmesh.new()
    bv = [[bm.verts.new(p) for p in row] for row in back_grid]
    fv = [[bm.verts.new(p) for p in row] for row in front_grid]
    for iv in range(v_steps):
        for iu in range(u_steps):
            bm.faces.new((fv[iv][iu], fv[iv][iu + 1], fv[iv + 1][iu + 1], fv[iv + 1][iu]))
            bm.faces.new((bv[iv][iu], bv[iv + 1][iu], bv[iv + 1][iu + 1], bv[iv][iu + 1]))
    for iu in range(u_steps):
        bm.faces.new((bv[0][iu], bv[0][iu + 1], fv[0][iu + 1], fv[0][iu]))
        bm.faces.new((fv[v_steps][iu], fv[v_steps][iu + 1], bv[v_steps][iu + 1], bv[v_steps][iu]))
    for iv in range(v_steps):
        bm.faces.new((fv[iv][0], fv[iv + 1][0], bv[iv + 1][0], bv[iv][0]))
        bm.faces.new((bv[iv][u_steps], bv[iv + 1][u_steps], fv[iv + 1][u_steps], fv[iv][u_steps]))

    bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
    if bevel_edge > 0.0:
        sharp = [e for e in bm.edges if len(e.link_faces) == 2 and e.calc_face_angle(0.0) > 0.85]
        if sharp:
            bmesh.ops.bevel(
                bm, geom=sharp, offset=bevel_edge, segments=2, affect="EDGES", clamp_overlap=True,
            )
    return bm


def _bm_flat_ribbon(points, normals, width, thickness, sides=None):
    """Smooth rounded-edge fabric strap along 3D curve points using twist-free `(side, nrm)` frames."""
    hw, ht = width * 0.5, thickness * 0.5
    r_e = min(hw * 0.16, ht * 0.58)
    d = r_e * 0.28
    prof = [
        (-hw + r_e, -ht), (hw - r_e, -ht), (hw - d, -ht + d), (hw, -ht + r_e),
        (hw, ht - r_e), (hw - d, ht - d), (hw - r_e, ht), (-hw + r_e, ht),
        (-hw + d, ht - d), (-hw, ht - r_e), (-hw, -ht + r_e), (-hw + d, -ht + d),
    ]
    rings, n_pts, lat_ref = [], len(points), Vector((1.0, 0.0, 0.0))
    for i in range(n_pts):
        p = Vector(points[i])
        if sides is not None:
            side, nrm = Vector(sides[i]).normalized(), Vector(normals[i]).normalized()
        else:
            tan = (Vector(points[min(i + 1, n_pts - 1)]) - Vector(points[max(i - 1, 0)])).normalized()
            side = lat_ref - tan * lat_ref.dot(tan)
            side = Vector((0.0, 1.0, 0.0)) if side.length < 1e-6 else side.normalized()
            nrm = side.cross(tan).normalized()
            if nrm.dot(Vector(normals[i])) < 0.0:
                nrm.negate()
        rings.append([p + side * sx + nrm * sy for (sx, sy) in prof])
    bm = _bm_solid_loft(rings, close_bottom=True, close_top=True)
    bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
    return bm


def _bm_rounded_rect_frame(width, height, wire_r, corner_r=0.0045, corner_segs=4, tube_segs=10):
    hw, hh = width * 0.5, height * 0.5
    cr = min(corner_r, hw * 0.48, hh * 0.48)
    corners = [
        (hw - cr, hh - cr, 0.0),
        (-hw + cr, hh - cr, math.pi * 0.5),
        (-hw + cr, -hh + cr, math.pi),
        (hw - cr, -hh + cr, math.pi * 1.5),
    ]
    pts = []
    for cx, cz, a0 in corners:
        for k in range(corner_segs + 1):
            a = a0 + (k / corner_segs) * (math.pi * 0.5)
            pts.append(Vector((cx + cr * math.cos(a), 0.0, cz + cr * math.sin(a))))
    pts.append(pts[0].copy())
    bm = bm_tube_along_points(pts, wire_r, segments=tube_segs, cap_ends=False)
    bmesh.ops.remove_doubles(bm, verts=list(bm.verts), dist=1e-4)
    return bm


def _add_stitch_line(name, points, col, mat, parent, radius=0.00084, segs=6, closed=False):
    if closed:
        bm = bm_tube_along_points(points, radius, segments=segs, cap_ends=False)
        bmesh.ops.remove_doubles(bm, verts=list(bm.verts), dist=1e-4)
    else:
        bm = bm_tube_along_points(points, radius, segments=segs, cap_ends=True, round_caps=True, cap_rings=2)
    return add_mesh(name, bm, col, mat, parent=parent, smooth=True)


def _merge_bm(dst, src, mat_xf=None):
    if mat_xf is not None:
        bmesh.ops.transform(src, matrix=mat_xf, verts=src.verts)
    vert_map = {v: dst.verts.new(v.co) for v in src.verts}
    for f in src.faces:
        try:
            dst.faces.new([vert_map[v] for v in f.verts])
        except ValueError:
            pass
    src.free()


# ---------------------------------------------------------------------------
# Component builders
# ---------------------------------------------------------------------------

def _build_olive_shirt(col, parent, mats):
    z_levels = [
        0.125, 0.160, 0.200, 0.245, 0.285, 0.318,
        0.348, 0.372, 0.392, 0.408, 0.422, 0.435,
    ]
    segs = 36
    rings = []
    for z in z_levels:
        cy, rx, ry, p = _interp_profile(z, _SHIRT_PROFILE)
        ring = []
        for s in range(segs):
            theta = (s / segs) * math.tau
            pt2 = _superellipse_pt(theta, cy, rx, ry, p)
            side_mask = abs(math.cos(theta)) ** 1.6
            z_mask = _smoothstep(0.24, 0.32, z) * (1.0 - _smoothstep(0.378, 0.415, z))
            fold = 0.0024 * side_mask * z_mask * math.sin(z * 85.0 + theta * 2.0)
            fold += 0.0014 * z_mask * math.sin(theta * 4.0 + z * 22.0)
            nx2, ny2 = _superellipse_normal_xy(pt2.x, pt2.y - cy, rx, ry, p)
            ring.append(Vector((pt2.x + nx2 * fold, pt2.y + ny2 * fold, z)))
        rings.append(ring)

    bm_shirt = _bm_solid_loft(rings, close_bottom=True, close_top=True)
    add_mesh("Torso_Shirt", bm_shirt, col, mats["shirt_olive"], parent=parent, smooth=True)

    # Smooth rounded shoulder caps blended low into torso/sleeve seam at arm pivots (±0.205, -0.01, 0.35)
    # Inner edge stays flush inside the sloping shirt torso so zero notches poke up outside the straps.
    for side, sgn in (("R", -1.0), ("L", 1.0)):
        bm_sh = bm_ellipsoid(0.052, 0.066, 0.040, segments=20, rings=14)
        add_mesh(
            f"Shirt_ShoulderCap_{side}",
            bm_sh,
            col,
            mats["shirt_olive"],
            parent=parent,
            location=(sgn * 0.172, -0.008, 0.345),
            rotation=(0.02, sgn * 0.30, 0.0),
            smooth=True,
        )

    # Folded Henley neck collar around Z_local = 0.415..0.435 (world 0.715..0.735)
    collar_pts = []
    c_steps = 28
    for i in range(c_steps + 1):
        t = i / c_steps
        theta = -math.pi * 0.5 + 0.22 + t * (math.tau - 0.44)
        z = 0.418 + 0.012 * (0.5 + 0.5 * math.sin(theta))
        pt2 = _superellipse_pt(theta, 0.002, 0.090, 0.080, 2.02)
        collar_pts.append(Vector((pt2.x, pt2.y, z)))
    bm_collar = bm_tube_along_points(collar_pts, 0.0125, segments=12, cap_ends=True, round_caps=True)
    add_mesh("Shirt_Collar", bm_collar, col, mats["shirt_olive"], parent=parent, smooth=True)

    # Front Henley placket strip (Z_local = 0.368..0.424)
    bm_placket = _bm_curved_panel(
        lambda u, v: (_lerp(-0.018, 0.018, u), _lerp(0.368, 0.424, v), True),
        u_steps=4,
        v_steps=8,
        base_offset=-0.001,
        thickness=0.0052,
        bevel_edge=0.0013,
    )
    add_mesh("Shirt_Placket", bm_placket, col, mats["shirt_olive"], parent=parent, smooth=True)

    # Subtle placket stitch borders
    for side, xp in (("R", -0.0135), ("L", 0.0135)):
        pts = [_shirt_pt(xp, _lerp(0.371, 0.420, k / 6.0), offset=0.0046, front=True)[0] for k in range(7)]
        _add_stitch_line(f"Shirt_PlacketStitch_{side}", pts, col, mats["stitch_gold"], parent, radius=0.00062, segs=5)

    # Antique brass shirt button peeking between beard tip and bib top dip (Z_local = 0.385)
    btn_pt, btn_nrm = _shirt_pt(0.0, 0.385, offset=0.0066, front=True)
    btn_rot = _basis_from_normal(btn_nrm).to_euler()
    bm_btn = bm_cylinder(0.0078, 0.0070, 0.0046, segments=16)
    bm_rim = bm_cylinder(0.0085, 0.0085, 0.0020, segments=16)
    _merge_bm(bm_btn, bm_rim, Matrix.Translation((0.0, 0.0, 0.0016)))
    add_mesh("Shirt_Button", bm_btn, col, mats["brass"], parent=parent, location=btn_pt, rotation=btn_rot, smooth=True)


def _build_overalls_lower_and_legs(col, parent, mats):
    # Pelvis/hips span Z_local = +0.010..+0.155 (world 0.310..0.455) with sturdy dwarf hip fullness
    z_levels = [0.010, 0.026, 0.048, 0.076, 0.106, 0.132, 0.155]
    segs = 36
    rings = []
    for z in z_levels:
        cy, rx, ry, p = _interp_profile(z, _OVERALLS_PROFILE)
        ring = []
        arch_w = 1.0 - _smoothstep(0.010, 0.062, z)
        for s in range(segs):
            theta = (s / segs) * math.tau
            pt2 = _superellipse_pt(theta, cy, rx, ry, p)
            nx2, ny2 = _superellipse_normal_xy(pt2.x, pt2.y - cy, rx, ry, p)
            crease = 0.0020 * math.sin(z * 78.0 + math.cos(theta) * 2.5)
            mid_mask = 1.0 - abs(math.cos(theta)) ** 1.35
            z_adj = z + 0.022 * arch_w * mid_mask
            y_adj = pt2.y + ny2 * crease
            if arch_w > 0.0:
                y_adj *= 1.0 - 0.14 * arch_w * mid_mask
            ring.append(Vector((pt2.x + nx2 * crease, y_adj, z_adj)))
        rings.append(ring)

    bm_pelvis = _bm_solid_loft(rings, close_bottom=True, close_top=True)
    add_mesh("Overalls_Pelvis", bm_pelvis, col, mats["overalls_charcoal"], parent=parent, smooth=True)

    # Compact inner crotch gusset so no angle shows a gap between the upper thighs
    bm_gusset = bm_ellipsoid(0.058, 0.084, 0.028, segments=16, rings=10)
    add_mesh("Overalls_CrotchGusset", bm_gusset, col, mats["overalls_charcoal"], parent=parent, location=(0.0, 0.002, 0.048), smooth=True)

    # Short, chunky, baggy stout dwarf pant legs descending from Z_local=+0.055 to -0.135
    # (world 0.355..0.165), bridging cleanly into boot pant cuffs at Z_local=-0.145..-0.080, X=±0.120.
    # Full upper thighs taper gently into the cuff with a modest natural dwarf V-gap between knees.
    leg_profile = [
        # (z_local, x_abs, cy, rx, ry, inner_flat)
        (-0.135, 0.120, 0.003, 0.079, 0.084, 0.94),
        (-0.112, 0.120, 0.002, 0.082, 0.088, 0.93),
        (-0.086, 0.119, 0.001, 0.086, 0.093, 0.91),
        (-0.056, 0.118, -0.001, 0.091, 0.098, 0.90),
        (-0.024, 0.116, -0.002, 0.095, 0.104, 0.89),
        (0.008, 0.113, -0.003, 0.098, 0.109, 0.89),
        (0.032, 0.109, -0.004, 0.101, 0.114, 0.91),
        (0.055, 0.105, -0.004, 0.103, 0.117, 0.93),
    ]
    leg_segs = 30
    for side, sgn in (("R", -1.0), ("L", 1.0)):
        rings = []
        for z, x_abs, cy, rx, ry, inner_flat in leg_profile:
            cloth_zone = _smoothstep(-0.125, -0.085, z) * (1.0 - _smoothstep(0.005, 0.045, z))
            ring = []
            for s in range(leg_segs):
                theta = (s / leg_segs) * math.tau
                # Subtle organic cloth ripple baked directly into the lofted leg mesh
                ripple = 0.0030 * cloth_zone * math.sin(z * 62.0 + sgn * math.cos(theta) * 1.6)
                ripple += 0.0018 * cloth_zone * math.cos(theta * 2.0 - z * 28.0)
                x_local = math.cos(theta) * (rx + ripple)
                if sgn * x_local < 0.0:
                    x_local *= inner_flat
                y_local = math.sin(theta) * (ry + ripple)
                ring.append(Vector((sgn * x_abs + x_local, cy + y_local, z)))
            rings.append(ring)

        bm_leg = _bm_solid_loft(rings, close_bottom=True, close_top=True)
        add_mesh(f"Overalls_Leg_{side}", bm_leg, col, mats["overalls_charcoal"], parent=parent, smooth=True)

        # Subtle outer leg stitch seam
        out_pts = [Vector((sgn * (x_abs + rx * 1.004), cy, z)) for z, x_abs, cy, rx, ry, _ in leg_profile[1:-1]]
        _add_stitch_line(f"Overalls_Outseam_{side}", out_pts, col, mats["stitch_gold"], parent, radius=0.00082, segs=5)

    # Central front fly welt flap & subtle J-stitch
    fly_pts = [_overalls_pt(0.005, _lerp(0.042, 0.122, k / 7.0), offset=0.0022, front=True)[0] for k in range(8)]
    j_curve = []
    for k in range(10):
        t = k / 9.0
        zf = _lerp(0.046, 0.122, t)
        xf = -0.005 if t > 0.25 else _lerp(0.015, -0.005, t / 0.25)
        j_curve.append(_overalls_pt(xf, zf, offset=0.0034, front=True)[0])
    bm_fly = bm_tube_along_points(fly_pts, 0.0056, segments=8, cap_ends=True, round_caps=True, flatten_y=0.52)
    add_mesh("Overalls_Fly_Flap", bm_fly, col, mats["overalls_charcoal"], parent=parent, smooth=True)
    _add_stitch_line("Overalls_Fly_Stitch", j_curve, col, mats["stitch_gold"], parent, radius=0.00078, segs=5)

    # Curved front hip pocket seams
    for side, sgn in (("R", -1.0), ("L", 1.0)):
        lip_pts, st_pts = [], []
        for k in range(9):
            t = k / 8.0
            xp = sgn * _lerp(0.090, 0.194, t)
            zp = _lerp(0.115, 0.060, t ** 0.85)
            lip_pts.append(_overalls_pt(xp, zp, offset=0.0022, front=True)[0])
            st_pts.append(_overalls_pt(xp, zp - 0.0065, offset=0.0026, front=True)[0])
        bm_lip = bm_tube_along_points(lip_pts, 0.0046, segments=8, cap_ends=True, round_caps=True)
        add_mesh(f"Overalls_HipPocketLip_{side}", bm_lip, col, mats["overalls_charcoal"], parent=parent, smooth=True)
        _add_stitch_line(f"Overalls_HipPocketStitch_{side}", st_pts, col, mats["stitch_gold"], parent, radius=0.00078, segs=5)


def _bib_half_width(v):
    return _lerp(0.144, 0.122, v ** 0.9)


def _bib_top_z(x):
    """Top center dip to Z_local=0.366 (world 0.666) rising to 0.380 at outer corners (world 0.680)."""
    nx = min(abs(x) / 0.122, 1.0)
    return 0.366 + 0.014 * (nx ** 1.65)


def _build_bib_and_pocket(col, parent, mats):
    # Front bib panel spanning Z_local = +0.140..+0.380 (world 0.440..0.680)
    def _bib_eval(u, v):
        hw = _bib_half_width(v)
        x = _lerp(-hw, hw, u)
        return x, _lerp(0.140, _bib_top_z(x), v), True

    bm_bib = _bm_curved_panel(
        _bib_eval, u_steps=18, v_steps=16, base_offset=0.0014, thickness=0.0098, corner_radius=0.055, bevel_edge=0.0022,
    )
    add_mesh("Overalls_Bib_Front", bm_bib, col, mats["overalls_charcoal"], parent=parent, smooth=True)

    # Subtle twin perimeter stitching on front bib
    hw_top = _bib_half_width(1.0) - 0.007
    top_pts = [_shirt_pt(_lerp(-hw_top, hw_top, k / 16.0), _bib_top_z(_lerp(-hw_top, hw_top, k / 16.0)) - 0.007, offset=0.0114, front=True)[0] for k in range(17)]
    top_pts2 = [_shirt_pt(_lerp(-hw_top + 0.004, hw_top - 0.004, k / 14.0), _bib_top_z(_lerp(-hw_top + 0.004, hw_top - 0.004, k / 14.0)) - 0.0135, offset=0.0114, front=True)[0] for k in range(15)]
    left_pts, right_pts = [], []
    for k in range(13):
        v = k / 12.0
        hw = _bib_half_width(v) - 0.0075
        left_pts.append(_shirt_pt(-hw, _lerp(0.148, _bib_top_z(-hw) - 0.007, v), offset=0.0114, front=True)[0])
        right_pts.append(_shirt_pt(hw, _lerp(0.148, _bib_top_z(hw) - 0.007, v), offset=0.0114, front=True)[0])
    _add_stitch_line("Bib_Stitch_Top", top_pts, col, mats["stitch_gold"], parent, radius=0.00086)
    _add_stitch_line("Bib_Stitch_TopInner", top_pts2, col, mats["stitch_gold"], parent, radius=0.00070)
    _add_stitch_line("Bib_Stitch_R", left_pts, col, mats["stitch_gold"], parent, radius=0.00086)
    _add_stitch_line("Bib_Stitch_L", right_pts, col, mats["stitch_gold"], parent, radius=0.00086)

    # Rear bib panel for complete 360-degree craft
    def _back_bib_eval(u, v):
        hw = _lerp(0.138, 0.108, v ** 0.85)
        x = _lerp(-hw, hw, u)
        z_top = 0.332 + 0.010 * (1.0 - (abs(x) / 0.112) ** 1.4)
        return x, _lerp(0.140, z_top, v), False

    bm_back_bib = _bm_curved_panel(
        _back_bib_eval, u_steps=16, v_steps=12, base_offset=0.0014, thickness=0.0094, corner_radius=0.055, bevel_edge=0.0020,
    )
    add_mesh("Overalls_Bib_Back", bm_back_bib, col, mats["overalls_charcoal"], parent=parent, smooth=True)

    back_top_pts = [
        _shirt_pt(_lerp(-0.102, 0.102, k / 14.0), 0.325 + 0.008 * (1.0 - (abs(_lerp(-0.102, 0.102, k / 14.0)) / 0.112) ** 1.4), offset=0.0110, front=False)[0]
        for k in range(15)
    ]
    _add_stitch_line("BibBack_Stitch_Top", back_top_pts, col, mats["stitch_gold"], parent, radius=0.00080)

    # Detailed steampunk bib pocket with copper rivets, Victorian filigree & 3D copper embroidery
    build_pocket(col, parent, mats, _shirt_pt, _bm_curved_panel, _basis_from_normal)


def _se_norm_r(x, y, cy, rx, ry, p):
    return ((abs(x) / rx) ** p + (abs(y - cy) / ry) ** p) ** (1.0 / p)


def _strap_push_needed(q, sgn, shirt_req=0.0114):
    """Outward push so `q` strictly clears `Torso_Shirt` (+6mm fold + >5mm), ShoulderCap, and Collar."""
    push = 0.0
    inside = 0.115 <= q.z <= 0.435 and _se_norm_r(q.x, q.y, *_interp_profile(q.z, _SHIRT_PROFILE)) < 1.0
    best_d = 1e9
    for k in range(55):
        zs = _lerp(0.28, 0.435, k / 54.0)
        cy, rx, ry, p = _interp_profile(zs, _SHIRT_PROFILE)
        r = _se_norm_r(q.x, q.y, cy, rx, ry, p)
        sx, sy = (q.x / r, cy + (q.y - cy) / r) if r > 1e-6 else (rx, cy)
        best_d = min(best_d, math.sqrt((q.x - sx) ** 2 + (q.y - sy) ** 2 + (q.z - zs) ** 2))
    if _se_norm_r(q.x, q.y, *_interp_profile(0.435, _SHIRT_PROFILE)) <= 1.0:
        best_d = min(best_d, abs(q.z - 0.435))
    sd_sh = -best_d if inside else best_d
    if sd_sh < shirt_req:
        push = max(push, shirt_req - sd_sh)
    if q.z <= 0.435:
        cy, rx, ry, p = _interp_profile(q.z, _SHIRT_PROFILE)
        r_out = _se_norm_r(q.x, q.y, cy, rx + shirt_req, ry + shirt_req, p)
        if r_out < 1.0:
            push = max(push, (1.0 - r_out) * max(rx, ry) + 0.001)
    # Shirt_ShoulderCap_{side} ellipsoid clearance
    px, py, pz = q.x - sgn * 0.172, q.y + 0.008, q.z - 0.345
    cy_r, sy_r = math.cos(-sgn * 0.30), math.sin(-sgn * 0.30)
    x1, z1 = cy_r * px + sy_r * pz, -sy_r * px + cy_r * pz
    cx_r, sx_r = math.cos(-0.02), math.sin(-0.02)
    y2, z2 = cx_r * py - sx_r * z1, sx_r * py + cx_r * z1
    k0 = math.sqrt((x1 / 0.052) ** 2 + (y2 / 0.066) ** 2 + (z2 / 0.040) ** 2)
    k1 = math.sqrt((x1 / 0.052 ** 2) ** 2 + (y2 / 0.066 ** 2) ** 2 + (z2 / 0.040 ** 2) ** 2) if k0 >= 1e-6 else 1.0
    sd_sc = -0.040 if k0 < 1e-6 else k0 * (k0 - 1.0) / k1
    if sd_sc < 0.0055:
        push = max(push, 0.0055 - sd_sc)
    # Shirt_Collar tube clearance (radius 0.0125)
    best_col = min(
        math.sqrt((q.x - pt2.x) ** 2 + (q.y - pt2.y) ** 2 + (q.z - (0.418 + 0.012 * (0.5 + 0.5 * math.sin(th)))) ** 2) - 0.0125
        for th in (-math.pi * 0.5 + 0.22 + (i / 43.0) * (math.tau - 0.44) for i in range(44))
        for pt2 in (_superellipse_pt(th, 0.002, 0.090, 0.080, 2.02),)
    )
    return max(push, 0.0040 - best_col) if best_col < 0.0040 else push


def _strap_frames(pts, sgn):
    """Twist-free `(tan, side, nrm)` frames: `side` lateral (`sgn*+X`), `nrm` strictly outward."""
    n, tans, sides, nrms = len(pts), [], [], []
    for i in range(n):
        u = i / (n - 1)
        tan = (pts[min(i + 1, n - 1)] - pts[max(i - 1, 0)]).normalized()
        wrap_y = 0.42 * (1.0 - _smoothstep(0.0, 0.50, u)) - 0.36 * _smoothstep(0.50, 1.0, u)
        lat = Vector((sgn * 1.0, wrap_y, -0.46 * (math.sin(math.pi * u) ** 2))).normalized()
        side = (lat - tan * lat.dot(tan)).normalized()
        tans.append(tan)
        sides.append(side)
        nrms.append((side.cross(tan) * sgn).normalized())
    return tans, sides, nrms


def _compute_strap_curve(sgn, strap_w=0.036, strap_t=0.0085):
    """Smooth 31-pt Catmull-Rom strap pushed strictly outside shirt, shoulder cap, and collar."""
    ctrl = [
        _shirt_pt(sgn * 0.104, 0.368, offset=0.0160, front=True)[0],
        _shirt_pt(sgn * 0.111, 0.394, offset=0.0165, front=True)[0],
        Vector((sgn * 0.121, -0.068, 0.421)), Vector((sgn * 0.126, 0.002, 0.431)), Vector((sgn * 0.120, 0.068, 0.419)),
        _shirt_pt(sgn * 0.105, 0.382, offset=0.0165, front=False)[0],
        _shirt_pt(sgn * 0.092, 0.326, offset=0.0160, front=False)[0],
    ]
    ext = [ctrl[0] + (ctrl[0] - ctrl[1])] + ctrl + [ctrl[-1] + (ctrl[-1] - ctrl[-2])]
    n_seg, pts = len(ctrl) - 1, []
    for k in range(31):
        s = (k / 30.0) * n_seg
        idx = min(int(s), n_seg - 1)
        t = s - idx
        p0, p1, p2, p3 = ext[idx], ext[idx + 1], ext[idx + 2], ext[idx + 3]
        pts.append((p1 * 2.0 + (p2 - p0) * t + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * (t * t) + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * (t ** 3)) * 0.5)
    for it in range(6):
        _, sides, nrms = _strap_frames(pts, sgn)
        for i in range(len(pts)):
            max_push = max(
                _strap_push_needed(pts[i] + sides[i] * (sf * strap_w) - nrms[i] * (strap_t * 0.5), sgn)
                for sf in (-0.5, -0.25, 0.0, 0.25, 0.5)
            )
            if max_push > 0.0:
                pts[i] = pts[i] + nrms[i] * max_push
        if it < 3:
            pts = [pts[0]] + [pts[i] * 0.5 + (pts[i - 1] + pts[i + 1]) * 0.25 for i in range(1, len(pts) - 1)] + [pts[-1]]
    return (pts, *_strap_frames(pts, sgn))


def _frame_basis(x_ax, y_ax, z_ax):
    return Matrix(((x_ax.x, y_ax.x, z_ax.x), (x_ax.y, y_ax.y, z_ax.y), (x_ax.z, y_ax.z, z_ax.z)))


def _build_straps_and_buckles(col, parent, mats):
    strap_w, strap_t = 0.036, 0.0085
    for side, sgn in (("R", -1.0), ("L", 1.0)):
        pts, tans, sides, nrms = _compute_strap_curve(sgn, strap_w=strap_w, strap_t=strap_t)
        bm_strap = _bm_flat_ribbon(pts, nrms, width=strap_w, thickness=strap_t, sides=[sv * sgn for sv in sides])
        add_mesh(f"Overalls_Strap_{side}", bm_strap, col, mats["overalls_charcoal"], parent=parent, smooth=True)
        for e_side, e_sgn in (("In", -1.0), ("Out", 1.0)):
            s_pts = [pts[i] + sides[i] * (e_sgn * (strap_w * 0.38)) + nrms[i] * (strap_t * 0.52) for i in range(len(pts))]
            _add_stitch_line(f"Strap_Stitch_{side}_{e_side}", s_pts, col, mats["stitch_gold"], parent, radius=0.00074, segs=5)
        tab_pt, tab_nrm = _shirt_pt(sgn * 0.104, 0.367, offset=0.0124, front=True)
        add_mesh(f"Bib_CornerTab_{side}", bm_box(0.032, 0.034, 0.009, bevel=0.0022, bevel_segments=2), col, mats["overalls_charcoal"], parent=parent, location=tab_pt, rotation=_basis_from_normal(tab_nrm).to_euler(), smooth=True)
        btn_pt, btn_nrm = _shirt_pt(sgn * 0.104, 0.362, offset=0.0178, front=True)
        btn_rot = _basis_from_normal(btn_nrm).to_euler()
        add_mesh(f"Bib_ButtonRing_{side}", bm_cylinder(0.0118, 0.0112, 0.0040, segments=20), col, mats["brass_dark"], parent=parent, location=btn_pt, rotation=btn_rot, smooth=True)
        add_mesh(f"Bib_ButtonStud_{side}", bm_sphere(0.0098, segments=18, rings=10, scale=(1.0, 1.0, 0.56)), col, mats["brass"], parent=parent, location=btn_pt + btn_nrm * 0.0020, rotation=btn_rot, smooth=True)
        clasp_pt = pts[0] - tans[0] * 0.001 + nrms[0] * (strap_t * 0.24)
        clasp_rot = _frame_basis(sides[0] * sgn, -nrms[0], tans[0]).to_euler()
        add_mesh(f"Bib_BrassClasp_{side}", _bm_rounded_rect_frame(0.042, 0.030, wire_r=0.0033, corner_r=0.005), col, mats["brass"], parent=parent, location=clasp_pt, rotation=clasp_rot, smooth=True)
        idx_adj = 4
        sld_pt = pts[idx_adj] + nrms[idx_adj] * (strap_t * 0.28)
        sld_rot = _frame_basis(sides[idx_adj] * sgn, -nrms[idx_adj], tans[idx_adj]).to_euler()
        bm_slider = _bm_rounded_rect_frame(0.043, 0.019, wire_r=0.0028, corner_r=0.003)
        _merge_bm(bm_slider, bm_cylinder(0.0024, 0.0024, 0.041, segments=10), Matrix.Translation((0.0, -0.0020, 0.0)) @ Matrix.Rotation(math.pi * 0.5, 4, "Y"))
        add_mesh(f"Strap_Adjuster_{side}", bm_slider, col, mats["brass"], parent=parent, location=sld_pt, rotation=sld_rot, smooth=True)
        rr_pt = pts[-1] + nrms[-1] * (strap_t * 0.48)
        add_mesh(f"BibBack_Rivet_{side}", bm_sphere(0.0068, segments=14, rings=8, scale=(1.0, 1.0, 0.55)), col, mats["brass"], parent=parent, location=rr_pt, rotation=_basis_from_normal(nrms[-1]).to_euler(), smooth=True)


def _build_belt_and_gear(col, parent, mats):
    # Raised charcoal waistband belt centered at Z_local = +0.140 (world 0.440)
    segs = 44
    belt_layers = [
        (0.118, 0.0000),
        (0.124, 0.0072),
        (0.156, 0.0072),
        (0.162, 0.0000),
    ]
    rings = []
    for z, off in belt_layers:
        cy, rx, ry, p = _interp_profile(z, _OVERALLS_PROFILE)
        rings.append([Vector((*_superellipse_pt((s / segs) * math.tau, cy, rx, ry, p, offset=off), z)) for s in range(segs)])
    add_mesh("Overalls_Belt", _bm_solid_loft(rings, close_bottom=True, close_top=True), col, mats["overalls_charcoal"], parent=parent, smooth=True)

    # Subtle twin stitch lines along top & bottom edges of belt
    for lbl, zs in (("Top", 0.1552), ("Bot", 0.1248)):
        cy, rx, ry, p = _interp_profile(zs, _OVERALLS_PROFILE)
        s_pts = [Vector((*_superellipse_pt((s / segs) * math.tau, cy, rx, ry, p, offset=0.0076), zs)) for s in range(segs + 1)]
        _add_stitch_line(f"Belt_Stitch_{lbl}", s_pts, col, mats["stitch_gold"], parent, radius=0.00078, segs=5, closed=True)

    # 5 vertical belt loops (clearing gear buckle at X=+0.074 front)
    loop_specs = [(-0.105, True), (-0.190, True), (0.162, True), (-0.108, False), (0.108, False)]
    for i, (lx, is_front) in enumerate(loop_specs):
        pt, nrm = _overalls_pt(lx, 0.140, offset=0.0094, front=is_front)
        rot = _basis_from_normal(nrm).to_euler()
        add_mesh(f"Belt_Loop_{i}", bm_box(0.017, 0.048, 0.0070, bevel=0.0018, bevel_segments=2), col, mats["overalls_charcoal"], parent=parent, location=pt, rotation=rot, smooth=True)
        for tag, dz in (("T", 0.018), ("B", -0.018)):
            st_pt, st_nrm = _overalls_pt(lx, 0.140 + dz, offset=0.0132, front=is_front)
            add_mesh(
                f"Belt_LoopStitch_{i}_{tag}",
                bm_box(0.012, 0.0018, 0.0016, bevel=0.0004, bevel_segments=1),
                col, mats["stitch_gold"], parent=parent, location=st_pt, rotation=_basis_from_normal(st_nrm).to_euler(), smooth=True,
            )

    # Crisp 8-tooth spoked antique brass gear belt buckle on normal-aligned pivot at (+0.074, -0.168, +0.140)
    gx, gy, gz = 0.074, -0.168, 0.140
    _, belt_nrm = _overalls_pt(gx, gz, offset=0.0072, front=True)
    gear_pivot = make_empty(
        "Belt_Gear_Pivot",
        col,
        parent=parent,
        location=(gx, gy, gz),
        rotation=_basis_from_normal(belt_nrm).to_euler(),
        size=0.055,
    )

    # Dark-brass mounting backplate washer flush against belt surface
    add_mesh("Belt_Gear_Backplate", bm_cylinder(0.024, 0.022, 0.0040, segments=22), col, mats["brass_dark"], parent=gear_pivot, location=(0.0, 0.0, -0.0062), smooth=True)

    # Animated 8-tooth spoked antique brass gear (outer_r = 0.044, rotates cleanly around pivot local Z)
    bm_g = bm_gear(
        outer_r=0.044,
        root_r=0.034,
        inner_r=0.0105,
        thickness=0.0115,
        teeth=8,
        spokes=6,
        hub_r=0.0165,
        bevel=0.0015,
    )
    _split_sharp(bm_g, angle_deg=38.0)
    belt_gear_obj = add_mesh("Belt_Gear", bm_g, col, mats["brass"], parent=gear_pivot, location=(0.0, 0.0, 0.0), rotation=(0.0, 0.0, 0.20), smooth=True)

    # Stepped copper axle & domed brass cap
    bm_axle = bm_cylinder(0.0096, 0.0088, 0.0162, segments=18)
    _split_sharp(bm_axle, angle_deg=42.0)
    add_mesh("Belt_Gear_Axle", bm_axle, col, mats["copper"], parent=gear_pivot, location=(0.0, 0.0, 0.0010), smooth=True)
    add_mesh("Belt_Gear_AxleCap", bm_sphere(0.0072, segments=16, rings=10, scale=(1.0, 1.0, 0.58)), col, mats["brass"], parent=gear_pivot, location=(0.0, 0.0, 0.0090), smooth=True)

    return belt_gear_obj


def build(col, anchors, mats) -> dict:
    """Builds the olive shirt, charcoal overalls, straps, buckles, belt, and animated gear buckle."""
    parent = anchors["body_rig"]
    _build_olive_shirt(col, parent, mats)
    _build_overalls_lower_and_legs(col, parent, mats)
    _build_bib_and_pocket(col, parent, mats)
    _build_straps_and_buckles(col, parent, mats)
    belt_gear_obj = _build_belt_and_gear(col, parent, mats)
    return {"belt_gear": belt_gear_obj}
