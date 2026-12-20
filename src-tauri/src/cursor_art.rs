use std::collections::HashMap;
use std::sync::LazyLock;

use resvg::{tiny_skia, usvg};
use serde::Deserialize;

#[derive(Deserialize)]
struct Artwork {
    sets: HashMap<&'static str, Theme>,
    hand: &'static str,
    fingers: &'static str,
    ibeam: &'static str,
}

#[derive(Deserialize)]
pub struct Theme {
    pub label: &'static str,
    fill: &'static str,
    edge: &'static str,
    accent: &'static str,
    arrow: &'static str,
    facet: &'static str,
}

static ART: LazyLock<Artwork> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../frontend/src/app/cursor-art.json"))
        .expect("invalid bundled cursor artwork")
});

pub fn theme(id: &str) -> Option<&'static Theme> {
    ART.sets.get(id)
}

const SHADOW: &str = r#"<defs><filter id="shadow" filterUnits="userSpaceOnUse" x="0" y="0" width="32" height="32" color-interpolation-filters="sRGB">
    <feDropShadow dx="0.65" dy="1.6" stdDeviation="1.05" flood-opacity="0.68"/>
</filter></defs>"#;

/// Loop length for Wait and AppStarting. Twelve frames stay readable at 32 px.
pub const BUSY_FRAMES: u32 = 12;
/// Display time of each busy frame, in 1/60 s jiffies. Five jiffies is 12 fps.
pub const BUSY_JIFFIES: u32 = 5;

pub fn animated_role(role: &str) -> bool {
    matches!(role, "Wait" | "AppStarting")
}

