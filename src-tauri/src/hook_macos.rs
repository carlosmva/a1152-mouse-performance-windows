use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex, OnceLock, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use core_foundation::base::TCFType;
use core_foundation::date::CFDate;
use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop, CFRunLoopTimer, CFRunLoopTimerContext};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CGMouseButton, CallbackResult, EventField, KeyCode, ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::profile::Profile;
use crate::tab_target::TabDetector;

const MARK: i64 = 0xA1152;

static ENABLED: AtomicBool = AtomicBool::new(false);
static NATURAL: AtomicBool = AtomicBool::new(false);
static MIDDLE: AtomicBool = AtomicBool::new(false);
static SQUEEZE: AtomicBool = AtomicBool::new(false);
static CLICK: AtomicBool = AtomicBool::new(false);
static CLICK_KIND: AtomicU32 = AtomicU32::new(0);
static PHYS: AtomicU32 = AtomicU32::new(0);
static SYNTH: AtomicU32 = AtomicU32::new(0);
static WHEEL_V: AtomicI32 = AtomicI32::new(0);
static WHEEL_H: AtomicI32 = AtomicI32::new(0);
static HID_MANAGER: AtomicUsize = AtomicUsize::new(0);
static HID_RUNLOOP: AtomicUsize = AtomicUsize::new(0);
static HID_REPORT: AtomicUsize = AtomicUsize::new(0);
static HID_LEFT: AtomicBool = AtomicBool::new(false);
static HID_RIGHT: AtomicBool = AtomicBool::new(false);
static HID_MIDDLE: AtomicBool = AtomicBool::new(false);
static LIVE_SQUEEZE: AtomicBool = AtomicBool::new(false);
static RAW_BUTTONS: AtomicBool = AtomicBool::new(false);
static SAVED_BUTTONS: [AtomicI32; 4] = [AtomicI32::new(1), AtomicI32::new(1), AtomicI32::new(0), AtomicI32::new(0)];
const IDENTITY_BUTTONS: [i32; 4] = [1, 2, 3, 4];
static LIVE_SCROLL_UNTIL: AtomicU32 = AtomicU32::new(0);
static REPORTS: AtomicU32 = AtomicU32::new(0);
static REPORT_WINDOW: AtomicU32 = AtomicU32::new(0);
static MEASURED_HZ: AtomicU32 = AtomicU32::new(0);
static SYNTH_RIGHT: AtomicBool = AtomicBool::new(false);
static SCROLL: AtomicBool = AtomicBool::new(false);
static SWITCH_TRIGGER: AtomicU32 = AtomicU32::new(0);
static FAST: Mutex<Vec<Plan>> = Mutex::new(Vec::new());
static RELEASED: Mutex<Vec<u16>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);
static TIMER_ON: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(true);
static HOOK: Mutex<Global> = Mutex::new(Global::empty());
static START: OnceLock<Instant> = OnceLock::new();
static OUTBOUND: Mutex<Option<mpsc::Sender<Outbound>>> = Mutex::new(None);
static TAP_PORT: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub accessibility: bool,
    pub input_monitoring: bool,
    pub event_posting: bool,
    pub tap_installed: bool,
    pub accessibility_pane: String,
    pub input_pane: String,
    pub app_path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub clicks: u32,
    pub holds: u32,
    pub doubles: u32,
    pub chords: u32,
    pub drags: u32,
    pub modifier_down: bool,
    pub last_kind: String,
    pub last_detail: String,
    pub hook_error: String,
    pub permissions: Permissions,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MouseLive {
    pub left: bool,
    pub right: bool,
    pub middle: bool,
    pub squeeze: bool,
    pub scroll: bool,
    pub hid: bool,
    pub measured_hz: u32,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            clicks: 0,
            holds: 0,
            doubles: 0,
            chords: 0,
            drags: 0,
            modifier_down: false,
            last_kind: "idle".into(),
            last_detail: "Modifier is disarmed.".into(),
            hook_error: String::new(),
            permissions: Permissions::default(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerEvent {
    pub kind: String,
    pub duration_ms: u32,
    pub detail: String,
    pub modifier_down: bool,
    pub clicks: u32,
    pub holds: u32,
    pub doubles: u32,
    pub chords: u32,
    pub drags: u32,
}

#[derive(Clone)]
pub struct HookConfig {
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
    pub natural_scroll: bool,
    pub middle_action: String,
    pub squeeze_action: String,
    pub click_modifier: String,
    pub scroll_modifier: String,
    pub scroll_vertical: String,
    pub scroll_horizontal: String,
}

impl Default for HookConfig {
    fn default() -> Self {
        Self::from_profile(&Profile {
            id: "code".into(),
            name: "Code".into(),
            blurb: String::new(),
            right: Default::default(),
            speed: Default::default(),
            cursor: Default::default(),
            sensor: Default::default(),
            productivity: Default::default(),
            calibration: Default::default(),
        })
    }
}

impl HookConfig {
    pub fn from_profile(profile: &Profile) -> Self {
        Self {
            enabled: profile.right.enabled,
            hold_modifier: profile.right.hold_modifier.clone(),
            hold_threshold_ms: profile.right.hold_threshold_ms,
            click_passthrough: profile.right.click_passthrough,
            double_tap_ms: profile.right.double_tap_ms,
            double_tap_action: profile.right.double_tap_action.clone(),
            drag_slop_px: profile.right.drag_slop_px,
            scroll_action: profile.right.scroll_action.clone(),
            chord_action: profile.right.chord_action.clone(),
            debounce_ms: profile.right.debounce_ms,
            natural_scroll: profile.speed.natural_scroll,
            middle_action: profile.productivity.middle_action.clone(),
            squeeze_action: profile.productivity.squeeze_action.clone(),
            click_modifier: profile.right.click_modifier.clone(),
            scroll_modifier: profile.right.scroll_modifier.clone(),
            scroll_vertical: profile.right.scroll_vertical.clone(),
            scroll_horizontal: profile.right.scroll_horizontal.clone(),
        }
    }
}

struct RightGesture {
    down_at: u32,
    x: i32,
    y: i32,
    promoted: bool,
    dragging: bool,
    second_tap: bool,
    chorded: bool,
    chord_x: i32,
    chord_y: i32,
}

struct MiddleGesture {
    x: i32,
    y: i32,
    dragging: bool,
}

enum Gesture {
    Idle,
    Right(RightGesture),
    Middle(MiddleGesture),
}

struct Global {
    config: HookConfig,
    gesture: Gesture,
    keys: Vec<u16>,
    pending_click_at: Option<u32>,
    last_accepted_up: u32,
    drop_right_up: bool,
    reset: bool,
    synthetic_right: bool,
    squeeze_at: Option<(i32, i32)>,
    last_scroll_emit: u32,
    session: Session,
    outbox: Vec<PointerEvent>,
    queued: Vec<Plan>,
}

impl Global {
    const fn empty() -> Self {
        Self {
            config: HookConfig {
                enabled: false,
                hold_modifier: String::new(),
                hold_threshold_ms: 180,
                click_passthrough: true,
                double_tap_ms: 240,
                double_tap_action: String::new(),
                drag_slop_px: 8,
                scroll_action: String::new(),
                chord_action: String::new(),
                debounce_ms: 0,
                natural_scroll: false,
                middle_action: String::new(),
                squeeze_action: String::new(),
                click_modifier: String::new(),
                scroll_modifier: String::new(),
                scroll_vertical: String::new(),
                scroll_horizontal: String::new(),
            },
            gesture: Gesture::Idle,
            keys: Vec::new(),
            pending_click_at: None,
            last_accepted_up: 0,
            drop_right_up: false,
            reset: false,
            synthetic_right: false,
            squeeze_at: None,
            last_scroll_emit: 0,
            session: Session {
                clicks: 0,
                holds: 0,
                doubles: 0,
                chords: 0,
                drags: 0,
                modifier_down: false,
                last_kind: String::new(),
                last_detail: String::new(),
                hook_error: String::new(),
                permissions: Permissions {
                    accessibility: false,
                    input_monitoring: false,
                    event_posting: false,
                    tap_installed: false,
                    accessibility_pane: String::new(),
                    input_pane: String::new(),
                    app_path: String::new(),
                },
            },
            outbox: Vec::new(),
            queued: Vec::new(),
        }
    }
}

#[derive(Clone)]
enum Plan {
    KeyDown(u16),
    KeyUp(u16),
    RightDown,
    RightUp,
    MiddleDown,
    MiddleUp,
    XDown(u16),
    XUp(u16),
    Wheel(i32),
    HWheel(i32),
    Zoom { delta: i32, vertical: bool },
    Volume(bool),
    MissionControl,
    Tap(Vec<u16>),
    Switch { reverse: bool, hold: bool },
    EndSwitch,
}

struct Outbound {
    plans: Vec<Plan>,
    events: Vec<PointerEvent>,
}

pub struct Hook {
    thread: Mutex<Option<JoinHandle<()>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    run_loop: Mutex<Option<CFRunLoop>>,
}

impl Hook {
    pub fn start(app: AppHandle) -> Self {
        START.get_or_init(Instant::now);
        RUNNING.store(true, Ordering::Release);
        let (ready_tx, ready_rx) = mpsc::channel();
        let (outbound_tx, outbound_rx) = mpsc::channel();
        *OUTBOUND.lock().unwrap_or_else(|error| error.into_inner()) = Some(outbound_tx.clone());
        let worker_app = app.clone();
        let worker = thread::Builder::new()
            .name("a1152-input".into())
            .spawn(move || input_thread(worker_app, outbound_rx))
            .expect("input thread");
        let thread = thread::Builder::new()
            .name("a1152-hook".into())
            .spawn(move || hook_thread(ready_tx, outbound_tx))
            .expect("hook thread");
        let run_loop = ready_rx.recv_timeout(Duration::from_secs(2)).ok();
        Self { thread: Mutex::new(Some(thread)), worker: Mutex::new(Some(worker)), run_loop: Mutex::new(run_loop) }
    }

    pub fn configure(&self, config: HookConfig) {
        ENABLED.store(config.enabled, Ordering::Release);
        NATURAL.store(config.natural_scroll, Ordering::Release);
        MIDDLE.store(config.middle_action != "system", Ordering::Release);
        SQUEEZE.store(squeeze_mapped(&config.squeeze_action), Ordering::Release);
        CLICK.store(key_chosen(&config.click_modifier), Ordering::Release);
        CLICK_KIND.store(click_kind(&config.click_modifier), Ordering::Release);
        SCROLL.store(scroll_chosen(&config), Ordering::Release);
        {
            let mut global = lock();
            global.config = config;
            global.reset = true;
        }
        flush_now();
    }

    pub fn live(&self) -> MouseLive {
        live_mouse()
    }

    pub fn session(&self) -> Session {
        let mut session = lock().session.clone();
        session.permissions = read_permissions();
        if !session.permissions.tap_installed {
            session.hook_error = permission_message();
        }
        session
    }

    pub fn stop(&self) {
        ENABLED.store(false, Ordering::Release);
        RUNNING.store(false, Ordering::Release);
        if let Some(run_loop) = self.run_loop.lock().unwrap_or_else(|error| error.into_inner()).take() {
            run_loop.stop();
        }
        if let Some(thread) = self.thread.lock().unwrap_or_else(|error| error.into_inner()).take() {
            let _ = thread.join();
        }
        if let Some(worker) = self.worker.lock().unwrap_or_else(|error| error.into_inner()).take() {
            let _ = worker.join();
        }
    }
}

fn lock() -> std::sync::MutexGuard<'static, Global> {
    HOOK.lock().unwrap_or_else(|error| error.into_inner())
}

fn now_ms() -> u32 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u32
}

