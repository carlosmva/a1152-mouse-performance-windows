import { Component, ElementRef, NgZone, OnDestroy, OnInit, ViewChild, inject } from '@angular/core';
import { ACCENTS, Accent, applyAccent, saveAccent } from './accent';
import { commitSettings, isDesktop, loadState, onPointer, windowCommand } from './api';
import artwork from './cursor-art.json';
import {
  AppState, Curve, DPI_STAGES, Device, FrameColor, LiftOff, MiddleAction, ModifierId, POLL_RATES, SqueezeAction,
  GestureEvent, OfficeScheme, Profile, Scheme, ScrollAction, Session, Settings, Surface, SystemMouse, estimateCpi, nearestDpi,
} from './models';

type Section = 'overview' | 'cursor' | 'speed' | 'buttons' | 'wheel' | 'calibrate' | 'appearance';
type CalMode = 'hold' | 'double' | 'line' | 'circle' | 'distance';

interface LogLine { id: number; kind: string; detail: string; }
interface Point { x: number; y: number; }

@Component({
  selector: 'a1152-root',
  standalone: true,
  templateUrl: './app.component.html',
})
export class AppComponent implements OnInit, OnDestroy {
  private readonly zone = inject(NgZone);
  @ViewChild('track') private track?: ElementRef<HTMLCanvasElement>;
  @ViewChild('stage') private stage?: ElementRef<HTMLDivElement>;

