"""High-detail chunky laced leather ankle work boots and folded charcoal pant cuffs
for the Steampunk Gnome, modeled closely after assets/gnome_assistant.png.

Coordinate system (parented to anchors["root"] at world (0, 0, 0)):
  +Z : up (lugged boot soles rest strictly at Z = 0.000..0.028)
  -Y : front (heroic asymmetric stance: Right boot -28 deg, Left boot +8 deg)
  +X : gnome's LEFT boot (viewer's RIGHT) centered at X = +0.120
  -X : gnome's RIGHT boot (viewer's LEFT) centered at X = -0.120
Pant bridge: overalls legs descend to Z = 0.165 at X = ±0.120; folded cuffed pant
hems cover Z = 0.155..0.220 right over the low ankle boot collars (Z = 0.028..0.168)
with 5 eyelet pairs (Z ~ 0.082..0.132) and tied bow (Z ~ 0.142) cleanly below the cuff.
"""

import math
import bmesh
from mathutils import Matrix, Vector

from .common import add_mesh, bm_cylinder, bm_ellipsoid, bm_torus, bm_tube_along_points


# ---------------------------------------------------------------------------
# Smooth curve & 2D contour helpers
# ---------------------------------------------------------------------------

def _lerp(a, b, t):
    return a + (b - a) * t


def _smoothstep(edge0, edge1, x):
    if abs(edge1 - edge0) < 1e-6:
        return 0.0 if x < edge0 else 1.0
    t = max(0.0, min(1.0, (x - edge0) / (edge1 - edge0)))
    return t * t * (3.0 - 2.0 * t)


def _catmull_rom_eval(p0, p1, p2, p3, t):
    t2 = t * t
    t3 = t2 * t
    return 0.5 * (
        2.0 * p1 + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
    )


def _catmull_rom_closed(ctrl_pts, samples_per_seg=4):
    n = len(ctrl_pts)
    is_2d = len(ctrl_pts[0]) == 2
    vecs = [Vector((p[0], p[1], 0.0)) if is_2d else Vector(p) for p in ctrl_pts]
    out = []
    for i in range(n):
        p0, p1, p2, p3 = vecs[(i - 1) % n], vecs[i], vecs[(i + 1) % n], vecs[(i + 2) % n]
        for s in range(samples_per_seg):
            v = _catmull_rom_eval(p0, p1, p2, p3, s / samples_per_seg)
            out.append((v.x, v.y) if is_2d else v)
    return out


def _catmull_rom_open(ctrl_pts, samples_per_seg=4):
    vecs = [Vector(p) for p in ctrl_pts]
    n = len(vecs)
    if n < 2:
        return vecs
    out = []
    for i in range(n - 1):
        p0 = vecs[i - 1] if i > 0 else vecs[i] + (vecs[i] - vecs[i + 1])
        p1, p2 = vecs[i], vecs[i + 1]
        p3 = vecs[i + 2] if i + 2 < n else vecs[i + 1] + (vecs[i + 1] - vecs[i])
        for s in range(samples_per_seg):
            out.append(_catmull_rom_eval(p0, p1, p2, p3, s / samples_per_seg))
    out.append(vecs[-1].copy())
    return out


def _offset_loop_2d(pts, dist):
    """Offsets a CCW 2D closed polygon outward by `dist` along vertex normals."""
    n = len(pts)
    out = []
    for i in range(n):
        p_prev, p_curr, p_next = pts[(i - 1) % n], pts[i], pts[(i + 1) % n]
        tx, ty = p_next[0] - p_prev[0], p_next[1] - p_prev[1]
        ln = math.hypot(tx, ty)
        nx, ny = (0.0, 1.0) if ln < 1e-8 else (ty / ln, -tx / ln)
        out.append((p_curr[0] + nx * dist, p_curr[1] + ny * dist))
    return out


def _ensure_ccw_2d(pts):
    n = len(pts)
    area = 0.5 * sum(pts[i][0] * pts[(i + 1) % n][1] - pts[(i + 1) % n][0] * pts[i][1] for i in range(n))
    return pts if area >= 0.0 else list(reversed(pts))


def _resample_closed_by_angle(pts, n_samples, cy=0.0):
    """Re-indexes a CCW loop so index 0 points straight along -Y (front center)."""
    raw = [(math.atan2(p[0], -(p[1] - cy)), p) for p in pts]
    n = len(pts)
    start_idx = min(range(n), key=lambda i: abs(raw[i][0]))
    ordered, prev_a = [], None
    for k in range(n):
        a, p = raw[(start_idx + k) % n]
        if prev_a is not None:
            while a < prev_a:
                a += math.tau
        prev_a = a
        ordered.append((a, p))
    ordered.append((ordered[0][0] + math.tau, ordered[0][1]))

    base, out, j = ordered[0][0], [], 0
    for s in range(n_samples):
        ta = base + (s / n_samples) * math.tau
        while j < len(ordered) - 2 and ordered[j + 1][0] < ta:
            j += 1
        a0, p0 = ordered[j]
        a1, p1 = ordered[j + 1]
        u = 0.0 if abs(a1 - a0) < 1e-8 else (ta - a0) / (a1 - a0)
        out.append((_lerp(p0[0], p1[0], u), _lerp(p0[1], p1[1], u)))
    return out


def _merge_bm(dst, src):
    vmap = {v: dst.verts.new(v.co) for v in src.verts}
    for f in src.faces:
        dst.faces.new([vmap[v] for v in f.verts])
    src.free()


