use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MOUSEINPUT, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, VIRTUAL_KEY, VK_C, VK_CONTROL, VK_LWIN, VK_MENU, VK_SHIFT, VK_T, VK_TAB, VK_V,
    VK_VOLUME_DOWN, GetAsyncKeyState, VK_VOLUME_UP, VK_W, VK_Y, VK_Z, VK_LEFT, VK_RIGHT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KillTimer, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSLLHOOKSTRUCT, MSG, PM_NOREMOVE, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
    WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON2,
};

use crate::profile::Profile;
use crate::tab_target::TabDetector;

const MARK: usize = 0xA1152;
const WM_RBUTTONDBLCLK: u32 = 0x0206;
const WM_APP_PERFORM: u32 = WM_APP + 1;
const WM_APP_RECONFIG: u32 = WM_APP + 2;
const WM_APP_END_SWITCH: u32 = WM_APP + 3;

static ENABLED: AtomicBool = AtomicBool::new(false);
static NATURAL: AtomicBool = AtomicBool::new(false);
static MIDDLE: AtomicBool = AtomicBool::new(false);
static SQUEEZE: AtomicBool = AtomicBool::new(false);
static CLICK: AtomicBool = AtomicBool::new(false);
static CLICK_KIND: AtomicU32 = AtomicU32::new(0);
static PHYS: AtomicU32 = AtomicU32::new(0);
static SYNTH_RIGHT: AtomicBool = AtomicBool::new(false);
static SCROLL: AtomicBool = AtomicBool::new(false);
static SWITCH_TRIGGER: AtomicU32 = AtomicU32::new(0);
static FAST: Mutex<Vec<Plan>> = Mutex::new(Vec::new());
static RELEASED: Mutex<Vec<u16>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);
static TIMER_ON: AtomicBool = AtomicBool::new(false);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
static HOOK: Mutex<Global> = Mutex::new(Global::empty());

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

// The hook writes deadlines without blocking on the UI thread. A short click can
// start and finish between two 40 ms polls, so keep it lit briefly after release.
const PULSE_MS: u64 = 180;
const WATCH_MS: u64 = 1000;

#[derive(Default)]
struct LiveInput {
    left: AtomicU64,
    right: AtomicU64,
    middle: AtomicU64,
    side: [AtomicU64; 2],
    scroll: AtomicU64,
    watch_until: AtomicU64,
    reports: AtomicU32,
    sample_start: AtomicU64,
    hz: AtomicU32,
}

static LIVE: std::sync::LazyLock<LiveInput> = std::sync::LazyLock::new(LiveInput::default);

impl LiveInput {
    fn record(&self, message: u32, data: u32, now: u64) {
        self.reports.fetch_add(1, Ordering::Relaxed);
        let (button, down) = match message {
            WM_LBUTTONDOWN | WM_LBUTTONUP => (&self.left, message == WM_LBUTTONDOWN),
            WM_RBUTTONDOWN | WM_RBUTTONUP => (&self.right, message == WM_RBUTTONDOWN),
            WM_MBUTTONDOWN | WM_MBUTTONUP => (&self.middle, message == WM_MBUTTONDOWN),
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let second = (data >> 16) as u16 == XBUTTON2;
                (&self.side[usize::from(second)], message == WM_XBUTTONDOWN)
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => (&self.scroll, false),
            _ => return,
        };
        button.store(if down { u64::MAX } else { now + PULSE_MS }, Ordering::Relaxed);
    }

    fn clear_buttons(&self) {
        for button in [&self.left, &self.right, &self.middle, &self.side[0], &self.side[1], &self.scroll] {
            button.store(0, Ordering::Relaxed);
        }
    }