fn note_hardware_report(kind: CGEventType, event: &CGEvent) {
    if matches!(
        kind,
        CGEventType::MouseMoved
            | CGEventType::LeftMouseDown
            | CGEventType::LeftMouseUp
            | CGEventType::RightMouseDown
            | CGEventType::RightMouseUp
            | CGEventType::OtherMouseDown
            | CGEventType::OtherMouseUp
            | CGEventType::ScrollWheel
            | CGEventType::LeftMouseDragged
            | CGEventType::RightMouseDragged
            | CGEventType::OtherMouseDragged
    ) {
        REPORTS.fetch_add(1, Ordering::Relaxed);
    }
    if matches!(kind, CGEventType::ScrollWheel) {
        LIVE_SCROLL_UNTIL.store(now_ms().wrapping_add(180), Ordering::Release);
    }
    if matches!(kind, CGEventType::OtherMouseDown | CGEventType::OtherMouseUp) {
        let button = event.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER);
        if button >= 3 {
            LIVE_SQUEEZE.store(matches!(kind, CGEventType::OtherMouseDown), Ordering::Release);
        }
    }
}

fn measured_hz() -> u32 {
    let now = now_ms();
    let start = REPORT_WINDOW.load(Ordering::Acquire);
    let elapsed = now.wrapping_sub(start);
    if start == 0 || elapsed >= 1000 {
        let count = REPORTS.swap(0, Ordering::AcqRel);
        REPORT_WINDOW.store(now, Ordering::Release);
        let hz = if start == 0 || elapsed == 0 { 0 } else { count.saturating_mul(1000) / elapsed };
        MEASURED_HZ.store(hz, Ordering::Release);
    }
    MEASURED_HZ.load(Ordering::Acquire)
}

fn live_mouse() -> MouseLive {
    let scroll_until = LIVE_SCROLL_UNTIL.load(Ordering::Acquire);
    let scroll = scroll_until != 0 && now_ms().wrapping_sub(scroll_until) > 0x8000_0000;
    let hid = HID_MANAGER.load(Ordering::Acquire) != 0;
    unsafe {
        MouseLive {
            left: if hid { HID_LEFT.load(Ordering::Acquire) } else { CGEventSourceButtonState(1, 0) },
            right: if hid { HID_RIGHT.load(Ordering::Acquire) } else { CGEventSourceButtonState(1, 1) },
            middle: HID_MIDDLE.load(Ordering::Acquire) || CGEventSourceButtonState(1, 2),
            squeeze: LIVE_SQUEEZE.load(Ordering::Acquire) || CGEventSourceButtonState(1, 3) || CGEventSourceButtonState(1, 4),
            scroll,
            hid,
            measured_hz: measured_hz(),
        }
    }
}

fn input_thread(app: AppHandle, inbound: mpsc::Receiver<Outbound>) {
    let mut switcher = Switcher::default();
    while let Ok(job) = inbound.recv() {
        perform(&job.plans, &mut switcher);
        if job.events.is_empty() {
            continue;
        }
        let events = job.events;
        let emitter = app.clone();
        let _ = app.run_on_main_thread(move || {
            for event in events {
                let _ = emitter.emit("pointer", &event);
            }
        });
    }
    switcher.finish();
}

fn hook_thread(ready: mpsc::Sender<CFRunLoop>, outbound: mpsc::Sender<Outbound>) {
    *OUTBOUND.lock().unwrap_or_else(|error| error.into_inner()) = Some(outbound);
    let current = CFRunLoop::get_current();
    let _ = ready.send(current.clone());
    PHYS.store(read_physical(), Ordering::Release);
    let mut tap = install_tap(&current);
    if tap.is_err() {
        let mut global = lock();
        global.session.hook_error = permission_message();
        global.session.last_detail = "The pointer tap did not install.".into();
    }
    install_timer(&current);
    hold_raw_buttons();
    install_squeeze_hid(&current);
    while RUNNING.load(Ordering::Acquire) {
        CFRunLoop::run_in_mode(unsafe { core_foundation::runloop::kCFRunLoopDefaultMode }, Duration::from_millis(250), false);
        if TAP_PORT.load(Ordering::Acquire) == 0 && permissions_ready() {
            tap = install_tap(&current);
        }
        if HID_MANAGER.load(Ordering::Acquire) == 0 && permissions_ready() {
            install_squeeze_hid(&current);
        }
        keep_raw_buttons();
        tick();
    }
    ENABLED.store(false, Ordering::Release);
    {
        let mut global = lock();
        global.reset = true;
        global.config.enabled = false;
    }
    tick();
    TAP_PORT.store(0, Ordering::Release);
    stop_squeeze_hid();
    *OUTBOUND.lock().unwrap_or_else(|error| error.into_inner()) = None;
    drop(tap);
}

fn enable_tap() {
    let port = TAP_PORT.load(Ordering::Acquire);
    if port != 0 {
        unsafe { CGEventTapEnable(port as _, true) };
    }
}

fn install_timer(run_loop: &CFRunLoop) {
    extern "C" fn timer_popped(_: core_foundation::runloop::CFRunLoopTimerRef, _: *mut std::ffi::c_void) {
        tick();
    }
    let mut context = CFRunLoopTimerContext {
        version: 0,
        info: std::ptr::null_mut(),
        retain: None,
        release: None,
        copyDescription: None,
    };
    let timer = CFRunLoopTimer::new(CFDate::now().abs_time() + 0.016, 0.016, 0, 0, timer_popped, &mut context);
    unsafe {
        run_loop.add_timer(&timer, kCFRunLoopCommonModes);
    }
    std::mem::forget(timer);
}

fn tick() {
    PHYS.store(read_physical(), Ordering::Release);
    let trigger = SWITCH_TRIGGER.load(Ordering::Acquire);
    if trigger != 0 && !click_held(trigger) {
        SWITCH_TRIGGER.store(0, Ordering::Release);
        let mut global = lock();
        global.queued.push(Plan::EndSwitch);
    }
    flush_now();
}

fn flush_now() {
    let mut plans = FAST.lock().unwrap_or_else(|error| error.into_inner()).drain(..).collect::<Vec<_>>();
    plans.extend(on_timer(now_ms()));
    let events = {
        let mut global = lock();
        plans.extend(std::mem::take(&mut global.queued));
        std::mem::take(&mut global.outbox)
    };
    publish(plans, events);
}

fn publish(plans: Vec<Plan>, events: Vec<PointerEvent>) {
    if plans.is_empty() && events.is_empty() {
        return;
    }
    if let Some(outbound) = OUTBOUND.lock().unwrap_or_else(|error| error.into_inner()).as_ref() {
        let _ = outbound.send(Outbound { plans, events });
    }
}

fn tap_callback(kind: CGEventType, event: &CGEvent) -> CallbackResult {
    if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        enable_tap();
        return CallbackResult::Keep;
    }
    if event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == MARK {
        return CallbackResult::Keep;
    }
    note_hardware_report(kind, event);
    if matches!(kind, CGEventType::FlagsChanged | CGEventType::KeyDown | CGEventType::KeyUp) {
        update_physical(kind, event);
        return CallbackResult::Keep;
    }
    let location = event.location();
    let x = location.x as i32;
    let y = location.y as i32;
    let mut button = event.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER) as i32;
    let mut kind = kind;
    if RAW_BUTTONS.load(Ordering::Acquire) {
        if let Some(dropped) = remap_raw_button(&mut kind, &mut button, event, x, y) {
            return dropped;
        }
    }
    if CLICK.load(Ordering::Acquire)
        && matches!(kind, CGEventType::LeftMouseDown | CGEventType::LeftMouseUp)
        && intercept_click(kind)
    {
        flush_now();
        return CallbackResult::Drop;
    }
    let busy = BUSY.load(Ordering::Acquire);
    let interesting = match kind {
        CGEventType::MouseMoved | CGEventType::LeftMouseDragged | CGEventType::RightMouseDragged | CGEventType::OtherMouseDragged => busy,
        CGEventType::ScrollWheel => busy || NATURAL.load(Ordering::Acquire) || SCROLL.load(Ordering::Acquire),
        CGEventType::RightMouseDown | CGEventType::RightMouseUp => busy || ENABLED.load(Ordering::Acquire),
        CGEventType::OtherMouseDown | CGEventType::OtherMouseUp => {
            busy || MIDDLE.load(Ordering::Acquire) || SQUEEZE.load(Ordering::Acquire)
        }
        CGEventType::LeftMouseDown | CGEventType::LeftMouseUp => busy || CLICK.load(Ordering::Acquire),
        _ => false,
    };
    if !interesting {
        return CallbackResult::Keep;
    }
    let vertical = scroll_delta(event, false);
    let horizontal = scroll_delta(event, true);
    let Some((swallow, flush)) = on_pointer(kind, button, x, y, vertical, horizontal, now_ms()) else {
        return CallbackResult::Keep;
    };
    if flush {
        flush_now();
    }
    if swallow {
        CallbackResult::Drop
    } else {
        CallbackResult::Keep
    }
}

