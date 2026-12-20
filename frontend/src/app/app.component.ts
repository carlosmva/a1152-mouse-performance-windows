import { Component, ElementRef, NgZone, OnDestroy, OnInit, ViewChild, inject } from '@angular/core';
import { MouseViewComponent } from './mouse-view.component';
import { ACCENTS, Accent, applyAccent, saveAccent } from './accent';
import { commitSettings, guidePermission, isDesktop, loadState, onPointer, openCoffee, reopenApp, windowCommand } from './api';
import artwork from './cursor-art.json';
import { guideRadius, measureTrace, recommend } from './tracking';
import type { Point, TraceResult, TrackingSettings } from './tracking';
import {
  AppState, Curve, DPI_STAGES, Device, FrameColor, LiftOff, MiddleAction, ModifierId, POLL_RATES, SqueezeAction,
  GestureEvent, OfficeScheme, Permissions, Profile, Scheme, ScrollAction, Session, Settings, Surface, SystemMouse, estimateCpi, nearestDpi,
} from './models';

type Section = 'overview' | 'cursor' | 'speed' | 'buttons' | 'wheel' | 'calibrate' | 'appearance';
type CalMode = 'hold' | 'double' | 'click' | 'squeeze' | 'line' | 'circle' | 'distance';
type ClickSide = 'left' | 'right' | 'middle';

interface LogLine { id: number; kind: string; detail: string; }
interface ClickSample { side: ClickSide; ms: number; }

@Component({
  selector: 'a1152-root',
  standalone: true,
  templateUrl: './app.component.html',
  imports: [MouseViewComponent],
})
export class AppComponent implements OnInit, OnDestroy {
  private readonly zone = inject(NgZone);
  private canvas?: HTMLCanvasElement;
  @ViewChild('track') set track(ref: ElementRef<HTMLCanvasElement> | undefined) {
    this.trackResize.disconnect();
    this.canvas = ref?.nativeElement;
    if (this.canvas) this.trackResize.observe(this.canvas);
  }
  @ViewChild('stage') private stage?: ElementRef<HTMLDivElement>;

