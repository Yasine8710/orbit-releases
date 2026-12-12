//! Channels the Settings page calls. Ported from `settings-window.ts` (`initSettings`).
use crate::{App, Ev, Target};
use orbit_core::actions::{default_prompt, BUILTIN};
use orbit_core::settings::{validate_key, validate_settings, ProviderId, Settings, PROVIDERS};
use serde_json::{json, Value};

const LANGUAGES: &str = include_str!("../../../ui/languages.json");
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn provider_id(v: &Value) -> Option<ProviderId> {
    v.as_str()
        .filter(|s| PROVIDERS.iter().any(|p| p.id == *s))
        .and_then(|s| serde_json::from_value(Value::String(s.into())).ok())
}

impl App {
    /// Moves one global shortcut. Returns an error message, or "" on success.
    pub(crate) fn bind_key(&mut self, role: &'static str, accel: &str, target: Target) -> String {
        if self
            .bound
            .get(role)
            .is_some_and(|(a, id)| a == accel && self.hk.contains_key(id))
        {
            return String::new();
        }
        let previous = self.bound.remove(role);
        if let Some((_, id)) = &previous {
            self.unregister(*id);
        }
        match self.reg(accel, target) {
            Some(id) => {
                self.bound.insert(role, (accel.to_string(), id));
                String::new()
            }
            None => {
                if let Some((prev, _)) = previous {
                    if let Some(id) = self.reg(&prev, target) {
                        self.bound.insert(role, (prev, id));
                    }
                }
                "That shortcut is unavailable (another app may use it).".into()
            }
        }
    }

    /// Applies what a save changes right away. The other shortcuts are registered by their own features as they arrive.
    /// Removes one global shortcut.
    pub(crate) fn unbind_key(&mut self, role: &'static str) {
        if let Some((_, id)) = self.bound.remove(role) {
            self.unregister(id);
        }
    }

    /// Applies the shortcuts. Returns an error message, or "" on success; the ring shortcut is rolled back if a later one fails.
    pub(crate) fn apply_settings(&mut self, next: &Settings) -> String {
        let previous_ring = self.bound.get("ring").map(|(a, _)| a.clone());
        let err = self.bind_key("ring", &next.shortcut, Target::Ring);
        if !err.is_empty() {
            return err;
        }
        let rollback = |app: &mut App| {
            if let Some(p) = previous_ring.clone().filter(|p| *p != next.shortcut) {
                app.bind_key("ring", &p, Target::Ring);
            }
        };
        if !self
            .bind_key("speak", &next.speak_shortcut, Target::Speak)
            .is_empty()
        {
            rollback(self);
            return "The read-aloud shortcut is unavailable (another app may use it).".into();
        }
        if !self
            .bind_key("translate", &next.translate_shortcut, Target::Translate)
            .is_empty()
        {
            return "The translate-and-read shortcut is unavailable (another app may use it)."
                .into();
        }
        if next.voice_commands {
            if !self
                .bind_key("voice", &next.voice_shortcut, Target::Voice)
                .is_empty()
            {
                return "The voice shortcut is unavailable (another app may use it).".into();
            }
        } else {
            self.unbind_key("voice");
        }
        // Computer control has its own push-to-talk, so the spoken request needs no trigger word. It also needs the microphone feature on.
        if next.voice_commands && next.agent_control {
            if !self
                .bind_key("agent", &next.agent_shortcut, Target::Agent)
                .is_empty()
            {
                return "The computer control shortcut is unavailable (another app may use it)."
                    .into();
            }
        } else {
            self.unbind_key("agent");
        }
        if !self
            .bind_key("chat", &next.chat_shortcut, Target::Chat)
            .is_empty()
        {
            return "The chat shortcut is unavailable (another app may use it).".into();
        }
        self.apply_theme(next);
        let _ = self.proxy.send_event(Ev::VoiceEnable(next.voice_commands));
        // Only an installed build may register itself to start with Windows; a dev build would point at its target folder.
        if orbit_win::autostart::is_installed_build() {
            orbit_win::autostart::set(next.auto_start);
        }
        String::new()
    }

    fn settings_payload(&self) -> Value {
        let cfg = self.shared.store.load_settings();
        let secrets = self.shared.store.secrets();
        let providers: Vec<Value> = PROVIDERS.iter().map(|p| json!({"id": p.id, "label": p.label, "defaultModel": p.default_model, "keyless": p.keyless})).collect();
        let has_key: serde_json::Map<String, Value> = PROVIDERS
            .iter()
            .map(|p| (p.id.to_string(), json!(!p.keyless && secrets.has(p.id))))
            .collect();
        let builtins: Vec<Value> = BUILTIN
            .iter()
            .map(|(id, label)| json!({"id": id, "label": label, "prompt": default_prompt(id)}))
            .collect();
        json!({
            "settings": cfg,
            "providers": providers,
            "defaults": Settings::default(),
            "builtins": builtins,
            "version": VERSION,
            "languages": serde_json::from_str::<Value>(LANGUAGES).unwrap_or(json!([])),
            "uiLanguages": orbit_core::i18n::UI_LANGS.iter().map(|(code, native)| json!({"code": code, "native": native})).collect::<Vec<_>>(),
            "historyCount": self.shared.store.history_list().len(),
            "hasKey": has_key,
        })
    }

