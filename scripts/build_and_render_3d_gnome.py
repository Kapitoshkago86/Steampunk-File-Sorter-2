"""Reusable Blender 5.3+ modular assembler and renderer for the high-detail 3D Steampunk Gnome
modeled closely after `assets/gnome_assistant.png`.

Assembles the 6 modular parts from `scripts/gnome_parts/`, rigs seamless Idle (frames 1..16)
and Working (frames 17..32) animations, saves `Steampunk_Gnome.blend`, renders high-res hero
previews (`gnome_hero_front.png`, `gnome_hero_3q.png`) and packs two 1024x1024 (256x256 tiles)
4x4 RGBA sprite sheets into `assets/gnome_3d_idle.png` and `assets/gnome_3d_working.png`.
"""

import json
import math
import os
import shutil
import sys
import traceback

import bpy
import numpy as np
from mathutils import Euler, Quaternion, Vector

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from gnome_parts import (
    common,
    part_arms_gauntlet,
    part_boots_legs,
    part_cap_goggles,
    part_head_beard,
    part_torso_overalls,
    part_wrench,
)

DOCS_DIR = r"C:\Users\a8900\OneDrive\Документы"
BLEND_PATH = os.path.join(DOCS_DIR, "Steampunk_Gnome.blend")
ASSETS_DIR = r"E:\Steampunk\Steampunk File Sorter 2\assets"
IDLE_SHEET_PATH = os.path.join(ASSETS_DIR, "gnome_3d_idle.png")
WORK_SHEET_PATH = os.path.join(ASSETS_DIR, "gnome_3d_working.png")
SCRATCH_DIR = r"C:\Users\a8900\.gemini\antigravity\brain\8d34ca14-5e38-4eda-97ca-b65f2b46d547\scratch"
HERO_FRONT_PATH = os.path.join(SCRATCH_DIR, "gnome_hero_front.png")
HERO_3Q_PATH = os.path.join(SCRATCH_DIR, "gnome_hero_3q.png")
CLOSEUP_FACE_PATH = os.path.join(SCRATCH_DIR, "gnome_closeup_face.png")
CLOSEUP_STRAP_PATH = os.path.join(SCRATCH_DIR, "gnome_closeup_strap.png")
CLOSEUP_GAUNTLET_PATH = os.path.join(SCRATCH_DIR, "gnome_closeup_gauntlet.png")
CLOSEUP_POCKET_PATH = os.path.join(SCRATCH_DIR, "gnome_closeup_pocket.png")
FRAMES_DIR = os.path.join(SCRATCH_DIR, "gnome_frames")
REPORT_PATH = os.path.join(SCRATCH_DIR, "gnome_anim_report.json")

TILE = 256
COLS = 6
ROWS = 4
FRAMES_PER_CYCLE = COLS * ROWS
HERO_RES = 768


def make_collection(name, parent=None):
    col = bpy.data.collections.new(name)
    if parent is None:
        bpy.context.scene.collection.children.link(col)
    else:
        parent.children.link(col)
    return col


def kf_loc(obj, frame, val):
    obj.location = val
    obj.keyframe_insert(data_path="location", frame=frame)


def kf_rot(obj, frame, val):
    obj.rotation_euler = val
    obj.keyframe_insert(data_path="rotation_euler", frame=frame)


def kf_scale(obj, frame, val):
    obj.scale = val
    obj.keyframe_insert(data_path="scale", frame=frame)


def kf_spin_local_z(obj, base_quat, frame, angle_rad):
    obj.rotation_mode = "QUATERNION"
    q_spin = Quaternion((0.0, 0.0, 1.0), angle_rad)
    obj.rotation_quaternion = base_quat @ q_spin
    obj.keyframe_insert(data_path="rotation_quaternion", frame=frame)


