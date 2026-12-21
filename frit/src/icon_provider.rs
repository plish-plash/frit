//! Where icons come from: the host's icon provider, then the theme with the app's extensions; and where named
//! pictures come from: the host's icon provider.

use std::{collections::HashMap, rc::Rc};

use frit_asset::Image;
use frit_layout::ScaleFactor;
use frit_theme::{IconRole, Theme};

/// Icons that a host puts in front of the theme's, such as the icons of the user's freedesktop icon theme, which
/// `frit-wayland` provides. Install one with [`Gui::set_icon_provider`](crate::Gui::set_icon_provider).
///
/// An icon is looked up by its role's name and then each name it falls back to ([`IconRole::fallbacks`]). For each
/// name, the provider is asked before the theme, so a provider's icon replaces the theme's and the app's of the same
/// name, but an app's own icon (`myapp-frobnicate`) is found before a provider's icon of a shorter name (`myapp`, which
/// in an icon theme is the app's launcher icon). Whatever the provider lacks, the theme has: every icon in the app's
/// [`RoleSet`](crate::RoleSet) is checked to be in the theme, so the provider never has to have any.
///
/// Icons are drawn as templates in the foreground color, so a provider should only return symbolic icons, drawn in one
/// color: only their coverage is used, and a full-color icon would become a silhouette. Full-color icons are
/// [pictures](Self::picture), which [`Picture`](crate::Picture)s show by name.
pub trait IconProvider {
    /// The icon named exactly `name` (without falling back along its dashes, which the GUI does), to be drawn `size`
    /// logical pixels square at `scale`, so `size` times `scale` physical pixels. `None` if the provider doesn't have
    /// it.
    ///
    /// The GUI keeps what this returns, found or not, until the provider or the theme is replaced, so it is called
    /// once for each name, size and scale. A host whose icons changed sets its provider again
    /// ([`Gui::set_icon_provider`](crate::Gui::set_icon_provider)), so that the GUI asks again.
    fn icon(&self, name: &str, size: u32, scale: ScaleFactor) -> Option<Image>;
    /// The full-color image named exactly `name`, such as a file browser's mime type icon (`text-x-generic`), to be
    /// drawn in its own colors `size` logical pixels square at `scale`. `None` if the provider doesn't have it, which
    /// is the default: a provider of only symbolic icons has no pictures.
    ///
    /// Like [`icon`](Self::icon), it is asked for each name a picture falls back to, and the GUI keeps what it
    /// returns.
    fn picture(&self, name: &str, size: u32, scale: ScaleFactor) -> Option<Image> {
        let _ = (name, size, scale);
        None
    }
}

/// The GUI's icon provider, the icon it found for each role, size and scale, provider and theme together, and the
/// provider's picture for each name, size and scale.
#[derive(Default)]
pub(crate) struct IconLookup {
    provider: Option<Rc<dyn IconProvider>>,
    found: HashMap<(IconRole, u32, u32), Option<Image>>,
    pictures: HashMap<(u32, u32), HashMap<String, Option<Image>>>,
}

