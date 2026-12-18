use crate::presentation::widgets::locomotive::config::{AnimationConfig, TrainGeometry};

/// Fast deterministic PRNG so particle emission never touches OS entropy.
#[derive(Debug, Clone)]
pub struct FastRng {
    state: u64,
}

impl FastRng {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0x427_1889_cafe_u64 } else { seed },
        }
    }

    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        ((x >> 40) as f32) / 16_777_215.0
    }

    #[inline]
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + self.next_f32() * (hi - lo)
    }
}

#[derive(Debug, Clone)]
pub struct SmokeParticle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub size: f32,
    pub ember_glow: f32,
    pub decay_rate: f32,
}

impl SmokeParticle {
    pub fn update(&mut self, dt: f32, train_vx: f32, rng: &mut FastRng) -> bool {
        self.x += (self.vx - train_vx * 0.25) * dt * 60.0;
        self.y += self.vy * dt * 60.0;
        self.vx += rng.range(-0.2, 0.2) * dt * 10.0;
        self.vy -= rng.range(0.125, 0.225) * dt * 10.0;
        self.life = (self.life - dt * self.decay_rate).max(0.0);
        self.ember_glow = (self.ember_glow - dt * 1.8).max(0.0);
        let age = 1.0 - self.life;
        self.size = AnimationConfig::SMOKE_MIN_SIZE
            + age * (AnimationConfig::SMOKE_MAX_SIZE - AnimationConfig::SMOKE_MIN_SIZE);
        self.life > 0.0
    }
}

#[derive(Debug, Clone)]
pub struct SteamParticle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub size: f32,
    pub max_size: f32,
    pub decay_rate: f32,
}

impl SteamParticle {
    pub fn update(&mut self, dt: f32) -> bool {
        self.x += self.vx * dt * 60.0;
        self.y += self.vy * dt * 60.0;
        self.vx *= (1.0 - dt * 2.5).max(0.0);
        self.vy -= dt * 3.0;
        self.life = (self.life - dt * self.decay_rate).max(0.0);
        let age = 1.0 - self.life;
        self.size = AnimationConfig::STEAM_MIN_SIZE
            + age * (self.max_size - AnimationConfig::STEAM_MIN_SIZE);
        self.life > 0.0
    }
}

#[derive(Debug, Clone)]
pub struct DustParticle {
    pub beam_t: f32,
    pub lateral_ratio: f32,
    pub size: f32,
    pub life: f32,
    pub v_t: f32,
    pub v_lat: f32,
}

impl DustParticle {
    pub fn update(&mut self, dt: f32, rng: &mut FastRng) -> bool {
        self.beam_t += (self.v_t + rng.range(-0.04, 0.04)) * dt;
        self.lateral_ratio += (self.v_lat + rng.range(-0.15, 0.15)) * dt;
        self.beam_t = self.beam_t.clamp(0.04, 0.96);
        self.lateral_ratio = self.lateral_ratio.clamp(-0.48, 0.48);
        self.life = (self.life - dt / TrainGeometry::DUST_PARTICLE_LIFETIME).max(0.0);
        self.life > 0.0
    }
}

#[derive(Debug, Clone)]
pub struct SparkParticle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub size: f32,
    pub gravity: f32,
    pub decay_rate: f32,
}

impl SparkParticle {
    pub fn update(&mut self, dt: f32, train_vx: f32) -> bool {
        self.x += (self.vx - train_vx * 0.15) * dt * 60.0;
        self.y += self.vy * dt * 60.0;
        self.vy += self.gravity * dt;
        self.vx *= (1.0 - dt * 1.4).max(0.0);
        self.life = (self.life - dt * self.decay_rate).max(0.0);
        self.life > 0.0
    }
}
