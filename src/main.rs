#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod motd;

use macroquad::audio::{load_sound_from_bytes, play_sound, PlaySoundParams, Sound};
use macroquad::prelude::*;
use macroquad::rand::gen_range;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

// ---------------------------------------------------------------- tuning

const TOUCH_KILL_TIME: f32 = 0.5; // seconds a snail must touch the cursor (killer mode only)
const SPAWN_EVERY: f32 = 60.0; // a new snail every minute
const TRAIL_LIFE: f32 = 10.0; // slime trail lasts 10 s
const BLOOD_LIFE: f32 = 60.0; // blood splat lasts 1 min
const KILLER_UNLOCK: f32 = 600.0; // 10 min without cheats
const BODY_RADIUS: f32 = 12.0; // touch radius around the snail's body
const KILL_RADIUS: f32 = 18.0; // click radius in killer mode
const CROWN_TIME: f32 = 3600.0; // survive 1 hour to be crowned
const CROWN_SCENE: f32 = 6.5; // length of the crowning scene
const FLY_TIME: f32 = 2.9; // stat box slides in, crown flies into it, box slides out
const STAT_Y: f32 = 120.0; // where the stat box sits during the fly-in
const CAMP_RADIUS: f32 = 160.0; // anti-camping: staying inside this circle...
const CAMP_LIMIT: f32 = 30.0; // ...this long in killer mode suspends it
const CAMP_WARN: f32 = 20.0; // warning shown from here on
const SNALY: Color = Color::new(0.98, 0.55, 0.15, 1.0); // Snaly the shopkeeper's shell

const PALETTE: [(&str, u32); 12] = [
    ("Coral", 0xFF7F6E),
    ("Peach", 0xFFB38A),
    ("Butter", 0xF6D86B),
    ("Mint", 0x7FE0B0),
    ("Seafoam", 0x5CC8C0),
    ("Sky", 0x7EC8F8),
    ("Periwinkle", 0x9AA5FF),
    ("Lavender", 0xC3A2F5),
    ("Lilac", 0xE3A6E8),
    ("Rose", 0xFF8FB8),
    ("Bubblegum", 0xFF5FA2),
    ("Pearl", 0xEDE6DA),
];

const BG: Color = Color::new(0.11, 0.17, 0.13, 1.0);
const PANEL: Color = Color::new(0.07, 0.10, 0.08, 0.96);
const INK: Color = Color::new(0.93, 0.95, 0.90, 1.0);
const DIM: Color = Color::new(0.62, 0.70, 0.63, 1.0);
const ACCENT: Color = Color::new(0.50, 0.88, 0.69, 1.0);
const DANGER: Color = Color::new(0.95, 0.30, 0.30, 1.0);
const GOLD: Color = Color::new(1.0, 0.82, 0.35, 1.0);
const CHEAT: Color = Color::new(1.0, 0.55, 0.20, 1.0);

fn hex(c: u32) -> Color {
    Color::from_rgba((c >> 16) as u8, (c >> 8) as u8, c as u8, 255)
}
fn pal(i: usize) -> Color {
    hex(PALETTE[i % PALETTE.len()].1)
}
fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        1.0,
    )
}
fn alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, a)
}
fn fmt_time(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

// ---------------------------------------------------------------- sound effects (synthesized, no files)

const SR: f32 = 44_100.0;

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

fn wav(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&(SR as u32).to_le_bytes());
    v.extend_from_slice(&(SR as u32 * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32_000.0) as i16).to_le_bytes());
    }
    v
}

/// Short soft "tick" for buttons.
fn synth_click() -> Vec<f32> {
    let mut ph = 0.0;
    (0..(0.07 * SR) as usize)
        .map(|i| {
            let t = i as f32 / SR;
            ph += (1500.0 - 7000.0 * t) / SR;
            (ph * TAU).sin() * (-t * 55.0).exp() * 0.45
        })
        .collect()
}

/// Wet squelch: low thump + filtered noise + a few bubbly pops.
fn synth_splat() -> Vec<f32> {
    let mut rng = Noise(0x9E37_79B9);
    let (mut lp, mut ph) = (0.0f32, 0.0f32);
    (0..(0.5 * SR) as usize)
        .map(|i| {
            let t = i as f32 / SR;
            let k = 0.5 * (-t * 7.0).exp() + 0.03;
            lp += (rng.next() - lp) * k;
            ph += (45.0 + 120.0 * (-t * 9.0).exp()) / SR;
            let mut s = (ph * TAU).sin() * (-t * 10.0).exp() * 0.9 + lp * (-t * 6.0).exp() * 1.6;
            for start in [0.07f32, 0.16, 0.25] {
                let tt = t - start;
                if (0.0..0.05).contains(&tt) {
                    s += (tt * TAU * (500.0 + 4000.0 * tt)).sin() * (1.0 - tt / 0.05) * 0.25;
                }
            }
            s * 0.8
        })
        .collect()
}

/// Sad descending "wahhh" with a crunch at the start.
fn synth_death() -> Vec<f32> {
    let mut rng = Noise(0x1234_5678);
    let (mut lp, mut ph) = (0.0f32, 0.0f32);
    (0..(1.8 * SR) as usize)
        .map(|i| {
            let t = i as f32 / SR;
            let f = 300.0 * (-t * 0.8).exp() * (1.0 + 0.04 * (t * TAU * 6.0).sin());
            ph += f / SR;
            let saw = 2.0 * (ph - (ph + 0.5).floor());
            lp += (saw - lp) * 0.15;
            let env = (t * 30.0).min(1.0) * (-t * 1.0).exp();
            lp * env * 0.75 + rng.next() * (-t * 12.0).exp() * 0.45
        })
        .collect()
}

struct Sfx {
    muted: bool,
    click: Option<Sound>,
    splat: Option<Sound>,
    death: Option<Sound>,
}

impl Sfx {
    async fn load() -> Sfx {
        async fn one(samples: Vec<f32>) -> Option<Sound> {
            load_sound_from_bytes(&wav(&samples)).await.ok()
        }
        Sfx { muted: false, click: one(synth_click()).await, splat: one(synth_splat()).await, death: one(synth_death()).await }
    }
    fn play(&self, s: &Option<Sound>, volume: f32) {
        if self.muted {
            return;
        }
        if let Some(s) = s {
            play_sound(s, PlaySoundParams { looped: false, volume });
        }
    }
    fn click(&self) {
        self.play(&self.click, 0.5);
    }
    fn splat(&self) {
        self.play(&self.splat, 0.8);
    }
    fn death(&self) {
        self.play(&self.death, 0.8);
    }
}

fn mute_button_rect() -> Rect {
    Rect::new(screen_width() - 72.0, screen_height() - 72.0, 52.0, 52.0)
}

fn draw_mute_button(muted: bool, hover: bool) {
    let r = mute_button_rect();
    draw_rectangle(r.x, r.y, r.w, r.h, if hover { alpha(ACCENT, 0.35) } else { Color::new(0.07, 0.10, 0.08, 0.85) });
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, if muted { DANGER } else { ACCENT });
    let c = vec2(r.x + 20.0, r.y + r.h / 2.0);
    // speaker
    draw_rectangle(c.x - 9.0, c.y - 5.0, 7.0, 10.0, INK);
    draw_triangle(vec2(c.x - 3.0, c.y - 5.0), vec2(c.x + 6.0, c.y - 12.0), vec2(c.x + 6.0, c.y + 12.0), INK);
    draw_triangle(vec2(c.x - 3.0, c.y - 5.0), vec2(c.x + 6.0, c.y + 12.0), vec2(c.x - 3.0, c.y + 5.0), INK);
    if muted {
        draw_line(c.x + 11.0, c.y - 7.0, c.x + 23.0, c.y + 7.0, 3.0, DANGER);
        draw_line(c.x + 11.0, c.y + 7.0, c.x + 23.0, c.y - 7.0, 3.0, DANGER);
    } else {
        for radius in [10.0f32, 17.0] {
            let mut prev: Option<Vec2> = None;
            for k in 0..=8 {
                let a = -0.7 + 1.4 * k as f32 / 8.0;
                let p = vec2(c.x + 4.0 + a.cos() * radius, c.y + a.sin() * radius);
                if let Some(q) = prev {
                    draw_line(q.x, q.y, p.x, p.y, 2.5, INK);
                }
                prev = Some(p);
            }
        }
    }
}

// ---------------------------------------------------------------- cursors + achievements

const CURSORS: [(&str, &str); 34] = [
    ("System", "Your own system cursor"),
    ("Pointer", "Default"),
    ("Crosshair", "Default"),
    ("Dot", "Default"),
    ("Leaf", "Default"),
    ("Star", "Default"),
    ("Salt Shaker", "Splat 25 snails in games"),
    ("Mallet", "Splat 100 snails in games"),
    ("Skull", "Die 5 times"),
    ("Crown", "Earn a crown"),
    ("Clown Nose", "Earn a clown hat"),
    ("Stopwatch", "Survive 10 min in one game"),
    ("Fork", "Splat 50 snails on the menu"),
    ("Lollipop", "Buy in the Shop"),
    ("Magic Wand", "Buy in the Shop"),
    ("Rubber Duck", "Buy in the Shop"),
    ("Diamond", "Buy in the Shop"),
    ("Mini Snail", "A gift from Snaly"),
    ("Feather", "Buy in the Shop"),
    ("Ice Cream", "Buy in the Shop"),
    ("Pizza Slice", "Buy in the Shop"),
    ("Heart", "Buy in the Shop"),
    ("Ghost", "Buy in the Shop"),
    ("Lightning", "Buy in the Shop"),
    ("Rocket", "Buy in the Shop"),
    ("Golden Snail", "Buy in the Shop"),
    ("Cookie", "Buy in the Shop"),
    ("Mushroom", "Buy in the Shop"),
    ("Candle", "Buy in the Shop"),
    ("Key", "Buy in the Shop"),
    ("Paintbrush", "Buy in the Shop"),
    ("Moon", "Buy in the Shop"),
    ("Sword", "Buy in the Shop"),
    ("Rainbow Snail", "Buy in the Shop"),
];

/// Shop cursors and their prices in coins, cheapest first.
const SHOP: [(usize, u32); 20] = [
    (26, 10),
    (18, 15),
    (13, 25),
    (27, 30),
    (19, 40),
    (14, 60),
    (28, 70),
    (20, 80),
    (21, 100),
    (15, 120),
    (29, 135),
    (22, 150),
    (30, 175),
    (23, 200),
    (31, 250),
    (16, 300),
    (32, 375),
    (24, 450),
    (25, 1000),
    (33, 2500),
];
const SHOP_PER_PAGE: usize = 4;
const MINI_SNAIL: usize = 17;

/// Achievement name for each cursor (empty = no achievement).
const ACHIEVEMENTS: [&str; 34] = [
    "", "", "", "", "", "",
    "Salty",
    "Snail Crusher",
    "Frequent Dier",
    "Royalty",
    "Honk Honk",
    "Ten Minute Legend",
    "Menu Menace",
    "", "", "", "", "",
    "", "", "", "", "", "", "", "",
    "", "", "", "", "", "", "", "",
];

/// (have, need) for cursors locked behind an achievement; None = always unlocked.
fn cursor_progress(s: &SaveFile, i: usize) -> Option<(f32, f32)> {
    match i {
        6 => Some((s.total_kills as f32, 25.0)),
        7 => Some((s.total_kills as f32, 100.0)),
        8 => Some((s.deaths as f32, 5.0)),
        9 => Some((s.crowns as f32, 1.0)),
        10 => Some((s.clown_hats as f32, 1.0)),
        11 => Some((s.best_time, 600.0)),
        12 => Some((s.menu_splats as f32, 50.0)),
        _ => None,
    }
}

fn cursor_unlocked(s: &SaveFile, i: usize) -> bool {
    if i == MINI_SNAIL {
        return s.snaly_gift;
    }
    if SHOP.iter().any(|(c, _)| *c == i) {
        return s.owned.contains(&i);
    }
    cursor_progress(s, i).map_or(true, |(have, need)| have >= need)
}

fn progress_text(i: usize, have: f32, need: f32) -> String {
    if i == 11 {
        format!("{} / {}", fmt_time(have.min(need)), fmt_time(need))
    } else {
        format!("{} / {}", (have.min(need)) as u32, need as u32)
    }
}

