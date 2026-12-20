import { invoke } from '@tauri-apps/api/core';

import { listen, UnlistenFn } from '@tauri-apps/api/event';
import { AppState, GestureEvent, MouseLive, Settings, SystemMouse } from './models';

export function isDesktop(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

const preview: AppState = {
  desktop: false,
  message: 'Preview. Open the desktop app to apply this to the pointer.',
  devices: [{ name: 'A1152', id: 'VID_0000 PID_1152', a1152: true, pollingHz: 125 }],
  session: {
    clicks: 0, holds: 0, doubles: 0, chords: 0, drags: 0,
    modifierDown: false, lastKind: 'idle', lastDetail: 'Pick a click key and a wheel key.', hookError: '',
  },
  system: {
    pointerSpeed: 10, curve: 'standard', scrollLines: 3, scrollPage: false, doubleClickMs: 500,
    dragPx: 4, trails: 0, snapToDefault: false, hideWhileTyping: true, cursorShadow: false, cursorSize: 2,
  },
  settings: {
    accent: 'amber',
    frame: 'black',
    brightness: 100,
    startWithWindows: false,
    activeProfileId: 'code',
    profiles: [
      profile('code', 'Code', 'Alt + left click for a right click. Ctrl + wheel switches tabs or windows.', 'alt', 'ctrl', 'tabs', 'history', 'system', 10, 'standard', 1600),
      profile('write', 'Write', 'Hold Shift and left click for a right click. Middle click pastes.', 'shift', 'none', 'none', 'none', 'paste', 8, 'flat', 1200),
      profile('design', 'Design', 'Hold Ctrl and left click for a right click. Hold Alt and the wheel zooms.', 'ctrl', 'alt', 'zoom', 'history', 'system', 14, 'flat', 3200),
    ],
  },
};

function profile(
  id: string,
  name: string,
  blurb: string,
  clickModifier: 'ctrl' | 'shift' | 'alt',
  scrollModifier: 'ctrl' | 'alt' | 'none',
  scrollVertical: 'tabs' | 'none' | 'zoom',
  scrollHorizontal: 'history' | 'none',
  middleAction: 'system' | 'paste',
  pointerSpeed: number,
  curve: 'standard' | 'flat',
  dpi: number,
): Settings['profiles'][number] {
  return {
    id, name, blurb,
    right: {
      enabled: false, holdModifier: clickModifier, holdThresholdMs: clickModifier === 'alt' ? 160 : clickModifier === 'shift' ? 200 : 180,
      clickPassthrough: true, doubleTapMs: 240, doubleTapAction: 'none', dragSlopPx: 8,
      scrollAction: scrollVertical, chordAction: 'none', debounceMs: 0,
      clickModifier, scrollModifier, scrollVertical, scrollHorizontal,
    },
    speed: { pointerSpeed, curve, scrollLines: 3, scrollPage: false, naturalScroll: false, dpi, pollingHz: 1000 },
    cursor: {
      size: clickModifier === 'alt' ? 1 : 2, trails: 0, shadow: false, snapToDefault: false,
      hideWhileTyping: clickModifier !== 'alt', scheme: clickModifier === 'alt' ? 'precision' : 'phosphor',
    },
    sensor: { liftOff: clickModifier === 'alt' ? 'low' : 'medium', angleDeg: 0, angleSnap: clickModifier === 'alt', surface: clickModifier === 'alt' ? 'hard' : 'cloth' },
    productivity: { doubleClickMs: 500, dragPx: 4, middleAction, squeezeAction: 'system', squeezeHoldMs: 0 },
    calibration: { suggestedHoldMs: null, suggestedDoubleMs: null, suggestedSqueezeMs: null, estimatedCpi: null, lineScore: null, circleScore: null, updated: null },
  };
}

function systemFrom(settings: Settings): SystemMouse {
  const active = settings.profiles.find((item) => item.id === settings.activeProfileId) ?? settings.profiles[0];
  return {
    pointerSpeed: active.speed.pointerSpeed,
    curve: active.speed.curve,
    scrollLines: active.speed.scrollLines,
    scrollPage: active.speed.scrollPage,
    doubleClickMs: active.productivity.doubleClickMs,
    dragPx: active.productivity.dragPx,
    trails: active.cursor.trails,
    snapToDefault: active.cursor.snapToDefault,
    hideWhileTyping: active.cursor.hideWhileTyping,
    cursorShadow: active.cursor.shadow,
    cursorSize: active.cursor.size,
  };
}

export async function loadState(): Promise<AppState> {
  if (!isDesktop()) return structuredClone(preview);
  return invoke<AppState>('load_state');
}

export async function commitSettings(settings: Settings): Promise<AppState> {
  if (!isDesktop()) {
    preview.settings = structuredClone(settings);
    preview.system = systemFrom(preview.settings);
    preview.message = 'Preview only. Pointer settings were not changed.';
    return structuredClone(preview);
  }
  return invoke<AppState>('commit_settings', { settings });
}

export async function onPointer(handler: (event: GestureEvent) => void): Promise<UnlistenFn> {
  if (!isDesktop()) return () => undefined;
  return listen<GestureEvent>('pointer', (event) => handler(event.payload));
}

export async function windowCommand(name: 'window_close' | 'window_minimize' | 'window_toggle_maximize'): Promise<boolean> {
  if (!isDesktop()) return false;
  return Boolean(await invoke(name));
}

export async function guidePermission(step: 'accessibility' | 'inputMonitoring' | 'eventPosting' | 'check'): Promise<AppState> {
  if (!isDesktop()) return structuredClone(preview);
  return invoke<AppState>('guide_permission', { step });
}

export async function reopenApp(): Promise<void> {
  if (!isDesktop()) return;
  await invoke('reopen_app');
}

export function onLiveMouse(handler: (live: MouseLive) => void, onError: (error: unknown) => void): UnlistenFn {
  if (!isDesktop()) return watchBrowserMouse(handler);
  let stopped = false;
  let timer = 0;
  const poll = async () => {
    let live: MouseLive;
    try {
      live = await invoke<MouseLive>('live_mouse');
    } catch (error) {
      if (!stopped) onError(error);
      return;
    }
    if (stopped) return;
    handler(live);
    timer = window.setTimeout(poll, 40);
  };
  void poll();
  return () => {
    stopped = true;
    window.clearTimeout(timer);
  };
}

// Browser preview can only observe the page, not the system mouse.
function watchBrowserMouse(handler: (live: MouseLive) => void): UnlistenFn {
  const controller = new AbortController();
  const options = { signal: controller.signal, capture: true, passive: true };
  const active = [false, false, false, false, false, false];
  const timers: number[] = [];
  const wheel = 5;
  function report() {
    handler({
      left: active[0], middle: active[1], right: active[2],
      squeeze: active[3] || active[4], scroll: active[wheel], hid: false, measuredHz: 0,
    });
  }
  function pulse(index: number, held: boolean) {
    window.clearTimeout(timers[index]);
    active[index] = true;
    report();
    if (!held) {
      timers[index] = window.setTimeout(() => { active[index] = false; report(); }, 180);
    }
  }
  function reset() {
    timers.forEach(id => window.clearTimeout(id));
    active.fill(false);
  }
  window.addEventListener('mousedown', event => pulse(event.button, true), options);
  window.addEventListener('mouseup', event => pulse(event.button, false), options);
  window.addEventListener('blur', () => { reset(); report(); }, options);
  window.addEventListener('wheel', () => pulse(wheel, false), options);
  return () => {
    reset();
    controller.abort();
  };
}

export async function openCoffee(): Promise<void> {
  const url = 'https://buymeacoffee.com/carlosx';
  if (!isDesktop()) {
    window.open(url, '_blank', 'noopener');
    return;
  }
  await invoke('open_coffee');
}
