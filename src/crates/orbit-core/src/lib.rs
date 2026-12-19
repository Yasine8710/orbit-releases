//! Pure logic of Orbit: no OS, no UI. Ported from Orbit 0.0.18 (`actions.ts`, `prompts.ts`,
//! `selection-kind.ts`, `popup-place.ts`, `settings-schema.ts`).
pub mod actions;
pub mod agent;
pub mod chat;
pub mod crash;
pub mod destination;
pub mod first_run;
pub mod history;
pub mod i18n;
pub mod icons;
pub mod kind;
pub mod layout;
pub mod ocr_text;
pub mod place;
pub mod prompts;
pub mod region;
pub mod settings;
pub mod shot;
pub mod speech_text;
pub mod tutorial;
pub mod update;
pub mod voice;
pub mod wheel;
