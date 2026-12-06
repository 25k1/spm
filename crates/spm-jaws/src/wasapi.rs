#![allow(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use spm::SAMPLE_RATE;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, HWAVEOUT, IAudioClient, IAudioRenderClient,
    IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, eConsole, eRender, waveOutMessage,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::core::HSTRING;

use crate::player::Device;
use listener::Listener;

const NO_ERROR: u32 = 0;
const QUERY_INSTANCE_ID: u32 = 0x0811;
const QUERY_INSTANCE_ID_SIZE: u32 = 0x0812;

#[must_use]
pub(crate) fn endpoint_for_port(port: &str) -> Option<String> {
    let number: usize = port.trim().parse().ok()?;
    let device = HWAVEOUT(number as *mut std::ffi::c_void);
    let mut bytes = 0usize;
    unsafe {
        if waveOutMessage(Some(device), QUERY_INSTANCE_ID_SIZE, (&raw mut bytes) as usize, 0) != NO_ERROR || bytes < 2 {
            return None;
        }
        let mut id = vec![0u16; bytes / 2];
        if waveOutMessage(Some(device), QUERY_INSTANCE_ID, id.as_mut_ptr() as usize, bytes) != NO_ERROR {
            return None;
        }
        let end = id.iter().position(|&c| c == 0).unwrap_or(id.len());
        Some(String::from_utf16_lossy(&id[..end])).filter(|id| !id.is_empty())
    }
}

mod listener {
    #![expect(clippy::inline_always)]

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{DEVICE_STATE, EDataFlow, ERole, IMMNotificationClient, IMMNotificationClient_Impl, eConsole, eRender};
    use windows::core::{PCWSTR, implement};

    #[implement(IMMNotificationClient)]
    pub(super) struct Listener {
        pub(super) changed: Arc<AtomicBool>,
    }

    impl IMMNotificationClient_Impl for Listener_Impl {
        fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
            if flow == eRender && role == eConsole {
                self.changed.store(true, Ordering::SeqCst);
            }
            Ok(())
        }

        fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
            Ok(())
        }
    }
}

struct Following {
    enumerator: IMMDeviceEnumerator,
    listener: IMMNotificationClient,
    changed: Arc<AtomicBool>,
}

impl Drop for Following {
    fn drop(&mut self) {
        drop(unsafe { self.enumerator.UnregisterEndpointNotificationCallback(&self.listener) });
    }
}

const BUFFER_DURATION: i64 = 2_000_000;
const BYTES_PER_SAMPLE: u16 = 2;

pub(crate) struct Wasapi {
    client: IAudioClient,
    render: IAudioRenderClient,
    size: usize,
    started: bool,
    following: Option<Following>,
}

fn failed(what: &str) -> impl FnOnce(windows::core::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn frames(count: usize) -> Result<u32, String> {
    u32::try_from(count).map_err(|_| format!("{count} frames are too many"))
}

impl Wasapi {
    pub(crate) fn open(endpoint: Option<&str>) -> Result<Box<dyn Device>, String> {
        let format = WAVEFORMATEX {
            wFormatTag: u16::try_from(WAVE_FORMAT_PCM).unwrap_or(1),
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * u32::from(BYTES_PER_SAMPLE),
            nBlockAlign: BYTES_PER_SAMPLE,
            wBitsPerSample: BYTES_PER_SAMPLE * 8,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED);
            if initialized.is_err() {
                log::debug!("COM was already initialized differently: {initialized:?}");
            }
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(failed("cannot list audio devices"))?;
            let chosen = endpoint.and_then(|id| match enumerator.GetDevice(&HSTRING::from(id)) {
                Ok(device) => Some(device),
                Err(e) => {
                    log::warn!("the audio device chosen in JAWS is missing, using the default device: {e}");
                    None
                }
            });
            let following = chosen.is_none();
            let device: IMMDevice = match chosen {
                Some(device) => device,
                None => enumerator.GetDefaultAudioEndpoint(eRender, eConsole).map_err(failed("no default audio device"))?,
            };
            let name = device.GetId().map(|id| {
                let name = id.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id.0 as *const std::ffi::c_void));
                name
            });
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(failed("cannot activate the audio device"))?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER_DURATION, 0, &raw const format, None).map_err(failed("cannot open an audio stream"))?;
            let size = client.GetBufferSize().map_err(failed("no audio buffer size"))? as usize;
            let render: IAudioRenderClient = client.GetService().map_err(failed("no audio render client"))?;
            let following = if following {
                let changed = Arc::new(AtomicBool::new(false));
                let listener: IMMNotificationClient = Listener { changed: Arc::clone(&changed) }.into();
                match enumerator.RegisterEndpointNotificationCallback(&listener) {
                    Ok(()) => Some(Following { enumerator, listener, changed }),
                    Err(e) => {
                        log::warn!("cannot follow the default audio device: {e}");
                        None
                    }
                }
            } else {
                None
            };
            let kind = if following.is_some() { "the default device" } else { "the device chosen in JAWS" };
            log::info!("audio stream open on {kind} {}, {size} frames of buffer", name.unwrap_or_default());
            Ok(Box::new(Self { client, render, size, started: false, following }))
        }
    }

    fn padding(&self) -> Result<usize, String> {
        unsafe { self.client.GetCurrentPadding() }.map(|p| p as usize).map_err(failed("no audio padding"))
    }

    fn run(&mut self, running: bool) -> Result<(), String> {
        if running != self.started {
            unsafe { if running { self.client.Start() } else { self.client.Stop() } }.map_err(failed("cannot start or stop audio"))?;
            self.started = running;
        }
        Ok(())
    }
}

impl Device for Wasapi {
    fn free(&mut self) -> Result<usize, String> {
        Ok(self.size.saturating_sub(self.padding()?))
    }

    fn write(&mut self, samples: &[i16]) -> Result<(), String> {
        let count = frames(samples.len())?;
        unsafe {
            let buffer = self.render.GetBuffer(count).map_err(failed("no audio buffer"))?;
            std::ptr::copy_nonoverlapping(samples.as_ptr().cast::<u8>(), buffer, std::mem::size_of_val(samples));
            self.render.ReleaseBuffer(count, 0).map_err(failed("cannot release the audio buffer"))?;
        }
        self.run(true)
    }

    fn queued(&mut self) -> Result<usize, String> {
        self.padding()
    }

    fn clear(&mut self) -> Result<(), String> {
        self.run(false)?;
        unsafe { self.client.Reset() }.map_err(failed("cannot reset audio"))
    }

    fn pause(&mut self, paused: bool) -> Result<(), String> {
        let queued = self.padding()?;
        self.run(!paused && queued > 0)
    }

    fn idle(&mut self) -> Result<(), String> {
        self.run(false)
    }

    fn stale(&mut self) -> bool {
        self.following.as_ref().is_some_and(|f| f.changed.swap(false, Ordering::SeqCst))
    }
}
