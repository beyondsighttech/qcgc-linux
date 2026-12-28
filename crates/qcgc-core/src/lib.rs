//! Cross-platform core engine for QuentinC's Playroom unofficial clients.
//! Shared between the GTK4 Linux client (`qcgc-ui-gtk`) and the wxDragon
//! cross-platform client (`qcgc-ui-wx`, targeting Windows + Linux + macOS).

pub mod assets;
pub mod audio;
pub mod config;
pub mod games_ai;
pub mod history;
pub mod i18n;
pub mod keymap;
pub mod local_menus;
pub mod lua_engine;
pub mod menu_model;
pub mod protocol;
pub mod speech;
pub mod updater;