# ---------------------------------------------------------------------------
# Boot anatomical geometry & lugged sole (strictly Z = 0.000..0.028)
# ---------------------------------------------------------------------------

def _foot_control_points(side):
    """CCW chunky ankle work-boot base outline (toe Y=-0.144, heel Y=+0.078, ball width ~0.111)."""
    canon = [
        (0.000, -0.144), (0.034, -0.136), (0.052, -0.113), (0.058, -0.076),
        (0.050, -0.032), (0.045, 0.008),  (0.043, 0.046),  (0.030, 0.071),
        (0.000, 0.078),  (-0.030, 0.071), (-0.042, 0.046), (-0.037, 0.008),
        (-0.044, -0.034), (-0.053, -0.074), (-0.049, -0.113), (-0.033, -0.136),
    ]
    pts = canon if side >= 0 else [(-x, y) for (x, y) in canon]
    return _ensure_ccw_2d(pts)


def _sole_z_top(y):
    """Upper surface of sole strictly within Z = 0.026 (forefoot) to 0.028 (heel)."""
    return _lerp(0.026, 0.028, _smoothstep(-0.014, 0.016, y))


def _slice_loop_y_range(loop_2d, y_min=None, y_max=None):
    def clip_half(pts, fn):
        if not pts:
            return []
        out, n = [], len(pts)
        for i in range(n):
            a, b = pts[i], pts[(i + 1) % n]
            fa, fb = fn(a), fn(b)
            if fa >= 0.0:
                out.append(a)
                if fb < 0.0:
                    t = fa / (fa - fb)
                    out.append((_lerp(a[0], b[0], t), _lerp(a[1], b[1], t)))
            elif fb >= 0.0:
                t = fa / (fa - fb)
                out.append((_lerp(a[0], b[0], t), _lerp(a[1], b[1], t)))
        return out

    res = list(loop_2d)
    if y_min is not None:
        res = clip_half(res, lambda p: p[1] - y_min)
    if y_max is not None:
        res = clip_half(res, lambda p: y_max - p[1])
    return _ensure_ccw_2d(res)


def _add_extruded_slab(bm, loop_2d, z_layers, bevel_scales=None):
    n = len(loop_2d)
    if n < 3:
        return
    bevel_scales = bevel_scales or [0.0] * len(z_layers)
    rings = []
    for z_spec, off in zip(z_layers, bevel_scales):
        lpts = loop_2d if abs(off) < 1e-6 else _offset_loop_2d(loop_2d, off)
        rings.append([
            bm.verts.new((x, y, max(0.0, min(0.028, z_spec(x, y) if callable(z_spec) else float(z_spec)))))
            for x, y in lpts
        ])
    for k in range(len(rings) - 1):
        r0, r1 = rings[k], rings[k + 1]
        for i in range(n):
            ni = (i + 1) % n
            bm.faces.new((r0[i], r0[ni], r1[ni], r1[i]))
    bm.faces.new(list(reversed(rings[0])))
    bm.faces.new(rings[-1])


def _add_tread_lug(bm, pos, tangent_xy, radial_xy, width, depth, z0, z1):
    tx, ty = tangent_xy
    rx, ry = radial_xy
    mat = Matrix.Translation((pos[0], pos[1], 0.5 * (z0 + z1))) @ Matrix((
        (tx, rx, 0.0, 0.0), (ty, ry, 0.0, 0.0), (0.0, 0.0, 1.0, 0.0), (0.0, 0.0, 0.0, 1.0)
    ))
    hw0, hw1, hd0, hd1, hz = width * 0.50, width * 0.42, depth * 0.50, depth * 0.36, max(0.002, z1 - z0) * 0.5
    local = [
        (-hw0, -hd0, -hz), (hw0, -hd0, -hz), (hw0, hd0, -hz), (-hw0, hd0, -hz),
        (-hw1, -hd1, hz),  (hw1, -hd1, hz),  (hw1, hd1, hz),  (-hw1, hd1, hz),
    ]
    v = [bm.verts.new(mat @ Vector(p)) for p in local]
    for vv in v:
        if vv.co.z < 0.0:
            vv.co.z = 0.0
    for quad in ((3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
        bm.faces.new([v[idx] for idx in quad])


def _add_edge_lugs(bm, loop_2d, y_filter, ref_y, min_seg, lug_max_w, z_top, push):
    n = len(loop_2d)
    for i in range(n):
        if i % 2 != 0:
            continue
        p0, p1 = loop_2d[i], loop_2d[(i + 1) % n]
        mx, my = 0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])
        if not y_filter(my):
            continue
        dx, dy = p1[0] - p0[0], p1[1] - p0[1]
        seg_len = math.hypot(dx, dy)
        if seg_len < min_seg:
            continue
        tx, ty = dx / seg_len, dy / seg_len
        rx, ry = ty, -tx
        if mx * rx + (my - ref_y) * ry < 0.0:
            rx, ry = -rx, -ry
        lug_w = max(0.010, min(lug_max_w, seg_len * 0.94))
        _add_tread_lug(bm, (mx + rx * push, my + ry * push), (tx, ty), (rx, ry), lug_w, 0.0072, 0.000, z_top)


