import type artwork from './cursor-art.json';

export type ModifierId = 'none' | 'shift' | 'ctrl' | 'alt' | 'win' | 'ctrlShift' | 'altShift' | 'ctrlAlt';
export type ActionId = 'none' | 'copy' | 'paste' | 'undo' | 'redo' | 'newTab' | 'closeTab' | 'taskView';
export type ScrollAction = 'none' | 'tabs' | 'volume' | 'zoom' | 'history';
export type MiddleAction = 'system' | 'paste' | 'closeTab' | 'undo' | 'taskView';
export type SqueezeAction = 'system' | 'none' | 'back' | 'forward' | 'copy' | 'paste' | 'undo' | 'redo' | 'newTab' | 'closeTab' | 'taskView';
export type Curve = 'flat' | 'standard' | 'snappy';
export type OfficeScheme = keyof typeof artwork.sets;
export type Scheme = 'system' | 'precision' | 'large' | 'phosphor' | OfficeScheme;
export type Surface = 'cloth' | 'hard' | 'glass' | 'hybrid' | 'wood';
export type LiftOff = 'low' | 'medium' | 'high';
export type FrameColor = 'silver' | 'white' | 'black';

export interface RightClick {
  enabled: boolean;
  holdModifier: ModifierId;
  holdThresholdMs: number;
  clickPassthrough: boolean;
  doubleTapMs: number;
  doubleTapAction: ActionId;
  dragSlopPx: number;
  scrollAction: ScrollAction;
  chordAction: ActionId;
  debounceMs: number;
  /** Key that turns a left click into a right click while it is held. */
  clickModifier: ModifierId;
  /** Key that remaps the wheel while it is held. */
  scrollModifier: ModifierId;
  /** Up and down, the wheel rolling away from you and toward you. */
  scrollVertical: ScrollAction;
  /** Left and right, the wheel tilting sideways. */
  scrollHorizontal: ScrollAction;
}

export interface Speed {
  pointerSpeed: number;
  curve: Curve;
  scrollLines: number;
  scrollPage: boolean;
  naturalScroll: boolean;
  dpi: number;
  pollingHz: number;
}

export interface CursorSettings {
  size: number;
  trails: number;
  shadow: boolean;
  snapToDefault: boolean;
  hideWhileTyping: boolean;
  scheme: Scheme;
}

export interface Sensor {
  liftOff: LiftOff;
  angleDeg: number;
  angleSnap: boolean;
  surface: Surface;
}

export interface Productivity {
  doubleClickMs: number;
  dragPx: number;
  middleAction: MiddleAction;
  squeezeAction: SqueezeAction;
  /** Minimum hold before a mapped squeeze action fires. 0 disables. */
  squeezeHoldMs: number;
}

export interface Calibration {
  suggestedHoldMs: number | null;
  suggestedDoubleMs: number | null;
  suggestedSqueezeMs: number | null;
  estimatedCpi: number | null;
  lineScore: number | null;
  circleScore: number | null;
  updated: string | null;
}

export interface Profile {
  id: string;
  name: string;
  blurb: string;
  right: RightClick;
  speed: Speed;
  cursor: CursorSettings;
  sensor: Sensor;
  productivity: Productivity;
  calibration: Calibration;
}

export interface Settings {
  accent: string;
  frame: FrameColor;
  brightness: number;
  startWithWindows: boolean;
  activeProfileId: string;
  profiles: Profile[];
}

export interface SystemMouse {
  pointerSpeed: number;
  curve: Curve;
  scrollLines: number;
  scrollPage: boolean;
  doubleClickMs: number;
  dragPx: number;
  trails: number;
  snapToDefault: boolean;
  hideWhileTyping: boolean;
  cursorShadow: boolean;
  cursorSize: number;
}

export interface Permissions {
  accessibility: boolean;
  inputMonitoring: boolean;
  eventPosting: boolean;
  tapInstalled: boolean;
  accessibilityPane: string;
  inputPane: string;
  appPath: string;
}

export interface Session {
  clicks: number;
  holds: number;
  doubles: number;
  chords: number;
  drags: number;
  modifierDown: boolean;
  lastKind: string;
  lastDetail: string;
  hookError: string;
  permissions?: Permissions;
}

export interface Device {
  name: string;
  id: string;
  a1152: boolean;
  pollingHz?: number;
}

export interface MouseLive {
  left: boolean;
  right: boolean;
  middle: boolean;
  squeeze: boolean;
  scroll: boolean;
  hid: boolean;
  measuredHz: number;
}

export interface AppState {
  settings: Settings;
  system: SystemMouse;
  session: Session;
  devices: Device[];
  desktop: boolean;
  message: string;
}

export interface GestureEvent {
  kind: string;
  durationMs: number;
  detail: string;
  modifierDown: boolean;
  clicks: number;
  holds: number;
  doubles: number;
  chords: number;
  drags: number;
}

export const DPI_STAGES = [400, 800, 1200, 1600, 2400, 3200, 6400] as const;
export const POLL_RATES = [125, 250, 500, 1000, 2000, 4000, 8000] as const;

/** Windows pointer-speed steps 1–20, as a gain against the speed-10 baseline. */
export const POINTER_GAIN = [
  0, 0.03125, 0.0625, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1, 1.25, 1.5, 1.75, 2, 2.25, 2.5,
  2.75, 3, 3.25, 3.5,
];

export function estimateCpi(pixels: number, pointerSpeed: number): number {
  const gain = POINTER_GAIN[Math.min(20, Math.max(1, pointerSpeed))] ?? 1;
  const inches = 100 / 25.4;
  return Math.max(50, Math.round(Math.abs(pixels) / inches / gain));
}

export function nearestDpi(cpi: number): number {
  return DPI_STAGES.reduce((best, stage) => (Math.abs(stage - cpi) < Math.abs(best - cpi) ? stage : best));
}
