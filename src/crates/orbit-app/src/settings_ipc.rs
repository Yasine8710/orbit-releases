//! Channels the Settings page calls. Ported from `settings-window.ts` (`initSettings`).
use crate::{App, Ev, Target};
use orbit_core::actions::{default_prompt, ActionKind, BUILTIN};
use orbit_core::settings::{
    normalize_custom_url, valid_model, validate_key, validate_settings,
    validate_settings_with_current, ProviderId, Settings, PROVIDERS,
};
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
        self.sync_mouse_hook(next);
        let _ = self.proxy.send_event(Ev::VoiceEnable(next.voice_commands));
        // Only an installed build may register itself to start with Windows; a dev build would point at its target folder.
        if crate::sys::autostart::is_installed_build() {
            crate::sys::autostart::set(next.auto_start);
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
        // The icons a custom action can show, and the one each type shows by default.
        let icons: Vec<Value> = orbit_core::icons::ACTION_ICONS
            .iter()
            .map(|(id, svg)| json!({"id": id, "svg": svg}))
            .collect();
        let type_icons = json!({
            "prompt": orbit_core::icons::default_icon(ActionKind::Prompt),
            "website": orbit_core::icons::default_icon(ActionKind::Website),
            "app": orbit_core::icons::default_icon(ActionKind::App),
            "keys": orbit_core::icons::default_icon(ActionKind::Keys),
        });
        json!({
            "actionIcons": icons,
            "typeIcons": type_icons,
            "settings": cfg,
            "providers": providers,
            "defaults": Settings::default(),
            "builtins": builtins,
            "version": VERSION,
            "platform": std::env::consts::OS,
            "portable": crate::sys::paths::portable_data().is_some(),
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
            "settings-save" => {
                let current = self.shared.store.load_settings();
                match validate_settings_with_current(&a[0], &current) {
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
                }
            }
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
                if !model.is_empty() && !valid_model(&model) {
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
            "ollama-status" => {
                let shared = self.shared.clone();
                self.rt.spawn(async move {
                    let r = crate::pipeline::ollama_status(&shared).await;
                    let _ = shared.proxy.send_event(Ev::Resolve(id.unwrap_or(0), r));
                });
                return;
            }
            "ollama-pull" => {
                if let Some(m) = a[0].as_str().filter(|m| valid_model(m)) {
                    let shared = self.shared.clone();
                    self.rt
                        .spawn(crate::pipeline::ollama_pull(shared, m.to_string()));
                }
                return;
            }
            "ollama-pull-cancel" => {
                crate::pipeline::ollama_pull_cancel(&self.shared);
                return;
            }
            "settings-models" => {
                let url = match normalize_custom_url(a[0].as_str().unwrap_or("")) {
                    Ok(u) if !u.is_empty() => u,
                    Ok(_) => {
                        return self.settings_resolve(
                            id,
                            json!({"ok": false, "error": "Enter the server address first."}),
                        )
                    }
                    Err(e) => return self.settings_resolve(id, json!({"ok": false, "error": e})),
                };
                let key = self.shared.store.key("custom");
                let shared = self.shared.clone();
                self.rt.spawn(async move {
                    let r = match orbit_providers::openai::list_models(&url, key.as_deref()).await {
                        Ok(models) => json!({"ok": true, "models": models}),
                        Err(e) => json!({"ok": false, "error": e.message}),
                    };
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