  readonly desktop = isDesktop();
  readonly mac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
  readonly host = this.mac ? 'this Mac' : 'Windows';
  readonly accents = ACCENTS;
  readonly frames: { id: FrameColor; label: string }[] = [
    { id: 'silver', label: 'Silver' },
    { id: 'white', label: 'Warm white' },
    { id: 'black', label: 'Black' },
  ];
  readonly keys: { id: ModifierId; label: string }[] = [
    { id: 'none', label: 'None' },
    { id: 'shift', label: 'Shift' },
    { id: 'ctrl', label: this.mac ? 'Control' : 'Ctrl' },
    { id: 'alt', label: this.mac ? 'Option' : 'Alt' },
    { id: 'win', label: this.mac ? 'Command' : 'Win' },
    { id: 'ctrlShift', label: this.mac ? 'Control+Shift' : 'Ctrl+Shift' },
    { id: 'altShift', label: this.mac ? 'Option+Shift' : 'Alt+Shift' },
    { id: 'ctrlAlt', label: this.mac ? 'Control+Option' : 'Ctrl+Alt' },
  ];
  readonly scrolls: { id: ScrollAction; label: string; note: string }[] = [
    { id: 'none', label: 'Leave the wheel', note: 'The wheel keeps its normal job.' },
    { id: 'tabs', label: 'Switch tabs', note: this.mac
      ? 'Roll up for next, down for previous. Without tabs, keep rolling to cycle through apps with Command+Tab. Release the key to choose.'
      : 'Roll up for next, down for previous. Without tabs, keep rolling to cycle through windows with Alt+Tab. Release the key to choose.' },
    { id: 'volume', label: 'Volume', note: 'Wheel away raises the volume.' },
    { id: 'zoom', label: 'Zoom', note: this.mac ? 'Wheel away zooms in, as Command+wheel.' : 'Wheel away zooms in, as Ctrl+wheel.' },
    { id: 'history', label: 'Back and forward', note: 'Wheel toward you goes back.' },
  ];
  readonly middles: { id: MiddleAction; label: string; note: string }[] = [
    { id: 'system', label: 'System middle click', note: 'Autoscroll and the normal middle click.' },
    { id: 'paste', label: 'Paste', note: 'A click pastes. A drag still autoscrolls.' },
    { id: 'closeTab', label: 'Close tab', note: 'A click closes the tab.' },
    { id: 'undo', label: 'Undo', note: 'A click undoes.' },
    { id: 'taskView', label: 'Task view', note: this.mac ? 'A click opens Mission Control.' : 'A click opens task view.' },
  ];
  readonly squeezes: { id: SqueezeAction; label: string; note: string }[] = [
    { id: 'system', label: 'Back', note: this.mac ? 'Leave the Mac back button.' : 'Leave the Windows back button.' },
    { id: 'none', label: 'Ignore', note: 'Swallow the squeeze and do nothing.' },
    { id: 'forward', label: 'Forward', note: 'Go forward.' },
    { id: 'copy', label: 'Copy', note: 'Copy the selection.' },
    { id: 'paste', label: 'Paste', note: 'Paste.' },
    { id: 'undo', label: 'Undo', note: 'Undo.' },
    { id: 'redo', label: 'Redo', note: 'Redo.' },
    { id: 'newTab', label: 'New tab', note: 'Open a new tab.' },
    { id: 'closeTab', label: 'Close tab', note: 'Close the tab.' },
    { id: 'taskView', label: 'Task view', note: this.mac ? 'Open Mission Control.' : 'Open task view.' },
  ];
  readonly curves: { id: Curve; label: string; note: string }[] = [
    { id: 'flat', label: 'Flat', note: 'No pointer acceleration. The hand and the pointer match.' },
    { id: 'standard', label: this.mac ? 'Mac' : 'Windows', note: 'Enhance pointer precision, the system curve.' },
    { id: 'snappy', label: 'Snappy', note: 'Acceleration starts after a shorter flick.' },
  ];
  readonly artwork = artwork;
  readonly schemes = (Object.keys(artwork.sets) as OfficeScheme[]).map(id => ({ id, ...artwork.sets[id] }));
  readonly cursorSizes = [32, 48, 64];
  readonly busyMotes = Array.from({ length: 8 }, (_, i) => {
    const angle = i * Math.PI * 2 / 8;
    return {
      i,
      x: 16 + 9.15 * Math.cos(angle),
      y: 16 + 9.15 * Math.sin(angle),
      r: i === 0 ? 1.78 : 1.12 + 0.16 * (i % 3),
      tone: i % 3,
    };
  });
  readonly busyField = Array.from({ length: 10 }, (_, i) => {
    const seed = i * 2.399963;
    const radius = 5.2 + (i % 3) * 1.65;
    return {
      i,
      x: 16 + radius * Math.cos(seed),
      y: 16 + radius * Math.sin(seed),
      r: 0.52 + 0.20 * ((i * 5) % 4) / 3,
    };
  });
  readonly windowsPresets = [
    { id: 'system', label: 'System', note: this.mac ? 'Restore the original pointer size.' : 'Restore your Windows icons.' },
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
      topics: 'profiles copy remove devices session activity log permissions accessibility input monitoring',
    },
    cursor: {
      group: 'Mouse', title: 'Cursor styles',
      lede: 'Compare pointer, text, link and busy icons on light and dark backgrounds.',
      topics: 'pointer size icons scheme theme office shadow trails snap to default button hide while typing system precision large phosphor busy wait spinner particle animation '
        + this.schemes.map(set => set.label).join(' '),
    },
    speed: {
      group: 'Mouse', title: 'Speed & sensor',
      lede: this.mac
        ? 'Adjust Mac pointer movement and save sensor preferences for this profile.'
        : 'Adjust Windows pointer movement and save sensor preferences for this profile.',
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
      topics: 'scroll lines per notch page natural reverse direction wheel key modifier shortcut tilt horizontal vertical switch tabs windows alt+tab browser file pilot zoom volume history',
    },
    calibrate: {
      group: 'Tools', title: 'Calibration',
      lede: this.mac
        ? 'Test click timing, trace a shape or measure pointer travel.'
        : 'Test click and squeeze timing, trace a shape or measure pointer travel.',
      topics: 'calibrate test hold threshold double click left right middle pressure force duration line circle tracking 100 mm distance CPI DPI'
        + (this.mac ? '' : ' squeeze side'),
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
  clickSamples: ClickSample[] = [];
  squeezeSamples: number[] = [];
  measuredDouble: number | null = null;
  trace: TraceResult | null = null;
  previousScore: number | null = null;
  beforeTuning: TrackingSettings | null = null;
  private readonly trackResize = new ResizeObserver(() => this.paintTrack());
  sweepPixels: number | null = null;
  private logId = 0;
  private commitGen = 0;
  private commitTimer = 0;
  private commitBusy = false;
  private commitQueued = false;
  private unlisten: (() => void) | null = null;
  private permissionTimer = 0;
  permissionBusy = false;
  private rightStarted = 0;
  private leftStarted = 0;
  private clickStarted = 0;
  private clickSide: ClickSide | null = null;
  private squeezeStarted = 0;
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
    if (this.needsPermissions) return false;
    const wheel = (right.scrollModifier || 'none') !== 'none'
      && ((right.scrollVertical || 'none') !== 'none' || (right.scrollHorizontal || 'none') !== 'none');
    return (right.clickModifier || 'none') !== 'none' || wheel;
  }

