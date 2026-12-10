use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::warn;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use crate::core::models::{AudioDeviceInfo, WavHeader};
use crate::core::pipeline::AudioPlayer;

const LATENCY_100NS: i64 = 600_000; // 60ms

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn new() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self { should_uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            // 既に別アパートメントモデルで初期化済みの場合は Uninitialize しない
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("CoInitializeEx 失敗: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct PlaybackJob {
    handle: tokio::runtime::Handle,
    header: WavHeader,
    chunk_rx: mpsc::Receiver<Vec<u8>>,
    volume: f32,
    output_device_id: Option<String>,
    interrupt_token: CancellationToken,
    abort_token: CancellationToken,
    stop_flag: Arc<AtomicBool>,
}

/// WASAPI 共有モードによる低遅延ストリーミング再生実装 (SPEC §3.1, §6.1)
pub struct WasapiAudioPlayer {
    active_stop: Mutex<Option<Arc<AtomicBool>>>,
}

impl WasapiAudioPlayer {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            active_stop: Mutex::new(None),
        })
    }

    fn build_device(
        enumerator: &IMMDeviceEnumerator,
        output_device_id: Option<&str>,
    ) -> Result<IMMDevice, String> {
        if let Some(id) = output_device_id.filter(|s| !s.trim().is_empty()) {
            let h_id = HSTRING::from(id);
            match unsafe { enumerator.GetDevice(&h_id) } {
                Ok(dev) => return Ok(dev),
                Err(err) => {
                    warn!(device_id = %id, error = %err, "指定された出力デバイスが利用できないため既定デバイスへフォールバックします");
                }
            }
        }

        unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .map_err(|e| format!("既定オーディオ出力デバイスの取得に失敗しました: {e}"))
    }

    fn play_blocking(job: PlaybackJob) -> Result<(), String> {
        let PlaybackJob {
            handle,
            header,
            mut chunk_rx,
            volume,
            output_device_id,
            interrupt_token,
            abort_token,
            stop_flag,
        } = job;
        let _com = ComGuard::new()?;

        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(|e| format!("MMDeviceEnumerator 作成失敗: {e}"))?;

        let device = Self::build_device(&enumerator, output_device_id.as_deref())?;
        let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
            .map_err(|e| format!("IAudioClient Activate 失敗: {e}"))?;

        let block_align = (header.channels * (header.bits_per_sample / 8)).max(1);
        let wfx = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: header.channels,
            nSamplesPerSec: header.sample_rate,
            nAvgBytesPerSec: header.sample_rate * (block_align as u32),
            nBlockAlign: block_align,
            wBitsPerSample: header.bits_per_sample,
            cbSize: 0,
        };

        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

        unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                LATENCY_100NS,
                0,
                &wfx,
                None,
            )
        }
        .map_err(|e| format!("IAudioClient Initialize 失敗: {e}"))?;

        let event_raw = unsafe { CreateEventW(None, false, false, None) }
            .map_err(|e| format!("CreateEventW 失敗: {e}"))?;
        let _event_guard = HandleGuard(event_raw);

        unsafe { audio_client.SetEventHandle(event_raw) }
            .map_err(|e| format!("SetEventHandle 失敗: {e}"))?;

        let buffer_frames = unsafe { audio_client.GetBufferSize() }
            .map_err(|e| format!("GetBufferSize 失敗: {e}"))?;
        let render_client: IAudioRenderClient = unsafe { audio_client.GetService() }
            .map_err(|e| format!("IAudioRenderClient 取得失敗: {e}"))?;

        let clamped_volume = volume.clamp(0.0, 2.0);
        let mut pending: VecDeque<u8> = VecDeque::with_capacity(32768);
        let mut stream_eof = false;
        let mut started = false;

        // 最初のチャンクが届くまで待機し、届いた瞬間に再生開始する
        while !stream_eof
            && pending.len() < block_align as usize
            && !is_stopped(&stop_flag, &abort_token, &interrupt_token)
        {
            let next_chunk = handle.block_on(async {
                tokio::select! {
                    _ = abort_token.cancelled() => None,
                    _ = interrupt_token.cancelled() => None,
                    c = chunk_rx.recv() => Some(c),
                }
            });

            match next_chunk {
                None => break,
                Some(None) => stream_eof = true,
                Some(Some(mut bytes)) => {
                    if header.bits_per_sample == 16 && (clamped_volume - 1.0).abs() > 0.001 {
                        apply_pcm16_volume(&mut bytes, clamped_volume);
                    }
                    pending.extend(bytes);
                }
            }
        }

        if is_aborted(&stop_flag, &abort_token) {
            return Err("再生が中断されました".to_string());
        }

        if pending.len() < block_align as usize && stream_eof {
            return Ok(());
        }

        let max_pending_bytes = (header.sample_rate as usize) * (block_align as usize) * 20;

        while !is_stopped(&stop_flag, &abort_token, &interrupt_token) {
            // 受信可能なチャンクを吸い上げる（過剰バッファ回避のため20秒分で緩やかに制限）
            if !stream_eof && pending.len() < max_pending_bytes {
                loop {
                    match chunk_rx.try_recv() {
                        Ok(mut bytes) => {
                            if header.bits_per_sample == 16 && (clamped_volume - 1.0).abs() > 0.001 {
                                apply_pcm16_volume(&mut bytes, clamped_volume);
                            }
                            pending.extend(bytes);
                            if pending.len() >= max_pending_bytes {
                                break;
                            }
                        }
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => {
                            stream_eof = true;
                            break;
                        }
                    }
                }
            }

            let padding = unsafe { audio_client.GetCurrentPadding() }.unwrap_or(0);
            let available_frames = buffer_frames.saturating_sub(padding);
            let available_pcm_frames = (pending.len() / (block_align as usize)) as u32;
            let frames_to_write = available_frames.min(available_pcm_frames);

            if frames_to_write > 0 {
                let bytes_to_write = (frames_to_write as usize) * (block_align as usize);
                unsafe {
                    let dst_ptr = render_client
                        .GetBuffer(frames_to_write)
                        .map_err(|e| format!("GetBuffer 失敗: {e}"))?;
                    let dst_slice = std::slice::from_raw_parts_mut(dst_ptr, bytes_to_write);
                    for dst in dst_slice.iter_mut() {
                        *dst = pending.pop_front().unwrap_or(0);
                    }
                    render_client
                        .ReleaseBuffer(frames_to_write, 0)
                        .map_err(|e| format!("ReleaseBuffer 失敗: {e}"))?;
                }

                if !started {
                    unsafe { audio_client.Start() }
                        .map_err(|e| format!("IAudioClient Start 失敗: {e}"))?;
                    started = true;
                }
            } else if stream_eof && pending.len() < block_align as usize {
                // ストリーム終端＆残りサンプル書き込み完了
                break;
            } else if started {
                // ハードウェアコールバックまたは最大 20ms 待機
                unsafe {
                    let _ = WaitForSingleObject(event_raw, 20);
                }
                // チャンク到着待ちでバッファが空のままなら短い待機
                if !stream_eof && pending.len() < block_align as usize {
                    if let Ok(Some(mut bytes)) = handle.block_on(async {
                        tokio::select! {
                            _ = abort_token.cancelled() => Err(()),
                            _ = interrupt_token.cancelled() => Err(()),
                            c = tokio::time::timeout(std::time::Duration::from_millis(20), chunk_rx.recv()) => {
                                Ok(c.ok().flatten())
                            }
                        }
                    }) {
                        if header.bits_per_sample == 16 && (clamped_volume - 1.0).abs() > 0.001 {
                            apply_pcm16_volume(&mut bytes, clamped_volume);
                        }
                        pending.extend(bytes);
                    }
                }
            }
        }

        if is_aborted(&stop_flag, &abort_token) {
            if started {
                unsafe {
                    let _ = audio_client.Stop();
                    let _ = audio_client.Reset();
                }
            }
            return Err("再生が中断されました".to_string());
        }

        // 正常終了時はハードウェア再生バッファが空になるまで待機して語尾切れを防ぐ
        if started && !interrupt_token.is_cancelled() && !stop_flag.load(Ordering::Relaxed) {
            while !is_stopped(&stop_flag, &abort_token, &interrupt_token) {
                let padding = unsafe { audio_client.GetCurrentPadding() }.unwrap_or(0);
                if padding == 0 {
                    break;
                }
                unsafe {
                    if WaitForSingleObject(event_raw, 15) != WAIT_OBJECT_0 {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
            }
            if !is_aborted(&stop_flag, &abort_token) && !interrupt_token.is_cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
        }

        if started {
            unsafe {
                let _ = audio_client.Stop();
            }
        }

        Ok(())
    }
}