impl IconLookup {
    pub fn provider(&self) -> Option<&Rc<dyn IconProvider>> {
        self.provider.as_ref()
    }
    pub fn set_provider(&mut self, provider: Option<Rc<dyn IconProvider>>) {
        self.provider = provider;
        self.clear();
    }
    /// Forgets the icons found, when the theme changes.
    pub fn clear(&mut self) {
        self.found.clear();
        self.pictures.clear();
    }
    /// The icon for `role`, `size` logical pixels square at `scale`: for each name it falls back to, the provider's,
    /// then `theme`'s.
    pub fn find(&mut self, theme: &Theme, role: IconRole, size: u32, scale: ScaleFactor) -> Option<Image> {
        let provider = &self.provider;
        self.found
            .entry((role, size, scale.get().to_bits()))
            .or_insert_with(|| {
                role.fallbacks().find_map(|name| {
                    provider
                        .as_ref()
                        .and_then(|provider| provider.icon(name, size, scale))
                        .or_else(|| theme.icon_named(name).cloned())
                })
            })
            .clone()
    }
    /// The provider's picture for the first of `names` it has, each falling back along its dashes before the next,
    /// `size` logical pixels square at `scale`.
    pub fn find_picture(&mut self, names: &[impl AsRef<str>], size: u32, scale: ScaleFactor) -> Option<Image> {
        let provider = self.provider.as_ref()?;
        let found = self.pictures.entry((size, scale.get().to_bits())).or_default();
        names.iter().find_map(|name| {
            let mut name = name.as_ref();
            loop {
                let picture = match found.get(name) {
                    Some(picture) => picture.clone(),
                    None => {
                        let picture = provider.picture(name, size, scale);
                        found.insert(name.to_owned(), picture.clone());
                        picture
                    }
                };
                if picture.is_some() {
                    return picture;
                }
                name = name.rsplit_once('-')?.0;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A provider with one icon, which counts how often it is asked.
    struct OneIcon {
        name: &'static str,
        icon: Image,
        asked: Cell<u32>,
    }
    impl IconProvider for OneIcon {
        fn icon(&self, name: &str, _size: u32, _scale: ScaleFactor) -> Option<Image> {
            self.asked.set(self.asked.get() + 1);
            (name == self.name).then(|| self.icon.clone())
        }
        fn picture(&self, name: &str, size: u32, scale: ScaleFactor) -> Option<Image> {
            self.icon(name, size, scale)
        }
    }

    #[test]
    fn pictures_fall_back_along_dashes_before_the_next_name() {
        let provided = Image::from(frit_asset::Bitmap::new(2, 2));
        let provider = Rc::new(OneIcon {
            name: "text-x",
            icon: provided.clone(),
            asked: Cell::new(0),
        });
        let mut lookup = IconLookup::default();
        let scale = ScaleFactor::identity();
        assert_eq!(lookup.find_picture(&["text-x-python"], 32, scale), None);
        lookup.set_provider(Some(provider.clone()));
        assert_eq!(
            lookup.find_picture(&["text-x-python", "text-x-generic"], 32, scale),
            Some(provided.clone())
        );
        assert_eq!(provider.asked.get(), 2);
        // Names it doesn't have at all fall back to nothing, and each name is asked once.
        assert_eq!(lookup.find_picture(&["image-png", "image"], 32, scale), None);
        assert_eq!(provider.asked.get(), 4);
        lookup.find_picture(&["image-png", "text-x-python"], 32, scale);
        assert_eq!(provider.asked.get(), 4);
    }

    #[test]
    fn providers_come_before_the_theme_for_each_name() {
        let svg =
            br#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="8" height="8"/></svg>"#;
        let theme = Theme::light();
        let provided = Image::from_svg(svg).unwrap();
        let provider = Rc::new(OneIcon {
            name: "edit",
            icon: provided.clone(),
            asked: Cell::new(0),
        });
        let mut lookup = IconLookup::default();
        lookup.set_provider(Some(provider.clone()));
        let scale = ScaleFactor::identity();
        // The theme's edit-clear is found before the provider's edit.
        let clear = IconRole::new("edit-clear-all");
        assert_eq!(
            lookup.find(&theme, clear, 16, scale).as_ref(),
            theme.icon(IconRole::EDIT_CLEAR)
        );
        // The provider has no go-up, so the theme's is found, but it has edit, which the theme doesn't.
        assert_eq!(
            lookup.find(&theme, IconRole::GO_UP, 16, scale).as_ref(),
            theme.icon(IconRole::GO_UP)
        );
        assert_eq!(
            lookup.find(&theme, IconRole::new("edit-frobnicate"), 16, scale),
            Some(provided)
        );
        // Each role is looked up once for a size and scale.
        let asked = provider.asked.get();
        lookup.find(&theme, IconRole::GO_UP, 16, scale);
        assert_eq!(provider.asked.get(), asked);
        lookup.find(&theme, IconRole::GO_UP, 16, ScaleFactor::new(2.0));
        assert_eq!(provider.asked.get(), asked + 1);
    }
}
