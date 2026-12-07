#![forbid(unsafe_code)]
//! Streaming parsers for Gaussian `.fchk` formatted checkpoints and `.log` / `.out` / `.log.gz` files.

pub mod fchk;
pub mod log;

pub use fchk::{FchkData, parse_fchk, parse_fchk_file};
pub use log::{
    AnharmonicBand, ElectronicTransition, GaussianLogData, NmrShielding, NormalMode,
    OptimizationStep, OrdRotation, PcmSummary, ScanPoint, parse_log_file, parse_log_reader,
};
