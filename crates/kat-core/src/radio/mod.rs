//! The signal side of the core: IQ formats, filters, the burst detector and its AM and FM slicers,
//! and the CC1101 presets. No radio is opened here; the programs built on the core do that.

pub mod demodulator;
pub mod dsp;
pub mod iq_file;
pub mod modulator;
pub mod pipeline;
/// CC1101 RF presets and the modulation they imply.
pub mod preset;
/// Waveforms (OOK / 2-FSK on a digital offset), for simulation and tests.
pub mod tx;

pub use demodulator::{Demodulator, FmDemodulator, LevelDuration};
pub use modulator::Modulator;
