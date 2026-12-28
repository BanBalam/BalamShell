//! Volume, outputs, microphones, active call detection, and per-app volume control.
#![allow(non_snake_case)] // for `IPolicyConfig`, whose names are not ours
use crate::util::{process_path, take};
use crate::Post;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub headphones: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Program path, or empty for system sounds.
    pub exe: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct CallSession {
    /// Program path holding an active capture session.
    pub exe: String,
    /// Friendly app name (e.g. "Discord", "Teams", "Zoom", "Brave").
    pub name: String,
    pub pid: u32,
    /// Whether the call app's render output session is currently muted.
    pub app_muted: bool,
    /// Unix timestamp (seconds) when the call session became active.
    pub started_at: i64,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sound {
    pub volume: f32,
    pub muted: bool,
    /// Id of the output in use; empty when there is none.
    pub device: String,
    pub devices: Vec<Device>,
    /// Id of the default capture microphone; empty when there is none.
    pub input_device: String,
    pub inputs: Vec<Device>,
    pub mic_muted: bool,
    pub sessions: Vec<Session>,
    /// Active voice/video call session detected on `eCapture`, if any.
    pub call: Option<CallSession>,
    /// Real-time peak levels `(you_mic, others_render)` in `0.0..=1.0`, polled at ~20 Hz
    /// ONLY while the call panel is open (`0.0` when closed).
    pub meters: (f32, f32),
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    Volume(f32),
    /// Change by hundredths.
    Step(i32),
    ToggleMute,
    Device(String),
    /// Switch the default capture microphone (`eCommunications` + `eConsole`).
    InputDevice(String),
    ToggleMicMute,
    MicMute(bool),
    Session(String, f32),
    /// Adjust per-app `ISimpleAudioVolume` by percentage points (e.g. ±4%).
    SessionStep {
        exe: String,
        delta_pct: i32,
    },
    SessionMute(String, bool),
    /// Keep the per-app list fresh; only while someone is looking at it.
    Watch(bool),
    /// Poll ~20 Hz peak meters ONLY while the Call panel is open (`0%` CPU when closed).
    CallPanelOpen(bool),
}

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient, IAudioSessionNotification, IAudioSessionEvents)]
struct Listener(Box<dyn Fn()>);
impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.0();
        Ok(())
    }
}
impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}
impl IAudioSessionNotification_Impl for Listener_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.0();
        Ok(())
    }
}
impl IAudioSessionEvents_Impl for Listener_Impl {
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn devices_for(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<Vec<Device>> {
    unsafe {
        let c = e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let mut out = vec![];
        for i in 0..c.GetCount()? {
            let d = c.Item(i)?;
            let p = d.OpenPropertyStore(STGM_READ)?;
            let key = PROPERTYKEY { fmtid: DEVPKEY_Device_FriendlyName.fmtid, pid: DEVPKEY_Device_FriendlyName.pid };
            let form = p.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|v| u32::try_from(&v).ok()).unwrap_or(1);
            out.push(Device { id: take(d.GetId()?), name: p.GetValue(&key)?.to_string(), headphones: matches!(form as i32, 3 | 5) });
        }
        Ok(out)
    }
}

/// Classifies an executable holding an active microphone capture session into `(priority, friendly_name)`.
/// Dedicated voice/video apps rank ahead of browsers; recording utilities and OS services are excluded.
pub fn classify_call_app(exe: &str) -> Option<(u8, &'static str)> {
    let stem = std::path::Path::new(exe).file_stem()?.to_string_lossy().to_ascii_lowercase();
    match stem.as_str() {
        "discord" | "discordptb" | "discordcanary" | "vesktop" => Some((0, "Discord")),
        "teams" | "ms-teams" => Some((0, "Teams")),
        "zoom" => Some((0, "Zoom")),
        "slack" => Some((0, "Slack")),
        "telegram" => Some((0, "Telegram")),
        "whatsapp" => Some((0, "WhatsApp")),
        "webex" | "cisco_webex" | "ciscocollabhost" => Some((0, "Webex")),
        "signal" => Some((0, "Signal")),
        "skype" => Some((0, "Skype")),
        "ts3client_win64" | "ts3client_win32" | "teamspeak" => Some((0, "TeamSpeak")),
        "mumble" => Some((0, "Mumble")),
        "element" => Some((0, "Element")),
        "brave" => Some((1, "Brave")),
        "chrome" => Some((1, "Chrome")),
        "msedge" => Some((1, "Edge")),
        "firefox" => Some((1, "Firefox")),
        "opera" => Some((1, "Opera")),
        "vivaldi" => Some((1, "Vivaldi")),
        "arc" => Some((1, "Arc")),
        _ => None,
    }
}

type Control = (IAudioSessionControl2, ISimpleAudioVolume, String);
fn controls(d: &IMMDevice) -> Result<Vec<Control>> {
    unsafe {
        let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
        let l = m.GetSessionEnumerator()?;
        let mut out = vec![];
        for i in 0..l.GetCount()? {
            let c: IAudioSessionControl2 = l.GetSession(i)?.cast()?;
            if c.GetState()? == AudioSessionStateExpired {
                continue;
            }
            let exe = if c.IsSystemSoundsSession().0 == 0 { String::new() } else { c.GetProcessId().ok().and_then(process_path).unwrap_or_default() };
            if exe.is_empty() && c.IsSystemSoundsSession().0 != 0 {
                continue;
            }
            let v = c.cast()?;
            out.push((c, v, exe));
        }
        Ok(out)
    }
}
fn sessions(d: &IMMDevice) -> Vec<Session> {
    let mut out: Vec<Session> = vec![];
    for (c, v, exe) in controls(d).unwrap_or_default() {
        unsafe {
            let s = Session { exe, volume: v.GetMasterVolume().unwrap_or(1.0), muted: v.GetMute().is_ok_and(|m| m.as_bool()), playing: c.GetState().is_ok_and(|s| s == AudioSessionStateActive) };
            match out.iter_mut().find(|o| o.exe == s.exe) {
                Some(o) => o.playing |= s.playing,
                None => out.push(s),
            }
        }
    }
    out.sort_by_key(|s| (s.exe.is_empty(), !s.playing, s.exe.to_lowercase()));
    out
}

/// Tracks which programs use a microphone.
pub struct Ears {
    e: IMMDeviceEnumerator,
    listener: ComObject<Listener>,
    /// Our event subscriptions. Must be kept alive, and renewed on each call to `recording`.
    held: Vec<(IAudioSessionManager2, Vec<Control>)>,
}
impl Ears {
    /// `changed` is called on other threads and must return at once. After it, ask `recording` again.
    pub fn new(changed: impl Fn() + 'static) -> Result<Ears> {
        let ears = Ears { e: enumerator()?, listener: ComObject::new(Listener(Box::new(changed))), held: vec![] };
        unsafe { ears.e.RegisterEndpointNotificationCallback(&ears.listener.to_interface::<IMMNotificationClient>())? };
        Ok(ears)
    }
    /// Register before reading so we don't miss any events.
    pub fn recording(&mut self) -> Vec<String> {
        self.recording_with_pids().into_iter().map(|(exe, _)| exe).collect()
    }
    /// Returns deduplicated `(exe, pid)` pairs for every currently active capture session.
    pub fn recording_with_pids(&mut self) -> Vec<(String, u32)> {
        let (on_new, on_state): (IAudioSessionNotification, IAudioSessionEvents) = (self.listener.to_interface(), self.listener.to_interface());
        let mut out: Vec<(String, u32)> = vec![];
        unsafe {
            for (m, list) in self.held.drain(..) {
                let _ = m.UnregisterSessionNotification(&on_new);
                list.iter().for_each(|c| drop(c.0.UnregisterAudioSessionNotification(&on_state)));
            }
            let Ok(all) = self.e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return out };
            for d in (0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()) {
                let Ok(m) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                let _ = m.RegisterSessionNotification(&on_new);
                // Looks unused, but Windows only reports new sessions after we've counted the existing ones...
                let _ = m.GetSessionEnumerator().and_then(|l| l.GetCount());
                let list = controls(&d).unwrap_or_default();
                for (c, _, exe) in &list {
                    let _ = c.RegisterAudioSessionNotification(&on_state);
                    if !exe.is_empty() && c.GetState().is_ok_and(|s| s == AudioSessionStateActive) {
                        let pid = c.GetProcessId().unwrap_or(0);
                        if !out.iter().any(|(e, _)| e.eq_ignore_ascii_case(exe)) {
                            out.push((exe.clone(), pid));
                        }
                    }
                }
                self.held.push((m, list));
            }
        }
        out.sort_by_key(|a| a.0.to_lowercase());
        out
    }
}

