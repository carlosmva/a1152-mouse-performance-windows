use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

use windows::core::{Result, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationCondition, TreeScope_Descendants,
    UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId, UIA_TabControlTypeId, UIA_TabItemControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

// Custom-drawn tab strips aren't always exposed to accessibility clients.
fn known_tab_app(exe: &str) -> bool {
    [
        "chrome.exe", "chromium.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe",
        "vivaldi.exe", "arc.exe", "zen.exe", "librewolf.exe", "waterfox.exe", "floorp.exe",
        "fpilot.exe", "filepilot.exe", "file pilot.exe", "code.exe", "code - insiders.exe",
        "cursor.exe", "devenv.exe", "sublime_text.exe", "notepad++.exe", "windowsterminal.exe",
    ].iter().any(|name| exe.eq_ignore_ascii_case(name))
}

fn known_process(pid: u32) -> bool {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(handle);
        if result.is_err() { return false; }
        let exe = path[..len as usize].rsplit(|ch| *ch == b'\\' as u16).next().unwrap_or_default();
        known_tab_app(&String::from_utf16_lossy(exe))
    }
}

type Probe = (isize, mpsc::Sender<bool>);

fn automation() -> Result<(IUIAutomation2, IUIAutomationCondition)> {
    unsafe {
        let ui: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        ui.SetConnectionTimeout(100)?;
        ui.SetTransactionTimeout(100)?;
        let strip = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TabControlTypeId.0.into())?;
        let item = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TabItemControlTypeId.0.into())?;
        let tabs = ui.CreateOrCondition(&strip, &item)?;
        let visible = ui.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
        let condition = ui.CreateAndCondition(&tabs, &visible)?;
        Ok((ui, condition))
    }
}

fn probe_windows(requests: mpsc::Receiver<Probe>) {
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() { return; }
    if let Ok((ui, condition)) = automation() {
        for (window, reply) in requests {
            let found = unsafe {
                ui.ElementFromHandle(HWND(window as *mut _))
                    .and_then(|root| root.FindFirst(TreeScope_Descendants, &condition))
            };
            let _ = reply.send(found.is_ok());
        }
    }
    unsafe { CoUninitialize() };
}

#[derive(Default)]
pub struct TabDetector {
    requests: Option<SyncSender<Probe>>,
    recent: Option<(isize, u32, Instant, bool)>,
}

impl TabDetector {
    pub fn foreground_has_tabs(&mut self) -> Option<bool> {
        let window = unsafe { GetForegroundWindow() };
        if window.0.is_null() { return Some(false); }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        let handle = window.0 as isize;
        if let Some((last, process, at, tabs)) = self.recent {
            if handle == last && pid == process && at.elapsed() < Duration::from_millis(750) {
                return Some(tabs);
            }
        }
        let tabs = known_process(pid) || self.has_tab_control(handle);
        self.recent = Some((handle, pid, Instant::now(), tabs));
        // Don't deliver a delayed shortcut to a different app.
        (unsafe { GetForegroundWindow() } == window).then_some(tabs)
    }

    fn has_tab_control(&mut self, window: isize) -> bool {
        // An unresponsive provider must not block the hook or hold up injected input indefinitely.
        let requests = self.requests.get_or_insert_with(|| {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::spawn(move || probe_windows(rx));
            tx
        });
        let (reply, answer) = mpsc::channel();
        requests.try_send((window, reply)).is_ok()
            && answer.recv_timeout(Duration::from_millis(100)).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_native_tabs_but_not_plain_windows() {
        use windows::core::w;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Controls::{InitCommonControlsEx, ICC_TAB_CLASSES, INITCOMMONCONTROLSEX, WC_TABCONTROLW};
        use windows::Win32::UI::WindowsAndMessaging::*;

        // UI Automation must query a responsive window owned by a different thread.
        // Don't activate it or send any actual keystrokes to the desktop.
        let (tx, rx) = mpsc::channel();
        let windows = std::thread::spawn(move || unsafe {
            assert!(InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_TAB_CLASSES,
            }).as_bool());
            let create = |x| CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP | WS_VISIBLE,
                x, 20, 80, 48, None, None, None, None,
            ).unwrap();
            let plain = create(20);
            let tabbed = create(110);
            CreateWindowExW(
                Default::default(), WC_TABCONTROLW, None, WS_CHILD | WS_VISIBLE,
                0, 0, 80, 48, Some(tabbed), None, None, None,
            ).unwrap();
            tx.send((plain.0 as isize, tabbed.0 as isize)).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_CLOSE { break; }
                DispatchMessageW(&message);
            }
            DestroyWindow(plain).unwrap();
            DestroyWindow(tabbed).unwrap();
        });
        let (plain, tabbed) = rx.recv().unwrap();
        let mut detector = TabDetector::default();
        let has_tabs = detector.has_tab_control(tabbed);
        let false_positive = detector.has_tab_control(plain);
        unsafe { PostMessageW(Some(HWND(plain as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() };
        windows.join().unwrap();
        assert!(has_tabs);
        assert!(!false_positive);
    }

    #[test]
    fn custom_tab_strips_bypass_automation_but_not_the_whole_desktop() {
        for exe in ["Chrome.exe", "msedge.exe", "firefox.exe", "FPilot.exe", "FilePilot.exe", "Code.exe", "WindowsTerminal.exe"] {
            assert!(known_tab_app(exe), "{exe}");
        }
        for exe in ["calc.exe", "explorer.exe", "msedgewebview2.exe", "notchrome.exe"] {
            assert!(!known_tab_app(exe), "{exe}");
        }
    }
}