fn on_pointer(kind: CGEventType, button: i32, x: i32, y: i32, vertical: i32, horizontal: i32, now: u32) -> Option<(bool, bool)> {
    let mut global = match HOOK.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    let noted = global.outbox.len();
    let mut plans = take_reset(&mut global);
    if !needs_hook(&global.config) {
        settle(&mut global);
        let flush = !plans.is_empty() || global.outbox.len() != noted;
        if flush {
            global.queued.extend(plans);
        }
        return Some((false, flush));
    }
    let armed = global.config.enabled;
    let swallow = match kind {
        CGEventType::RightMouseDown => armed && on_right_down(&mut global, x, y, now),
        CGEventType::RightMouseUp => armed && on_right_up(&mut global, &mut plans, x, y, now),
        CGEventType::MouseMoved | CGEventType::LeftMouseDragged | CGEventType::RightMouseDragged | CGEventType::OtherMouseDragged => {
            on_move(&mut global, &mut plans, x, y)
        }
        CGEventType::ScrollWheel => {
            let mut swallowed = false;
            if vertical != 0 {
                swallowed |= on_wheel(&mut global, &mut plans, vertical, now, true);
            }
            if horizontal != 0 {
                swallowed |= on_wheel(&mut global, &mut plans, horizontal, now, false);
            }
            swallowed
        }
        CGEventType::LeftMouseDown => on_left_down(&mut global, x, y),
        CGEventType::LeftMouseUp => on_left_up(&mut global, &mut plans, x, y),
        CGEventType::OtherMouseDown if button == 2 => on_middle_down(&mut global, x, y),
        CGEventType::OtherMouseUp if button == 2 => on_middle_up(&mut global, &mut plans, x, y),
        CGEventType::OtherMouseDown if button >= 3 => on_squeeze_down(&mut global, x, y),
        CGEventType::OtherMouseUp if button >= 3 => on_squeeze_up(&mut global, &mut plans, x, y),
        _ => false,
    };
    settle(&mut global);
    let flush = !plans.is_empty() || global.outbox.len() != noted;
    if flush {
        global.queued.extend(plans);
    }
    Some((swallow, flush))
}

fn on_timer(now: u32) -> Vec<Plan> {
    let mut global = lock();
    let mut plans = take_reset(&mut global);
    if let Some(at) = global.pending_click_at {
        if due(now, at) {
            global.pending_click_at = None;
            if matches!(global.gesture, Gesture::Idle) && global.config.click_passthrough {
                plans.push(Plan::RightDown);
                plans.push(Plan::RightUp);
                note(&mut global, "click", 0, "Delayed right click.");
                global.session.clicks += 1;
            }
        }
    }
    let ready = match &global.gesture {
        Gesture::Right(right) => {
            !right.promoted && !right.dragging && !right.second_tap && elapsed(now, right.down_at) >= global.config.hold_threshold_ms
        }
        _ => false,
    };
    if ready {
        let (down_at, modifier) = match &global.gesture {
            Gesture::Right(right) => (right.down_at, global.config.hold_modifier.clone()),
            _ => (now, global.config.hold_modifier.clone()),
        };
        if let Gesture::Right(right) = &mut global.gesture {
            right.promoted = true;
        }
        global.pending_click_at = None;
        for key in modifier_keys(&modifier) {
            if !global.keys.contains(&key) {
                global.keys.push(key);
                plans.push(Plan::KeyDown(key));
            }
        }
        let detail = format!("Holding {}.", modifier_label(&modifier));
        note(&mut global, "hold", elapsed(now, down_at), &detail);
        global.session.holds += 1;
    }
    settle(&mut global);
    plans
}

fn on_right_down(global: &mut Global, x: i32, y: i32, now: u32) -> bool {
    if global.drop_right_up {
        return true;
    }
    if global.last_accepted_up != 0 && elapsed(now, global.last_accepted_up) < global.config.debounce_ms {
        global.drop_right_up = true;
        return true;
    }
    let second = global.pending_click_at.is_some() && global.config.double_tap_action != "none";
    global.pending_click_at = None;
    global.gesture = Gesture::Right(RightGesture {
        down_at: now,
        x,
        y,
        promoted: false,
        dragging: false,
        second_tap: second,
        chorded: false,
        chord_x: x,
        chord_y: y,
    });
    true
}

fn on_right_up(global: &mut Global, plans: &mut Vec<Plan>, x: i32, y: i32, now: u32) -> bool {
    if global.drop_right_up {
        global.drop_right_up = false;
        return true;
    }
    let Some((down_at, origin_x, origin_y, second, promoted, dragging)) = (match &global.gesture {
        Gesture::Right(right) => Some((right.down_at, right.x, right.y, right.second_tap, right.promoted, right.dragging)),
        _ => None,
    }) else {
        return true;
    };
    let duration = elapsed(now, down_at);
    let moved = distance(origin_x, origin_y, x, y);
    global.gesture = Gesture::Idle;
    global.last_accepted_up = now;
    if second {
        push_action(plans, &global.config.double_tap_action, &[]);
        let detail = format!("Double tap: {}.", action_label(&global.config.double_tap_action));
        note(global, "double", duration, &detail);
        global.session.doubles += 1;
        return true;
    }
    if dragging {
        if global.config.click_passthrough {
            plans.push(Plan::RightUp);
        }
        note(global, "drag", duration, "Right drag.");
        return true;
    }
    if promoted {
        plans.extend(release_keys(global));
        note(global, "hold-end", duration, "Modifier released.");
        return true;
    }
    if global.config.double_tap_action != "none" {
        global.pending_click_at = Some(now.wrapping_add(global.config.double_tap_ms));
        note(global, "wait", duration, "Waiting to see if this is a double tap.");
        return true;
    }
    if global.config.click_passthrough && moved <= global.config.drag_slop_px {
        plans.push(Plan::RightDown);
        plans.push(Plan::RightUp);
        note(global, "click", duration, "Right click.");
        global.session.clicks += 1;
    } else if !global.config.click_passthrough {
        note(global, "click", duration, "Short press swallowed.");
    }
    true
}

fn on_move(global: &mut Global, plans: &mut Vec<Plan>, x: i32, y: i32) -> bool {
    let slop = global.config.drag_slop_px;
    let passthrough = global.config.click_passthrough;
    let mut started = false;
    if let Gesture::Right(right) = &mut global.gesture {
        if !right.promoted && !right.dragging && !right.second_tap && distance(right.x, right.y, x, y) > slop {
            right.dragging = true;
            started = true;
        }
    }
    if started {
        global.pending_click_at = None;
        if passthrough {
            plans.push(Plan::RightDown);
        }
        global.session.drags += 1;
        note(global, "drag", 0, "Right drag started.");
    }
    let mut middle_drag = false;
    if let Gesture::Middle(middle) = &mut global.gesture {
        if !middle.dragging && distance(middle.x, middle.y, x, y) > slop {
            middle.dragging = true;
            middle_drag = true;
        }
    }
    if middle_drag {
        plans.push(Plan::MiddleDown);
    }
    false
}

fn on_wheel(global: &mut Global, plans: &mut Vec<Plan>, delta: i32, now: u32, vertical: bool) -> bool {
    if keys_down(&global.config.scroll_modifier) {
        let action = if vertical { &global.config.scroll_vertical } else { &global.config.scroll_horizontal };
        if action != "none" {
            map_scroll(global, plans, action, delta, vertical);
            if elapsed(now, global.last_scroll_emit) >= 80 {
                global.last_scroll_emit = now;
                let axis = if vertical { "up and down" } else { "left and right" };
                let detail = format!("Wheel {axis}: {action}.");
                note(global, "scroll", 0, &detail);
            }
            return true;
        }
    }
    if !vertical {
        if global.config.natural_scroll && delta != 0 {
            plans.push(Plan::HWheel(-delta));
            return true;
        }
        return false;
    }
    let promoted = matches!(&global.gesture, Gesture::Right(right) if right.promoted);
    if promoted && global.config.scroll_action != "none" {
        match global.config.scroll_action.as_str() {
            "tabs" => plans.push(Plan::Switch { reverse: delta < 0, hold: false }),
            "volume" => plans.push(Plan::Volume(delta > 0)),
            "zoom" => plans.push(Plan::Zoom { delta, vertical: true }),
            "history" => {
                let key = if delta > 0 { KeyCode::ANSI_RIGHT_BRACKET } else { KeyCode::ANSI_LEFT_BRACKET };
                plans.push(Plan::Tap(without_held(&[KeyCode::COMMAND, key], &global.keys)));
            }
            _ => {}
        }
        if elapsed(now, global.last_scroll_emit) >= 80 {
            global.last_scroll_emit = now;
            note(global, "scroll", 0, "Right-hold wheel.");
        }
        return true;
    }
    if global.config.natural_scroll && delta != 0 {
        plans.push(Plan::Wheel(-delta));
        return true;
    }
    false
}