fn pick_call(active_capture: &[(String, u32)], prev: Option<&CallSession>, render_sessions: &[Session], now: i64) -> Option<CallSession> {
    let mut best: Option<(u8, &str, &str, u32)> = None;
    for (exe, pid) in active_capture {
        let Some((prio, label)) = classify_call_app(exe) else { continue };
        let better = match best {
            None => true,
            Some((bp, _, _, _)) => prio < bp,
        };
        if better {
            best = Some((prio, exe.as_str(), label, *pid));
        }
    }
    let (_, exe, name, pid) = best?;
    let started_at = prev.filter(|p| p.exe.eq_ignore_ascii_case(exe)).map_or(now, |p| p.started_at);
    let app_muted = render_sessions.iter().filter(|s| s.exe.eq_ignore_ascii_case(exe)).any(|s| s.muted);
    Some(CallSession { exe: exe.to_string(), name: name.to_string(), pid, app_muted, started_at })
}

fn peak_of_render_app(d: &IMMDevice, exe: &str) -> f32 {
    let mut peak = 0.0f32;
    for (c, _, session_exe) in controls(d).unwrap_or_default() {
        if !session_exe.eq_ignore_ascii_case(exe) {
            continue;
        }
        unsafe {
            if c.GetState().is_ok_and(|s| s == AudioSessionStateActive) {
                if let Ok(meter) = c.cast::<IAudioMeterInformation>() {
                    if let Ok(v) = meter.GetPeakValue() {
                        peak = peak.max(v.clamp(0.0, 1.0));
                    }
                }
            }
        }
    }
    peak
}

