# ![A1152 Performance — Pointer control for Windows and Mac](docs/assets/a1152-hero.png)

**A1152 Performance** is a desktop utility for the wired Apple Mouse (A1152) on Windows and macOS. Assign a key for right-clicking, give the scroll ball different actions on each axis, and switch pointer settings with a profile.

![Overview with the A1152 mouse, live sensors, and the Design profile](docs/assets/overview.webp)

[Watch the product video](docs/assets/a1152-readme.mp4), with captions and narration.

## Try the Code profile

1. Select **Code** in the sidebar. Hold **Alt** and left-click to right-click, or keep Alt held while dragging for a right drag.
2. Hold **Ctrl** (Control on a Mac) and roll the ball up or down to switch tabs in browsers, File Pilot and other detected tabbed apps. Elsewhere, **Switch tabs** opens the Windows Alt+Tab switcher or the Mac Command+Tab switcher. Keep rolling to cycle, then release the key to choose. Tilt left or right for Back and Forward.
3. Open **Cursor styles** to compare eight sets on light and dark backgrounds. Each set covers the pointer roles and supports 32, 48 and 64 px sizes. Choose **System** to restore the original icons. On a Mac the chosen set replaces the system pointer while the app is open, and quitting restores the original pointer.

![Office cursor sets: Mac, Porcelain, Ink, Cobalt, Jade, Brass, Garnet and Slate](docs/assets/office-cursors.png)

![Cursor styles on a Mac, with the Porcelain set at 48 px and pointer shadow on](docs/assets/cursor-styles.webp)

![Speed and sensor settings on a Mac](docs/assets/speed.webp)

![Right-click shortcut, middle click, and side squeeze](docs/assets/buttons.webp)

![Wheel shortcuts for tabs and volume](docs/assets/wheel.webp)

![Calibration pad for click timing](docs/assets/calibration.webp)

![App settings for frame, accent color, and brightness](docs/assets/settings.webp)

## Find a setting

Type a term such as `shadow`, `double-click` or `DPI` into **Find settings** and press Enter to open the first match.

| To change… | Open |
| --- | --- |
| Profiles, copies and the current device list | Overview |
| Pointer icons, size, shadow, trails and visibility | Cursor styles |
| Windows speed, acceleration and sensor preferences | Speed & sensor |
| Right-click key, middle click, double-click timing and dragging | Buttons & clicks |
| Scroll direction, lines per notch and wheel shortcuts | Wheel & scrolling |
| Click timing and tracking tests | Calibration |
| Startup, frame, accent color and brightness | App settings |

**What changes on your computer:** Pointer settings apply system-wide, not just to the A1152. Closing the app stops the shortcut remapping but does not undo applied pointer settings. DPI, polling rate, surface, lift-off distance and sensor angle are profile notes, not hardware commands.

**Switch tabs** uses Ctrl+Tab or Ctrl+Shift+Tab for recognized apps and windows that expose tab controls to accessibility tools. Custom tab bars that cannot be detected may use Alt+Tab on Windows or Command+Tab on a Mac instead. The same behavior is available on either wheel axis.

On a Mac, Task view opens Mission Control, and wheel zoom uses Command and the scroll ball. The Overview mouse reads the left and right capacitive clicks, the ball click, and the side squeeze from the mouse itself, even when macOS maps both sides to the primary button or leaves squeeze unassigned. On a Mac, the Overview page walks through the permissions for A1152 Performance. On macOS 27.0 through 27.2 that control list is **Device Control and Data Access**. macOS 27.3 and later call it **System & App Protection Override**. Earlier macOS calls it **Accessibility**. The other list is **Input Monitoring**. Open each list from the guide, turn the app on, then reopen A1152 Performance. If a switch is already on and the guide stays up, turn that switch off and on, approve the password, and reopen the same copy of the app. Those permissions are what let the click key and wheel shortcuts run. Sign the Mac app with a Developer ID before distributing it. An unsigned or ad-hoc build can show the switch on while macOS still blocks that copy.

## Tune pointer tracking

Open **Calibration → Circle** and trace one lap in either direction. The highlighted parts are more than 7 px from the guide. A partial lap shows progress instead of a score. For a complete trace, compare the mean error and score, try the suggested change, then trace again. **Undo adjustments** restores the settings you started with. **Save score** records the result separately for circles and lines without changing your pointer settings.

## Run from source

On Windows, install Node.js 22.12+ from the 22.x line, npm and the [Tauri 2 Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows) (Rust with the MSVC toolchain, C++ Build Tools and WebView2).

On macOS, install Node.js, npm, Rust and the Xcode Command Line Tools.

From the repository root:

```powershell
npm ci
npm --prefix frontend ci
npm start
```

For a browser preview that **does not change pointer settings**, run `npm run ui` and open `http://127.0.0.1:4315`. To build the Windows installer, run `npm run build` and look in `src-tauri/target/release/bundle/nsis/`. On a Mac, `npm run build` writes `src-tauri/target/release/bundle/macos/A1152 Performance.app` and `src-tauri/target/release/bundle/dmg/`.

## Development checks

```powershell
npm --prefix frontend run check
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

## Artwork

[Standalone hero artwork (SVG)](docs/assets/a1152-hero.svg)

The wired mouse is an original render. Its transparent image layer is separate from the title, calibration marks and background.
