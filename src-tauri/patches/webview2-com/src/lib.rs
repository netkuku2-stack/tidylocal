extern crate webview2_com_sys;
pub use webview2_com_sys::Microsoft;

#[macro_use]
extern crate webview2_com_macros;

mod callback;
mod options;
mod pwstr;

use std::{fmt, sync::mpsc};

use windows::{
    core::HRESULT,
    Win32::Foundation::HANDLE,
    Win32::System::Com::{
        CoWaitForMultipleHandles, COWAIT_DISPATCH_CALLS, COWAIT_DISPATCH_WINDOW_MESSAGES,
    },
    Win32::System::Threading::CreateEventW,
    Win32::UI::WindowsAndMessaging::{self, MSG, PM_REMOVE},
};

pub use callback::*;
pub use options::*;
pub use pwstr::*;

#[derive(Debug)]
pub enum Error {
    WindowsError(windows::core::Error),
    CallbackError(String),
    TaskCanceled,
    SendError,
}

impl std::error::Error for Error {}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl From<windows::core::Error> for Error {
    fn from(err: windows::core::Error) -> Self {
        Self::WindowsError(err)
    }
}

impl From<HRESULT> for Error {
    fn from(err: HRESULT) -> Self {
        Self::WindowsError(windows::core::Error::from(err))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// TidyLocal patch (2026-12-18): the original implementation below blocked in a
/// nested `GetMessage`/`DispatchMessage` loop. That loop pumps window messages
/// but does NOT allow COM STA re-entrancy — the mechanism COM needs to deliver
/// the WebView2 async completion callbacks (`CreateCoreWebView2Environment`,
/// `CreateCoreWebView2Controller`). Depending on machine state and timing the
/// completion callback is never delivered and the app deadlocks forever with a
/// blank window (browser process starts, no renderer). Documented for ARM64 in
/// npiesco/tauri-arm64-mre (Bug 1) and reproduced on x64 here.
///
/// Fix (per that write-up): wait with `CoWaitForMultipleHandles` using
/// `COWAIT_DISPATCH_CALLS | COWAIT_DISPATCH_WINDOW_MESSAGES`, which dispatches
/// BOTH COM STA calls and window messages. We loop with a short timeout and
/// re-check the result channel after every pump, mirroring the old semantics
/// (same-channel kick via `PostThreadMessage` still works because the timeout
/// bounds the wait).
pub fn wait_with_pump<T>(rx: mpsc::Receiver<T>) -> Result<T> {
    use windows::Win32::Foundation::CloseHandle;

    // CoWaitForMultipleHandles requires at least one wait handle; we never
    // signal this one, so every wait simply times out after `pump_ms` and the
    // loop re-checks the channel.
    let pump_ms: u32 = 50;
    let idle_event: HANDLE = unsafe { CreateEventW(None, false, false, None) }
        .map_err(windows::core::Error::from)?;

    let result = loop {
        if let Ok(result) = rx.try_recv() {
            break Ok(result);
        }

        // 1) Non-blocking drain of window AND thread-queue messages. The old
        //    pump received both via GetMessage(hwnd=None); thread messages
        //    (PostThreadMessage kicks) are NOT dispatched by CoWaitForMultiple
        //    Handles, so we drain them explicitly.
        unsafe {
            let mut msg = MSG::default();
            while WindowsAndMessaging::PeekMessageA(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = WindowsAndMessaging::TranslateMessage(&msg);
                WindowsAndMessaging::DispatchMessageA(&msg);
            }
        }
        // A completion delivered while draining is picked up here.
        if let Ok(result) = rx.try_recv() {
            break Ok(result);
        }

        // 2) CoWaitForMultipleHandles dispatches pending COM STA calls (the
        //    mechanism that actually delivers WebView2 completion callbacks)
        //    and any window messages posted while we waited. RPC_S_CALLPENDING
        //    (timeout) is the normal outcome; a dispatched COM call or window
        //    message may have produced a result that the next iteration picks
        //    up. Unexpected failures just make us retry, matching the old
        //    pump's resilience.
        let wait_result = unsafe {
            CoWaitForMultipleHandles(
                ((COWAIT_DISPATCH_CALLS | COWAIT_DISPATCH_WINDOW_MESSAGES).0) as u32,
                pump_ms,
                &[idle_event; 1],
            )
        };
        if let Err(ref e) = wait_result {
            let code = e.code().0;
            // RPC_S_CALLPENDING = 0x80010115 is the expected timeout result.
            if code != 0x80010115u32 as i32 {
                eprintln!("[wait_with_pump] CoWait error hr=0x{code:08X}");
            }
        }
    };

    unsafe {
        let _ = CloseHandle(idle_event);
    }
    result
}
