//! Hardware collectors. Each one is read-only and independent of the UI.
pub mod battery;
pub mod bluetooth;
pub mod cpu;
pub mod gpu;
pub mod memory;
pub mod netextra;
pub mod network;
pub mod process;
pub mod sensors;
pub mod smart;
pub mod smc;
pub mod storage;
