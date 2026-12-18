#![allow(clippy::too_many_arguments)]

use crate::domain::entities::LocomotiveState;
use crate::presentation::widgets::locomotive::config::{
    AnimationConfig, EasingType, HeadlampConfig, LightIntensity, TrainGeometry,
};
use crate::presentation::widgets::locomotive::particles::{
    DustParticle, FastRng, SmokeParticle, SparkParticle, SteamParticle,
};

#[must_use]
pub fn apply_easing(progress: f32, easing: EasingType) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    match easing {
        EasingType::Linear => t,
        EasingType::EaseIn => t * t,
        EasingType::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
        EasingType::EaseInOut => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
            }
        }
    }
}

/// Pure inertial locomotive motion step 1:1 with Python `advance_smooth_progress`.
#[must_use]
pub fn advance_smooth_progress(
    dt: f32,
    state: LocomotiveState,
    mut display_progress: f32,
    target_progress: f32,
    mut creep_progress: f32,
    mut smooth_speed: f32,
    time_since_update: f32,
    creep_rate: f32,
) -> (f32, f32, f32) {
    if matches!(state, LocomotiveState::Paused | LocomotiveState::Stopping) {
        let decel = AnimationConfig::MAX_DECEL_PROGRESS
            * if state == LocomotiveState::Stopping { 1.25 } else { 0.9 };
        if smooth_speed.abs() <= decel * dt {
            smooth_speed = 0.0;
        } else {
            let sign = if smooth_speed > 0.0 { 1.0 } else { -1.0 };
            smooth_speed -= sign * decel * dt;
        }
        display_progress = (display_progress + smooth_speed * dt).clamp(0.0, 1.0);
        return (display_progress, creep_progress, smooth_speed);
    }

    if time_since_update > 0.25 && state == LocomotiveState::Running && target_progress < 1.0 {
        let soft_ceiling = (target_progress + 0.012).min(0.99);
        if display_progress < soft_ceiling {
            creep_progress = (creep_progress.max(display_progress) + creep_rate * dt).min(soft_ceiling);
        }
    }

    let effective_target = target_progress.max(creep_progress).min(1.0);
    let diff = effective_target - display_progress;
    if diff.abs() < 0.0001 && smooth_speed.abs() < 0.001 {
        return (effective_target, creep_progress, 0.0);
    }

    let abs_diff = diff.abs();
    let direction = if diff > 0.0 { 1.0 } else { -1.0 };
    let desired_speed = (abs_diff * 1.4).min(AnimationConfig::MAX_SPEED_PROGRESS) * direction;
    let delta_v = desired_speed - smooth_speed;
    let accel_limit = if delta_v * direction > 0.0 {
        AnimationConfig::MAX_ACCEL_PROGRESS
    } else {
        AnimationConfig::MAX_DECEL_PROGRESS
    } * dt;

    if delta_v.abs() <= accel_limit {
        smooth_speed = desired_speed;
    } else {
        smooth_speed += (if delta_v > 0.0 { 1.0 } else { -1.0 }) * accel_limit;
    }

    display_progress += smooth_speed * dt;
    if (diff > 0.0 && display_progress > effective_target)
        || (diff < 0.0 && display_progress < effective_target)
    {
        display_progress = effective_target;
        smooth_speed = 0.0;
    }

    (display_progress.clamp(0.0, 1.0), creep_progress, smooth_speed)
}

/// Complete frame snapshot passed cleanly to painters (`LocomotiveState` in Python `kinematics.py`).
#[derive(Debug, Clone)]
pub struct LocomotiveFrameState {
    pub current_x: f32,
    pub train_y: f32,
    pub bounce_y: f32,
    pub wheel_angle: f32,
    pub crank_dx: f32,
    pub crank_dy: f32,
    pub piston_offset: f32,
    pub valve_offset: f32,
    pub bell_swing_deg: f32,
    pub fire_intensity: f32,
    pub boiler_heat: f32,
    pub braking: f32,
    pub pressure_ratio: f32,
    pub state: LocomotiveState,
    pub light_intensity_level: LightIntensity,
    pub elapsed_time: f32,
    pub headlamp: HeadlampConfig,
    pub smoke_particles: Vec<SmokeParticle>,
    pub steam_particles: Vec<SteamParticle>,
    pub dust_particles: Vec<DustParticle>,
    pub spark_particles: Vec<SparkParticle>,
}

