use rodio::{Decoder, OutputStream, Sink, Source};
use std::f32::consts::TAU;
use std::io::Cursor;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

/// Mechanical steampunk & clockwork automaton sound effects synthesized in-memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundEffect {
    SwitchClick,
    GearTick,
    SteamHiss,
    BoilerRumble,
    PneumaticWhoosh,
    ArchiveStamp,
    TrainWhistle,
    BrassAlarm,
}

impl SoundEffect {
    pub const ALL: [(Self, &'static str); 8] = [
        (Self::SwitchClick, "Рычаг и ключ"),
        (Self::GearTick, "Часовой ход"),
        (Self::SteamHiss, "Спуск пара"),
        (Self::BoilerRumble, "Топка котла"),
        (Self::PneumaticWhoosh, "Пневмоклапан"),
        (Self::ArchiveStamp, "Звон автоматона"),
        (Self::TrainWhistle, "Гудок экспресса"),
        (Self::BrassAlarm, "Телеграф тревоги"),
    ];
}

struct AudioCommand {
    effect: SoundEffect,
    volume: f32,
}

static AUDIO_TX: OnceLock<mpsc::Sender<AudioCommand>> = OnceLock::new();

fn init_audio_worker() -> &'static mpsc::Sender<AudioCommand> {
    AUDIO_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        std::thread::Builder::new()
            .name("steampunk-audio".to_owned())
            .spawn(move || {
                let Ok((_stream, stream_handle)) = OutputStream::try_default() else {
                    while rx.recv().is_ok() {}
                    return;
                };
                let mut last_played = Instant::now() - Duration::from_secs(1);

                while let Ok(cmd) = rx.recv() {
                    let now = Instant::now();
                    if now.duration_since(last_played) < Duration::from_millis(40) {
                        continue;
                    }
                    last_played = now;

                    let wav = synthesize_effect_wav(cmd.effect);
                    if let Ok(decoder) = Decoder::new(Cursor::new(wav))
                        && let Ok(sink) = Sink::try_new(&stream_handle)
                    {
                        sink.set_volume(cmd.volume.clamp(0.0, 1.0));
                        sink.append(decoder.amplify(1.0));
                        sink.detach();
                    }
                }
            })
            .ok();
        tx
    })
}

/// Plays a steampunk mechanical sound asynchronously if `enabled` is true.
pub fn play_effect(effect: SoundEffect, enabled: bool, volume: f32) {
    if !enabled || volume <= 0.01 {
        return;
    }
    let _ = init_audio_worker().send(AudioCommand { effect, volume });
}

/// Synthesizes a 44.1 kHz 16-bit mono PCM WAV buffer for the requested effect.
#[must_use]
pub fn synthesize_effect_wav(effect: SoundEffect) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 44_100;
    let samples: Vec<i16> = match effect {
        SoundEffect::SwitchClick => gen_switch_click(SAMPLE_RATE),
        SoundEffect::GearTick => gen_gear_tick(SAMPLE_RATE),
        SoundEffect::SteamHiss => gen_steam_hiss(SAMPLE_RATE),
        SoundEffect::BoilerRumble => gen_boiler_rumble(SAMPLE_RATE),
        SoundEffect::PneumaticWhoosh => gen_pneumatic_whoosh(SAMPLE_RATE),
        SoundEffect::ArchiveStamp => gen_archive_stamp(SAMPLE_RATE),
        SoundEffect::TrainWhistle => gen_train_whistle(SAMPLE_RATE),
        SoundEffect::BrassAlarm => gen_brass_alarm(SAMPLE_RATE),
    };
    encode_wav_pcm16(SAMPLE_RATE, &samples)
}

#[inline]
fn lcg_noise(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    ((*seed >> 16) as f32 / 32768.0) - 1.0
}

#[inline]
fn to_i16(sample: f32) -> i16 {
    (sample * 32_767.0).clamp(-32_767.0, 32_767.0) as i16
}

/// Heavy brass lever & clockwork latch (mahogany housing thud + crisp spring rebound).
fn gen_switch_click(sr: u32) -> Vec<i16> {
    let len = (sr as f32 * 0.11) as usize;
    let mut seed = 0x1885_0001_u32;
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let wood_f = 195.0 - 95.0 * (1.0 - (-t * 95.0).exp());
            let wood = (-t * 68.0).exp() * (TAU * wood_f * t).sin() * 0.48;
            let latch = (-t * 140.0).exp()
                * ((TAU * 1580.0 * t).sin() * 0.32
                    + (TAU * 2840.0 * t).sin() * 0.18
                    + lcg_noise(&mut seed) * 0.14);
            let t2 = (t - 0.028).max(0.0);
            let rebound = if t >= 0.028 {
                (-t2 * 165.0).exp()
                    * ((TAU * 2120.0 * t2).sin() * 0.34 + (TAU * 3480.0 * t2).sin() * 0.14)
            } else {
                0.0
            };
            to_i16((wood + latch + rebound) * 0.72)
        })
        .collect()
}