    fn snapshot(&self, now: u64) -> MouseLive {
        let start = self.sample_start.load(Ordering::Relaxed);
        let elapsed = now.saturating_sub(start);
        if start == 0 || elapsed >= 1000 {
            let reports = self.reports.swap(0, Ordering::Relaxed);
            let hz = if start == 0 || elapsed > 2 * WATCH_MS { 0 } else { u64::from(reports) * 1000 / elapsed };
            self.hz.store(hz as u32, Ordering::Relaxed);
            self.sample_start.store(now, Ordering::Relaxed);
        }
        let active = |button: &AtomicU64| button.load(Ordering::Relaxed) > now;
        MouseLive {
            left: active(&self.left),
            right: active(&self.right),
            middle: active(&self.middle),
            squeeze: self.side.iter().any(active),
            scroll: active(&self.scroll),
            // WH_MOUSE_LL reports physical Windows events, not device-specific HID data.
            hid: false,
            measured_hz: self.hz.load(Ordering::Relaxed),
        }
    }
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
    pub squeeze_hold_ms: u32,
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
            squeeze_hold_ms: profile.productivity.squeeze_hold_ms,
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
    squeeze_down_at: Option<u32>,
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
                squeeze_hold_ms: 0,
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
            squeeze_down_at: None,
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
            },
            outbox: Vec::new(),
            queued: Vec::new(),
        }
    }
}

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
    thread_id: u32,
}

impl Hook {
    pub fn start(app: AppHandle) -> Self {
        let (ready_tx, ready_rx) = mpsc::channel();
        let (outbound_tx, outbound_rx) = mpsc::channel();
        let worker_app = app.clone();
        let worker = thread::Builder::new()
            .name("a1152-input".into())
            .spawn(move || input_thread(worker_app, outbound_rx))
            .expect("input thread");
        let thread = thread::Builder::new()
            .name("a1152-hook".into())
            .spawn(move || hook_thread(ready_tx, outbound_tx))
            .expect("hook thread");
        let thread_id = ready_rx.recv_timeout(Duration::from_secs(2)).unwrap_or(0);
        Self { thread: Mutex::new(Some(thread)), worker: Mutex::new(Some(worker)), thread_id }
    }

    pub fn configure(&self, config: HookConfig) {
        ENABLED.store(config.enabled, Ordering::Release);
        NATURAL.store(config.natural_scroll, Ordering::Release);
        MIDDLE.store(config.middle_action != "system", Ordering::Release);
        SQUEEZE.store(needs_hook(&config), Ordering::Release);
        CLICK.store(key_chosen(&config.click_modifier), Ordering::Release);
        CLICK_KIND.store(click_kind(&config.click_modifier), Ordering::Release);
        SCROLL.store(scroll_chosen(&config), Ordering::Release);
        {
            let mut global = lock();
            global.config = config;
            global.reset = true;
        }
        post(self.thread_id, WM_APP_RECONFIG);
    }

    pub fn live(&self) -> MouseLive {
        let now = unsafe { GetTickCount64() };
        // Overview also works on profiles with every shortcut disabled. Its
        // mouse-only subscription expires automatically when polling stops.
        if LIVE.watch_until.swap(now + WATCH_MS, Ordering::Relaxed) <= now {
            post(self.thread_id, WM_APP_RECONFIG);
        }
        LIVE.snapshot(now)
    }

    pub fn session(&self) -> Session {
        lock().session.clone()
    }

