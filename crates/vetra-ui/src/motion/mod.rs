//! Vetra unified motion system: M3 Expressive tokens + GPUI physical springs.
//!
//! Motion hierarchy:
//! - **Effects** (`effects_fast_spring`, `effects_standard_spring`): critically damped
//!   ($\zeta = 1.0$) springs for colors, gradients, borders, and opacity — zero overshoot.
//! - **Spatial** (`spatial_fast_spring`, `spatial_standard_spring`): fast responsive
//!   ($\zeta \approx 0.94$) springs for movement, thumb travel, chevron rotation, and layout.
//! - **Asymmetric M3 curves** (`m3_standard`, `m3_emphasized_decelerate`, `m3_emphasized_accelerate`):
//!   deterministic entrance/exit easings for popups, dropdowns, closing tabs, and pages.

mod color;
mod curves;
mod interactive;
mod states;

#[cfg(test)]
mod tests;

pub use color::*;
pub use curves::*;
pub use interactive::*;
pub use states::*;