/// Authentic Valadilène clockwork escapement ratchet (3 delicate bronze gear teeth ticks).
fn gen_gear_tick(sr: u32) -> Vec<i16> {
    let len = (sr as f32 * 0.095) as usize;
    let mut seed = 0x1885_0002_u32;
    let strikes = [(0.0_f32, 1.0_f32, 1140.0_f32), (0.022, 0.78, 1290.0), (0.044, 0.56, 1180.0)];
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let mut sum = 0.0_f32;
            let noise = lcg_noise(&mut seed);
            for &(onset, amp, base_f) in &strikes {
                if t >= onset {
                    let dt = t - onset;
                    let env = (-dt * 145.0).exp();
                    let tone = (TAU * base_f * dt).sin() * 0.52
                        + (TAU * base_f * 2.12 * dt).sin() * 0.28
                        + (TAU * base_f * 3.41 * dt).sin() * 0.12
                        + noise * 0.10;
                    sum += tone * env * amp;
                }
            }
            to_i16(sum * 0.62)
        })
        .collect()
}

/// Pressurized brass steam valve release with metallic clack and shaped dual-band hiss.
fn gen_steam_hiss(sr: u32) -> Vec<i16> {
    let dur = 0.52_f32;
    let len = (sr as f32 * dur) as usize;
    let mut seed: u32 = 0x5EED_1885;
    let mut low_pink = 0.0_f32;
    let mut mid_pink = 0.0_f32;
    let mut sputter = 1.0_f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let valve_clack = (-t * 170.0).exp() * (TAU * 920.0 * t).sin() * 0.24;
            let attack = (t / 0.03).min(1.0);
            let decay = (-t * 4.4).exp() * ((dur - t) / 0.08).clamp(0.0, 1.0);
            let white = lcg_noise(&mut seed);
            low_pink = low_pink * 0.90 + white * 0.10;
            mid_pink = mid_pink * 0.62 + white * 0.38;
            if i % 320 == 0 {
                sputter = 0.78 + (lcg_noise(&mut seed) * 0.22).abs();
            }
            let hiss = (low_pink * 0.55 + mid_pink * 0.32 + white * 0.13) * sputter;
            to_i16((valve_clack + hiss * attack * decay * 1.15) * 0.55)
        })
        .collect()
}

/// Deep locomotive firebox roar & heavy cast-iron boiler latch engagement.
fn gen_boiler_rumble(sr: u32) -> Vec<i16> {
    let dur = 0.55_f32;
    let len = (sr as f32 * dur) as usize;
    let mut seed: u32 = 0xB011_E201;
    let mut lp = 0.0_f32;
    let mut crackle_lp = 0.0_f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let attack = (t / 0.065).min(1.0);
            let decay = (-t * 3.2).exp() * ((dur - t) / 0.10).clamp(0.0, 1.0);
            let n = lcg_noise(&mut seed);
            lp = lp * 0.92 + n * 0.08;
            crackle_lp = crackle_lp * 0.75 + (if n.abs() > 0.92 { n } else { 0.0 }) * 0.25;
            let sub = (TAU * 58.0 * t).sin() * 0.45
                + (TAU * 87.0 * t).sin() * 0.24
                + (TAU * 116.0 * t).sin() * 0.12;
            let t_latch = (t - 0.032).max(0.0);
            let latch = if t >= 0.032 {
                (-t_latch * 95.0).exp() * (TAU * 260.0 * t_latch).sin() * 0.28
            } else {
                0.0
            };
            to_i16(((sub + lp * 1.6 + crackle_lp * 0.8) * attack * decay + latch) * 0.56)
        })
        .collect()
}

/// Soft brass pneumatic air-lock slide with subtle seal click at the end.
fn gen_pneumatic_whoosh(sr: u32) -> Vec<i16> {
    let dur = 0.26_f32;
    let len = (sr as f32 * dur) as usize;
    let mut seed: u32 = 0xAE20_1901;
    let mut lp = 0.0_f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let env = (t / 0.045).min(1.0) * (-t * 9.5).exp();
            let n = lcg_noise(&mut seed);
            let coeff = 0.68 + 0.22 * (t / dur);
            lp = lp * coeff + n * (1.0 - coeff);
            let seal_t = (t - 0.18).max(0.0);
            let seal = if t >= 0.18 {
                (-seal_t * 150.0).exp() * (TAU * 1420.0 * seal_t).sin() * 0.18
            } else {
                0.0
            };
            to_i16((lp * env * 1.2 + seal) * 0.58)
        })
        .collect()
}