    pub fn stop(&self) {
        ENABLED.store(false, Ordering::Release);
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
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

fn hook_thread(ready: mpsc::Sender<u32>, outbound: mpsc::Sender<Outbound>) {
    unsafe {
        let mut warmup = MSG::default();
        let _ = PeekMessageW(&mut warmup, None, 0, 0, PM_NOREMOVE);
        let thread_id = GetCurrentThreadId();
        THREAD_ID.store(thread_id, Ordering::Release);
        let _ = ready.send(thread_id);
        SetTimer(None, 1, 250, None);
        let mut installed: Option<HHOOK> = None;
        let mut keys: Option<HHOOK> = None;
        loop {
            let mut message = MSG::default();
            let status = GetMessageW(&mut message, None, 0, 0);
            if status.0 <= 0 {
                break;
            }
            match message.message {
                WM_TIMER | WM_APP_RECONFIG => sync_install(&mut installed, &mut keys),
                WM_APP_PERFORM | WM_APP_END_SWITCH => {}
                _ => {
                    let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&message);
                    let _ = windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&message);
                    continue;
                }
            }
            let mut plans = FAST.lock().unwrap_or_else(|error| error.into_inner()).drain(..).collect::<Vec<_>>();
            plans.extend({
                let mut global = lock();
                std::mem::take(&mut global.queued)
            });
            if message.message == WM_APP_END_SWITCH {
                plans.push(Plan::EndSwitch);
            } else if message.message != WM_APP_PERFORM {
                plans.extend(on_timer(GetTickCount()));
            }
            let events = {
                let mut global = lock();
                std::mem::take(&mut global.outbox)
            };
            publish(&outbound, plans, events);
        }
        ENABLED.store(false, Ordering::Release);
        {
            let mut global = lock();
            global.reset = true;
            global.config.enabled = false;
        }
        let plans = on_timer(GetTickCount());
        let events = {
            let mut global = lock();
            std::mem::take(&mut global.outbox)
        };
        if let Some(handle) = installed.take() {
            let _ = UnhookWindowsHookEx(handle);
        }
        if let Some(handle) = keys.take() {
            let _ = UnhookWindowsHookEx(handle);
        }
        arm_timer(false);
        let _ = KillTimer(None, 1);
        publish(&outbound, plans, events);
    }
}

fn publish(outbound: &mpsc::Sender<Outbound>, plans: Vec<Plan>, events: Vec<PointerEvent>) {
    if plans.is_empty() && events.is_empty() {
        return;
    }
    let _ = outbound.send(Outbound { plans, events });
}

fn sync_install(installed: &mut Option<HHOOK>, keys: &mut Option<HHOOK>) {
    let need = needs_hook(&lock().config);
    let mouse = need || LIVE.watch_until.load(Ordering::Relaxed) > unsafe { GetTickCount64() };
    if mouse && installed.is_none() {
        match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0) } {
            Ok(handle) => *installed = Some(handle),
            Err(error) => {
                let mut global = lock();
                global.session.hook_error = error.to_string();
                global.session.last_detail = "The pointer hook did not install.".into();
            }
        }
    } else if !mouse {
        if let Some(handle) = installed.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(handle);
            }
            LIVE.clear_buttons();
        }
    }
    if need && keys.is_none() {
        PHYS.store(read_physical(), Ordering::Release);
        if let Ok(handle) = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), None, 0) } {
            *keys = Some(handle);
        }
    } else if !need {
        if let Some(handle) = keys.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(handle);
            }
        }
    }
}