def _build_lugged_sole(side):
    """Builds chunky lugged rubber/leather sole strictly grounded Z = 0.000..0.028."""
    bm = bmesh.new()
    ctrl = _foot_control_points(side)
    sole_loop = _resample_closed_by_angle(_offset_loop_2d(_catmull_rom_closed(ctrl, 4), 0.0066), 56, cy=-0.028)

    # Continuous midsole (forefoot Z=0.015..0.026, stepping gently through arch to heel Z=0.017..0.028)
    _add_extruded_slab(
        bm, sole_loop,
        [lambda x, y: _sole_z_top(y) - 0.011, lambda x, y: _sole_z_top(y) - 0.008,
         lambda x, y: _sole_z_top(y) - 0.002, lambda x, y: _sole_z_top(y)],
        [-0.0014, 0.0004, 0.0006, -0.0008],
    )
    # Forefoot outsole pad (Z = 0.000..0.0175)
    fore_loop = _slice_loop_y_range(sole_loop, y_min=-0.20, y_max=-0.016)
    _add_extruded_slab(bm, fore_loop, [0.000, 0.0032, 0.014, 0.0175], [-0.0018, 0.0002, 0.0003, -0.0010])

    # Distinct block heel (Y in [0.010, 0.088], Z = 0.000..0.028) leaving a crisp arch notch
    heel_loop = _offset_loop_2d(_slice_loop_y_range(sole_loop, y_min=0.010, y_max=0.12), 0.0005)
    _add_extruded_slab(bm, heel_loop, [0.000, 0.0032, 0.022, 0.028], [-0.0016, 0.0002, 0.0003, -0.0012])

    # Crisp perimeter tread lug bars + front toe bumper lug
    _add_edge_lugs(bm, fore_loop, lambda y: y <= -0.024, -0.075, 0.006, 0.017, 0.0088, 0.0016)
    _add_tread_lug(bm, (0.0, -0.151), (1.0, 0.0), (0.0, -1.0), 0.019, 0.0072, 0.000, 0.0090)
    _add_edge_lugs(bm, heel_loop, lambda y: y >= 0.016, 0.045, 0.007, 0.018, 0.0092, 0.0015)

    # Hard grounding guarantee: lowest vertex strictly at Z = 0.000, top <= 0.028
    min_z = min(v.co.z for v in bm.verts)
    for v in bm.verts:
        v.co.z = max(0.0, min(0.028, v.co.z - min_z))
    return bm


# ---------------------------------------------------------------------------
# Parametric sculpted boot upper surface (chunky toe box + low ankle shaft Z=0.024..0.167)
# ---------------------------------------------------------------------------

_UPPER_KEYS = (
    # (t, z_front, z_back, y_front, y_back, foot_blend, width_scale, puff)
    (0.00, 0.024, 0.026, -0.144, 0.078, 1.00, 1.00, 0.0000),
    (0.08, 0.035, 0.038, -0.147, 0.080, 1.00, 1.03, 0.0018),
    (0.16, 0.047, 0.051, -0.144, 0.079, 0.96, 1.03, 0.0024),
    (0.25, 0.060, 0.065, -0.134, 0.076, 0.88, 1.00, 0.0016),
    (0.34, 0.071, 0.078, -0.114, 0.072, 0.72, 0.96, 0.0006),
    (0.43, 0.082, 0.091, -0.088, 0.068, 0.46, 0.94, 0.0000),
    (0.52, 0.094, 0.104, -0.064, 0.065, 0.20, 0.95, 0.0000),
    (0.61, 0.107, 0.117, -0.050, 0.064, 0.05, 0.97, 0.0000),
    (0.70, 0.120, 0.130, -0.045, 0.065, 0.00, 1.00, 0.0000),
    (0.79, 0.134, 0.143, -0.044, 0.066, 0.00, 1.03, 0.0000),
    (0.89, 0.149, 0.156, -0.045, 0.067, 0.00, 1.06, 0.0008),
    (1.00, 0.1645, 0.1650, -0.046, 0.068, 0.00, 1.08, 0.0014),
)


def _upper_ring_spec(t):
    t = max(0.0, min(1.0, t))
    for i in range(len(_UPPER_KEYS) - 1):
        a, b = _UPPER_KEYS[i], _UPPER_KEYS[i + 1]
        if a[0] <= t <= b[0]:
            u = (t - a[0]) / max(1e-6, b[0] - a[0])
            blend = 0.65 * u + 0.35 * (u * u * (3.0 - 2.0 * u))
            return tuple(_lerp(a[k], b[k], blend) for k in range(1, len(a)))
    return _UPPER_KEYS[-1][1:]


