//! The icons of the user's freedesktop icon theme, as the GUIs' icon provider.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs::File,
    io::BufReader,
    path::PathBuf,
    sync::Arc,
};

use frit::{Bitmap, IconProvider, Image, ScaleFactor};
use icon::{FileType, Icons, Theme};

/// The icons of an installed icon theme (the freedesktop icon theme specification), found with the `icon` crate, which
/// follows the theme's inheritance down to `hicolor`.
///
/// For each icon's name, it looks for `name-symbolic`, then `name` if that icon is drawn in one color
/// ([`Image::is_one_color`]): GUIs draw icons as templates in the foreground color, so a full-color icon would become a
/// silhouette, and the theme's icon is used instead. Only the coverage of an icon is used, so the colors and recoloring
/// classes of symbolic icons don't matter. Pictures, drawn in their own colors, are looked up by their name alone.
pub(crate) struct SystemIcons {
    theme: Arc<Theme>,
    /// Each file loaded so far, shared by every window and by icons and pictures: `None` if it couldn't be read.
    loaded: RefCell<HashMap<PathBuf, Option<Loaded>>>,
}

/// An image loaded from a file, and whether it is drawn in one color, found out the first time it is used as an icon.
struct Loaded {
    image: Image,
    one_color: Cell<Option<bool>>,
}

impl SystemIcons {
    /// The icon theme with the internal name (its directory's name) `name`, such as `Adwaita` or `Papirus`. Looks for
    /// the installed themes in the standard directories, so a theme installed since the last call is found. `None`,
    /// with a warning, if it isn't installed.
    pub fn new(name: &str) -> Option<Self> {
        Self::from_icons(&Icons::new(), name)
    }
    /// The icon theme `name` among `icons`.
    fn from_icons(icons: &Icons, name: &str) -> Option<Self> {
        let Some(theme) = icons.theme(name) else {
            log::warn!("the icon theme {name} isn't installed, so only the app's own icons are shown");
            return None;
        };
        Some(SystemIcons {
            theme,
            loaded: RefCell::default(),
        })
    }
    /// The image named `name` for `size` logical pixels at `scale`, if the theme has it and it can be read. Unless
    /// `full_color`, only if it is symbolic or drawn in one color.
    fn find(&self, name: &str, size: u32, scale: ScaleFactor, symbolic: bool, full_color: bool) -> Option<Image> {
        // Icon themes have whole scales: at a fractional one, the next larger is scaled down.
        let scale = (scale.get().ceil() as u32).max(1);
        let file = self.theme.find_icon(name, size, scale)?;
        let mut loaded = self.loaded.borrow_mut();
        let loaded = loaded
            .entry(file.path().to_owned())
            .or_insert_with_key(|path| {
                let image = match file.file_type() {
                    FileType::Svg => {
                        let data = std::fs::read(path).ok()?;
                        Image::from_svg(&data)
                            .inspect_err(|error| log::warn!("can't use the icon {}: {error}", path.display()))
                            .ok()?
                    }
                    FileType::Png => {
                        let file = File::open(path).ok()?;
                        Bitmap::read(BufReader::new(file))
                            .inspect_err(|error| log::warn!("can't use the icon {}: {error}", path.display()))
                            .ok()?
                            .into()
                    }
                    FileType::Xpm => return None,
                };
                Some(Loaded {
                    image,
                    one_color: Cell::new(None),
                })
            })
            .as_ref()?;
        let one_color = || match loaded.one_color.get() {
            Some(one_color) => one_color,
            None => {
                let one_color = loaded.image.is_one_color();
                loaded.one_color.set(Some(one_color));
                one_color
            }
        };
        let usable = full_color || symbolic || one_color();
        usable.then(|| loaded.image.clone())
    }
}

impl IconProvider for SystemIcons {
    fn icon(&self, name: &str, size: u32, scale: ScaleFactor) -> Option<Image> {
        let symbolic = format!("{name}-symbolic");
        [(symbolic.as_str(), true), (name, false)]
            .into_iter()
            .find_map(|(name, symbolic)| self.find(name, size, scale, symbolic, false))
    }
    fn picture(&self, name: &str, size: u32, scale: ScaleFactor) -> Option<Image> {
        self.find(name, size, scale, false, true)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use icon::IconSearch;

    use super::*;

    fn svg(color: &str, second: Option<&str>) -> String {
        let second = second.map_or(String::new(), |color| {
            format!(r#"<rect x="8" width="8" height="16" fill="{color}"/>"#)
        });
        let first = format!(r#"<rect width="8" height="16" fill="{color}"/>"#);
        format!(r#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg">{first}{second}</svg>"#)
    }

    /// Writes a small icon theme named `FritTest` in `root`.
    fn write_theme(root: &Path) {
        let theme = root.join("FritTest");
        let index = "[Icon Theme]\nName=Frit test\nDirectories=16x16/actions,symbolic/actions\n\n\
                     [16x16/actions]\nSize=16\nType=Fixed\n\n\
                     [symbolic/actions]\nSize=16\nMinSize=8\nMaxSize=512\nType=Scalable\n";
        let files = [
            ("index.theme", index.to_string()),
            // A symbolic icon is used whatever its colors, and before the full-color one of the same name.
            ("symbolic/actions/both-symbolic.svg", svg("#444", Some("#f44336"))),
            ("16x16/actions/both.svg", svg("#444", Some("#4285f4"))),
            // Without a symbolic icon, a plain one is used only if it is one color.
            ("16x16/actions/plain.svg", svg("#444", None)),
            ("16x16/actions/colorful.svg", svg("#444", Some("#4285f4"))),
            ("16x16/actions/broken.svg", "not an svg".to_string()),
        ];
        for (path, contents) in files {
            let path = theme.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
    }

    #[test]
    fn symbolic_and_one_color_icons_only() {
        let root = std::env::temp_dir().join(format!("frit-icon-theme-{}", std::process::id()));
        write_theme(&root);
        let icons = IconSearch::new_from(vec![root.clone()]).search().icons();
        let result = std::panic::catch_unwind(|| {
            assert!(SystemIcons::from_icons(&icons, "NotInstalled").is_none());
            let theme = SystemIcons::from_icons(&icons, "FritTest").unwrap();
            let find = |name| theme.icon(name, 16, ScaleFactor::new(1.5));
            let both = find("both").unwrap();
            assert!(!both.is_one_color(), "the symbolic icon is found first");
            assert!(find("plain").is_some());
            assert!(find("colorful").is_none());
            assert!(find("broken").is_none());
            assert!(find("missing").is_none());
            // Each file is loaded once.
            assert_eq!(find("both"), Some(both));
            // Pictures are any icon of the name, in color.
            let picture = |name| theme.picture(name, 16, ScaleFactor::identity());
            assert!(!picture("colorful").unwrap().is_one_color());
            assert!(picture("plain").is_some());
            assert!(picture("broken").is_none());
        });
        std::fs::remove_dir_all(&root).unwrap();
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }
}
