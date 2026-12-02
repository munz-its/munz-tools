// SPDX-License-Identifier: GPL-3.0-only
//! Erkennt, ob die Windows-Sitzung gesperrt ist (Win+L, Bildschirmsperre).

use windows::core::PWSTR;
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
    WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
};

pub fn session_locked() -> Option<bool> {
    unsafe {
        let mut buf = PWSTR::null();
        let mut bytes = 0u32;
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut bytes,
        )
        .ok()?;
        if buf.is_null() {
            return None;
        }
        let info = &*(buf.0 as *const WTSINFOEXW);
        let flags = if info.Level == 1 {
            Some(info.Data.WTSInfoExLevel1.SessionFlags)
        } else {
            None
        };
        WTSFreeMemory(buf.0 as *mut core::ffi::c_void);
        flags.map(|f| f as u32 == WTS_SESSIONSTATE_LOCK)
    }
}
