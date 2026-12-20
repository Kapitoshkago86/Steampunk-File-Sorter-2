"""Detailed steampunk bib pocket with authentic dashed stitching, copper rivets & washers,
Victorian corner filigree, and curved 3D raised metallic copper embroidery ("Яковлев Антон").
"""

import math
import os
import bmesh
import bpy
from mathutils import Matrix, Vector

from .common import add_mesh, bm_cylinder, bm_sphere, bm_tube_along_points

FONT_CANDIDATES = (
    r"C:\Windows\Fonts\segoescb.ttf",  # Segoe Script Bold — flowing hand-embroidered script
    r"C:\Windows\Fonts\palabi.ttf",    # Palatino Linotype Bold Italic — Victorian serif
    r"C:\Windows\Fonts\georgiaz.ttf",  # Georgia Bold Italic — classic serif fallback
    r"C:\Windows\Fonts\timesbi.ttf",   # Times New Roman Bold Italic fallback
)

POCKET_X_HALF = 0.083
POCKET_Z_BOT = 0.198
POCKET_Z_TOP = 0.314
POCKET_BASE_OFF = 0.0100
POCKET_THICK = 0.0088


def _lerp(a, b, t):
    return a + (b - a) * t


def _pocket_puff(x, z):
    """Subtle organic puffed fullness in the center of the stitched canvas pocket."""
    u = max(0.0, min(1.0, (x + POCKET_X_HALF) / (2.0 * POCKET_X_HALF)))
    v = max(0.0, min(1.0, (z - POCKET_Z_BOT) / (POCKET_Z_TOP - POCKET_Z_BOT)))
    return 0.0028 * math.sin(u * math.pi) * math.sin(v * math.pi)


def _pocket_surface_pt(shirt_pt_fn, x, z, extra_offset=0.0):
    """Returns (point, outward_normal) right on the front outer face of the puffed pocket."""
    off = POCKET_BASE_OFF + POCKET_THICK + _pocket_puff(x, z) + extra_offset
    return shirt_pt_fn(x, z, offset=off, front=True)


def _merge_bm(dst, src, mat_xf=None):
    if mat_xf is not None:
        bmesh.ops.transform(src, matrix=mat_xf, verts=src.verts)
    vmap = {v: dst.verts.new(v.co) for v in src.verts}
    for f in src.faces:
        try:
            dst.faces.new([vmap[v] for v in f.verts])
        except ValueError:
            pass
    src.free()


def _add_dashed_stitches_along(bm_dst, pts, dash_len=0.0046, gap_len=0.0022, radius=0.00088):
    """Appends individual raised rounded thread-stitch capsules along a 3D polyline."""
    if len(pts) < 2:
        return
    # Resample polyline by arc length
    cum = [0.0]
    for i in range(1, len(pts)):
        cum.append(cum[-1] + (pts[i] - pts[i - 1]).length)
    total = cum[-1]
    if total < 1e-4:
        return

    def _sample(dist):
        d = max(0.0, min(total, dist))
        for i in range(len(cum) - 1):
            if cum[i + 1] >= d:
                seg = max(cum[i + 1] - cum[i], 1e-6)
                t = (d - cum[i]) / seg
                return pts[i].lerp(pts[i + 1], t)
        return pts[-1]

    step = dash_len + gap_len
    s = 0.0
    while s + dash_len * 0.45 < total:
        s0 = s
        s1 = min(total, s + dash_len)
        sm = 0.5 * (s0 + s1)
        p0, pm, p1 = _sample(s0), _sample(sm), _sample(s1)
        bm_s = bm_tube_along_points(
            [p0, pm, p1],
            [radius * 0.85, radius * 1.08, radius * 0.85],
            segments=7,
            cap_ends=True,
            round_caps=True,
            cap_rings=2,
        )
        _merge_bm(bm_dst, bm_s)
        s += step


def _load_cyrillic_font():
    for fp in FONT_CANDIDATES:
        if os.path.isfile(fp):
            try:
                return bpy.data.fonts.load(fp, check_existing=True)
            except Exception:
                continue
    return None


