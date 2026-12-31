//! Real programs in real terminals. All homes and logins in here are made up.

mod agent;
#[cfg(target_os = "linux")]
mod attacks;
mod covered;
mod ending;
mod engine_end;
mod escapes;
pub mod fake;
mod home;
mod killed_engine;
mod outside;
mod piped;
mod quiet;
mod refused;
#[cfg(target_os = "linux")]
mod sockets;
mod talking;
