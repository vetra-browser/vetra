use crate::i18n::Language;

pub const DAY_MS: i64 = 86_400_000;
pub const HOUR_MS: i64 = 3_600_000;
const MINUTE_MS: i64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CivilDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CivilDateTime {
    pub date: CivilDate,
    pub hour: u8,
    pub minute: u8,
}

pub fn civil_from_days(days_since_unix_epoch: i64) -> CivilDate {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    CivilDate {
        year,
        month: m as u8,
        day: d as u8,
    }
}

pub fn days_from_civil(date: CivilDate) -> i64 {
    let y = i64::from(date.year) - i64::from(date.month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m = u32::from(date.month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u32::from(date.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + i64::from(doe) - 719_468
}

pub fn civil_datetime_from_unix_ms(unix_ms: i64, utc_offset_minutes: i32) -> CivilDateTime {
    let local_ms = unix_ms.saturating_add(i64::from(utc_offset_minutes) * MINUTE_MS);
    let days = local_ms.div_euclid(DAY_MS);
    let ms_of_day = local_ms.rem_euclid(DAY_MS);
    let total_minutes = (ms_of_day / MINUTE_MS) as u32;
    let hour = ((total_minutes / 60) % 24) as u8;
    let minute = (total_minutes % 60) as u8;
    CivilDateTime {
        date: civil_from_days(days),
        hour,
        minute,
    }
}

pub fn local_day_start_unix_ms(now_ms: i64, utc_offset_minutes: i32) -> i64 {
    let offset_ms = i64::from(utc_offset_minutes) * MINUTE_MS;
    let local_ms = now_ms.saturating_add(offset_ms);
    let local_days = local_ms.div_euclid(DAY_MS);
    (local_days * DAY_MS).saturating_sub(offset_ms)
}

pub fn format_history_day_heading(date: CivilDate, today: CivilDate, language: Language) -> String {
    let today_days = days_from_civil(today);
    let target_days = days_from_civil(date);
    if target_days == today_days {
        return language.strings().history_today.to_string();
    }
    if target_days == today_days - 1 {
        return language.strings().history_yesterday.to_string();
    }
    language.format_history_date(date.day, date.month, date.year, date.year == today.year)
}

pub fn format_wall_time(hour: u8, minute: u8) -> String {
    format!("{hour:02}:{minute:02}")
}
