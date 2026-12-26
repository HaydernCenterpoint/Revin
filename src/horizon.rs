//! The moving dithered horizon. A worker renders each frame, so the UI thread only uploads it.
use std::sync::atomic::{AtomicBool, Ordering};
use crate::ui::{Color32, ColorImage, Context};
use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

/// The light drifts slowly, and every frame also draws the whole window again.
const FRAME: Duration = Duration::from_millis(83);
/// Behind another window few frames are enough.
const FRAME_BEHIND: Duration = Duration::from_millis(250);
pub const GLASS: [usize; 2] = [240, 160];
/// Soft lights behind Liquid Glass. The window scales them up.
pub const LIGHTS: [usize; 2] = [96, 60];

/// Stable per-pixel noise in 0..1 so the dither pattern does not shimmer between frames.
pub fn hash(x: u32, y: u32, salt: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ salt.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.
}

/// Light across the band by signed distance from its rim, as RGB in 0..255: blue haze on top,
/// a white and orange core and a thin red rim on the lower edge.
struct Profile(Vec<[f32; 3]>);

impl Profile {
    const FROM: f32 = -0.8;
    const TO: f32 = 0.3;
    const STEPS: usize = 4096;

    fn new(blur: f32) -> Self {
        const LAYERS: [(f32, f32, [f32; 3]); 7] = [
            (-0.17, 0.12, [12., 30., 74.]),
            (-0.1, 0.06, [36., 96., 200.]),
            (-0.052, 0.026, [130., 165., 210.]),
            (-0.028, 0.012, [240., 210., 165.]),
            (-0.014, 0.009, [250., 128., 40.]),
            (-0.002, 0.006, [222., 40., 22.]),
            (0.02, 0.03, [55., 10., 6.]),
        ];
        Self(
            (0..Self::STEPS)
                .map(|i| {
                    let d = Self::FROM + (Self::TO - Self::FROM) * i as f32 / Self::STEPS as f32;
                    LAYERS.iter().fold([0.; 3], |sum, (center, width, color)| {
                        let light = (-((d - center) / (width + blur)).powi(2)).exp();
                        std::array::from_fn(|c| sum[c] + light * color[c])
                    })
                })
                .collect(),
        )
    }

    fn at(&self, d: f32) -> [f32; 3] {
        let i = (d - Self::FROM) / (Self::TO - Self::FROM) * Self::STEPS as f32;
        if i < 0. {
            return [0.; 3];
        }
        self.0.get(i as usize).copied().unwrap_or_default()
    }
}

/// The band's shape in one pixel column at time `t`.
struct Column {
    rim: f32,
    scale: f32,
    haze: f32,
    light: f32,
}

impl Column {
    fn new(x: f32, t: f32) -> Self {
        let t = t * 1.6;
        // Slow swell along the rim, curtains in the haze, and a glint that crosses the horizon.
        let swell = 0.022 * (x * 4.6 - t * 0.42).sin() + 0.008 * (x * 10.5 + t * 0.61).sin();
        let curtain = 0.30 * (x * 5.2 - t * 0.55).sin() + 0.16 * (x * 12.7 + t * 0.83).sin();
        let glint_x = (t * 0.085).fract() * 1.7 - 0.35;
        let glint = (-((x - glint_x) / 0.11).powi(2)).exp();
        let pulse = 0.14 * (x * 7.3 - t * 1.05).sin();
        Self {
            rim: 0.17 + 0.45 * x + 0.24 * x * x + swell,
            scale: 1. / (1. - 0.35 * x),
            haze: 1. / (1.08 + curtain + 0.35 * glint),
            light: (1. - 0.25 * x) * (1. + pulse + 0.55 * glint),
        }
    }

    fn light(&self, profile: &Profile, y: f32) -> [f32; 3] {
        let d = (y - self.rim) * self.scale;
        // Only the haze above the core stretches; the core and the red rim keep their thickness.
        let d = if d < -0.05 { -0.05 + (d + 0.05) * self.haze } else { d };
        profile.at(d).map(|v| (v * self.light).min(255.))
    }
}