fn map_scroll(global: &Global, plans: &mut Vec<Plan>, action: &str, delta: i32, vertical: bool) {
    match action {
        "tabs" => {
            SWITCH_TRIGGER.store(click_kind(&global.config.scroll_modifier), Ordering::Release);
            plans.push(Plan::Switch { reverse: delta < 0, hold: true });
        }
        "volume" => plans.push(Plan::Volume(delta > 0)),
        "zoom" => plans.push(Plan::Zoom { delta, vertical }),
        "history" => {
            let key = if delta > 0 { KeyCode::ANSI_RIGHT_BRACKET } else { KeyCode::ANSI_LEFT_BRACKET };
            plans.push(Plan::Tap(missing(&[KeyCode::COMMAND, key], &global.keys)));
        }
        _ => {}
    }
}

fn on_left_down(global: &mut Global, x: i32, y: i32) -> bool {
    let chord = global.config.chord_action.clone();
    let Gesture::Right(right) = &mut global.gesture else {
        return false;
    };
    if right.promoted && chord != "none" && !right.chorded {
        right.chorded = true;
        right.chord_x = x;
        right.chord_y = y;
        return true;
    }
    false
}

fn on_left_up(global: &mut Global, plans: &mut Vec<Plan>, x: i32, y: i32) -> bool {
    let Some((chord_x, chord_y)) = (match &global.gesture {
        Gesture::Right(right) if right.chorded => Some((right.chord_x, right.chord_y)),
        _ => None,
    }) else {
        return false;
    };
    let moved = distance(chord_x, chord_y, x, y);
    if let Gesture::Right(right) = &mut global.gesture {
        right.chorded = false;
    }
    if moved <= global.config.drag_slop_px {
        let held = global.keys.clone();
        push_action(plans, &global.config.chord_action, &held);
        let detail = format!("Chord: {}.", action_label(&global.config.chord_action));
        note(global, "chord", 0, &detail);
        global.session.chords += 1;
    }
    true
}

fn on_middle_down(global: &mut Global, x: i32, y: i32) -> bool {
    if global.config.middle_action == "system" || !matches!(global.gesture, Gesture::Idle) {
        return false;
    }
    global.gesture = Gesture::Middle(MiddleGesture { x, y, dragging: false });
    true
}

fn on_middle_up(global: &mut Global, plans: &mut Vec<Plan>, x: i32, y: i32) -> bool {
    let Some((origin_x, origin_y, dragging)) = (match &global.gesture {
        Gesture::Middle(middle) => Some((middle.x, middle.y, middle.dragging)),
        _ => None,
    }) else {
        return false;
    };
    let moved = distance(origin_x, origin_y, x, y);
    global.gesture = Gesture::Idle;
    if dragging {
        plans.push(Plan::MiddleUp);
        return true;
    }
    if moved <= global.config.drag_slop_px {
        push_action(plans, &global.config.middle_action, &[]);
        let detail = format!("Middle click: {}.", action_label(&global.config.middle_action));
        note(global, "middle", 0, &detail);
    }
    true
}

fn on_squeeze_down(global: &mut Global, x: i32, y: i32) -> bool {
    if !squeeze_mapped(&global.config.squeeze_action) {
        return false;
    }
    if global.squeeze_at.is_none() {
        global.squeeze_at = Some((x, y));
    }
    true
}

fn on_squeeze_up(global: &mut Global, plans: &mut Vec<Plan>, x: i32, y: i32) -> bool {
    let Some((origin_x, origin_y)) = global.squeeze_at.take() else {
        return squeeze_mapped(&global.config.squeeze_action);
    };
    if distance(origin_x, origin_y, x, y) > global.config.drag_slop_px {
        return true;
    }
    let action = global.config.squeeze_action.clone();
    match action.as_str() {
        "none" => {}
        "back" => {
            plans.push(Plan::XDown(3));
            plans.push(Plan::XUp(3));
        }
        "forward" => {
            plans.push(Plan::XDown(4));
            plans.push(Plan::XUp(4));
        }
        other => push_action(plans, other, &[]),
    }
    let detail = format!("Side squeeze: {}.", squeeze_label(&action));
    note(global, "squeeze", 0, &detail);
    true
}

fn squeeze_label(name: &str) -> &str {
    match name {
        "none" => "ignored",
        "back" => "Back",
        "forward" => "Forward",
        other => action_label(other),
    }
}

fn take_reset(global: &mut Global) -> Vec<Plan> {
    if !global.reset {
        return Vec::new();
    }
    global.reset = false;
    global.pending_click_at = None;
    global.drop_right_up = false;
    global.squeeze_at = None;
    global.gesture = Gesture::Idle;
    let mut plans = release_keys(global);
    if SWITCH_TRIGGER.swap(0, Ordering::AcqRel) != 0 {
        plans.push(Plan::EndSwitch);
    }
    if global.synthetic_right {
        global.synthetic_right = false;
        plans.push(Plan::RightUp);
    }
    if global.session.last_kind == "hold" {
        note(global, "hold-end", 0, "Modifier released.");
    }
    plans
}

fn release_keys(global: &mut Global) -> Vec<Plan> {
    let plans = global.keys.iter().rev().copied().map(Plan::KeyUp).collect();
    global.keys.clear();
    global.session.modifier_down = false;
    plans
}

fn settle(global: &mut Global) {
    global.session.modifier_down = !global.keys.is_empty();
    let holding = matches!(&global.gesture, Gesture::Right(right) if !right.promoted && !right.dragging && !right.second_tap);
    let busy = global.reset
        || global.pending_click_at.is_some()
        || !global.keys.is_empty()
        || global.synthetic_right
        || !matches!(global.gesture, Gesture::Idle);
    BUSY.store(busy, Ordering::Release);
    TIMER_ON.store(holding || global.pending_click_at.is_some(), Ordering::Release);
}

fn note(global: &mut Global, kind: &str, duration: u32, detail: &str) {
    global.session.last_kind = kind.into();
    global.session.last_detail = detail.into();
    global.session.modifier_down = !global.keys.is_empty();
    global.outbox.push(PointerEvent {
        kind: kind.into(),
        duration_ms: duration,
        detail: detail.into(),
        modifier_down: global.session.modifier_down,
        clicks: global.session.clicks,
        holds: global.session.holds,
        doubles: global.session.doubles,
        chords: global.session.chords,
        drags: global.session.drags,
    });
}

fn needs_hook(config: &HookConfig) -> bool {
    config.enabled
        || config.natural_scroll
        || config.middle_action != "system"
        || squeeze_mapped(&config.squeeze_action)
        || key_chosen(&config.click_modifier)
        || scroll_chosen(config)
}

fn squeeze_mapped(action: &str) -> bool {
    !action.is_empty() && action != "system"
}

fn key_chosen(name: &str) -> bool {
    !name.is_empty() && name != "none"
}

fn scroll_chosen(config: &HookConfig) -> bool {
    key_chosen(&config.scroll_modifier) && (config.scroll_vertical != "none" || config.scroll_horizontal != "none")
}

#[derive(Default)]
struct Switcher {
    detector: TabDetector,
    choosing_window: bool,
    owns_primary: bool,
}

impl Switcher {
    fn step(&mut self, reverse: bool, hold: bool) {
        let tabs = if self.choosing_window {
            false
        } else {
            let Some(tabs) = self.detector.foreground_has_tabs() else { return };
            tabs
        };
        let keep = switch_chord(tabs, reverse, hold, read_physical(), |key, up| key_input(key, up));
        self.owns_primary |= keep;
        self.choosing_window = !tabs && hold;
    }

    fn finish(&mut self) {
        if self.owns_primary && PHYS.load(Ordering::Acquire) & key_bit(KeyCode::COMMAND) == 0 {
            key_input(KeyCode::COMMAND, true);
        }
        self.owns_primary = false;
        self.choosing_window = false;
    }
}

fn switch_chord(tabs: bool, reverse: bool, hold: bool, down: u32, mut emit: impl FnMut(u16, bool)) -> bool {
    let primary = if tabs { KeyCode::CONTROL } else { KeyCode::COMMAND };
    let group = if tabs { 2 } else { 8 };
    let required = group | u32::from(reverse);
    let held = |index: usize| down & (1 << index) != 0;
    let mut groups = 0;
    for (index, (_, kind)) in PHYS_KEYS.iter().enumerate() {
        if held(index) {
            groups |= kind;
        }
    }
    let press_primary = groups & group == 0;
    let press_shift = reverse && groups & 1 == 0;
    if press_primary {
        emit(primary, false);
    }
    for (index, &(key, kind)) in PHYS_KEYS.iter().enumerate() {
        if held(index) && required & kind == 0 {
            emit(key, true);
        }
    }
    if press_shift {
        emit(KeyCode::SHIFT, false);
    }
    emit(KeyCode::TAB, false);
    emit(KeyCode::TAB, true);
    if press_shift {
        emit(KeyCode::SHIFT, true);
    }
    let keep_primary = !tabs && hold && press_primary;
    if press_primary && !keep_primary {
        emit(primary, true);
    }
    for (index, &(key, kind)) in PHYS_KEYS.iter().enumerate() {
        if held(index) && required & kind == 0 {
            emit(key, false);
        }
    }
    keep_primary
}

fn perform(plans: &[Plan], switcher: &mut Switcher) {
    for plan in plans {
        match plan {
            Plan::Switch { reverse, hold } => switcher.step(*reverse, *hold),
            Plan::EndSwitch => switcher.finish(),
            Plan::KeyDown(key) => key_input(*key, false),
            Plan::KeyUp(key) => key_input(*key, true),
            Plan::RightDown => mouse_button(CGEventType::RightMouseDown, CGMouseButton::Right, 1),
            Plan::RightUp => mouse_button(CGEventType::RightMouseUp, CGMouseButton::Right, 1),
            Plan::MiddleDown => mouse_button(CGEventType::OtherMouseDown, CGMouseButton::Center, 2),
            Plan::MiddleUp => mouse_button(CGEventType::OtherMouseUp, CGMouseButton::Center, 2),
            Plan::XDown(button) => mouse_button(CGEventType::OtherMouseDown, CGMouseButton::Center, i64::from(*button)),
            Plan::XUp(button) => mouse_button(CGEventType::OtherMouseUp, CGMouseButton::Center, i64::from(*button)),
            Plan::Wheel(delta) => scroll(*delta, 0, current_flags()),
            Plan::HWheel(delta) => scroll(0, *delta, current_flags()),
            Plan::Zoom { delta, vertical } => {
                if *vertical {
                    scroll(*delta, 0, CGEventFlags::CGEventFlagCommand);
                } else {
                    scroll(0, *delta, CGEventFlags::CGEventFlagCommand);
                }
            }
            Plan::Volume(up) => post_volume(*up),
            Plan::MissionControl => show_task_view(),
            Plan::Tap(keys) => {
                for key in keys {
                    key_input(*key, false);
                }
                for key in keys.iter().rev() {
                    key_input(*key, true);
                }
            }
        }
    }
}