def _build_curved_embroidery_text(col, parent, mats, shirt_pt_fn):
    """Generates raised beveled 3D copper embroidery letters ('Яковлев\\nАнтон')
    projected vertex-by-vertex onto the exact curved, puffed front surface of the pocket.
    """
    curve_data = bpy.data.curves.new(name="_Tmp_Pocket_TextCurve", type="FONT")
    curve_data.body = "Яковлев\nАнтон"
    curve_data.align_x = "CENTER"
    curve_data.align_y = "CENTER"
    curve_data.size = 0.028
    curve_data.space_line = 0.98
    curve_data.space_character = 1.02
    curve_data.extrude = 0.0014
    curve_data.bevel_depth = 0.00105
    curve_data.bevel_resolution = 4
    curve_data.resolution_u = 10

    fnt = _load_cyrillic_font()
    if fnt is not None:
        curve_data.font = fnt

    tmp_obj = bpy.data.objects.new("_Tmp_Pocket_TextObj", curve_data)
    bpy.context.scene.collection.objects.link(tmp_obj)

    depsgraph = bpy.context.evaluated_depsgraph_get()
    depsgraph.update()
    eval_obj = tmp_obj.evaluated_get(depsgraph)
    raw_mesh = bpy.data.meshes.new_from_object(eval_obj)

    # Clean up temporary curve object immediately
    bpy.context.scene.collection.objects.unlink(tmp_obj)
    bpy.data.objects.remove(tmp_obj)
    bpy.data.curves.remove(curve_data)

    if len(raw_mesh.vertices) == 0:
        bpy.data.meshes.remove(raw_mesh)
        return None

    # Measure flat glyph bounds (X = left->right, Y = bottom->top, Z = back->front depth)
    xs = [v.co.x for v in raw_mesh.vertices]
    ys = [v.co.y for v in raw_mesh.vertices]
    zs = [v.co.z for v in raw_mesh.vertices]
    min_x, max_x = min(xs), max(xs)
    min_y, max_y = min(ys), max(ys)
    min_z, max_z = min(zs), max(zs)

    cx = 0.5 * (min_x + max_x)
    cy = 0.5 * (min_y + max_y)
    span_x = max(max_x - min_x, 1e-5)
    span_y = max(max_y - min_y, 1e-5)

    # Fit cleanly inside inner copper embroidery frame (X in [-0.060, +0.060], Z in [0.230, 0.294])
    target_w = 0.118
    target_h = 0.060
    s_xy = min(target_w / span_x, target_h / span_y)
    # Keep plump embroidery thickness independent of XY scale
    z_center = 0.2625
    depth_scale = 1.0
    embed = 0.00055

    # Project every vertex cleanly onto the curved, puffed pocket surface (det = +1, non-mirrored!)
    for v in raw_mesh.vertices:
        px = (v.co.x - cx) * s_xy
        pz = z_center + (v.co.y - cy) * s_xy
        d_out = (v.co.z - min_z) * depth_scale - embed
        surf_pt, surf_nrm = _pocket_surface_pt(shirt_pt_fn, px, pz, extra_offset=0.0)
        v.co = surf_pt + surf_nrm * d_out

    # Clean normals & smooth shading
    bm = bmesh.new()
    bm.from_mesh(raw_mesh)
    bpy.data.meshes.remove(raw_mesh)
    bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))

    mat_emb = mats.get("copper_embroidery", mats["copper"])
    return add_mesh(
        "Pocket_Embroidery_Name",
        bm,
        col,
        mat_emb,
        parent=parent,
        smooth=True,
        auto_recalc=False,
    )


def _build_puffed_pocket_panel(shirt_pt_fn):
    """Builds a supple, subtly puffed bevel-edged canvas pocket panel."""
    u_steps, v_steps = 18, 12
    front_grid, back_grid = [], []
    for iv in range(v_steps + 1):
        v = iv / v_steps
        f_row, b_row = [], []
        for iu in range(u_steps + 1):
            u = iu / u_steps
            x = _lerp(-POCKET_X_HALF, POCKET_X_HALF, u)
            corner_lift = 0.0
            if v < 0.20:
                t_b = 1.0 - v / 0.20
                ex = abs(u - 0.5) * 2.0
                if ex > 0.70:
                    corner_lift = 0.010 * ((ex - 0.70) / 0.30) ** 1.8 * t_b
            z = _lerp(POCKET_Z_BOT, POCKET_Z_TOP, v) + corner_lift
            pt, nrm = shirt_pt_fn(x, z, offset=POCKET_BASE_OFF, front=True)
            puff = _pocket_puff(x, z)
            # Soft taper near the perimeter for natural stitched-down canvas edge
            edge_d = min(u, 1.0 - u, v, 1.0 - v)
            taper = 1.0 if edge_d >= 0.09 else (0.76 + 0.24 * math.sin((edge_d / 0.09) * (math.pi * 0.5)))
            b_row.append(pt - nrm * 0.0024)
            f_row.append(pt + nrm * (POCKET_THICK * taper + puff))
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
    sharp = [e for e in bm.edges if len(e.link_faces) == 2 and e.calc_face_angle(0.0) > 0.80]
    if sharp:
        bmesh.ops.bevel(bm, geom=sharp, offset=0.0018, segments=2, affect="EDGES", clamp_overlap=True)
    return bm