/// Draws cursor `kind` with its hotspot at `p`.
fn draw_cursor_icon(kind: usize, p: Vec2, t: f32, s: f32) {
    let outline = Color::new(0.05, 0.05, 0.06, 1.0);
    let arrow = |fill: Color| {
        let (a, b, c) = (p, p + vec2(0.0, 22.0) * s, p + vec2(15.5, 15.5) * s);
        draw_triangle(a, b, c, fill);
        draw_triangle_lines(a, b, c, 2.0 * s, outline);
    };
    match kind {
        0 => {
            // the classic Windows arrow: white with a black outline and a little tail
            let pts = [
                vec2(0.0, 0.0),
                vec2(0.0, 17.0),
                vec2(4.0, 13.0),
                vec2(7.0, 20.0),
                vec2(10.0, 19.0),
                vec2(7.0, 12.0),
                vec2(12.0, 12.0),
            ];
            let q: Vec<Vec2> = pts.iter().map(|v| p + *v * s).collect();
            draw_triangle(q[0], q[1], q[2], WHITE);
            draw_triangle(q[0], q[2], q[5], WHITE);
            draw_triangle(q[0], q[5], q[6], WHITE);
            draw_triangle(q[2], q[3], q[4], WHITE);
            draw_triangle(q[2], q[4], q[5], WHITE);
            for k in 0..q.len() {
                let (a, b) = (q[k], q[(k + 1) % q.len()]);
                draw_line(a.x, a.y, b.x, b.y, 1.3 * s, outline);
            }
        }
        1 => arrow(ACCENT),
        2 => {
            draw_circle_lines(p.x, p.y, 10.0 * s, 3.5 * s, outline);
            draw_circle_lines(p.x, p.y, 10.0 * s, 2.0 * s, WHITE);
            for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
                let (a, b) = (p + d * 4.0 * s, p + d * 15.0 * s);
                draw_line(a.x, a.y, b.x, b.y, 4.0 * s, outline);
                draw_line(a.x, a.y, b.x, b.y, 2.0 * s, WHITE);
            }
            draw_circle(p.x, p.y, 1.5 * s, DANGER);
        }
        3 => {
            draw_circle(p.x, p.y, 7.0 * s, outline);
            draw_circle(p.x, p.y, 5.0 * s, WHITE);
        }
        4 => {
            let d = vec2(0.7, 0.7);
            for i in 0..12 {
                let f = i as f32 / 11.0;
                let c = p + d * f * 26.0 * s;
                draw_circle(c.x, c.y, ((f * PI).sin() * 8.0 + 1.0) * s, Color::new(0.30, 0.78, 0.30, 1.0));
            }
            let e = p + d * 26.0 * s;
            draw_line(p.x, p.y, e.x, e.y, 1.5 * s, Color::new(0.15, 0.45, 0.15, 1.0));
        }
        5 => {
            let (big, small) = (12.0 * s, 5.0 * s);
            for k in 0..5 {
                let a0 = -PI / 2.0 + k as f32 * TAU / 5.0;
                let dir = |a: f32| vec2(a.cos(), a.sin());
                let outer = p + dir(a0) * big;
                draw_triangle(p, p + dir(a0 - TAU / 10.0) * small, outer, GOLD);
                draw_triangle(p, outer, p + dir(a0 + TAU / 10.0) * small, GOLD);
            }
        }
        6 => {
            draw_rectangle(p.x - 7.0 * s, p.y + 4.0 * s, 14.0 * s, 18.0 * s, Color::new(0.95, 0.95, 0.97, 1.0));
            draw_rectangle_lines(p.x - 7.0 * s, p.y + 4.0 * s, 14.0 * s, 18.0 * s, 1.5 * s, outline);
            draw_rectangle(p.x - 8.0 * s, p.y - 2.0 * s, 16.0 * s, 7.0 * s, Color::new(0.65, 0.68, 0.72, 1.0));
            for x in [-4.0, 0.0, 4.0] {
                draw_circle(p.x + x * s, p.y + 1.5 * s, 1.0 * s, outline);
            }
            for k in 0..3 {
                let f = (t * 1.5 + k as f32 / 3.0).fract();
                draw_circle(p.x + (k as f32 - 1.0) * 4.0 * s, p.y - 4.0 * s - f * 10.0 * s, 1.2 * s, Color::new(1.0, 1.0, 1.0, 1.0 - f));
            }
        }
        7 => {
            let (a, b) = (p + vec2(3.0, 5.0) * s, p + vec2(14.0, 24.0) * s);
            draw_line(a.x, a.y, b.x, b.y, 5.0 * s, Color::new(0.55, 0.35, 0.18, 1.0));
            draw_rectangle(p.x - 11.0 * s, p.y - 6.0 * s, 22.0 * s, 12.0 * s, Color::new(0.55, 0.58, 0.62, 1.0));
            draw_rectangle_lines(p.x - 11.0 * s, p.y - 6.0 * s, 22.0 * s, 12.0 * s, 1.5 * s, outline);
        }
        8 => {
            let bone = Color::new(0.95, 0.93, 0.86, 1.0);
            draw_circle(p.x, p.y, 10.0 * s, bone);
            draw_rectangle(p.x - 6.0 * s, p.y + 5.0 * s, 12.0 * s, 8.0 * s, bone);
            draw_circle(p.x - 4.0 * s, p.y, 3.0 * s, outline);
            draw_circle(p.x + 4.0 * s, p.y, 3.0 * s, outline);
            draw_triangle(p + vec2(0.0, 3.5) * s, p + vec2(-1.5, 6.5) * s, p + vec2(1.5, 6.5) * s, outline);
            for x in [-3.0, 0.0, 3.0] {
                draw_line(p.x + x * s, p.y + 9.0 * s, p.x + x * s, p.y + 13.0 * s, 1.0 * s, outline);
            }
        }
        9 => draw_crown(p + vec2(0.0, 6.0 * s), 26.0 * s, 1.0),
        10 => {
            draw_circle(p.x, p.y, 10.0 * s, Color::new(0.5, 0.02, 0.06, 1.0));
            draw_circle(p.x, p.y, 9.0 * s, Color::new(0.92, 0.10, 0.16, 1.0));
            draw_circle(p.x - 3.0 * s, p.y - 3.5 * s, 2.5 * s, Color::new(1.0, 1.0, 1.0, 0.7));
        }
        11 => {
            let c = p + vec2(0.0, 6.0) * s;
            draw_rectangle(c.x - 2.5 * s, c.y - 16.0 * s, 5.0 * s, 5.0 * s, Color::new(0.65, 0.68, 0.72, 1.0));
            draw_circle(c.x, c.y, 11.0 * s, outline);
            draw_circle(c.x, c.y, 9.5 * s, WHITE);
            let a = t * TAU / 2.0 - PI / 2.0;
            draw_line(c.x, c.y, c.x + a.cos() * 7.0 * s, c.y + a.sin() * 7.0 * s, 1.8 * s, DANGER);
            draw_circle(c.x, c.y, 1.5 * s, outline);
        }
        12 => {
            let silver = Color::new(0.80, 0.82, 0.86, 1.0);
            let b = p + vec2(6.0, 10.0) * s;
            let u = (p - b).normalize();
            let perp = vec2(-u.y, u.x);
            for k in [-1.0f32, 0.0, 1.0] {
                let a = b + perp * k * 3.5 * s;
                let e = a + u * 11.0 * s;
                draw_line(a.x, a.y, e.x, e.y, 2.0 * s, silver);
            }
            let c = b - u * 3.0 * s;
            draw_line(b.x - perp.x * 4.5 * s, b.y - perp.y * 4.5 * s, b.x + perp.x * 4.5 * s, b.y + perp.y * 4.5 * s, 3.0 * s, silver);
            let e = c - u * 16.0 * s;
            draw_line(c.x, c.y, e.x, e.y, 4.0 * s, silver);
        }
        13 => {
            // lollipop: candy at the hotspot, stick down-right
            let e = p + vec2(14.0, 24.0) * s;
            draw_line(p.x, p.y, e.x, e.y, 3.0 * s, WHITE);
            draw_circle(p.x, p.y, 10.0 * s, Color::new(1.0, 0.45, 0.70, 1.0));
            let mut prev = p;
            for k in 1..=30 {
                let f = k as f32 / 30.0;
                let a = t * 3.0 + f * TAU * 2.0;
                let q = p + vec2(a.cos(), a.sin()) * f * 9.0 * s;
                draw_line(prev.x, prev.y, q.x, q.y, 2.0 * s, WHITE);
                prev = q;
            }
        }
        14 => {
            // magic wand with a twinkling star tip
            let e = p + vec2(15.0, 22.0) * s;
            draw_line(p.x, p.y, e.x, e.y, 4.0 * s, Color::new(0.12, 0.10, 0.14, 1.0));
            let w = p + vec2(4.5, 6.5) * s;
            draw_line(p.x, p.y, w.x, w.y, 4.0 * s, WHITE);
            let tw = 1.0 + 0.25 * (t * 6.0).sin();
            for k in 0..4 {
                let a = k as f32 * PI / 2.0 + t;
                let o = p + vec2(a.cos(), a.sin()) * 7.0 * s * tw;
                draw_line(p.x, p.y, o.x, o.y, 2.0 * s, GOLD);
            }
            draw_circle(p.x, p.y, 2.5 * s, WHITE);
        }
        15 => {
            // rubber duck: beak tip at the hotspot
            let yellow = Color::new(1.0, 0.86, 0.15, 1.0);
            draw_circle(p.x + 15.0 * s, p.y + 15.0 * s, 10.0 * s, yellow);
            draw_circle(p.x + 22.0 * s, p.y + 10.0 * s, 4.5 * s, yellow);
            draw_circle(p.x + 8.0 * s, p.y + 5.0 * s, 7.0 * s, yellow);
            draw_triangle(p, p + vec2(4.0, -2.0) * s, p + vec2(4.0, 4.0) * s, Color::new(1.0, 0.5, 0.1, 1.0));
            draw_circle(p.x + 8.0 * s, p.y + 3.0 * s, 1.5 * s, outline);
        }
        16 => {
            // diamond: point at the hotspot
            let cyan = Color::new(0.55, 0.90, 1.0, 1.0);
            let pale = Color::new(0.85, 0.97, 1.0, 1.0);
            let (l, r, top) = (p + vec2(-9.0, 14.0) * s, p + vec2(9.0, 14.0) * s, p + vec2(0.0, 22.0) * s);
            draw_triangle(p, l, r, cyan);
            draw_triangle(l, r, top, pale);
            draw_line(p.x, p.y, top.x, top.y, 1.0 * s, Color::new(1.0, 1.0, 1.0, 0.8));
            draw_triangle_lines(p, l, r, 1.2 * s, Color::new(0.2, 0.5, 0.7, 1.0));
            if (t * 2.0).fract() < 0.15 {
                draw_circle(p.x - 2.0 * s, p.y + 8.0 * s, 2.0 * s, WHITE);
            }
        }
        17 => {
            // a tiny Snaly-colored snail, head toward the hotspot
            let ang = -3.0 * PI / 4.0;
            let d = vec2(ang.cos(), ang.sin());
            draw_snail(p - d * 16.0 * s, ang, SNALY, t, 0.0, 0.45 * s);
        }
        18 => {
            // feather: quill tip at the hotspot, gently swaying
            let sway = (t * 2.0).sin() * 0.08;
            let dir = Vec2::from_angle(0.95 + sway);
            let n = vec2(-dir.y, dir.x);
            let tip = p;
            let end = p + dir * 28.0 * s;
            let mid = p + dir * 16.0 * s;
            let cream = Color::new(0.95, 0.93, 0.86, 1.0);
            draw_triangle(p + dir * 6.0 * s, mid + n * 7.0 * s, end, cream);
            draw_triangle(p + dir * 6.0 * s, mid - n * 5.0 * s, end, Color::new(0.85, 0.83, 0.76, 1.0));
            draw_line(tip.x, tip.y, end.x, end.y, 1.5 * s, Color::new(0.45, 0.40, 0.33, 1.0));
        }
        19 => {
            // ice cream cone, cone tip at the hotspot
            let cone = Color::new(0.85, 0.62, 0.32, 1.0);
            draw_triangle(p, p + vec2(4.0, 20.0) * s, p + vec2(16.0, 12.0) * s, cone);
            draw_line(p.x + 3.0 * s, p.y + 6.0 * s, p.x + 12.0 * s, p.y + 11.0 * s, 1.0 * s, Color::new(0.6, 0.4, 0.2, 1.0));
            let top = p + vec2(12.0, 19.0) * s;
            draw_circle(top.x, top.y, 8.0 * s, Color::new(1.0, 0.75, 0.82, 1.0));
            draw_circle(top.x + 4.0 * s, top.y + 6.0 * s, 6.5 * s, Color::new(0.98, 0.95, 0.85, 1.0));
            draw_circle(top.x + 1.0 * s, top.y - 2.0 * s, 1.6 * s, DANGER);
        }
        20 => {
            // pizza slice, point at the hotspot
            let (a, b) = (p + vec2(8.0, 24.0) * s, p + vec2(24.0, 8.0) * s);
            draw_triangle(p, a, b, Color::new(1.0, 0.82, 0.35, 1.0));
            draw_line(a.x, a.y, b.x, b.y, 4.5 * s, Color::new(0.80, 0.52, 0.22, 1.0));
            for q in [vec2(8.0, 12.0), vec2(14.0, 7.0), vec2(14.0, 15.0)] {
                draw_circle(p.x + q.x * s, p.y + q.y * s, 2.2 * s, Color::new(0.80, 0.15, 0.12, 1.0));
            }
        }
        21 => {
            // beating heart, its tip at the hotspot
            let beat = 1.0 + 0.12 * (t * 7.0).sin().max(0.0);
            let r = 6.0 * s * beat;
            let red = Color::new(1.0, 0.25, 0.38, 1.0);
            let c = p + vec2(0.0, -14.0) * s * beat;
            draw_circle(c.x - r * 0.95, c.y, r, red);
            draw_circle(c.x + r * 0.95, c.y, r, red);
            draw_triangle(vec2(c.x - r * 1.9, c.y + r * 0.3), vec2(c.x + r * 1.9, c.y + r * 0.3), p, red);
            draw_circle(c.x - r * 1.2, c.y - r * 0.3, r * 0.3, Color::new(1.0, 1.0, 1.0, 0.6));
        }
        22 => {
            // little ghost, floating; top-left of its head is the hotspot
            let bob = (t * 3.0).sin() * 1.5 * s;
            let c = p + vec2(10.0, 10.0) * s + vec2(0.0, bob);
            let white = Color::new(0.95, 0.97, 1.0, 0.92);
            draw_circle(c.x, c.y, 9.0 * s, white);
            draw_rectangle(c.x - 9.0 * s, c.y, 18.0 * s, 10.0 * s, white);
            for k in 0..3 {
                let x = c.x - 6.0 * s + k as f32 * 6.0 * s;
                draw_circle(x, c.y + 10.0 * s, 3.0 * s, white);
            }
            draw_circle(c.x - 3.0 * s, c.y - 1.0 * s, 1.8 * s, outline);
            draw_circle(c.x + 3.0 * s, c.y - 1.0 * s, 1.8 * s, outline);
        }
        23 => {
            // lightning bolt, point at the hotspot
            let y = Color::new(1.0, 0.92, 0.2, 1.0);
            let pts = [vec2(0.0, 0.0), vec2(14.0, 10.0), vec2(9.0, 12.0), vec2(20.0, 24.0), vec2(5.0, 14.0), vec2(10.0, 12.0)];
            let q: Vec<Vec2> = pts.iter().map(|v| p + *v * s).collect();
            draw_triangle(q[0], q[1], q[5], y);
            draw_triangle(q[5], q[1], q[2], y);
            draw_triangle(q[2], q[3], q[4], y);
            draw_triangle(q[2], q[4], q[5], y);
            if (t * 3.0).fract() < 0.1 {
                draw_circle(p.x + 10.0 * s, p.y + 12.0 * s, 14.0 * s, Color::new(1.0, 1.0, 0.6, 0.25));
            }
        }
        24 => {
            // rocket, nose at the hotspot, with a flickering flame
            let dir = Vec2::from_angle(PI / 4.0);
            let n = vec2(-dir.y, dir.x);
            let body = Color::new(0.9, 0.92, 0.95, 1.0);
            let base = p + dir * 22.0 * s;
            draw_triangle(p, p + dir * 8.0 * s + n * 5.0 * s, p + dir * 8.0 * s - n * 5.0 * s, DANGER);
            draw_line(p.x + dir.x * 8.0 * s, p.y + dir.y * 8.0 * s, base.x, base.y, 10.0 * s, body);
            draw_triangle(base + n * 5.0 * s, base + n * 9.0 * s + dir * 4.0 * s, base - dir * 6.0 * s + n * 5.0 * s, DANGER);
            draw_triangle(base - n * 5.0 * s, base - n * 9.0 * s + dir * 4.0 * s, base - dir * 6.0 * s - n * 5.0 * s, DANGER);
            let win = p + dir * 13.0 * s;
            draw_circle(win.x, win.y, 2.5 * s, Color::new(0.4, 0.75, 1.0, 1.0));
            let fl = 6.0 + 3.0 * (t * 30.0).sin().abs();
            let ft = base + dir * fl * s;
            draw_triangle(base + n * 3.5 * s, base - n * 3.5 * s, ft, Color::new(1.0, 0.6, 0.1, 1.0));
        }
        25 => {
            // the golden snail: shiny, sparkly, very expensive
            let ang = -3.0 * PI / 4.0;
            let d = vec2(ang.cos(), ang.sin());
            draw_snail(p - d * 16.0 * s, ang, GOLD, t, 0.0, 0.45 * s);
            for k in 0..3 {
                let a = t * 2.0 + k as f32 * TAU / 3.0;
                let sp = p + vec2(14.0, 14.0) * s + vec2(a.cos(), a.sin()) * 14.0 * s;
                let tw = ((t * 5.0 + k as f32).sin() * 0.5 + 0.5) * 2.2 * s;
                draw_line(sp.x - tw, sp.y, sp.x + tw, sp.y, 1.2 * s, WHITE);
                draw_line(sp.x, sp.y - tw, sp.x, sp.y + tw, 1.2 * s, WHITE);
            }
        }
        26 => {
            // chocolate chip cookie, top-left edge at the hotspot
            let c = p + vec2(11.0, 11.0) * s;
            draw_circle(c.x, c.y, 11.0 * s, Color::new(0.82, 0.60, 0.33, 1.0));
            for q in [vec2(-4.0, -3.0), vec2(3.0, -5.0), vec2(4.0, 3.0), vec2(-3.0, 5.0), vec2(0.0, 0.0)] {
                draw_circle(c.x + q.x * s, c.y + q.y * s, 1.8 * s, Color::new(0.30, 0.17, 0.08, 1.0));
            }
            draw_circle(p.x, p.y, 2.0 * s, outline);
        }
        27 => {
            // red mushroom, cap top at the hotspot
            let c = p + vec2(10.0, 10.0) * s;
            draw_rectangle(c.x - 3.5 * s, c.y, 7.0 * s, 12.0 * s, Color::new(0.95, 0.92, 0.85, 1.0));
            // dome cap: a fan of triangles over the top half
            let red = Color::new(0.88, 0.18, 0.18, 1.0);
            for k in 0..12 {
                let a0 = PI + k as f32 * PI / 12.0;
                let a1 = a0 + PI / 12.0;
                draw_triangle(c, c + Vec2::from_angle(a0) * 10.0 * s, c + Vec2::from_angle(a1) * 10.0 * s, red);
            }
            for q in [vec2(-5.0, -4.0), vec2(3.0, -6.0), vec2(5.0, -1.0)] {
                draw_circle(c.x + q.x * s, c.y + q.y * s, 1.8 * s, WHITE);
            }
            draw_circle(p.x, p.y, 1.5 * s, outline);
        }
        28 => {
            // candle, the flame tip is the hotspot
            let fl = (t * 12.0).sin() * 0.8 * s;
            draw_triangle(p + vec2(fl, 0.0), p + vec2(-3.5, 8.0) * s, p + vec2(3.5, 8.0) * s, Color::new(1.0, 0.65, 0.1, 1.0));
            draw_circle(p.x, p.y + 8.0 * s, 3.5 * s, Color::new(1.0, 0.85, 0.3, 1.0));
            draw_circle(p.x, p.y + 30.0 * s, 16.0 * s, Color::new(1.0, 0.8, 0.3, 0.08));
            draw_rectangle(p.x - 4.5 * s, p.y + 12.0 * s, 9.0 * s, 16.0 * s, Color::new(0.97, 0.95, 0.90, 1.0));
        }
        29 => {
            // golden key, the tip of the blade is the hotspot
            let dir = Vec2::from_angle(PI / 4.0);
            let n = vec2(-dir.y, dir.x);
            let bow = p + dir * 22.0 * s;
            draw_line(p.x, p.y, bow.x, bow.y, 3.0 * s, GOLD);
            for k in [3.0f32, 7.0] {
                let a = p + dir * k * s;
                let b = a + n * 4.0 * s;
                draw_line(a.x, a.y, b.x, b.y, 2.5 * s, GOLD);
            }
            draw_circle_lines(bow.x, bow.y, 5.5 * s, 2.5 * s, GOLD);
        }
        30 => {
            // paintbrush, bristle tip at the hotspot, colour cycling
            let dir = Vec2::from_angle(PI / 4.0);
            let hue = (t * 0.5).fract();
            let paint = Color::new(0.5 + 0.5 * (hue * TAU).cos(), 0.5 + 0.5 * ((hue + 0.33) * TAU).cos(), 0.5 + 0.5 * ((hue + 0.66) * TAU).cos(), 1.0);
            let a = p + dir * 7.0 * s;
            let b = a + dir * 3.0 * s;
            let e = b + dir * 16.0 * s;
            draw_line(p.x, p.y, a.x, a.y, 5.0 * s, paint);
            draw_line(a.x, a.y, b.x, b.y, 5.0 * s, Color::new(0.75, 0.76, 0.80, 1.0));
            draw_line(b.x, b.y, e.x, e.y, 3.5 * s, Color::new(0.55, 0.32, 0.15, 1.0));
        }
        31 => {
            // crescent moon, top tip at the hotspot
            let c = p + vec2(6.0, 12.0) * s;
            draw_circle(c.x, c.y, 11.0 * s, Color::new(1.0, 0.95, 0.70, 1.0));
            draw_circle(c.x + 6.0 * s, c.y - 3.0 * s, 9.5 * s, BG);
            if (t * 1.5).fract() < 0.5 {
                draw_circle(c.x + 12.0 * s, c.y + 8.0 * s, 1.5 * s, WHITE);
            }
        }
        32 => {
            // sword, the point is the hotspot
            let dir = Vec2::from_angle(PI / 4.0);
            let n = vec2(-dir.y, dir.x);
            let guard = p + dir * 18.0 * s;
            let hilt = guard + dir * 8.0 * s;
            draw_triangle(p, guard + n * 2.5 * s, guard - n * 2.5 * s, Color::new(0.85, 0.88, 0.93, 1.0));
            let (g1, g2) = (guard + n * 6.0 * s, guard - n * 6.0 * s);
            draw_line(g1.x, g1.y, g2.x, g2.y, 3.0 * s, GOLD);
            draw_line(guard.x, guard.y, hilt.x, hilt.y, 3.0 * s, Color::new(0.45, 0.25, 0.12, 1.0));
            draw_circle(hilt.x, hilt.y, 2.5 * s, GOLD);
        }
        33 => {
            // rainbow snail: shell colour cycles through the rainbow
            let ang = -3.0 * PI / 4.0;
            let d = vec2(ang.cos(), ang.sin());
            let hue = (t * 0.4).fract();
            let col = Color::new(0.5 + 0.5 * (hue * TAU).cos(), 0.5 + 0.5 * ((hue + 0.33) * TAU).cos(), 0.5 + 0.5 * ((hue + 0.66) * TAU).cos(), 1.0);
            draw_snail(p - d * 16.0 * s, ang, col, t, 0.0, 0.45 * s);
        }
        _ => {}
    }
}