fn source() -> Option<CGEventSource> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok()
}

fn cursor() -> CGPoint {
    source()
        .and_then(|source| CGEvent::new(source).ok())
        .map(|event| event.location())
        .unwrap_or(CGPoint::new(0.0, 0.0))
}

fn mark(event: &CGEvent) {
    event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, MARK);
}

fn key_input(key: u16, up: bool) {
    if let Some(bit) = key_bit_opt(key) {
        if up {
            SYNTH.fetch_and(!bit, Ordering::AcqRel);
        } else {
            SYNTH.fetch_or(bit, Ordering::AcqRel);
        }
    }
    let Some(source) = source() else { return };
    if let Ok(event) = CGEvent::new_keyboard_event(source, key, !up) {
        event.set_flags(current_flags());
        mark(&event);
        event.post(CGEventTapLocation::HID);
    }
}

fn mouse_button(kind: CGEventType, button: CGMouseButton, number: i64) {
    let Some(source) = source() else { return };
    if let Ok(event) = CGEvent::new_mouse_event(source, kind, cursor(), button) {
        event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, number);
        mark(&event);
        event.post(CGEventTapLocation::HID);
    }
}

fn scroll(vertical: i32, horizontal: i32, flags: CGEventFlags) {
    let Some(source) = source() else { return };
    if let Ok(event) = CGEvent::new_scroll_event(source, ScrollEventUnit::LINE, 2, vertical, horizontal, 0) {
        event.set_flags(flags);
        mark(&event);
        event.post(CGEventTapLocation::HID);
    }
}

fn current_flags() -> CGEventFlags {
    let bits = PHYS.load(Ordering::Acquire) | SYNTH.load(Ordering::Acquire);
    let mut flags = CGEventFlags::empty();
    if bits & 0b0000_0011 != 0 {
        flags |= CGEventFlags::CGEventFlagShift;
    }
    if bits & 0b0000_1100 != 0 {
        flags |= CGEventFlags::CGEventFlagControl;
    }
    if bits & 0b0011_0000 != 0 {
        flags |= CGEventFlags::CGEventFlagAlternate;
    }
    if bits & 0b1100_0000 != 0 {
        flags |= CGEventFlags::CGEventFlagCommand;
    }
    flags
}

fn without_held(keys: &[u16], held: &[u16]) -> Vec<u16> {
    keys.iter().copied().filter(|key| !held.contains(key)).collect()
}

fn physical_down(key: u16) -> bool {
    unsafe { CGEventSourceKeyState(1, key) }
}

fn keys_down(name: &str) -> bool {
    click_held(click_kind(name))
}

fn click_kind(name: &str) -> u32 {
    match name {
        "shift" => 1,
        "ctrl" => 2,
        "alt" => 3,
        "win" => 4,
        "ctrlShift" => 5,
        "altShift" => 6,
        "ctrlAlt" => 7,
        _ => 0,
    }
}

const PHYS_KEYS: [(u16, u32); 8] = [
    (KeyCode::SHIFT, 1),
    (KeyCode::RIGHT_SHIFT, 1),
    (KeyCode::CONTROL, 2),
    (KeyCode::RIGHT_CONTROL, 2),
    (KeyCode::OPTION, 4),
    (KeyCode::RIGHT_OPTION, 4),
    (KeyCode::COMMAND, 8),
    (KeyCode::RIGHT_COMMAND, 8),
];

fn read_physical() -> u32 {
    let mut bits = 0;
    for (index, (key, _)) in PHYS_KEYS.iter().enumerate() {
        if physical_down(*key) {
            bits |= 1 << index;
        }
    }
    bits
}

fn click_held(kind: u32) -> bool {
    let bits = PHYS.load(Ordering::Acquire);
    let shift = bits & 0b0000_0011 != 0;
    let ctrl = bits & 0b0000_1100 != 0;
    let alt = bits & 0b0011_0000 != 0;
    let win = bits & 0b1100_0000 != 0;
    match kind {
        1 => shift,
        2 => ctrl,
        3 => alt,
        4 => win,
        5 => ctrl && shift,
        6 => alt && shift,
        7 => ctrl && alt,
        _ => false,
    }
}

fn held_click_keys(kind: u32) -> Vec<u16> {
    let bits = PHYS.load(Ordering::Acquire);
    let want = match kind {
        1 => 1,
        2 => 2,
        3 => 4,
        4 => 8,
        5 => 1 | 2,
        6 => 1 | 4,
        7 => 2 | 4,
        _ => 0,
    };
    PHYS_KEYS
        .iter()
        .enumerate()
        .filter(|(index, (_, group))| bits & (1 << index) != 0 && want & group != 0)
        .map(|(_, (key, _))| *key)
        .collect()
}

fn intercept_click(kind: CGEventType) -> bool {
    if matches!(kind, CGEventType::LeftMouseDown) {
        if !click_held(CLICK_KIND.load(Ordering::Acquire)) {
            return false;
        }
        if !SYNTH_RIGHT.swap(true, Ordering::AcqRel) {
            let keys = held_click_keys(CLICK_KIND.load(Ordering::Acquire));
            let mut plans = FAST.lock().unwrap_or_else(|error| error.into_inner());
            for key in &keys {
                plans.push(Plan::KeyUp(*key));
            }
            plans.push(Plan::RightDown);
            *RELEASED.lock().unwrap_or_else(|error| error.into_inner()) = keys;
        }
        return true;
    }
    if matches!(kind, CGEventType::LeftMouseUp) && SYNTH_RIGHT.swap(false, Ordering::AcqRel) {
        let mut plans = FAST.lock().unwrap_or_else(|error| error.into_inner());
        plans.push(Plan::RightUp);
        let released = std::mem::take(&mut *RELEASED.lock().unwrap_or_else(|error| error.into_inner()));
        for key in released {
            if PHYS.load(Ordering::Acquire) & key_bit(key) != 0 {
                plans.push(Plan::KeyDown(key));
            }
        }
        return true;
    }
    false
}

fn key_bit(key: u16) -> u32 {
    PHYS_KEYS
        .iter()
        .enumerate()
        .find(|(_, (code, _))| *code == key)
        .map(|(index, _)| 1 << index)
        .unwrap_or(0)
}

fn update_physical(kind: CGEventType, event: &CGEvent) {
    let key = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
    if let Some(bit) = key_bit_opt(key) {
        let down = if matches!(kind, CGEventType::FlagsChanged) {
            let flags = event.get_flags();
            match key {
                KeyCode::SHIFT | KeyCode::RIGHT_SHIFT => flags.contains(CGEventFlags::CGEventFlagShift),
                KeyCode::CONTROL | KeyCode::RIGHT_CONTROL => flags.contains(CGEventFlags::CGEventFlagControl),
                KeyCode::OPTION | KeyCode::RIGHT_OPTION => flags.contains(CGEventFlags::CGEventFlagAlternate),
                KeyCode::COMMAND | KeyCode::RIGHT_COMMAND => flags.contains(CGEventFlags::CGEventFlagCommand),
                _ => physical_down(key),
            }
        } else {
            matches!(kind, CGEventType::KeyDown)
        };
        if down {
            PHYS.fetch_or(bit, Ordering::AcqRel);
        } else {
            PHYS.fetch_and(!bit, Ordering::AcqRel);
        }
    }
    PHYS.store(read_physical(), Ordering::Release);
}

fn key_bit_opt(key: u16) -> Option<u32> {
    let bit = key_bit(key);
    if bit == 0 { None } else { Some(bit) }
}

fn missing(keys: &[u16], synthetic: &[u16]) -> Vec<u16> {
    keys.iter().copied().filter(|key| !synthetic.contains(key) && !physical_down(*key)).collect()
}

fn modifier_keys(name: &str) -> Vec<u16> {
    match name {
        "none" | "" => Vec::new(),
        "shift" => vec![KeyCode::SHIFT],
        "ctrl" => vec![KeyCode::CONTROL],
        "alt" => vec![KeyCode::OPTION],
        "win" => vec![KeyCode::COMMAND],
        "ctrlShift" => vec![KeyCode::CONTROL, KeyCode::SHIFT],
        "altShift" => vec![KeyCode::OPTION, KeyCode::SHIFT],
        "ctrlAlt" => vec![KeyCode::CONTROL, KeyCode::OPTION],
        _ => vec![KeyCode::CONTROL],
    }
}

fn modifier_label(name: &str) -> &str {
    match name {
        "shift" => "Shift",
        "ctrl" => "Control",
        "alt" => "Option",
        "win" => "Command",
        "ctrlShift" => "Control+Shift",
        "altShift" => "Option+Shift",
        "ctrlAlt" => "Control+Option",
        _ => "Control",
    }
}

fn action_label(name: &str) -> &str {
    match name {
        "copy" => "Copy",
        "paste" => "Paste",
        "undo" => "Undo",
        "redo" => "Redo",
        "newTab" => "New tab",
        "closeTab" => "Close tab",
        "taskView" => "Mission Control",
        "system" => "System",
        _ => "None",
    }
}