/// Pure kinematic, thermal and particle simulation 1:1 with Python `LocomotiveSimulation`.
pub struct LocomotiveSimulation {
    pub smoke_particles: Vec<SmokeParticle>,
    pub steam_particles: Vec<SteamParticle>,
    pub dust_particles: Vec<DustParticle>,
    pub spark_particles: Vec<SparkParticle>,
    pub headlamp: HeadlampConfig,
    flicker_timer_ms: f32,
    last_chuff_quadrant: i32,
    elapsed_time: f32,
    smoke_cooldown: f32,
    relief_steam_timer: f32,
    whistle_steam_timer: f32,
    brake_steam_timer: f32,
    bell_chime_timer: f32,
    boiler_heat: f32,
    headlamp_power: f32,
    braking: f32,
    wheel_rpm_deg: f32,
    smooth_fire_flicker: f32,
    rng: FastRng,
}

impl Default for LocomotiveSimulation {
    fn default() -> Self {
        Self {
            smoke_particles: Vec::with_capacity(AnimationConfig::SMOKE_MAX_PARTICLES),
            steam_particles: Vec::with_capacity(AnimationConfig::STEAM_MAX_PARTICLES),
            dust_particles: Vec::with_capacity(TrainGeometry::DUST_MAX_PARTICLES),
            spark_particles: Vec::with_capacity(AnimationConfig::SPARK_MAX_PARTICLES),
            headlamp: HeadlampConfig::default(),
            flicker_timer_ms: 0.0,
            last_chuff_quadrant: -1,
            elapsed_time: 0.0,
            smoke_cooldown: 0.0,
            relief_steam_timer: 0.0,
            whistle_steam_timer: 0.0,
            brake_steam_timer: 0.0,
            bell_chime_timer: 0.0,
            boiler_heat: 0.72,
            headlamp_power: 0.85,
            braking: 0.0,
            wheel_rpm_deg: 0.0,
            smooth_fire_flicker: 0.9,
            rng: FastRng::new(0x427_2026_1889),
        }
    }
}

impl LocomotiveSimulation {
    pub fn reset(&mut self) {
        self.smoke_particles.clear();
        self.steam_particles.clear();
        self.dust_particles.clear();
        self.spark_particles.clear();
        self.flicker_timer_ms = 0.0;
        self.last_chuff_quadrant = -1;
        self.smoke_cooldown = 0.0;
        self.relief_steam_timer = 0.0;
        self.whistle_steam_timer = 0.0;
        self.brake_steam_timer = 0.0;
        self.bell_chime_timer = 0.0;
        self.boiler_heat = 0.0;
        self.headlamp_power = 0.0;
        self.braking = 0.0;
        self.wheel_rpm_deg = 0.0;
        self.headlamp.intensity = 0.0;
    }

    pub fn trigger_start(&mut self) {
        self.whistle_steam_timer = 0.75;
        self.brake_steam_timer = 0.40;
        self.bell_chime_timer = 1.25;
        self.smoke_cooldown = 0.0;
    }

    pub fn trigger_pause(&mut self) {
        self.brake_steam_timer = 0.55;
    }

    pub fn trigger_resume(&mut self) {
        self.brake_steam_timer = 0.35;
        self.bell_chime_timer = 0.75;
    }

    pub fn trigger_stop(&mut self) {
        self.brake_steam_timer = 0.85;
        self.relief_steam_timer = 1.10;
        self.smoke_cooldown = 1.35;
    }

    pub fn start_complete_cooldown(&mut self) {
        self.smoke_cooldown = AnimationConfig::SMOKE_COOLDOWN_AFTER_STOP;
        self.relief_steam_timer = 1.75;
        self.whistle_steam_timer = 1.25;
        self.bell_chime_timer = 1.90;
    }

    #[must_use]
    pub fn has_active_effects(&self) -> bool {
        self.boiler_heat > 0.015
            || self.headlamp_power > 0.015
            || self.braking > 0.02
            || self.wheel_rpm_deg > 0.5
            || self.smoke_cooldown > 0.0
            || self.relief_steam_timer > 0.0
            || self.whistle_steam_timer > 0.0
            || self.brake_steam_timer > 0.0
            || self.bell_chime_timer > 0.0
            || !self.smoke_particles.is_empty()
            || !self.steam_particles.is_empty()
            || !self.spark_particles.is_empty()
            || !self.dust_particles.is_empty()
    }