def configure_renderer(scene):
    """Attempts Cycles GPU (OptiX -> CUDA) with denoising, falling back cleanly to EEVEE."""
    try:
        scene.render.engine = "CYCLES"
        scene.cycles.device = "GPU"
        prefs = bpy.context.preferences.addons["cycles"].preferences
        chosen_backend = None
        for backend in ("OPTIX", "CUDA"):
            try:
                prefs.compute_device_type = backend
                prefs.get_devices()
                gpu_devs = [d for d in prefs.devices if d.type == backend]
                if gpu_devs:
                    for d in prefs.devices:
                        d.use = d.type == backend
                    chosen_backend = backend
                    break
            except Exception:
                continue
        if chosen_backend is None:
            raise RuntimeError("No Cycles GPU backend (OPTIX/CUDA) available")
        scene.cycles.use_denoising = True
        if chosen_backend == "OPTIX":
            try:
                scene.cycles.denoiser = "OPTIX"
            except Exception:
                scene.cycles.denoiser = "OPENIMAGEDENOISE"
        else:
            scene.cycles.denoiser = "OPENIMAGEDENOISE"
        scene.cycles.use_adaptive_sampling = True
        scene.cycles.adaptive_threshold = 0.025
        scene.cycles.max_bounces = 8
        scene.cycles.diffuse_bounces = 4
        scene.cycles.glossy_bounces = 4
        scene.cycles.transmission_bounces = 6
        scene.cycles.transparent_max_bounces = 6
        return f"CYCLES_GPU_{chosen_backend}"
    except Exception as exc:
        print(f"[warn] Cycles GPU unavailable ({exc}); falling back to BLENDER_EEVEE")
        scene.render.engine = "BLENDER_EEVEE"
        eevee = getattr(scene, "eevee", None)
        if eevee is not None:
            if hasattr(eevee, "taa_render_samples"):
                eevee.taa_render_samples = 64
            if hasattr(eevee, "use_fast_gi"):
                try:
                    eevee.use_fast_gi = True
                except Exception:
                    pass
        return "BLENDER_EEVEE"


def pack_sprite_sheet(frame_paths, out_path):
    """Packs 16 RGBA frame PNGs (row 0 = top) into a 4x4 RGBA sprite sheet."""
    sheet_w = TILE * COLS
    sheet_h = TILE * ROWS
    canvas = np.zeros((sheet_h, sheet_w, 4), dtype=np.float32)

    for idx, fp in enumerate(frame_paths):
        img = bpy.data.images.load(fp, check_existing=False)
        px = np.array(img.pixels[:], dtype=np.float32).reshape((TILE, TILE, 4))
        bpy.data.images.remove(img)
        col = idx % COLS
        row = idx // COLS
        # Blender image row 0 is bottom; egui UV v=0 is top.
        y_bottom = (ROWS - 1 - row) * TILE
        x_left = col * TILE
        canvas[y_bottom : y_bottom + TILE, x_left : x_left + TILE, :] = px

    out_img = bpy.data.images.new(os.path.basename(out_path), width=sheet_w, height=sheet_h, alpha=True)
    out_img.pixels.foreach_set(canvas.ravel())
    out_img.filepath_raw = out_path
    out_img.file_format = "PNG"
    out_img.save()
    bpy.data.images.remove(out_img)


def add_area_light(name, col, loc, target_loc, energy, color, size):
    ld = bpy.data.lights.new(name, type="AREA")
    ld.energy = energy
    ld.color = color
    ld.size = size
    lo = bpy.data.objects.new(name, ld)
    lo.location = loc
    direction = Vector(target_loc) - Vector(loc)
    lo.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
    common.link_obj(lo, col)
    return lo


def set_linear_interpolation_optional(obj):
    # Keep Blender default smooth Bezier interpolation for organic motion
    _ = obj