fn needs_hook(config: &HookConfig) -> bool {
    config.enabled
        || config.natural_scroll
        || config.middle_action != "system"
        || squeeze_mapped(&config.squeeze_action)
        || config.squeeze_hold_ms > 0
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

fn post(thread_id: u32, message: u32) {
    if thread_id != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread_id, message, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    let injected = info.flags & 0x1 != 0 || info.flags & 0x2 != 0 || info.dwExtraInfo == MARK;
    if injected {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let message = wparam.0 as u32;
    // Observe before remapping or filtering: a swallowed button is still pressed.
    let now = GetTickCount64();
    LIVE.record(message, info.mouseData, now);
    if CLICK.load(Ordering::Acquire) && (message == WM_LBUTTONDOWN || message == WM_LBUTTONUP) && intercept_click(message) {
        post(THREAD_ID.load(Ordering::Acquire), WM_APP_PERFORM);
        return LRESULT(1);
    }
    let busy = BUSY.load(Ordering::Acquire);
    let interesting = match message {
        WM_MOUSEMOVE => busy,
        WM_MOUSEWHEEL => busy || NATURAL.load(Ordering::Acquire) || SCROLL.load(Ordering::Acquire),
        WM_MOUSEHWHEEL => busy || NATURAL.load(Ordering::Acquire) || SCROLL.load(Ordering::Acquire),
        WM_RBUTTONDOWN | WM_RBUTTONUP | WM_RBUTTONDBLCLK => busy || ENABLED.load(Ordering::Acquire),
        WM_MBUTTONDOWN | WM_MBUTTONUP => busy || MIDDLE.load(Ordering::Acquire),
        0x020B | 0x020C | 0x020D => busy || SQUEEZE.load(Ordering::Acquire),
        WM_LBUTTONDOWN | WM_LBUTTONUP => busy || CLICK.load(Ordering::Acquire),
        _ => false,
    };
    if !interesting {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let delta = ((info.mouseData as u32) >> 16) as i16 as i32;
    let Some((swallow, flush)) = on_mouse(message, info.pt.x, info.pt.y, delta, now as u32) else {
        return CallNextHookEx(None, code, wparam, lparam);
    };
    if flush {
        post(THREAD_ID.load(Ordering::Acquire), WM_APP_PERFORM);
    }
    if swallow {
        LRESULT(1)
    } else {
        CallNextHookEx(None, code, wparam, lparam)
    }
}

fn on_mouse(message: u32, x: i32, y: i32, delta: i32, now: u32) -> Option<(bool, bool)> {
    let mut global = match HOOK.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    let noted = global.outbox.len();
    let mut plans = take_reset(&mut global);
    if !global.config.enabled
        && !global.config.natural_scroll
        && global.config.middle_action == "system"
        && !squeeze_mapped(&global.config.squeeze_action)
        && global.config.squeeze_hold_ms == 0
        && !key_chosen(&global.config.click_modifier)
        && !scroll_chosen(&global.config)
    {
        settle(&mut global);
        let flush = !plans.is_empty() || global.outbox.len() != noted;
        if flush {
            global.queued.extend(plans);
        }
        return Some((false, flush));
    }
    let armed = global.config.enabled;
    let swallow = match message {
        value if value == WM_RBUTTONDBLCLK => armed,
        value if value == WM_RBUTTONDOWN => armed && on_right_down(&mut global, &mut plans, x, y, now),
        value if value == WM_RBUTTONUP => armed && on_right_up(&mut global, &mut plans, x, y, now),
        value if value == WM_MOUSEMOVE => on_move(&mut global, &mut plans, x, y),
        value if value == WM_MOUSEWHEEL => on_wheel(&mut global, &mut plans, delta, now, true),
        value if value == WM_MOUSEHWHEEL => on_wheel(&mut global, &mut plans, delta, now, false),
        value if value == WM_LBUTTONDOWN => on_left_down(&mut global, &mut plans, x, y),
        value if value == WM_LBUTTONUP => on_left_up(&mut global, &mut plans, x, y),
        value if value == WM_MBUTTONDOWN => on_middle_down(&mut global, x, y),
        value if value == WM_MBUTTONUP => on_middle_up(&mut global, &mut plans, x, y),
        0x020D => squeeze_mapped(&global.config.squeeze_action),
        0x020B => on_squeeze_down(&mut global, x, y, now),
        0x020C => on_squeeze_up(&mut global, &mut plans, x, y, now),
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

fn on_right_down(global: &mut Global, _plans: &mut Vec<Plan>, x: i32, y: i32, now: u32) -> bool {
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
        if let Some(keys) = action_keys(&global.config.double_tap_action) {
            plans.push(Plan::Tap(keys));
        }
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
            "volume" => {
                let key = if delta > 0 { VK_VOLUME_UP.0 } else { VK_VOLUME_DOWN.0 };
                plans.push(Plan::Tap(vec![key]));
            }
            "zoom" => {
                if !global.keys.contains(&VK_CONTROL.0) {
                    plans.push(Plan::KeyDown(VK_CONTROL.0));
                }
                plans.push(Plan::Wheel(delta));
                if !global.keys.contains(&VK_CONTROL.0) {
                    plans.push(Plan::KeyUp(VK_CONTROL.0));
                }
            }
            "history" => {
                let key = if delta > 0 { VK_RIGHT.0 } else { VK_LEFT.0 };
                plans.push(Plan::Tap(without_held(&[VK_MENU.0, key], &global.keys)));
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
        "volume" => {
            let key = if delta > 0 { VK_VOLUME_UP.0 } else { VK_VOLUME_DOWN.0 };
            plans.push(Plan::Tap(vec![key]));
        }
        "zoom" => {
            let ctrl = VK_CONTROL.0;
            let already = global.keys.contains(&ctrl) || physical_down(ctrl);
            if !already {
                plans.push(Plan::KeyDown(ctrl));
            }
            plans.push(if vertical { Plan::Wheel(delta) } else { Plan::HWheel(delta) });
            if !already {
                plans.push(Plan::KeyUp(ctrl));
            }
        }
        "history" => {
            let key = if delta > 0 { VK_RIGHT.0 } else { VK_LEFT.0 };
            plans.push(Plan::Tap(missing(&[VK_MENU.0, key], &global.keys)));
        }
        _ => {}
    }
}

fn on_left_down(global: &mut Global, plans: &mut Vec<Plan>, x: i32, y: i32) -> bool {
    let _ = plans;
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
        if let Some(keys) = action_keys(&global.config.chord_action) {
            plans.push(Plan::Tap(without_held(&keys, &global.keys)));
        }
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
        if let Some(keys) = action_keys(&global.config.middle_action) {
            plans.push(Plan::Tap(keys));
        }
        let detail = format!("Middle click: {}.", action_label(&global.config.middle_action));
        note(global, "middle", 0, &detail);
    }
    true
}

fn on_squeeze_down(global: &mut Global, x: i32, y: i32, now: u32) -> bool {
    global.squeeze_at = Some((x, y));
    global.squeeze_down_at = Some(now);
    squeeze_mapped(&global.config.squeeze_action)
}

fn on_squeeze_up(global: &mut Global, plans: &mut Vec<Plan>, x: i32, y: i32, now: u32) -> bool {
    let mapped = squeeze_mapped(&global.config.squeeze_action);
    let down_at = global.squeeze_down_at.take();
    let Some((origin_x, origin_y)) = global.squeeze_at.take() else {
        return mapped;
    };
    let duration = down_at.map(|at| elapsed(now, at)).unwrap_or(0);
    if distance(origin_x, origin_y, x, y) > global.config.drag_slop_px {
        if mapped {
            note(global, "squeeze", duration, "Side squeeze moved too far.");
        }
        return mapped;
    }
    let hold_ms = global.config.squeeze_hold_ms;
    if mapped && hold_ms > 0 && duration < hold_ms {
        note(
            global,
            "squeeze-short",
            duration,
            &format!("Side squeeze ignored ({duration} ms, need {hold_ms} ms)."),
        );
        return true;
    }
    let action = global.config.squeeze_action.clone();
    if !mapped {
        note(
            global,
            "squeeze",
            duration,
            "Side squeeze (duration only; Windows still handles the button).",
        );
        return false;
    }
    match action.as_str() {
        "none" => {}
        "back" => {
            plans.push(Plan::XDown(1));
            plans.push(Plan::XUp(1));
        }
        "forward" => {
            plans.push(Plan::XDown(2));
            plans.push(Plan::XUp(2));
        }
        other => {
            if let Some(keys) = action_keys(other) {
                plans.push(Plan::Tap(keys));
            }
        }
    }
    let detail = format!("Side squeeze: {} ({duration} ms).", squeeze_label(&action));
    note(global, "squeeze", duration, &detail);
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
    global.squeeze_down_at = None;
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
    arm_timer(holding || global.pending_click_at.is_some());
}

fn arm_timer(on: bool) {
    if on {
        if !TIMER_ON.swap(true, Ordering::AcqRel) {
            unsafe {
                SetTimer(None, 2, 16, None);
            }
        }
    } else if TIMER_ON.swap(false, Ordering::AcqRel) {
        unsafe {
            let _ = KillTimer(None, 2);
        }
    }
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

#[derive(Default)]
struct Switcher {
    detector: TabDetector,
    choosing_window: bool,
    owns_alt: bool,
}

impl Switcher {
    fn step(&mut self, reverse: bool, hold: bool) {
        // The task switcher itself may become foreground between notches.
        let tabs = if self.choosing_window {
            false
        } else {
            let Some(tabs) = self.detector.foreground_has_tabs() else { return };
            tabs
        };
        let mut inputs = [INPUT::default(); 20];
        let mut count = 0;
        let keep_alt = switch_chord(tabs, reverse, hold, read_physical(), |key, up| {
            inputs[count] = keyboard_input(key, up);
            count += 1;
        });
        let sent = unsafe { SendInput(&inputs[..count], std::mem::size_of::<INPUT>() as i32) };
        if sent != 0 {
            self.owns_alt |= keep_alt;
            self.choosing_window = !tabs && hold;
        }
    }

    fn finish(&mut self) {
        if self.owns_alt && PHYS.load(Ordering::Acquire) & key_bit(0xA4) == 0 {
            key_input(0xA4, true);
        }
        self.owns_alt = false;
        self.choosing_window = false;
    }
}

// Send the entire chord in one batch. In particular, leaving Ctrl down during
// Alt+Tab opens Windows' sticky Ctrl+Alt+Tab switcher instead of normal cycling.
fn switch_chord(tabs: bool, reverse: bool, hold: bool, down: u32, mut emit: impl FnMut(u16, bool)) -> bool {
    let primary = if tabs { 0xA2 } else { 0xA4 }; // Left Ctrl or left Alt.
    let group = if tabs { 2 } else { 4 };
    let required = group | u32::from(reverse);
    let held = |index: usize| down & (1 << index) != 0;
    let mut groups = 0;
    for (index, (_, kind)) in PHYS_KEYS.iter().enumerate() {
        if held(index) { groups |= kind; }
    }
    let press_primary = groups & group == 0;
    let press_shift = reverse && groups & 1 == 0;
    if press_primary { emit(primary, false); }
    for (index, &(key, kind)) in PHYS_KEYS.iter().enumerate() {
        if held(index) && required & kind == 0 { emit(key, true); }
    }
    if press_shift { emit(VK_SHIFT.0, false); }
    emit(VK_TAB.0, false);
    emit(VK_TAB.0, true);
    if press_shift { emit(VK_SHIFT.0, true); }
    let keep_alt = !tabs && hold && press_primary;
    if press_primary && !keep_alt { emit(primary, true); }
    for (index, &(key, kind)) in PHYS_KEYS.iter().enumerate() {
        if held(index) && required & kind == 0 { emit(key, false); }
    }
    keep_alt
}

fn perform(plans: &[Plan], switcher: &mut Switcher) {
    for plan in plans {
        match plan {
            Plan::Switch { reverse, hold } => switcher.step(*reverse, *hold),
            Plan::EndSwitch => switcher.finish(),
            Plan::KeyDown(key) => key_input(*key, false),
            Plan::KeyUp(key) => key_input(*key, true),
            Plan::RightDown => mouse_button(MOUSEEVENTF_RIGHTDOWN, 0),
            Plan::RightUp => mouse_button(MOUSEEVENTF_RIGHTUP, 0),
            Plan::MiddleDown => mouse_button(MOUSEEVENTF_MIDDLEDOWN, 0),
            Plan::MiddleUp => mouse_button(MOUSEEVENTF_MIDDLEUP, 0),
            Plan::XDown(button) => mouse_button(MOUSEEVENTF_XDOWN, i32::from(*button)),
            Plan::XUp(button) => mouse_button(MOUSEEVENTF_XUP, i32::from(*button)),
            Plan::Wheel(delta) => mouse_button(MOUSEEVENTF_WHEEL, *delta),
            Plan::HWheel(delta) => mouse_button(MOUSEEVENTF_HWHEEL, *delta),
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

fn key_input(key: u16, up: bool) {
    unsafe {
        let _ = SendInput(&[keyboard_input(key, up)], std::mem::size_of::<INPUT>() as i32);
    }
}

fn keyboard_input(key: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if matches!(key, 0x25 | 0x27 | 0x5B | 0x5C | 0xA3 | 0xA5) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(key),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MARK,
            },
        },
    }
}

fn mouse_button(flag: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS, delta: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: delta as u32,
                dwFlags: flag,
                time: 0,
                dwExtraInfo: MARK,
            },
        },
    };
    unsafe {
        let _ = SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

fn without_held(keys: &[u16], held: &[u16]) -> Vec<u16> {
    keys.iter().copied().filter(|key| !held.contains(key)).collect()
}

fn physical_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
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
    (0xA0, 1),
    (0xA1, 1),
    (0xA2, 2),
    (0xA3, 2),
    (0xA4, 4),
    (0xA5, 4),
    (0x5B, 8),
    (0x5C, 8),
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

fn intercept_click(message: u32) -> bool {
    if message == WM_LBUTTONDOWN {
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
    if message == WM_LBUTTONUP && SYNTH_RIGHT.swap(false, Ordering::AcqRel) {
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

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if info.flags.0 & LLKHF_INJECTED.0 == 0 {
            let message = wparam.0 as u32;
            let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
            let up = message == WM_KEYUP || message == WM_SYSKEYUP;
            if down || up {
                let key = info.vkCode as u16;
                if let Some(bit) = key_bit_opt(key) {
                    if down {
                        PHYS.fetch_or(bit, Ordering::AcqRel);
                    } else {
                        PHYS.fetch_and(!bit, Ordering::AcqRel);
                        let trigger = SWITCH_TRIGGER.load(Ordering::Acquire);
                        if trigger != 0 && !click_held(trigger) {
                            SWITCH_TRIGGER.store(0, Ordering::Release);
                            post(THREAD_ID.load(Ordering::Acquire), WM_APP_END_SWITCH);
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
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
        "shift" => vec![VK_SHIFT.0],
        "ctrl" => vec![VK_CONTROL.0],
        "alt" => vec![VK_MENU.0],
        "win" => vec![VK_LWIN.0],
        "ctrlShift" => vec![VK_CONTROL.0, VK_SHIFT.0],
        "altShift" => vec![VK_MENU.0, VK_SHIFT.0],
        "ctrlAlt" => vec![VK_CONTROL.0, VK_MENU.0],
        _ => vec![VK_CONTROL.0],
    }
}

fn modifier_label(name: &str) -> &str {
    match name {
        "shift" => "Shift",
        "ctrl" => "Ctrl",
        "alt" => "Alt",
        "win" => "Win",
        "ctrlShift" => "Ctrl+Shift",
        "altShift" => "Alt+Shift",
        "ctrlAlt" => "Ctrl+Alt",
        _ => "Ctrl",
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
        "taskView" => "Task view",
        "system" => "System",
        _ => "None",
    }
}

fn action_keys(name: &str) -> Option<Vec<u16>> {
    Some(match name {
        "copy" => vec![VK_CONTROL.0, VK_C.0],
        "paste" => vec![VK_CONTROL.0, VK_V.0],
        "undo" => vec![VK_CONTROL.0, VK_Z.0],
        "redo" => vec![VK_CONTROL.0, VK_Y.0],
        "newTab" => vec![VK_CONTROL.0, VK_T.0],
        "closeTab" => vec![VK_CONTROL.0, VK_W.0],
        "taskView" => vec![VK_LWIN.0, VK_TAB.0],
        _ => return None,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_buttons_stay_lit_while_held_and_quick_clicks_survive_a_poll() {
        let input = LiveInput::default();
        input.record(WM_LBUTTONDOWN, 0, 10);
        input.record(WM_LBUTTONUP, 0, 12);
        input.record(WM_RBUTTONDOWN, 0, 20);
        let live = input.snapshot(40);
        assert!(live.left && live.right && !live.middle && !live.squeeze && !live.scroll);
        let held = input.snapshot(3000);
        assert!(!held.left && held.right);
        input.record(WM_RBUTTONUP, 0, 3001);
        input.record(WM_MBUTTONDOWN, 0, 3200);
        let middle = input.snapshot(3250);
        assert!(middle.middle && !middle.right && !middle.scroll);
        input.record(WM_MBUTTONUP, 0, 3251);
        assert!(!input.snapshot(3251 + PULSE_MS).middle);
    }

    #[test]
    fn live_squeeze_tracks_both_buttons_and_resets_after_unhooking() {
        let input = LiveInput::default();
        input.record(WM_XBUTTONDOWN, 1 << 16, 10);
        input.record(WM_XBUTTONDOWN, 2 << 16, 11);
        input.record(WM_XBUTTONUP, 1 << 16, 12);
        assert!(input.snapshot(500).squeeze);
        input.record(WM_XBUTTONUP, 2 << 16, 501);
        assert!(!input.snapshot(800).squeeze);
        input.record(WM_XBUTTONDOWN, 1 << 16, 801);
        assert!(input.snapshot(802).squeeze);
        input.clear_buttons();
        assert!(!input.snapshot(803).squeeze);
    }

    #[test]
    fn live_wheel_pulses_on_both_axes_and_counts_reports_without_claiming_hid() {
        let input = LiveInput::default();
        let start = u64::from(u32::MAX) - 50;
        input.snapshot(start);
        for (i, axis) in [WM_MOUSEWHEEL, WM_MOUSEHWHEEL].into_iter().enumerate() {
            let now = start + 400 * i as u64;
            input.record(axis, 0, now);
            let live = input.snapshot(now + 80);
            assert!(live.scroll && !live.middle && !live.hid);
            assert!(!input.snapshot(now + 250).scroll);
        }
        input.record(WM_MOUSEMOVE, 0, start + 950);
        assert_eq!(input.snapshot(start + 1000).measured_hz, 3);
        assert_eq!(input.snapshot(start + 2000).measured_hz, 0);
    }

    #[test]
    fn switch_chords_isolate_the_shortcut_and_restore_both_sides() {
        for tabs in [false, true] {
            for reverse in [false, true] {
                for initial in 0..256 {
                    let mut down = initial;
                    let mut tabs_sent = 0;
                    let keep = switch_chord(tabs, reverse, true, initial, |key, up| {
                        if key == VK_TAB.0 {
                            if !up { tabs_sent += 1; }
                            assert_eq!(down & 3 != 0, reverse);
                            assert_eq!(down & 12 != 0, tabs);
                            assert_eq!(down & 48 != 0, !tabs);
                            assert_eq!(down & 192, 0);
                        } else {
                            let bit = if key == VK_SHIFT.0 { 1 } else { key_bit(key) };
                            if up { down &= !bit; } else { down |= bit; }
                        }
                    });
                    assert_eq!(tabs_sent, 1);
                    assert_eq!(keep, !tabs && initial & 48 == 0);
                    if keep { down &= !key_bit(0xA4); }
                    assert_eq!(down, initial);
                }
            }
        }
    }

    #[test]
    fn single_step_releases_alt_and_repeated_steps_do_not_take_ownership_twice() {
        let mut events = Vec::new();
        assert!(!switch_chord(false, false, false, 0, |key, up| events.push((key, up))));
        assert_eq!(events, [(0xA4, false), (VK_TAB.0, false), (VK_TAB.0, true), (0xA4, true)]);
        events.clear();
        assert!(!switch_chord(false, true, true, key_bit(0xA4), |key, up| events.push((key, up))));
        assert_eq!(events, [(VK_SHIFT.0, false), (VK_TAB.0, false), (VK_TAB.0, true), (VK_SHIFT.0, true)]);
    }
}