    fn update_thermal_state(&mut self, dt: f32, state: LocomotiveState, is_braking: bool) {
        let (target_heat, target_lamp) = match state {
            LocomotiveState::Running => (1.0, 1.0),
            LocomotiveState::Complete => (0.75, 1.0),
            LocomotiveState::Paused => (0.72, 0.80),
            LocomotiveState::Cold | LocomotiveState::Stopping => (0.72, 0.85),
        };

        let heat_rate = if target_heat > self.boiler_heat {
            AnimationConfig::THERMAL_WARMUP_RATE
        } else {
            AnimationConfig::THERMAL_COOLDOWN_RATE
        };
        let lamp_rate = if target_lamp > self.headlamp_power { 2.2 } else { 1.4 };

        self.boiler_heat += (target_heat - self.boiler_heat) * (heat_rate * dt).min(1.0);
        self.headlamp_power += (target_lamp - self.headlamp_power) * (lamp_rate * dt).min(1.0);
        if (self.boiler_heat - target_heat).abs() < 0.008 {
            self.boiler_heat = target_heat;
        }
        if (self.headlamp_power - target_lamp).abs() < 0.008 {
            self.headlamp_power = target_lamp;
        }

        let target_brake = if is_braking { 1.0 } else { 0.0 };
        self.braking += (target_brake - self.braking) * (8.0 * dt).min(1.0);
        if (self.braking - target_brake).abs() < 0.01 {
            self.braking = target_brake;
        }
    }

    fn update_headlamp(&mut self, dt: f32, intensity_level: LightIntensity, animations_enabled: bool) {
        if !self.headlamp.enabled || self.headlamp_power <= 0.005 {
            self.headlamp.intensity = 0.0;
            self.headlamp.flicker = 1.0;
            self.dust_particles.clear();
            return;
        }

        let (base_intensity, color) = match intensity_level {
            LightIntensity::Off => (0.0, AnimationConfig::LIGHT_COLOR_DIM),
            LightIntensity::Dim => (AnimationConfig::LIGHT_INTENSITY_DIM, AnimationConfig::LIGHT_COLOR_DIM),
            LightIntensity::Medium => (AnimationConfig::LIGHT_INTENSITY_MEDIUM, AnimationConfig::LIGHT_COLOR_MEDIUM),
            LightIntensity::Bright => (AnimationConfig::LIGHT_INTENSITY_BRIGHT, AnimationConfig::LIGHT_COLOR_BRIGHT),
            LightIntensity::Maximum => (AnimationConfig::LIGHT_INTENSITY_MAXIMUM, AnimationConfig::LIGHT_COLOR_MAXIMUM),
        };
        self.headlamp.color = color;

        if !animations_enabled {
            self.headlamp.flicker = 1.0;
        } else {
            self.flicker_timer_ms += dt * 1000.0;
            if self.flicker_timer_ms >= AnimationConfig::LIGHT_FLICKER_INTERVAL_MS {
                self.flicker_timer_ms = 0.0;
                let var = AnimationConfig::LIGHT_FLICKER_VARIATION * 0.65;
                let mut flicker = self.rng.range(
                    AnimationConfig::LIGHT_FLICKER_BASE - var,
                    AnimationConfig::LIGHT_FLICKER_BASE + var,
                );
                if self.rng.next_f32() < AnimationConfig::LIGHT_FLICKER_SPIKE_CHANCE {
                    flicker *= AnimationConfig::LIGHT_FLICKER_SPIKE_AMOUNT;
                }
                self.headlamp.flicker = flicker;
            }
        }

        self.headlamp.intensity = base_intensity * self.headlamp_power * self.headlamp.flicker;

        if self.headlamp.dust_enabled && self.headlamp.intensity > 0.12 && animations_enabled {
            if self.dust_particles.len() < TrainGeometry::DUST_PARTICLES_COUNT
                && self.dust_particles.len() < TrainGeometry::DUST_MAX_PARTICLES
                && self.rng.next_f32() < 0.30
            {
                let d = DustParticle {
                    beam_t: self.rng.range(0.08, 0.92),
                    lateral_ratio: self.rng.range(-0.45, 0.45),
                    size: self.rng.range(AnimationConfig::DUST_SIZE_MIN, AnimationConfig::DUST_SIZE_MAX),
                    life: 1.0,
                    v_t: self.rng.range(-0.02, 0.03),
                    v_lat: self.rng.range(-0.04, 0.04),
                };
                self.dust_particles.push(d);
            }
            let rng = &mut self.rng;
            self.dust_particles.retain_mut(|p| p.update(dt, rng));
        } else {
            self.dust_particles.clear();
        }
    }