class BootSurface:
    """Evaluates 3D points and outward normals on the sculpted leather boot upper."""

    def __init__(self, side, n_seg=48):
        self.side = side
        self.n_seg = n_seg
        dense = _catmull_rom_closed(_foot_control_points(side), 4)
        self.foot_loop = _resample_closed_by_angle(dense, n_seg, cy=-0.028)
        self.y_min = min(p[1] for p in self.foot_loop)
        self.y_max = max(p[1] for p in self.foot_loop)
        self.foot_cx = 0.0015 * side
        self.ankle_cy = 0.011
        self.ankle_rx = 0.053

    def point(self, angle_idx_or_rad, t):
        if isinstance(angle_idx_or_rad, int):
            idx = angle_idx_or_rad % self.n_seg
            fx, fy = self.foot_loop[idx]
            theta = (idx / self.n_seg) * math.tau
        else:
            theta = angle_idx_or_rad % math.tau
            f_idx = (theta / math.tau) * self.n_seg
            i0 = int(math.floor(f_idx)) % self.n_seg
            i1 = (i0 + 1) % self.n_seg
            frac = f_idx - math.floor(f_idx)
            fx = _lerp(self.foot_loop[i0][0], self.foot_loop[i1][0], frac)
            fy = _lerp(self.foot_loop[i0][1], self.foot_loop[i1][1], frac)

        zf, zb, yf, yb, fblend, wscale, puff = _upper_ring_spec(t)
        uy = max(0.0, min(1.0, (fy - self.y_min) / (self.y_max - self.y_min)))
        sx, cy_dir = math.sin(theta), -math.cos(theta)

        x = _lerp(sx * self.ankle_rx * wscale, (fx - self.foot_cx) * wscale + self.foot_cx * fblend, fblend)
        y = _lerp(0.5 * (yf + yb) + cy_dir * 0.5 * (yb - yf), _lerp(yf, yb, uy), fblend)
        z = _lerp(zf, zb, _smoothstep(0.0, 1.0, (y - yf) / max(1e-5, yb - yf)))

        if abs(puff) > 1e-6:
            dx, dy = x, y - 0.5 * (yf + yb)
            ln = math.hypot(dx, dy)
            if ln > 1e-5:
                x += (dx / ln) * puff
                y += (dy / ln) * puff

        # Chunky rounded dome lift over the stout toe box + gentle ankle side pinch
        d_front = theta if theta <= math.pi else math.tau - theta
        z += 0.0056 * math.exp(-(d_front / 0.92) ** 2) * math.exp(-((t - 0.25) / 0.15) ** 2)
        x *= 1.0 - 0.030 * math.exp(-((t - 0.62) / 0.14) ** 2) * (abs(sx) ** 1.6)
        return Vector((x, y, z))

    def normal(self, theta, t):
        p0 = self.point(theta, t)
        pa = self.point(theta + 0.035, t) - self.point(theta - 0.035, t)
        pt = self.point(theta, min(1.0, t + 0.015)) - self.point(theta, max(0.0, t - 0.015))
        n = pa.cross(pt)
        if n.length < 1e-7:
            return Vector((math.sin(theta), -math.cos(theta), 0.15)).normalized()
        n.normalize()
        if n.dot(Vector((p0.x, p0.y - 0.008, p0.z - 0.065))) < 0.0:
            n = -n
        return n


def _build_boot_upper(surf):
    bm = bmesh.new()
    n_seg = surf.n_seg
    t_steps = (0.00, 0.04, 0.09, 0.15, 0.22, 0.28, 0.34, 0.40, 0.46, 0.52, 0.59, 0.66, 0.74, 0.82, 0.91, 1.00)
    rings = [[bm.verts.new(surf.point(i, t)) for i in range(n_seg)] for t in t_steps]
    for k in range(len(rings) - 1):
        r0, r1 = rings[k], rings[k + 1]
        for i in range(n_seg):
            ni = (i + 1) % n_seg
            bm.faces.new((r0[i], r0[ni], r1[ni], r1[i]))
    bm.faces.new(list(reversed(rings[0])))

    # Inner shaft lining dipping down inside to Z = 0.120 for solid wall thickness
    top_pts = [surf.point(i, 1.0) for i in range(n_seg)]
    inner_lip = [bm.verts.new((_lerp(p.x, 0.0, 0.14), _lerp(p.y, surf.ankle_cy, 0.14), 0.1630)) for p in top_pts]
    inner_deep = [bm.verts.new((_lerp(p.x, 0.0, 0.18), _lerp(p.y, surf.ankle_cy, 0.18), 0.120)) for p in top_pts]
    for i in range(n_seg):
        ni = (i + 1) % n_seg
        bm.faces.new((rings[-1][i], rings[-1][ni], inner_lip[ni], inner_lip[i]))
        bm.faces.new((inner_lip[i], inner_lip[ni], inner_deep[ni], inner_deep[i]))
    bm.faces.new(inner_deep)
    return bm


def _build_surface_patch(surf, theta_range, t_fn, offset_out=0.0014, thickness=0.0020, n_u=24, n_v=8):
    bm = bmesh.new()
    th0, th1 = theta_range
    outer_g, inner_g = [], []
    for iu in range(n_u + 1):
        un = iu / n_u
        th = _lerp(th0, th1, un)
        t_lo, t_hi = t_fn(un)
        o_col, i_col = [], []
        for iv in range(n_v + 1):
            vn = iv / n_v
            t = _lerp(t_lo, t_hi, vn)
            p, n = surf.point(th, t), surf.normal(th, t)
            off_o = offset_out + thickness * (0.35 + 0.65 * _smoothstep(0.0, 0.14, 1.0 - vn))
            o_col.append(bm.verts.new(p + n * off_o))
            i_col.append(bm.verts.new(p + n * (offset_out - 0.0014)))
        outer_g.append(o_col)
        inner_g.append(i_col)

    for iu in range(n_u):
        for iv in range(n_v):
            bm.faces.new((outer_g[iu][iv], outer_g[iu + 1][iv], outer_g[iu + 1][iv + 1], outer_g[iu][iv + 1]))
            bm.faces.new((inner_g[iu][iv + 1], inner_g[iu + 1][iv + 1], inner_g[iu + 1][iv], inner_g[iu][iv]))
    for iu in range(n_u):
        bm.faces.new((inner_g[iu][0], inner_g[iu + 1][0], outer_g[iu + 1][0], outer_g[iu][0]))
        bm.faces.new((outer_g[iu][n_v], outer_g[iu + 1][n_v], inner_g[iu + 1][n_v], inner_g[iu][n_v]))
    for iv in range(n_v):
        bm.faces.new((outer_g[0][iv], outer_g[0][iv + 1], inner_g[0][iv + 1], inner_g[0][iv]))
        bm.faces.new((inner_g[n_u][iv], inner_g[n_u][iv + 1], outer_g[n_u][iv + 1], outer_g[n_u][iv]))
    return bm