/// Three slow colored lights as a translucent image.
pub fn lights(t: f32) -> ColorImage {
    const SOURCES: [([f32; 3], f32, f32, f32); 4] = [
        ([84., 150., 255.], 0.31, 0.0, 0.30),
        ([176., 112., 255.], 0.23, 2.1, 0.27),
        ([64., 214., 220.], 0.27, 4.2, 0.24),
        ([255., 140., 190.], 0.19, 5.3, 0.18),
    ];
    let [w, h] = LIGHTS;
    let sources = SOURCES.map(|(color, speed, phase, size)| {
        let a = t * speed + phase;
        let center = [0.5 + 0.42 * a.cos(), 0.5 + 0.40 * (a * 1.3 + phase).sin()];
        (color, center, size * (1. + 0.12 * (a * 2.1).sin()))
    });
    let pixels = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            let mut sum = [0.; 3];
            let mut light = 0.;
            for (color, [cx, cy], size) in sources {
                let d = ((x - cx) * 1.5).powi(2) + (y - cy).powi(2);
                let glow = (-d / (size * size)).exp();
                light += glow;
                for c in 0..3 {
                    sum[c] += color[c] * glow;
                }
            }
            let [r, g, b] = sum.map(|v| (v / light.max(1e-4)).min(255.) as u8);
            Color32::from_rgba_unmultiplied(r, g, b, (light.min(1.) * 92.) as u8)
        })
        .collect();
    ColorImage::new(LIGHTS, pixels)
}

struct Grain {
    threshold: f32,
    flicker: f32,
    specks: [f32; 3],
    phase: u8,
}

/// Renders frames of one size. The noise is fixed; only the light and the twinkle move.
pub struct Renderer {
    size: [usize; 2],
    grain: Vec<Grain>,
    sharp: Profile,
    blurred: Profile,
}

impl Renderer {
    pub fn new(size: [usize; 2]) -> Self {
        const BAYER: [f32; 16] = [
            0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.,
        ];
        let [w, h] = size;
        let grain = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as u32, (i / w) as u32);
                Grain {
                    threshold: (BAYER[((y % 4) * 4 + x % 4) as usize] + 0.5) / 16. - 0.5,
                    flicker: (0.8 + 0.4 * hash(x, y, 1)) / 51.,
                    specks: [2, 3, 4].map(|salt| hash(x, y, salt).powi(12) * 70.),
                    phase: (hash(x, y, 5) * 255.) as u8,
                }
            })
            .collect();
        Self {
            size,
            grain,
            sharp: Profile::new(0.),
            blurred: Profile::new(0.035),
        }
    }

    pub fn grain(&self, t: f32) -> ColorImage {
        let [w, h] = self.size;
        let columns: Vec<Column> = (0..w).map(|x| Column::new(x as f32 / w as f32, t)).collect();
        let twinkle: [f32; 256] = std::array::from_fn(|i| {
            0.7 + 0.3 * (t * 1.3 + i as f32 / 256. * std::f32::consts::TAU).sin()
        });
        let mut pixels = Vec::with_capacity(w * h);
        for (row, y) in self.grain.chunks_exact(w.max(1)).zip(0..h) {
            let y = y as f32 / h as f32;
            for (g, column) in row.iter().zip(&columns) {
                let light = column.light(&self.sharp, y);
                let dim = twinkle[g.phase as usize];
                let [r, gr, b] = std::array::from_fn(|c| {
                    let level = (light[c] * g.flicker + g.threshold).round().clamp(0., 5.) * 51.;
                    (7. + level * 0.94 + g.specks[c] * dim).min(255.) as u8
                });
                pixels.push(Color32::from_rgb(r, gr, b));
            }
        }
        ColorImage::new(self.size, pixels)
    }

    /// The blurred, darkened copy that frosted cards show.
    pub fn glass(&self, t: f32) -> ColorImage {
        let [w, h] = GLASS;
        let columns: Vec<Column> = (0..w).map(|x| Column::new(x as f32 / w as f32, t)).collect();
        let pixels = (0..w * h)
            .map(|i| {
                let [r, g, b] = columns[i % w].light(&self.blurred, (i / w) as f32 / h as f32);
                Color32::from_rgb(
                    (20. + r * 0.17) as u8,
                    (20. + g * 0.17) as u8,
                    (22. + b * 0.17) as u8,
                )
            })
            .collect();
        ColorImage::new(GLASS, pixels)
    }
}

