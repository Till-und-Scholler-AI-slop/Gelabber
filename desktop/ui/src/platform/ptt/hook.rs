//! Windows: the bound keys through a low-level keyboard and/or mouse hook
//! (after the Tauri app's ptt/hook.rs), all of them on one thread.
//!
//! The hooks run on a thread of their own, whose message loop Windows calls
//! them from. They must answer fast (`LowLevelHooksTimeout`, after which
//! Windows drops them unasked), so they only note the keys' state
//! ([`Watcher`]) and hand changes to a second thread that talks to the
//! page. They never swallow a key. Windows keeps a hook of an ordinary
//! process away from windows of elevated ones: while such a window is in
//! front the keys are not seen.

use std::{cell::RefCell, ptr, sync::mpsc, thread};

use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::Input::KeyboardAndMouse::GetAsyncKeyState,
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG,
        MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT,
        WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER, WM_XBUTTONDOWN, WM_XBUTTONUP,
    },
};

use super::{Event, HookTrigger, Input, Report, Running, Watcher};
use crate::platform::call_control::CallAction;

/// The hook thread; dropping it ends the hook.
pub struct Hook {
    thread: u32,
}

impl Running for Hook {}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: plain message post; a thread that already ended makes it
        // fail, which is the outcome wanted anyway.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
    }
}

/// What the hook procedures see: the keys' state, and where changes go.
/// Lives on the hook thread.
struct Watch {
    watcher: Watcher,
    changes: mpsc::Sender<(CallAction, bool)>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// The hook's message as a key or side button going down or up; `None`
/// for anything else.
fn input(message: u32, data: Data) -> Option<Input> {
    match (message, data) {
        (WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP, Data::Key { vk, scan, extended }) => {
            Some(Input::Key {
                vk,
                scan,
                extended,
                down: matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN),
            })
        }
        (WM_XBUTTONDOWN | WM_XBUTTONUP, Data::Mouse { button }) => Some(Input::Mouse {
            button,
            down: message == WM_XBUTTONDOWN,
        }),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Data {
    Key { vk: u32, scan: u32, extended: bool },
    Mouse { button: u16 },
}

fn note(message: u32, data: Data) {
    let Some(input) = input(message, data) else {
        return;
    };
    WATCH.with_borrow_mut(|watch| {
        let Some(watch) = watch else { return };
        // SAFETY: plain Win32 call; in a low-level hook it gives the keys'
        // state before this event, which is what the main key needs.
        let held_now = |vk: u32| unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
        for change in watch.watcher.note_synced(input, held_now) {
            let _ = watch.changes.send(change);
        }
    });
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to the event's KBDLLHOOKSTRUCT.
        let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        note(
            wparam as u32,
            Data::Key {
                vk: event.vkCode,
                scan: event.scanCode,
                extended: event.flags & LLKHF_EXTENDED != 0,
            },
        );
    }
    // SAFETY: passing the event on, as every hook must.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam as u32;
    if code == HC_ACTION as i32 && matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP) {
        // SAFETY: for HC_ACTION, lparam points to the event's MSLLHOOKSTRUCT.
        let event = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        // The high word names the side button.
        let button = (event.mouseData >> 16) as u16;
        note(message, Data::Mouse { button });
    }
    // SAFETY: as in `keyboard`.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

/// Starts the hook thread and waits until the hooks are in place.
pub fn start(triggers: Vec<HookTrigger>, report: Report) -> Result<Hook, String> {
    let (changes, changed) = mpsc::channel::<(CallAction, bool)>();
    let (ready, started) = mpsc::channel::<Result<u32, String>>();
    thread::Builder::new()
        .name("gelabber-ptt-hook".into())
        .spawn(move || run(Watcher::new(triggers), changes, ready))
        .map_err(|e| e.to_string())?;
    let thread = started
        .recv()
        .map_err(|_| "shortcut hook thread ended".to_owned())??; // i18n-ok
    // Ends when the hook thread drops its sender.
    thread::Builder::new()
        .name("gelabber-ptt-events".into())
        .spawn(move || {
            report(Event::Bound {
                triggers: Vec::new(),
            });
            for (action, down) in changed {
                report(if down {
                    Event::Press(action)
                } else {
                    Event::Release(action)
                });
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Hook { thread })
}

fn run(
    watcher: Watcher,
    changes: mpsc::Sender<(CallAction, bool)>,
    ready: mpsc::Sender<Result<u32, String>>,
) {
    let mut wanted = Vec::new();
    if watcher.keyboard() {
        wanted.push((
            WH_KEYBOARD_LL,
            keyboard as unsafe extern "system" fn(_, _, _) -> _,
        ));
    }
    if watcher.mouse() {
        wanted.push((
            WH_MOUSE_LL,
            mouse as unsafe extern "system" fn(_, _, _) -> _,
        ));
    }
    let mut message: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: plain Win32 call on this thread. PeekMessage gives the thread
    // its message queue, so the WM_QUIT of `Hook::drop` cannot get lost
    // before the loop runs.
    unsafe { PeekMessageW(&mut message, ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };
    let mut hooks = Vec::new();
    for (kind, procedure) in wanted {
        // SAFETY: as above.
        let hook =
            unsafe { SetWindowsHookExW(kind, Some(procedure), GetModuleHandleW(ptr::null()), 0) };
        if hook.is_null() {
            let error = std::io::Error::last_os_error();
            for hook in hooks {
                // SAFETY: a hook this thread set.
                unsafe { UnhookWindowsHookEx(hook) };
            }
            let _ = ready.send(Err(format!("SetWindowsHookEx: {error}"))); // i18n-ok
            return;
        }
        hooks.push(hook);
    }
    WATCH.set(Some(Watch { watcher, changes }));
    // SAFETY: as above.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    // The hook procedures run inside GetMessage; it returns 0 for WM_QUIT
    // and -1 on failure.
    while unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) } > 0 {}
    for hook in hooks {
        // SAFETY: the hooks this thread set.
        unsafe { UnhookWindowsHookEx(hook) };
    }
    // Drops the sender: the event thread ends. A key still held ends with
    // a release, so the page does not keep sending.
    if let Some(mut watch) = WATCH.take() {
        for change in watch.watcher.release_all() {
            let _ = watch.changes.send(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Data, Input, input};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_KEYDOWN, WM_KEYUP, WM_MOUSEMOVE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
        WM_XBUTTONUP,
    };

    #[test]
    fn key_and_side_button_messages_become_inputs() {
        let a = Data::Key {
            vk: 0x41,
            scan: 0x1e,
            extended: false,
        };
        let down = |down| Input::Key {
            vk: 0x41,
            scan: 0x1e,
            extended: false,
            down,
        };
        // Alt combinations come as WM_SYS…
        assert_eq!(input(WM_KEYDOWN, a), Some(down(true)));
        assert_eq!(input(WM_SYSKEYDOWN, a), Some(down(true)));
        assert_eq!(input(WM_KEYUP, a), Some(down(false)));
        assert_eq!(input(WM_SYSKEYUP, a), Some(down(false)));
        let back = Data::Mouse { button: 1 };
        assert_eq!(
            input(WM_XBUTTONDOWN, back),
            Some(Input::Mouse {
                button: 1,
                down: true
            })
        );
        assert_eq!(
            input(WM_XBUTTONUP, back),
            Some(Input::Mouse {
                button: 1,
                down: false
            })
        );
        assert_eq!(input(WM_MOUSEMOVE, back), None);
        assert_eq!(input(WM_XBUTTONDOWN, a), None);
    }
}