impl AudioPlayer for WasapiAudioPlayer {
    fn get_output_devices(&self) -> Vec<AudioDeviceInfo> {
        let mut devices = vec![AudioDeviceInfo {
            id: String::new(),
            name: "既定の出力デバイス (Windows 既定)".to_string(),
        }];

        let Ok(_com) = ComGuard::new() else {
            return devices;
        };

        let enumerator: Result<IMMDeviceEnumerator, _> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        let Ok(enumerator) = enumerator else {
            warn!("オーディオデバイス列挙用の MMDeviceEnumerator 作成に失敗しました");
            return devices;
        };

        let Ok(collection) = (unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }) else {
            return devices;
        };

        let count = unsafe { collection.GetCount() }.unwrap_or(0);
        for i in 0..count {
            let Ok(device) = (unsafe { collection.Item(i) }) else {
                continue;
            };
            let Ok(id_pwstr) = (unsafe { device.GetId() }) else {
                continue;
            };
            let id = unsafe { pwstr_to_string_and_free(id_pwstr) };

            let friendly_name = unsafe {
                device
                    .OpenPropertyStore(STGM_READ)
                    .ok()
                    .and_then(|store| {
                        let mut prop = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
                        let name_pwstr = PropVariantToStringAlloc(&prop).ok();
                        let _ = PropVariantClear(&mut prop);
                        name_pwstr.map(|p| pwstr_to_string_and_free(p))
                    })
            }
            .unwrap_or_else(|| id.clone());

            if !id.is_empty() {
                devices.push(AudioDeviceInfo {
                    id,
                    name: friendly_name,
                });
            }
        }