pub struct Frame {
    pub size: [usize; 2],
    pub grain: ColorImage,
    pub glass: ColorImage,
}

/// Something else redraws the window at the same pace, so a new frame only has to wait for it.
/// Two clocks would draw the whole window twice as often.
static CARRIED: AtomicBool = AtomicBool::new(false);

pub fn carry(on: bool) {
    CARRIED.store(on, Ordering::Release);
}

fn wake(ctx: &Context) {
    if !CARRIED.load(Ordering::Acquire) {
        ctx.request_repaint();
    }
}

/// Renders one frame per request, at a slow pace, and wakes the UI when it is ready.
/// The thread ends when this is dropped.
pub struct Worker {
    requests: Sender<([usize; 2], f32, Duration)>,
    frames: Receiver<Frame>,
    busy: bool,
}

impl Worker {
    pub fn new(ctx: &Context) -> Self {
        let (requests, jobs) = channel::<([usize; 2], f32, Duration)>();
        let (done, frames) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut renderer: Option<Renderer> = None;
            let mut next = Instant::now();
            while let Ok((size, t, pace)) = jobs.recv() {
                if size == LIGHTS {
                    let image = lights(t);
                    let frame = Frame { size, glass: image.clone(), grain: image };
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                    next = Instant::now() + pace;
                    if done.send(frame).is_err() {
                        return;
                    }
                    wake(&ctx);
                    continue;
                }
                if renderer.as_ref().is_none_or(|r| r.size != size) {
                    renderer = Some(Renderer::new(size));
                }
                let Some(r) = &renderer else { continue };
                let frame = Frame { size, grain: r.grain(t), glass: r.glass(t) };
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                next = Instant::now() + pace;
                if done.send(frame).is_err() {
                    return;
                }
                wake(&ctx);
            }
        });
        Self { requests, frames, busy: false }
    }

    pub fn take(&mut self) -> Option<Frame> {
        carry(false);
        let frame = self.frames.try_recv().ok()?;
        self.busy = false;
        Some(frame)
    }

    pub fn request(&mut self, size: [usize; 2], t: f32, in_front: bool) {
        if !self.busy {
            let pace = if in_front { FRAME } else { FRAME_BEHIND };
            self.busy = self.requests.send((size, t, pace)).is_ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_horizon_moves_but_its_noise_stays_put() {
        let r = Renderer::new([160, 100]);
        let (a, b) = (r.grain(0.), r.grain(3.));
        assert_eq!(a, r.grain(0.));
        assert_ne!(a, b);
        // Far below the band nothing but the twinkle changes, so no pixel jumps.
        for (p, q) in a.pixels().iter().zip(b.pixels()).skip(160 * 99).take(40) {
            assert!(p.r().abs_diff(q.r()) <= 45);
        }
        assert_ne!(r.glass(0.), r.glass(3.));
    }

    #[test]
    fn the_worker_renders_one_frame_per_request() {
        let mut worker = Worker::new(&Context::default());
        worker.request([32, 20], 1., true);
        worker.request([64, 40], 1., true);
        let frame = worker.frames.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(frame.size, [32, 20]);
        assert!(worker.frames.recv_timeout(Duration::from_millis(120)).is_err());
    }
}
