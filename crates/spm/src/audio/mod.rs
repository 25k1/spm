pub(crate) mod output;
pub(crate) mod pcm;
#[cfg(feature = "dictor")]
pub(crate) mod resampler;
pub(crate) mod stretcher;
pub(crate) mod trimmer;

pub const SAMPLE_RATE: u32 = 22050;
