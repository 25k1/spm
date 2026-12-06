pub mod config;
pub mod render;
pub mod speech;
pub mod voices;

#[cfg(windows)]
mod com;

#[cfg(windows)]
pub use com::registry;