fn draw_lock(c: Vec2) {
    draw_circle_lines(c.x, c.y - 8.0, 8.0, 3.0, INK);
    draw_rectangle(c.x - 12.0, c.y - 6.0, 24.0, 18.0, INK);
    draw_circle(c.x, c.y + 2.0, 3.0, PANEL);
}

// ---------------------------------------------------------------- platform (cursor + focus)

#[allow(dead_code)] // each platform uses a different subset
enum CursorState {
    Inside(Vec2),
    Outside,
    Unknown,
}

#[cfg(windows)]
mod platform {
    use super::CursorState;
    use macroquad::math::{vec2, Vec2};
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetClientRect, GetCursorPos, GetForegroundWindow, IsIconic, LoadCursorW, SetCursor,
        SetCursorPos, ShowCursor, IDC_ARROW,
    };

    /// Show the real Windows arrow cursor (the "System" choice).
    pub fn system_cursor() {
        unsafe {
            // ShowCursor keeps a counter: bump it until the cursor is visible
            // ShowCursor keeps a counter; hold it at exactly 0 (visible) so a
            // later hide (switching to a drawn cursor) still works
            let mut n = ShowCursor(1);
            let mut guard = 0;
            while n < 0 && guard < 20 {
                n = ShowCursor(1);
                guard += 1;
            }
            while n > 0 && guard < 40 {
                n = ShowCursor(0);
                guard += 1;
            }
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW));
        }
    }

    pub struct Platform {
        hwnd: HWND,
    }

    impl Platform {
        pub fn new() -> Self {
            Self { hwnd: std::ptr::null_mut() }
        }

        fn hwnd(&mut self) -> HWND {
            if self.hwnd.is_null() {
                let title: Vec<u16> = "Serial Snail\0".encode_utf16().collect();
                self.hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            }
            self.hwnd
        }

        fn client_size(h: HWND) -> (f32, f32) {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe { GetClientRect(h, &mut r) };
            (((r.right - r.left).max(1)) as f32, ((r.bottom - r.top).max(1)) as f32)
        }

        /// Cursor in game coordinates, or Outside when the window lost focus
        /// or the cursor left the window.
        pub fn cursor(&mut self, sw: f32, sh: f32) -> CursorState {
            let h = self.hwnd();
            if h.is_null() {
                return CursorState::Unknown;
            }
            unsafe {
                if GetForegroundWindow() != h || IsIconic(h) != 0 {
                    return CursorState::Outside;
                }
                let mut p = POINT { x: 0, y: 0 };
                if GetCursorPos(&mut p) == 0 {
                    return CursorState::Unknown;
                }
                ScreenToClient(h, &mut p);
                // Only losing focus pauses; touching a screen edge never does.
                let (cw, ch) = Self::client_size(h);
                let x = (p.x as f32).clamp(0.0, cw - 1.0);
                let y = (p.y as f32).clamp(0.0, ch - 1.0);
                CursorState::Inside(vec2(x * sw / cw, y * sh / ch))
            }
        }

        /// The desktop teleports the cursor, so there is never a spot to walk back to.
        pub fn rejoin_target(&self) -> Option<Vec2> {
            None
        }
        pub fn clear_rejoin(&mut self) {}

        /// Teleport the OS cursor to a point given in game coordinates.
        pub fn set_cursor(&mut self, pos: Vec2, sw: f32, sh: f32) {
            let h = self.hwnd();
            if h.is_null() {
                return;
            }
            let (cw, ch) = Self::client_size(h);
            let mut p = POINT {
                x: (pos.x * cw / sw) as i32,
                y: (pos.y * ch / sh) as i32,
            };
            unsafe {
                ClientToScreen(h, &mut p);
                SetCursorPos(p.x, p.y);
            }
        }
    }
}

#[cfg(all(not(windows), not(target_arch = "wasm32")))]
mod platform {
    use super::CursorState;
    use macroquad::math::Vec2;
    pub struct Platform;
    impl Platform {
        pub fn new() -> Self {
            Platform
        }
        pub fn cursor(&mut self, _sw: f32, _sh: f32) -> CursorState {
            CursorState::Unknown
        }
        pub fn set_cursor(&mut self, _pos: Vec2, _sw: f32, _sh: f32) {}
        pub fn rejoin_target(&self) -> Option<Vec2> {
            None
        }
        pub fn clear_rejoin(&mut self) {}
    }
    pub fn system_cursor() {}
}

/// Browser build: the page tells us when the tab is hidden or loses focus.
/// A web page can't move the mouse, so on resume the player has to bring the
/// cursor back to where it was instead (otherwise pausing would be a free teleport).
#[cfg(target_arch = "wasm32")]
mod platform {
    use super::CursorState;
    use macroquad::prelude::*;
    extern "C" {
        fn ss_focused() -> i32;
    }
    pub struct Platform {
        rejoin: Option<Vec2>,
    }
    impl Platform {
        pub fn new() -> Self {
            Platform { rejoin: None }
        }
        pub fn cursor(&mut self, _sw: f32, _sh: f32) -> CursorState {
            if unsafe { ss_focused() } == 0 {
                CursorState::Outside
            } else {
                CursorState::Inside(mouse_position().into())
            }
        }
        pub fn set_cursor(&mut self, pos: Vec2, _sw: f32, _sh: f32) {
            self.rejoin = Some(pos);
        }
        pub fn rejoin_target(&self) -> Option<Vec2> {
            self.rejoin
        }
        pub fn clear_rejoin(&mut self) {
            self.rejoin = None;
        }
    }
    pub fn system_cursor() {}
}

#[cfg(target_arch = "wasm32")]
extern "C" {
    // localStorage, see site/play.html
    fn ss_store(ptr: *const u8, len: u32);
    fn ss_load_len() -> u32;
    fn ss_load(ptr: *mut u8);
    fn ss_quit();
}

use platform::Platform;

// ---------------------------------------------------------------- saves

