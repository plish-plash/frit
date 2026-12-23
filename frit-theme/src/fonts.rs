//! Fonts: the font system that text is laid out with, and, with the `system` feature, the system's fonts.

use std::{
    borrow::Cow,
    cell::{RefCell, RefMut},
    io::{Error as IoError, ErrorKind},
    rc::Rc,
    sync::Arc,
};

use frit_asset::{AssetError, AssetSource};
use parley::{
    FontContext, FontFamily, FontFamilyName, Language, LayoutContext,
    fontique::{Blob, Collection, CollectionOptions, GenericFamily, SourceCache},
};
use skrifa::raw::{FileRef, ReadError};

use crate::ColorRole;

/// The brush of text laid out with a [`FontSystem`]: what a span is drawn with, besides its font.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextBrush {
    /// The color role of the span, or `None` for the color the text is drawn in (such as the foreground).
    pub color: Option<ColorRole>,
    /// Whether [`ColorRole::CODE_BACKGROUND`] is drawn behind the span.
    pub code: bool,
}

/// Access to the fonts installed on the system, through fontconfig on Linux, DirectWrite on Windows and Core Text on
/// macOS.
///
/// A host that wants system fonts creates one and loads its themes with it ([`Theme::load_with`](crate::Theme::load_with),
/// [`Themes::built_in_with`](crate::Themes::built_in_with)). Those themes can then name system font families, and text
/// falls back to system fonts for characters the theme's fonts lack (such as CJK or emoji). Fonts are only read when
/// text needs them.
///
/// It can only be created with the `system` feature of `frit-theme`. Without it, nothing in frit touches the
/// system's fonts, which embedded apps such as games rely on (ARCHITECTURE.md, Theming).
///
/// Cloning is cheap and shares the same fonts.
#[derive(Clone)]
pub struct SystemFonts {
    #[cfg(feature = "system")]
    collection: Collection,
    #[cfg(not(feature = "system"))]
    never: std::convert::Infallible,
}

impl SystemFonts {
    /// Connects to the system's fonts.
    ///
    /// This is quick on Linux and Windows, where the system keeps an index of its fonts. On macOS it reads every
    /// installed font, so it takes longer the more fonts are installed. Create one and share it (cloning is cheap).
    #[cfg(feature = "system")]
    #[allow(
        clippy::new_without_default,
        reason = "creating one reaches the system, so it should be explicit"
    )]
    pub fn new() -> Self {
        SystemFonts {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: true,
            }),
        }
    }
    /// A collection of the system's fonts, to register a theme's own fonts in. Clones share the system's fonts.
    fn collection(&self) -> Collection {
        #[cfg(feature = "system")]
        return self.collection.clone();
        #[cfg(not(feature = "system"))]
        match self.never {}
    }
}

/// A font collection being filled, before it becomes a [`FontSystem`].
pub(crate) struct FontLoader {
    collection: Collection,
    /// The families of the theme's text fonts, in the order the theme lists them, without repeats.
    text: Vec<String>,
    /// The families of its code fonts, likewise.
    code: Vec<String>,
}

/// Which text a font being loaded is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FontUse {
    Text,
    Code,
}

impl FontLoader {
    /// A loader with no fonts, which can find system fonts if `system_fonts` is given.
    pub fn new(system_fonts: Option<&SystemFonts>) -> Self {
        let collection = match system_fonts {
            Some(system_fonts) => system_fonts.collection(),
            None => Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
        };
        FontLoader {
            collection,
            text: Vec::new(),
            code: Vec::new(),
        }
    }
    fn add_family(&mut self, font_use: FontUse, name: &str) {
        let families = match font_use {
            FontUse::Text => &mut self.text,
            FontUse::Code => &mut self.code,
        };
        if !families.iter().any(|family| family == name) {
            families.push(name.to_string());
        }
    }
    /// Loads the font files at `paths` in `asset_source`, for `font_use`. It is an error if one can't be used.
    pub fn load_assets<'a, S: AssetSource>(
        &mut self,
        font_use: FontUse,
        asset_source: &mut S,
        paths: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), AssetError> {
        for path in paths {
            let data = frit_asset::load_bytes(asset_source, path)?;
            let invalid = |message: &str| {
                AssetError::with_path(&*asset_source, path, IoError::new(ErrorKind::InvalidData, message))
            };
            check_font_file(&data).map_err(invalid)?;
            // Fonts without a name or a character map are left out.
            let families = self.collection.register_fonts(Blob::new(Arc::new(data)), None);
            if families.is_empty() {
                return Err(invalid(
                    "the font has no family name, or no characters that can be used",
                ));
            }
            for (id, _) in families {
                if let Some(name) = self.collection.family_name(id).map(str::to_string) {
                    self.add_family(font_use, &name);
                }
            }
        }
        Ok(())
    }
    /// Adds the system family `name` for `font_use`, which can also be a generic family: `sans-serif`, `serif`,
    /// `monospace`, `system-ui`, `emoji`, ... The loader must have been created with system fonts.
    ///
    /// Returns `false` if no such family is installed.
    pub fn add_system_family(&mut self, font_use: FontUse, name: &str) -> bool {
        let id = match GenericFamily::parse(name) {
            Some(generic) => self.collection.generic_families(generic).next(),
            None => self.collection.family_id(name),
        };
        let Some(name) = id.and_then(|id| self.collection.family_name(id)).map(str::to_string) else {
            return false;
        };
        self.add_family(font_use, &name);
        true
    }
    /// Makes the font system. Text is drawn in the first family, and characters it lacks in the next families that
    /// have them, then in the system's fallback fonts if the loader has system fonts. Code is drawn in the code
    /// families, and what they lack as text is.
    pub fn finish(self) -> FontSystem {
        let list = |families: &mut dyn Iterator<Item = &String>| {
            FontFamily::List(Cow::Owned(
                families
                    .map(|name| FontFamilyName::Named(Cow::Owned(name.clone())))
                    .collect(),
            ))
        };
        let family = list(&mut self.text.iter());
        let code_family = list(&mut self.code.iter().chain(&self.text));
        let locale = Language::parse(&FontSystem::system_locale()).ok();
        FontSystem(Rc::new(Inner {
            fonts: RefCell::new(FontContext {
                collection: self.collection,
                source_cache: SourceCache::default(),
            }),
            layout: RefCell::new(LayoutContext::new()),
            family,
            code_family,
            locale,
        }))
    }
}

