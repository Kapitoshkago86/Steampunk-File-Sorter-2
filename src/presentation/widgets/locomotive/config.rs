#![allow(dead_code)]

use eframe::egui::Color32;

/// Locomotive light brightness tier matched to Python `LightIntensity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightIntensity {
    Off,
    Dim,
    Medium,
    Bright,
    Maximum,
}

impl LightIntensity {
    #[must_use]
    pub fn from_progress(progress_01: f32, is_complete: bool) -> Self {
        if is_complete {
            return Self::Maximum;
        }
        let pct = (progress_01 * 100.0).clamp(0.0, 100.0);
        if pct >= 99.0 {
            Self::Maximum
        } else if pct >= 75.0 {
            Self::Bright
        } else if pct >= 25.0 {
            Self::Medium
        } else {
            Self::Dim
        }
    }
}

/// Smoothing curve matching Python `EasingType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EasingType {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

/// Logical geometry constants 1:1 with Python `TrainGeometry` (`locomotive/config.py`).
pub struct TrainGeometry;

impl TrainGeometry {
    pub const BASE_HEIGHT: f32 = 220.0;

    // Cab
    pub const CAB_WIDTH: f32 = 60.0;
    pub const CAB_HEIGHT: f32 = 85.0;

    // Tender / firebox
    pub const TENDER_WIDTH: f32 = 48.0;
    pub const TENDER_X_OFFSET: f32 = 60.0;
    pub const TENDER_Y_OFFSET: f32 = 6.0;

    // Boiler
    pub const BOILER_WIDTH: f32 = 125.0;
    pub const BOILER_HEIGHT: f32 = 56.0;
    pub const BOILER_X_OFFSET: f32 = 108.0;
    pub const BOILER_Y_OFFSET: f32 = 24.0;

    // Balloon-stack chimney (cx = bx + bw + 4 = 237)
    pub const CHIMNEY_X_OFFSET: f32 = Self::BOILER_X_OFFSET + Self::BOILER_WIDTH + 4.0;
    pub const CHIMNEY_Y_OFFSET: f32 = 56.0;
    pub const SMOKE_EMIT_X_OFFSET: f32 = 0.0;
    pub const SMOKE_EMIT_Y_OFFSET: f32 = -23.0;

    // Cowcatcher / front
    pub const FRONT_X_OFFSET: f32 = Self::CHIMNEY_X_OFFSET + 30.0;

    // Headlamp
    pub const HEADLAMP_X_OFFSET: f32 = Self::CHIMNEY_X_OFFSET + 20.0;
    pub const HEADLAMP_Y_OFFSET: f32 = 44.0;
    pub const HEADLAMP_LENS_X_OFFSET: f32 = Self::HEADLAMP_X_OFFSET + 6.0;
    pub const LIGHT_BEAM_LENGTH: f32 = 200.0;
    pub const LIGHT_BEAM_WIDTH_START: f32 = 8.0;
    pub const LIGHT_BEAM_WIDTH_END: f32 = 80.0;

    // Dust motes
    pub const DUST_PARTICLES_COUNT: usize = 16;
    pub const DUST_PARTICLE_LIFETIME: f32 = 2.0;
    pub const DUST_MAX_PARTICLES: usize = 32;

    // Wheels & track tangent alignment (wheel bottom == y + 120 == rail_y + 14)
    pub const WHEEL_Y_OFFSET: f32 = 95.0;
    pub const WHEEL_RADIUS: f32 = 25.0;
    pub const WHEEL_POSITIONS: [f32; 4] = [48.0, 105.0, 162.0, 224.0];
    pub const WHEEL_RADII: [f32; 4] = [20.0, 25.0, 25.0, 18.0];
    pub const RAIL_Y_FROM_BOTTOM: f32 = 30.0;
    pub const TRAIN_Y_FROM_RAILS: f32 = -106.0;
    pub const RAIL_TOUCH_Y_OFFSET: f32 = Self::WHEEL_Y_OFFSET + Self::WHEEL_RADIUS;