#[derive(Serialize, Deserialize, Clone)]
struct SnailSave {
    x: f32,
    y: f32,
    angle: f32,
    speed: f32,
    #[serde(default)]
    original: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct GameSave {
    #[serde(default)]
    crowned: bool,
    #[serde(default)]
    clown: bool, // reached 1 hour, but with cheats
    #[serde(default)]
    hour_rewards: u32, // crowns + clown hats earned in this game
    #[serde(default)]
    last_reward_clown: bool,
    #[serde(default)]
    paid_kills: u32, // kills already turned into coins
    #[serde(default)]
    killer_suspend: f32, // anticheat: seconds left with killer mode suspended
    id: u64,
    name: String,
    #[serde(default)]
    color: usize,
    #[serde(default)]
    cheats_used: bool,
    #[serde(default)]
    immortal: bool,
    #[serde(default)]
    killer_cheat: bool,
    #[serde(default)]
    killer_earned: bool,
    #[serde(default)]
    play_time: f32,
    #[serde(default)]
    spawn_timer: f32,
    #[serde(default)]
    kills: u32,
    #[serde(default)]
    snails: Vec<SnailSave>,
}

#[derive(Serialize, Deserialize, Default)]
struct SaveFile {
    next_id: u64,
    #[serde(default)]
    crowns: u32,
    #[serde(default)]
    clown_hats: u32,
    #[serde(default)]
    cursor: usize, // 0 = system cursor
    #[serde(default)]
    total_kills: u32,
    #[serde(default)]
    deaths: u32,
    #[serde(default)]
    menu_splats: u32,
    #[serde(default)]
    best_time: f32,
    #[serde(default)]
    admin_no_anticheat: bool,
    #[serde(default)]
    admin_no_cheat: bool,
    #[serde(default)]
    muted: bool,
    #[serde(default)]
    coins: u32,
    #[serde(default)]
    owned: Vec<usize>, // cursors bought in the shop
    #[serde(default)]
    snaly_gift: bool, // got the Mini Snail cursor from Snaly
    games: Vec<GameSave>,
}

impl SaveFile {
    /// Browser: the save lives in this device's localStorage.
    #[cfg(target_arch = "wasm32")]
    fn load() -> Self {
        let len = unsafe { ss_load_len() } as usize;
        if len == 0 {
            return Self::default();
        }
        let mut buf = vec![0u8; len];
        unsafe { ss_load(buf.as_mut_ptr()) };
        String::from_utf8(buf)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    #[cfg(target_arch = "wasm32")]
    fn write(&self) {
        if let Ok(s) = serde_json::to_string(self) {
            unsafe { ss_store(s.as_ptr(), s.len() as u32) };
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Old location: next to the exe (still read once, to carry old saves over).
    fn legacy_path() -> Option<PathBuf> {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("serial_snail_saves.json")))
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Per-user folder, writable even when the game is installed system-wide:
    /// Windows: %APPDATA%\Serial Snail   Linux: $XDG_DATA_HOME/serial-snail or ~/.local/share/serial-snail
    fn user_dir() -> Option<PathBuf> {
        if cfg!(windows) {
            std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Serial Snail"))
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .filter(|d| !d.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
                .map(|d| d.join("serial-snail"))
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn path() -> PathBuf {
        match Self::user_dir() {
            Some(dir) => {
                let _ = std::fs::create_dir_all(&dir);
                let p = dir.join("serial_snail_saves.json");
                // first run after the move: copy the old save across so nothing is lost
                if !p.exists() {
                    if let Some(old) = Self::legacy_path().filter(|o| o.exists()) {
                        let _ = std::fs::copy(old, &p);
                    }
                }
                p
            }
            None => Self::legacy_path().unwrap_or_else(|| PathBuf::from("serial_snail_saves.json")),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn write(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }
    fn find(&self, id: u64) -> Option<usize> {
        self.games.iter().position(|g| g.id == id)
    }
}

// ---------------------------------------------------------------- snails, slime, blood

struct Snail {
    pos: Vec2,
    angle: f32,
    speed: f32,
    trail_t: f32,
    phase: f32,
    original: bool,
}

impl Snail {
    fn spawn(avoid: Vec2) -> Snail {
        let (w, h) = (screen_width(), screen_height());
        let mut p = vec2(-30.0, -30.0);
        for _ in 0..10 {
            p = match gen_range(0, 4) {
                0 => vec2(gen_range(0.0, w), -30.0),
                1 => vec2(w + 30.0, gen_range(0.0, h)),
                2 => vec2(gen_range(0.0, w), h + 30.0),
                _ => vec2(-30.0, gen_range(0.0, h)),
            };
            if p.distance(avoid) > 350.0 {
                break;
            }
        }
        let to = avoid - p;
        Snail {
            pos: p,
            angle: to.y.atan2(to.x),
            speed: gen_range(45.0, 70.0),
            trail_t: 0.0,
            phase: gen_range(0.0, TAU),
            original: false,
        }
    }

    fn dir(&self) -> Vec2 {
        vec2(self.angle.cos(), self.angle.sin())
    }

    /// Distance from a point to the snail's body (a capsule from tail to head).
    fn dist_to(&self, p: Vec2) -> f32 {
        let d = self.dir();
        let a = self.pos - d * 20.0;
        let b = self.pos + d * 26.0;
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        p.distance(a + ab * t)
    }

    fn update(&mut self, target: Vec2, dt: f32, time: f32) {
        let to = target - self.pos;
        let desired = to.y.atan2(to.x);
        let mut diff = desired - self.angle;
        while diff > PI {
            diff -= TAU;
        }
        while diff < -PI {
            diff += TAU;
        }
        let turn = 2.6 * dt;
        self.angle += diff.clamp(-turn, turn);
        // they get a little faster the longer you survive
        let ramp = (1.0 + time / 900.0).min(2.0);
        let crawl = 0.7 + 0.3 * (time * 4.0 + self.phase).sin().abs();
        let step = self.speed * ramp * crawl * dt;
        // once the cursor is on top of the snail it stops and sits there instead of circling
        if self.dist_to(target) > BODY_RADIUS * 0.6 && to.length() > 2.0 {
            self.pos += self.dir() * step.min(to.length());
        }
    }
}

struct SlimeDot {
    pos: Vec2,
    born: f32,
}

struct Blood {
    pos: Vec2,
    born: f32,
    blobs: Vec<(Vec2, f32)>,
    shards: Vec<(Vec2, f32)>,
}

impl Blood {
    fn new(pos: Vec2, born: f32) -> Blood {
        let mut blobs = vec![(Vec2::ZERO, gen_range(15.0, 21.0))];
        for _ in 0..16 {
            let a = gen_range(0.0, TAU);
            let d = gen_range(8.0, 34.0);
            blobs.push((vec2(a.cos(), a.sin()) * d, gen_range(4.0, 11.0) * (1.0 - d / 55.0)));
        }
        for _ in 0..14 {
            let a = gen_range(0.0, TAU);
            let d = gen_range(32.0, 75.0);
            blobs.push((vec2(a.cos(), a.sin()) * d, gen_range(1.5, 3.8)));
        }
        let mut shards = vec![];
        for _ in 0..6 {
            let a = gen_range(0.0, TAU);
            shards.push((vec2(a.cos(), a.sin()) * gen_range(10.0, 40.0), gen_range(0.0, TAU)));
        }
        Blood { pos, born, blobs, shards }
    }

    fn draw(&self, now: f32, shell: Color) {
        let age = now - self.born;
        let a = if age > BLOOD_LIFE - 10.0 {
            (BLOOD_LIFE - age) / 10.0
        } else {
            1.0
        }
        .clamp(0.0, 1.0);
        let dark = Color::new(0.42, 0.02, 0.04, 0.92 * a);
        let wet = Color::new(0.68, 0.06, 0.09, 0.9 * a);
        for (o, r) in &self.blobs {
            draw_circle(self.pos.x + o.x, self.pos.y + o.y, *r, dark);
        }
        for (o, r) in &self.blobs {
            draw_circle(self.pos.x + o.x * 0.95, self.pos.y + o.y * 0.95 - 1.0, r * 0.7, wet);
        }
        // little bits of broken shell
        let sc = alpha(mix(shell, BLACK, 0.2), a);
        for (o, rot) in &self.shards {
            let c = self.pos + *o;
            let d = vec2(rot.cos(), rot.sin()) * 4.0;
            let p = vec2(-d.y, d.x) * 0.6;
            draw_triangle(c + d, c - d + p, c - d - p, sc);
        }
    }
}

fn draw_snail(pos: Vec2, angle: f32, color: Color, t: f32, phase: f32, scale: f32) {
    let d = vec2(angle.cos(), angle.sin());
    let perp = vec2(-d.y, d.x);
    let body = mix(color, WHITE, 0.55);
    let body_dark = mix(body, BLACK, 0.3);
    let stretch = 1.0 + 0.08 * (t * 4.0 + phase).sin();

    // soft shadow
    draw_circle(pos.x + 3.0 * scale, pos.y + 4.0 * scale, 16.0 * scale, Color::new(0.0, 0.0, 0.0, 0.18));

    // body (capsule of circles)
    for pass in 0..2 {
        for i in 0..12 {
            let f = i as f32 / 11.0;
            let off = (-20.0 + 42.0 * f) * stretch * scale;
            let r = (6.0 + 2.0 * (f * PI).sin()) * scale;
            let c = pos + d * off;
            if pass == 0 {
                draw_circle(c.x, c.y, r + 1.5 * scale, body_dark);
            } else {
                draw_circle(c.x, c.y, r, body);
            }
        }
    }

    // eye stalks
    let head = pos + d * 22.0 * stretch * scale;
    for s in [-1.0f32, 1.0] {
        let wob = (t * 3.0 + phase + s).sin() * 1.5;
        let tip = head + d * 10.0 * scale + perp * (s * 6.0 + wob) * scale;
        draw_line(head.x, head.y, tip.x, tip.y, 2.2 * scale, body_dark);
        draw_circle(tip.x, tip.y, 3.2 * scale, body);
        let pupil = tip + d * 1.0 * scale;
        draw_circle(pupil.x, pupil.y, 1.7 * scale, Color::new(0.12, 0.08, 0.1, 1.0));
    }

    // shell
    let sc = pos - d * 5.0 * scale;
    let shell_dark = mix(color, BLACK, 0.38);
    draw_circle(sc.x, sc.y, 14.5 * scale, shell_dark);
    draw_circle(sc.x, sc.y, 13.0 * scale, color);
    // spiral
    let mut prev = sc;
    let n = 44;
    for i in 1..=n {
        let f = i as f32 / n as f32;
        let a = angle + f * PI * 4.2;
        let q = sc + vec2(a.cos(), a.sin()) * f * 11.5 * scale;
        draw_line(prev.x, prev.y, q.x, q.y, 2.0 * scale, shell_dark);
        prev = q;
    }
    draw_circle(sc.x - 4.0 * scale, sc.y - 5.0 * scale, 3.2 * scale, Color::new(1.0, 1.0, 1.0, 0.35));
}

fn draw_crown(c: Vec2, size: f32, a: f32) {
    let gold = Color::new(1.0, 0.80, 0.22, a);
    let dark = Color::new(0.72, 0.48, 0.08, a);
    let (w, h) = (size, size * 0.7);
    let (l, r, base) = (c.x - w / 2.0, c.x + w / 2.0, c.y + h * 0.15);
    // spikes
    draw_triangle(vec2(l, base), vec2(l + w * 0.36, base), vec2(l, c.y - h * 0.5), gold);
    draw_triangle(vec2(c.x - w * 0.24, base), vec2(c.x + w * 0.24, base), vec2(c.x, c.y - h * 0.62), gold);
    draw_triangle(vec2(r - w * 0.36, base), vec2(r, base), vec2(r, c.y - h * 0.5), gold);
    // band
    draw_rectangle(l, base, w, h * 0.35, gold);
    draw_rectangle(l, base + h * 0.27, w, h * 0.08, dark);
    // jewels
    for (x, y) in [(l, c.y - h * 0.5), (c.x, c.y - h * 0.62), (r, c.y - h * 0.5)] {
        draw_circle(x, y, size * 0.07, gold);
    }
    draw_circle(c.x, base + h * 0.14, size * 0.07, Color::new(0.85, 0.15, 0.25, a));
    draw_circle(l + w * 0.2, base + h * 0.14, size * 0.05, Color::new(0.2, 0.5, 0.95, a));
    draw_circle(r - w * 0.2, base + h * 0.14, size * 0.05, Color::new(0.2, 0.5, 0.95, a));
}

fn draw_clown_hat(c: Vec2, size: f32, a: f32) {
    let (w, h) = (size * 0.8, size);
    let base = c.y + h * 0.25;
    let tip = vec2(c.x + size * 0.08, c.y - h * 0.7);
    draw_triangle(vec2(c.x - w / 2.0, base), vec2(c.x + w / 2.0, base), tip, Color::new(0.93, 0.22, 0.30, a));
    // polka dots
    for (dx, dy, col) in [
        (-0.18, 0.05, Color::new(1.0, 0.85, 0.2, a)),
        (0.16, -0.05, Color::new(0.25, 0.6, 1.0, a)),
        (0.0, -0.35, Color::new(1.0, 0.85, 0.2, a)),
        (0.05, 0.12, Color::new(0.4, 0.85, 0.4, a)),
    ] {
        draw_circle(c.x + dx * size, c.y + dy * size, size * 0.06, col);
    }
    // ruffle + pompom
    for i in 0..6 {
        let x = c.x - w / 2.0 + w * (i as f32 + 0.5) / 6.0;
        draw_circle(x, base + 1.0, size * 0.09, Color::new(0.98, 0.98, 0.98, a));
    }
    draw_circle(tip.x, tip.y, size * 0.12, Color::new(1.0, 0.85, 0.2, a));
}

/// The 1-hour reward: a crown, or a clown hat if cheats were used.
fn draw_hat(clown: bool, c: Vec2, size: f32, a: f32) {
    if clown {
        draw_clown_hat(c, size, a)
    } else {
        draw_crown(c, size, a)
    }
}

/// The crowns / clown hats counter box (main menu, and the fly-in after a reward).
/// `pop` > 1 makes the icon and number bounce.
fn draw_reward_stat(at: Vec2, clown: bool, count: u32, pop: f32) {
    let col = if clown { CHEAT } else { GOLD };
    draw_rectangle(at.x, at.y, 230.0, 64.0, Color::new(0.07, 0.10, 0.08, 0.9));
    draw_rectangle_lines(at.x, at.y, 230.0, 64.0, 2.0, alpha(col, 0.7));
    draw_hat(clown, vec2(at.x + 40.0, at.y + 34.0), 40.0 * pop, 1.0);
    draw_text(&format!("x {}", count), at.x + 74.0, at.y + 36.0, 36.0 * pop, col);
    draw_text(if clown { "1 hour, with cheats" } else { "1 hour, no cheats" }, at.x + 76.0, at.y + 56.0, 18.0, DIM);
}

fn draw_coin(c: Vec2, r: f32) {
    draw_circle(c.x, c.y, r, Color::new(0.75, 0.52, 0.08, 1.0));
    draw_circle(c.x, c.y, r * 0.8, GOLD);
    draw_circle_lines(c.x, c.y, r * 0.55, r * 0.12, Color::new(0.75, 0.52, 0.08, 1.0));
    draw_circle(c.x - r * 0.3, c.y - r * 0.3, r * 0.18, Color::new(1.0, 1.0, 1.0, 0.6));
}

fn draw_coin_stat(at: Vec2, coins: u32) {
    draw_rectangle(at.x, at.y, 230.0, 64.0, Color::new(0.07, 0.10, 0.08, 0.9));
    draw_rectangle_lines(at.x, at.y, 230.0, 64.0, 2.0, alpha(GOLD, 0.7));
    draw_coin(vec2(at.x + 40.0, at.y + 32.0), 18.0);
    draw_text(&format!("{}", coins), at.x + 74.0, at.y + 36.0, 36.0, GOLD);
    draw_text("1 per kill, no cheats", at.x + 76.0, at.y + 56.0, 18.0, DIM);
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn speech_bubble(anchor: Vec2, shown: &str, full: &str) {
    let m = measure_text(full, None, 26, 1.0);
    let (bw, bh) = (m.width + 36.0, 52.0);
    let x = (anchor.x - bw / 2.0).clamp(10.0, screen_width() - bw - 10.0);
    let y = (anchor.y - bh - 18.0).max(10.0);
    let fill = Color::new(0.97, 0.96, 0.90, 1.0);
    draw_rectangle(x + 4.0, y + 5.0, bw, bh, Color::new(0.0, 0.0, 0.0, 0.35));
    draw_triangle(vec2(anchor.x - 10.0, y + bh - 1.0), vec2(anchor.x + 10.0, y + bh - 1.0), vec2(anchor.x, y + bh + 16.0), fill);
    draw_rectangle(x, y, bw, bh, fill);
    draw_rectangle_lines(x, y, bw, bh, 2.0, GOLD);
    draw_text(shown, x + 18.0, y + 34.0, 26.0, Color::new(0.12, 0.10, 0.10, 1.0));
}

#[derive(PartialEq)]
enum Outcome {
    Nothing,
    Died,
    Crowned(bool), // true = clown hat
}

// ---------------------------------------------------------------- one running game

#[derive(Clone, Copy, PartialEq)]
enum PauseTab {
    Main,
    Reward, // just got a crown / clown hat: keep going or quit
    Settings,
    Cheats,
}

struct Game {
    save: GameSave,
    snails: Vec<Snail>,
    slime: Vec<SlimeDot>,
    blood: Vec<Blood>,
    touch: f32,
    paused: Option<PauseTab>,
    last_cursor: Vec2,
    notices: Vec<(String, f32, Color)>,
    autosave: f32,
    cutscene: Option<f32>,
    plus_one: Option<f32>,
    spam_anchor: Vec2,
    spam_count: u32,
    no_anticheat: bool, // admin: anti-anticheat
    fly: Option<f32>,
    fly_from: Vec2,
    fly_clown: bool,
    camp_anchor: Vec2,
    camp_time: f32,
    last_coins: u32, // coins paid out at the last crown
}

impl Game {
    fn new(save: GameSave, cursor: Vec2) -> Game {
        let mut snails: Vec<Snail> = save
            .snails
            .iter()
            .map(|s| Snail {
                pos: vec2(s.x, s.y),
                angle: s.angle,
                speed: s.speed,
                trail_t: 0.0,
                phase: gen_range(0.0, TAU),
                original: s.original,
            })
            .collect();
        let fresh = snails.is_empty() && save.play_time == 0.0;
        if fresh {
            snails.push(Snail::spawn(cursor));
        }
        // the first snail of a game is "the original" (older saves: the first in the list)
        if !snails.iter().any(|s| s.original) {
            if let Some(s) = snails.first_mut() {
                s.original = true;
            }
        }
        let mut g = Game {
            save,
            snails,
            slime: vec![],
            blood: vec![],
            touch: 0.0,
            paused: None,
            last_cursor: cursor,
            notices: vec![],
            autosave: 0.0,
            cutscene: None,
            plus_one: None,
            spam_anchor: Vec2::ZERO,
            spam_count: 0,
            no_anticheat: false,
            fly: None,
            fly_from: Vec2::ZERO,
            fly_clown: false,
            camp_anchor: cursor,
            camp_time: 0.0,
            last_coins: 0,
        };
        // older saves: count the reward they already have
        if g.save.hour_rewards == 0 && (g.save.crowned || g.save.clown) {
            g.save.hour_rewards = 1;
            g.save.last_reward_clown = g.save.clown && !g.save.crowned;
        }
        if fresh {
            g.notice("Don't let it touch your cursor.", INK);
        }
        g
    }

    fn notice(&mut self, s: &str, c: Color) {
        self.notices.push((s.to_string(), 4.0, c));
    }

    fn killer(&self) -> bool {
        (self.save.killer_cheat || self.save.killer_earned) && self.save.killer_suspend <= 0.0
    }

    fn to_save(&self) -> GameSave {
        let mut s = self.save.clone();
        s.snails = self
            .snails
            .iter()
            .map(|sn| SnailSave { x: sn.pos.x, y: sn.pos.y, angle: sn.angle, speed: sn.speed, original: sn.original })
            .collect();
        s
    }

    fn update(&mut self, dt: f32, cursor: Vec2, click: bool) -> Outcome {
        // crowning scene: everything stops while the original snail comes to crown you
        if let Some(c) = self.cutscene.as_mut() {
            *c += dt;
            let c = *c;
            self.touch = 0.0;
            if let Some(s) = self.snails.iter_mut().find(|s| s.original) {
                let to = cursor - s.pos;
                s.angle = to.y.atan2(to.x);
                let gap = to.length() - 90.0;
                if gap > 0.0 {
                    s.pos += s.dir() * (260.0 * dt).min(gap);
                }
            }
            if c >= CROWN_SCENE {
                // next: the stat box slides in and the crown flies into it
                self.cutscene = None;
                self.fly = Some(0.0);
                // start from the crown the original snail is holding up
                self.fly_from = self
                    .snails
                    .iter()
                    .find(|s| s.original)
                    .map_or(cursor, |s| s.pos + vec2(0.0, -40.0));
                self.fly_clown = self.save.cheats_used;
            }
            return Outcome::Nothing;
        }
        if let Some(f) = self.fly.as_mut() {
            *f += dt;
            self.touch = 0.0;
            if *f >= FLY_TIME {
                // the reward only counts once the animation is done
                self.fly = None;
                let clown = self.fly_clown;
                self.save.hour_rewards += 1;
                self.save.last_reward_clown = clown;
                if clown {
                    self.save.clown = true;
                    self.notice("Cheater! Enjoy your clown hat.", CHEAT);
                } else {
                    self.save.crowned = true;
                    self.notice("You have been crowned!", GOLD);
                }
                return Outcome::Crowned(clown);
            }
            return Outcome::Nothing;
        }
        if let Some(p) = self.plus_one.as_mut() {
            *p += dt;
            if *p > 3.0 {
                self.plus_one = None;
            }
        }

        self.save.play_time += dt;
        let time = self.save.play_time;

        // a crown (or clown hat) for every full hour survived
        if time >= (self.save.hour_rewards + 1) as f32 * CROWN_TIME {
            if !self.snails.iter().any(|s| s.original) {
                let mut s = Snail::spawn(cursor);
                s.original = true;
                self.snails.push(s);
            }
            self.cutscene = Some(0.0);
            self.touch = 0.0;
            return Outcome::Nothing;
        }

        if !self.save.cheats_used && !self.save.killer_earned && time >= KILLER_UNLOCK {
            self.save.killer_earned = true;
            self.notice("10 minutes survived - KILLER MODE unlocked! Click snails to squash them.", DANGER);
        }

        self.save.spawn_timer += dt;
        if self.save.spawn_timer >= SPAWN_EVERY {
            self.save.spawn_timer -= SPAWN_EVERY;
            self.snails.push(Snail::spawn(cursor));
            self.notice("Another snail has joined the hunt...", GOLD);
        }

        for s in &mut self.snails {
            s.update(cursor, dt, time);
            s.trail_t += dt;
            if s.trail_t >= 0.1 {
                s.trail_t = 0.0;
                self.slime.push(SlimeDot { pos: s.pos - s.dir() * 16.0, born: time });
            }
        }

        // keep snails from stacking on each other
        let n = self.snails.len();
        for i in 0..n {
            for j in (i + 1)..n {
                let d = self.snails[j].pos - self.snails[i].pos;
                let dist = d.length();
                if dist < 32.0 && dist > 0.01 {
                    let push = d / dist * (32.0 - dist) * 0.5;
                    self.snails[i].pos -= push;
                    self.snails[j].pos += push;
                }
            }
        }

        // anticheat: 100 clicks in a row on (almost) the same spot suspends killer mode for 10 min
        if self.save.killer_suspend > 0.0 {
            self.save.killer_suspend -= dt;
            if self.save.killer_suspend <= 0.0 {
                self.save.killer_suspend = 0.0;
                self.notice("Suspension over - killer mode is back.", ACCENT);
            }
        }
        if self.killer() && click && !self.no_anticheat {
            if cursor.distance(self.spam_anchor) < 25.0 {
                self.spam_count += 1;
            } else {
                self.spam_anchor = cursor;
                self.spam_count = 1;
            }
            if self.spam_count >= 100 {
                self.spam_count = 0;
                self.save.killer_suspend = 600.0;
                self.notice("ANTICHEAT: click spam detected - killer mode suspended for 10 minutes.", DANGER);
                return Outcome::Nothing;
            }
        }
        // anti-camping: in killer mode you can't sit in one area clicking snails forever
        if self.killer() && !self.no_anticheat {
            if cursor.distance(self.camp_anchor) > CAMP_RADIUS {
                self.camp_anchor = cursor;
                self.camp_time = 0.0;
            } else {
                self.camp_time += dt;
            }
            if self.camp_time >= CAMP_LIMIT {
                self.camp_time = 0.0;
                self.save.killer_suspend = 600.0;
                self.notice("ANTICHEAT: camping detected - killer mode suspended for 10 minutes.", DANGER);
                return Outcome::Nothing;
            }
        } else {
            self.camp_anchor = cursor;
            self.camp_time = 0.0;
        }

        if self.killer() && click {
            let mut best: Option<(usize, f32)> = None;
            for (i, s) in self.snails.iter().enumerate() {
                let d = s.dist_to(cursor);
                if d < KILL_RADIUS && best.map_or(true, |(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            }
            if let Some((i, _)) = best {
                // a splatted snail is replaced by a fresh one crawling in from a screen edge
                let s = std::mem::replace(&mut self.snails[i], Snail::spawn(cursor));
                self.snails[i].original = s.original; // the original always comes back
                self.blood.push(Blood::new(s.pos, time));
                self.save.kills += 1;
            }
        }

        self.slime.retain(|d| time - d.born < TRAIL_LIFE);
        self.blood.retain(|b| time - b.born < BLOOD_LIFE);

        let touching = self.snails.iter().any(|s| s.dist_to(cursor) < BODY_RADIUS);
        if touching {
            // the 1-second grace only exists in killer mode; otherwise a touch is instant death
            self.touch = if self.killer() { self.touch + dt } else { TOUCH_KILL_TIME };
        } else {
            self.touch = 0.0;
        }
        if self.touch >= TOUCH_KILL_TIME {
            if self.save.immortal {
                self.touch = TOUCH_KILL_TIME;
            } else {
                return Outcome::Died;
            }
        }

        for n in &mut self.notices {
            n.1 -= dt;
        }
        self.notices.retain(|n| n.1 > 0.0);
        self.autosave += dt;
        Outcome::Nothing
    }

    /// `counts` = (crowns, clown hats) before this game's pending reward.
    fn draw(&self, t: f32, counts: (u32, u32)) {
        let time = self.save.play_time;
        let color = pal(self.save.color);
        let (w, h) = (screen_width(), screen_height());

        for b in &self.blood {
            b.draw(time, color);
        }
        let slime = mix(color, WHITE, 0.75);
        for d in &self.slime {
            let a = 1.0 - (time - d.born) / TRAIL_LIFE;
            draw_circle(d.pos.x, d.pos.y, 4.0 + 3.0 * a, alpha(slime, 0.28 * a));
        }
        // snails freeze in place while paused
        let anim = if self.paused.is_some() { 0.0 } else { t };
        for s in &self.snails {
            draw_snail(s.pos, s.angle, color, anim, s.phase, 1.0);
        }

        let c = self.last_cursor;

        if let Some(k) = self.cutscene {
            if let Some(s) = self.snails.iter().find(|s| s.original) {
                let cheat = self.save.cheats_used;
                let again = self.save.hour_rewards > 0;
                let msg = match (cheat, again) {
                    (true, false) => "You only beat me by cheating. Here's your clown hat.",
                    (true, true) => "Still cheating? Another clown hat for you.",
                    (false, false) => "You've beaten me, here I shall crown you.",
                    (false, true) => "Another hour?! Fine. Take another crown.",
                };
                let shown: String = msg.chars().take(((k - 0.4).max(0.0) * 26.0) as usize).collect();
                speech_bubble(s.pos + vec2(0.0, -28.0), &shown, msg);
                // the snail raises the crown at the end of its line; it then flies to the stat box
                let start = CROWN_SCENE - 1.2;
                if k > start {
                    let f = smooth((k - start) / 0.8);
                    draw_hat(cheat, s.pos + vec2(0.0, -10.0 - 30.0 * f), 34.0 * f, 1.0);
                }
            }
        }
        if let Some(f) = self.fly {
            let clown = self.fly_clown;
            let old = if clown { counts.1 } else { counts.0 };
            // 0-0.4s slide in from the left, 0.4-1.4s crown flies in, then +1, 2.5-2.9s slide out
            let slide = if f < 0.4 { smooth(f / 0.4) } else if f > 2.5 { 1.0 - smooth((f - 2.5) / 0.4) } else { 1.0 };
            let at = vec2(-250.0 + 270.0 * slide, STAT_Y);
            let arrived = f >= 1.4;
            let pop = if arrived { 1.0 + 0.45 * (-(f - 1.4) * 6.0).exp() } else { 1.0 };
            draw_reward_stat(at, clown, if arrived { old + 1 } else { old }, pop);
            if f < 0.4 {
                draw_hat(clown, self.fly_from, 34.0, 1.0); // still held by the snail
            } else if f < 1.4 {
                let k = smooth(f - 0.4);
                let to = at + vec2(40.0, 34.0);
                let p = self.fly_from.lerp(to, k) - vec2(0.0, (k * PI).sin() * 140.0);
                draw_hat(clown, p, 34.0 + 6.0 * k, 1.0);
            }
            if arrived && f < 2.5 {
                let a = 1.0 - (f - 1.4) / 1.1;
                let col = if clown { CHEAT } else { GOLD };
                draw_text("+1", at.x + 242.0, at.y + 44.0 - (f - 1.4) * 20.0, 44.0, alpha(col, a));
            }
        }
        if let Some(p) = self.plus_one {
            let a = (1.0 - p / 3.0).clamp(0.0, 1.0);
            let pos = c + vec2(28.0, -46.0 - p * 30.0);
            draw_text("+1", pos.x, pos.y, 44.0, alpha(if self.save.last_reward_clown { CHEAT } else { GOLD }, a));
            draw_hat(self.save.last_reward_clown, pos + vec2(60.0, -14.0), 32.0, a);
        }

        if self.killer() && self.paused.is_none() {
            draw_circle_lines(c.x, c.y, KILL_RADIUS, 2.0, alpha(DANGER, 0.8));
            draw_line(c.x - 26.0, c.y, c.x - 10.0, c.y, 2.0, DANGER);
            draw_line(c.x + 10.0, c.y, c.x + 26.0, c.y, 2.0, DANGER);
            draw_line(c.x, c.y - 26.0, c.x, c.y - 10.0, 2.0, DANGER);
            draw_line(c.x, c.y + 10.0, c.x, c.y + 26.0, 2.0, DANGER);
        }

        if self.touch > 0.0 {
            let k = self.touch / TOUCH_KILL_TIME;
            draw_rectangle(0.0, 0.0, w, h, Color::new(1.0, 0.0, 0.0, 0.22 * k));
            draw_rectangle_lines(0.0, 0.0, w, h, 30.0 * k, Color::new(1.0, 0.0, 0.0, 0.6 * k));
            draw_circle_lines(c.x, c.y, 40.0 * (1.0 - k) + 8.0, 3.0, DANGER);
            if self.save.immortal {
                draw_circle_lines(c.x, c.y, 22.0, 3.0, GOLD);
            }
        }

        // HUD
        draw_text(&format!("Survived {}", fmt_time(time)), 20.0, 38.0, 34.0, INK);
        let next = (SPAWN_EVERY - self.save.spawn_timer).ceil() as i32;
        draw_text(
            &format!("Snails: {}    Kills: {}    Next snail in {}s", self.snails.len(), self.save.kills, next),
            20.0,
            66.0,
            22.0,
            DIM,
        );
        let mut x = 20.0;
        let mut tag = |s: &str, c: Color| {
            let m = measure_text(s, None, 20, 1.0);
            draw_rectangle(x, 78.0, m.width + 16.0, 26.0, alpha(c, 0.22));
            draw_rectangle_lines(x, 78.0, m.width + 16.0, 26.0, 1.5, c);
            draw_text(s, x + 8.0, 97.0, 20.0, c);
            x += m.width + 26.0;
        };
        if self.save.immortal {
            tag("IMMORTAL", GOLD);
        }
        if self.killer() {
            tag(if self.save.killer_earned { "KILLER MODE (earned)" } else { "KILLER MODE" }, DANGER);
        }
        if self.save.killer_suspend > 0.0 {
            tag(&format!("KILLER SUSPENDED {}", fmt_time(self.save.killer_suspend)), DANGER);
        }
        if self.camp_time >= CAMP_WARN && self.paused.is_none() {
            let left = (CAMP_LIMIT - self.camp_time).ceil() as i32;
            let pulse = 0.6 + 0.4 * (t * 8.0).sin().abs();
            draw_circle_lines(self.camp_anchor.x, self.camp_anchor.y, CAMP_RADIUS, 3.0, alpha(DANGER, 0.5 * pulse));
            text_centered(
                &format!("MOVE AROUND! No camping - killer mode suspended in {}s", left),
                vec2(w / 2.0, h * 0.2),
                34,
                alpha(DANGER, pulse),
            );
        }
        if self.save.hour_rewards > 0 {
            tag(&format!("HOURS BEATEN x{}", self.save.hour_rewards), GOLD);
        }
        let next = (self.save.hour_rewards + 1) as f32 * CROWN_TIME - time;
        if self.save.cheats_used {
            tag(&format!("Next clown hat in {}", fmt_time(next)), DIM);
        } else {
            tag(&format!("Next crown in {}", fmt_time(next)), DIM);
        }
        if self.save.cheats_used {
            tag("CHEATS USED", CHEAT);
        } else if !self.save.killer_earned {
            tag(&format!("Killer mode in {}", fmt_time(KILLER_UNLOCK - time)), DIM);
        }
        if self.paused.is_none() {
            let r = pause_button_rect();
            let hover = r.contains(self.last_cursor);
            draw_rectangle(r.x, r.y, r.w, r.h, if hover { alpha(ACCENT, 0.35) } else { Color::new(0.13, 0.19, 0.15, 0.9) });
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, ACCENT);
            draw_rectangle(r.x + 16.0, r.y + 13.0, 5.0, 18.0, INK);
            draw_rectangle(r.x + 26.0, r.y + 13.0, 5.0, 18.0, INK);
            draw_text("Pause (Esc)", r.x + 42.0, r.y + 29.0, 22.0, INK);
        }

        for (i, (s, life, col)) in self.notices.iter().enumerate() {
            let a = life.min(1.0);
            text_centered(s, vec2(w / 2.0, h - 60.0 - i as f32 * 34.0), 28, alpha(*col, a));
        }
    }
}

fn pause_button_rect() -> Rect {
    Rect::new(screen_width() - 180.0, 16.0, 160.0, 44.0)
}

// ---------------------------------------------------------------- tiny immediate-mode UI

struct Ui {
    mouse: Vec2,
    click: bool,
    pressed: bool, // a button was pressed this frame (plays the click sound)
}

fn text_centered(s: &str, c: Vec2, size: u16, color: Color) {
    let m = measure_text(s, None, size, 1.0);
    draw_text(s, c.x - m.width / 2.0, c.y + m.offset_y / 2.0, size as f32, color);
}

impl Ui {
    fn hover(&self, r: Rect) -> bool {
        r.contains(self.mouse)
    }

    fn take_click(&mut self, r: Rect) -> bool {
        if self.click && self.hover(r) {
            self.click = false;
            self.pressed = true;
            true
        } else {
            false
        }
    }

    fn button(&mut self, r: Rect, label: &str) -> bool {
        self.button_ex(r, label, true, ACCENT)
    }

    fn button_ex(&mut self, r: Rect, label: &str, enabled: bool, tint: Color) -> bool {
        let hover = enabled && self.hover(r);
        let bg = if !enabled {
            Color::new(0.2, 0.22, 0.2, 1.0)
        } else if hover {
            alpha(tint, 0.35)
        } else {
            Color::new(0.13, 0.19, 0.15, 1.0)
        };
        draw_rectangle(r.x + 3.0, r.y + 4.0, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.3));
        draw_rectangle(r.x, r.y, r.w, r.h, bg);
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, if enabled { tint } else { DIM });
        text_centered(label, vec2(r.x + r.w / 2.0, r.y + r.h / 2.0), 26, if enabled { INK } else { DIM });
        enabled && self.take_click(r)
    }

    /// Grid of snail colors. Returns a newly picked color.
    fn color_picker(&mut self, x: f32, y: f32, selected: usize, t: f32) -> Option<usize> {
        let mut picked = None;
        for (i, (name, _)) in PALETTE.iter().enumerate() {
            let r = Rect::new(x + (i % 4) as f32 * 104.0, y + (i / 4) as f32 * 92.0, 96.0, 84.0);
            let sel = i == selected;
            let hover = self.hover(r);
            draw_rectangle(r.x, r.y, r.w, r.h, if hover { Color::new(0.18, 0.26, 0.2, 1.0) } else { Color::new(0.12, 0.17, 0.13, 1.0) });
            draw_rectangle_lines(r.x, r.y, r.w, r.h, if sel { 3.0 } else { 1.0 }, if sel { pal(i) } else { DIM });
            draw_snail(vec2(r.x + 46.0, r.y + 34.0), 0.0, pal(i), if hover { t } else { 0.0 }, i as f32, 0.85);
            text_centered(name, vec2(r.x + r.w / 2.0, r.y + 70.0), 18, if sel { INK } else { DIM });
            if self.take_click(r) {
                picked = Some(i);
            }
        }
        picked
    }
}

fn edit_text(buf: &mut String, typed: &[char]) {
    for &c in typed {
        if !c.is_control() && buf.chars().count() < 24 {
            buf.push(c);
        }
    }
    if is_key_pressed(KeyCode::Backspace) {
        buf.pop();
    }
}

fn text_box(r: Rect, text: &str, t: f32) {
    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.05, 0.08, 0.06, 1.0));
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, ACCENT);
    let caret = if (t * 2.0) as i32 % 2 == 0 { "|" } else { "" };
    draw_text(&format!("{}{}", text, caret), r.x + 14.0, r.y + r.h / 2.0 + 10.0, 30.0, INK);
}

fn panel(r: Rect) {
    draw_rectangle(r.x + 6.0, r.y + 8.0, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.4));
    draw_rectangle(r.x, r.y, r.w, r.h, PANEL);
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, alpha(ACCENT, 0.6));
}

// ---------------------------------------------------------------- app / screens

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Main,
    Customize,
    List,
    NewGame,
    Playing,
    Dead,
}

struct DeadInfo {
    coins: u32,
    cheated: bool, // cheats used: no coins
    name: String,
    time: f32,
    kills: u32,
    color: usize,
    anim: f32,
}

#[derive(Default)]
struct ListUi {
    popup: Option<(u64, Vec2)>,
    renaming: Option<(u64, String)>,
    deleting: Option<u64>,
    scroll: f32,
}

/// Snails that wander across the start menu and can be splatted.
#[derive(Default)]
struct MenuCritters {
    snails: Vec<(Snail, usize)>,
    slime: Vec<SlimeDot>,
    blood: Vec<(Blood, usize)>,
}

fn menu_snail() -> (Snail, usize) {
    let (w, h) = (screen_width(), screen_height());
    let target = vec2(gen_range(w * 0.15, w * 0.85), gen_range(h * 0.15, h * 0.85));
    let mut s = Snail::spawn(target);
    s.speed = gen_range(60.0, 110.0);
    (s, gen_range(0, PALETTE.len() as i32) as usize)
}

struct App {
    shop_open: bool,
    shop_page: usize,
    cust_page: usize,
    shop_anim: f32,
    snaly_clicks: u32,
    snaly_msg: String,
    snaly_bounce: f32,
    snaly_kicked: bool, // kicked out by Snaly; the next visit brings a gift
    snaly_gift_t: f32,
    admin_open: bool,
    sfx: Sfx,
    motd: &'static str,
    toasts: Vec<(String, f32)>,
    known_unlocked: Vec<bool>,
    mouse_shown: bool,
    menu: MenuCritters,
    saves: SaveFile,
    screen: Screen,
    platform: Platform,
    list: ListUi,
    new_name: String,
    new_color: usize,
    game: Option<Game>,
    dead: Option<DeadInfo>,
    decor: Vec<(Vec2, f32, f32)>,
    typed: Vec<char>,
    t: f32,
    quit: bool,
}

impl App {
    fn new(sfx: Sfx) -> App {
        let saves = SaveFile::load();
        let known_unlocked = (0..CURSORS.len()).map(|i| cursor_unlocked(&saves, i)).collect();
        let mut decor = vec![];
        for _ in 0..90 {
            decor.push((
                vec2(gen_range(0.0, 1.0), gen_range(0.0, 1.0)),
                gen_range(2.0, 7.0),
                gen_range(-0.04, 0.05),
            ));
        }
        App {
            shop_open: false,
            shop_page: 0,
            cust_page: 0,
            shop_anim: 0.0,
            snaly_clicks: 0,
            snaly_msg: String::new(),
            snaly_bounce: 10.0,
            snaly_kicked: false,
            snaly_gift_t: 10.0,
            admin_open: false,
            sfx,
            motd: motd::today(),
            toasts: vec![],
            known_unlocked,
            mouse_shown: true,
            menu: MenuCritters { snails: (0..5).map(|_| menu_snail()).collect(), ..Default::default() },
            saves,
            screen: Screen::Main,
            platform: Platform::new(),
            list: ListUi::default(),
            new_name: String::new(),
            new_color: 0,
            game: None,
            dead: None,
            decor,
            typed: vec![],
            t: 0.0,
            quit: false,
        }
    }

