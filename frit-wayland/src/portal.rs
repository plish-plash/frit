//! The desktop's settings from the XDG desktop portal: the light or dark preference, and the icon theme.

use std::{sync::mpsc, time::Duration};

use calloop::channel::Sender;
use frit::Variant;
use zbus::zvariant::OwnedValue;

use crate::runtime::Internal;

/// The light or dark preference, which every portal backend gives.
const COLOR_SCHEME: (&str, &str) = ("org.freedesktop.appearance", "color-scheme");
/// The icon theme's internal name (its directory's name). The GNOME and GTK backends give GNOME's settings, which
/// desktops that use the GTK backend (such as sway or niri) set too; without it, the app shows its own icons.
const ICON_THEME: (&str, &str) = ("org.gnome.desktop.interface", "icon-theme");

/// How long the app waits for the portal's answer before it opens its windows, so that a dark desktop doesn't first
/// see them light.
const FIRST_ANSWER_TIMEOUT: Duration = Duration::from_millis(250);

/// The desktop's settings that the app follows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    /// Light if the desktop has no preference.
    pub variant: Variant,
    /// `None` if the desktop has no icon theme setting.
    pub icon_theme: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            variant: Variant::Light,
            icon_theme: None,
        }
    }
}

/// Starts following the desktop's settings on a thread of its own, which sends each change with `sender`. Returns the
/// settings now, if the portal answers in time: the defaults if the desktop has no portal.
pub(crate) fn follow_settings(sender: Sender<Internal>) -> Settings {
    let (first, first_answer) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("frit-portal".to_string())
        .spawn(move || {
            if let Err(error) = watch(&first, &sender) {
                log::info!("can't follow the desktop's settings: {error}");
            }
        });
    if spawned.is_err() {
        return Settings::default();
    }
    first_answer.recv_timeout(FIRST_ANSWER_TIMEOUT).unwrap_or_default()
}

/// Reads the settings, sends them with `first`, then sends every change with `sender` until the app exits.
fn watch(first: &mpsc::Sender<Settings>, sender: &Sender<Internal>) -> zbus::Result<()> {
    let connection = zbus::blocking::Connection::session()?;
    let settings = zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    // Subscribed before reading, so that no change is missed in between.
    let changes = settings.receive_signal("SettingChanged")?;
    // A setting the backend doesn't have is an error, which leaves it at its default.
    let read = |(namespace, key): (&str, &str)| settings.call::<_, _, OwnedValue>("ReadOne", &(namespace, key)).ok();
    let _ = first.send(Settings {
        variant: read(COLOR_SCHEME).map_or(Variant::Light, |value| variant(&value)),
        icon_theme: read(ICON_THEME).and_then(|value| icon_theme(&value)),
    });
    for message in changes {
        let (namespace, key, value): (String, String, OwnedValue) = message.body().deserialize()?;
        let setting = (namespace.as_str(), key.as_str());
        let event = if setting == COLOR_SCHEME {
            Internal::Variant(variant(&value))
        } else if setting == ICON_THEME {
            Internal::IconTheme(icon_theme(&value))
        } else {
            continue;
        };
        if sender.send(event).is_err() {
            break;
        }
    }
    Ok(())
}

/// The variant for a `color-scheme` value: 1 is dark, 2 light, and 0 no preference, which is light.
fn variant(value: &OwnedValue) -> Variant {
    match u32::try_from(value) {
        Ok(1) => Variant::Dark,
        _ => Variant::Light,
    }
}

/// The icon theme of an `icon-theme` value: a name, or `None` if it is empty or not a string.
fn icon_theme(value: &OwnedValue) -> Option<String> {
    <&str>::try_from(value)
        .ok()
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}