    pub fn step(
        &mut self,
        dt: f32,
        state: LocomotiveState,
        prev_x: f32,
        current_x: f32,
        train_y: f32,
        wheel_angle: f32,
        pressure_ratio: f32,
        intensity_level: LightIntensity,
        is_braking: bool,
        animations_enabled: bool,
    ) -> LocomotiveFrameState {
        self.elapsed_time += dt;
        self.update_thermal_state(dt, state, is_braking);
        self.update_headlamp(dt, intensity_level, animations_enabled);

        let signed_dx = current_x - prev_x;
        let dx = signed_dx.abs();
        let speed_px = if dt > 1e-6 { dx / dt } else { 0.0 };

        let target_rpm = if state == LocomotiveState::Running {
            let speed_boost = (speed_px * 0.45).min(85.0);
            AnimationConfig::WHEEL_CRUISE_DEG_PER_SEC + speed_boost
        } else if dx > 0.005 {
            (dx / TrainGeometry::WHEEL_RADIUS).to_degrees() / dt.max(1e-3)
        } else {
            0.0
        }
        .min(225.0);

        let rpm_step = AnimationConfig::WHEEL_ACCEL_DEG_PER_SEC2 * dt;
        if (target_rpm - self.wheel_rpm_deg).abs() <= rpm_step {
            self.wheel_rpm_deg = target_rpm;
        } else {
            self.wheel_rpm_deg += (if target_rpm > self.wheel_rpm_deg { 1.0 } else { -1.0 }) * rpm_step;
        }

        let is_moving = self.wheel_rpm_deg > 1.5 || dx > 0.005;
        let new_wheel_angle = if is_moving && animations_enabled {
            let mut step_deg = self.wheel_rpm_deg * dt;
            if step_deg < 0.01 && dx > 0.001 {
                step_deg = (signed_dx / TrainGeometry::WHEEL_RADIUS).to_degrees();
            }
            (wheel_angle + step_deg).rem_euclid(360.0)
        } else {
            wheel_angle
        };

        let rad = new_wheel_angle.to_radians();
        let crank_dx = rad.cos() * TrainGeometry::CRANK_RADIUS;
        let crank_dy = rad.sin() * TrainGeometry::CRANK_RADIUS;
        let piston_offset = rad.cos() * TrainGeometry::CYLINDER_STROKE;
        let valve_offset = rad.sin() * 3.5;

        self.bell_chime_timer = (self.bell_chime_timer - dt).max(0.0);
        let (bounce_y, bell_swing_deg) = if animations_enabled {
            let rhythm_factor = (self.wheel_rpm_deg / AnimationConfig::WHEEL_CRUISE_DEG_PER_SEC).min(1.0);
            let bounce = if is_moving {
                (rad * 2.0).sin() * 0.65 * rhythm_factor
            } else {
                0.0
            };
            let bell = if self.bell_chime_timer > 0.0 {
                let chime_env = (self.bell_chime_timer / 0.6).min(1.0);
                (self.elapsed_time * 9.5).sin() * 14.0 * chime_env
            } else if is_moving {
                (self.elapsed_time * 7.2).sin() * 7.5 * rhythm_factor
            } else if state == LocomotiveState::Complete {
                (self.elapsed_time * 1.8).sin() * 1.5
            } else {
                0.0
            };
            (bounce, bell)
        } else {
            (0.0, 0.0)
        };

        let fire_intensity = if !animations_enabled {
            0.88 * self.boiler_heat
        } else {
            let target_flicker = self.rng.range(
                AnimationConfig::FIRE_MIN_INTENSITY,
                AnimationConfig::FIRE_MAX_INTENSITY,
            );
            self.smooth_fire_flicker += (target_flicker - self.smooth_fire_flicker) * (dt * 14.0).min(1.0);
            self.smooth_fire_flicker * self.boiler_heat
        };

        if animations_enabled {
            self.step_exhaust(
                dt,
                state,
                current_x,
                train_y + bounce_y,
                new_wheel_angle,
                is_moving,
                speed_px,
                is_braking,
            );
        }

        let train_vx = if dt > 1e-6 {
            (current_x - prev_x) / (dt * 60.0)
        } else {
            0.0
        };
        let rng = &mut self.rng;
        self.smoke_particles.retain_mut(|p| p.update(dt, train_vx, rng));
        self.steam_particles.retain_mut(|p| p.update(dt));
        self.spark_particles.retain_mut(|p| p.update(dt, train_vx));

        LocomotiveFrameState {
            current_x,
            train_y,
            bounce_y,
            wheel_angle: new_wheel_angle,
            crank_dx,
            crank_dy,
            piston_offset,
            valve_offset,
            bell_swing_deg,
            fire_intensity,
            boiler_heat: self.boiler_heat,
            braking: self.braking,
            pressure_ratio: pressure_ratio.clamp(0.0, 1.0),
            state,
            light_intensity_level: intensity_level,
            elapsed_time: self.elapsed_time,
            headlamp: self.headlamp.clone(),
            smoke_particles: self.smoke_particles.clone(),
            steam_particles: self.steam_particles.clone(),
            dust_particles: self.dust_particles.clone(),
            spark_particles: self.spark_particles.clone(),
        }
    }

