use serde::{Deserialize, Serialize};

pub const MAX_CURSOR_SIZE: u32 = 3;

pub fn cursor_pixels(size: u32) -> u32 {
    32 + (size.clamp(1, MAX_CURSOR_SIZE) - 1) * 16
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub accent: String,
    pub frame: String,
    pub brightness: u8,
    pub start_with_windows: bool,
    pub active_profile_id: String,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub blurb: String,
    pub right: RightClick,
    pub speed: Speed,
    pub cursor: CursorSettings,
    pub sensor: Sensor,
    pub productivity: Productivity,
    pub calibration: Calibration,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RightClick {
    pub enabled: bool,
    pub hold_modifier: String,
    pub hold_threshold_ms: u32,
    pub click_passthrough: bool,
    pub double_tap_ms: u32,
    pub double_tap_action: String,
    pub drag_slop_px: i32,
    pub scroll_action: String,
    pub chord_action: String,
    pub debounce_ms: u32,
    pub click_modifier: String,
    pub scroll_modifier: String,
    pub scroll_vertical: String,
    pub scroll_horizontal: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Speed {
    pub pointer_speed: u32,
    pub curve: String,
    pub scroll_lines: u32,
    pub scroll_page: bool,
    pub natural_scroll: bool,
    pub dpi: u32,
    pub polling_hz: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CursorSettings {
    pub size: u32,
    pub trails: u32,
    pub shadow: bool,
    pub snap_to_default: bool,
    pub hide_while_typing: bool,
    pub scheme: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sensor {
    pub lift_off: String,
    pub angle_deg: i32,
    pub angle_snap: bool,
    pub surface: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Productivity {
    pub double_click_ms: u32,
    pub drag_px: u32,
    pub middle_action: String,
    pub squeeze_action: String,
    /// Minimum side-squeeze hold before a mapped action fires. 0 ignores duration.
    pub squeeze_hold_ms: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Calibration {
    pub suggested_hold_ms: Option<u32>,
    pub suggested_double_ms: Option<u32>,
    pub suggested_squeeze_ms: Option<u32>,
    pub estimated_cpi: Option<u32>,
    pub line_score: Option<u32>,
    pub circle_score: Option<u32>,
    pub updated: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: "amber".into(),
            frame: "black".into(),
            brightness: 100,
            start_with_windows: false,
            active_profile_id: "code".into(),
            profiles: default_profiles(),
        }
    }
}

impl Default for RightClick {
    fn default() -> Self {
        Self {
            enabled: false,
            hold_modifier: "ctrl".into(),
            hold_threshold_ms: 180,
            click_passthrough: true,
            double_tap_ms: 240,
            double_tap_action: "none".into(),
            drag_slop_px: 8,
            scroll_action: "tabs".into(),
            chord_action: "none".into(),
            debounce_ms: 0,
            click_modifier: "none".into(),
            scroll_modifier: "none".into(),
            scroll_vertical: "none".into(),
            scroll_horizontal: "none".into(),
        }
    }
}

impl Default for Speed {
    fn default() -> Self {
        Self {
            pointer_speed: 10,
            curve: "standard".into(),
            scroll_lines: 3,
            scroll_page: false,
            natural_scroll: false,
            dpi: 1600,
            polling_hz: 1000,
        }
    }
}

impl Default for CursorSettings {
    fn default() -> Self {
        Self {
            size: 2,
            trails: 0,
            shadow: false,
            snap_to_default: false,
            hide_while_typing: true,
            scheme: "phosphor".into(),
        }
    }
}

impl Default for Sensor {
    fn default() -> Self {
        Self {
            lift_off: "medium".into(),
            angle_deg: 0,
            angle_snap: false,
            surface: "cloth".into(),
        }
    }
}

impl Default for Productivity {
    fn default() -> Self {
        Self {
            double_click_ms: 500,
            drag_px: 4,
            middle_action: "system".into(),
            squeeze_action: "system".into(),
            squeeze_hold_ms: 0,
        }
    }
}

impl Default for Profile {
    fn default() -> Self {
        default_profiles().remove(0)
    }
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            suggested_hold_ms: None,
            suggested_double_ms: None,
            suggested_squeeze_ms: None,
            estimated_cpi: None,
            line_score: None,
            circle_score: None,
            updated: None,
        }
    }
}

fn default_profiles() -> Vec<Profile> {
    vec![
        Profile {
            id: "code".into(),
            name: "Code".into(),
            blurb: "Alt + left click for a right click. Ctrl + wheel switches tabs or windows.".into(),
            right: RightClick {
                hold_modifier: "ctrl".into(),
                scroll_action: "tabs".into(),
                click_modifier: "alt".into(),
                scroll_modifier: "ctrl".into(),
                scroll_vertical: "tabs".into(),
                scroll_horizontal: "history".into(),
                ..RightClick::default()
            },
            speed: Speed {
                pointer_speed: 10,
                dpi: 1600,
                ..Speed::default()
            },
            cursor: CursorSettings::default(),
            sensor: Sensor::default(),
            productivity: Productivity::default(),
            calibration: Calibration::default(),
        },
        Profile {
            id: "write".into(),
            name: "Write".into(),
            blurb: "Hold Shift and left click for a right click. Middle click pastes.".into(),
            right: RightClick {
                hold_modifier: "shift".into(),
                hold_threshold_ms: 200,
                scroll_action: "none".into(),
                click_modifier: "shift".into(),
                ..RightClick::default()
            },
            speed: Speed {
                pointer_speed: 8,
                curve: "flat".into(),
                dpi: 1200,
                ..Speed::default()
            },
            cursor: CursorSettings {
                scheme: "system".into(),
                ..CursorSettings::default()
            },
            sensor: Sensor::default(),
            productivity: Productivity {
                middle_action: "paste".into(),
                ..Productivity::default()
            },
            calibration: Calibration::default(),
        },
        Profile {
            id: "design".into(),
            name: "Design".into(),
            blurb: "Hold Ctrl and left click for a right click. Hold Alt and the wheel zooms.".into(),
            right: RightClick {
                hold_modifier: "alt".into(),
                hold_threshold_ms: 160,
                scroll_action: "zoom".into(),
                chord_action: "undo".into(),
                click_modifier: "ctrl".into(),
                scroll_modifier: "alt".into(),
                scroll_vertical: "zoom".into(),
                scroll_horizontal: "history".into(),
                ..RightClick::default()
            },
            speed: Speed {
                pointer_speed: 14,
                curve: "flat".into(),
                dpi: 3200,
                polling_hz: 1000,
                ..Speed::default()
            },
            cursor: CursorSettings {
                size: 1,
                scheme: "precision".into(),
                hide_while_typing: false,
                ..CursorSettings::default()
            },
            sensor: Sensor {
                lift_off: "low".into(),
                angle_snap: true,
                surface: "hard".into(),
                ..Sensor::default()
            },
            productivity: Productivity::default(),
            calibration: Calibration::default(),
        },
    ]
}

pub fn active(settings: &Settings) -> Profile {
    settings
        .profiles
        .iter()
        .find(|profile| profile.id == settings.active_profile_id)
        .cloned()
        .unwrap_or_else(|| settings.profiles.first().cloned().unwrap_or_else(|| default_profiles().remove(0)))
}

/// Completed-gesture label used by the tuner and tests.
pub fn classify(duration_ms: u32, distance_px: i32, threshold_ms: u32, slop_px: i32) -> &'static str {
    if distance_px > slop_px && duration_ms < threshold_ms {
        "drag"
    } else if duration_ms >= threshold_ms {
        "hold"
    } else {
        "click"
    }
}

fn one_of<'a>(value: &str, allowed: &[&'a str], fallback: &'a str) -> String {
    if allowed.contains(&value) { value.to_string() } else { fallback.to_string() }
}

