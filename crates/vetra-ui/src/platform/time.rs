use vetra_core::{CivilDate, civil_datetime_from_unix_ms, days_from_civil};

pub(crate) fn local_utc_offset_minutes_for_unix_ms(unix_ms: i64) -> i32 {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
        let utc = civil_datetime_from_unix_ms(unix_ms, 0);
        let sec = u16::try_from(unix_ms.rem_euclid(60_000) / 1_000).unwrap_or(0);
        let ms = u16::try_from(unix_ms.rem_euclid(1_000)).unwrap_or(0);
        let utc_st = SYSTEMTIME {
            wYear: vetra_core::num::i32_to_u16(utc.date.year.clamp(1601, 30827)),
            wMonth: u16::from(utc.date.month),
            wDayOfWeek: 0,
            wDay: u16::from(utc.date.day),
            wHour: u16::from(utc.hour),
            wMinute: u16::from(utc.minute),
            wSecond: sec,
            wMilliseconds: ms,
        };
        let mut local_st = utc_st;
        let ok = unsafe {
            SystemTimeToTzSpecificLocalTime(std::ptr::null(), &raw const utc_st, &raw mut local_st)
        };
        if ok != 0 {
            let utc_mins =
                days_from_civil(utc.date) * 1440 + i64::from(utc.hour) * 60 + i64::from(utc.minute);
            let local_date = CivilDate {
                year: i32::from(local_st.wYear),
                month: u8::try_from(local_st.wMonth).unwrap_or(12).clamp(1, 12),
                day: u8::try_from(local_st.wDay).unwrap_or(31).clamp(1, 31),
            };
            let local_mins = days_from_civil(local_date) * 1440
                + i64::from(local_st.wHour) * 60
                + i64::from(local_st.wMinute);
            return i32::try_from((local_mins - utc_mins).clamp(-1440, 1440)).unwrap_or(0);
        }
        0
    }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct PosixTm {
            tm_sec: std::os::raw::c_int,
            tm_min: std::os::raw::c_int,
            tm_hour: std::os::raw::c_int,
            tm_mday: std::os::raw::c_int,
            tm_mon: std::os::raw::c_int,
            tm_year: std::os::raw::c_int,
            _rest: [std::os::raw::c_int; 16],
        }
        unsafe extern "C" {
            fn localtime_r(timep: *const i64, result: *mut PosixTm) -> *mut PosixTm;
        }
        let secs = unix_ms.div_euclid(1_000);
        let mut tm = PosixTm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 1,
            tm_mon: 0,
            tm_year: 70,
            _rest: [0; 16],
        };
        let ptr = unsafe { localtime_r(&secs, &mut tm) };
        if !ptr.is_null() {
            let utc = civil_datetime_from_unix_ms(unix_ms, 0);
            let utc_mins =
                days_from_civil(utc.date) * 1440 + i64::from(utc.hour) * 60 + i64::from(utc.minute);
            let local_date = CivilDate {
                year: tm.tm_year + 1900,
                month: ((tm.tm_mon + 1) as u8).clamp(1, 12),
                day: (tm.tm_mday as u8).clamp(1, 31),
            };
            let local_mins = days_from_civil(local_date) * 1440
                + i64::from(tm.tm_hour) * 60
                + i64::from(tm.tm_min);
            return i32::try_from((local_mins - utc_mins).clamp(-1440, 1440)).unwrap_or(0);
        }
        0
    }
    #[cfg(not(any(target_os = "windows", unix)))]
    {
        let _ = unix_ms;
        0
    }
}