    fn step_exhaust(
        &mut self,
        dt: f32,
        state: LocomotiveState,
        current_x: f32,
        train_y: f32,
        wheel_angle: f32,
        is_moving: bool,
        speed_px: f32,
        is_braking: bool,
    ) {
        let chimney_x = current_x + TrainGeometry::CHIMNEY_X_OFFSET + TrainGeometry::SMOKE_EMIT_X_OFFSET;
        let chimney_y = train_y + TrainGeometry::SMOKE_EMIT_Y_OFFSET;

        self.whistle_steam_timer = (self.whistle_steam_timer - dt).max(0.0);
        self.brake_steam_timer = (self.brake_steam_timer - dt).max(0.0);
        self.relief_steam_timer = (self.relief_steam_timer - dt).max(0.0);

        if self.whistle_steam_timer > 0.0 && self.rng.next_f32() < 0.75 {
            self.spawn_whistle_steam(current_x, train_y);
        }
        if self.relief_steam_timer > 0.0 && self.rng.next_f32() < 0.65 {
            self.spawn_relief_steam(current_x, train_y, 1);
        }
        if self.brake_steam_timer > 0.0 && self.rng.next_f32() < 0.60 {
            self.spawn_cylinder_steam(current_x, train_y, speed_px);
        }
        if is_braking && speed_px > 10.0 && self.rng.next_f32() < 0.75 {
            self.spawn_brake_sparks(current_x, train_y, speed_px);
        }

        let quadrant = ((wheel_angle / 90.0).floor() as i32).rem_euclid(4);
        let chuff_triggered = is_moving && quadrant != self.last_chuff_quadrant;
        self.last_chuff_quadrant = quadrant;

        match state {
            LocomotiveState::Complete => {
                self.smoke_cooldown = (self.smoke_cooldown - dt).max(0.0);
                let burst_chance = if self.smoke_cooldown > 0.0 { 0.38 } else { 0.24 };
                if self.rng.next_f32() < burst_chance {
                    self.spawn_smoke_burst(
                        chimney_x,
                        chimney_y,
                        1,
                        0.55,
                        0.15 * self.boiler_heat,
                        AnimationConfig::SMOKE_DECAY_RATE * 0.85,
                    );
                }
            }
            LocomotiveState::Cold | LocomotiveState::Stopping => {
                self.smoke_cooldown = (self.smoke_cooldown - dt).max(0.0);
                // Always-ready billowing white chimney smoke even when parked
                if self.rng.next_f32() < 0.36 {
                    self.spawn_smoke_burst(
                        chimney_x,
                        chimney_y,
                        1,
                        0.56,
                        0.16 * self.boiler_heat,
                        0.42,
                    );
                }
            }
            LocomotiveState::Paused => {
                if self.rng.next_f32() < 0.22 {
                    self.spawn_smoke_burst(chimney_x, chimney_y, 1, 0.50, 0.16 * self.boiler_heat, 0.65);
                }
            }
            LocomotiveState::Running => {
                if chuff_triggered {
                    self.spawn_smoke_burst(
                        chimney_x,
                        chimney_y,
                        AnimationConfig::SMOKE_PARTICLES_PER_FRAME,
                        1.18,
                        0.75 * self.boiler_heat,
                        AnimationConfig::SMOKE_DECAY_RATE,
                    );
                    self.spawn_cylinder_steam(current_x, train_y, speed_px);
                    if speed_px > 22.0 && self.rng.next_f32() < 0.65 {
                        self.spawn_chimney_sparks(chimney_x, chimney_y, 2);
                    }
                } else if is_moving {
                    if self.rng.next_f32() < 0.55 {
                        self.spawn_smoke_burst(
                            chimney_x,
                            chimney_y,
                            1,
                            0.88,
                            0.35 * self.boiler_heat,
                            AnimationConfig::SMOKE_DECAY_RATE,
                        );
                    }
                } else if self.rng.next_f32() < 0.35 {
                    self.spawn_smoke_burst(
                        chimney_x,
                        chimney_y,
                        1,
                        0.62,
                        0.25 * self.boiler_heat,
                        AnimationConfig::SMOKE_DECAY_RATE,
                    );
                }
            }
        }
    }