def _append_dashed_stitches(bm, points_3d, normals_3d, out_offset=0.0028, dash_len=0.0046, gap_len=0.0038, radius=0.00072):
    pts = [Vector(p) for p in points_3d]
    norms = [Vector(n).normalized() for n in normals_3d]
    if len(pts) < 2:
        return
    cum = [0.0]
    for i in range(1, len(pts)):
        cum.append(cum[-1] + (pts[i] - pts[i - 1]).length)
    total = cum[-1]
    if total < dash_len:
        return

    def sample(s):
        s = max(0.0, min(total, s))
        for i in range(len(cum) - 1):
            if cum[i] <= s <= cum[i + 1]:
                u = (s - cum[i]) / max(1e-6, cum[i + 1] - cum[i])
                return pts[i].lerp(pts[i + 1], u) + norms[i].lerp(norms[i + 1], u).normalized() * out_offset
        return pts[-1] + norms[-1] * out_offset

    s = 0.0
    while s + dash_len <= total + 0.001:
        p0, pm, p1 = sample(s), sample(s + dash_len * 0.5), sample(min(total, s + dash_len))
        if (p1 - p0).length > 0.0012:
            _merge_bm(bm, bm_tube_along_points([p0, pm, p1], [radius * 0.85, radius, radius * 0.85], segments=6, round_caps=True, cap_rings=1))
        s += dash_len + gap_len


# ---------------------------------------------------------------------------
# Subtle thin welt, leather overlays, stitching, 5 eyelet pairs, laces & bow
# ---------------------------------------------------------------------------

def _build_welt_and_stitches(surf):
    """Builds a sleek dark leather welt and subtle thin (~0.6x) gold stitching."""
    bm_welt, bm_stitch = bmesh.new(), bmesh.new()
    n_seg = surf.n_seg
    pts_i, pts_o, pts_s, nrm_s = [], [], [], []
    for i in range(n_seg):
        th = (i / n_seg) * math.tau
        p = surf.point(i, 0.0)
        n = surf.normal(th, 0.02)
        n_xy = Vector((n.x, n.y, 0.0))
        n_xy = Vector((math.sin(th), -math.cos(th), 0.0)) if n_xy.length < 1e-5 else n_xy.normalized()
        zb = _sole_z_top(p.y)
        pts_i.append(Vector((p.x, p.y, zb)) - n_xy * 0.0008)
        pts_o.append(Vector((p.x, p.y, zb)) + n_xy * 0.0052)
        pts_s.append(Vector((p.x, p.y, zb + 0.0014)) + n_xy * 0.0033)
        nrm_s.append(Vector((n_xy.x * 0.42, n_xy.y * 0.42, 0.91)).normalized())

    rib = [bm_welt.verts.new((p.x, p.y, p.z - 0.0014)) for p in pts_i]
    rit = [bm_welt.verts.new((p.x, p.y, p.z + 0.0017)) for p in pts_i]
    rob = [bm_welt.verts.new((p.x, p.y, p.z - 0.0015)) for p in pts_o]
    rot = [bm_welt.verts.new((p.x, p.y, p.z + 0.0009)) for p in pts_o]
    for i in range(n_seg):
        ni = (i + 1) % n_seg
        bm_welt.faces.new((rob[i], rob[ni], rot[ni], rot[i]))
        bm_welt.faces.new((rot[i], rot[ni], rit[ni], rit[i]))
        bm_welt.faces.new((rib[i], rib[ni], rob[ni], rob[i]))
        bm_welt.faces.new((rit[i], rit[ni], rib[ni], rib[i]))

    # Thin subtle welt stitch (~0.6x old radius 0.00135 -> 0.00080)
    pts_s.append(pts_s[0])
    nrm_s.append(nrm_s[0])
    _append_dashed_stitches(bm_stitch, pts_s, nrm_s, out_offset=0.0007, dash_len=0.0046, gap_len=0.0038, radius=0.00080)

    # Refined toe-cap seam stitches
    tc_p, tc_n = zip(*[
        (surf.point(_lerp(-1.24, 1.24, k / 28.0), 0.05 + 0.30 * (math.cos((k / 28.0 - 0.5) * math.pi) ** 0.72)),
         surf.normal(_lerp(-1.24, 1.24, k / 28.0), 0.05 + 0.30 * (math.cos((k / 28.0 - 0.5) * math.pi) ** 0.72)))
        for k in range(29)
    ])
    _append_dashed_stitches(bm_stitch, tc_p, tc_n, out_offset=0.0029, dash_len=0.0044, gap_len=0.0036, radius=0.00066)

    # Heel counter seam stitches
    hc_p, hc_n = zip(*[
        (surf.point(_lerp(math.pi - 1.15, math.pi + 1.15, k / 24.0), 0.05 + 0.32 * (math.cos((k / 24.0 - 0.5) * math.pi) ** 0.58)),
         surf.normal(_lerp(math.pi - 1.15, math.pi + 1.15, k / 24.0), 0.05 + 0.32 * (math.cos((k / 24.0 - 0.5) * math.pi) ** 0.58)))
        for k in range(25)
    ])
    _append_dashed_stitches(bm_stitch, hc_p, hc_n, out_offset=0.0031, dash_len=0.0044, gap_len=0.0036, radius=0.00066)

    # Curved quarter side seams sweeping from lacing base toward arch waist
    for s_dir in (-1.0, 1.0):
        qp, qn = zip(*[
            (surf.point(s_dir * _lerp(0.32, 1.66, k / 13.0), _lerp(0.39, 0.06, (k / 13.0) ** 1.15)),
             surf.normal(s_dir * _lerp(0.32, 1.66, k / 13.0), _lerp(0.39, 0.06, (k / 13.0) ** 1.15)))
            for k in range(14)
        ])
        _append_dashed_stitches(bm_stitch, qp, qn, out_offset=0.0020, dash_len=0.0042, gap_len=0.0035, radius=0.00063)

    return bm_welt, bm_stitch


