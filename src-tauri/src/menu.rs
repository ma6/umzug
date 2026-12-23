//! Native application menu, localized for the UI languages (de, en).
//!
//! macOS gets the usual app menu (About, Settings … ⌘,, Services, Hide,
//! Quit). Windows and Linux put Settings, About and Quit into the File menu
//! instead, so the menu follows each platform's convention.
//!
//! Texts follow docs/sprache.md: an item that opens a dialog or window ends
//! with "…", in German after a narrow no-break space (U+202F); English menu
//! items are in Title Case.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

/// The app's name: same in every language, never translated.
pub const APP_NAME: &str = "Umzug";

pub const SETTINGS_ID: &str = "settings";
/// Our own About window: the standard panel cannot show the licence texts.
pub const ABOUT_ID: &str = "about";
pub const CLOSE_WINDOW_ID: &str = "close-window";
/// Not the predefined item: that one quits at once, without the app being
/// asked, so Umzug could not ask first while a move copies.
pub const QUIT_ID: &str = "quit";

/// Supported UI languages. Anything else falls back to English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

impl Lang {
    pub fn parse(code: &str) -> Self {
        if code.to_ascii_lowercase().starts_with("de") {
            Lang::De
        } else {
            Lang::En
        }
    }
}

/// All menu labels for one language. Some are used on one platform only.
#[allow(dead_code)]
pub struct Labels {
    pub about: String,
    pub settings: &'static str,
    pub services: &'static str,
    pub hide: String,
    pub hide_others: &'static str,
    pub show_all: &'static str,
    pub quit: String,
    pub file: &'static str,
    pub close_window: &'static str,
    pub edit: &'static str,
    pub undo: &'static str,
    pub redo: &'static str,
    pub cut: &'static str,
    pub copy: &'static str,
    pub paste: &'static str,
    pub select_all: &'static str,
    pub view: &'static str,
    pub fullscreen: &'static str,
    pub window: &'static str,
    pub minimize: &'static str,
    pub zoom: &'static str,
}

pub fn labels(lang: Lang) -> Labels {
    match lang {
        Lang::De => Labels {
            about: format!("Über {APP_NAME}"),
            settings: "Einstellungen\u{202f}…",
            services: "Dienste",
            hide: format!("{APP_NAME} ausblenden"),
            hide_others: "Andere ausblenden",
            show_all: "Alle einblenden",
            quit: format!("{APP_NAME} beenden"),
            file: "Datei",
            close_window: "Fenster schließen",
            edit: "Bearbeiten",
            undo: "Widerrufen",
            redo: "Wiederholen",
            cut: "Ausschneiden",
            copy: "Kopieren",
            paste: "Einsetzen",
            select_all: "Alles auswählen",
            view: "Darstellung",
            fullscreen: "Vollbildmodus",
            window: "Fenster",
            minimize: "Im Dock ablegen",
            zoom: "Zoomen",
        },
        Lang::En => Labels {
            about: format!("About {APP_NAME}"),
            settings: "Settings…",
            services: "Services",
            hide: format!("Hide {APP_NAME}"),
            hide_others: "Hide Others",
            show_all: "Show All",
            quit: format!("Quit {APP_NAME}"),
            file: "File",
            close_window: "Close Window",
            edit: "Edit",
            undo: "Undo",
            redo: "Redo",
            cut: "Cut",
            copy: "Copy",
            paste: "Paste",
            select_all: "Select All",
            view: "View",
            fullscreen: "Enter Full Screen",
            window: "Window",
            minimize: "Minimize",
            zoom: "Zoom",
        },
    }
}

pub fn build<R: Runtime>(app: &AppHandle<R>, lang: Lang) -> tauri::Result<Menu<R>> {
    let l = labels(lang);
    let settings = MenuItem::with_id(app, SETTINGS_ID, l.settings, true, Some("CmdOrCtrl+,"))?;
    let about = MenuItem::with_id(app, ABOUT_ID, &l.about, true, None::<&str>)?;
    // Not the predefined item, so the app decides what ⌘W closes.
    let close_window = MenuItem::with_id(app, CLOSE_WINDOW_ID, l.close_window, true, Some("CmdOrCtrl+W"))?;
    let quit = MenuItem::with_id(app, QUIT_ID, &l.quit, true, Some("CmdOrCtrl+Q"))?;

    let edit = Submenu::with_items(
        app,
        l.edit,
        true,
        &[
            &PredefinedMenuItem::undo(app, Some(l.undo))?,
            &PredefinedMenuItem::redo(app, Some(l.redo))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, Some(l.cut))?,
            &PredefinedMenuItem::copy(app, Some(l.copy))?,
            &PredefinedMenuItem::paste(app, Some(l.paste))?,
            &PredefinedMenuItem::select_all(app, Some(l.select_all))?,
        ],
    )?;

    let view = Submenu::with_items(
        app,
        l.view,
        true,
        &[&PredefinedMenuItem::fullscreen(app, Some(l.fullscreen))?],
    )?;

    let window = Submenu::with_items(
        app,
        l.window,
        true,
        &[
            &PredefinedMenuItem::minimize(app, Some(l.minimize))?,
            &PredefinedMenuItem::maximize(app, Some(l.zoom))?,
        ],
    )?;

    #[cfg(target_os = "macos")]
    {
        let first = Submenu::with_items(
            app,
            APP_NAME,
            true,
            &[
                &about,
                &PredefinedMenuItem::separator(app)?,
                &settings,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::services(app, Some(l.services))?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::hide(app, Some(&l.hide))?,
                &PredefinedMenuItem::hide_others(app, Some(l.hide_others))?,
                &PredefinedMenuItem::show_all(app, Some(l.show_all))?,
                &PredefinedMenuItem::separator(app)?,
                &quit,
            ],
        )?;
        let file = Submenu::with_items(app, l.file, true, &[&close_window])?;
        Menu::with_items(app, &[&first, &file, &edit, &view, &window])
    }

    #[cfg(not(target_os = "macos"))]
    {
        let first = Submenu::with_items(
            app,
            l.file,
            true,
            &[
                &close_window,
                &PredefinedMenuItem::separator(app)?,
                &settings,
                &about,
                &PredefinedMenuItem::separator(app)?,
                &quit,
            ],
        )?;
        Menu::with_items(app, &[&first, &edit, &view, &window])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(Lang::parse("de"), Lang::De);
        assert_eq!(Lang::parse("de-AT"), Lang::De);
        assert_eq!(Lang::parse("en-GB"), Lang::En);
        assert_eq!(Lang::parse("fr"), Lang::En);
    }

    #[test]
    fn app_menu_names_the_app() {
        for lang in [Lang::De, Lang::En] {
            let l = labels(lang);
            assert!(l.about.contains(APP_NAME));
            assert!(l.quit.contains(APP_NAME));
        }
    }

    #[test]
    fn file_menu_has_its_current_macos_name() {
        // macOS calls the menu "Datei" today, no longer "Ablage".
        assert_eq!(labels(Lang::De).file, "Datei");
        assert_eq!(labels(Lang::En).file, "File");
    }

    #[test]
    fn items_with_a_further_step_end_with_ellipsis() {
        // An ellipsis signals that a further step follows (docs/sprache.md).
        let de = labels(Lang::De);
        assert!(de.settings.ends_with("\u{202f}…"), "{}", de.settings);
        let en = labels(Lang::En);
        assert!(en.settings.ends_with('…') && !en.settings.ends_with(" …"), "{}", en.settings);
    }
}