def _add_copper_filigree_and_frame(col, parent, mats, shirt_pt_fn):
    """Adds Victorian copper corner flourishes, decorative underline scroll, and stitched copper border."""
    mat_emb = mats.get("copper_embroidery", mats["copper"])
    bm_cop = bmesh.new()

    # 1. Inner ornamental dashed copper embroidery frame around the name
    fx = 0.0675
    fz_bot, fz_top = 0.211, 0.296
    ch = 0.0065  # Cut Victorian beveled corners on inner frame
    frame_xz = [
        (-fx + ch, fz_bot),
        (fx - ch, fz_bot),
        (fx, fz_bot + ch),
        (fx, fz_top - ch),
        (fx - ch, fz_top),
        (-fx + ch, fz_top),
        (-fx, fz_top - ch),
        (-fx, fz_bot + ch),
        (-fx + ch, fz_bot),
    ]
    for i in range(len(frame_xz) - 1):
        x0, z0 = frame_xz[i]
        x1, z1 = frame_xz[i + 1]
        steps = max(4, int(math.hypot(x1 - x0, z1 - z0) / 0.005))
        seg_pts = [
            _pocket_surface_pt(shirt_pt_fn, _lerp(x0, x1, k / steps), _lerp(z0, z1, k / steps), extra_offset=0.0005)[0]
            for k in range(steps + 1)
        ]
        _add_dashed_stitches_along(bm_cop, seg_pts, dash_len=0.0038, gap_len=0.0018, radius=0.00072)

    # 2. Delicate Victorian corner scroll curls inside all 4 corners of the pocket
    for sx in (-1.0, 1.0):
        for sz in (-1.0, 1.0):
            cx_c = sx * 0.0585
            cz_c = 0.2535 + sz * 0.0365
            curl_pts = []
            for k in range(10):
                t = k / 9.0
                ang = t * math.pi * 1.45
                r = 0.0060 * (1.0 - 0.55 * t)
                px = cx_c - sx * (0.002 + r * math.cos(ang))
                pz = cz_c - sz * (0.002 + r * math.sin(ang))
                curl_pts.append(_pocket_surface_pt(shirt_pt_fn, px, pz, extra_offset=0.0008)[0])
            radii = [0.00055 + 0.00055 * math.sin((k / 9.0) * math.pi) for k in range(10)]
            bm_c = bm_tube_along_points(curl_pts, radii, segments=7, cap_ends=True, round_caps=True, cap_rings=2)
            _merge_bm(bm_cop, bm_c)

    # 3. Graceful centered Victorian copper flourish scroll beneath "Антон" (Z ≈ 0.221)
    for sx in (-1.0, 1.0):
        scroll_pts = []
        for k in range(13):
            t = k / 12.0
            px = sx * (0.0055 + 0.041 * t)
            pz = 0.2225 + 0.0032 * math.sin(t * math.pi * 1.65) - 0.0014 * (t ** 2)
            scroll_pts.append(_pocket_surface_pt(shirt_pt_fn, px, pz, extra_offset=0.0009)[0])
        radii = [0.00055 + 0.00065 * math.sin((k / 12.0) * math.pi) for k in range(13)]
        bm_sc = bm_tube_along_points(scroll_pts, radii, segments=8, cap_ends=True, round_caps=True, cap_rings=2)
        _merge_bm(bm_cop, bm_sc)

    # Small central copper diamond/bead accent on the flourish line
    c_pt, c_nrm = _pocket_surface_pt(shirt_pt_fn, 0.0, 0.2225, extra_offset=0.0010)
    bm_gem = bm_sphere(0.0024, segments=10, rings=8, scale=(1.2, 1.2, 0.65))
    _merge_bm(bm_cop, bm_gem, Matrix.Translation(c_pt) @ Vector((0, 0, 1)).rotation_difference(c_nrm).to_matrix().to_4x4())

    add_mesh("Pocket_Embroidery_Filigree", bm_cop, col, mat_emb, parent=parent, smooth=True)