    // Crank, piston, cylinder, whistle, valve
    pub const CRANK_RADIUS: f32 = 11.0;
    pub const CYLINDER_X_OFFSET: f32 = Self::BOILER_X_OFFSET + 84.0;
    pub const CYLINDER_Y_OFFSET: f32 = 72.0;
    pub const CYLINDER_WIDTH: f32 = 36.0;
    pub const CYLINDER_HEIGHT: f32 = 16.0;
    pub const CYLINDER_STROKE: f32 = 11.0;
    pub const VALVE_X_OFFSET: f32 = Self::BOILER_X_OFFSET + 110.0;
    pub const WHISTLE_X_OFFSET: f32 = Self::BOILER_X_OFFSET + 77.0;
    pub const WHISTLE_Y_OFFSET: f32 = 10.0;

    // Track bed
    pub const TRAIN_LENGTH: f32 = 312.0;
    pub const START_X: f32 = 20.0;
    pub const SLEEPER_SPACING: usize = 55;
    pub const SLEEPER_WIDTH: f32 = 40.0;
    pub const SLEEPER_HEIGHT: f32 = 16.0;
    pub const RAIL_SPACING: f32 = 28.0;
    pub const RAIL_THICKNESS: f32 = 7.0;
}

/// Animation physics constants 1:1 with Python `AnimationConfig` (`locomotive/config.py`).
pub struct AnimationConfig;

impl AnimationConfig {
    pub const WHEEL_SPOKES: usize = 12;
    pub const MAX_ACCEL_PROGRESS: f32 = 0.32;
    pub const MAX_DECEL_PROGRESS: f32 = 0.55;
    pub const MAX_SPEED_PROGRESS: f32 = 0.24;
    pub const WHEEL_CRUISE_DEG_PER_SEC: f32 = 140.0;
    pub const WHEEL_ACCEL_DEG_PER_SEC2: f32 = 210.0;
    pub const THERMAL_WARMUP_RATE: f32 = 1.45;
    pub const THERMAL_COOLDOWN_RATE: f32 = 0.85;

    pub const SMOKE_PARTICLES_PER_FRAME: usize = 3;
    pub const SMOKE_DECAY_RATE: f32 = 0.45;
    pub const SMOKE_MIN_SIZE: f32 = 8.0;
    pub const SMOKE_MAX_SIZE: f32 = 38.0;
    pub const SMOKE_MAX_PARTICLES: usize = 150;
    pub const SMOKE_SPREAD_ANGLE: f32 = 25.0;
    pub const SMOKE_COOLDOWN_AFTER_STOP: f32 = 2.0;

    pub const STEAM_MAX_PARTICLES: usize = 96;
    pub const STEAM_DECAY_RATE: f32 = 1.15;
    pub const STEAM_MIN_SIZE: f32 = 4.5;

    pub const SPARK_MAX_PARTICLES: usize = 64;
    pub const SPARK_DECAY_RATE: f32 = 1.85;

    pub const FIRE_MIN_INTENSITY: f32 = 0.72;
    pub const FIRE_MAX_INTENSITY: f32 = 1.0;

    pub const LIGHT_FLICKER_BASE: f32 = 0.92;
    pub const LIGHT_FLICKER_VARIATION: f32 = 0.14;
    pub const LIGHT_FLICKER_INTERVAL_MS: f32 = 90.0;
    pub const LIGHT_FLICKER_SPIKE_CHANCE: f32 = 0.08;
    pub const LIGHT_FLICKER_SPIKE_AMOUNT: f32 = 1.16;

    pub const LIGHT_COLOR_DIM: Color32 = Color32::from_rgb(255, 250, 200);
    pub const LIGHT_COLOR_MEDIUM: Color32 = Color32::from_rgb(255, 245, 180);
    pub const LIGHT_COLOR_BRIGHT: Color32 = Color32::from_rgb(255, 240, 150);
    pub const LIGHT_COLOR_MAXIMUM: Color32 = Color32::from_rgb(255, 235, 120);