def _build_cap_leather_panels(surf):
    """Warm-brown chunky toe cap, heel counter, backstay strip, low collar, tongue & eyestays."""
    bm = bmesh.new()
    # Chunky toe cap overlay
    _merge_bm(bm, _build_surface_patch(
        surf, (-1.26, 1.26), lambda u: (0.014, 0.05 + 0.30 * (math.cos((u - 0.5) * math.pi) ** 0.72)),
        offset_out=0.0008, thickness=0.0021, n_u=28, n_v=8,
    ))
    # Sculpted heel counter
    _merge_bm(bm, _build_surface_patch(
        surf, (math.pi - 1.18, math.pi + 1.18), lambda u: (0.014, 0.05 + 0.32 * (math.cos((u - 0.5) * math.pi) ** 0.58)),
        offset_out=0.0010, thickness=0.0022, n_u=22, n_v=7,
    ))
    # Rear vertical backstay heel strip for crisp side/rear silhouette
    _merge_bm(bm, _build_surface_patch(
        surf, (math.pi - 0.20, math.pi + 0.20), lambda _u: (0.34, 0.94),
        offset_out=0.0010, thickness=0.0020, n_u=6, n_v=8,
    ))
    # Dual raised eyestay lacing flaps spanning low ankle lacing zone
    for s_dir in (-1.0, 1.0):
        th_a, th_b = sorted((s_dir * 0.24, s_dir * 0.58))
        _merge_bm(bm, _build_surface_patch(
            surf, (th_a, th_b), lambda _u: (0.38, 0.87),
            offset_out=0.0011, thickness=0.0027, n_u=6, n_v=10,
        ))
    # Recessed front leather tongue
    _merge_bm(bm, _build_surface_patch(
        surf, (-0.28, 0.28), lambda u: (0.35, 0.91 + 0.05 * math.cos((u - 0.5) * math.pi)),
        offset_out=-0.0022, thickness=0.0033, n_u=10, n_v=10,
    ))
    # Padded collar rim wrapping the low ankle top edge strictly within Z ~ 0.162..0.168
    c_pts, c_rad = [], []
    for i in range(36):
        th = (i / 36) * math.tau
        dip = math.exp(-(min(th, math.tau - th) / 0.34) ** 2)
        p, n = surf.point(th, 0.990), surf.normal(th, 0.990)
        c_pts.append(p + n * (0.0015 - 0.0009 * dip) + Vector((0.0, 0.0, 0.0005 - 0.0007 * dip)))
        c_rad.append(0.0031 - 0.0005 * dip)
    c_pts.append(c_pts[0])
    c_rad.append(c_rad[0])
    _merge_bm(bm, bm_tube_along_points(c_pts, c_rad, segments=12, cap_ends=True))
    return bm


