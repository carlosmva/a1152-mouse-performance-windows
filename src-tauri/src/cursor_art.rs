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

impl Theme {
    fn arrow(&self) -> String {
        let mut shape = format!(r#"<path d="{}"/>"#, self.arrow);
        if !self.facet.is_empty() {
            shape.push_str(&format!(r#"<path d="{}" stroke="none" fill="{}"/>"#, self.facet, self.accent));
        }
        shape
    }

    // Hotspots are in the same 32-unit coordinate system as the artwork.
    fn shape(&self, role: &str) -> (String, (f32, f32)) {
        let (fill, edge, accent) = (self.fill, self.edge, self.accent);
        let center = (16., 16.);
        let tip = (2.5, 2.5);
        let path = |d: &str| format!(r#"<path d="{d}"/>"#);
        let spinner = || format!(r#"<circle cx="16" cy="16" r="9" stroke-width="6" fill="none"/>
            <circle cx="16" cy="16" r="9" stroke="{fill}" stroke-width="3.5" fill="none"/>
            <path d="M16 7a9 9 0 0 1 9 9" stroke="{accent}" stroke-width="3.5" fill="none"/>"#);
        match role {
            "Arrow" => (self.arrow(), tip),
            "IBeam" => (path(ART.ibeam), center),
            "Hand" => {
                let (palm, ink) = if self.label == "Mac" { (edge, fill) } else { (fill, edge) };
                (format!(r#"<path d="{}" fill="{palm}" stroke="{ink}"/>
                    <path d="{}" fill="none" stroke="{ink}" stroke-width="1.15"/>"#,
                    ART.hand, ART.fingers), (13., 3.))
            }
            "Wait" => (spinner(), center),
            "AppStarting" => (format!(r#"{}<g transform="translate(16 -0.5) scale(.5)">{}</g>"#, self.arrow(), spinner()), tip),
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

    pub fn render(&self, role: &str, size: u32, shadow: bool) -> Result<(Vec<u32>, u16, u16), String> {
        const SCALE: usize = 3;
        let (shape, (x, y)) = self.shape(role);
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
