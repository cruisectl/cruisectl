//! Real programs in real terminals. All homes and logins in here are made up.

pub(crate) use super::fake;

mod agent;
#[cfg(target_os = "linux")]
mod attacks;
mod covered;
mod ending;
mod engine_end;
mod escapes;
mod home;
mod killed_engine;
mod ours;
mod outside;
mod piped;
mod quiet;
mod refused;
mod seatbelt;
#[cfg(target_os = "linux")]
mod sockets;
mod talking;