pub fn sanitize(mut settings: Settings) -> Settings {
    if settings.profiles.is_empty() {
        settings.profiles = default_profiles();
    }
    if settings.profiles.len() > 8 {
        settings.profiles.truncate(8);
    }
    let mut seen = Vec::new();
    for profile in &mut settings.profiles {
        profile.id = slug(&profile.id);
        if profile.id.is_empty() || seen.contains(&profile.id) {
            profile.id = format!("p{}", seen.len());
        }
        seen.push(profile.id.clone());
        profile.name = profile.name.trim().chars().take(32).collect();
        if profile.name.is_empty() {
            profile.name = "Profile".into();
        }
        profile.blurb = profile.blurb.chars().take(140).collect();
        let right = &mut profile.right;
        right.hold_modifier = one_of(&right.hold_modifier, &["shift", "ctrl", "alt", "win", "ctrlShift", "altShift", "ctrlAlt"], "ctrl");
        right.hold_threshold_ms = right.hold_threshold_ms.clamp(80, 800);
        right.double_tap_ms = right.double_tap_ms.clamp(120, 500);
        right.double_tap_action = one_of(&right.double_tap_action, &["none", "copy", "paste", "undo", "redo", "newTab", "closeTab", "taskView"], "none");
        right.drag_slop_px = right.drag_slop_px.clamp(2, 48);
        right.scroll_action = one_of(&right.scroll_action, &["none", "tabs", "volume", "zoom", "history"], "none");
        let keys = ["none", "shift", "ctrl", "alt", "win", "ctrlShift", "altShift", "ctrlAlt"];
        right.click_modifier = one_of(&right.click_modifier, &keys, "none");
        right.scroll_modifier = one_of(&right.scroll_modifier, &keys, "none");
        right.scroll_vertical = one_of(&right.scroll_vertical, &["none", "tabs", "volume", "zoom", "history"], "none");
        right.scroll_horizontal = one_of(&right.scroll_horizontal, &["none", "tabs", "volume", "zoom", "history"], "none");
        right.enabled = false;
        right.chord_action = one_of(&right.chord_action, &["none", "copy", "paste", "undo", "redo", "newTab", "closeTab", "taskView"], "none");
        right.debounce_ms = right.debounce_ms.clamp(0, 40);
        let speed = &mut profile.speed;
        speed.pointer_speed = speed.pointer_speed.clamp(1, 20);
        speed.curve = one_of(&speed.curve, &["flat", "standard", "snappy"], "standard");
        speed.scroll_lines = speed.scroll_lines.clamp(1, 100);
        speed.dpi = match speed.dpi {
            400 | 800 | 1200 | 1600 | 2400 | 3200 | 6400 => speed.dpi,
            _ => 1600,
        };
        speed.polling_hz = match speed.polling_hz {
            125 | 250 | 500 | 1000 | 2000 | 4000 | 8000 => speed.polling_hz,
            _ => 1000,
        };
        let cursor = &mut profile.cursor;
        cursor.size = cursor.size.clamp(1, MAX_CURSOR_SIZE);
        cursor.trails = cursor.trails.clamp(0, 7);
        // Windows treats 0 and 1 as off. 2 is the shortest trail that actually draws.
        if cursor.trails == 1 {
            cursor.trails = 2;
        }
        if !matches!(cursor.scheme.as_str(), "system" | "precision" | "large" | "phosphor")
            && crate::cursor_art::theme(&cursor.scheme).is_none()
        {
            cursor.scheme = "phosphor".into();
        }
        let sensor = &mut profile.sensor;
        sensor.lift_off = one_of(&sensor.lift_off, &["low", "medium", "high"], "medium");
        sensor.angle_deg = sensor.angle_deg.clamp(-30, 30);
        sensor.surface = one_of(&sensor.surface, &["cloth", "hard", "glass", "hybrid", "wood"], "cloth");
        let productivity = &mut profile.productivity;
        productivity.double_click_ms = productivity.double_click_ms.clamp(100, 900);
        productivity.drag_px = productivity.drag_px.clamp(1, 32);
        productivity.middle_action = one_of(&productivity.middle_action, &["system", "paste", "closeTab", "undo", "taskView"], "system");
        productivity.squeeze_action = one_of(
            &productivity.squeeze_action,
            &["system", "none", "back", "forward", "copy", "paste", "undo", "redo", "newTab", "closeTab", "taskView"],
            "system",
        );
        productivity.squeeze_hold_ms = productivity.squeeze_hold_ms.clamp(0, 800);
        let cal = &mut profile.calibration;
        cal.line_score = cal.line_score.map(|value| value.min(100));
        cal.circle_score = cal.circle_score.map(|value| value.min(100));
        if let Some(ms) = cal.suggested_squeeze_ms {
            cal.suggested_squeeze_ms = Some(ms.clamp(0, 800));
        }
    }
    settings.accent = one_of(&settings.accent, &["amber", "green", "cyan", "magenta", "white"], "amber");
    settings.frame = one_of(&settings.frame, &["silver", "white", "black"], "black");
    settings.brightness = settings.brightness.clamp(70, 130);
    if !settings.profiles.iter().any(|profile| profile.id == settings.active_profile_id) {
        settings.active_profile_id = settings.profiles[0].id.clone();
    }
    settings
}