    fn spawn_smoke_burst(
        &mut self,
        chimney_x: f32,
        chimney_y: f32,
        count: usize,
        speed_scale: f32,
        ember: f32,
        decay_rate: f32,
    ) {
        for _ in 0..count {
            if self.smoke_particles.len() >= AnimationConfig::SMOKE_MAX_PARTICLES {
                break;
            }
            let angle = self.rng.range(-AnimationConfig::SMOKE_SPREAD_ANGLE, AnimationConfig::SMOKE_SPREAD_ANGLE);
            let speed = self.rng.range(0.5, 1.1) * speed_scale;
            self.smoke_particles.push(SmokeParticle {
                x: chimney_x + self.rng.range(-4.0, 4.0),
                y: chimney_y + self.rng.range(-2.0, 2.0),
                vx: angle.to_radians().sin() * speed,
                vy: -speed.abs(),
                life: 1.0,
                size: AnimationConfig::SMOKE_MIN_SIZE,
                ember_glow: ember,
                decay_rate,
            });
        }
    }

    fn spawn_chimney_sparks(&mut self, chimney_x: f32, chimney_y: f32, count: usize) {
        for _ in 0..count {
            if self.spark_particles.len() >= AnimationConfig::SPARK_MAX_PARTICLES {
                break;
            }
            self.spark_particles.push(SparkParticle {
                x: chimney_x + self.rng.range(-3.0, 3.0),
                y: chimney_y,
                vx: self.rng.range(-1.4, 0.8),
                vy: self.rng.range(-3.6, -2.0),
                life: 1.0,
                size: self.rng.range(1.2, 2.1),
                gravity: 5.2,
                decay_rate: self.rng.range(1.4, 2.1),
            });
        }
    }

    fn spawn_brake_sparks(&mut self, current_x: f32, train_y: f32, speed_px: f32) {
        let rail_touch_y = train_y + TrainGeometry::RAIL_TOUCH_Y_OFFSET - 1.5;
        let speed_factor = (speed_px / 60.0).clamp(0.5, 1.5);
        for wheel_idx in [1usize, 2usize] {
            if self.spark_particles.len() >= AnimationConfig::SPARK_MAX_PARTICLES {
                break;
            }
            let wx = current_x + TrainGeometry::WHEEL_POSITIONS[wheel_idx];
            self.spark_particles.push(SparkParticle {
                x: wx + self.rng.range(-4.0, 4.0),
                y: rail_touch_y,
                vx: self.rng.range(-2.8, -0.8) * speed_factor,
                vy: self.rng.range(-1.8, -0.3),
                life: 1.0,
                size: self.rng.range(1.2, 2.2),
                gravity: 8.5,
                decay_rate: self.rng.range(2.2, 3.2),
            });
        }
    }