/// Syberia-inspired Oscar automaton two-note brass music-box chime (A4 -> E5).
fn gen_archive_stamp(sr: u32) -> Vec<i16> {
    let dur = 0.78_f32;
    let len = (sr as f32 * dur) as usize;
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let mut sum = 0.0_f32;
            for &(onset, f0, amp) in &[(0.0_f32, 440.0_f32, 0.55_f32), (0.095, 659.25, 0.62)] {
                if t >= onset {
                    let dt = t - onset;
                    let atk = (dt / 0.005).min(1.0);
                    let tail = ((dur - t) / 0.08).clamp(0.0, 1.0);
                    let vibrato = 1.0 + 0.0025 * (TAU * 5.2 * dt).sin();
                    let p1 = (TAU * f0 * vibrato * dt).sin() * 0.56 * (-dt * 4.2).exp();
                    let p2 = (TAU * f0 * 2.0 * dt).sin() * 0.26 * (-dt * 6.5).exp();
                    let p3 = (TAU * f0 * 2.98 * dt).sin() * 0.15 * (-dt * 11.0).exp();
                    let p4 = (TAU * f0 * 4.12 * dt).sin() * 0.08 * (-dt * 18.0).exp();
                    sum += (p1 + p2 + p3 + p4) * atk * tail * amp;
                }
            }
            to_i16(sum * 0.72)
        })
        .collect()
}

/// Deep 4-chime European/Syberia steam locomotive whistle with pressure portamento and breath.
fn gen_train_whistle(sr: u32) -> Vec<i16> {
    let dur = 0.95_f32;
    let len = (sr as f32 * dur) as usize;
    let mut seed: u32 = 0xC413_1885;
    let mut lp_noise = 0.0_f32;
    let mut p1 = 0.0_f32;
    let mut p2 = 0.0_f32;
    let mut p3 = 0.0_f32;
    let mut p4 = 0.0_f32;
    let dt = 1.0 / sr as f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let attack = (t / 0.075).min(1.0);
            let release = ((dur - t) / 0.26).clamp(0.0, 1.0);
            let env = attack * release;
            let glide = 1.0 - 0.07 * (-t * 18.0).exp();
            let warble = 1.0 + 0.004 * (TAU * 4.8 * t).sin();
            p1 += TAU * 293.66 * glide * warble * dt; // D4
            p2 += TAU * 349.23 * glide * warble * dt; // F4
            p3 += TAU * 440.00 * glide * warble * dt; // A4
            p4 += TAU * 587.33 * glide * warble * dt; // D5
            let chord = p1.sin() * 0.34
                + p2.sin() * 0.27
                + p3.sin() * 0.24
                + p4.sin() * 0.15;
            lp_noise = lp_noise * 0.80 + lcg_noise(&mut seed) * 0.20;
            to_i16((chord + lp_noise * 0.14) * env * 0.62)
        })
        .collect()
}

/// Vintage brass station telegraph double-bell for alerts and emergency stops.
fn gen_brass_alarm(sr: u32) -> Vec<i16> {
    let dur = 0.56_f32;
    let len = (sr as f32 * dur) as usize;
    (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let mut sum = 0.0_f32;
            for &(onset, amp) in &[(0.0_f32, 0.72_f32), (0.19, 0.58)] {
                if t >= onset {
                    let dt = t - onset;
                    let atk = (dt / 0.003).min(1.0);
                    let tail = ((dur - t) / 0.06).clamp(0.0, 1.0);
                    let bell = (TAU * 783.99 * dt).sin() * 0.52 * (-dt * 7.5).exp()
                        + (TAU * 1174.66 * dt).sin() * 0.30 * (-dt * 9.5).exp()
                        + (TAU * 1864.66 * dt).sin() * 0.18 * (-dt * 15.0).exp();
                    sum += bell * atk * tail * amp;
                }
            }
            to_i16(sum * 0.70)
        })
        .collect()
}

fn encode_wav_pcm16(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesized_wavs_have_valid_riff_headers_and_decode() {
        for (effect, _) in SoundEffect::ALL {
            let wav = synthesize_effect_wav(effect);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert!(wav.len() > 44);
            let dec = Decoder::new(Cursor::new(wav));
            assert!(dec.is_ok(), "failed to decode {effect:?}");
        }
    }
}
