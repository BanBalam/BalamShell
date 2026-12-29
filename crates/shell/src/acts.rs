//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, panel_owner, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{quickadd, Rect};
use smooth_platform::{apps, audio, clipboard, media, net, notify, power, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn show_desktop(&mut self) {
        self.close(false);
        if !taskbar::toggle_desktop() {
            self.say(tr("Show desktop"), tr("That did not work"));
        } else if self.desktop_active() {
            if let Some(s) = self.desktop.surfaces.first() {
                crate::win::focus(s.hwnd);
            }
        }
    }
    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (self.st.cfg.bar.floating_panels && panel_owner(&w).is_some() || matches!(w, What::Widget(smooth_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => self.app(&id, at.monitor),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st);
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::ShowDesktop => self.show_desktop(),
            Act::CloseWindow(h) => {
                wins::close(h);
                self.st.wins.retain(|x| x.hwnd != h);
                self.st.switch.retain(|x| *x != h);
                self.switch_all.retain(|x| *x != h);
                self.st.selected = self.st.selected.min(self.st.switch.len().saturating_sub(1));
                self.dirty |= topic::ALL;
                self.after(Tick::Windows, 200);
            }

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::StopwatchStart => {
                self.st.stopwatch = Some(Stopwatch::start());
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER | topic::PILL;
            }
            Act::StopwatchToggle => {
                if let Some(sw) = &mut self.st.stopwatch {
                    sw.toggle();
                } else {
                    self.st.stopwatch = Some(Stopwatch::start());
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER | topic::PILL;
            }
            Act::StopwatchReset => {
                self.st.stopwatch = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER | topic::PILL;
            }
            Act::CycleKeyboardLayout => {
                util::cycle_keyboard_layout(self.st.active);
                self.st.keyboard_layout = util::keyboard_layout(self.st.active);
                self.dirty |= topic::CLOCK | topic::VIEW;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toast.as_ref().map(|t| &t.note)).cloned();
                self.dismiss(id);
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesClear => {
                self.to.notes(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                if on {
                    self.after(Tick::Rescan, 0);
                }
                self.dirty |= topic::NET;
            }
            Act::RefreshWifi => self.after(Tick::Rescan, 0),
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::BluetoothDevice(name, connect) => {
                let _ = self.to.net.send(net::Cmd::BluetoothToggle(name, connect));
                self.dirty |= topic::NET;
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::InputDevice(id) => {
                self.st.sound.input_device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::InputDevice(id));
                self.dirty |= topic::SOUND;
            }
            Act::CallToggleMic => {
                let next = !crate::views::call::mic_muted(&self.st);
                self.st.sound.mic_muted = next;
                let _ = self.to.audio.send(audio::Cmd::MicMute(next));
                if self.st.discord.authorized && self.st.sound.call.as_ref().is_some_and(crate::views::call::is_discord_call) {
                    self.st.discord.mute = Some(next);
                    let _ = self.to.discord.send(smooth_platform::discord_rpc::Cmd::SetVoiceSettings { mute: Some(next), deaf: None });
                }
                self.dirty |= topic::SOUND | topic::PILL;
            }
            Act::CallToggleSound => {
                let next = !crate::views::call::sound_off(&self.st);
                if let Some(call) = &mut self.st.sound.call {
                    call.app_muted = next;
                    let exe = call.exe.clone();
                    let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, next));
                } else {
                    self.st.sound.muted = next;
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                if self.st.discord.authorized && self.st.sound.call.as_ref().is_some_and(crate::views::call::is_discord_call) {
                    self.st.discord.deaf = Some(next);
                    let _ = self.to.discord.send(smooth_platform::discord_rpc::Cmd::SetVoiceSettings { mute: None, deaf: Some(next) });
                }
                self.dirty |= topic::SOUND | topic::PILL;
            }
            Act::CallOpenApp => {
                if let Some(call) = self.st.sound.call.clone() {
                    let target = self.st.wins.iter().find(|w| w.pid == call.pid || (!call.exe.is_empty() && w.exe.eq_ignore_ascii_case(&call.exe))).map(|w| w.hwnd);
                    self.close(false);
                    if let Some(h) = target {
                        wins::activate(h);
                    }
                }
            }
            Act::CallHangUp => {
                if self.st.discord.authorized && self.st.sound.call.as_ref().is_some_and(crate::views::call::is_discord_call) {
                    let _ = self.to.discord.send(smooth_platform::discord_rpc::Cmd::HangUp);
                    self.close(false);
                } else if let Some(call) = self.st.sound.call.clone() {
                    let target = self.st.wins.iter().find(|w| w.pid == call.pid || (!call.exe.is_empty() && w.exe.eq_ignore_ascii_case(&call.exe))).map(|w| w.hwnd);
                    self.close(false);
                    if let Some(h) = target {
                        wins::activate(h);
                    }
                }
            }
            Act::DiscordConnect => {
                let _ = self.to.discord.send(smooth_platform::discord_rpc::Cmd::Connect);
            }
            Act::DiscordDisconnect => {
                let _ = self.to.discord.send(smooth_platform::discord_rpc::Cmd::Disconnect);
            }
            Act::MinimizeDownloads => {
                self.st.downloads_minimized = true;
                if self.panel() == Some(&What::Widget(smooth_core::config::Island::Downloads)) {
                    self.close(false);
                }
                self.dirty |= topic::PILL | topic::VIEW;
            }
            Act::VDeskSwitch(idx) => {
                if idx < self.st.vdesks.len() && idx != self.st.vdesk_active {
                    let cur = self.st.vdesk_active;
                    // Save visible windows on the departing desktop and minimize them offscreen (ARW_HIDE).
                    let active_wins: Vec<isize> = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
                    for &h in &active_wins {
                        wins::minimize(h);
                    }
                    if let Some(slot) = self.st.vdesks.get_mut(cur) {
                        *slot = active_wins;
                    }
                    self.st.vdesk_active = idx;
                    let live: std::collections::HashSet<isize> = self.st.wins.iter().map(|w| w.hwnd).collect();
                    let to_show: Vec<isize> = self.st.vdesks.get(idx).cloned().unwrap_or_default().into_iter().filter(|h| live.contains(h)).collect();
                    if let Some(slot) = self.st.vdesks.get_mut(idx) {
                        *slot = to_show.clone();
                    }
                    for h in to_show {
                        wins::activate(h);
                    }
                }
                self.close(false);
            }
            Act::VDeskNew => {
                if self.st.vdesks.len() < 8 {
                    let cur = self.st.vdesk_active;
                    let active_wins: Vec<isize> = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
                    for &h in &active_wins {
                        wins::minimize(h);
                    }
                    if let Some(slot) = self.st.vdesks.get_mut(cur) {
                        *slot = active_wins;
                    }
                    self.st.vdesks.push(vec![]);
                    self.st.vdesk_active = self.st.vdesks.len() - 1;
                }
                self.close(false);
            }
            Act::VDeskClose(idx) => {
                if self.st.vdesks.len() > 1 && idx < self.st.vdesks.len() {
                    let orphans = self.st.vdesks.remove(idx);
                    if let Some(first) = self.st.vdesks.first_mut() {
                        first.extend(orphans);
                    }
                    if self.st.vdesk_active >= self.st.vdesks.len() {
                        self.st.vdesk_active = self.st.vdesks.len() - 1;
                    }
                    self.dirty |= topic::VIEW;
                }
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                let _ = self.to.audio.send(audio::Cmd::Watch(self.st.mixer));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                self.st.mode = Some(m);
                let _ = self.to.power.send(power::Pick::Mode(m));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                self.st.plans.iter_mut().for_each(|p| p.active = p.id == id);
                let _ = self.to.power.send(power::Pick::Plan(id));
                self.dirty |= topic::POWER;
            }
            Act::NightLight => {
                let next = !self.st.night_light.unwrap_or(false);
                if util::set_night_light(next) {
                    self.st.night_light = Some(next);
                } else {
                    // Only fall back to Settings when Windows has never initialized a CloudStore Night Light record.
                    util::thread("open", || {
                        util::open("ms-settings:nightlight");
                    });
                }
                self.dirty |= topic::VIEW;
            }
            Act::DisplayMode(m) => {
                self.st.display_mode = Some(m);
                util::thread("display-mode", move || {
                    util::set_display_mode(m);
                });
                self.dirty |= topic::VIEW;
            }
            Act::Access(tool) => {
                match tool {
                    util::AccessTool::Magnifier => self.st.access.magnifier ^= true,
                    util::AccessTool::Narrator => self.st.access.narrator ^= true,
                    util::AccessTool::Keyboard => self.st.access.keyboard ^= true,
                    util::AccessTool::HighContrast => self.st.access.high_contrast ^= true,
                    util::AccessTool::ColorFilters => self.st.access.color_filters ^= true,
                }
                util::thread("accessibility", move || util::toggle_accessibility(tool));
                self.dirty |= topic::VIEW;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                if self.st.cfg.general.balam_files_key && std::path::Path::new(&u).is_dir() {
                    if let Some(exe) = smooth_platform::backup::files_exe_path() {
                        let exe = exe.to_string_lossy().into_owned();
                        util::thread("balam-files", move || {
                            let _ = util::run(&exe, &format!("\"{u}\""), false);
                        });
                        return;
                    }
                }
                let shot = u.starts_with("ms-screenclip:");
                let is_settings = u.starts_with("ms-settings:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                        if util::ensure_shell_app_runtime() && util::open(&u) {
                            return;
                        }
                        let alias = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join(r"Microsoft\WindowsApps\SnippingTool.exe"));
                        if alias.filter(|p| p.is_file()).is_some_and(|p| util::run(&p.to_string_lossy(), "/clip", false)) {
                            return;
                        }
                        let _ = util::open("ms-screensketch:");
                        return;
                    }
                    if is_settings {
                        let _ = util::ensure_shell_app_runtime();
                    }
                    util::open(&u);
                });
            }
            Act::RunCommand(raw, admin) => {
                let cmd = util::expand_env_vars(raw.trim());
                if !cmd.is_empty() {
                    self.expect();
                    self.close(false);
                    let balam_files = self.st.cfg.general.balam_files_key;
                    util::thread("run-cmd", move || {
                        if balam_files && std::path::Path::new(&cmd).is_dir() {
                            if let Some(exe) = smooth_platform::backup::files_exe_path() {
                                let _ = util::run(&exe.to_string_lossy(), &format!("\"{cmd}\""), false);
                                return;
                            }
                        }
                        let (prog, args) = split_command_line(&cmd);
                        if !util::run(&prog, &args, admin) {
                            util::open(&cmd);
                        }
                    });
                }
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                if self.st.cfg.general.balam_files_key {
                    if let Some(exe) = smooth_platform::backup::files_exe_path() {
                        let exe = exe.to_string_lossy().into_owned();
                        util::thread("balam-files", move || {
                            let _ = util::run(&exe, &format!("/select,\"{p}\""), false);
                        });
                        return;
                    }
                }
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::FileCut(p) => {
                if !self.run.hands_off {
                    clipboard::cut_files(self.link_host(), &[p]);
                }
                self.close(true);
            }
            Act::FileCopy(p) => {
                if !self.run.hands_off {
                    clipboard::write(self.link_host(), &clipboard::Clip::Files(vec![p.clone()]));
                }
                self.close(true);
                self.say(tr("Copied"), &util::file_stem(&p));
            }
            Act::FileDelete(p) => {
                self.close(false);
                if !self.run.hands_off {
                    let link = self.link.clone();
                    util::thread("recycle", move || {
                        util::recycle(&p);
                        link.send(jobs::Msg::DesktopChanged);
                    });
                }
            }
            Act::OpenSubmenu(m) => {
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y);
            }
            Act::DesktopToggleIcons => {
                self.desktop.toggle_show_icons();
                self.st.desktop_show_icons = self.desktop.layout.show_icons;
            }
            Act::DesktopIconSize(size) => {
                self.desktop.set_icon_size(size);
                self.st.desktop_icon_size = size;
            }
            Act::DesktopSort(by) => {
                self.desktop.sort(by);
            }
            Act::DesktopRefresh => {
                jobs::desktop_scan(&self.link);
            }
            Act::DesktopNewFolder => {
                if let Some(created) = smooth_platform::desktop_fs::create_new_folder(tr("New folder")) {
                    self.desktop.set_entries(smooth_platform::desktop_fs::scan_desktop());
                    self.desktop.begin_rename_path(&created.to_string_lossy());
                }
            }
            Act::DesktopNewText => {
                if let Some(created) = smooth_platform::desktop_fs::create_new_text_file(tr("New Text Document")) {
                    self.desktop.set_entries(smooth_platform::desktop_fs::scan_desktop());
                    self.desktop.begin_rename_path(&created.to_string_lossy());
                }
            }
            Act::DesktopNewShell(idx) => {
                if let (Some(item), Some(dir)) = (self.st.shell_new_items.get(idx).cloned(), smooth_platform::desktop_fs::user_desktop_dir()) {
                    if let Ok(Some(created)) = smooth_platform::shell_new::create_shell_new(&dir, &item) {
                        self.desktop.set_entries(smooth_platform::desktop_fs::scan_desktop());
                        self.desktop.begin_rename_path(&created.to_string_lossy());
                    }
                }
            }
            Act::DesktopPaste => {
                if !self.run.hands_off {
                    let owner = self.link_host();
                    let link = self.link.clone();
                    util::thread("desktop-paste", move || {
                        if smooth_platform::desktop_fs::paste_files_to_desktop(owner) > 0 {
                            link.send(crate::jobs::Msg::DesktopChanged);
                        }
                    });
                }
            }
            Act::DesktopAutoArrange => {
                self.desktop.sort(smooth_core::desktop::SortBy::Name);
            }
            Act::DesktopTerminal => {
                if let Some(dir) = smooth_platform::desktop_fs::user_desktop_dir() {
                    let d = dir.to_string_lossy().into_owned();
                    util::thread("terminal", move || smooth_platform::shell_new::open_terminal_at(&d));
                }
            }
            Act::DesktopTerminalAt(path) => {
                util::thread("terminal", move || smooth_platform::shell_new::open_terminal_at(&path));
            }
            Act::DesktopOpenEditor(exe, path) => {
                util::thread("editor", move || {
                    let _ = util::run(&exe, &format!("\"{path}\""), false);
                });
            }
            Act::DesktopMoreWindows(target) => {
                let path = target.or_else(|| smooth_platform::desktop_fs::user_desktop_dir().map(|p| p.to_string_lossy().into_owned()));
                if let Some(p) = path {
                    let (sx, sy) = self.pointer();
                    let hwnd = self.desktop.surfaces.first().map_or(self.link_host(), |s| s.hwnd);
                    self.close_menu();
                    smooth_platform::shell_new::show_windows_context_menu(hwnd, &p, sx, sy);
                }
            }
            Act::DesktopOpenWith(path) => {
                util::thread("open-with", move || smooth_platform::shell_new::open_with_dialog(&path));
            }
            Act::DesktopRunAdmin(path) => {
                util::thread("run-admin", move || {
                    let _ = util::run(&path, "", true);
                });
            }
            Act::DesktopRename(path) => {
                self.desktop.begin_rename_path(&path);
            }
            Act::DesktopCompress(path) => {
                let link = self.link.clone();
                util::thread("zip", move || {
                    let _ = smooth_platform::desktop_fs::compress_to_zip(&path);
                    link.send(jobs::Msg::DesktopChanged);
                });
            }
            Act::DesktopExtract(path) => {
                let link = self.link.clone();
                util::thread("unzip", move || {
                    let _ = smooth_platform::desktop_fs::extract_zip_here(&path);
                    link.send(jobs::Msg::DesktopChanged);
                });
            }
            Act::DesktopProperties(path) => {
                util::thread("props", move || {
                    smooth_platform::desktop_fs::show_properties(&path);
                });
            }
            Act::RecycleOpen => {
                let use_files = self.st.cfg.general.balam_files_key;
                util::thread("recycle-open", move || smooth_platform::desktop_fs::open_recycle_bin(use_files));
            }
            Act::RecycleEmpty => {
                let link = self.link.clone();
                util::thread("recycle-empty", move || {
                    smooth_platform::desktop_fs::empty_recycle_bin();
                    link.send(jobs::Msg::DesktopChanged);
                });
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::TrueShell(on) => {
                if on {
                    match smooth_platform::backup::boot_exe_path() {
                        Some(boot) => match smooth_platform::backup::enable_true_shell(&boot) {
                            Ok(report) => {
                                let detail = match report.restore_point {
                                    smooth_platform::backup::RestorePointResult::Created => tr("Backup and Restore Point saved"),
                                    smooth_platform::backup::RestorePointResult::NeedsElevation => tr("Backup saved (run as admin for Restore Point)"),
                                    smooth_platform::backup::RestorePointResult::Disabled => tr("Backup saved (System Restore is disabled)"),
                                    _ => tr("Backup and rescue script saved"),
                                };
                                self.say(tr("True Shell enabled"), detail);
                            }
                            Err(_) => self.say(tr("True Shell"), tr("That did not work")),
                        },
                        None => self.say(tr("True Shell"), tr("balam-boot.exe was not found next to Balam Shell")),
                    }
                } else {
                    let _ = smooth_platform::backup::disable_true_shell();
                    self.say(tr("Safe Mode active"), tr("Windows Explorer will start on next sign-in"));
                }
                self.st.system_status = smooth_platform::backup::system_status();
                self.dirty |= topic::VIEW;
            }
            Act::RestoreAll => {
                if smooth_platform::backup::restore_all().is_ok() {
                    self.say(tr("Restored to Windows defaults"), tr("HKCU shell cleared and Explorer started"));
                } else {
                    self.say(tr("Restore all"), tr("That did not work"));
                }
                self.st.system_status = smooth_platform::backup::system_status();
                self.dirty |= topic::VIEW;
            }
            Act::StartupRule(name, rule) => {
                self.st.startup_cfg.set_rule(&name, rule);
                let _ = smooth_platform::backup::save_startup_config(&self.st.startup_cfg);
                if let Some(entry) = self.st.startup_entries.iter_mut().find(|e| e.name.eq_ignore_ascii_case(&name)) {
                    let on = rule != smooth_core::boot::StartupRule::Block;
                    if smooth_platform::backup::set_windows_startup_approved(entry, on) {
                        if entry.source.is_hklm() {
                            entry.windows_enabled = entry.source_enabled && on;
                            // Mirror machine-wide HKLM StartupApproved on a background thread (may show UAC)
                            // so Windows Task Manager reflects the exact same Enabled/Disabled state.
                            if entry.source_enabled != on {
                                let cloned = entry.clone();
                                let link = self.link.clone();
                                util::thread("startup-hklm", move || {
                                    if smooth_platform::backup::set_hklm_startup_approved(&cloned, on) {
                                        link.send(crate::jobs::Msg::StartupChanged);
                                    }
                                });
                            }
                        } else {
                            entry.source_enabled = on;
                            entry.windows_enabled = on;
                        }
                    }
                }
                self.dirty |= topic::VIEW;
            }
            Act::StartupBlockEdge(on) => {
                self.st.startup_cfg.block_edge_autolaunch = on;
                let _ = smooth_platform::backup::save_startup_config(&self.st.startup_cfg);
                self.dirty |= topic::VIEW;
            }
            Act::EmojiCategory(cat) => {
                self.st.emoji_cat = cat;
                self.st.drafts.insert(Field::Emoji, TextBox::default());
                self.st.selected = 0;
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::EmojiPick(glyph) => {
                smooth_core::emoji::record_recent(&mut self.st.cfg.general.emoji_recents, &glyph);
                self.unsaved.config = true;
                self.after(Tick::Save, 400);
                self.close(true);
                if !self.run.hands_off {
                    util::thread("emoji-type", move || {
                        std::thread::sleep(Duration::from_millis(45));
                        smooth_platform::keys::type_unicode(&glyph);
                    });
                }
            }
            Act::MemEcoQos(exe) => {
                if !smooth_core::memguard::can_manage(&exe) {
                    self.say(tr("Protected system process"), "");
                    return;
                }
                let name = self.st.app_name(&exe);
                util::thread("mem-eco", move || {
                    smooth_platform::memguard::apply_eco_qos_exe(&exe, true);
                });
                self.say(tr("EcoQoS applied"), &name);
                self.later(Tick::Stats, 350);
            }
            Act::MemTrim(exe) => {
                if !smooth_core::memguard::can_manage(&exe) {
                    self.say(tr("Protected system process"), "");
                    return;
                }
                let name = self.st.app_name(&exe);
                util::thread("mem-trim", move || {
                    smooth_platform::memguard::trim_exe(&exe);
                });
                self.say(tr("RAM trimmed"), &name);
                self.later(Tick::Stats, 350);
            }
            Act::MemEnd(exe) => {
                if !smooth_core::memguard::can_manage(&exe) {
                    self.say(tr("Protected system process"), "");
                    return;
                }
                let name = self.st.app_name(&exe);
                let ok = smooth_platform::memguard::terminate_exe(&exe) > 0;
                if ok {
                    self.later(Tick::Stats, 350);
                } else {
                    self.say(tr("Windows did not allow it"), &name);
                }
            }
            Act::DietWSearch(disable) => {
                if disable && !self.st.cfg.search.local_index {
                    self.say(tr("Local fast file index"), tr("Enable Local fast file index in Search first"));
                    return;
                }
                match smooth_platform::diet::set_wsearch_disabled(disable) {
                    smooth_platform::diet::DietOutcome::Applied => {
                        self.say(tr("System Diet"), if disable { tr("WSearch service disabled") } else { tr("WSearch service restored") });
                    }
                    smooth_platform::diet::DietOutcome::NeedsElevation => {
                        self.say(tr("Administrator permission required"), tr("Run Balam Shell as administrator to change the WSearch service"));
                    }
                    smooth_platform::diet::DietOutcome::Failed(_) => self.say(tr("System Diet"), tr("That did not work")),
                }
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::DietWidgets(disable) => {
                let _ = smooth_platform::diet::set_widgets_disabled(disable);
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::DietCrossDevice(disable) => {
                let _ = smooth_platform::diet::set_cross_device_disabled(disable);
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::DietEdge(block) => {
                let _ = smooth_platform::diet::set_edge_autolaunch_blocked(block);
                self.st.startup_cfg.block_edge_autolaunch = block;
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::DietAiWorkloads(disable) => {
                match smooth_platform::diet::set_ai_workloads_disabled(disable) {
                    smooth_platform::diet::DietOutcome::Applied => self.say(tr("System Diet"), tr("Windows AI Host updated")),
                    smooth_platform::diet::DietOutcome::NeedsElevation => self.say(tr("Administrator permission required"), tr("Run Balam Shell as administrator to change Windows services")),
                    smooth_platform::diet::DietOutcome::Failed(_) => self.say(tr("System Diet"), tr("That did not work")),
                }
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::DietPcManager(disable) => {
                match smooth_platform::diet::set_pc_manager_disabled(disable) {
                    smooth_platform::diet::DietOutcome::Applied => self.say(tr("System Diet"), tr("PC Manager service updated")),
                    smooth_platform::diet::DietOutcome::NeedsElevation => self.say(tr("Administrator permission required"), tr("Run Balam Shell as administrator to change Windows services")),
                    smooth_platform::diet::DietOutcome::Failed(_) => self.say(tr("System Diet"), tr("That did not work")),
                }
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::DietPlayGames(disable) => {
                match smooth_platform::diet::set_play_games_disabled(disable) {
                    smooth_platform::diet::DietOutcome::Applied => self.say(tr("System Diet"), tr("Play Games service updated")),
                    smooth_platform::diet::DietOutcome::NeedsElevation => self.say(tr("Administrator permission required"), tr("Run Balam Shell as administrator to change Windows services")),
                    smooth_platform::diet::DietOutcome::Failed(_) => self.say(tr("System Diet"), tr("That did not work")),
                }
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::DietTelemetry(disable) => {
                match smooth_platform::diet::set_telemetry_services_disabled(disable) {
                    smooth_platform::diet::DietOutcome::Applied => self.say(tr("System Diet"), tr("Background telemetry services updated")),
                    smooth_platform::diet::DietOutcome::NeedsElevation => self.say(tr("Administrator permission required"), tr("Run Balam Shell as administrator to change Windows services")),
                    smooth_platform::diet::DietOutcome::Failed(_) => self.say(tr("System Diet"), tr("That did not work")),
                }
                self.st.diet_status = smooth_platform::diet::current_status();
                self.dirty |= topic::VIEW;
            }
            Act::Claude(to) => {
                let done = if to == Claude::Code { crate::install::claude_setup() } else { crate::install::claude_undo() };
                match &done {
                    Ok(()) if to == Claude::Code => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Ok(()) => {}
                    Err(e) => self.say(tr("That did not work"), e),
                }
                if done.is_ok() || to == Claude::Off {
                    self.set(|c| c.ai.claude = to != Claude::Off);
                }
                self.after(Tick::Limits, 0);
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Quit => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str, monitor: isize) {
        let mut w = self.windows_of(id, monitor);
        if w.is_empty() && self.st.cfg.general.balam_files_key && is_explorer_app(id) && smooth_platform::backup::files_exe_path().is_some() {
            // Treat open `balam-files.exe` windows as the target of a pinned File Explorer dock icon.
            w = self
                .st
                .wins
                .iter()
                .filter(|x| x.exe.to_ascii_lowercase().ends_with("\\balam-files.exe") && (self.st.cfg.bar.apps_on == smooth_core::config::AppsOn::Everywhere || x.monitor == monitor))
                .map(|x| x.hwnd)
                .collect();
        }
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                self.start_window_anim(w[i], id, monitor, crate::win_anim::Dir::Minimize);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                let next = *w.last().unwrap();
                if !self.start_window_anim(next, id, monitor, crate::win_anim::Dir::Restore) {
                    wins::activate(next);
                }
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                if !self.start_window_anim(first, id, monitor, crate::win_anim::Dir::Restore) {
                    wins::activate(first);
                }
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let all: Vec<isize> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.hwnd).collect();
        let Some(w) = smooth_core::tasks::to_show(&all, self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        if !admin && self.st.cfg.general.balam_files_key && is_explorer_app(&id) {
            if let Some(exe) = smooth_platform::backup::files_exe_path() {
                let exe = exe.to_string_lossy().into_owned();
                util::thread_sta("balam-files", move || {
                    let _ = util::run(&exe, "", false);
                });
                return;
            }
        }
        let shortcut = self.st.shortcuts.iter().find(|s| s.id == id);
        let fallback_lnk = shortcut.map(|s| s.file.clone()).unwrap_or_default();
        let fallback_exe = self.st.app(&id).map(|a| a.target.clone()).filter(|t| !t.is_empty()).or_else(|| shortcut.map(|s| s.program.clone())).unwrap_or_default();
        util::thread_sta("launch", move || {
            apps::launch_app(&id, &fallback_exe, &fallback_lnk, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    fn dismiss(&mut self, id: u32) {
        if id != 0 {
            self.to.notes(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let point = |x: f32, y: f32| (screen.m.x + (x * screen.scale).round() as i32, screen.m.y + (y * screen.scale).round() as i32);
            let (x, y) = point(at.x, at.y);
            let ((left, top), (right, bottom)) = (point(at.from.x, at.from.y), point(at.from.right(), at.from.bottom()));
            // Programs like Tailscale open their options menu on left-click as well as right-click.
            if matches!(c, tray::Click::Left | tray::Click::Right) {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y, RECT { left, top, right, bottom });
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips | Field::Emoji => {}
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                // On another day's page a day has to be named only to mean a different one.
                let page = if f == Field::Agenda { self.st.day } else { today };
                let Some(e) = quickadd::parse(&text, today, page) else { return };
                let day = e.day;
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Name | Field::Font | Field::Github => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name)
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}

/// Splits a Win+R command line into `(program_or_target, args)`, preserving quoted paths.
fn split_command_line(raw: &str) -> (String, String) {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
    }
    match s.split_once(char::is_whitespace) {
        Some((prog, args)) => (prog.to_string(), args.trim().to_string()),
        None => (s.to_string(), String::new()),
    }
}

/// Returns `true` when `id` refers to Windows File Explorer (pinned dock item, Start menu entry, or executable path).
fn is_explorer_app(id: &str) -> bool {
    let lower = id.trim().to_ascii_lowercase();
    lower == smooth_core::tasks::EXPLORER.to_ascii_lowercase() || lower == "explorer.exe" || lower.ends_with("\\explorer.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_windows_explorer_ids() {
        assert!(is_explorer_app("Microsoft.Windows.Explorer"));
        assert!(is_explorer_app(r"C:\Windows\explorer.exe"));
        assert!(is_explorer_app("explorer.exe"));
        assert!(!is_explorer_app(r"C:\Users\Ada\Programs\BalamShell\balam-files.exe"));
    }
}