/// Runs until the sender is dropped.
pub fn start(post: Post<Sound>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("sound", move || unsafe {
        let Ok(e) = enumerator() else { return };
        let refresh = || {
            let own = own.clone();
            Listener(Box::new(move || drop(own.send(Cmd::Refresh))))
        };
        let on_volume: IAudioEndpointVolumeCallback = refresh().into();
        let on_mic_volume: IAudioEndpointVolumeCallback = refresh().into();
        let on_device: IMMNotificationClient = refresh().into();
        let _ = e.RegisterEndpointNotificationCallback(&on_device);
        let ears_tx = own.clone();
        let mut ears = Ears::new(move || drop(ears_tx.send(Cmd::Refresh))).ok();
        let mut open: Option<(IMMDevice, IAudioEndpointVolume, String)> = None;
        let mut open_in: Option<(IMMDevice, IAudioEndpointVolume, Option<IAudioMeterInformation>, String)> = None;
        let mut last = Sound::default();
        let mut active_call: Option<CallSession> = None;
        let mut watch = false;
        let mut call_panel = false;
        let mut next = Cmd::Refresh;
        // Taken from the queue, but not yet its turn.
        let mut kept = None;
        loop {
            let current = e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok();
            let id = current.as_ref().and_then(|d| d.GetId().ok()).map(take).unwrap_or_default();
            if open.as_ref().map_or("", |o| o.2.as_str()) != id {
                if let Some(o) = open.take() {
                    let _ = o.1.UnregisterControlChangeNotify(&on_volume);
                }
                if let Some(d) = current {
                    if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = v.RegisterControlChangeNotify(&on_volume);
                        open = Some((d, v, id.clone()));
                    }
                }
            }
            let current_in = e.GetDefaultAudioEndpoint(eCapture, eCommunications).or_else(|_| e.GetDefaultAudioEndpoint(eCapture, eConsole)).ok();
            let in_id = current_in.as_ref().and_then(|d| d.GetId().ok()).map(take).unwrap_or_default();
            if open_in.as_ref().map_or("", |o| o.3.as_str()) != in_id {
                if let Some(o) = open_in.take() {
                    let _ = o.1.UnregisterControlChangeNotify(&on_mic_volume);
                }
                if let Some(d) = current_in {
                    if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = v.RegisterControlChangeNotify(&on_mic_volume);
                        let meter = d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
                        open_in = Some((d, v, meter, in_id.clone()));
                    }
                }
            }
            if let Some((d, v, _)) = &open {
                match &next {
                    Cmd::Volume(x) => {
                        let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null());
                        let _ = v.SetMute(*x <= 0.001, std::ptr::null());
                    }
                    Cmd::Step(n) => {
                        let now = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                        let x = ((now * 100.0).round() + *n as f32) / 100.0;
                        let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null());
                        let _ = v.SetMute(x <= 0.001, std::ptr::null());
                    }
                    Cmd::ToggleMute => {
                        let m = v.GetMute().is_ok_and(|m| m.as_bool());
                        let _ = v.SetMute(!m, std::ptr::null());
                    }
                    Cmd::Session(exe, x) => {
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2.eq_ignore_ascii_case(exe)) {
                            let _ = s.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null());
                            let _ = s.SetMute(false, std::ptr::null());
                        }
                    }
                    Cmd::SessionStep { exe, delta_pct } => {
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2.eq_ignore_ascii_case(exe)) {
                            let cur = s.GetMasterVolume().unwrap_or(1.0);
                            let muted = s.GetMute().is_ok_and(|m| m.as_bool());
                            let base = if muted && *delta_pct > 0 { 0.0 } else { cur };
                            let next = (((base * 100.0).round() + *delta_pct as f32) / 100.0).clamp(0.0, 1.0);
                            let _ = s.SetMasterVolume(next, std::ptr::null());
                            let _ = s.SetMute(next <= 0.001, std::ptr::null());
                        }
                    }
                    Cmd::SessionMute(exe, m) => {
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2.eq_ignore_ascii_case(exe)) {
                            let _ = s.SetMute(*m, std::ptr::null());
                        }
                    }
                    _ => {}
                }
            }
            if let Some((_, mv, _, _)) = &open_in {
                match &next {
                    Cmd::ToggleMicMute => {
                        let m = mv.GetMute().is_ok_and(|m| m.as_bool());
                        let _ = mv.SetMute(!m, std::ptr::null());
                    }
                    Cmd::MicMute(m) => {
                        let _ = mv.SetMute(*m, std::ptr::null());
                    }
                    _ => {}
                }
            }
            match &next {
                Cmd::Device(id) => {
                    if let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL) {
                        let id = HSTRING::from(id);
                        for role in [eConsole, eMultimedia, eCommunications] {
                            let _ = p.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok();
                        }
                    }
                }
                Cmd::InputDevice(id) => {
                    if let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL) {
                        let id = HSTRING::from(id);
                        for role in [eCommunications, eConsole, eMultimedia] {
                            let _ = p.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok();
                        }
                    }
                }
                Cmd::Watch(w) => watch = *w,
                Cmd::CallPanelOpen(open_now) => call_panel = *open_now,
                _ => {}
            }
            let mut now = Sound { device: id, devices: devices_for(&e, eRender).unwrap_or_default(), input_device: in_id, inputs: devices_for(&e, eCapture).unwrap_or_default(), ..Default::default() };
            if let Some((_, mv, _, _)) = &open_in {
                now.mic_muted = mv.GetMute().is_ok_and(|m| m.as_bool());
            }
            let active_capture = ears.as_mut().map(|ea| ea.recording_with_pids()).unwrap_or_default();
            let render_needed = watch || call_panel || !active_capture.is_empty() || matches!(next, Cmd::SessionStep { .. } | Cmd::Session(..) | Cmd::SessionMute(..));
            if let Some((d, v, _)) = &open {
                now.volume = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                now.muted = v.GetMute().is_ok_and(|m| m.as_bool());
                if render_needed {
                    now.sessions = sessions(d);
                }
            }
            active_call = pick_call(&active_capture, active_call.as_ref(), &now.sessions, crate::util::now());
            now.call = active_call.clone();
            // Sample ~20 Hz peak meters ONLY while the Call panel is open (0% CPU when closed).
            if call_panel {
                let you = if now.mic_muted { 0.0 } else { open_in.as_ref().and_then(|o| o.2.as_ref()).and_then(|m| m.GetPeakValue().ok()).unwrap_or(0.0).clamp(0.0, 1.0) };
                let others = match (&open, &now.call) {
                    (Some((d, _, _)), Some(c)) if !now.muted && !c.app_muted => peak_of_render_app(d, &c.exe),
                    _ => 0.0,
                };
                now.meters = (you, others);
            }
            if now != last {
                last = now.clone();
                post(now);
            }
            next = match kept.take() {
                Some(c) => c,
                None => {
                    let wait = if call_panel {
                        rx.recv_timeout(Duration::from_millis(50))
                    } else if watch {
                        rx.recv_timeout(Duration::from_millis(900))
                    } else {
                        rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    };
                    match wait {
                        Ok(c) => c,
                        Err(RecvTimeoutError::Timeout) => Cmd::Refresh,
                        Err(_) => break,
                    }
                }
            };
            // A dragged slider sends many values; only the latest matters.
            while let Ok(c) = rx.try_recv() {
                match (&next, &c) {
                    (_, Cmd::Refresh) => {}
                    (Cmd::Refresh, _) | (Cmd::Volume(_), Cmd::Volume(_)) => next = c,
                    (Cmd::Session(a, _), Cmd::Session(b, _)) if a.eq_ignore_ascii_case(b) => next = c,
                    (Cmd::SessionStep { exe: a, delta_pct: da }, Cmd::SessionStep { exe: b, delta_pct: db }) if a.eq_ignore_ascii_case(b) => {
                        next = Cmd::SessionStep { exe: a.clone(), delta_pct: da + db };
                    }
                    (Cmd::Step(a), Cmd::Step(b)) => next = Cmd::Step(a + b),
                    _ => {
                        kept = Some(c);
                        break;
                    }
                }
            }
        }
        if let Some(o) = open.take() {
            let _ = o.1.UnregisterControlChangeNotify(&on_volume);
        }
        if let Some(o) = open_in.take() {
            let _ = o.1.UnregisterControlChangeNotify(&on_mic_volume);
        }
        let _ = e.UnregisterEndpointNotificationCallback(&on_device);
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_voice_and_browser_call_apps_and_ignores_recorders() {
        assert_eq!(classify_call_app(r"C:\Users\Ada\AppData\Local\Discord\app-1.0\Discord.exe"), Some((0, "Discord")));
        assert_eq!(classify_call_app(r"C:\Program Files\Teams\ms-teams.exe"), Some((0, "Teams")));
        assert_eq!(classify_call_app(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"), Some((1, "Brave")));
        assert_eq!(classify_call_app(r"C:\Program Files\obs-studio\bin\64bit\obs64.exe"), None);
        assert_eq!(classify_call_app(r"C:\Windows\System32\svchost.exe"), None);
    }

    #[test]
    fn pick_call_prioritizes_voice_app_preserves_start_time_and_tracks_mute() {
        let cap = vec![(r"C:\Program Files\Brave\brave.exe".into(), 100), (r"C:\Users\Ada\AppData\Local\Discord\Discord.exe".into(), 200)];
        let render = vec![Session { exe: r"C:\Users\Ada\AppData\Local\Discord\Discord.exe".into(), volume: 1.0, muted: true, playing: true }];
        let first = pick_call(&cap, None, &render, 1000).expect("should detect Discord");
        assert_eq!(first.name, "Discord");
        assert_eq!(first.started_at, 1000);
        assert!(first.app_muted);

        // Subsequent poll keeps the original started_at while the same call stays active.
        let second = pick_call(&cap, Some(&first), &[], 1045).expect("should stay active");
        assert_eq!(second.started_at, 1000);
        assert!(!second.app_muted);

        // Ending all capture sessions clears the call completely.
        assert_eq!(pick_call(&[], Some(&second), &[], 1050), None);
    }
}