    fn commit(saves: &mut SaveFile, g: &mut Game) {
        g.autosave = 0.0;
        let s = g.to_save();
        match saves.find(s.id) {
            Some(i) => saves.games[i] = s,
            None => saves.games.push(s),
        }
        saves.write();
    }

    fn save_current(&mut self) {
        if let Some(g) = self.game.as_mut() {
            Self::commit(&mut self.saves, g);
        }
    }

    fn start(&mut self, save: GameSave, cursor: Vec2) {
        self.game = Some(Game::new(save, cursor));
        self.screen = Screen::Playing;
    }

    fn frame(&mut self) {
        let dt = get_frame_time().min(0.05);
        self.t += dt;
        self.typed.clear();
        while let Some(c) = get_char_pressed() {
            self.typed.push(c);
        }
        let mut ui = Ui { mouse: mouse_position().into(), click: is_mouse_button_pressed(MouseButton::Left), pressed: false };

        clear_background(BG);
        for (p, r, shade) in &self.decor {
            let c = Color::new(BG.r + shade, BG.g + shade * 1.2, BG.b + shade, 1.0);
            draw_circle(p.x * screen_width(), p.y * screen_height(), *r, c);
        }

        // Ctrl+M toggles the admin panel; while it is open the screen underneath gets no clicks
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        if ctrl && is_key_pressed(KeyCode::M) {
            self.admin_open = !self.admin_open;
        }
        // mute button (bottom-right, every screen): handled before the screen so the click isn't used twice
        let mute_hover = mute_button_rect().contains(ui.mouse);
        if ui.click && mute_hover {
            ui.click = false;
            self.saves.muted = !self.saves.muted;
            self.saves.write();
            self.sfx.muted = self.saves.muted;
            ui.pressed = true; // a click sound when un-muting
        }
        self.sfx.muted = self.saves.muted;

        let admin_click = ui.click;
        if self.admin_open {
            ui.click = false;
            if self.screen == Screen::Playing {
                if let Some(g) = self.game.as_mut() {
                    if g.paused.is_none() {
                        g.paused = Some(PauseTab::Main); // never die behind the admin panel
                    }
                }
            }
        }

        match self.screen {
            Screen::Main => self.main_menu(&mut ui, dt),
            Screen::Customize => self.customize(&mut ui, dt),
            Screen::List => self.game_list(&mut ui),
            Screen::NewGame => self.new_game(&mut ui),
            Screen::Playing => self.playing(&mut ui, dt),
            Screen::Dead => self.dead_screen(&mut ui, dt),
        }
        draw_mute_button(self.saves.muted, mute_hover);
        if self.admin_open {
            let mut aui = Ui { mouse: ui.mouse, click: admin_click, pressed: false };
            self.admin_panel(&mut aui);
            ui.pressed |= aui.pressed;
        }
        if ui.pressed {
            self.sfx.click();
        }

        // achievement unlocks -> toast
        for i in 0..CURSORS.len() {
            let now = cursor_unlocked(&self.saves, i);
            if now && !self.known_unlocked[i] {
                let msg = if ACHIEVEMENTS[i].is_empty() {
                    format!("New cursor: {}!", CURSORS[i].0)
                } else {
                    format!("Achievement unlocked: {}!  New cursor: {}", ACHIEVEMENTS[i], CURSORS[i].0)
                };
                self.toasts.push((msg, 5.0));
            }
            self.known_unlocked[i] = now;
        }
        let w = screen_width();
        for (i, (msg, life)) in self.toasts.iter_mut().enumerate() {
            *life -= dt;
            let a = life.min(1.0).max(0.0);
            let m = measure_text(msg.as_str(), None, 26, 1.0);
            let r = Rect::new(w / 2.0 - m.width / 2.0 - 24.0, 24.0 + i as f32 * 60.0, m.width + 48.0, 48.0);
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(PANEL, 0.95 * a));
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, alpha(GOLD, a));
            draw_text(msg, r.x + 24.0, r.y + 32.0, 26.0, alpha(GOLD, a));
        }
        self.toasts.retain(|t| t.1 > 0.0);