def _build_eyelets_and_laces(surf):
    """5 neat pairs of brass eyelet grommets (Z ~ 0.082..0.132), crisp crisscrossing dark leather
    laces, and a tidy tied bow/knot with brass aglets tucked around Z ~ 0.142 (below Z = 0.155 cuff).
    """
    bm_brass, bm_laces = bmesh.new(), bmesh.new()
    # 5 evenly spaced rows spanning Z ~ 0.082..0.132
    t_rows = (0.405, 0.498, 0.590, 0.682, 0.774)
    th_eye = 0.350
    l_pts, r_pts, l_nrm, r_nrm = [], [], [], []

    for t in t_rows:
        for is_left in (False, True):
            th = th_eye if is_left else -th_eye
            p, n = surf.point(th, t), surf.normal(th, t)
            eye_pos = p + n * 0.0039
            xform = Matrix.Translation(eye_pos) @ Vector((0.0, 0.0, 1.0)).rotation_difference(n).to_matrix().to_4x4()

            grom = bm_torus(major_r=0.0033, minor_r=0.00115, major_seg=14, minor_seg=8)
            bmesh.ops.transform(grom, matrix=xform, verts=grom.verts)
            _merge_bm(bm_brass, grom)

            hole = bm_cylinder(0.0024, 0.0024, 0.0016, segments=10)
            bmesh.ops.transform(hole, matrix=xform @ Matrix.Translation((0.0, 0.0, -0.0006)), verts=hole.verts)
            _merge_bm(bm_laces, hole)

            (l_pts if is_left else r_pts).append(eye_pos + n * 0.0008)
            (l_nrm if is_left else r_nrm).append(n)

    def add_lace(p0, n0, p1, n1, lift=0.0032, rad=0.00195):
        mid, nm = 0.5 * (p0 + p1), (n0 + n1).normalized()
        ctrl = [p0, p0.lerp(mid, 0.45) + n0 * (lift * 0.58), mid + nm * lift, p1.lerp(mid, 0.45) + n1 * (lift * 0.58), p1]
        _merge_bm(bm_laces, bm_tube_along_points(_catmull_rom_open(ctrl, 4), rad, segments=8, round_caps=True, cap_rings=2))

    # Bottom bar + 4 staggered crisscrossing diagonal pairs across the 5 eyelet rows
    add_lace(r_pts[0], r_nrm[0], l_pts[0], l_nrm[0], lift=0.0036, rad=0.00205)
    for i in range(len(t_rows) - 1):
        add_lace(r_pts[i], r_nrm[i], l_pts[i + 1], l_nrm[i + 1], lift=0.0028, rad=0.00195)
        add_lace(l_pts[i], l_nrm[i], r_pts[i + 1], r_nrm[i + 1], lift=0.0052, rad=0.00195)

    # Top tied bow/knot seated cleanly around Z ~ 0.142 (well below the Z = 0.155 cuff hem!)
    knot_n = (l_nrm[-1] + r_nrm[-1]).normalized()
    knot_c = 0.5 * (l_pts[-1] + r_pts[-1]) + knot_n * 0.0056 + Vector((0.0, 0.0, 0.0098))
    add_lace(l_pts[-1], l_nrm[-1], knot_c, knot_n, lift=0.0018, rad=0.00185)
    add_lace(r_pts[-1], r_nrm[-1], knot_c, knot_n, lift=0.0018, rad=0.00185)

    knot = bm_ellipsoid(0.0050, 0.0044, 0.0040, segments=12, rings=8)
    bmesh.ops.transform(knot, matrix=Matrix.Translation(knot_c), verts=knot.verts)
    _merge_bm(bm_laces, knot)

    for s_dir in (-1.0, 1.0):
        loop_ctrl = [
            knot_c + Vector((s_dir * 0.0022, 0.000, 0.0008)),
            knot_c + Vector((s_dir * 0.014, -0.0055, 0.0036)),
            knot_c + Vector((s_dir * 0.023, -0.0075, -0.0008)),
            knot_c + Vector((s_dir * 0.019, -0.0038, -0.0080)),
            knot_c + Vector((s_dir * 0.008, -0.0010, -0.0052)),
            knot_c + Vector((s_dir * 0.0022, 0.000, -0.0018)),
        ]
        _merge_bm(bm_laces, bm_tube_along_points(_catmull_rom_open(loop_ctrl, 4), 0.00195, segments=8, round_caps=True, cap_rings=2))

        tail_pts = _catmull_rom_open([
            knot_c + Vector((s_dir * 0.002, -0.002, -0.0025)),
            knot_c + Vector((s_dir * 0.0065, -0.0075, -0.0105)),
            knot_c + Vector((s_dir * 0.0110, -0.0095, -0.0195)),
            knot_c + Vector((s_dir * 0.0125, -0.0085, -0.0270)),
        ], 4)
        _merge_bm(bm_laces, bm_tube_along_points(tail_pts, 0.0017, segments=7, round_caps=True, cap_rings=2))

        ag_dir = (tail_pts[-1] - tail_pts[-2]).normalized()
        ag_mat = Matrix.Translation(tail_pts[-1] + ag_dir * 0.0022) @ Vector((0.0, 0.0, 1.0)).rotation_difference(ag_dir).to_matrix().to_4x4()
        ag = bm_cylinder(0.0019, 0.0016, 0.0058, segments=10)
        bmesh.ops.transform(ag, matrix=ag_mat, verts=ag.verts)
        _merge_bm(bm_brass, ag)

    return bm_brass, bm_laces


# ---------------------------------------------------------------------------
# Folded charcoal pant cuff (seamless bridge Z = 0.155..0.220)
# ---------------------------------------------------------------------------

