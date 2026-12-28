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

#[must_use]
pub fn civil_from_days(days_since_unix_epoch: i64) -> CivilDate {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = u32::try_from(z - era * 146_097).unwrap_or(0);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = i32::try_from(y + i64::from(m <= 2)).unwrap_or(i32::MAX);
    CivilDate {
        year,
        month: u8::try_from(m).unwrap_or(1),
        day: u8::try_from(d).unwrap_or(1),
    }
}

#[must_use]
pub fn days_from_civil(date: CivilDate) -> i64 {
    let y = i64::from(date.year) - i64::from(date.month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = u32::try_from(y - era * 400).unwrap_or(0);
    let m = u32::from(date.month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u32::from(date.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + i64::from(doe) - 719_468
}

#[must_use]
pub fn civil_datetime_from_unix_ms(unix_ms: i64, utc_offset_minutes: i32) -> CivilDateTime {
    let local_ms = unix_ms.saturating_add(i64::from(utc_offset_minutes) * MINUTE_MS);
    let days = local_ms.div_euclid(DAY_MS);
    let ms_of_day = local_ms.rem_euclid(DAY_MS);
    let total_minutes = u32::try_from(ms_of_day / MINUTE_MS).unwrap_or(0);
    let hour = u8::try_from((total_minutes / 60) % 24).unwrap_or(0);
    let minute = u8::try_from(total_minutes % 60).unwrap_or(0);
    CivilDateTime {
        date: civil_from_days(days),
        hour,
        minute,
    }
}

#[must_use]
pub fn local_day_start_unix_ms(now_ms: i64, utc_offset_minutes: i32) -> i64 {
    let offset_ms = i64::from(utc_offset_minutes) * MINUTE_MS;
    let local_ms = now_ms.saturating_add(offset_ms);
    let local_days = local_ms.div_euclid(DAY_MS);
    (local_days * DAY_MS).saturating_sub(offset_ms)
}

#[must_use]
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

#[must_use]
pub fn format_wall_time(hour: u8, minute: u8) -> String {
    format!("{hour:02}:{minute:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_days_round_trip_across_epoch_and_leap_years() {
        for date in [
            CivilDate {
                year: 1970,
                month: 1,
                day: 1,
            },
            CivilDate {
                year: 2000,
                month: 2,
                day: 29,
            },
            CivilDate {
                year: 2024,
                month: 2,
                day: 29,
            },
            CivilDate {
                year: 2026,
                month: 12,
                day: 31,
            },
            CivilDate {
                year: 2100,
                month: 3,
                day: 1,
            },
        ] {
            let days = days_from_civil(date);
            assert_eq!(civil_from_days(days), date);
        }
        assert_eq!(
            days_from_civil(CivilDate {
                year: 1970,
                month: 1,
                day: 1,
            }),
            0
        );
    }

    #[test]
    fn local_datetime_and_day_start_respect_positive_and_negative_utc_offsets() {
        // 2026-01-01 23:30 UTC -> 2026-01-02 02:30 at UTC+3, and 2026-01-01 18:30 at UTC-5.
        let base_days = days_from_civil(CivilDate {
            year: 2026,
            month: 1,
            day: 1,
        });
        let unix_ms = base_days * DAY_MS + 23 * HOUR_MS + 30 * MINUTE_MS;

        let plus3 = civil_datetime_from_unix_ms(unix_ms, 180);
        assert_eq!(
            plus3,
            CivilDateTime {
                date: CivilDate {
                    year: 2026,
                    month: 1,
                    day: 2,
                },
                hour: 2,
                minute: 30,
            }
        );

        let minus5 = civil_datetime_from_unix_ms(unix_ms, -300);
        assert_eq!(
            minus5,
            CivilDateTime {
                date: CivilDate {
                    year: 2026,
                    month: 1,
                    day: 1,
                },
                hour: 18,
                minute: 30,
            }
        );

        let day_start_plus3 = local_day_start_unix_ms(unix_ms, 180);
        assert_eq!(
            civil_datetime_from_unix_ms(day_start_plus3, 180),
            CivilDateTime {
                date: plus3.date,
                hour: 0,
                minute: 0,
            }
        );
        assert_eq!(format_wall_time(plus3.hour, plus3.minute), "02:30");
    }

    #[test]
    fn history_day_heading_formats_today_yesterday_and_dates() {
        let today = CivilDate {
            year: 2026,
            month: 5,
            day: 10,
        };
        let yesterday = CivilDate {
            year: 2026,
            month: 5,
            day: 9,
        };
        let earlier = CivilDate {
            year: 2025,
            month: 11,
            day: 3,
        };
        for lang in Language::ALL {
            assert_eq!(
                format_history_day_heading(today, today, *lang),
                lang.strings().history_today
            );
            assert_eq!(
                format_history_day_heading(yesterday, today, *lang),
                lang.strings().history_yesterday
            );
            let old = format_history_day_heading(earlier, today, *lang);
            assert!(old.contains("2025"), "expected year in {old:?}");
        }
    }
}