    fn spawn_cylinder_steam(&mut self, current_x: f32, train_y: f32, speed_px: f32) {
        let emit_x = current_x + TrainGeometry::CYLINDER_X_OFFSET + 6.0;
        let emit_y = train_y + TrainGeometry::CYLINDER_Y_OFFSET + TrainGeometry::CYLINDER_HEIGHT;
        let burst = if speed_px > 20.0 { 3 } else { 2 };
        for _ in 0..burst {
            if self.steam_particles.len() >= AnimationConfig::STEAM_MAX_PARTICLES {
                break;
            }
            self.steam_particles.push(SteamParticle {
                x: emit_x + self.rng.range(-4.0, 4.0),
                y: emit_y + self.rng.range(0.0, 3.0),
                vx: self.rng.range(-1.6, -0.3),
                vy: self.rng.range(0.25, 0.9),
                life: 1.0,
                size: AnimationConfig::STEAM_MIN_SIZE,
                max_size: 15.0,
                decay_rate: 1.35,
            });
        }
    }

    fn spawn_relief_steam(&mut self, current_x: f32, train_y: f32, count: usize) {
        let valve_x = current_x + TrainGeometry::VALVE_X_OFFSET;
        let valve_y = train_y + 10.0;
        for _ in 0..count {
            if self.steam_particles.len() >= AnimationConfig::STEAM_MAX_PARTICLES {
                break;
            }
            self.steam_particles.push(SteamParticle {
                x: valve_x + self.rng.range(-2.0, 2.0),
                y: valve_y,
                vx: self.rng.range(-0.35, 0.35),
                vy: self.rng.range(-2.6, -1.6),
                life: 1.0,
                size: AnimationConfig::STEAM_MIN_SIZE,
                max_size: 19.0,
                decay_rate: 1.05,
            });
        }
    }

    fn spawn_whistle_steam(&mut self, current_x: f32, train_y: f32) {
        if self.steam_particles.len() >= AnimationConfig::STEAM_MAX_PARTICLES {
            return;
        }
        let wx = current_x + TrainGeometry::WHISTLE_X_OFFSET;
        let wy = train_y + TrainGeometry::WHISTLE_Y_OFFSET;
        self.steam_particles.push(SteamParticle {
            x: wx + self.rng.range(-1.5, 1.5),
            y: wy,
            vx: self.rng.range(-0.55, 0.25),
            vy: self.rng.range(-3.0, -2.0),
            life: 1.0,
            size: AnimationConfig::STEAM_MIN_SIZE,
            max_size: 17.0,
            decay_rate: 1.25,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_progress_respects_pause_deceleration_and_moves_forward() {
        let (p1, _, v1) = advance_smooth_progress(0.05, LocomotiveState::Running, 0.0, 0.5, 0.0, 0.0, 0.0, 0.003);
        assert!(p1 > 0.0 && v1 > 0.0);

        let (p2, _, v2) = advance_smooth_progress(0.05, LocomotiveState::Paused, p1, 0.5, 0.0, v1, 0.0, 0.003);
        assert!(v2 <= v1);
        assert!(p2 >= p1);
    }

    #[test]
    fn running_chuff_and_triggers_emit_particles() {
        let mut sim = LocomotiveSimulation::default();
        sim.trigger_start();
        for step in 0..30 {
            let prev = 20.0 + step as f32 * 4.0;
            let frame = sim.step(
                0.03,
                LocomotiveState::Running,
                prev,
                prev + 4.0,
                84.0,
                (step as f32) * 18.0,
                0.5,
                LightIntensity::Medium,
                false,
                true,
            );
            if step == 29 {
                assert!(frame.boiler_heat > 0.3);
                assert!(!frame.smoke_particles.is_empty());
                assert!(!frame.steam_particles.is_empty());
            }
        }
    }

    #[test]
    fn idle_cold_locomotive_keeps_steam_fire_and_headlamp_active() {
        let mut sim = LocomotiveSimulation::default();
        let mut frame = None;
        for _ in 0..25 {
            frame = Some(sim.step(
                0.033,
                LocomotiveState::Cold,
                20.0,
                20.0,
                84.0,
                0.0,
                0.0,
                LightIntensity::Medium,
                false,
                true,
            ));
        }
        let frame = frame.expect("frame should be produced");
        assert!(frame.boiler_heat >= 0.65);
        assert!(frame.fire_intensity > 0.3);
        assert!(frame.headlamp.intensity > 0.3);
        assert!(!frame.smoke_particles.is_empty());
    }
}