def _build_pant_cuff(side, boot_rot_z):
    """Builds a folded dark charcoal pant cuff bridging seamlessly from the low
    rotated ankle boot collar (Z = 0.155..0.168) up into the baggy overalls leg
    at X = ±0.120 (descending to Z = 0.165, r ~ 0.082) with clean overlap to Z = 0.220.
    """
    bm_cuff, bm_stitch = bmesh.new(), bmesh.new()
    profile_rz = (
        (0.055, 0.164), (0.072, 0.155), (0.081, 0.156), (0.087, 0.164), (0.089, 0.175),
        (0.087, 0.187), (0.082, 0.194), (0.083, 0.203), (0.082, 0.212), (0.079, 0.220),
    )
    segments = 40
    phase = 0.6 if side > 0 else 2.2
    # Align bottom center with rotated boot collar center, smoothly centering to (0, 0) at Z=0.220
    cx_bot = -0.011 * math.sin(boot_rot_z)
    cy_bot = 0.011 * math.cos(boot_rot_z)
    rings = []
    for k, (r_base, z_base) in enumerate(profile_rz):
        wave_amp = 0.0019 if 1 <= k <= 8 else 0.0008
        t_up = _smoothstep(0.155, 0.220, z_base)
        cx = _lerp(cx_bot, 0.000, t_up)
        cy = _lerp(cy_bot, 0.000, t_up)
        ring = []
        for s in range(segments):
            a = (s / segments) * math.tau
            rip = (math.sin(a * 3.0 + phase) * 0.60 + math.sin(a * 5.0 - phase * 0.7) * 0.40) * wave_amp
            front_a = math.atan2(math.sin(a + math.pi * 0.5), math.cos(a + math.pi * 0.5))
            # Gentle front arch clearing the Z ~ 0.142 tied boot bow
            z_lift = 0.0042 * math.exp(-(front_a / 0.55) ** 2) if k in (1, 2, 3) else 0.0
            rr = r_base + rip
            ring.append(bm_cuff.verts.new((cx + rr * math.cos(a) * 1.03, cy + rr * math.sin(a) * 1.01, z_base + z_lift + rip * 0.45)))
        rings.append(ring)

    for k in range(len(rings) - 1):
        r0, r1 = rings[k], rings[k + 1]
        for s in range(segments):
            ns = (s + 1) % segments
            bm_cuff.faces.new((r0[s], r0[ns], r1[ns], r1[s]))
    bm_cuff.faces.new(list(reversed(rings[0])))
    bm_cuff.faces.new(rings[-1])

    # Subtle refined stitch rows along the folded cuff roll
    for z_st, r_st in ((0.163, 0.0868), (0.186, 0.0872)):
        t_up = _smoothstep(0.155, 0.220, z_st)
        cx = _lerp(cx_bot, 0.000, t_up)
        cy = _lerp(cy_bot, 0.000, t_up)
        sp, sn = [], []
        for s in range(44):
            a = (s / 44) * math.tau
            rip = (math.sin(a * 3.0 + phase) * 0.60 + math.sin(a * 5.0 - phase * 0.7) * 0.40) * 0.0017
            front_a = math.atan2(math.sin(a + math.pi * 0.5), math.cos(a + math.pi * 0.5))
            z_lift = 0.0036 * math.exp(-(front_a / 0.55) ** 2) if z_st < 0.172 else 0.0
            rr = r_st + rip
            sp.append(Vector((cx + rr * math.cos(a) * 1.03, cy + rr * math.sin(a) * 1.01, z_st + z_lift + rip * 0.45)))
            sn.append(Vector((math.cos(a), math.sin(a), 0.0)).normalized())
        sp.append(sp[0])
        sn.append(sn[0])
        _append_dashed_stitches(bm_stitch, sp, sn, out_offset=0.0007, dash_len=0.0046, gap_len=0.0038, radius=0.00070)

    return bm_cuff, bm_stitch


# ---------------------------------------------------------------------------
# Public module entry point
# ---------------------------------------------------------------------------

def build(col, anchors, mats) -> dict:
    """Builds left and right chunky laced ankle work boots in asymmetric stance and folded pant cuffs."""
    root = anchors["root"]
    for tag, side, pos_x, rot_z in (
        ("L", +1, +0.120, +math.radians(8.0)),   # gnome's LEFT (viewer's RIGHT) nearly forward
        ("R", -1, -0.120, -math.radians(28.0)),  # gnome's RIGHT (viewer's LEFT) turned strongly outward
    ):
        loc, rot = (pos_x, 0.0, 0.0), (0.0, 0.0, rot_z)
        surf = BootSurface(side=side, n_seg=48)

        add_mesh(f"Boot_Sole_{tag}", _build_lugged_sole(side), col, mats["boot_sole"], parent=root, location=loc, rotation=rot, smooth=False)
        add_mesh(f"Boot_Upper_{tag}", _build_boot_upper(surf), col, mats["dark_leather"], parent=root, location=loc, rotation=rot, smooth=True)

        bm_welt, bm_boot_stitch = _build_welt_and_stitches(surf)
        add_mesh(f"Boot_Welt_{tag}", bm_welt, col, mats["dark_leather"], parent=root, location=loc, rotation=rot, smooth=True)
        add_mesh(f"Boot_Stitch_{tag}", bm_boot_stitch, col, mats["stitch_gold"], parent=root, location=loc, rotation=rot, smooth=True)

        add_mesh(f"Boot_LeatherAccents_{tag}", _build_cap_leather_panels(surf), col, mats["cap_leather"], parent=root, location=loc, rotation=rot, smooth=True)

        bm_eyelets, bm_laces = _build_eyelets_and_laces(surf)
        add_mesh(f"Boot_Eyelets_{tag}", bm_eyelets, col, mats["brass"], parent=root, location=loc, rotation=rot, smooth=True)
        add_mesh(f"Boot_Laces_{tag}", bm_laces, col, mats["dark_leather"], parent=root, location=loc, rotation=rot, smooth=True)

        # Keep cuff aligned cleanly with the vertical overalls leg at X = ±0.120
        bm_cuff, bm_cuff_stitch = _build_pant_cuff(side, rot_z)
        add_mesh(f"Pant_Cuff_{tag}", bm_cuff, col, mats["overalls_charcoal"], parent=root, location=loc, rotation=(0.0, 0.0, 0.0), smooth=True)
        add_mesh(f"Pant_CuffStitch_{tag}", bm_cuff_stitch, col, mats["stitch_gold"], parent=root, location=loc, rotation=(0.0, 0.0, 0.0), smooth=True)

    return {}
