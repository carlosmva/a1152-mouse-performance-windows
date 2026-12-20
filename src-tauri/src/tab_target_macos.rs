use std::ffi::c_void;
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

use core_foundation::base::{CFTypeRef, TCFType};
use core_foundation::string::CFString;

fn known_tab_app(bundle: &str) -> bool {
    [
        "com.apple.Safari",
        "com.google.Chrome",
        "com.google.Chrome.canary",
        "org.chromium.Chromium",
        "com.microsoft.edgemac",
        "org.mozilla.firefox",
        "com.brave.Browser",
        "com.operasoftware.Opera",
        "com.vivaldi.Vivaldi",
        "company.thebrowser.Browser",
        "app.zen-browser.zen",
        "org.mozilla.librewolf",
        "net.waterfox.waterfox",
        "one.ablaze.floorp",
        "com.microsoft.VSCode",
        "com.microsoft.VSCodeInsiders",
        "com.todesktop.230313mzl4w4u92",
        "com.sublimetext.4",
        "com.apple.Terminal",
        "com.googlecode.iterm2",
        "dev.warp.Warp-Stable",
        "com.apple.finder",
    ]
    .iter()
    .any(|name| bundle.eq_ignore_ascii_case(name))
}

type Probe = (i32, mpsc::Sender<bool>);

fn probe_windows(requests: mpsc::Receiver<Probe>) {
    for (pid, reply) in requests {
        let _ = reply.send(app_has_tabs(pid));
    }
}

fn app_has_tabs(pid: i32) -> bool {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return false;
        }
        let focused = copy_attr(app, "AXFocusedWindow");
        let found = focused.map(|window| element_has_tabs(window as *mut c_void)).unwrap_or(false);
        if let Some(window) = focused {
            CFRelease(window);
        }
        CFRelease(app as CFTypeRef);
        found
    }
}

unsafe fn element_has_tabs(root: *mut c_void) -> bool {
    let mut stack = vec![root];
    let mut retained = Vec::new();
    let mut seen = 0;
    let mut found = false;
    while let Some(element) = stack.pop() {
        seen += 1;
        if seen > 80 {
            break;
        }
        if role_is(element, "AXTabGroup") || role_is(element, "AXRadioButton") && role_is_parent_tabs(element) {
            found = true;
            break;
        }
        if let Some(children) = copy_attr(element, "AXChildren") {
            let count = CFArrayGetCount(children);
            for index in 0..count.min(24) {
                let child = CFArrayGetValueAtIndex(children, index);
                if !child.is_null() {
                    CFRetain(child);
                    retained.push(child);
                    stack.push(child as *mut c_void);
                }
            }
            CFRelease(children);
        }
    }
    for child in retained {
        CFRelease(child);
    }
    found
}

unsafe fn role_is_parent_tabs(_element: *mut c_void) -> bool {
    false
}

unsafe fn role_is(element: *mut c_void, role: &str) -> bool {
    copy_attr(element, "AXRole")
        .map(|value| {
            let text = CFString::wrap_under_create_rule(value as _).to_string();
            text == role
        })
        .unwrap_or(false)
}

unsafe fn copy_attr(element: *mut c_void, name: &str) -> Option<CFTypeRef> {
    let key = CFString::new(name);
    let mut value: CFTypeRef = std::ptr::null();
    let status = AXUIElementCopyAttributeValue(element, key.as_concrete_TypeRef(), &mut value);
    if status == 0 && !value.is_null() {
        Some(value)
    } else {
        None
    }
}

#[derive(Default)]
pub struct TabDetector {
    requests: Option<SyncSender<Probe>>,
    recent: Option<(i32, Instant, bool)>,
}

impl TabDetector {
    pub fn foreground_has_tabs(&mut self) -> Option<bool> {
        let Some((pid, bundle)) = frontmost() else { return Some(false) };
        if let Some((last, at, tabs)) = self.recent {
            if last == pid && at.elapsed() < Duration::from_millis(750) {
                return Some(tabs);
            }
        }
        let tabs = known_tab_app(&bundle) || self.has_tab_control(pid);
        self.recent = Some((pid, Instant::now(), tabs));
        frontmost().is_some_and(|(now, _)| now == pid).then_some(tabs)
    }

    fn has_tab_control(&mut self, pid: i32) -> bool {
        let requests = self.requests.get_or_insert_with(|| {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::spawn(move || probe_windows(rx));
            tx
        });
        let (reply, answer) = mpsc::channel();
        requests.try_send((pid, reply)).is_ok() && answer.recv_timeout(Duration::from_millis(100)).unwrap_or(false)
    }
}

fn frontmost() -> Option<(i32, String)> {
    unsafe {
        let workspace_class = objc_getClass(c"NSWorkspace".as_ptr());
        if workspace_class.is_null() {
            return None;
        }
        let workspace = objc_msg_send_id(workspace_class, sel_registerName(c"sharedWorkspace".as_ptr()));
        if workspace.is_null() {
            return None;
        }
        let app = objc_msg_send_id(workspace, sel_registerName(c"frontmostApplication".as_ptr()));
        if app.is_null() {
            return None;
        }
        let pid: i32 = objc_msg_send_i32(app, sel_registerName(c"processIdentifier".as_ptr()));
        let bundle = objc_msg_send_id(app, sel_registerName(c"bundleIdentifier".as_ptr()));
        let name = nsstring(bundle).unwrap_or_default();
        Some((pid, name))
    }
}

unsafe fn nsstring(value: *mut c_void) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let utf8 = objc_msg_send_id(value, sel_registerName(c"UTF8String".as_ptr()));
    if utf8.is_null() {
        return None;
    }
    Some(std::ffi::CStr::from_ptr(utf8 as *const i8).to_string_lossy().into_owned())
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    fn AXUIElementCopyAttributeValue(element: *mut c_void, attribute: core_foundation::string::CFStringRef, value: *mut CFTypeRef) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CFTypeRef);
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFArrayGetCount(array: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> *const c_void;
}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const i8) -> *mut c_void;
    fn sel_registerName(name: *const i8) -> *mut c_void;
    fn objc_msgSend();
}

unsafe fn objc_msg_send_id(receiver: *mut c_void, sel: *mut c_void) -> *mut c_void {
    let send: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel)
}

unsafe fn objc_msg_send_i32(receiver: *mut c_void, sel: *mut c_void) -> i32 {
    let send: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32 = std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel)
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_tab_strips_bypass_automation_but_not_the_whole_desktop() {
        for bundle in ["com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "com.todesktop.230313mzl4w4u92"] {
            assert!(known_tab_app(bundle), "{bundle}");
        }
        for bundle in ["com.apple.calculator", "com.apple.systempreferences", "com.google.Chrome.helper"] {
            assert!(!known_tab_app(bundle), "{bundle}");
        }
    }
}