/// Checks that `data` is a whole font file, or says what is wrong with it. The font collection only leaves out what it
/// can't read, and doesn't notice missing glyphs.
fn check_font_file(data: &[u8]) -> Result<(), &'static str> {
    if data.starts_with(b"wOFF") || data.starts_with(b"wOF2") {
        return Err("it is a web font (WOFF), which has to be converted to TTF or OTF");
    }
    let not_a_font = |_: ReadError| "it isn't a TTF or OTF font";
    for font in FileRef::new(data).map_err(not_a_font)?.fonts() {
        let font = font.map_err(not_a_font)?;
        let whole = (font.table_directory().table_records().iter())
            .all(|table| u64::from(table.offset()) + u64::from(table.length()) <= data.len() as u64);
        if !whole {
            return Err("the font is cut off: the file is shorter than it says");
        }
    }
    Ok(())
}

struct Inner {
    fonts: RefCell<FontContext>,
    layout: RefCell<LayoutContext<TextBrush>>,
    family: FontFamily<'static>,
    code_family: FontFamily<'static>,
    locale: Option<Language>,
}

/// A shared handle to a font system: the loaded fonts, and parley's contexts for laying out text with them.
///
/// Cloning is cheap and shares the same fonts. The theme owns the font system, and widgets that show text keep a
/// handle.
#[derive(Clone)]
pub struct FontSystem(Rc<Inner>);

impl FontSystem {
    /// The user's locale (for example `en-US`), used for text shaping and for choosing fallback fonts. Falls back to
    /// `en-US`, with a warning, if it can't be found.
    pub fn system_locale() -> String {
        sys_locale::get_locale().unwrap_or_else(|| {
            log::warn!("failed to get system locale, falling back to en-US");
            "en-US".to_string()
        })
    }
    /// Creates a font system with the fonts loaded from `paths` in `asset_source`. Text is drawn in the family of
    /// the first font, code included.
    ///
    /// # Errors
    ///
    /// Returns an error, which names the file, if one is missing or can't be used as a font: it isn't a TTF or OTF
    /// font (or a collection of them), or it is cut off.
    pub fn with_font_assets<'a, S: AssetSource>(
        asset_source: &mut S,
        paths: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, AssetError> {
        let mut loader = FontLoader::new(None);
        loader.load_assets(FontUse::Text, asset_source, paths)?;
        Ok(loader.finish())
    }
    /// Borrows parley's font and layout contexts, to lay out text.
    ///
    /// # Panics
    ///
    /// Panics if they are already borrowed.
    pub fn contexts(&self) -> (RefMut<'_, FontContext>, RefMut<'_, LayoutContext<TextBrush>>) {
        (self.0.fonts.borrow_mut(), self.0.layout.borrow_mut())
    }
    /// The font families text is drawn in, as a parley style: the theme's fonts, the default family first.
    pub fn family(&self) -> &FontFamily<'static> {
        &self.0.family
    }
    /// The font families code is drawn in, as a parley style: the theme's code fonts, then its other fonts for the
    /// characters they lack. Without code fonts, the same as [`family`](Self::family).
    pub fn code_family(&self) -> &FontFamily<'static> {
        &self.0.code_family
    }
    /// The locale text is shaped for, as a parley style.
    pub fn locale(&self) -> Option<Language> {
        self.0.locale
    }
}