  readonly desktop = isDesktop();
  readonly accents = ACCENTS;
  readonly frames: { id: FrameColor; label: string }[] = [
    { id: 'silver', label: 'Silver' },
    { id: 'white', label: 'Warm white' },
    { id: 'black', label: 'Black' },
  ];
  readonly keys: { id: ModifierId; label: string }[] = [
    { id: 'none', label: 'None' },
    { id: 'shift', label: 'Shift' },
    { id: 'ctrl', label: 'Ctrl' },
    { id: 'alt', label: 'Alt' },
    { id: 'win', label: 'Win' },
    { id: 'ctrlShift', label: 'Ctrl+Shift' },
    { id: 'altShift', label: 'Alt+Shift' },
    { id: 'ctrlAlt', label: 'Ctrl+Alt' },
  ];
  readonly scrolls: { id: ScrollAction; label: string; note: string }[] = [
    { id: 'none', label: 'Leave the wheel', note: 'The wheel keeps its normal job.' },
    { id: 'tabs', label: 'Switch tabs', note: 'Wheel away moves to the next tab.' },
    { id: 'volume', label: 'Volume', note: 'Wheel away raises the volume.' },
    { id: 'zoom', label: 'Zoom', note: 'Wheel away zooms in, as Ctrl+wheel.' },
    { id: 'history', label: 'Back and forward', note: 'Wheel toward you goes back.' },
  ];
  readonly middles: { id: MiddleAction; label: string; note: string }[] = [
    { id: 'system', label: 'System middle click', note: 'Autoscroll and the normal middle click.' },
    { id: 'paste', label: 'Paste', note: 'A click pastes. A drag still autoscrolls.' },
    { id: 'closeTab', label: 'Close tab', note: 'A click closes the tab.' },
    { id: 'undo', label: 'Undo', note: 'A click undoes.' },
    { id: 'taskView', label: 'Task view', note: 'A click opens task view.' },
  ];
  readonly squeezes: { id: SqueezeAction; label: string; note: string }[] = [
    { id: 'system', label: 'Back', note: 'Leave the Windows back button.' },
    { id: 'none', label: 'Ignore', note: 'Swallow the squeeze and do nothing.' },
    { id: 'forward', label: 'Forward', note: 'Go forward.' },
    { id: 'copy', label: 'Copy', note: 'Copy the selection.' },
    { id: 'paste', label: 'Paste', note: 'Paste.' },
    { id: 'undo', label: 'Undo', note: 'Undo.' },
    { id: 'redo', label: 'Redo', note: 'Redo.' },
    { id: 'newTab', label: 'New tab', note: 'Open a new tab.' },
    { id: 'closeTab', label: 'Close tab', note: 'Close the tab.' },
    { id: 'taskView', label: 'Task view', note: 'Open task view.' },
  ];
  readonly curves: { id: Curve; label: string; note: string }[] = [
    { id: 'flat', label: 'Flat', note: 'No pointer acceleration. The hand and the pointer match.' },
    { id: 'standard', label: 'Windows', note: 'Enhance pointer precision, the system curve.' },
    { id: 'snappy', label: 'Snappy', note: 'Acceleration starts after a shorter flick.' },
  ];
  readonly artwork = artwork;
  readonly schemes = (Object.keys(artwork.sets) as OfficeScheme[]).map(id => ({ id, ...artwork.sets[id] }));
  readonly cursorSizes = [32, 48, 64];
  readonly windowsPresets = [
    { id: 'system', label: 'System', note: 'Restore your Windows icons.' },
    { id: 'precision', label: 'Precision', note: '32 px, no shadow.' },
    { id: 'phosphor', label: 'Phosphor', note: '48 px, hide while typing.' },
    { id: 'large', label: 'Large', note: '64 px with shadow.' },
  ] as const;
  private readonly windowsSample = {
    label: 'Windows sample', fill: '#fff', edge: '#171717', accent: '#fff',
    arrow: 'M3 3V24L8.6 18.5L12.1 26.5L15.8 24.9L12.3 17H19Z', facet: '',
  };
  readonly surfaces: { id: Surface; label: string }[] = [
    { id: 'cloth', label: 'Cloth' },
    { id: 'hard', label: 'Hard' },
    { id: 'hybrid', label: 'Hybrid' },
    { id: 'glass', label: 'Glass' },
    { id: 'wood', label: 'Desk' },
  ];
  readonly lifts: { id: LiftOff; label: string; note: string }[] = [
    { id: 'low', label: 'Low', note: '1 mm. Stops tracking as soon as the mouse leaves the pad.' },
    { id: 'medium', label: 'Medium', note: '2 mm. The usual cloth-pad height.' },
    { id: 'high', label: 'High', note: '3 mm. Forgiving on a soft or uneven desk.' },
  ];
  readonly dpiStages = DPI_STAGES;
  readonly pollRates = POLL_RATES;
  readonly sections: Record<Section, { group: string; title: string; lede: string; topics: string }> = {
    overview: {
      group: 'Workspace', title: 'Overview',
      lede: 'Manage profiles, check connected devices and review recent activity.',
      topics: 'profiles copy remove devices session activity log',
    },
    cursor: {
      group: 'Mouse', title: 'Cursor styles',
      lede: 'Compare pointer, text and link icons on light and dark backgrounds.',
      topics: 'pointer size icons scheme theme office shadow trails snap to default button hide while typing system precision large phosphor '
        + this.schemes.map(set => set.label).join(' '),
    },
    speed: {
      group: 'Mouse', title: 'Speed & sensor',
      lede: 'Adjust Windows pointer movement and save sensor preferences for this profile.',
      topics: 'pointer movement sensitivity acceleration curve precision flat snappy DPI polling rate Hz lift off distance surface angle snap '
        + this.surfaces.map(item => item.label).join(' '),
    },
    buttons: {
      group: 'Mouse', title: 'Buttons & clicks',
      lede: 'Set a right-click shortcut, map the middle button and the side squeeze, and adjust click timing.',
      topics: 'right click key shortcut modifier left middle paste undo close tab task view double click time timing drag threshold',
    },
    wheel: {
      group: 'Mouse', title: 'Wheel & scrolling',
      lede: 'Set normal scrolling separately from shortcuts that use a held key.',
      topics: 'scroll lines per notch page natural reverse direction wheel key modifier shortcut tilt horizontal vertical tabs zoom volume history',
    },
    calibrate: {
      group: 'Tools', title: 'Calibration',
      lede: 'Test click timing, trace a shape or measure pointer travel.',
      topics: 'calibrate test hold threshold double click line circle tracking 100 mm distance CPI DPI',
    },
    appearance: {
      group: 'Application', title: 'App settings',
      lede: 'Customize the console and choose whether it opens at sign-in.',
      topics: 'appearance theme color accent phosphor frame brightness start startup sign in login autostart Windows '
        + [...this.accents, ...this.frames].map(item => item.label).join(' '),
    },
  };
  private readonly sectionIds = Object.keys(this.sections) as Section[];
  visibleSections = this.sectionIds;
  search = '';