        // custom cursor, drawn on top of everything
        let custom = self.saves.cursor != 0 && cursor_unlocked(&self.saves, self.saves.cursor);
        if custom == self.mouse_shown {
            show_mouse(!custom);
            self.mouse_shown = !custom;
        }
        if custom {
            draw_cursor_icon(self.saves.cursor, mouse_position().into(), self.t, 1.0);
        } else {
            // "System": the real Windows cursor, never a drawn one
            platform::system_cursor();
        }
    }

    fn admin_panel(&mut self, ui: &mut Ui) {
        let w = screen_width();
        let pr = Rect::new(w - 460.0, 90.0, 440.0, 520.0);
        panel(pr);
        draw_rectangle_lines(pr.x, pr.y, pr.w, pr.h, 3.0, DANGER);
        text_centered("ADMIN", vec2(pr.x + pr.w / 2.0, pr.y + 42.0), 44, DANGER);
        text_centered("Ctrl+M to open / close", vec2(pr.x + pr.w / 2.0, pr.y + 70.0), 18, DIM);
        let bx = pr.x + 24.0;
        let on = |b: bool| if b { "ON" } else { "OFF" };

        // anti-anticheat: the click-spam check is switched off
        let label = format!("Anti-anticheat: {}", on(self.saves.admin_no_anticheat));
        if ui.button_ex(Rect::new(bx, pr.y + 92.0, 392.0, 54.0), &label, true, if self.saves.admin_no_anticheat { GOLD } else { DIM }) {
            self.saves.admin_no_anticheat = !self.saves.admin_no_anticheat;
            if self.saves.admin_no_anticheat {
                if let Some(g) = self.game.as_mut() {
                    g.save.killer_suspend = 0.0; // lift any suspension now
                    g.spam_count = 0;
                }
            }
            self.saves.write();
        }
        text_centered("Click spam never suspends killer mode", vec2(pr.x + pr.w / 2.0, pr.y + 164.0), 18, DIM);

        // no cheat: cheats don't mark the game as cheated
        let label = format!("No cheat: {}", on(self.saves.admin_no_cheat));
        if ui.button_ex(Rect::new(bx, pr.y + 182.0, 392.0, 54.0), &label, true, if self.saves.admin_no_cheat { GOLD } else { DIM }) {
            self.saves.admin_no_cheat = !self.saves.admin_no_cheat;
            self.saves.write();
        }
        text_centered("Cheats won't mark games or block crowns", vec2(pr.x + pr.w / 2.0, pr.y + 254.0), 18, DIM);

        // edit time of the running game
        draw_text("Edit time", bx, pr.y + 296.0, 28.0, INK);
        match self.game.as_mut() {
            Some(g) => {
                draw_text(&format!("Survived: {}", fmt_time(g.save.play_time)), bx, pr.y + 326.0, 24.0, GOLD);
                let steps: [(&str, f32); 5] = [("-10m", -600.0), ("-1m", -60.0), ("+1m", 60.0), ("+10m", 600.0), ("+1h", 3600.0)];
                let mut changed = false;
                for (k, (label, d)) in steps.iter().enumerate() {
                    if ui.button_ex(Rect::new(bx + k as f32 * 79.0, pr.y + 340.0, 72.0, 50.0), label, true, ACCENT) {
                        g.save.play_time = (g.save.play_time + d).max(0.0);
                        changed = true;
                    }
                }
                if changed {
                    Self::commit(&mut self.saves, g);
                }
            }
            None => {
                draw_text("Start a game to edit its time.", bx, pr.y + 330.0, 22.0, DIM);
            }
        }

        if ui.button_ex(Rect::new(bx + 96.0, pr.y + pr.h - 80.0, 200.0, 56.0), "Close", true, DIM) {
            self.admin_open = false;
        }
    }

    fn customize(&mut self, ui: &mut Ui, dt: f32) {
        let (w, h) = (screen_width(), screen_height());
        // shop dropdown animation (0 = up and hidden, 1 = fully down)
        let target = if self.shop_open { 1.0 } else { 0.0 };
        self.shop_anim += (target - self.shop_anim) * (dt * 9.0).min(1.0);
        if (self.shop_anim - target).abs() < 0.002 {
            self.shop_anim = target;
        }
        let shop_active = self.shop_anim > 0.0;
        // the grid underneath gets no clicks while the shop is down
        let mut grid = Ui { mouse: ui.mouse, click: ui.click && !shop_active, pressed: false };

        text_centered("Customize Cursor", vec2(w / 2.0, 66.0), 60, INK);
        text_centered("Pick your cursor. Locked ones come from achievements, the Shop, or... Snaly.", vec2(w / 2.0, 104.0), 24, DIM);
        {
            let pages = (CURSORS.len() + 17) / 18;
            text_centered(&format!("Page {} of {}", self.cust_page.min(pages - 1) + 1, pages), vec2(w / 2.0, 124.0), 18, DIM);
        }

        let (cols, cw, ch, gap) = (6usize, 226.0, 166.0, 8.0);
        let per_page = cols * 3;
        let pages = (CURSORS.len() + per_page - 1) / per_page;
        self.cust_page = self.cust_page.min(pages - 1);
        let x0 = w / 2.0 - (cols as f32 * cw + (cols - 1) as f32 * gap) / 2.0;
        let gw = cols as f32 * cw + (cols - 1) as f32 * gap;
        // page arrows beside the title
        if !shop_active && pages > 1 {
            let page = self.cust_page;
            if ui.button_ex(Rect::new(x0, 76.0, 110.0, 44.0), "<  Prev", page > 0, INK) || (is_key_pressed(KeyCode::Left) && page > 0) {
                self.cust_page -= 1;
            }
            if ui.button_ex(Rect::new(x0 + gw - 110.0, 76.0, 110.0, 44.0), "Next  >", page + 1 < pages, INK)
                || (is_key_pressed(KeyCode::Right) && page + 1 < pages)
            {
                self.cust_page += 1;
            }
        }
        let start = self.cust_page * per_page;
        let end = (start + per_page).min(CURSORS.len());
        for i in start..end {
            let slot = i - start;
            let r = Rect::new(x0 + (slot % cols) as f32 * (cw + gap), 130.0 + (slot / cols) as f32 * (ch + gap), cw, ch);
            let unlocked = cursor_unlocked(&self.saves, i);
            let sel = self.saves.cursor == i;
            let hover = unlocked && grid.hover(r);
            draw_rectangle(r.x, r.y, r.w, r.h, if hover { Color::new(0.17, 0.25, 0.19, 1.0) } else { Color::new(0.10, 0.15, 0.12, 1.0) });
            draw_rectangle_lines(r.x, r.y, r.w, r.h, if sel { 3.0 } else { 1.0 }, if sel { ACCENT } else { alpha(DIM, 0.5) });
            draw_cursor_icon(i, vec2(r.x + r.w / 2.0 - 4.0, r.y + 32.0), self.t, 1.6);
            if !unlocked {
                draw_rectangle(r.x + 1.0, r.y + 1.0, r.w - 2.0, 78.0, Color::new(0.05, 0.07, 0.06, 0.75));
                draw_lock(vec2(r.x + r.w / 2.0, r.y + 42.0));
            }
            let (name, req) = CURSORS[i];
            text_centered(name, vec2(r.x + r.w / 2.0, r.y + 94.0), 24, if unlocked { INK } else { DIM });
            let ach = ACHIEVEMENTS[i];
            if !ach.is_empty() {
                text_centered(&format!("\"{}\"", ach), vec2(r.x + r.w / 2.0, r.y + 114.0), 18, if unlocked { GOLD } else { INK });
            }
            let price = SHOP.iter().find(|(c, _)| *c == i).map(|(_, p)| *p);
            let (line1, line2, col) = match (cursor_progress(&self.saves, i), price) {
                (_, Some(_)) if unlocked => ("Bought in the Shop".to_string(), if sel { "Selected".to_string() } else { String::new() }, GOLD),
                (_, Some(p)) => (req.to_string(), format!("{} coins", p), GOLD),
                (Some((have, need)), _) if unlocked => (req.to_string(), format!("Unlocked! {}", progress_text(i, have, need)), GOLD),
                (Some((have, need)), _) => (req.to_string(), progress_text(i, have, need), DIM),
                (None, _) if i == MINI_SNAIL && !unlocked => ("???".to_string(), String::new(), DIM),
                (None, _) => (req.to_string(), if sel { "Selected".to_string() } else { String::new() }, DIM),
            };
            let y1 = if ach.is_empty() { 116.0 } else { 134.0 };
            text_centered(&line1, vec2(r.x + r.w / 2.0, r.y + y1), 16, DIM);
            text_centered(&line2, vec2(r.x + r.w / 2.0, r.y + y1 + 17.0), 16, col);
            if unlocked && grid.take_click(r) {
                self.saves.cursor = i;
                self.saves.write();
            }
        }
        ui.pressed |= grid.pressed;

        let s = &self.saves;
        text_centered(
            &format!(
                "Coins: {}    Snails splatted: {}    Menu splats: {}    Deaths: {}    Best survival: {}    Crowns: {}    Clown hats: {}",
                s.coins,
                s.total_kills,
                s.menu_splats,
                s.deaths,
                fmt_time(s.best_time),
                s.crowns,
                s.clown_hats
            ),
            vec2(w / 2.0, h - 116.0),
            22,
            DIM,
        );

        let esc = is_key_pressed(KeyCode::Escape);
        if !shop_active {
            let shop_r = Rect::new(w - 250.0, 30.0, 220.0, 58.0);
            if ui.button_ex(shop_r, "", true, GOLD) {
                self.open_shop();
            }
            draw_coin(vec2(shop_r.x + 30.0, shop_r.y + 29.0), 13.0);
            draw_text(&format!("Shop  ({})", self.saves.coins), shop_r.x + 52.0, shop_r.y + 37.0, 28.0, INK);
            if ui.button_ex(Rect::new(w / 2.0 - 150.0, h - 92.0, 300.0, 62.0), "Back", true, DIM) || esc {
                self.screen = Screen::Main;
            }
        } else {
            if esc {
                self.shop_open = false;
            }
            self.shop(ui, dt);
        }
    }

    fn open_shop(&mut self) {
        self.shop_open = true;
        self.snaly_clicks = 0;
        self.snaly_bounce = 10.0;
        if self.snaly_kicked && !self.saves.snaly_gift {
            self.saves.snaly_gift = true;
            self.saves.write();
            self.snaly_msg = "Oh you're back! I got a gift for you.".to_string();
            self.snaly_gift_t = 0.0;
        } else if self.snaly_kicked {
            self.snaly_msg = "Oh. You again. Hands where I can see them.".to_string();
        } else {
            self.snaly_msg = "Welcome to my shop! Spend those coins, friend.".to_string();
        }
        self.snaly_kicked = false;
    }

