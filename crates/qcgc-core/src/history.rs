//! Multi-view history log, review cursor, channel routing, URL extraction, and daily user logging.

use crate::config::{ChannelConfig, Config, ViewConfig};
use chrono::Local;
use regex::Regex;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;

const MAX_MESSAGES_PER_VIEW: usize = 5000;

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub channel: usize,
    #[allow(dead_code)]
    pub timestamp: String,
    pub text: String,
    pub display_text: String,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
}

#[derive(Debug, Clone)]
pub struct ViewState {
    pub config: ViewConfig,
    pub entries: Vec<HistoryEntry>,
    pub cursor: usize,
    pub unread: usize,
}

pub struct HistoryManager {
    pub views: Vec<ViewState>,
    pub channels: Vec<ChannelConfig>,
    pub active_view: usize,
    pub userlog_enabled: bool,
    pub userlog_dir: std::path::PathBuf,
}

impl HistoryManager {
    pub fn from_config(cfg: &Config) -> Self {
        let iface = cfg.active_interface();
        let channels = if iface.channels.is_empty() {
            ChannelConfig::defaults()
        } else {
            iface.channels.clone()
        };
        let view_cfgs = if iface.views.is_empty() {
            ViewConfig::defaults()
        } else {
            iface.views.clone()
        };
        let views = view_cfgs
            .into_iter()
            .map(|config| ViewState {
                config,
                entries: Vec::new(),
                cursor: 0,
                unread: 0,
            })
            .collect();

        Self {
            views,
            channels,
            active_view: 0,
            userlog_enabled: cfg.userlog.enabled,
            userlog_dir: cfg.effective_log_dir(),
        }
    }

    pub fn sync_config(&mut self, cfg: &Config) {
        let iface = cfg.active_interface();
        self.channels = iface.channels.clone();
        self.userlog_enabled = cfg.userlog.enabled;
        self.userlog_dir = cfg.effective_log_dir();
        if self.views.len() != iface.views.len() {
            let mut next = Vec::with_capacity(iface.views.len());
            for vc in &iface.views {
                if let Some(existing) = self.views.iter().find(|v| v.config.id == vc.id) {
                    let mut cloned = existing.clone();
                    cloned.config = vc.clone();
                    next.push(cloned);
                } else {
                    next.push(ViewState {
                        config: vc.clone(),
                        entries: Vec::new(),
                        cursor: 0,
                        unread: 0,
                    });
                }
            }
            self.views = next;
            if self.active_view >= self.views.len() {
                self.active_view = 0;
            }
        } else {
            for (v, vc) in self.views.iter_mut().zip(iface.views.iter()) {
                v.config = vc.clone();
            }
        }
    }

    pub fn channel_cfg(&self, channel: usize) -> ChannelConfig {
        self.channels
            .iter()
            .find(|c| c.id == channel)
            .cloned()
            .unwrap_or_else(|| ChannelConfig {
                id: channel,
                name: format!("channel{channel}"),
                ..ChannelConfig::defaults()[0].clone()
            })
    }

    /// Append a message into every matching view and return the channel policy + whether active view updated.
    pub fn push_message(
        &mut self,
        channel: usize,
        text: &str,
        arcade_mode: bool,
    ) -> (ChannelConfig, bool) {
        let ch = self.channel_cfg(channel);
        let now = Local::now();
        let ts = now.format("%H:%M:%S").to_string();
        let display_text = if ch.show_timestamp {
            format!("[{ts}] {text}")
        } else {
            text.to_string()
        };

        if self.userlog_enabled && !ch.no_log {
            self.append_userlog(&now.format("%Y-%m-%d").to_string(), &ts, text);
        }

        let entry = HistoryEntry {
            channel,
            timestamp: ts,
            text: text.to_string(),
            display_text,
            color: ch.text_color.clone(),
            bold: ch.bold,
            italic: ch.italic,
            underline: ch.underline,
            strikeout: ch.strikeout,
        };

        let mut active_updated = false;
        if !ch.no_log && !(arcade_mode && ch.no_arcade) {
            for (idx, view) in self.views.iter_mut().enumerate() {
                let is_active = idx == self.active_view;
                let mode = view.config.channels.get(&channel).copied().unwrap_or(ch.show);
                let visible = match mode {
                    0 => false,
                    1 => is_active,
                    2 => !is_active,
                    _ => true,
                };
                if visible {
                    let was_at_end = view.entries.is_empty()
                        || view.cursor + 1 >= view.entries.len();
                    view.entries.push(entry.clone());
                    if view.entries.len() > MAX_MESSAGES_PER_VIEW {
                        let drop = view.entries.len() - MAX_MESSAGES_PER_VIEW;
                        view.entries.drain(0..drop);
                        view.cursor = view.cursor.saturating_sub(drop);
                    }
                    if was_at_end && !view.config.private_cursor {
                        view.cursor = view.entries.len().saturating_sub(1);
                    } else if view.entries.len() == 1 {
                        view.cursor = 0;
                    }
                    if is_active {
                        active_updated = true;
                    } else {
                        view.unread += 1;
                    }
                }
            }
        }
        (ch, active_updated)
    }

    pub fn active(&self) -> Option<&ViewState> {
        self.views.get(self.active_view)
    }

    pub fn active_mut(&mut self) -> Option<&mut ViewState> {
        self.views.get_mut(self.active_view)
    }

