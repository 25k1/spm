pub mod config;
pub mod markup;
pub mod plan;
pub mod player;
pub mod session;
pub mod speaker;

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
mod driver;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
mod ducking;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
mod wasapi;