  section: Section = 'overview';
  calMode: CalMode = 'hold';
  settings: Settings | null = null;
  system: SystemMouse | null = null;
  session: Session | null = null;
  devices: Device[] = [];
  status = 'Reading the pointer…';
  maximized = false;
  standby = false;
  draftName = '';
  log: LogLine[] = [];
  samples: number[] = [];
  measuredDouble: number | null = null;
  lineScore: number | null = null;
  sweepPixels: number | null = null;
  private logId = 0;
  private commitGen = 0;
  private commitTimer = 0;
  private commitBusy = false;
  private commitQueued = false;
  private unlisten: (() => void) | null = null;
  private rightStarted = 0;
  private leftStarted = 0;
  private stroke: Point[] = [];
  private drawing = false;
  private sweepStart: Point | null = null;

  get profile(): Profile | null {
    const settings = this.settings;
    if (!settings) return null;
    return settings.profiles.find((item) => item.id === settings.activeProfileId) ?? null;
  }

  get copy() {
    return this.sections[this.section];
  }

  filterSettings(value: string): void {
    this.search = value;
    const words = value.toLowerCase().split(/[\s-]+/).filter(Boolean);
    this.visibleSections = words.length ? this.sectionIds.filter(id => {
      const page = this.sections[id];
      const text = ` ${page.title} ${page.topics}`.toLowerCase();
      return words.every(word => text.includes(` ${word}`));
    }) : this.sectionIds;
  }

  openFirstMatch(): void {
    if (this.visibleSections.length) this.select(this.visibleSections[0]);
  }

  get keysLive(): boolean {
    const right = this.profile?.right;
    if (!right) return false;
    const wheel = (right.scrollModifier || 'none') !== 'none'
      && ((right.scrollVertical || 'none') !== 'none' || (right.scrollHorizontal || 'none') !== 'none');
    return (right.clickModifier || 'none') !== 'none' || wheel;
  }

  keyLabel(id: ModifierId | undefined): string {
    return this.keys.find((item) => item.id === (id || 'none'))?.label ?? 'None';
  }

  axisNote(axis: 'vertical' | 'horizontal'): string {
    const right = this.profile?.right;
    const id = axis === 'vertical' ? (right?.scrollVertical || 'none') : (right?.scrollHorizontal || 'none');
    if (id === 'none') {
      return axis === 'vertical'
        ? 'Up is away from you. Down is toward you. Both stay normal scrolling.'
        : 'Tilt right and tilt left stay a sideways scroll.';
    }
    if (axis === 'horizontal') {
      if (id === 'tabs') return 'Tilt right moves to the next tab. Tilt left moves back.';
      if (id === 'volume') return 'Tilt right raises the volume. Tilt left lowers it.';
      if (id === 'zoom') return 'Tilt right zooms in. Tilt left zooms out.';
      if (id === 'history') return 'Tilt left goes back. Tilt right goes forward.';
    }
    return this.scrolls.find((item) => item.id === id)?.note ?? '';
  }

  get clickWarning(): string {
    const id = this.profile?.right.clickModifier || 'none';
    if (id === 'none') return '';
    const label = this.keyLabel(id);
    return `${label}+click replaces the normal shortcut, including text selection.`;
  }

  get sameKey(): boolean {
    const right = this.profile?.right;
    if (!right) return false;
    const click = right.clickModifier || 'none';
    return click !== 'none' && click === (right.scrollModifier || 'none');
  }

  activeOf(settings: Settings): Profile | null {
    return settings.profiles.find((item) => item.id === settings.activeProfileId) ?? null;
  }