  get permissions(): Permissions | null {
    return this.session?.permissions ?? null;
  }

  get needsPermissions(): boolean {
    const permissions = this.permissions;
    return this.desktop && this.mac && !!permissions && !permissions.tapInstalled;
  }

  get permissionSteps(): { id: 'accessibility' | 'inputMonitoring' | 'eventPosting'; title: string; detail: string; granted: boolean }[] {
    const permissions = this.permissions;
    if (!permissions) return [];
    const accessibilityPane = permissions.accessibilityPane || 'Accessibility';
    const inputPane = permissions.inputPane || 'Input Monitoring';
    const steps: { id: 'accessibility' | 'inputMonitoring' | 'eventPosting'; title: string; detail: string; granted: boolean }[] = [
      {
        id: 'accessibility',
        title: accessibilityPane,
        detail: `Turn on A1152 Mouse Performance in ${accessibilityPane} so the app can send the remapped click and keys. If the switch is already on, turn it off and on, then reopen this copy.`,
        granted: permissions.accessibility,
      },
      {
        id: 'inputMonitoring',
        title: inputPane,
        detail: `Turn on A1152 Mouse Performance in ${inputPane} so the app can see the mouse and the key you hold. If the switch is already on, turn it off and on, then reopen this copy.`,
        granted: permissions.inputMonitoring,
      },
    ];
    if (permissions.accessibility && !permissions.eventPosting) {
      steps.push({
        id: 'eventPosting',
        title: accessibilityPane,
        detail: `Keep A1152 Mouse Performance on in ${accessibilityPane} so remapped clicks and keys can be sent, then reopen the app.`,
        granted: permissions.eventPosting,
      });
    }
    return steps;
  }