def build_and_render():
    os.makedirs(ASSETS_DIR, exist_ok=True)
    os.makedirs(SCRATCH_DIR, exist_ok=True)
    os.makedirs(DOCS_DIR, exist_ok=True)
    if os.path.isdir(FRAMES_DIR):
        shutil.rmtree(FRAMES_DIR)
    os.makedirs(FRAMES_DIR, exist_ok=True)

    # Keep default Blender UI workspaces (Layout, Shading, etc.) so viewport Material Preview
    # settings persist inside Steampunk_Gnome.blend, while clearing all default starter data.
    bpy.ops.wm.read_factory_settings(use_empty=False)
    for col in list(bpy.data.collections):
        bpy.data.collections.remove(col)
    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj, do_unlink=True)
    for block_group in (bpy.data.meshes, bpy.data.lights, bpy.data.cameras, bpy.data.materials):
        for blk in list(block_group):
            block_group.remove(blk)
    scene = bpy.context.scene
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 1.0
    scene.render.fps = 12
    scene.frame_start = 1
    scene.frame_end = FRAMES_PER_CYCLE * 2

    studio_col = make_collection("Studio_Rig")
    gnome_col = make_collection("Gnome_Model")

    # Shared rig hierarchy matching common.ANCHORS (H = 1.15 m)
    root = common.make_empty("Gnome_Root", gnome_col, location=(0.0, 0.0, 0.0), size=0.10)
    body_rig = common.make_empty("Body_Rig", gnome_col, parent=root, location=(0.0, 0.0, 0.30), size=0.07)
    head_rig = common.make_empty("Head_Rig", gnome_col, parent=body_rig, location=(0.0, -0.01, 0.47), size=0.06)
    arm_r_piv = common.make_empty("Arm_R_Pivot", gnome_col, parent=body_rig, location=(-0.205, -0.01, 0.35), size=0.05)
    wrench_root = common.make_empty(
        "Wrench_Root",
        gnome_col,
        parent=arm_r_piv,
        location=(-0.175, -0.085, -0.085),
        rotation=(0.0, -0.09, 0.0),
        size=0.05,
    )
    arm_l_piv = common.make_empty("Arm_L_Pivot", gnome_col, parent=body_rig, location=(0.205, -0.01, 0.35), size=0.05)

    anchors = {
        "root": root,
        "body_rig": body_rig,
        "head_rig": head_rig,
        "arm_r_piv": arm_r_piv,
        "wrench_root": wrench_root,
        "arm_l_piv": arm_l_piv,
    }

    # Build shared procedural PBR materials
    mats = common.create_materials()

    # Assemble all 6 modular artisan parts
    handles = {}
    for mod in (
        part_boots_legs,
        part_torso_overalls,
        part_head_beard,
        part_cap_goggles,
        part_arms_gauntlet,
        part_wrench,
    ):
        res = mod.build(gnome_col, anchors, mats)
        if isinstance(res, dict):
            handles.update(res)

    eye_l = handles.get("eye_l")
    eye_r = handles.get("eye_r")
    belt_gear = handles.get("belt_gear")
    gauntlet_gear_main = handles.get("gauntlet_gear_main")
    gauntlet_gear_small = handles.get("gauntlet_gear_small")

    base_quats = {}
    for key, obj in (
        ("belt_gear", belt_gear),
        ("gauntlet_gear_main", gauntlet_gear_main),
        ("gauntlet_gear_small", gauntlet_gear_small),
    ):
        if obj is not None:
            base_quats[key] = obj.rotation_euler.to_quaternion()

    # --- Silky-Smooth 24-Frame Keyframe Animations (zero jerky s2 / abs cusps) ---
    # Cycle 1: Calm Natural Idle (frames 1..24)
    for idx in range(FRAMES_PER_CYCLE):
        f = idx + 1
        t = idx / float(FRAMES_PER_CYCLE)
        s = math.sin(t * math.tau)
        c = math.cos(t * math.tau)
        breath = 0.5 - 0.5 * c  # C-infinity smooth 0 -> 1 -> 0

        kf_loc(body_rig, f, (0.004 * s, 0.0, 0.30 + 0.011 * breath))
        kf_rot(body_rig, f, (0.015 * breath, 0.014 * s, 0.032 * s))
        kf_rot(head_rig, f, (0.028 * breath - 0.010, -0.026 * s, 0.105 * s))
        kf_rot(arm_r_piv, f, (0.060 * breath - 0.020, 0.022 * s, -0.018 * s))
        kf_rot(arm_l_piv, f, (0.032 * breath - 0.010, -0.014 * s, 0.022 * s))

        if belt_gear is not None:
            kf_spin_local_z(belt_gear, base_quats["belt_gear"], f, t * math.tau)
        if gauntlet_gear_main is not None:
            kf_spin_local_z(gauntlet_gear_main, base_quats["gauntlet_gear_main"], f, t * math.tau)
        if gauntlet_gear_small is not None:
            kf_spin_local_z(gauntlet_gear_small, base_quats["gauntlet_gear_small"], f, -t * math.tau * 2.0)

        blink = 0.10 if f in (12, 13) else (0.58 if f in (11, 14) else 1.0)
        if eye_l is not None:
            kf_scale(eye_l, f, (1.0, 1.0, blink))
        if eye_r is not None:
            kf_scale(eye_r, f, (1.0, 1.0, blink))

    # Cycle 2: Smooth Confident Working / Thinking (frames 25..48)
    for idx in range(FRAMES_PER_CYCLE):
        f = FRAMES_PER_CYCLE + idx + 1
        t = idx / float(FRAMES_PER_CYCLE)
        s = math.sin(t * math.tau)
        c = math.cos(t * math.tau)
        wave = 0.5 - 0.5 * c  # Smooth acceleration, zero sharp bounce cusp

        kf_loc(body_rig, f, (0.007 * s, 0.0, 0.30 + 0.018 * wave))
        kf_rot(body_rig, f, (0.032 * wave - 0.010, 0.025 * s, 0.055 * s))
        kf_rot(head_rig, f, (0.065 * wave - 0.020, 0.032 * s, 0.135 * s))
        # Smooth proud brass wrench lift & rock staying cleanly inside tile
        kf_rot(arm_r_piv, f, (-0.20 * wave + 0.04, 0.060 * s, 0.035 * s))
        kf_rot(arm_l_piv, f, (-0.065 * wave + 0.015, -0.025 * s, 0.042 * s))

        if belt_gear is not None:
            kf_spin_local_z(belt_gear, base_quats["belt_gear"], f, t * math.tau * 2.0)
        if gauntlet_gear_main is not None:
            kf_spin_local_z(gauntlet_gear_main, base_quats["gauntlet_gear_main"], f, t * math.tau * 2.0)
        if gauntlet_gear_small is not None:
            kf_spin_local_z(gauntlet_gear_small, base_quats["gauntlet_gear_small"], f, -t * math.tau * 3.0)

        wblink = 0.14 if f == FRAMES_PER_CYCLE + 18 else (0.60 if f in (FRAMES_PER_CYCLE + 17, FRAMES_PER_CYCLE + 19) else 1.0)
        if eye_l is not None:
            kf_scale(eye_l, f, (1.0, 1.0, wblink))
        if eye_r is not None:
            kf_scale(eye_r, f, (1.0, 1.0, wblink))

    # --- Warm Steampunk Studio Lighting (rich contrast matching illustration) ---
    add_area_light("Key_WarmGolden", studio_col, (-1.50, -2.45, 1.95), (-0.05, 0.0, 0.58), 135.0, (1.0, 0.86, 0.66), 1.5)
    add_area_light("Rim_CopperBack", studio_col, (1.65, 1.85, 1.65), (0.0, 0.0, 0.60), 155.0, (1.0, 0.68, 0.34), 1.25)
    add_area_light("Rim_LeftEdge", studio_col, (-1.85, 1.45, 1.30), (-0.25, 0.0, 0.56), 90.0, (1.0, 0.78, 0.48), 1.15)
    add_area_light("Fill_CoolSoft", studio_col, (2.00, -1.80, 0.98), (0.0, 0.0, 0.56), 28.0, (0.72, 0.83, 1.0), 2.2)
    add_area_light("Kick_LowBounce", studio_col, (0.0, -2.15, 0.14), (0.0, 0.0, 0.40), 12.0, (1.0, 0.84, 0.60), 2.0)

    world = bpy.data.worlds.new("Steampunk_World")
    scene.world = world
    bg = next((n for n in world.node_tree.nodes if n.type == "BACKGROUND"), None)
    if bg:
        bg.inputs["Color"].default_value = (0.06, 0.042, 0.028, 1.0)
        bg.inputs["Strength"].default_value = 0.25

    # --- Camera Rig (tight heroic framing matching REF_2D with safe margin for lively wrench pump) ---
    cam_target = common.make_empty("Camera_Target", studio_col, location=(-0.07, 0.0, 0.59), size=0.05)
    cam_data = bpy.data.cameras.new("Widget_Camera")
    cam_data.lens = 54.0
    cam_data.display_size = 0.25
    cam_obj = bpy.data.objects.new("Widget_Camera", cam_data)
    cam_obj.location = (-0.18, -2.14, 0.64)
    common.link_obj(cam_obj, studio_col)
    track = cam_obj.constraints.new(type="TRACK_TO")
    track.target = cam_target
    track.track_axis = "TRACK_NEGATIVE_Z"
    track.up_axis = "UP_Y"
    scene.camera = cam_obj

    # --- Render Settings ---
    backend = configure_renderer(scene)
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.resolution_percentage = 100
    try:
        scene.view_settings.view_transform = "AgX"
        scene.view_settings.look = "AgX - Medium High Contrast"
    except (TypeError, ValueError):
        pass
    scene.view_settings.exposure = -0.30

    # Configure Blender 3D viewports so Steampunk_Gnome.blend opens immediately colored in Material Preview
    # (and keeps full material colors even if switched back to Solid mode)
    for scr in bpy.data.screens:
        for area in scr.areas:
            if area.type == "VIEW_3D":
                for space in area.spaces:
                    if space.type == "VIEW_3D":
                        try:
                            space.shading.color_type = "MATERIAL"
                            space.shading.type = "MATERIAL"
                        except Exception:
                            pass

    # Save animated .blend starting at frame 1
    scene.frame_set(1)
    bpy.ops.wm.save_as_mainfile(filepath=BLEND_PATH)

    # 1. Hero Front & 3/4 Previews (768x768)
    scene.render.resolution_x = HERO_RES
    scene.render.resolution_y = HERO_RES
    if scene.render.engine == "CYCLES":
        scene.cycles.samples = 64
        scene.cycles.adaptive_threshold = 0.015

    scene.camera = cam_obj
    scene.render.filepath = HERO_FRONT_PATH
    bpy.ops.render.render(write_still=True)

    # 3/4 camera preview
    orig_loc = cam_obj.location.copy()
    orig_tgt = cam_target.location.copy()
    cam_obj.location = (1.18, -1.85, 0.72)
    cam_target.location = (-0.05, 0.0, 0.58)
    scene.render.filepath = HERO_3Q_PATH
    bpy.ops.render.render(write_still=True)

    # Diagnostic close-ups (Face, Shoulder Strap, Gauntlet Pipe, Embroidered Pocket) at 512x512
    scene.render.resolution_x = 512
    scene.render.resolution_y = 512
    for c_path, c_loc, c_tgt in (
        (CLOSEUP_FACE_PATH, (-0.04, -0.78, 0.94), (0.0, -0.05, 0.89)),
        (CLOSEUP_STRAP_PATH, (-0.52, -0.32, 0.82), (-0.11, 0.0, 0.69)),
        (CLOSEUP_GAUNTLET_PATH, (0.58, -0.58, 0.56), (0.28, -0.09, 0.50)),
        (CLOSEUP_POCKET_PATH, (-0.06, -0.54, 0.58), (0.0, -0.17, 0.56)),
    ):
        cam_obj.location = c_loc
        cam_target.location = c_tgt
        scene.render.filepath = c_path
        bpy.ops.render.render(write_still=True)

    cam_obj.location = orig_loc
    cam_target.location = orig_tgt

    # 2. Render 48 smooth animation frames (256x256) -> pack 2 seamless 6x4 (1536x1024) RGBA sprite sheets
    scene.render.resolution_x = TILE
    scene.render.resolution_y = TILE
    if scene.render.engine == "CYCLES":
        scene.cycles.samples = 28
        scene.cycles.adaptive_threshold = 0.035

    idle_frames = []
    work_frames = []
    total_frames = FRAMES_PER_CYCLE * 2
    for f in range(1, total_frames + 1):
        scene.frame_set(f)
        fp = os.path.join(FRAMES_DIR, f"f_{f:02d}.png")
        scene.render.filepath = fp
        bpy.ops.render.render(write_still=True)
        if f <= FRAMES_PER_CYCLE:
            idle_frames.append(fp)
        else:
            work_frames.append(fp)

    pack_sprite_sheet(idle_frames, IDLE_SHEET_PATH)
    pack_sprite_sheet(work_frames, WORK_SHEET_PATH)
    shutil.rmtree(FRAMES_DIR, ignore_errors=True)

    mesh_objs = [o for o in gnome_col.objects if o.type == "MESH"]
    total_tris = sum(len(p.vertices) - 2 for o in mesh_objs for p in o.data.polygons)
    report = {
        "ok": True,
        "blender_version": bpy.app.version_string,
        "renderer": backend,
        "blend_path": BLEND_PATH,
        "blend_size_bytes": os.path.getsize(BLEND_PATH),
        "hero_front": HERO_FRONT_PATH,
        "hero_3q": HERO_3Q_PATH,
        "idle_sheet": IDLE_SHEET_PATH,
        "idle_size_bytes": os.path.getsize(IDLE_SHEET_PATH),
        "work_sheet": WORK_SHEET_PATH,
        "work_size_bytes": os.path.getsize(WORK_SHEET_PATH),
        "mesh_objects": len(mesh_objs),
        "total_tris": total_tris,
        "animated_handles": sorted(handles.keys()),
        "tile_px": TILE,
        "frames_per_sheet": FRAMES_PER_CYCLE,
    }
    with open(REPORT_PATH, "w", encoding="utf-8") as f:
        json.dump(report, f, ensure_ascii=False, indent=2)
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    try:
        build_and_render()
    except Exception as exc:
        with open(REPORT_PATH, "w", encoding="utf-8") as f:
            json.dump({"ok": False, "error": str(exc), "trace": traceback.format_exc()}, f, ensure_ascii=False, indent=2)
        raise