fn action_keys(name: &str) -> Option<Vec<u16>> {
    Some(match name {
        "copy" => vec![KeyCode::COMMAND, KeyCode::ANSI_C],
        "paste" => vec![KeyCode::COMMAND, KeyCode::ANSI_V],
        "undo" => vec![KeyCode::COMMAND, KeyCode::ANSI_Z],
        "redo" => vec![KeyCode::COMMAND, KeyCode::SHIFT, KeyCode::ANSI_Z],
        "newTab" => vec![KeyCode::COMMAND, KeyCode::ANSI_T],
        "closeTab" => vec![KeyCode::COMMAND, KeyCode::ANSI_W],
        _ => return None,
    })
}

fn push_action(plans: &mut Vec<Plan>, name: &str, held: &[u16]) {
    if name == "taskView" {
        plans.push(Plan::MissionControl);
        return;
    }
    if let Some(keys) = action_keys(name) {
        plans.push(Plan::Tap(without_held(&keys, held)));
    }
}

fn scroll_delta(event: &CGEvent, horizontal: bool) -> i32 {
    let (line_field, point_field, fixed_field, accum) = if horizontal {
        (
            EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_2,
            EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_2,
            EventField::SCROLL_WHEEL_EVENT_FIXED_POINT_DELTA_AXIS_2,
            &WHEEL_H,
        )
    } else {
        (
            EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_1,
            EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1,
            EventField::SCROLL_WHEEL_EVENT_FIXED_POINT_DELTA_AXIS_1,
            &WHEEL_V,
        )
    };
    let line = event.get_integer_value_field(line_field) as i32;
    if line != 0 {
        accum.store(0, Ordering::Release);
        return line;
    }
    let mut point = event.get_integer_value_field(point_field) as i32;
    if point == 0 {
        let fixed = event.get_double_value_field(fixed_field);
        if fixed != 0.0 {
            point = if fixed > 0.0 { 1 } else { -1 };
            let scaled = (fixed.abs() * 10.0).round() as i32;
            if scaled > 1 {
                point *= scaled;
            }
        }
    }
    if point == 0 {
        return 0;
    }
    let next = accum.fetch_add(point, Ordering::AcqRel) + point;
    if next.abs() < 10 {
        return 0;
    }
    let steps = next / 10;
    accum.store(next - steps * 10, Ordering::Release);
    steps
}

fn show_task_view() {
    let _ = std::process::Command::new("/usr/bin/open")
        .args(["-b", "com.apple.exposelauncher"])
        .spawn();
}

fn post_volume(up: bool) {
    unsafe {
        dispatch_async_f(dispatch_main_queue(), std::ptr::null_mut(), if up { volume_up_main } else { volume_down_main });
    }
}

fn dispatch_main_queue() -> *mut c_void {
    unsafe { &_dispatch_main_q as *const c_void as *mut c_void }
}

extern "C" fn volume_up_main(_: *mut c_void) {
    post_volume_key(0, true);
    post_volume_key(0, false);
}

extern "C" fn volume_down_main(_: *mut c_void) {
    post_volume_key(1, true);
    post_volume_key(1, false);
}

fn post_volume_key(key: i32, down: bool) {
    unsafe {
        let class = objc_getClass(c"NSEvent".as_ptr());
        if class.is_null() {
            return;
        }
        let flags: u64 = if down { 0xa00 } else { 0xb00 };
        let data1: isize = ((key as isize) << 16) | (((if down { 0xa } else { 0xb }) as isize) << 8);
        let event = objc_system_event(class, sel_registerName(c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:".as_ptr()), 14, 0.0, 0.0, flags, 0.0, 0, std::ptr::null_mut(), 8, data1, -1);
        if event.is_null() {
            return;
        }
        let cg = objc_msg_send_id(event, sel_registerName(c"CGEvent".as_ptr()));
        if !cg.is_null() {
            CGEventPost(2, cg);
        }
    }
}

fn on_hid_squeeze(down: bool) {
    if !SQUEEZE.load(Ordering::Acquire) {
        return;
    }
    let point = cursor();
    let x = point.x as i32;
    let y = point.y as i32;
    let mut global = lock();
    let noted = global.outbox.len();
    let mut plans = take_reset(&mut global);
    let swallow = if down {
        on_squeeze_down(&mut global, x, y)
    } else {
        on_squeeze_up(&mut global, &mut plans, x, y)
    };
    let _ = swallow;
    settle(&mut global);
    let flush = !plans.is_empty() || global.outbox.len() != noted;
    if flush {
        global.queued.extend(plans);
    }
    drop(global);
    if flush {
        flush_now();
    }
}

fn a1152_device(device: *const c_void) -> bool {
    if device.is_null() {
        return false;
    }
    unsafe {
        let vendor = hid_prop(device, "VendorID");
        let product = hid_prop(device, "ProductID");
        if vendor == 0x05AC && product == 0x0304 {
            return true;
        }
        hid_name(device).to_ascii_lowercase().contains("apple optical usb mouse")
    }
}

extern "C" fn mouse_hid_callback(_: *mut c_void, _: i32, _: *mut c_void, value: *mut c_void) {
    if value.is_null() {
        return;
    }
    unsafe {
        let element = IOHIDValueGetElement(value);
        if element.is_null() || IOHIDElementGetUsagePage(element) != 0x09 {
            return;
        }
        let usage = IOHIDElementGetUsage(element);
        if !(1..=4).contains(&usage) {
            return;
        }
        let device = IOHIDElementGetDevice(element);
        if !a1152_device(device) {
            return;
        }
        let down = IOHIDValueGetIntegerValue(value) != 0;
        apply_hid_button(usage, down);
    }
}

fn apply_hid_button(usage: u32, down: bool) {
    match usage {
        1 => HID_LEFT.store(down, Ordering::Release),
        2 => HID_RIGHT.store(down, Ordering::Release),
        3 => HID_MIDDLE.store(down, Ordering::Release),
        4 => {
            let was = LIVE_SQUEEZE.swap(down, Ordering::AcqRel);
            if was != down {
                on_hid_squeeze(down);
            }
        }
        _ => {}
    }
}

fn apply_hid_report(report: &[u8]) {
    let buttons = if report.len() > 6 { report[1] } else { report[0] };
    apply_hid_button(1, buttons & 0x01 != 0);
    apply_hid_button(2, buttons & 0x02 != 0);
    apply_hid_button(3, buttons & 0x04 != 0);
    apply_hid_button(4, buttons & 0x08 != 0);
}

fn hid_report_buffer() -> *mut u8 {
    let existing = HID_REPORT.load(Ordering::Acquire);
    if existing != 0 {
        return existing as *mut u8;
    }
    let leaked = Box::into_raw(Box::new([0u8; 32])) as *mut u8;
    match HID_REPORT.compare_exchange(0, leaked as usize, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => leaked,
        Err(winner) => {
            unsafe { drop(Box::from_raw(leaked as *mut [u8; 32])) };
            winner as *mut u8
        }
    }
}

extern "C" fn mouse_report_callback(_: *mut c_void, _: i32, _: *mut c_void, _: u32, _: u32, report: *mut u8, length: isize) {
    if report.is_null() || length <= 0 {
        return;
    }
    let bytes = unsafe { std::slice::from_raw_parts(report, length as usize) };
    apply_hid_report(bytes);
}

extern "C" fn mouse_matched(_: *mut c_void, _: i32, _: *mut c_void, device: *mut c_void) {
    if !a1152_device(device) {
        return;
    }
    let run_loop = HID_RUNLOOP.load(Ordering::Acquire);
    if run_loop == 0 {
        return;
    }
    unsafe {
        IOHIDDeviceRegisterInputReportCallback(device, hid_report_buffer(), 32, mouse_report_callback, std::ptr::null_mut());
        IOHIDDeviceScheduleWithRunLoop(device, run_loop as core_foundation::runloop::CFRunLoopRef, kCFRunLoopCommonModes);
    }
}

fn install_squeeze_hid(run_loop: &CFRunLoop) {
    if HID_MANAGER.load(Ordering::Acquire) != 0 {
        return;
    }
    unsafe {
        let manager = IOHIDManagerCreate(std::ptr::null(), 0);
        if manager.is_null() {
            return;
        }
        HID_RUNLOOP.store(run_loop.as_concrete_TypeRef() as usize, Ordering::Release);
        IOHIDManagerSetDeviceMatching(manager, std::ptr::null());
        IOHIDManagerRegisterDeviceMatchingCallback(manager, mouse_matched, std::ptr::null_mut());
        IOHIDManagerRegisterInputValueCallback(manager, mouse_hid_callback, std::ptr::null_mut());
        IOHIDManagerScheduleWithRunLoop(manager, run_loop.as_concrete_TypeRef(), kCFRunLoopCommonModes);
        if IOHIDManagerOpen(manager, 0) != 0 {
            IOHIDManagerUnscheduleFromRunLoop(manager, run_loop.as_concrete_TypeRef(), kCFRunLoopCommonModes);
            CFRelease(manager as _);
            return;
        }
        HID_MANAGER.store(manager as usize, Ordering::Release);
        attach_a1152_reports(manager);
    }
}

fn attach_a1152_reports(manager: *mut c_void) {
    unsafe {
        let devices = IOHIDManagerCopyDevices(manager);
        if devices.is_null() {
            return;
        }
        let count = CFSetGetCount(devices);
        if count > 0 {
            let mut list = vec![std::ptr::null(); count as usize];
            CFSetGetValues(devices, list.as_mut_ptr());
            for device in list {
                mouse_matched(std::ptr::null_mut(), 0, std::ptr::null_mut(), device as *mut c_void);
            }
        }
        CFRelease(devices);
    }
}

fn button_map_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(std::path::PathBuf::from(home).join("Library/Application Support/com.northeasternsoftware.a1152/a1152-button-map"))
}

fn read_button_map() -> Option<[i32; 4]> {
    let mut found = None;
    for_each_apple_mouse(|service| {
        if found.is_some() {
            return;
        }
        let mut map = [0; 4];
        for (index, key) in ["Button1", "Button2", "Button3", "Button4"].iter().enumerate() {
            map[index] = mouse_property(service, key).unwrap_or(if index == 0 { 1 } else { 0 });
        }
        found = Some(map);
    });
    found
}

fn write_button_map(map: [i32; 4]) {
    for_each_apple_mouse(|service| {
        for (index, key) in ["Button1", "Button2", "Button3", "Button4"].iter().enumerate() {
            set_mouse_property(service, key, map[index]);
        }
    });
}

fn save_button_map(map: [i32; 4]) {
    let Some(path) = button_map_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = format!("{} {} {} {}\n", map[0], map[1], map[2], map[3]);
    let _ = std::fs::write(path, text);
}

fn load_button_map() -> Option<[i32; 4]> {
    let text = std::fs::read_to_string(button_map_path()?).ok()?;
    let mut map = [0; 4];
    for (index, part) in text.split_whitespace().enumerate() {
        if index >= 4 {
            break;
        }
        map[index] = part.parse().ok()?;
    }
    Some(map)
}

fn clear_button_map() {
    if let Some(path) = button_map_path() {
        let _ = std::fs::remove_file(path);
    }
}

fn hold_raw_buttons() {
    if RAW_BUTTONS.load(Ordering::Acquire) {
        return;
    }
    if let Some(saved) = load_button_map() {
        if read_button_map() == Some(IDENTITY_BUTTONS) {
            write_button_map(saved);
        }
        clear_button_map();
    }
    let Some(saved) = read_button_map() else { return };
    for (index, value) in saved.iter().enumerate() {
        SAVED_BUTTONS[index].store(*value, Ordering::Release);
    }
    save_button_map(saved);
    write_button_map(IDENTITY_BUTTONS);
    RAW_BUTTONS.store(true, Ordering::Release);
}

fn keep_raw_buttons() {
    if !RAW_BUTTONS.load(Ordering::Acquire) {
        hold_raw_buttons();
        return;
    }
    let Some(current) = read_button_map() else { return };
    if current == IDENTITY_BUTTONS {
        return;
    }
    for (index, value) in current.iter().enumerate() {
        SAVED_BUTTONS[index].store(*value, Ordering::Release);
    }
    save_button_map(current);
    write_button_map(IDENTITY_BUTTONS);
}

fn release_raw_buttons() {
    if !RAW_BUTTONS.swap(false, Ordering::AcqRel) {
        if let Some(saved) = load_button_map() {
            write_button_map(saved);
            clear_button_map();
        }
        return;
    }
    let saved = [
        SAVED_BUTTONS[0].load(Ordering::Acquire),
        SAVED_BUTTONS[1].load(Ordering::Acquire),
        SAVED_BUTTONS[2].load(Ordering::Acquire),
        SAVED_BUTTONS[3].load(Ordering::Acquire),
    ];
    write_button_map(saved);
    clear_button_map();
}

fn raw_button_index(kind: CGEventType, button: i32) -> Option<usize> {
    match kind {
        CGEventType::LeftMouseDown | CGEventType::LeftMouseUp | CGEventType::LeftMouseDragged => Some(0),
        CGEventType::RightMouseDown | CGEventType::RightMouseUp | CGEventType::RightMouseDragged => Some(1),
        CGEventType::OtherMouseDown | CGEventType::OtherMouseUp | CGEventType::OtherMouseDragged if button == 2 => Some(2),
        CGEventType::OtherMouseDown | CGEventType::OtherMouseUp | CGEventType::OtherMouseDragged if button >= 3 => Some(3),
        _ => None,
    }
}

fn mapped_button_event(kind: CGEventType, mapping: i32) -> Option<(CGEventType, i32)> {
    let phase = match kind {
        CGEventType::LeftMouseDown | CGEventType::RightMouseDown | CGEventType::OtherMouseDown => 0,
        CGEventType::LeftMouseUp | CGEventType::RightMouseUp | CGEventType::OtherMouseUp => 1,
        CGEventType::LeftMouseDragged | CGEventType::RightMouseDragged | CGEventType::OtherMouseDragged => 2,
        _ => return None,
    };
    match mapping {
        1 => Some((
            [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp, CGEventType::LeftMouseDragged][phase],
            0,
        )),
        2 => Some((
            [CGEventType::RightMouseDown, CGEventType::RightMouseUp, CGEventType::RightMouseDragged][phase],
            1,
        )),
        value if value >= 3 => Some((
            [CGEventType::OtherMouseDown, CGEventType::OtherMouseUp, CGEventType::OtherMouseDragged][phase],
            value - 1,
        )),
        _ => None,
    }
}

fn remap_raw_button(kind: &mut CGEventType, button: &mut i32, event: &CGEvent, x: i32, y: i32) -> Option<CallbackResult> {
    let index = raw_button_index(*kind, *button)?;
    let mapping = SAVED_BUTTONS[index].load(Ordering::Acquire);
    if mapping == index as i32 + 1 {
        return None;
    }
    if mapping <= 0 {
        if index >= 2 {
            if let Some((_, flush)) = on_pointer(*kind, *button, x, y, 0, 0, now_ms()) {
                if flush {
                    flush_now();
                }
            }
        }
        return Some(CallbackResult::Drop);
    }
    let (mapped_kind, mapped_button) = mapped_button_event(*kind, mapping)?;
    event.set_type(mapped_kind);
    event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, mapped_button as i64);
    *kind = mapped_kind;
    *button = mapped_button;
    None
}