fn slug(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .take(24)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_click_hold_and_drag() {
        assert_eq!(classify(120, 2, 280, 8), "click");
        assert_eq!(classify(300, 1, 280, 8), "hold");
        assert_eq!(classify(100, 20, 280, 8), "drag");
    }

    #[test]
    fn sanitize_repairs_empty_and_unknown_values() {
        let mut settings = Settings::default();
        settings.profiles.clear();
        settings.accent = "nope".into();
        settings.brightness = 1;
        let clean = sanitize(settings);
        assert_eq!(clean.profiles.len(), 3);
        assert_eq!(clean.accent, "amber");
        assert_eq!(clean.brightness, 70);
        assert_eq!(clean.active_profile_id, "code");
    }

    #[test]
    fn old_oversized_profiles_are_limited_to_64_pixels() {
        let mut settings = Settings::default();
        settings.profiles[0].cursor.size = 15;
        settings.profiles[0].cursor.scheme = "large".into();
        settings.profiles[1].cursor.size = 0;
        let clean = sanitize(settings);
        assert_eq!(clean.profiles[0].cursor.size, 3);
        assert_eq!(cursor_pixels(clean.profiles[0].cursor.size), 64);
        assert_eq!(clean.profiles[1].cursor.size, 1);
        assert_eq!(cursor_pixels(1), 32);
    }

    #[test]
    fn circle_scores_round_trip_independently_of_old_line_scores() {
        let mut settings = Settings::default();
        let mut cal: Calibration = serde_json::from_str(r#"{"lineScore":82}"#).unwrap();
        assert_eq!(cal.circle_score, None);
        cal.circle_score = Some(64);
        settings.profiles[0].calibration = cal;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored = sanitize(serde_json::from_str(&saved).unwrap());
        assert_eq!(restored.profiles[0].calibration.line_score, Some(82));
        assert_eq!(restored.profiles[0].calibration.circle_score, Some(64));
        assert_eq!(restored.profiles[1].calibration.circle_score, None);
    }

    #[test]
    fn trails_of_one_become_the_shortest_visible_trail() {
        let mut settings = Settings::default();
        settings.profiles[0].cursor.trails = 1;
        assert_eq!(sanitize(settings).profiles[0].cursor.trails, 2);
    }

    #[test]
    fn squeeze_hold_ms_round_trips_and_clamps() {
        let mut settings = Settings::default();
        settings.profiles[0].productivity.squeeze_hold_ms = 1200;
        settings.profiles[0].calibration.suggested_squeeze_ms = Some(45);
        let restored = sanitize(serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap());
        assert_eq!(restored.profiles[0].productivity.squeeze_hold_ms, 800);
        assert_eq!(restored.profiles[0].calibration.suggested_squeeze_ms, Some(45));
    }
}