    pub(crate) fn settings_ipc(&mut self, msg: &Value) {
        let ch = msg["ch"].as_str().unwrap_or("");
        let id = msg["id"].as_u64();
        let a = &msg["a"];
        let reply = match ch {
            "settings-get" => self.settings_payload(),
            "settings-save" => match validate_settings(&a[0]) {
                Err(error) => json!({"ok": false, "error": error}),
                Ok(next) => {
                    let err = self.apply_settings(&next);
                    if !err.is_empty() {
                        json!({"ok": false, "error": err})
                    } else {
                        match self.shared.store.save_settings(&next) {
                            Ok(()) => {
                                let _ = self.proxy.send_event(Ev::UpdateCheck(None)); // the Check for updates switch may have just changed
                                let _ = self.proxy.send_event(Ev::RefreshUi); // after this reply, so the page is not pulled out from under its own save
                                json!({"ok": true})
                            }
                            Err(e) => json!({"ok": false, "error": e.to_string()}),
                        }
                    }
                }
            },
            "settings-key-set" => match provider_id(&a[0]) {
                None => json!({"ok": false, "error": "Unknown provider."}),
                Some(p) => match validate_key(&a[1]) {
                    Err(error) => json!({"ok": false, "error": error}),
                    Ok(k) => match self.shared.store.secrets().set(&provider_name(p), &k) {
                        Ok(()) => json!({"ok": true}),
                        Err(e) => json!({"ok": false, "error": e}),
                    },
                },
            },
            "settings-key-clear" => match provider_id(&a[0]) {
                None => json!({"ok": false, "error": "Unknown provider."}),
                Some(p) => {
                    self.shared.store.secrets().clear(&provider_name(p));
                    json!({"ok": true})
                }
            },
            "settings-test" => {
                let Some(p) = provider_id(&a[0]) else {
                    return self
                        .settings_resolve(id, json!({"ok": false, "error": "Unknown provider."}));
                };
                let model = a[1].as_str().unwrap_or("").trim().to_string();
                if !model.is_empty()
                    && !model
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
                    || model.len() > 80
                {
                    return self.settings_resolve(
                        id,
                        json!({"ok": false, "error": "Model name has invalid characters."}),
                    );
                }
                let shared = self.shared.clone();
                self.rt.spawn(async move {
                    let r = crate::pipeline::test_connection(&shared, p, &model).await;
                    let _ = shared.proxy.send_event(Ev::Resolve(id.unwrap_or(0), r));
                });
                return;
            }
            "settings-history-list" => json!(self.shared.store.history_list()),
            "settings-history-clear" => {
                self.shared.store.history_clear();
                json!({"ok": true})
            }
            "settings-history-delete" => match a[0].as_i64() {
                None => json!({"ok": false, "error": "Invalid entry."}),
                Some(at) if self.shared.store.history_remove(at) => json!({"ok": true}),
                Some(_) => json!({"ok": false, "error": "Entry not found."}),
            },
            // Voice, updates and the tutorial arrive in later phases; the page still gets a well-formed answer.
            "tutorial-show" => {
                let _ = self.proxy.send_event(Ev::ShowTutorial);
                return;
            }
            "settings-speak-test" => {
                let mut cur =
                    serde_json::to_value(self.shared.store.load_settings()).unwrap_or(Value::Null);
                cur["voice"] = a[0].clone();
                cur["rate"] = a[1].clone();
                match validate_settings(&cur) {
                    Err(error) => json!({"ok": false, "error": error}),
                    Ok(v) => {
                        let _ = self.proxy.send_event(Ev::SpeakTest(v.voice, v.rate));
                        json!({"ok": true})
                    }
                }
            }
            // ---- Orbit Find ----
            "find-open-window" => {
                let _ = self.proxy.send_event(Ev::ToggleFind);
                return;
            }
            "find-status" => self.find.status(),
            "find-set" => self.find_set(&a[0]),
            "bar-status" => serde_json::to_value(&self.bar_cfg).unwrap_or(Value::Null),
            "bar-restore-taskbar" => {
                let _ = self.proxy.send_event(Ev::BarSafe);
                json!({"ok": true})
            }
            "bar-set" => self.bar_set(&a[0]),
            "bar-selftest" => self.bar_selftest(),
            "settings-update-status" => self.update_status(),
            "settings-update-check" => {
                self.update_check(id); // the page gets its answer when the check ends
                return;
            }
            "settings-update-open" => {
                let _ = self.proxy.send_event(Ev::UpdateOpen);
                return;
            }
            _ => return,
        };
        self.settings_resolve(id, reply);
    }