fn stop_squeeze_hid() {
    release_raw_buttons();
    let manager = HID_MANAGER.swap(0, Ordering::AcqRel);
    if manager == 0 {
        return;
    }
    unsafe {
        IOHIDManagerClose(manager as *mut c_void, 0);
        CFRelease(manager as _);
    }
    HID_LEFT.store(false, Ordering::Release);
    HID_RIGHT.store(false, Ordering::Release);
    HID_MIDDLE.store(false, Ordering::Release);
    LIVE_SQUEEZE.store(false, Ordering::Release);
}

unsafe fn hid_prop(device: *const c_void, key: &str) -> i32 {
    let key = core_foundation::string::CFString::new(key);
    let value = IOHIDDeviceGetProperty(device, key.as_concrete_TypeRef());
    if value.is_null() {
        return 0;
    }
    core_foundation::base::CFType::wrap_under_get_rule(value)
        .downcast::<core_foundation::number::CFNumber>()
        .and_then(|number| number.to_i32())
        .unwrap_or(0)
}

unsafe fn hid_name(device: *const c_void) -> String {
    let key = core_foundation::string::CFString::new("Product");
    let value = IOHIDDeviceGetProperty(device, key.as_concrete_TypeRef());
    if value.is_null() {
        return String::new();
    }
    core_foundation::string::CFString::wrap_under_get_rule(value as _).to_string()
}

fn distance(x0: i32, y0: i32, x1: i32, y1: i32) -> i32 {
    let dx = (x0 - x1) as f64;
    let dy = (y0 - y1) as f64;
    (dx * dx + dy * dy).sqrt() as i32
}

fn elapsed(now: u32, then: u32) -> u32 {
    now.wrapping_sub(then)
}

fn due(now: u32, at: u32) -> bool {
    now.wrapping_sub(at) < 0x8000_0000
}

fn install_tap(current: &CFRunLoop) -> Result<CGEventTap<'static>, ()> {
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        vec![
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGEventType::MouseMoved,
            CGEventType::LeftMouseDragged,
            CGEventType::RightMouseDragged,
            CGEventType::OtherMouseDragged,
            CGEventType::ScrollWheel,
            CGEventType::FlagsChanged,
            CGEventType::KeyDown,
            CGEventType::KeyUp,
        ],
        |_proxy, kind, event| tap_callback(kind, event),
    )?;
    unsafe {
        if let Ok(source) = tap.mach_port().create_runloop_source(0) {
            current.add_source(&source, kCFRunLoopCommonModes);
        }
    }
    tap.enable();
    TAP_PORT.store(tap.mach_port().as_concrete_TypeRef() as usize, Ordering::Release);
    let mut global = lock();
    global.session.hook_error.clear();
    if global.session.last_detail == "The pointer tap did not install." {
        global.session.last_detail = "Modifier is disarmed.".into();
    }
    Ok(tap)
}

fn read_permissions() -> Permissions {
    unsafe {
        Permissions {
            accessibility: AXIsProcessTrusted(),
            input_monitoring: CGPreflightListenEventAccess(),
            event_posting: CGPreflightPostEventAccess(),
            tap_installed: TAP_PORT.load(Ordering::Acquire) != 0,
            accessibility_pane: accessibility_pane_name().into(),
            input_pane: "Input Monitoring".into(),
            app_path: running_app_path(),
        }
    }
}

fn running_app_path() -> String {
    let Ok(exe) = std::env::current_exe() else { return String::new() };
    exe.ancestors()
        .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("app"))
        .unwrap_or(exe.as_path())
        .display()
        .to_string()
}

fn accessibility_pane_name() -> &'static str {
    static NAME: OnceLock<&'static str> = OnceLock::new();
    NAME.get_or_init(|| {
        let version = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .unwrap_or_default();
        let mut parts = version.trim().split('.');
        let major = parts.next().and_then(|part| part.parse::<u32>().ok()).unwrap_or(0);
        let minor = parts.next().and_then(|part| part.parse::<u32>().ok()).unwrap_or(0);
        if major > 27 || (major == 27 && minor >= 3) {
            "System & App Protection Override"
        } else if major >= 27 {
            "Device Control and Data Access"
        } else {
            "Accessibility"
        }
    })
}

fn permissions_ready() -> bool {
    let permissions = read_permissions();
    permissions.accessibility && permissions.input_monitoring && permissions.event_posting
}

pub fn guide_permission(step: &str) -> Result<(), String> {
    match step {
        "accessibility" => {
            prompt_accessibility();
            open_privacy_pane("Privacy_Accessibility")
        }
        "inputMonitoring" => {
            unsafe {
                let _ = CGRequestListenEventAccess();
            }
            open_privacy_pane("Privacy_ListenEvent")
        }
        "eventPosting" => {
            unsafe {
                let _ = CGRequestPostEventAccess();
            }
            open_privacy_pane("Privacy_Accessibility")
        }
        "check" => Ok(()),
        other => Err(format!("Unknown permission step: {other}")),
    }
}