impl Theme {
    fn arrow(&self) -> String {
        let mut shape = format!(r#"<path d="{}"/>"#, self.arrow);
        if !self.facet.is_empty() {
            shape.push_str(&format!(r#"<path d="{}" stroke="none" fill="{}"/>"#, self.facet, self.accent));
        }
        shape
    }

    // Hotspots are in the same 32-unit coordinate system as the artwork.
    fn shape_at(&self, role: &str, frame: u32, frames: u32) -> (String, (f32, f32)) {
        let (fill, edge) = (self.fill, self.edge);
        let center = (16., 16.);
        let tip = (2.5, 2.5);
        let path = |d: &str| format!(r#"<path d="{d}"/>"#);
        match role {
            "Arrow" => (self.arrow(), tip),
            "IBeam" => (path(ART.ibeam), center),
            "Hand" => {
                let (palm, ink) = if self.label == "Mac" { (edge, fill) } else { (fill, edge) };
                (format!(r#"<path d="{}" fill="{palm}" stroke="{ink}"/>
                    <path d="{}" fill="none" stroke="{ink}" stroke-width="1.15"/>"#,
                    ART.hand, ART.fingers), (13., 3.))
            }
            "Wait" => (self.spinner(frame, frames), center),
            "AppStarting" => (format!(r#"{}<g transform="translate(16 -0.5) scale(.5)">{}</g>"#, self.arrow(), self.spinner(frame, frames)), tip),
            "Help" => (format!(r#"{}<circle cx="23" cy="9" r="6.5"/>
                <path d="M20.9 7.2C21 4.3 25.4 4.5 25.2 7.3C25.1 8.9 23 8.8 23 10.4M23 12.8v.1" stroke="{edge}" stroke-width="1.7" fill="none"/>"#,
                self.arrow()), tip),
            "Crosshair" => (path("M15 4h2v9h-2zM15 19h2v9h-2zM4 15h9v2H4zM19 15h9v2h-9zM15 15h2v2h-2z"), center),
            "UpArrow" => (path("M16 3L25 14H18.5V26H13.5V14H7Z"), (16., 3.)),
            "SizeAll" => (path("M16 4L21 10H17.5V14.5H22V11L28 16L22 21V17.5H17.5V22H21L16 28L11 22H14.5V17.5H10V21L4 16L10 11V14.5H14.5V10H11Z"), center),
            "SizeWE" | "SizeNS" | "SizeNWSE" | "SizeNESW" => {
                let angle = match role { "SizeNS" => 90, "SizeNWSE" => 45, "SizeNESW" => -45, _ => 0 };
                (format!(r#"<path transform="rotate({angle} 16 16)" d="M4 16L10 10V14.5H22V10L28 16L22 22V17.5H10V22Z"/>"#), center)
            }
            "No" => (format!(r#"<g fill="none"><path d="M6.5 16a9.5 9.5 0 1 0 19 0a9.5 9.5 0 1 0-19 0M9.3 9.3l13.4 13.4" stroke-width="5.6"/>
                <path d="M6.5 16a9.5 9.5 0 1 0 19 0a9.5 9.5 0 1 0-19 0M9.3 9.3l13.4 13.4" stroke="{fill}" stroke-width="3.2"/></g>"#), center),
            _ => unreachable!("unknown cursor role: {role}"),
        }
    }

    /// Orbiting motes around a pulsing core. Colors stay on the office-set fill, edge and accent;
    /// the motion language follows the stippled halo, limb drift and lofted sparks used on the
    /// northeasternsoftware signal field, scaled down to a 32-unit cursor.
    fn spinner(&self, frame: u32, frames: u32) -> String {
        let frames = frames.max(1);
        let turn = frame as f32 / frames as f32 * std::f32::consts::TAU;
        let pulse = 0.82 + 0.14 * (turn * 2.0).sin();
        let (fill, edge, accent) = (self.fill, self.edge, self.accent);
        let mut out = String::new();
        out.push_str(&format!(
            r#"<circle cx="16" cy="16" r="12.1" fill="{accent}" fill-opacity="{:.2}" stroke="none"/>"#,
            0.10 + 0.07 * pulse
        ));
        out.push_str(&format!(
            r#"<circle cx="16" cy="16" r="10.4" fill="{fill}" fill-opacity="{:.2}" stroke="none"/>"#,
            0.08 + 0.05 * pulse
        ));
        for i in 0..10 {
            let seed = i as f32 * 2.399963;
            let angle = seed + turn * 0.38;
            let radius = 5.2 + (i % 3) as f32 * 1.65;
            let twinkle = 0.22 + 0.58 * (0.5 + 0.5 * (turn * 3.0 + seed).sin());
            let mote = 0.52 + 0.20 * ((i * 5) % 4) as f32 / 3.0;
            out.push_str(&format!(
                r#"<circle cx="{:.2}" cy="{:.2}" r="{mote:.2}" fill="{fill}" fill-opacity="{twinkle:.2}" stroke="none"/>"#,
                16.0 + radius * angle.cos(),
                16.0 + radius * angle.sin()
            ));
        }
        for i in 0..8 {
            let angle = turn + i as f32 * std::f32::consts::TAU / 8.0;
            let radius = 9.15 + 0.55 * (angle * 2.0 + i as f32).sin();
            let x = 16.0 + radius * angle.cos();
            let y = 16.0 + radius * angle.sin();
            let lead = i == 0;
            let mote = if lead { 1.78 } else { 1.12 + 0.16 * (i % 3) as f32 };
            let color = match i % 3 { 0 => accent, 1 => fill, _ => edge };
            let opacity = if lead { 1.0 } else { 0.52 + 0.42 * (0.5 + 0.5 * angle.cos()) };
            out.push_str(&format!(
                r#"<circle cx="{x:.2}" cy="{y:.2}" r="{mote:.2}" fill="{color}" fill-opacity="{opacity:.2}" stroke="{edge}" stroke-width="0.32" stroke-opacity="0.5"/>"#
            ));
            if lead {
                for trail in 1..=3 {
                    let trail_angle = angle - trail as f32 * 0.30;
                    let trail_radius = radius - 0.12 * trail as f32;
                    out.push_str(&format!(
                        r#"<circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="{accent}" fill-opacity="{:.2}" stroke="none"/>"#,
                        16.0 + trail_radius * trail_angle.cos(),
                        16.0 + trail_radius * trail_angle.sin(),
                        0.78 - 0.14 * trail as f32,
                        0.62 / trail as f32
                    ));
                }
            }
        }
        for (offset, color) in [(2.35, accent), (2.35 + std::f32::consts::PI, fill)] {
            let angle = turn * 0.72 + offset;
            let halo = 0.70 + 0.16 * (turn * 1.4 + offset).sin();
            out.push_str(&format!(
                r#"<circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="{color}" fill-opacity="{halo:.2}" stroke="none"/>"#,
                16.0 + 11.15 * angle.cos(),
                16.0 + 11.15 * angle.sin(),
                0.78 + 0.18 * pulse
            ));
        }
        out.push_str(&format!(
            r#"<circle cx="16" cy="16" r="{:.2}" fill="{fill}" stroke="{edge}" stroke-width="1.15"/>
               <circle cx="16" cy="16" r="1.32" fill="{accent}" fill-opacity="{:.2}" stroke="none"/>"#,
            3.05 + 0.28 * pulse,
            0.78 + 0.22 * pulse
        ));
        out
    }

    pub fn render(&self, role: &str, size: u32, shadow: bool) -> Result<(Vec<u32>, u16, u16), String> {
        self.render_frame(role, size, shadow, 0, 1)
    }

    pub fn render_frames(&self, role: &str, size: u32, shadow: bool) -> Result<Vec<(Vec<u32>, u16, u16)>, String> {
        let frames = if animated_role(role) { BUSY_FRAMES } else { 1 };
        (0..frames).map(|frame| self.render_frame(role, size, shadow, frame, frames)).collect()
    }

    fn render_frame(&self, role: &str, size: u32, shadow: bool, frame: u32, frames: u32) -> Result<(Vec<u32>, u16, u16), String> {
        const SCALE: usize = 3;
        let (shape, (x, y)) = self.shape_at(role, frame, frames);
        let side = size * SCALE as u32;
        let defs = if shadow { SHADOW } else { "" };
        let filter = if shadow { "url(#shadow)" } else { "none" };
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 32 32">{defs}
            <g filter="{filter}" fill="{}" stroke="{}" stroke-width="2.4" paint-order="stroke fill" stroke-linejoin="round" stroke-linecap="round">{shape}</g></svg>"#,
            self.fill, self.edge);
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
        let mut image = tiny_skia::Pixmap::new(side, side).unwrap();
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut image.as_mut());

        // Average premultiplied samples first, then convert to straight-alpha BGRA for the CUR bitmap.
        let mut pixels = Vec::with_capacity((size * size) as usize);
        for rows in image.pixels().chunks_exact(side as usize * SCALE) {
            for x in (0..side as usize).step_by(SCALE) {
                let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
                for row in rows.chunks_exact(side as usize) {
                    for p in &row[x..x + SCALE] {
                        r += p.red() as u32;
                        g += p.green() as u32;
                        b += p.blue() as u32;
                        a += p.alpha() as u32;
                    }
                }
                let count = (SCALE * SCALE) as u32;
                let alpha = (a + count / 2) / count;
                let channel = |c: u32| (c * 255 + a / 2) / a;
                pixels.push(if alpha == 0 { 0 } else { alpha << 24 | channel(r) << 16 | channel(g) << 8 | channel(b) });
            }
        }
        let hot = |v: f32| (v * size as f32 / 32.) as u16;
        Ok((pixels, hot(x), hot(y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_frames_move_particles_while_static_roles_stay_single() {
        let mac = theme("mac").unwrap();
        let wait = mac.render_frames("Wait", 32, false).unwrap();
        assert_eq!(wait.len(), BUSY_FRAMES as usize);
        assert!(wait.windows(2).any(|pair| pair[0].0 != pair[1].0));
        assert_eq!(wait[0].1, 16);
        assert_eq!(wait[0].2, 16);
        let arrow = mac.render_frames("Arrow", 32, false).unwrap();
        assert_eq!(arrow.len(), 1);
        let start = mac.render_frames("AppStarting", 48, true).unwrap();
        assert_eq!(start.len(), BUSY_FRAMES as usize);
        assert!(start.windows(2).any(|pair| pair[0].0 != pair[1].0));
    }
}