    /// "Check my PC": runs what can be run without help and reports each check as ok or not. The taskbar check really switches the
    /// Windows taskbar's hide setting and puts it back, so the taskbar may flash once.
    fn bar_selftest(&mut self) -> Value {
        use orbit_core::selftest as st;
        use orbit_win::{media, notify, sysbar, topbar};
        let access = match notify::access(false) {
            notify::Access::Allowed => "allowed",
            notify::Access::Denied => "denied",
            notify::Access::Unspecified => "unspecified",
            notify::Access::Unavailable => "unavailable",
        };
        let (reachable, playing) = media::probe();
        let pause = || std::thread::sleep(std::time::Duration::from_millis(120));
        let before = sysbar::taskbar_autohide();
        sysbar::set_taskbar_autohide(!before);
        pause();
        let flipped = sysbar::taskbar_autohide();
        sysbar::set_taskbar_autohide(before);
        pause();
        let restored = sysbar::taskbar_autohide();
        let accel = self.bar_cfg.shortcut.clone();
        let available = if self.bar_cfg.enabled {
            self.bound
                .get("bar")
                .is_some_and(|(a, id)| *a == accel && self.hk.contains_key(id))
        } else {
            // The bar is off, so its key is not bound: try it for a moment, then let it go.
            self.reg(&accel, Target::BarKey)
                .map(|id| self.unregister(id))
                .is_some()
        };
        json!({"checks": [
            st::notifications(access),
            st::media(reachable, playing.as_deref()),
            st::fullscreen(topbar::fullscreen_busy()),
            st::taskbar(before, flipped, restored),
            st::shortcut(&accel, self.bar_cfg.enabled, available),
        ]})
    }

    /// Apply a partial change from the Orbit Bar section: only the known fields the page sends are changed.
    fn bar_set(&mut self, patch: &Value) -> Value {
        let Some(p) = patch.as_object() else {
            return json!({"ok": false, "error": "Invalid settings."});
        };
        let mut cur = serde_json::to_value(&self.bar_cfg).unwrap_or(Value::Null);
        let Some(o) = cur.as_object_mut() else {
            return json!({"ok": false, "error": "Invalid settings."});
        };
        for key in [
            "enabled",
            "mode",
            "screens",
            "theme",
            "motion",
            "island",
            "openOnHover",
            "foldMs",
            "indicator",
            "clipboardHistory",
            "hideTaskbar",
            "winKey",
            "volumeKeys",
            "systemNotifications",
            "hideToasts",
            "pillEvents",
            "pillCalendar",
            "pillDownloads",
            "shortcut",
            "modules",
            "pinned",
            "welcomed",
        ] {
            if let Some(v) = p.get(key) {
                o.insert(key.to_string(), v.clone());
            }
        }
        match serde_json::from_value::<orbit_core::bar::BarConfig>(cur) {
            Ok(next) => {
                self.bar_cfg = next.normalized();
                self.bar_save();
                let _ = self.proxy.send_event(Ev::BarApply);
                json!({"ok": true})
            }
            Err(_) => json!({"ok": false, "error": "Invalid settings."}),
        }
    }

    /// Apply a partial change from the Find section: only the fields the page sends are changed.
    fn find_set(&mut self, patch: &Value) -> Value {
        let mut cur = serde_json::to_value(self.find.config()).unwrap_or(Value::Null);
        let (Some(o), Some(p)) = (cur.as_object_mut(), patch.as_object()) else {
            return json!({"ok": false, "error": "Invalid settings."});
        };
        for (k, v) in p {
            o.insert(k.clone(), v.clone());
        }
        let next = orbit_find::FindConfig::from_json(&cur.to_string());
        if !orbit_core::settings::is_accelerator(&next.shortcut) {
            return json!({"ok": false, "error": "That is not a valid shortcut."});
        }
        let taken = {
            let s = self.shared.store.load_settings();
            [
                &s.shortcut,
                &s.speak_shortcut,
                &s.translate_shortcut,
                &s.voice_shortcut,
                &s.chat_shortcut,
                &s.agent_shortcut,
            ]
            .iter()
            .any(|x| x.eq_ignore_ascii_case(&next.shortcut))
        };
        if taken {
            return json!({"ok": false, "error": "Another Orbit feature already uses that shortcut."});
        }
        self.find.set_config(next);
        self.rebind_find();
        json!({"ok": true})
    }

    pub(crate) fn settings_resolve(&self, id: Option<u64>, value: Value) {
        if let (Some(id), Some(s)) = (id, self.settings.as_ref()) {
            s.resolve(id, &value);
        }
    }
}

fn provider_name(p: ProviderId) -> String {
    serde_json::to_value(p)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}