pub fn relaunch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let bundle = exe
        .ancestors()
        .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("app"))
        .ok_or_else(|| "Quit A1152 Mouse Performance and open it again.".to_string())?;
    std::process::Command::new("open")
        .arg("-n")
        .arg(bundle)
        .spawn()
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn prompt_accessibility() {
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;
    let key = CFString::new("AXTrustedCheckOptionPrompt");
    let value = CFBoolean::true_value();
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), value.as_CFType())]);
    unsafe {
        let _ = AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef() as *const _);
    }
}

fn open_privacy_pane(anchor: &str) -> Result<(), String> {
    let modern = format!("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?{anchor}");
    let legacy = format!("x-apple.systempreferences:com.apple.preference.security?{anchor}");
    let opened = std::process::Command::new("open").arg(&modern).status().map_err(|error| error.to_string())?;
    if opened.success() {
        return Ok(());
    }
    let fallback = std::process::Command::new("open").arg(&legacy).status().map_err(|error| error.to_string())?;
    if fallback.success() {
        Ok(())
    } else {
        Err("Open System Settings → Privacy & Security and turn on A1152 Mouse Performance.".into())
    }
}

fn permission_message() -> String {
    let permissions = read_permissions();
    let mut missing = Vec::new();
    if !permissions.accessibility {
        missing.push(permissions.accessibility_pane.as_str());
    }
    if !permissions.input_monitoring {
        missing.push("Input Monitoring");
    }
    if !permissions.event_posting {
        missing.push("event posting");
    }
    if missing.is_empty() {
        "The pointer tap did not install. Reopen A1152 Mouse Performance after turning the permissions on.".into()
    } else {
        format!(
            "This copy is still blocked. If a switch is already on, turn it off and on, then reopen the app. Missing: {}.",
            missing.join(", ")
        )
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestPostEventAccess() -> bool;
    fn CGEventTapEnable(tap: *mut std::ffi::c_void, enable: bool);
    fn CGEventPost(tap: u32, event: *mut c_void);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDManagerCreate(allocator: *const c_void, options: u32) -> *mut c_void;
    fn IOHIDManagerSetDeviceMatching(manager: *mut c_void, matching: *const c_void);
    fn IOHIDManagerRegisterInputValueCallback(manager: *mut c_void, callback: extern "C" fn(*mut c_void, i32, *mut c_void, *mut c_void), context: *mut c_void);
    fn IOHIDManagerScheduleWithRunLoop(manager: *mut c_void, run_loop: core_foundation::runloop::CFRunLoopRef, mode: core_foundation::string::CFStringRef);
    fn IOHIDManagerUnscheduleFromRunLoop(manager: *mut c_void, run_loop: core_foundation::runloop::CFRunLoopRef, mode: core_foundation::string::CFStringRef);
    fn IOHIDManagerOpen(manager: *mut c_void, options: u32) -> i32;
    fn IOHIDManagerClose(manager: *mut c_void, options: u32) -> i32;
    fn IOHIDValueGetElement(value: *mut c_void) -> *mut c_void;
    fn IOHIDValueGetIntegerValue(value: *mut c_void) -> isize;
    fn IOHIDElementGetUsagePage(element: *mut c_void) -> u32;
    fn IOHIDElementGetUsage(element: *mut c_void) -> u32;
    fn IOHIDElementGetDevice(element: *mut c_void) -> *mut c_void;
    fn IOHIDDeviceGetProperty(device: *const c_void, key: core_foundation::string::CFStringRef) -> core_foundation::base::CFTypeRef;
    fn IOHIDManagerCopyDevices(manager: *mut c_void) -> *const c_void;
    fn IOHIDManagerRegisterDeviceMatchingCallback(manager: *mut c_void, callback: extern "C" fn(*mut c_void, i32, *mut c_void, *mut c_void), context: *mut c_void);
    fn IOHIDDeviceRegisterInputReportCallback(device: *mut c_void, report: *mut u8, report_length: isize, callback: extern "C" fn(*mut c_void, i32, *mut c_void, u32, u32, *mut u8, isize), context: *mut c_void);
    fn IOHIDDeviceScheduleWithRunLoop(device: *mut c_void, run_loop: core_foundation::runloop::CFRunLoopRef, mode: core_foundation::string::CFStringRef);
    fn IOServiceMatching(name: *const std::os::raw::c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(main_port: u32, matching: *mut c_void, existing: *mut u32) -> i32;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IORegistryEntrySetCFProperty(entry: u32, key: core_foundation::string::CFStringRef, value: core_foundation::base::CFTypeRef) -> i32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: core_foundation::string::CFStringRef,
        allocator: *const c_void,
        options: u32,
    ) -> core_foundation::base::CFTypeRef;
}

fn for_each_apple_mouse(mut visit: impl FnMut(u32)) {
    unsafe {
        let matching = IOServiceMatching(c"AppleHIDMouse".as_ptr());
        if matching.is_null() {
            return;
        }
        let mut iterator = 0u32;
        if IOServiceGetMatchingServices(0, matching, &mut iterator) != 0 {
            return;
        }
        loop {
            let service = IOIteratorNext(iterator);
            if service == 0 {
                break;
            }
            visit(service);
            IOObjectRelease(service);
        }
        IOObjectRelease(iterator);
    }
}

fn mouse_property(service: u32, key: &str) -> Option<i32> {
    unsafe {
        let key = core_foundation::string::CFString::new(key);
        let value = IORegistryEntryCreateCFProperty(service, key.as_concrete_TypeRef(), std::ptr::null(), 0);
        if value.is_null() {
            return None;
        }
        core_foundation::base::CFType::wrap_under_create_rule(value)
            .downcast::<core_foundation::number::CFNumber>()
            .and_then(|number| number.to_i32())
    }
}

fn set_mouse_property(service: u32, key: &str, value: i32) {
    unsafe {
        let key = core_foundation::string::CFString::new(key);
        let number = core_foundation::number::CFNumber::from(value);
        IORegistryEntrySetCFProperty(service, key.as_concrete_TypeRef(), number.as_CFTypeRef());
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFSetGetCount(set: *const c_void) -> isize;
    fn CFSetGetValues(set: *const c_void, values: *mut *const c_void);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const i8) -> *mut c_void;
    fn sel_registerName(name: *const i8) -> *mut c_void;
    fn objc_msgSend();
}

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *mut c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

unsafe fn objc_msg_send_id(receiver: *mut c_void, sel: *mut c_void) -> *mut c_void {
    let send: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel)
}

unsafe fn objc_system_event(
    receiver: *mut c_void,
    sel: *mut c_void,
    kind: u64,
    x: f64,
    y: f64,
    flags: u64,
    timestamp: f64,
    window: isize,
    context: *mut c_void,
    subtype: i16,
    data1: isize,
    data2: isize,
) -> *mut c_void {
    let send: unsafe extern "C" fn(*mut c_void, *mut c_void, u64, f64, f64, u64, f64, isize, *mut c_void, i16, isize, isize) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel, kind, x, y, flags, timestamp, window, context, subtype, data1, data2)
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const std::ffi::c_void) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_button_map_turns_a_right_click_back_into_the_primary_click() {
        assert_eq!(raw_button_index(CGEventType::RightMouseDown, 1), Some(1));
        let right = mapped_button_event(CGEventType::RightMouseDown, 1).expect("right maps to primary");
        assert!(matches!(right.0, CGEventType::LeftMouseDown));
        assert_eq!(right.1, 0);
        let ball = mapped_button_event(CGEventType::OtherMouseUp, 3).expect("ball maps to button 3");
        assert!(matches!(ball.0, CGEventType::OtherMouseUp));
        assert_eq!(ball.1, 2);
        assert!(mapped_button_event(CGEventType::OtherMouseDown, 0).is_none());
    }

    #[test]
    fn hid_report_keeps_right_ball_and_squeeze_separate() {
        apply_hid_report(&[0b0000_0010, 0, 0, 0, 0, 0]);
        assert!(!HID_LEFT.load(Ordering::Acquire));
        assert!(HID_RIGHT.load(Ordering::Acquire));
        apply_hid_report(&[0b0000_1100, 0, 0, 0, 0, 0]);
        assert!(HID_MIDDLE.load(Ordering::Acquire));
        assert!(LIVE_SQUEEZE.load(Ordering::Acquire));
        apply_hid_report(&[0, 5, 0, 0, 0, 0]);
        assert!(!HID_LEFT.load(Ordering::Acquire));
        assert!(!HID_RIGHT.load(Ordering::Acquire));
        assert!(!HID_MIDDLE.load(Ordering::Acquire));
        assert!(!LIVE_SQUEEZE.load(Ordering::Acquire));
    }

    #[test]
    fn switch_chords_isolate_the_shortcut_and_restore_both_sides() {
        for tabs in [false, true] {
            for reverse in [false, true] {
                for initial in 0..256 {
                    let mut down = initial;
                    let mut tabs_sent = 0;
                    let keep = switch_chord(tabs, reverse, true, initial, |key, up| {
                        if key == KeyCode::TAB {
                            if !up {
                                tabs_sent += 1;
                            }
                            assert_eq!(down & 3 != 0, reverse);
                            assert_eq!(down & 12 != 0, tabs);
                            assert_eq!(down & 192 != 0, !tabs);
                        } else {
                            let bit = if key == KeyCode::SHIFT { 1 } else { key_bit(key) };
                            if up {
                                down &= !bit;
                            } else {
                                down |= bit;
                            }
                        }
                    });
                    assert_eq!(tabs_sent, 1);
                    assert_eq!(keep, !tabs && initial & 192 == 0);
                    if keep {
                        down &= !key_bit(KeyCode::COMMAND);
                    }
                    assert_eq!(down, initial);
                }
            }
        }
    }
}