  asText(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  asScroll(event: Event): ScrollAction {
    return (event.target as HTMLSelectElement).value as ScrollAction;
  }

  get doubleSuggestion(): number {
    if (this.measuredDouble == null) return 0;
    return Math.min(900, Math.max(100, this.measuredDouble + 80));
  }

  nearestStage(): string {
    const cpi = this.estimatedCpi();
    return cpi == null ? '–' : String(nearestDpi(cpi));
  }

  get namedA1152(): boolean {
    return this.devices.some((device) => device.a1152);
  }

  get screenFilter(): string | null {
    const brightness = this.settings?.brightness ?? 100;
    return brightness === 100 ? null : `brightness(${brightness}%)`;
  }

  get drift(): boolean {
    const profile = this.profile;
    const system = this.system;
    if (!profile || !system || !this.desktop) return false;
    return profile.speed.pointerSpeed !== system.pointerSpeed || profile.speed.curve !== system.curve;
  }

  async ngOnInit(): Promise<void> {
    try {
      this.applyState(await loadState());
    } catch (error) {
      this.status = error instanceof Error ? error.message : 'Could not read settings';
    }
    this.unlisten = await onPointer((event) => this.zone.run(() => this.onPointerEvent(event)));
  }

  ngOnDestroy(): void {
    this.unlisten?.();
    window.clearTimeout(this.commitTimer);
  }

  async closeWindow(): Promise<void> { await windowCommand('window_close'); }
  async minimizeWindow(): Promise<void> { await windowCommand('window_minimize'); }
  async toggleMaximize(): Promise<void> { this.maximized = await windowCommand('window_toggle_maximize'); }

  select(section: Section): void {
    this.section = section;
    if (section === 'calibrate' && this.search) {
      const query = this.search.toLowerCase();
      if (query.includes('circle')) this.calMode = 'circle';
      else if (query.includes('line') || query.includes('tracking')) this.calMode = 'line';
      else if (/distance|100|cpi|dpi/.test(query)) this.calMode = 'distance';
      else if (query.includes('double')) this.calMode = 'double';
      else if (query.includes('hold')) this.calMode = 'hold';
    }
    this.filterSettings('');
    this.stage?.nativeElement.scrollTo(0, 0);
    if (section === 'calibrate' && ['line', 'circle', 'distance'].includes(this.calMode)) {
      setTimeout(() => this.paintTrack());
    }
  }

  pickCal(mode: CalMode): void {
    this.calMode = mode;
    setTimeout(() => this.paintTrack());
  }

  activate(id: string): void {
    if (!this.settings || this.settings.activeProfileId === id) return;
    this.settings.activeProfileId = id;
    this.commit();
  }

  addProfile(): void {
    const settings = this.settings;
    const source = this.profile;
    const name = this.draftName.trim();
    if (!settings || !source || !name || settings.profiles.length >= 8) return;
    const copy = structuredClone(source);
    copy.id = `p${Date.now().toString(36)}`;
    copy.name = name.slice(0, 32);
    copy.blurb = 'Custom profile.';
    settings.profiles.push(copy);
    settings.activeProfileId = copy.id;
    this.draftName = '';
    this.commit();
  }

  removeProfile(): void {
    const settings = this.settings;
    if (!settings || settings.profiles.length < 2) return;
    settings.profiles = settings.profiles.filter((item) => item.id !== settings.activeProfileId);
    settings.activeProfileId = settings.profiles[0]?.id ?? 'code';
    this.commit();
  }

  clickKey(id: ModifierId): void {
    const profile = this.profile;
    if (!profile) return;
    profile.right.clickModifier = id;
    this.commit();
  }

  scrollKey(id: ModifierId): void {
    const profile = this.profile;
    if (!profile) return;
    profile.right.scrollModifier = id;
    this.commit();
  }

  scrollVertical(id: ScrollAction): void {
    const profile = this.profile;
    if (!profile) return;
    profile.right.scrollVertical = id;
    this.commit();
  }

  scrollHorizontal(id: ScrollAction): void {
    const profile = this.profile;
    if (!profile) return;
    profile.right.scrollHorizontal = id;
    this.commit();
  }

  middle(id: MiddleAction): void {
    const profile = this.profile;
    if (!profile) return;
    profile.productivity.middleAction = id;
    this.commit();
  }

  squeeze(id: SqueezeAction): void {
    const profile = this.profile;
    if (!profile) return;
    profile.productivity.squeezeAction = id;
    this.commit();
  }

  curve(id: Curve): void {
    const profile = this.profile;
    if (!profile) return;
    profile.speed.curve = id;
    this.commit();
  }

  previewTheme(id: Scheme) {
    return this.schemes.find(set => set.id === id) ?? this.windowsSample;
  }

  scheme(id: Scheme): void {
    const cursor = this.profile?.cursor;
    if (!cursor) return;
    if (id in artwork.sets) {
      if (!(cursor.scheme in artwork.sets)) cursor.shadow = true;
    } else {
      cursor.trails = 0;
      cursor.shadow = id === 'large' || id === 'system';
      cursor.size = id === 'large' ? this.cursorSizes.length : id === 'phosphor' ? 2 : 1;
      if (id === 'precision' || id === 'phosphor') cursor.hideWhileTyping = id === 'phosphor';
    }
    cursor.scheme = id;
    this.commit();
  }

  dpi(value: number): void {
    const profile = this.profile;
    if (!profile) return;
    profile.speed.dpi = value;
    this.commit();
  }

  polling(value: number): void {
    const profile = this.profile;
    if (!profile) return;
    profile.speed.pollingHz = value;
    this.commit();
  }

  surface(id: Surface): void {
    const profile = this.profile;
    if (!profile) return;
    profile.sensor.surface = id;
    this.commit();
  }

  lift(id: LiftOff): void {
    const profile = this.profile;
    if (!profile) return;
    profile.sensor.liftOff = id;
    this.commit();
  }

  accent(id: Accent): void {
    if (!this.settings) return;
    this.settings.accent = id;
    saveAccent(id);
    this.commit();
  }

  frame(id: FrameColor): void {
    if (!this.settings) return;
    this.settings.frame = id;
    this.commit();
  }

  brightness(next: number): void {
    if (!this.settings) return;
    this.settings.brightness = Math.min(130, Math.max(70, next));
    this.commitSoon();
  }

  range(field: 'hold' | 'doubleTap' | 'slop' | 'debounce' | 'speed' | 'lines' | 'angle' | 'size' | 'trails' | 'doubleClick' | 'drag', event: Event): void {
    const profile = this.profile;
    if (!profile) return;
    const value = Number((event.target as HTMLInputElement).value);
    switch (field) {
      case 'hold': profile.right.holdThresholdMs = value; break;
      case 'doubleTap': profile.right.doubleTapMs = value; break;
      case 'slop': profile.right.dragSlopPx = value; break;
      case 'debounce': profile.right.debounceMs = value; break;
      case 'speed': profile.speed.pointerSpeed = value; break;
      case 'lines': profile.speed.scrollLines = value; break;
      case 'angle': profile.sensor.angleDeg = value; break;
      case 'size': profile.cursor.size = value; break;
      case 'trails': profile.cursor.trails = value === 1 ? 2 : value; break;
      case 'doubleClick': profile.productivity.doubleClickMs = value; break;
      case 'drag': profile.productivity.dragPx = value; break;
    }
    this.commitSoon();
  }

  flag(field: 'passthrough' | 'page' | 'natural' | 'shadow' | 'snap' | 'hide' | 'snapAngle' | 'autostart', event: Event): void {
    const profile = this.profile;
    const settings = this.settings;
    if (!profile || !settings) return;
    const value = (event.target as HTMLInputElement).checked;
    switch (field) {
      case 'passthrough': profile.right.clickPassthrough = value; break;
      case 'page': profile.speed.scrollPage = value; break;
      case 'natural': profile.speed.naturalScroll = value; break;
      case 'shadow': profile.cursor.shadow = value; break;
      case 'snap': profile.cursor.snapToDefault = value; break;
      case 'hide': profile.cursor.hideWhileTyping = value; break;
      case 'snapAngle': profile.sensor.angleSnap = value; break;
      case 'autostart': settings.startWithWindows = value; break;
    }
    this.commit();
  }

  rightDown(event: PointerEvent): void {
    if (event.button !== 2) return;
    this.rightStarted = performance.now();
  }

  rightUp(event: PointerEvent): void {
    if (event.button !== 2 || !this.rightStarted) return;
    this.noteSample(Math.round(performance.now() - this.rightStarted));
    this.rightStarted = 0;
  }

  leftPad(event: PointerEvent): void {
    if (event.button !== 0) return;
    const now = performance.now();
    if (this.leftStarted && now - this.leftStarted < 1200) {
      this.measuredDouble = Math.round(now - this.leftStarted);
      this.leftStarted = 0;
    } else {
      this.leftStarted = now;
    }
  }

  useHold(): void {
    const profile = this.profile;
    const suggested = this.suggestedHold();
    if (!profile || suggested == null) return;
    profile.right.holdThresholdMs = suggested;
    profile.calibration.suggestedHoldMs = suggested;
    profile.calibration.updated = new Date().toISOString();
    this.commit();
  }

  useDouble(): void {
    const profile = this.profile;
    if (!profile || this.measuredDouble == null) return;
    const value = Math.min(900, Math.max(100, this.measuredDouble + 80));
    profile.productivity.doubleClickMs = value;
    profile.calibration.suggestedDoubleMs = value;
    profile.calibration.updated = new Date().toISOString();
    this.commit();
  }

  suggestedHold(): number | null {
    const threshold = this.profile?.right.holdThresholdMs ?? 180;
    const clicks = this.samples.filter((ms) => ms < threshold);
    const holds = this.samples.filter((ms) => ms >= threshold);
    if (!clicks.length) return null;
    if (!holds.length) return Math.min(800, Math.max(80, Math.max(...clicks) + 50));
    return Math.min(800, Math.max(80, Math.round((Math.max(...clicks) + Math.min(...holds)) / 2)));
  }

  trackDown(event: PointerEvent): void {
    const canvas = this.track?.nativeElement;
    if (!canvas || event.button !== 0) return;
    canvas.setPointerCapture(event.pointerId);
    this.drawing = true;
    this.stroke = [this.localPoint(canvas, event)];
    this.paintTrack();
  }

  trackMove(event: PointerEvent): void {
    const canvas = this.track?.nativeElement;
    if (!canvas || !this.drawing) return;
    this.stroke.push(this.localPoint(canvas, event));
    this.paintTrack();
  }

  trackUp(): void {
    if (!this.drawing) return;
    this.drawing = false;
    this.lineScore = this.scoreStroke();
    this.paintTrack();
  }

  keepScore(): void {
    const profile = this.profile;
    if (!profile || this.lineScore == null) return;
    profile.calibration.lineScore = this.lineScore;
    profile.calibration.updated = new Date().toISOString();
    if (this.lineScore < 70 && profile.speed.curve !== 'flat') profile.speed.curve = 'flat';
    else if (this.lineScore < 70 && profile.speed.pointerSpeed > 2) profile.speed.pointerSpeed -= 2;
    this.commit();
  }

  sweepDown(event: PointerEvent): void {
    const canvas = this.track?.nativeElement;
    if (!canvas || event.button !== 0) return;
    canvas.setPointerCapture(event.pointerId);
    this.sweepStart = { x: event.screenX, y: event.screenY };
    this.stroke = [this.localPoint(canvas, event)];
    this.drawing = true;
    this.paintTrack();
  }

  sweepMove(event: PointerEvent): void {
    const canvas = this.track?.nativeElement;
    if (!canvas || !this.drawing) return;
    this.stroke.push(this.localPoint(canvas, event));
    this.paintTrack();
  }

  sweepUp(event: PointerEvent): void {
    if (!this.sweepStart) return;
    this.drawing = false;
    this.sweepPixels = Math.round(Math.hypot(event.screenX - this.sweepStart.x, event.screenY - this.sweepStart.y));
    this.sweepStart = null;
    this.paintTrack();
  }

  keepDpi(): void {
    const profile = this.profile;
    if (!profile || this.sweepPixels == null) return;
    const cpi = estimateCpi(this.sweepPixels, profile.speed.pointerSpeed);
    profile.calibration.estimatedCpi = cpi;
    profile.speed.dpi = nearestDpi(cpi);
    profile.calibration.updated = new Date().toISOString();
    this.commit();
  }

  estimatedCpi(): number | null {
    const profile = this.profile;
    if (!profile || this.sweepPixels == null) return null;
    return estimateCpi(this.sweepPixels, profile.speed.pointerSpeed);
  }

  lineAdvice(): string {
    const profile = this.profile;
    if (this.lineScore == null || !profile) return 'Trace the guide from left to right. A shaky line usually means the pointer is fast or acceleration is on.';
    if (this.lineScore >= 85) return 'Tracking is tight. Leave the speed where it is.';
    if (profile.speed.curve !== 'flat') return 'Keeping this score switches the curve to Flat. Acceleration bends slow strokes.';
    return 'Keeping this score lowers pointer speed by two steps.';
  }

  commitSoon(): void {
    window.clearTimeout(this.commitTimer);
    this.commitTimer = window.setTimeout(() => this.commit(), 180);
  }

  commit(): void {
    window.clearTimeout(this.commitTimer);
    const settings = this.settings;
    if (!settings) return;
    if (this.commitBusy) {
      this.commitQueued = true;
      return;
    }
    this.commitBusy = true;
    const gen = ++this.commitGen;
    const copy = structuredClone(settings);
    commitSettings(copy).then((state) => {
      if (gen !== this.commitGen) return;
      this.zone.run(() => this.applyState(state, true));
    }).catch((error: unknown) => {
      if (gen !== this.commitGen) return;
      this.zone.run(() => {
        this.status = error instanceof Error ? error.message : 'Could not apply settings';
      });
    }).finally(() => {
      this.commitBusy = false;
      if (!this.commitQueued) return;
      this.commitQueued = false;
      this.commit();
    });
  }

  private applyState(state: AppState, keepEdits = false): void {
    if (!keepEdits) this.settings = state.settings;
    this.system = state.system;
    this.session = state.session;
    this.devices = state.devices;
    this.status = state.message;
    const accent = ACCENTS.find((item) => item.id === state.settings.accent)?.id ?? 'amber';
    saveAccent(accent);
    applyAccent(accent);
  }

  private onPointerEvent(event: GestureEvent): void {
    if (this.session) {
      this.session = {
        ...this.session,
        clicks: event.clicks,
        holds: event.holds,
        doubles: event.doubles,
        chords: event.chords,
        drags: event.drags,
        modifierDown: event.modifierDown,
        lastKind: event.kind,
        lastDetail: event.detail,
      };
    }
    if (event.kind === 'click' || event.kind === 'hold') this.noteSample(event.durationMs);
    if (event.kind === 'scroll') return;
    this.log = [{ id: ++this.logId, kind: event.kind, detail: event.detail }, ...this.log].slice(0, 8);
  }

  private noteSample(ms: number): void {
    if (ms <= 0 || ms > 2000) return;
    this.samples = [ms, ...this.samples].slice(0, 8);
  }

  private localPoint(canvas: HTMLCanvasElement, event: PointerEvent): Point {
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  private scoreStroke(): number | null {
    const canvas = this.track?.nativeElement;
    if (!canvas || this.stroke.length < 4) return null;
    if (this.calMode === 'distance') return null;
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    let error = 0;
    if (this.calMode === 'line') {
      const y = height / 2;
      for (const point of this.stroke) error += Math.abs(point.y - y);
    } else {
      const cx = width / 2;
      const cy = height / 2;
      const radius = Math.min(width, height) * 0.28;
      for (const point of this.stroke) error += Math.abs(Math.hypot(point.x - cx, point.y - cy) - radius);
    }
    const mean = error / this.stroke.length;
    return Math.max(0, Math.min(100, Math.round(100 - mean * 2.2)));
  }

  private paintTrack(): void {
    const canvas = this.track?.nativeElement;
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.floor(rect.width * ratio));
    canvas.height = Math.max(1, Math.floor(rect.height * ratio));
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, rect.width, rect.height);
    ctx.strokeStyle = 'rgba(255, 224, 138, 0.9)';
    ctx.lineWidth = 1.5;
    ctx.setLineDash([4, 6]);
    ctx.beginPath();
    if (this.calMode === 'line') {
      ctx.moveTo(rect.width * 0.08, rect.height / 2);
      ctx.lineTo(rect.width * 0.92, rect.height / 2);
    } else if (this.calMode === 'distance') {
      ctx.moveTo(24, rect.height / 2);
      ctx.lineTo(rect.width - 24, rect.height / 2);
    } else {
      ctx.arc(rect.width / 2, rect.height / 2, Math.min(rect.width, rect.height) * 0.28, 0, Math.PI * 2);
    }
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.strokeStyle = '#ffe08a';
    ctx.lineWidth = 2;
    ctx.beginPath();
    this.stroke.forEach((point, index) => {
      if (index === 0) ctx.moveTo(point.x, point.y);
      else ctx.lineTo(point.x, point.y);
    });
    ctx.stroke();
  }
}