def build_pocket(col, parent, mats, shirt_pt_fn, curved_panel_fn, basis_from_normal_fn):
    """Builds the upgraded steampunk bib pocket with authentic stitching, copper rivets,
    Victorian filigree, and curved 3D raised copper embroidery ('Яковлев Антон').
    """
    # 1. Supple puffed canvas pocket body
    bm_pocket = _build_puffed_pocket_panel(shirt_pt_fn)
    add_mesh("Overalls_Bib_Pocket", bm_pocket, col, mats["overalls_charcoal"], parent=parent, smooth=True)

    # 2. Recessed dark inner opening shadow slit tucked behind top hem lip
    bm_open = curved_panel_fn(
        lambda u, v: (_lerp(-0.076, 0.076, u), _lerp(0.309, 0.3175, v), True),
        u_steps=14,
        v_steps=2,
        base_offset=0.0110,
        thickness=0.0046,
        corner_radius=0.04,
        bevel_edge=0.0008,
    )
    add_mesh("Overalls_Bib_PocketOpening", bm_open, col, mats["boot_sole"], parent=parent, smooth=True)

    # 3. Thick folded top hem welt lip
    bm_flap = curved_panel_fn(
        lambda u, v: (_lerp(-0.085, 0.085, u), _lerp(0.300, 0.318, v), True),
        u_steps=16,
        v_steps=4,
        base_offset=0.0156,
        thickness=0.0066,
        corner_radius=0.10,
        bevel_edge=0.0018,
    )
    add_mesh("Overalls_Bib_PocketLip", bm_flap, col, mats["overalls_charcoal"], parent=parent, smooth=True)

    # 4. Authentic dashed double-needle canvas perimeter stitches + lip stitch + bar-tacks
    bm_st = bmesh.new()
    # Outer perimeter path (left side -> chamfered bottom -> right side)
    out_edges = [
        [(-0.0765, _lerp(0.299, 0.212, k / 12.0)) for k in range(13)],
        [(_lerp(-0.0755, -0.068, k / 3.0), _lerp(0.211, 0.2035, k / 3.0)) for k in range(4)],
        [(_lerp(-0.067, 0.067, k / 18.0), 0.2035) for k in range(19)],
        [(_lerp(0.068, 0.0755, k / 3.0), _lerp(0.2035, 0.211, k / 3.0)) for k in range(4)],
        [(0.0765, _lerp(0.212, 0.299, k / 12.0)) for k in range(13)],
    ]
    for edge in out_edges:
        pts3 = [_pocket_surface_pt(shirt_pt_fn, x, z, extra_offset=0.0005)[0] for (x, z) in edge]
        _add_dashed_stitches_along(bm_st, pts3, dash_len=0.0044, gap_len=0.0020, radius=0.00080)

    # Top folded hem lip dashed stitch row
    lip_pts = [shirt_pt_fn(_lerp(-0.079, 0.079, k / 22.0), 0.3045, offset=0.0224, front=True)[0] for k in range(23)]
    _add_dashed_stitches_along(bm_st, lip_pts, dash_len=0.0044, gap_len=0.0020, radius=0.00076)

    # Dense horizontal bar-tack reinforcement stitches under both upper corners
    for sx in (-1.0, 1.0):
        for k in range(4):
            zt = 0.2975 - k * 0.0017
            p0 = _pocket_surface_pt(shirt_pt_fn, sx * 0.070, zt, extra_offset=0.0007)[0]
            p1 = _pocket_surface_pt(shirt_pt_fn, sx * 0.0785, zt, extra_offset=0.0007)[0]
            bm_bt = bm_tube_along_points([p0, p1], 0.00072, segments=6, cap_ends=True, round_caps=True, cap_rings=2)
            _merge_bm(bm_st, bm_bt)

    add_mesh("Pocket_Stitches_Canvas", bm_st, col, mats["stitch_gold"], parent=parent, smooth=True)

    # 5. Steampunk copper rivets with brass washers at upper pocket corners
    bm_washers = bmesh.new()
    bm_rivets = bmesh.new()
    for sx in (-1.0, 1.0):
        rx = sx * 0.0735
        pt, nrm = shirt_pt_fn(rx, 0.310, offset=0.0220, front=True)
        rot_m = basis_from_normal_fn(nrm).to_4x4()
        xf = Matrix.Translation(pt) @ rot_m

        # Brass base washer ring
        bm_w = bm_cylinder(0.0062, 0.0058, 0.0018, segments=16)
        _merge_bm(bm_washers, bm_w, xf @ Matrix.Translation((0.0, 0.0, 0.0005)))

        # Domed copper rivet cap seated cleanly inside washer
        bm_r = bm_sphere(0.0043, segments=14, rings=10, scale=(1.0, 1.0, 0.65))
        _merge_bm(bm_rivets, bm_r, xf @ Matrix.Translation((0.0, 0.0, 0.0018)))

    add_mesh("Pocket_Rivet_Washers", bm_washers, col, mats["brass"], parent=parent, smooth=True)
    add_mesh("Pocket_Rivets_Copper", bm_rivets, col, mats.get("copper_embroidery", mats["copper"]), parent=parent, smooth=True)

    # 6. Ornate Victorian copper inner frame & corner filigree
    _add_copper_filigree_and_frame(col, parent, mats, shirt_pt_fn)

    # 7. Curved raised 3D copper embroidered name: "Яковлев / Антон"
    _build_curved_embroidery_text(col, parent, mats, shirt_pt_fn)