  get reopenRequired(): boolean {
    const permissions = this.permissions;
    return !!permissions && permissions.accessibility && permissions.inputMonitoring && permissions.eventPosting && !permissions.tapInstalled;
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
      if (id === 'tabs') return 'Tilt right for next, left for previous. Without tabs, tilt to cycle through windows with Alt+Tab. Release the key to choose.';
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

  get devicePollingHz(): number {
    return this.devices.find((device) => device.a1152)?.pollingHz
      ?? this.devices.find((device) => (device.pollingHz ?? 0) > 0)?.pollingHz
      ?? 0;
  }

  openMousePart(part: string): void {
    this.select(part === 'ball' ? 'wheel' : 'buttons');
  }

  shortcutAction(id: string | undefined): string {
    if (!id || id === 'none' || id === 'system') return id === 'system' ? 'System' : 'None';
    if (id === 'taskView') return this.mac ? 'Mission Control' : 'Task view';
    return id;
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
    this.watchPermissions();
  }

  ngOnDestroy(): void {
    this.unlisten?.();
    this.trackResize.disconnect();
    window.clearTimeout(this.commitTimer);
    window.clearInterval(this.permissionTimer);
  }

  async openPermission(step: 'accessibility' | 'inputMonitoring' | 'eventPosting'): Promise<void> {
    if (!this.desktop || this.permissionBusy) return;
    this.permissionBusy = true;
    try {
      const state = await guidePermission(step);
      this.zone.run(() => this.applyState(state, true));
    } catch (error) {
      this.zone.run(() => {
        this.status = error instanceof Error ? error.message : 'Could not open the permission settings';
      });
    } finally {
      this.permissionBusy = false;
    }
  }

  async checkPermissions(): Promise<void> {
    if (!this.desktop) return;
    try {
      const state = await guidePermission('check');
      this.zone.run(() => this.applyState(state, true));
    } catch (error) {
      this.zone.run(() => {
        this.status = error instanceof Error ? error.message : 'Could not check permissions';
      });
    }
  }

  async reopenForPermissions(): Promise<void> {
    if (!this.desktop) return;
    try {
      await reopenApp();
    } catch (error) {
      this.zone.run(() => {
        this.status = error instanceof Error ? error.message : 'Quit A1152 Mouse Performance and open it again.';
      });
    }
  }

  private watchPermissions(): void {
    if (!this.desktop || !this.mac) return;
    this.permissionTimer = window.setInterval(() => {
      if (!this.needsPermissions) return;
      void this.checkPermissions();
    }, 1500);
  }

  async closeWindow(): Promise<void> { await windowCommand('window_close'); }

  async openCoffee(): Promise<void> {
    try {
      await openCoffee();
    } catch (error) {
      this.status = error instanceof Error ? error.message : 'Could not open the coffee page';
    }
  }
  async minimizeWindow(): Promise<void> { await windowCommand('window_minimize'); }
  async toggleMaximize(): Promise<void> { this.maximized = await windowCommand('window_toggle_maximize'); }

  select(section: Section): void {
    if (this.section === 'calibrate') this.resetTracking();
    this.section = section;
    if (section === 'calibrate' && this.search) {
      const query = this.search.toLowerCase();
      if (query.includes('circle')) this.calMode = 'circle';
      else if (query.includes('line') || query.includes('tracking')) this.calMode = 'line';
      else if (/distance|100|cpi|dpi/.test(query)) this.calMode = 'distance';
      else if (query.includes('double')) this.calMode = 'double';
      else if (!this.mac && (query.includes('squeeze') || query.includes('side'))) this.calMode = 'squeeze';
      else if (query.includes('click') || query.includes('pressure') || query.includes('left') || query.includes('right')) this.calMode = 'click';
      else if (query.includes('hold')) this.calMode = 'hold';
    }
    this.filterSettings('');
    this.stage?.nativeElement.scrollTo(0, 0);
  }

  pickCal(mode: CalMode): void {
    if (mode === this.calMode) return;
    this.calMode = mode;
    this.resetTracking();
  }

  private resetTracking(): void {
    this.beforeTuning = null;
    this.previousScore = null;
    this.sweepStart = null;
    this.samples = [];
    this.clickSamples = [];
    this.squeezeSamples = [];
    this.clickStarted = 0;
    this.squeezeStarted = 0;
    this.clearTrace();
  }

  activate(id: string): void {
    if (!this.settings || this.settings.activeProfileId === id) return;
    this.settings.activeProfileId = id;
    this.resetTracking();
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
    this.resetTracking();
    this.draftName = '';
    this.commit();
  }

  removeProfile(): void {
    const settings = this.settings;
    if (!settings || settings.profiles.length < 2) return;
    settings.profiles = settings.profiles.filter((item) => item.id !== settings.activeProfileId);
    settings.activeProfileId = settings.profiles[0]?.id ?? 'code';
    this.resetTracking();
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

  officeScheme(id: Scheme): boolean {
    return id in artwork.sets;
  }

  busyTone(theme: { fill: string; edge: string; accent: string }, tone: number): string {
    return tone === 0 ? theme.accent : tone === 1 ? theme.fill : theme.edge;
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

  range(field: 'hold' | 'doubleTap' | 'slop' | 'debounce' | 'speed' | 'lines' | 'angle' | 'size' | 'trails' | 'doubleClick' | 'drag' | 'squeezeHold', event: Event): void {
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
      case 'squeezeHold': profile.productivity.squeezeHoldMs = value; break;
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

  clickPadDown(event: PointerEvent): void {
    const side = this.clickSideOf(event.button);
    if (!side) return;
    event.preventDefault();
    this.capturePad(event);
    this.clickSide = side;
    this.clickStarted = performance.now();
  }

  clickPadUp(event: PointerEvent): void {
    const side = this.clickSideOf(event.button);
    if (!side || side !== this.clickSide || !this.clickStarted) return;
    this.noteClickSample(side, Math.round(performance.now() - this.clickStarted));
    this.clickStarted = 0;
    this.clickSide = null;
  }

  squeezePadDown(event: PointerEvent): void {
    if (event.button !== 3 && event.button !== 4) return;
    event.preventDefault();
    this.capturePad(event);
    this.squeezeStarted = performance.now();
  }

  squeezePadUp(event: PointerEvent): void {
    if ((event.button !== 3 && event.button !== 4) || !this.squeezeStarted) return;
    this.noteSqueezeSample(Math.round(performance.now() - this.squeezeStarted));
    this.squeezeStarted = 0;
  }

  clickCount(side: ClickSide): number {
    return this.clickSamples.filter((sample) => sample.side === side).length;
  }

  private clickSideOf(button: number): ClickSide | null {
    if (button === 0) return 'left';
    if (button === 2) return 'right';
    if (button === 1) return 'middle';
    return null;
  }

  private capturePad(event: PointerEvent): void {
    try {
      (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    } catch {
      // Some synthetic or already-released pointers cannot be captured.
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

  useSqueeze(): void {
    const profile = this.profile;
    const suggested = this.suggestedSqueeze();
    if (!profile || suggested == null) return;
    profile.productivity.squeezeHoldMs = suggested;
    profile.calibration.suggestedSqueezeMs = suggested;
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

  suggestedSqueeze(): number | null {
    const threshold = this.profile?.productivity.squeezeHoldMs ?? 0;
    const taps = this.squeezeSamples.filter((ms) => ms < (threshold || 120));
    const firm = this.squeezeSamples.filter((ms) => ms >= (threshold || 120));
    if (!taps.length) return null;
    if (!firm.length) return Math.min(800, Math.max(0, Math.max(...taps) + 40));
    const split = Math.min(800, Math.max(0, Math.round((Math.max(...taps) + Math.min(...firm)) / 2)));
    return split;
  }

  trackDown(event: PointerEvent): void {
    const canvas = this.canvas;
    if (!canvas || event.button !== 0 || !event.isPrimary) return;
    canvas.setPointerCapture(event.pointerId);
    if (this.trace && this.trace.coverage >= 90) this.previousScore = this.trace.score;
    this.clearTrace();
    this.drawing = true;
    this.stroke = [this.localPoint(canvas, event)];
  }

  trackMove(event: PointerEvent): void {
    const canvas = this.canvas;
    if (!canvas || !this.drawing || !event.isPrimary) return;
    const a = this.stroke[this.stroke.length - 1];
    const b = this.localPoint(canvas, event);
    this.stroke.push(b);
    const ctx = canvas.getContext('2d');
    if (ctx) this.paintSegment(ctx, a, b);
  }

  trackUp(event: PointerEvent): void {
    const canvas = this.canvas;
    if (!this.drawing || !event.isPrimary || !canvas) return;
    this.trackMove(event);
    this.drawing = false;
    this.trace = measureTrace(this.stroke, canvas.clientWidth, canvas.clientHeight, this.calMode === 'circle');
  }

  clearTrace(): void {
    this.drawing = false;
    this.trace = null;
    this.stroke = [];
    this.paintTrack();
  }

  get suggestion(): TrackingSettings | null {
    const profile = this.profile;
    return this.trace && profile ? recommend(this.trace, profile.speed, this.calMode === 'circle') : null;
  }

  tuneTracking(pointerSpeed: number, curve: Curve): void {
    const profile = this.profile;
    if (!profile || (profile.speed.pointerSpeed === pointerSpeed && profile.speed.curve === curve)) return;
    this.beforeTuning ??= { pointerSpeed: profile.speed.pointerSpeed, curve: profile.speed.curve };
    profile.speed.pointerSpeed = pointerSpeed;
    profile.speed.curve = curve;
    if (this.trace && this.trace.coverage >= 90) this.previousScore = this.trace.score;
    if (pointerSpeed === this.beforeTuning.pointerSpeed && curve === this.beforeTuning.curve) this.beforeTuning = null;
    this.clearTrace();
    this.commit();
  }

  keepScore(): void {
    const profile = this.profile;
    if (!profile || !this.trace || this.trace.coverage < 90) return;
    if (this.calMode === 'circle') profile.calibration.circleScore = this.trace.score;
    else profile.calibration.lineScore = this.trace.score;
    profile.calibration.updated = new Date().toISOString();
    this.commit();
  }

  sweepDown(event: PointerEvent): void {
    const canvas = this.canvas;
    if (!canvas || event.button !== 0) return;
    canvas.setPointerCapture(event.pointerId);
    this.clearTrace();
    this.sweepStart = { x: event.screenX, y: event.screenY };
    this.stroke = [this.localPoint(canvas, event)];
    this.drawing = true;
  }

  sweepMove(event: PointerEvent): void {
    const canvas = this.canvas;
    if (!canvas || !this.drawing) return;
    this.trackMove(event);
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

  trackingAdvice(): string {
    const circle = this.calMode === 'circle';
    const result = this.trace;
    if (!result) return circle
      ? 'Start anywhere on the ring. Hold the left button and trace one full lap in either direction.'
      : 'Hold the left button and trace the dashed line from end to end.';
    if (result.coverage < 90) return circle
      ? 'Finish a full lap around the center before adjusting speed. Return to where you started.'
      : 'Trace the whole line before adjusting speed.';
    if (result.score >= 85) return 'Close to the guide. Keep these settings and repeat to check consistency.';
    if (!circle) return 'Follow the line in one steady motion. The highlighted sections are more than 7 px from the guide.';
    if (result.bias > result.error * 0.6) return 'Mostly outside the ring. Try a smaller hand movement and keep a steady pace.';
    if (result.bias < -result.error * 0.6) return 'Mostly inside the ring. Widen your sweep slightly without speeding up.';
    return 'Your trace crosses the ring. Slow down through the highlighted arcs and keep your wrist relaxed.';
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
    if (this.needsPermissions && this.session && !this.session.hookError) {
      this.session = { ...this.session, hookError: 'Follow the permission steps to turn on the click key and wheel shortcuts.' };
    }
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

  private noteClickSample(side: ClickSide, ms: number): void {
    if (ms <= 0 || ms > 2000) return;
    this.clickSamples = [{ side, ms }, ...this.clickSamples].slice(0, 12);
  }

  private noteSqueezeSample(ms: number): void {
    if (ms <= 0 || ms > 2000) return;
    this.squeezeSamples = [ms, ...this.squeezeSamples].slice(0, 12);
  }

  private localPoint(canvas: HTMLCanvasElement, event: PointerEvent): Point {
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left - canvas.clientLeft, y: event.clientY - rect.top - canvas.clientTop };
  }

  private paintSegment(ctx: CanvasRenderingContext2D, a: Point, b: Point): void {
    const { clientWidth: width, clientHeight: height } = ctx.canvas;
    const offset = this.calMode === 'circle'
      ? Math.hypot(b.x - width / 2, b.y - height / 2) - guideRadius(width, height)
      : b.y - height / 2;
    ctx.strokeStyle = this.calMode !== 'distance' && Math.abs(offset) > 7 ? '#ff6948' : '#ffe08a';
    ctx.lineWidth = 2;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(a.x, a.y);
    ctx.lineTo(b.x, b.y);
    ctx.stroke();
  }

  private paintTrack(): void {
    const canvas = this.canvas;
    if (!canvas) return;
    const width = canvas.clientWidth, height = canvas.clientHeight;
    const ratio = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
      canvas.width = Math.round(width * ratio);
      canvas.height = Math.round(height * ratio);
      this.stroke = [];
      this.drawing = false;
      this.trace = null;
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.strokeStyle = 'rgba(255, 224, 138, 0.9)';
    ctx.lineWidth = 1.5;
    ctx.setLineDash([4, 6]);
    ctx.beginPath();
    if (this.calMode === 'line') {
      ctx.moveTo(width * 0.08, height / 2);
      ctx.lineTo(width * 0.92, height / 2);
    } else if (this.calMode === 'distance') {
      ctx.moveTo(24, height / 2);
      ctx.lineTo(width - 24, height / 2);
    } else {
      ctx.arc(width / 2, height / 2, guideRadius(width, height), 0, Math.PI * 2);
    }
    ctx.stroke();
    ctx.setLineDash([]);
    for (let i = 1; i < this.stroke.length; i++) this.paintSegment(ctx, this.stroke[i - 1], this.stroke[i]);
  }
}