        devices
    }

    fn play_pcm_stream(
        &self,
        header: WavHeader,
        chunk_rx: mpsc::Receiver<Vec<u8>>,
        volume: f32,
        output_device_id: Option<String>,
        interrupt_token: CancellationToken,
        abort_token: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            let stop_flag = Arc::new(AtomicBool::new(false));
            {
                let mut guard = self.active_stop.lock().expect("active_stop lock poisoned");
                *guard = Some(Arc::clone(&stop_flag));
            }

            let handle = tokio::runtime::Handle::current();
            let stop_flag_thread = Arc::clone(&stop_flag);
            let res = tokio::task::spawn_blocking(move || {
                Self::play_blocking(PlaybackJob {
                    handle,
                    header,
                    chunk_rx,
                    volume,
                    output_device_id,
                    interrupt_token,
                    abort_token,
                    stop_flag: stop_flag_thread,
                })
            })
            .await
            .map_err(|e| format!("再生スレッドエラー: {e}"))?;

            let mut guard = self.active_stop.lock().expect("active_stop lock poisoned");
            if guard.as_ref().is_some_and(|a| Arc::ptr_eq(a, &stop_flag)) {
                *guard = None;
            }

            res
        })
    }

    fn stop_playback(&self) {
        let guard = self.active_stop.lock().expect("active_stop lock poisoned");
        if let Some(flag) = &*guard {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

unsafe fn pwstr_to_string_and_free(pwstr: PWSTR) -> String {
    let s = pwstr.to_string().unwrap_or_default();
    CoTaskMemFree(Some(pwstr.0 as *const _));
    s
}

fn apply_pcm16_volume(pcm_bytes: &mut [u8], volume: f32) {
    let aligned_len = pcm_bytes.len() & !1;
    let (chunks, _) = pcm_bytes[..aligned_len].as_chunks_mut::<2>();
    for chunk in chunks {
        let sample = i16::from_le_bytes([chunk[0], chunk[1]]);
        let scaled = ((sample as f32) * volume).round();
        let clamped = scaled.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        let out = clamped.to_le_bytes();
        chunk[0] = out[0];
        chunk[1] = out[1];
    }
}

fn is_aborted(stop_flag: &AtomicBool, abort_token: &CancellationToken) -> bool {
    stop_flag.load(Ordering::Relaxed) || abort_token.is_cancelled()
}

fn is_stopped(
    stop_flag: &AtomicBool,
    abort_token: &CancellationToken,
    interrupt_token: &CancellationToken,
) -> bool {
    is_aborted(stop_flag, abort_token) || interrupt_token.is_cancelled()
}