    pub const LIGHT_INTENSITY_DIM: f32 = 0.55;
    pub const LIGHT_INTENSITY_MEDIUM: f32 = 0.80;
    pub const LIGHT_INTENSITY_BRIGHT: f32 = 1.00;
    pub const LIGHT_INTENSITY_MAXIMUM: f32 = 1.20;

    pub const DUST_SIZE_MIN: f32 = 1.0;
    pub const DUST_SIZE_MAX: f32 = 2.8;
    pub const EASING_TYPE: EasingType = EasingType::Linear;
}

/// Exact material colors 1:1 with Python `Colors` (`locomotive/config.py`).
pub struct LocoColors;

impl LocoColors {
    // Brass / Gold
    pub const BR_GLOW: Color32 = Color32::from_rgb(0xff, 0xe8, 0x78);
    pub const BR_SHINE: Color32 = Color32::from_rgb(0xf8, 0xe0, 0x40);
    pub const BR_LIGHT: Color32 = Color32::from_rgb(0xe8, 0xc0, 0x30);
    pub const BR_BASE: Color32 = Color32::from_rgb(0xc8, 0x90, 0x20);
    pub const BR_MID: Color32 = Color32::from_rgb(0x8a, 0x60, 0x10);
    pub const BR_DARK: Color32 = Color32::from_rgb(0x4a, 0x30, 0x08);
    pub const BR_SHADOW: Color32 = Color32::from_rgb(0x2a, 0x1c, 0x06);

    // Copper
    pub const CU_LIGHT: Color32 = Color32::from_rgb(0xf0, 0xa0, 0x50);
    pub const CU_BASE: Color32 = Color32::from_rgb(0xd0, 0x78, 0x30);
    pub const CU_MID: Color32 = Color32::from_rgb(0xb0, 0x58, 0x20);
    pub const CU_DARK: Color32 = Color32::from_rgb(0x80, 0x38, 0x10);

    // Steel / Iron
    pub const FE_LIGHT: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xc8);
    pub const FE_BASE: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
    pub const FE_MID: Color32 = Color32::from_rgb(0x58, 0x58, 0x58);
    pub const FE_DARK: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);
    pub const FE_SHADOW: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);

    // Mahogany
    pub const WD_LIGHT: Color32 = Color32::from_rgb(0x7a, 0x38, 0x20);
    pub const WD_BASE: Color32 = Color32::from_rgb(0x5a, 0x28, 0x10);
    pub const WD_MID: Color32 = Color32::from_rgb(0x3e, 0x1c, 0x08);
    pub const WD_DARK: Color32 = Color32::from_rgb(0x26, 0x10, 0x04);
    pub const WD_DEEP: Color32 = Color32::from_rgb(0x12, 0x08, 0x02);

    // Steam
    pub const STEAM_CORE: Color32 = Color32::from_rgb(245, 248, 255);
    pub const STEAM_EDGE: Color32 = Color32::from_rgb(200, 210, 225);
}

#[derive(Debug, Clone)]
pub struct HeadlampConfig {
    pub enabled: bool,
    pub intensity: f32,
    pub flicker: f32,
    pub beam_length: f32,
    pub beam_width_start: f32,
    pub beam_width_end: f32,
    pub color: Color32,
    pub lens_flare_enabled: bool,
    pub dust_enabled: bool,
    pub flare_positions: [(f32, f32, f32); 5],
}

impl Default for HeadlampConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 0.0,
            flicker: 1.0,
            beam_length: TrainGeometry::LIGHT_BEAM_LENGTH,
            beam_width_start: TrainGeometry::LIGHT_BEAM_WIDTH_START,
            beam_width_end: TrainGeometry::LIGHT_BEAM_WIDTH_END,
            color: Color32::from_rgb(255, 245, 180),
            lens_flare_enabled: true,
            dust_enabled: true,
            flare_positions: [
                (0.15, 0.3, 0.4),
                (0.35, 0.5, 0.6),
                (0.55, 0.7, 0.8),
                (0.75, 0.9, 1.0),
                (0.90, 1.0, 0.5),
            ],
        }
    }
}
