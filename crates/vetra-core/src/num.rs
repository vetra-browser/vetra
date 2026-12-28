//! Explicit numeric conversion helpers with documented semantics.
//!
//! Centralizes the small set of intentional lossy conversions required at
//! UI geometry (`f32` <-> `i32`/`u32`/`usize`), color-channel (`f32` -> `u8`),
//! progress-math (`i64`/`u64` <-> `f64`/`f32`), and Win32/CEF FFI boundaries so
//! call sites stay readable without scattering bare `as` casts or per-site
//! `#[allow]` attributes.

/// Converts a finite pixel/layout `f32` value to `i32` (truncating toward zero).
///
/// Callers that want rounding should pass `value.round()`, `value.floor()`, or
/// `value.ceil()`.
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GPUI layout/coordinate f32 values are bounded to screen/window pixels well within i32 range"
)]
pub const fn f32_to_i32(value: f32) -> i32 {
    value as i32
}

/// Converts a non-negative `f32` value to `u32` (clamping negatives to `0`).
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "non-negative screen/size f32 values are clamped at 0 and bounded well within u32 range"
)]
pub const fn f32_to_u32(value: f32) -> u32 {
    if value <= 0.0 { 0 } else { value as u32 }
}

/// Converts a non-negative `f32` value to `u16` (clamping negatives to `0`).
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "non-negative UI metric/percentage f32 values are clamped at 0 and bounded within u16 range"
)]
pub const fn f32_to_u16(value: f32) -> u16 {
    if value <= 0.0 { 0 } else { value as u16 }
}

/// Converts a non-negative `f32` value to `u8` (clamping to `0..=255`).
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "color/alpha channel f32 values are clamped to 0..=255 before converting to u8"
)]
pub const fn f32_to_u8(value: f32) -> u8 {
    if value <= 0.0 {
        0
    } else if value >= 255.0 {
        255
    } else {
        value as u8
    }
}

/// Converts a non-negative `f32` value to `usize` (clamping negatives to `0`).
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "non-negative UI index/count f32 values are clamped at 0 and bounded within usize range"
)]
pub const fn f32_to_usize(value: f32) -> usize {
    if value <= 0.0 { 0 } else { value as usize }
}

/// Converts an `i32` coordinate or count to `f32` for GPUI layout math.
#[inline]
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "Win32/CEF pixel coordinates and UI counts fit well within f32's 24-bit exact integer range"
)]
pub const fn i32_to_f32(value: i32) -> f32 {
    value as f32
}

/// Converts a `u32` coordinate, dimension, or count to `f32` for GPUI layout math.
#[inline]
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "UI dimensions and counts fit well within f32's 24-bit exact integer range"
)]
pub const fn u32_to_f32(value: u32) -> f32 {
    value as f32
}

/// Converts a `usize` index or collection length to `f32` for GPUI layout math.
#[inline]
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "UI list indices and item counts fit well within f32's 24-bit exact integer range"
)]
pub const fn usize_to_f32(value: usize) -> f32 {
    value as f32
}

/// Converts an `i64` byte count or timestamp delta to `f64` for ratio/rate display.
#[inline]
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "byte counts and durations only need display-level double precision"
)]
pub const fn i64_to_f64(value: i64) -> f64 {
    value as f64
}

/// Converts a `u64` count or duration to `f64` for ratio/rate display.
#[inline]
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "byte counts and durations only need display-level double precision"
)]
pub const fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

/// Narrows an `f64` ratio or animation scalar to `f32`.
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "normalized UI ratios and animation scalars only need f32 precision"
)]
pub const fn f64_to_f32(value: f64) -> f32 {
    value as f32
}

/// Converts a finite `f64` value to `i32` (truncating toward zero).
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "bounded zoom/metric f64 values fit within i32 range"
)]
pub const fn f64_to_i32(value: f64) -> i32 {
    value as i32
}

/// Converts a non-negative `f64` value to `u64` (clamping negatives to `0`).
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "non-negative ETA/duration f64 values are clamped at 0 before converting to u64"
)]
pub const fn f64_to_u64(value: f64) -> u64 {
    if value <= 0.0 { 0 } else { value as u64 }
}

/// Converts a `usize` to `u32`, saturating at `u32::MAX` on 64-bit targets.
#[inline]
#[must_use]
pub fn usize_to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Converts a `usize` to `i32`, saturating at `i32::MAX`.
#[inline]
#[must_use]
pub fn usize_to_i32(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Converts a `usize` to `u16`, saturating at `u16::MAX`.
#[inline]
#[must_use]
pub fn usize_to_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// Converts a `u64` to `u32`, saturating at `u32::MAX`.
#[inline]
#[must_use]
pub fn u64_to_u32(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Converts a `u128` to `u64`, saturating at `u64::MAX`.
#[inline]
#[must_use]
pub fn u128_to_u64(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Converts a `u128` to `i64`, saturating at `i64::MAX`.
#[inline]
#[must_use]
pub fn u128_to_i64(value: u128) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Converts a signed `i32` to `usize`, clamping negatives to `0`.
#[inline]
#[must_use]
pub fn i32_to_usize(value: i32) -> usize {
    usize::try_from(value).unwrap_or(0)
}

/// Converts a signed `i32` to `u32`, clamping negatives to `0`.
#[inline]
#[must_use]
pub fn i32_to_u32(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

/// Converts a signed `i32` to `u16`, clamping to `0..=u16::MAX`.
#[inline]
#[must_use]
pub fn i32_to_u16(value: i32) -> u16 {
    u16::try_from(value.max(0)).unwrap_or(u16::MAX)
}

/// Converts a `u32` value to `u8`, saturating at `u8::MAX`.
#[inline]
#[must_use]
pub fn u32_to_u8(value: u32) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}

/// Extracts the low signed 16-bit coordinate from a Win32 `LPARAM`.
#[inline]
#[must_use]
pub fn lparam_lo_i16(lparam: isize) -> i32 {
    i32::from(
        u16::try_from(lparam.cast_unsigned() & 0xFFFF)
            .unwrap_or(0)
            .cast_signed(),
    )
}

/// Extracts the high signed 16-bit coordinate from a Win32 `LPARAM`.
#[inline]
#[must_use]
pub fn lparam_hi_i16(lparam: isize) -> i32 {
    i32::from(
        u16::try_from((lparam.cast_unsigned() >> 16) & 0xFFFF)
            .unwrap_or(0)
            .cast_signed(),
    )
}

/// Extracts the low 32 bits of a Win32 `isize` style word.
#[inline]
#[must_use]
pub fn isize_to_u32_low(value: isize) -> u32 {
    u32::try_from(value.cast_unsigned() & 0xFFFF_FFFF).unwrap_or(0)
}

/// Converts a `u32` bitmask/flag value into a Win32 `isize` (`LPARAM` / style word).
#[inline]
#[must_use]
#[expect(
    clippy::cast_possible_wrap,
    reason = "Win32 LPARAM/style flags are bit patterns packed into pointer-sized isize"
)]
pub const fn u32_to_isize(value: u32) -> isize {
    value as isize
}