    pub fn switch_view(&mut self, index: usize) -> Option<&ViewState> {
        if index < self.views.len() {
            self.active_view = index;
            self.views[index].unread = 0;
            Some(&self.views[index])
        } else {
            None
        }
    }

    pub fn step_view(&mut self, delta: isize) -> Option<(usize, &ViewState)> {
        if self.views.is_empty() {
            return None;
        }
        let len = self.views.len() as isize;
        let next = ((self.active_view as isize + delta).rem_euclid(len)) as usize;
        self.active_view = next;
        self.views[next].unread = 0;
        Some((next, &self.views[next]))
    }

    /// Navigate review cursor (`PageUp`/`PageDown`/`Ctrl+PageUp`/`Ctrl+PageDown`).
    pub fn move_cursor(&mut self, target: CursorMove) -> Option<(&HistoryEntry, usize, usize)> {
        let view = self.views.get_mut(self.active_view)?;
        if view.entries.is_empty() {
            return None;
        }
        let last = view.entries.len() - 1;
        view.cursor = match target {
            CursorMove::Prev => view.cursor.saturating_sub(1),
            CursorMove::Next => (view.cursor + 1).min(last),
            CursorMove::First => 0,
            CursorMove::Last => last,
        };
        let pos = view.cursor + 1;
        let total = view.entries.len();
        Some((&view.entries[view.cursor], pos, total))
    }

    pub fn current_line(&self) -> Option<&HistoryEntry> {
        let view = self.active()?;
        view.entries.get(view.cursor)
    }

    /// Exact Windows QCGC channel speech gating from `FUN_14000af10`:
    /// `speak_mode & 1` when active, `speak_mode & 2` when inactive, suppressed by `no_arcade` in arcade mode.
    pub fn should_speak(ch: &ChannelConfig, window_active: bool, arcade_mode: bool) -> bool {
        if arcade_mode && ch.no_arcade {
            return false;
        }
        if window_active {
            (ch.speak_mode & 1) != 0
        } else {
            (ch.speak_mode & 2) != 0
        }
    }

    /// `sndplay_mode & 1` when active, `sndplay_mode & 2` when inactive, suppressed by `no_arcade` in arcade mode.
    pub fn should_play_sound(ch: &ChannelConfig, window_active: bool, arcade_mode: bool) -> bool {
        if ch.sound.is_empty() || (arcade_mode && ch.no_arcade) {
            return false;
        }
        if window_active {
            (ch.sndplay_mode & 1) != 0
        } else {
            (ch.sndplay_mode & 2) != 0
        }
    }

    /// Find the next/previous matching line in the active view (wrapping around).
    pub fn find_in_active(&mut self, query: &str, forward: bool, advance_from_cursor: bool) -> Option<(usize, &HistoryEntry, usize)> {
        let needle = query.trim().to_lowercase();
        let view = self.views.get_mut(self.active_view)?;
        if needle.is_empty() || view.entries.is_empty() {
            return None;
        }
        let len = view.entries.len();
        let start = if advance_from_cursor {
            if forward {
                (view.cursor + 1) % len
            } else {
                (view.cursor + len - 1) % len
            }
        } else {
            view.cursor.min(len - 1)
        };
        for offset in 0..len {
            let idx = if forward {
                (start + offset) % len
            } else {
                (start + len - offset) % len
            };
            if view.entries[idx].display_text.to_lowercase().contains(&needle) {
                view.cursor = idx;
                return Some((idx, &view.entries[idx], len));
            }
        }
        None
    }

    /// Return the next view index (after `active_view`, wrapping) that has unread messages.
    pub fn next_unread_view(&self) -> Option<usize> {
        let len = self.views.len();
        if len == 0 {
            return None;
        }
        for offset in 1..=len {
            let idx = (self.active_view + offset) % len;
            if self.views[idx].unread > 0 {
                return Some(idx);
            }
        }
        None
    }

    pub fn clear_active(&mut self) {
        if let Some(v) = self.active_mut() {
            v.entries.clear();
            v.cursor = 0;
            v.unread = 0;
        }
    }

    pub fn active_view_text(&self) -> String {
        let Some(v) = self.active() else {
            return String::new();
        };
        v.entries
            .iter()
            .map(|e| e.display_text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn all_history_text(&self) -> String {
        let Some(v) = self.views.first() else {
            return String::new();
        };
        v.entries
            .iter()
            .map(|e| e.display_text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn save_to_file(&self, path: &Path, active_only: bool) -> std::io::Result<()> {
        let text = if active_only {
            self.active_view_text()
        } else {
            self.all_history_text()
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, text)
    }

    fn append_userlog(&self, date: &str, time: &str, text: &str) {
        if fs::create_dir_all(&self.userlog_dir).is_err() {
            return;
        }
        let path = self.userlog_dir.join(format!("{date}.txt"));
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "[{time}] {text}");
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum CursorMove {
    Prev,
    Next,
    First,
    Last,
}

/// Extract first URL from a history line (exact regex style from `qcgc.exe` `0x6ca886`).
pub fn extract_first_url(text: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?:https?|ftps?)://[^\s<>]+").expect("url regex"));
    re.find(text).map(|m| m.as_str().trim_end_matches(&['.', ',', ')', ']'][..]).to_string())
}
