# ![A1152 Performance — Pointer control for Windows](docs/assets/a1152-hero.png)

**A1152 Performance** is a Windows desktop utility for the wired Apple Mouse (A1152). Assign a key for right-clicking, give the scroll ball different actions on each axis, and switch pointer settings with a profile.

## Try the Code profile

1. Select **Code** in the sidebar. Hold **Alt** and left-click to right-click, or keep Alt held while dragging for a right drag.
2. Hold **Ctrl** and roll the ball up or down to switch tabs in browsers, File Pilot and other detected tabbed apps. Elsewhere, **Switch tabs** opens the Windows Alt+Tab switcher. Keep rolling to cycle through windows, then release Ctrl to choose. Tilt left or right for Back and Forward.
3. Open **Cursor styles** to compare eight sets on light and dark backgrounds. Each set covers 14 Windows cursor roles and supports 32, 48 and 64 px sizes. Choose **System** to restore your original Windows icons.

![Office cursor sets: Mac, Porcelain, Ink, Cobalt, Jade, Brass, Garnet and Slate](docs/assets/office-cursors.png)

[View the Cursor styles screen with the 48 px Mac pointer and shadow enabled](docs/assets/cursor-styles.webp)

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

**What changes on your PC:** Windows pointer settings apply system-wide, not just to the A1152. Closing the app stops the shortcut remapping but does not undo applied Windows settings. DPI, polling rate, surface, lift-off distance and sensor angle are profile notes, not hardware commands.

**Switch tabs** uses Ctrl+Tab or Ctrl+Shift+Tab for recognized apps and windows that expose tab controls to Windows accessibility tools. Custom tab bars that Windows cannot detect may use Alt+Tab instead. The same behavior is available on either wheel axis.

## Tune pointer tracking

Open **Calibration → Circle** and trace one lap in either direction. The highlighted parts are more than 7 px from the guide. A partial lap shows progress instead of a score. For a complete trace, compare the mean error and score, try the suggested change, then trace again. **Undo adjustments** restores the settings you started with. **Save score** records the result separately for circles and lines without changing your pointer settings.

## Run from source

On Windows, install Node.js 22.12+ from the 22.x line, npm and the [Tauri 2 Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows) (Rust with the MSVC toolchain, C++ Build Tools and WebView2).

From the repository root:

```powershell
npm ci
npm --prefix frontend ci
npm start
```

For a browser preview that **does not change Windows settings**, run `npm run ui` and open `http://127.0.0.1:4315`. To build the Windows installer, run `npm run build` and look in `src-tauri/target/release/bundle/nsis/`.

## Development checks

```powershell
npm --prefix frontend run check
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

## Artwork

[Editable hero and cursor gallery in Figma](https://www.figma.com/design/ucIH2AhUk597t1ODFxm3kK/A1152-Performance?node-id=1-3) · [Standalone hero artwork (SVG)](docs/assets/a1152-hero.svg)

The wired mouse is an original render. Its transparent image layer is separate from the title, calibration marks and background.