    /// The shop dropdown with Snaly the shopkeeper.
    fn shop(&mut self, ui: &mut Ui, dt: f32) {
        let (w, h) = (screen_width(), screen_height());
        let k = smooth(self.shop_anim);
        self.snaly_bounce += dt;
        self.snaly_gift_t += dt;
        draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.55 * k));

        let (pw, ph) = (1120.0, 680.0);
        let px = w / 2.0 - pw / 2.0;
        let py = -ph - 10.0 + (ph + 40.0) * k;
        // ropes it hangs from
        for x in [px + 60.0, px + pw - 60.0] {
            draw_line(x, 0.0, x, py + 6.0, 4.0, Color::new(0.55, 0.40, 0.22, 1.0));
        }
        let pr = Rect::new(px, py, pw, ph);
        panel(pr);
        draw_rectangle_lines(pr.x, pr.y, pr.w, pr.h, 3.0, GOLD);
        text_centered("Snaly's Shop", vec2(px + pw / 2.0, py + 52.0), 52, GOLD);
        draw_coin(vec2(px + pw - 170.0, py + 44.0), 16.0);
        draw_text(&format!("{} coins", self.saves.coins), px + pw - 146.0, py + 54.0, 30.0, GOLD);

        // ---- Snaly
        let mad = (self.snaly_clicks as f32 / 10.0).min(1.0);
        let b = self.snaly_bounce;
        let hop = (b * 14.0).sin().abs() * 34.0 * (-b * 3.0).exp();
        let shake = if b < 0.4 { (self.t * 70.0).sin() * 5.0 * mad } else { 0.0 };
        let pos = vec2(px + 170.0 + shake, py + 380.0 - hop);
        let col = mix(SNALY, Color::new(0.85, 0.08, 0.08, 1.0), mad * 0.8);
        draw_snail(pos, 0.0, col, self.t, 1.3, 3.0);
        if self.snaly_clicks > 0 {
            // angry vein mark on the shell
            let v = pos + vec2(-40.0, -52.0);
            for (a, bb) in [((-1.0, -1.0), (-4.0, -4.0)), ((1.0, -1.0), (4.0, -4.0)), ((-1.0, 1.0), (-4.0, 4.0)), ((1.0, 1.0), (4.0, 4.0))] {
                let s = 2.2 + mad;
                draw_line(v.x + a.0 * s, v.y + a.1 * s, v.x + bb.0 * s, v.y + bb.1 * s, 3.0, DANGER);
            }
            // angry brows over the eye stalks
            for side in [-1.0f32, 1.0] {
                let e = pos + vec2(96.0, side * 18.0);
                draw_line(e.x - 10.0, e.y - 14.0 - side * 4.0, e.x + 8.0, e.y - 10.0 + side * 4.0, 3.0, Color::new(0.2, 0.05, 0.05, 1.0));
            }
        }
        text_centered("Snaly", vec2(pos.x + 20.0, py + 470.0), 30, SNALY);
        text_centered("(the shopkeeper)", vec2(pos.x + 20.0, py + 494.0), 18, DIM);

        // click Snaly: he bounces and gets mad; 10 clicks and the shop goes back up
        let snaly_r = Rect::new(pos.x - 75.0, pos.y - 70.0, 200.0, 120.0);
        if ui.click && snaly_r.contains(ui.mouse) {
            ui.click = false;
            ui.pressed = true;
            self.snaly_clicks += 1;
            self.snaly_bounce = 0.0;
            self.snaly_msg = match self.snaly_clicks {
                1..=3 => "Stop it",
                4..=6 => "Please just stop.",
                7..=9 => "My last warning.",
                _ => "THAT'S IT. OUT!",
            }
            .to_string();
            if self.snaly_clicks >= 10 {
                self.shop_open = false;
                self.snaly_kicked = true;
            }
        }

        // ---- items
        let (iw, ih) = (330.0, 200.0);
        let pages = (SHOP.len() + SHOP_PER_PAGE - 1) / SHOP_PER_PAGE;
        self.shop_page = self.shop_page.min(pages - 1);
        let page = self.shop_page;
        // page arrows + dots under the items
        let nav_y = py + 100.0 + 2.0 * (ih + 20.0) - 6.0;
        let gx = px + 400.0;
        let gw = 2.0 * iw + 20.0;
        if ui.button_ex(Rect::new(gx, nav_y, 120.0, 48.0), "<  Prev", page > 0, INK) || (is_key_pressed(KeyCode::Left) && page > 0) {
            self.shop_page -= 1;
        }
        if ui.button_ex(Rect::new(gx + gw - 120.0, nav_y, 120.0, 48.0), "Next  >", page + 1 < pages, INK)
            || (is_key_pressed(KeyCode::Right) && page + 1 < pages)
        {
            self.shop_page += 1;
        }
        let dots_w = pages as f32 * 22.0;
        for k in 0..pages {
            let c = vec2(gx + gw / 2.0 - dots_w / 2.0 + 11.0 + k as f32 * 22.0, nav_y + 16.0);
            if k == page {
                draw_circle(c.x, c.y, 7.0, GOLD);
            } else {
                draw_circle_lines(c.x, c.y, 6.0, 2.0, DIM);
            }
        }
        text_centered(&format!("Page {} of {}", page + 1, pages), vec2(gx + gw / 2.0, nav_y + 42.0), 18, DIM);

        let start = page * SHOP_PER_PAGE;
        let end = (start + SHOP_PER_PAGE).min(SHOP.len());
        for (n, (c, price)) in SHOP[start..end].iter().enumerate() {
            let r = Rect::new(px + 400.0 + (n % 2) as f32 * (iw + 20.0), py + 100.0 + (n / 2) as f32 * (ih + 20.0), iw, ih);
            let owned = self.saves.owned.contains(c);
            draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.10, 0.15, 0.12, 1.0));
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, if owned { ACCENT } else { alpha(GOLD, 0.6) });
            draw_cursor_icon(*c, vec2(r.x + 70.0, r.y + 60.0), self.t, 2.4);
            draw_text(CURSORS[*c].0, r.x + 150.0, r.y + 60.0, 30.0, INK);
            if owned {
                draw_text("Owned", r.x + 150.0, r.y + 92.0, 24.0, ACCENT);
            } else {
                draw_coin(vec2(r.x + 162.0, r.y + 84.0), 11.0);
                draw_text(&format!("{}", price), r.x + 180.0, r.y + 93.0, 28.0, GOLD);
            }
            let br = Rect::new(r.x + 20.0, r.y + ih - 74.0, iw - 40.0, 56.0);
            if owned {
                let equipped = self.saves.cursor == *c;
                if ui.button_ex(br, if equipped { "Equipped" } else { "Equip" }, !equipped, ACCENT) {
                    self.saves.cursor = *c;
                    self.saves.write();
                }
            } else if ui.button_ex(br, "Buy", true, GOLD) {
                if self.saves.coins >= *price {
                    self.saves.coins -= price;
                    self.saves.owned.push(*c);
                    self.saves.write();
                    self.snaly_msg = "Pleasure doing business!".to_string();
                } else {
                    self.snaly_msg = format!("That's {} coins, friend. Go squash some snails.", price);
                }
                self.snaly_bounce = 0.2;
            }
        }

        // Close sits in the free space under Snaly, away from every item button
        if ui.button_ex(Rect::new(px + 60.0, py + ph - 80.0, 260.0, 56.0), "Close", true, DIM) {
            self.shop_open = false;
        }

        // drawn last so it sits on top of the item buttons
        let msg = self.snaly_msg.clone();
        speech_bubble(pos + vec2(30.0, -60.0), &msg, &msg);

        // gift: the Mini Snail cursor floats up above Snaly
        if self.snaly_gift_t < 4.0 {
            let a = (1.0 - (self.snaly_gift_t - 3.0).max(0.0)).clamp(0.0, 1.0);
            let gp = pos + vec2(30.0, -190.0 - self.snaly_gift_t * 8.0);
            draw_circle(gp.x, gp.y, 34.0, Color::new(1.0, 0.85, 0.35, 0.25 * a));
            draw_cursor_icon(MINI_SNAIL, gp + vec2(-14.0, -14.0), self.t, 2.4);
            text_centered("Mini Snail cursor!", gp + vec2(0.0, 52.0), 22, alpha(GOLD, a));
        }
    }

    fn main_menu(&mut self, ui: &mut Ui, dt: f32) {
        let (w, h) = (screen_width(), screen_height());
        let now = self.t;

        // wandering snails: crawl, leave slime, respawn once they leave the screen
        let m = &mut self.menu;
        for (s, _) in m.snails.iter_mut() {
            s.pos += s.dir() * s.speed * (0.7 + 0.3 * (now * 4.0 + s.phase).sin().abs()) * dt;
            s.trail_t += dt;
            if s.trail_t >= 0.1 {
                s.trail_t = 0.0;
                m.slime.push(SlimeDot { pos: s.pos - s.dir() * 16.0, born: now });
            }
        }
        for e in m.snails.iter_mut() {
            let p = e.0.pos;
            if p.x < -80.0 || p.y < -80.0 || p.x > w + 80.0 || p.y > h + 80.0 {
                *e = menu_snail();
            }
        }
        m.slime.retain(|d| now - d.born < TRAIL_LIFE);
        m.blood.retain(|(b, _)| now - b.born < BLOOD_LIFE);
        for (b, c) in &m.blood {
            b.draw(now, pal(*c));
        }
        for d in &m.slime {
            let a = 1.0 - (now - d.born) / TRAIL_LIFE;
            draw_circle(d.pos.x, d.pos.y, 4.0 + 3.0 * a, Color::new(0.9, 0.95, 0.9, 0.18 * a));
        }
        for (s, c) in &m.snails {
            draw_snail(s.pos, s.angle, pal(*c), now, s.phase, 1.0);
        }

        // crown stat: one per game where you survived an hour
        draw_reward_stat(vec2(20.0, 20.0), false, self.saves.crowns, 1.0);
        draw_reward_stat(vec2(20.0, 94.0), true, self.saves.clown_hats, 1.0);
        draw_coin_stat(vec2(20.0, 168.0), self.saves.coins);

        text_centered("SERIAL SNAIL", vec2(w / 2.0 + 4.0, h * 0.2 + 5.0), 110, Color::new(0.0, 0.0, 0.0, 0.5));
        text_centered("SERIAL SNAIL", vec2(w / 2.0, h * 0.2), 110, ACCENT);
        text_centered("they are slow. they are patient. they will find you.", vec2(w / 2.0, h * 0.2 + 60.0), 26, DIM);

        if ui.button(Rect::new(w / 2.0 - 150.0, h * 0.46, 300.0, 62.0), "Play") {
            self.screen = Screen::List;
        }
        if ui.button_ex(Rect::new(w / 2.0 - 150.0, h * 0.46 + 78.0, 300.0, 62.0), "Customize", true, GOLD) {
            self.screen = Screen::Customize;
        }
        if ui.button_ex(Rect::new(w / 2.0 - 150.0, h * 0.46 + 156.0, 300.0, 62.0), "Quit", true, DANGER) {
            self.quit = true;
        }
        text_centered(
            "If a snail touches your cursor, you die and that game is deleted forever.",
            vec2(w / 2.0, h - 40.0),
            22,
            DIM,
        );

        // click a snail (anywhere that isn't a button) to splat it; a new one crawls in
        text_centered(&format!("Message of the day: {}", self.motd), vec2(w / 2.0, h - 74.0), 24, GOLD);
        let m = &mut self.menu;
        let mut splatted = false;
        if ui.click {
            let mut best: Option<(usize, f32)> = None;
            for (i, (s, _)) in m.snails.iter().enumerate() {
                let d = s.dist_to(ui.mouse);
                if d < KILL_RADIUS && best.map_or(true, |(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            }
            if let Some((i, _)) = best {
                let (s, c) = std::mem::replace(&mut m.snails[i], menu_snail());
                m.blood.push((Blood::new(s.pos, now), c));
                splatted = true;
                ui.click = false;
            }
        }
        if splatted {
            self.sfx.splat();
            self.saves.menu_splats += 1;
            self.saves.write();
        }
    }

    fn game_list(&mut self, ui: &mut Ui) {
        let (w, h) = (screen_width(), screen_height());
        text_centered("Your Games", vec2(w / 2.0, 70.0), 64, INK);
        text_centered("Left-click a game to play it  -  right-click to rename or delete it", vec2(w / 2.0, 112.0), 24, DIM);

        let modal = self.list.popup.is_some() || self.list.renaming.is_some() || self.list.deleting.is_some();
        let mut row_ui = Ui { mouse: ui.mouse, click: ui.click && !modal, pressed: false };

        let top = 145.0;
        let bottom = h - 130.0;
        let row_h = 78.0;
        let max_scroll = (self.saves.games.len() as f32 * row_h - (bottom - top)).max(0.0);
        if !modal {
            self.list.scroll = (self.list.scroll - mouse_wheel().1 * 0.5).clamp(0.0, max_scroll);
        }

        if self.saves.games.is_empty() {
            text_centered("No games yet. Start a new one!", vec2(w / 2.0, h / 2.0 - 40.0), 30, DIM);
        }

        let mut clicked_row = None;
        let mut right_row = None;
        for (i, g) in self.saves.games.iter().enumerate() {
            let y = top + i as f32 * row_h - self.list.scroll;
            if y < top - 1.0 || y + row_h - 8.0 > bottom + 1.0 {
                continue;
            }
            let r = Rect::new(w / 2.0 - 420.0, y, 840.0, row_h - 10.0);
            let hover = !modal && row_ui.hover(r);
            draw_rectangle(r.x, r.y, r.w, r.h, if hover { Color::new(0.17, 0.25, 0.19, 1.0) } else { Color::new(0.10, 0.15, 0.12, 1.0) });
            draw_rectangle_lines(r.x, r.y, r.w, r.h, if hover { 2.0 } else { 1.0 }, if hover { ACCENT } else { alpha(DIM, 0.4) });
            draw_snail(vec2(r.x + 44.0, r.y + r.h / 2.0), 0.0, pal(g.color), if hover { self.t } else { 0.0 }, i as f32, 0.9);
            draw_text(&g.name, r.x + 96.0, r.y + 32.0, 32.0, INK);
            draw_text(
                &format!(
                    "Survived {}   -   {} snail{}   -   {} kill{}",
                    fmt_time(g.play_time),
                    g.snails.len(),
                    if g.snails.len() == 1 { "" } else { "s" },
                    g.kills,
                    if g.kills == 1 { "" } else { "s" }
                ),
                r.x + 96.0,
                r.y + 56.0,
                20.0,
                DIM,
            );
            let mut bx = r.x + r.w - 16.0;
            let mut badge = |s: &str, c: Color| {
                let m = measure_text(s, None, 20, 1.0);
                bx -= m.width + 18.0;
                draw_rectangle(bx, r.y + 22.0, m.width + 14.0, 26.0, alpha(c, 0.2));
                draw_rectangle_lines(bx, r.y + 22.0, m.width + 14.0, 26.0, 1.5, c);
                draw_text(s, bx + 7.0, r.y + 41.0, 20.0, c);
            };
            if g.cheats_used {
                badge("CHEATS ENABLED", CHEAT);
            }
            if g.crowned {
                badge("CROWNED", GOLD);
            }
            if g.clown {
                badge("CLOWN", CHEAT);
            }
            if g.killer_earned {
                badge("KILLER", DANGER);
            }
            if row_ui.take_click(r) {
                clicked_row = Some(g.id);
            }
            if !modal && is_mouse_button_pressed(MouseButton::Right) && r.contains(ui.mouse) {
                right_row = Some(g.id);
            }
        }
        // left-click: play straight away
        if let Some(id) = clicked_row {
            if let Some(i) = self.saves.find(id) {
                ui.pressed = true;
                let save = self.saves.games[i].clone();
                self.start(save, ui.mouse);
                return;
            }
        }
        // right-click: Rename / Delete menu
        if let Some(id) = right_row {
            self.list.popup = Some((id, ui.mouse));
            ui.pressed = true;
        }

        if !modal {
            if ui.button(Rect::new(w / 2.0 - 320.0, h - 100.0, 300.0, 62.0), "+ New Game") {
                self.new_name = format!("Game {}", self.saves.next_id + 1);
                self.new_color = gen_range(0, PALETTE.len() as i32) as usize;
                self.screen = Screen::NewGame;
            }
            if ui.button_ex(Rect::new(w / 2.0 + 20.0, h - 100.0, 300.0, 62.0), "Back", true, DIM) {
                self.screen = Screen::Main;
            }
        }

        // ---- right-click popup: Rename / Delete
        if let Some((id, at)) = self.list.popup {
            let Some(idx) = self.saves.find(id) else {
                self.list.popup = None;
                return;
            };
            let pr = Rect::new(at.x.min(w - 230.0), at.y.min(h - 150.0), 220.0, 138.0);
            panel(pr);
            if ui.button_ex(Rect::new(pr.x + 12.0, pr.y + 12.0, 196.0, 52.0), "Rename", true, GOLD) {
                self.list.popup = None;
                self.list.renaming = Some((id, self.saves.games[idx].name.clone()));
            }
            if ui.button_ex(Rect::new(pr.x + 12.0, pr.y + 74.0, 196.0, 52.0), "Delete", true, DANGER) {
                self.list.popup = None;
                self.list.deleting = Some(id);
            }
            let right_elsewhere = is_mouse_button_pressed(MouseButton::Right) && right_row.is_none();
            if ui.click || right_elsewhere || is_key_pressed(KeyCode::Escape) {
                self.list.popup = None; // clicked elsewhere
            }
        }

        // ---- rename dialog
        if let Some((id, mut buf)) = self.list.renaming.take() {
            draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.55));
            let pr = Rect::new(w / 2.0 - 260.0, h / 2.0 - 120.0, 520.0, 240.0);
            panel(pr);
            text_centered("Rename game", vec2(w / 2.0, pr.y + 40.0), 34, INK);
            edit_text(&mut buf, &self.typed);
            text_box(Rect::new(pr.x + 30.0, pr.y + 70.0, pr.w - 60.0, 58.0), &buf, self.t);
            let ok = ui.button(Rect::new(pr.x + 30.0, pr.y + 158.0, 210.0, 56.0), "Save") || is_key_pressed(KeyCode::Enter);
            let cancel = ui.button_ex(Rect::new(pr.x + 280.0, pr.y + 158.0, 210.0, 56.0), "Cancel", true, DIM)
                || is_key_pressed(KeyCode::Escape);
            if ok {
                if let Some(i) = self.saves.find(id) {
                    let name = buf.trim();
                    if !name.is_empty() {
                        self.saves.games[i].name = name.to_string();
                        self.saves.write();
                    }
                }
            } else if !cancel {
                self.list.renaming = Some((id, buf));
            }
        }

        // ---- delete confirm
        if let Some(id) = self.list.deleting {
            draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.55));
            let pr = Rect::new(w / 2.0 - 280.0, h / 2.0 - 110.0, 560.0, 220.0);
            panel(pr);
            let name = self.saves.find(id).map(|i| self.saves.games[i].name.clone()).unwrap_or_default();
            text_centered(&format!("Delete \"{}\"?", name), vec2(w / 2.0, pr.y + 50.0), 34, INK);
            text_centered("This can't be undone.", vec2(w / 2.0, pr.y + 90.0), 24, DIM);
            if ui.button_ex(Rect::new(pr.x + 30.0, pr.y + 140.0, 230.0, 56.0), "Delete", true, DANGER) {
                self.saves.games.retain(|g| g.id != id);
                self.saves.write();
                self.list.deleting = None;
            } else if ui.button_ex(Rect::new(pr.x + 300.0, pr.y + 140.0, 230.0, 56.0), "Cancel", true, DIM)
                || is_key_pressed(KeyCode::Escape)
            {
                self.list.deleting = None;
            }
        }
    }

    fn new_game(&mut self, ui: &mut Ui) {
        let (w, h) = (screen_width(), screen_height());
        text_centered("New Game", vec2(w / 2.0, 80.0), 64, INK);
        draw_text("Name", w / 2.0 - 208.0, 150.0, 26.0, DIM);
        edit_text(&mut self.new_name, &self.typed);
        text_box(Rect::new(w / 2.0 - 208.0, 162.0, 412.0, 58.0), &self.new_name, self.t);
        draw_text("Snail color", w / 2.0 - 208.0, 262.0, 26.0, DIM);
        if let Some(c) = ui.color_picker(w / 2.0 - 208.0, 276.0, self.new_color, self.t) {
            self.new_color = c;
        }
        let play = ui.button(Rect::new(w / 2.0 - 208.0, h - 140.0, 196.0, 64.0), "Play") || is_key_pressed(KeyCode::Enter);
        if ui.button_ex(Rect::new(w / 2.0 + 8.0, h - 140.0, 196.0, 64.0), "Back", true, DIM) || is_key_pressed(KeyCode::Escape) {
            self.screen = Screen::List;
            return;
        }
        if play {
            self.saves.next_id += 1;
            let id = self.saves.next_id;
            let name = match self.new_name.trim() {
                "" => format!("Game {}", id),
                n => n.to_string(),
            };
            let save = GameSave {
                crowned: false,
                clown: false,
                hour_rewards: 0,
                last_reward_clown: false,
                paid_kills: 0,
                killer_suspend: 0.0,
                id,
                name,
                color: self.new_color,
                cheats_used: false,
                immortal: false,
                killer_cheat: false,
                killer_earned: false,
                play_time: 0.0,
                spawn_timer: 0.0,
                kills: 0,
                snails: vec![],
            };
            self.saves.games.push(save.clone());
            self.saves.write();
            self.start(save, ui.mouse);
        }
    }

    fn playing(&mut self, ui: &mut Ui, dt: f32) {
        let (w, h) = (screen_width(), screen_height());
        let Some(g) = self.game.as_mut() else {
            self.screen = Screen::List;
            return;
        };

        // browser resume: wait until the cursor is back where it was
        if g.paused.is_none() {
            if let Some(target) = self.platform.rejoin_target() {
                g.draw(self.t, (self.saves.crowns, self.saves.clown_hats));
                draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.35));
                let r = 24.0 + 4.0 * (self.t * 6.0).sin();
                draw_circle(target.x, target.y, r, Color::new(GOLD.r, GOLD.g, GOLD.b, 0.25));
                draw_circle_lines(target.x, target.y, r, 4.0, GOLD);
                draw_circle(target.x, target.y, 5.0, GOLD);
                text_centered("Put your cursor back in the circle to continue", vec2(w / 2.0, h * 0.18), 34, GOLD);
                if ui.mouse.distance(target) < 22.0 {
                    self.platform.clear_rejoin();
                    g.last_cursor = ui.mouse;
                } else if is_key_pressed(KeyCode::Escape) {
                    self.platform.clear_rejoin();
                    g.paused = Some(PauseTab::Main);
                }
                ui.click = false;
                return;
            }
        }

        // the Esc press that pauses must not also count as "resume" in the menu below
        let mut paused_now = false;
        if g.paused.is_none() {
            let cursor = match self.platform.cursor(w, h) {
                CursorState::Inside(p) => Some(p),
                CursorState::Outside => None,
                CursorState::Unknown => Some(ui.mouse),
            };
            match cursor {
                None => {
                    // tabbed out / cursor left the window: pause, remember last spot
                    g.paused = Some(PauseTab::Main);
                    Self::commit(&mut self.saves, g);
                }
                Some(c)
                    if is_key_pressed(KeyCode::Escape)
                        || (ui.click && pause_button_rect().contains(c)) =>
                {
                    g.last_cursor = c;
                    g.paused = Some(PauseTab::Main);
                    paused_now = true;
                    Self::commit(&mut self.saves, g);
                    ui.click = false;
                    self.sfx.click();
                }
                Some(c) => {
                    g.last_cursor = c;
                    g.no_anticheat = self.saves.admin_no_anticheat;
                    let kills_before = g.save.kills;
                    let outcome = g.update(dt, c, ui.click);
                    if g.save.kills > kills_before {
                        self.saves.total_kills += g.save.kills - kills_before;
                        self.sfx.splat();
                    }
                    self.saves.best_time = self.saves.best_time.max(g.save.play_time);
                    if let Outcome::Crowned(clown) = outcome {
                        if clown {
                            self.saves.clown_hats += 1;
                        } else {
                            self.saves.crowns += 1;
                        }
                        // coins: one per kill since the last payout, none if cheats were used
                        let earned = if g.save.cheats_used { 0 } else { g.save.kills - g.save.paid_kills.min(g.save.kills) };
                        g.save.paid_kills = g.save.kills;
                        g.last_coins = earned;
                        self.saves.coins += earned;
                        // ask whether to keep going for more
                        g.paused = Some(PauseTab::Reward);
                        Self::commit(&mut self.saves, g);
                    }
                    if outcome == Outcome::Died {
                        // caught: the game is deleted
                        self.sfx.death();
                        self.saves.deaths += 1;
                        let earned = if g.save.cheats_used { 0 } else { g.save.kills - g.save.paid_kills.min(g.save.kills) };
                        self.saves.coins += earned;
                        let id = g.save.id;
                        self.dead = Some(DeadInfo {
                            name: g.save.name.clone(),
                            time: g.save.play_time,
                            kills: g.save.kills,
                            color: g.save.color,
                            anim: 0.0,
                            coins: earned,
                            cheated: g.save.cheats_used,
                        });
                        self.saves.games.retain(|s| s.id != id);
                        self.saves.write();
                        self.game = None;
                        self.screen = Screen::Dead;
                        return;
                    }
                    ui.click = false;
                    if g.autosave > 15.0 {
                        Self::commit(&mut self.saves, g);
                    }
                }
            }
        }

        g.draw(self.t, (self.saves.crowns, self.saves.clown_hats));

        let Some(tab) = g.paused else { return };
        draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.6));
        let esc = is_key_pressed(KeyCode::Escape) && !paused_now;

        match tab {
            PauseTab::Reward => {
                let clown = g.save.last_reward_clown;
                let pr = Rect::new(w / 2.0 - 280.0, h / 2.0 - 200.0, 560.0, 400.0);
                panel(pr);
                draw_hat(clown, vec2(w / 2.0, pr.y + 62.0), 70.0, 1.0);
                text_centered(
                    if clown { "You got a clown hat!" } else { "You've been crowned!" },
                    vec2(w / 2.0, pr.y + 130.0),
                    44,
                    if clown { CHEAT } else { GOLD },
                );
                text_centered(
                    &format!("Keep going: every extra hour earns another {}.", if clown { "clown hat" } else { "crown" }),
                    vec2(w / 2.0, pr.y + 172.0),
                    22,
                    DIM,
                );
                let next = fmt_time(((g.save.hour_rewards + 1) as f32) * CROWN_TIME);
                if g.save.cheats_used {
                    text_centered(
                        &format!("No coins: cheats were used.  Next one at {}", next),
                        vec2(w / 2.0, pr.y + 198.0),
                        22,
                        CHEAT,
                    );
                } else {
                    text_centered(
                        &format!("+{} coins for your kills.  Next one at {}", g.last_coins, next),
                        vec2(w / 2.0, pr.y + 198.0),
                        22,
                        GOLD,
                    );
                }
                if ui.button(Rect::new(pr.x + 60.0, pr.y + 236.0, 440.0, 62.0), "Keep going") {
                    self.platform.set_cursor(g.last_cursor, w, h);
                    g.paused = None;
                }
                if ui.button_ex(Rect::new(pr.x + 60.0, pr.y + 312.0, 440.0, 62.0), "Save & Quit to Games", true, DIM) {
                    Self::commit(&mut self.saves, g);
                    self.game = None;
                    self.screen = Screen::List;
                    return;
                }
            }
            PauseTab::Main => {
                let pr = Rect::new(w / 2.0 - 220.0, h / 2.0 - 250.0, 440.0, 500.0);
                panel(pr);
                text_centered("PAUSED", vec2(w / 2.0, pr.y + 56.0), 56, INK);
                text_centered(if cfg!(target_arch = "wasm32") {
                        "On resume, put your cursor back where it was"
                    } else {
                        "Your cursor goes back where it was on resume"
                    }, vec2(w / 2.0, pr.y + 96.0), 20, DIM);
                let bx = pr.x + 40.0;
                let resume = ui.button(Rect::new(bx, pr.y + 130.0, 360.0, 62.0), "Resume") || esc;
                if ui.button_ex(Rect::new(bx, pr.y + 210.0, 360.0, 62.0), "Settings", true, GOLD) {
                    g.paused = Some(PauseTab::Settings);
                }
                if ui.button_ex(Rect::new(bx, pr.y + 290.0, 360.0, 62.0), "Cheats", true, CHEAT) {
                    g.paused = Some(PauseTab::Cheats);
                }
                if ui.button_ex(Rect::new(bx, pr.y + 400.0, 360.0, 62.0), "Save & Quit to Games", true, DIM) {
                    Self::commit(&mut self.saves, g);
                    self.game = None;
                    self.screen = Screen::List;
                    return;
                }
                if resume {
                    self.platform.set_cursor(g.last_cursor, w, h);
                    g.paused = None;
                }
            }
            PauseTab::Settings => {
                let pr = Rect::new(w / 2.0 - 250.0, h / 2.0 - 260.0, 500.0, 520.0);
                panel(pr);
                text_centered("Snail Color", vec2(w / 2.0, pr.y + 50.0), 44, INK);
                if let Some(c) = ui.color_picker(pr.x + 44.0, pr.y + 90.0, g.save.color, self.t) {
                    g.save.color = c;
                    Self::commit(&mut self.saves, g);
                }
                if ui.button_ex(Rect::new(pr.x + 100.0, pr.y + pr.h - 84.0, 300.0, 60.0), "Back", true, DIM) || esc {
                    g.paused = Some(PauseTab::Main);
                }
            }
            PauseTab::Cheats => {
                let pr = Rect::new(w / 2.0 - 260.0, h / 2.0 - 230.0, 520.0, 460.0);
                panel(pr);
                text_centered("Cheats", vec2(w / 2.0, pr.y + 50.0), 44, INK);
                text_centered("A cheat marks this game CHEATS ENABLED", vec2(w / 2.0, pr.y + 88.0), 20, CHEAT);
                text_centered("forever, and it earns no coins.", vec2(w / 2.0, pr.y + 112.0), 20, CHEAT);
                let bx = pr.x + 40.0;
                let im = format!("Immortality: {}", if g.save.immortal { "ON" } else { "OFF" });
                if ui.button_ex(Rect::new(bx, pr.y + 150.0, 440.0, 62.0), &im, true, if g.save.immortal { GOLD } else { DIM }) {
                    g.save.immortal = !g.save.immortal;
                    if g.save.immortal && !self.saves.admin_no_cheat {
                        g.save.cheats_used = true;
                    }
                    Self::commit(&mut self.saves, g);
                }
                if g.save.killer_earned {
                    ui.button_ex(Rect::new(bx, pr.y + 230.0, 440.0, 62.0), "Killer Mode: EARNED", false, DANGER);
                } else {
                    let km = format!("Killer Mode: {}", if g.save.killer_cheat { "ON" } else { "OFF" });
                    if ui.button_ex(Rect::new(bx, pr.y + 230.0, 440.0, 62.0), &km, true, if g.save.killer_cheat { DANGER } else { DIM }) {
                        g.save.killer_cheat = !g.save.killer_cheat;
                        if g.save.killer_cheat && !self.saves.admin_no_cheat {
                            g.save.cheats_used = true;
                        }
                        Self::commit(&mut self.saves, g);
                    }
                }
                text_centered("Killer mode: click snails to squash them, 0.5s grace on touch.", vec2(w / 2.0, pr.y + 320.0), 20, DIM);
                text_centered("Survive 10 minutes without cheats to earn it.", vec2(w / 2.0, pr.y + 344.0), 20, DIM);
                if ui.button_ex(Rect::new(pr.x + 110.0, pr.y + pr.h - 84.0, 300.0, 60.0), "Back", true, DIM) || esc {
                    g.paused = Some(PauseTab::Main);
                }
            }
        }
    }

    fn dead_screen(&mut self, ui: &mut Ui, dt: f32) {
        let (w, h) = (screen_width(), screen_height());
        let Some(d) = self.dead.as_mut() else {
            self.screen = Screen::List;
            return;
        };
        d.anim += dt;
        draw_rectangle(0.0, 0.0, w, h, Color::new(0.35, 0.0, 0.02, 0.75));
        draw_snail(vec2(w / 2.0, h * 0.2), (self.t * 0.6).sin() * 0.3 - PI / 2.0 + PI, pal(d.color), self.t, 0.0, 2.2);
        text_centered("A SNAIL GOT YOU", vec2(w / 2.0, h * 0.36), 90, DANGER);
        text_centered(
            &format!("You survived {}  -  {} snail{} squashed", fmt_time(d.time), d.kills, if d.kills == 1 { "" } else { "s" }),
            vec2(w / 2.0, h * 0.36 + 56.0),
            28,
            INK,
        );
        if d.cheated {
            text_centered("No coins - cheats were used", vec2(w / 2.0, h * 0.36 + 96.0), 30, CHEAT);
        } else {
            let coin_line = format!("+{} coin{}", d.coins, if d.coins == 1 { "" } else { "s" });
            let m = measure_text(&coin_line, None, 34, 1.0);
            draw_coin(vec2(w / 2.0 - m.width / 2.0 - 22.0, h * 0.36 + 94.0), 14.0);
            text_centered(&coin_line, vec2(w / 2.0 + 8.0, h * 0.36 + 96.0), 34, GOLD);
        }

        let p = (d.anim / 2.5).min(1.0);
        let bar = Rect::new(w / 2.0 - 300.0, h * 0.56, 600.0, 28.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, Color::new(0.0, 0.0, 0.0, 0.5));
        draw_rectangle(bar.x, bar.y, bar.w * p, bar.h, DANGER);
        draw_rectangle_lines(bar.x, bar.y, bar.w, bar.h, 2.0, INK);
        if p < 1.0 {
            text_centered(&format!("Deleting \"{}\"... {}%", d.name, (p * 100.0) as i32), vec2(w / 2.0, bar.y - 24.0), 26, INK);
        } else {
            text_centered(&format!("\"{}\" has been deleted. It is gone forever.", d.name), vec2(w / 2.0, bar.y - 24.0), 26, INK);
            if ui.button_ex(Rect::new(w / 2.0 - 150.0, h * 0.68, 300.0, 64.0), "Continue", true, DANGER) {
                self.dead = None;
                self.screen = Screen::List;
            }
        }
    }
}

fn conf() -> Conf {
    Conf {
        window_title: "Serial Snail".to_owned(),
        window_width: 1280,
        window_height: 800,
        window_resizable: false,
        fullscreen: true,
        icon: Some(macroquad::miniquad::conf::Icon {
            small: *include_bytes!("../packaging/icon16.rgba"),
            medium: *include_bytes!("../packaging/icon32.rgba"),
            big: *include_bytes!("../packaging/icon64.rgba"),
        }),
        ..Default::default()
    }
}

#[macroquad::main(conf)]
async fn main() {
    prevent_quit();
    // miniquad's clock works on the desktop and in the browser (std's doesn't on the web)
    let seed = (macroquad::miniquad::date::now() * 1_000_000.0) as u64;
    macroquad::rand::srand(seed);
    let sfx = Sfx::load().await;
    let mut app = App::new(sfx);
    loop {
        app.frame();
        if is_quit_requested() || app.quit {
            app.save_current();
            // in the browser "Quit" goes back to the website
            #[cfg(target_arch = "wasm32")]
            {
                app.quit = false;
                unsafe { ss_quit() };
            }
            #[cfg(not(target_arch = "wasm32"))]
            break;
        }
        next_frame().await;
    }
}
