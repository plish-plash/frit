//! Theme data for frit: colors and visuals named by typed roles, the template images in the theme's atlas, icons and
//! fonts, loaded from any [`AssetSource`].
//!
//! UI code names what things are for, with roles such as [`ColorRole::ACCENT`] or [`VisualRole::BUTTON_DELETE`], and
//! the [`Theme`] decides how each looks. A role the theme doesn't define falls back along its name: an app's
//! `button.publish` looks like `button` until a theme defines it. Visual roles have a [`Look`] for each
//! [`VisualState`], and the theme derives the states it doesn't define from the normal look (see [`StateRules`]).
//!
//! An app adds roles of its own with an [`Extension`], and lists the roles it uses in a [`RoleSet`], which its themes
//! are checked against before it starts ([`Themes::with_roles`]), so that a role can never be missing while it runs. A
//! theme checked against the set panics when it is asked for a role that is neither built in nor in the set, so a role
//! left out of it fails the first time it is used, in every theme.
//!
//! This crate has no GPU types, so a theme can be loaded (and a `frit::Gui` built with it) without a wgpu
//! device, for example in tests. `frit` uploads the atlas when it prepares its first frame, and draws the roles. It
//! depends on `frit-asset` (for loading) and `frit-color`, and re-exports the asset sources and image types its API
//! takes, so that apps don't depend on `frit-asset` themselves.
//!
//! The theme format is described in the docs of [`Theme`]. The light and dark themes are built in ([`Theme::light`],
//! [`Theme::dark`]): they are embedded in the program, so apps need no theme files and nothing is read from the system.
//! Their files are in this crate's `themes` directory.
//!
//! A program that uses the built-in themes also embeds their fonts, [Inter](https://rsms.me/inter/) and
//! [JetBrains Mono](https://www.jetbrains.com/lp/mono/), which are under the SIL Open Font License. That license's text
//! and the copyright notices must come with the program: they are in this crate's `themes/Inter-OFL.txt` and
//! `themes/JetBrainsMono-OFL.txt`.
//!
//! With the `system` cargo feature, a host can create [`SystemFonts`] and load themes with it, so that they can name
//! system font families and fall back to system fonts for characters their own fonts lack. Without it, nothing in this
//! crate touches the system's fonts.
//!
//! # Example
//!
//! ```no_run
//! use frit_theme::{ColorRole, DirectorySource, Theme};
//!
//! let built_in = Theme::light();
//! println!("background: {:?}", built_in.color(ColorRole::BACKGROUND));
//! // A theme of the app's own, from a directory.
//! let custom = Theme::load(&mut DirectorySource::new("assets/theme".into()))?;
//! # Ok::<(), frit_theme::AssetError>(())
//! ```

#![warn(missing_docs)]

mod extension;
mod fonts;
mod roles;

use std::{
    collections::HashMap,
    fmt,
    io::{Error as IoError, ErrorKind},
    rc::Rc,
};

use euclid::SideOffsets2D;
use fonts::{FontLoader, FontUse};
/// Loading from zip archives, with the `zip` cargo feature.
#[cfg(feature = "zip")]
pub use frit_asset::ArchiveSource;
/// Where themes, extensions and images are loaded from, and the images that icons and pictures show (from
/// `frit-asset`).
pub use frit_asset::{
    AssetError, AssetSource, Bitmap, BitmapRect, BitmapSize, DirectorySource, Image, ImageSize, MemorySource,
    SubdirectorySource, Svg, SvgError, load_bitmap, load_image, load_svg,
};
use frit_color::Rgba;
/// The text layout library whose contexts [`FontSystem`] holds.
pub use parley;
use serde::{Deserialize, Deserializer, de::Error as _};

pub use crate::{
    extension::{Extension, ExtensionError},
    fonts::{FontSystem, SystemFonts, TextBrush},
    roles::*,
};

/// Deserializes side offsets (such as a nine-slice's insets) from any of:
///
/// - a number, for every side;
/// - `[vertical, horizontal]`;
/// - `[top, right, bottom, left]`;
/// - a map of `top`, `right`, `bottom` and `left`, in which a missing side is zero.
///
/// Use it on a field with `#[serde(deserialize_with = "side_offsets")]`. (`SideOffsets2D` comes from euclid, so it
/// can't implement `Deserialize` here, and euclid's own implementation needs a `_unit` key.)
fn side_offsets<'de, D, T, U>(deserializer: D) -> Result<SideOffsets2D<T, U>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Copy + Default,
{
    #[derive(Deserialize)]
    #[serde(untagged, bound(deserialize = "T: Deserialize<'de> + Default"))]
    enum Form<T> {
        All(T),
        List(Vec<T>),
        Sides(Sides<T>),
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields, bound(deserialize = "T: Deserialize<'de> + Default"))]
    struct Sides<T> {
        #[serde(default)]
        top: T,
        #[serde(default)]
        right: T,
        #[serde(default)]
        bottom: T,
        #[serde(default)]
        left: T,
    }
    const EXPECTED: &str = "expected a number, a list of 2 or 4 numbers ([vertical, horizontal] or [top, right, bottom, \
                            left]), or a map of top, right, bottom and left";
    let [top, right, bottom, left] =
        match Form::<T>::deserialize(deserializer).map_err(|_| D::Error::custom(EXPECTED))? {
            Form::All(all) => [all; 4],
            Form::List(list) => match list[..] {
                [vertical, horizontal] => [vertical, horizontal, vertical, horizontal],
                [top, right, bottom, left] => [top, right, bottom, left],
                _ => return Err(D::Error::custom(EXPECTED)),
            },
            Form::Sides(sides) => [sides.top, sides.right, sides.bottom, sides.left],
        };
    Ok(SideOffsets2D::new(top, right, bottom, left))
}

/// The looks of a visual role in `config.yaml`. format.md documents this format: keep it in sync.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VisualConfig {
    normal: LookConfig,
    hover: Option<LookConfig>,
    press: Option<LookConfig>,
    disabled: Option<LookConfig>,
    toggled: Option<LookConfig>,
    toggled_hover: Option<LookConfig>,
    toggled_press: Option<LookConfig>,
    toggled_disabled: Option<LookConfig>,
}

fn some_side_offsets<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<AtlasInsets>, D::Error> {
    side_offsets(deserializer).map(Some)
}

/// A look in `config.yaml`: an image (`rect`, with `insets` for a nine-slice, and an `inner` image for its joined
/// sides), or a solid `color`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LookConfig {
    rect: Option<AtlasRect>,
    #[serde(default, deserialize_with = "some_side_offsets")]
    insets: Option<AtlasInsets>,
    inner: Option<AtlasRect>,
    colors: Option<PartColors>,
    color: Option<Rgba>,
    foreground: Option<Rgba>,
}

impl LookConfig {
    fn into_look(self) -> Result<Look, &'static str> {
        let LookConfig {
            rect,
            insets,
            inner,
            colors,
            color,
            foreground,
        } = self;
        match (rect, color) {
            (Some(_), None) if inner.is_some() && insets.is_none() => Err("an inner image needs insets"),
            (Some(rect), None) => Ok(Look {
                shape: Shape::Image { rect, insets, inner },
                colors,
                foreground,
            }),
            (None, Some(color)) if insets.is_none() && inner.is_none() && colors.is_none() => Ok(Look {
                shape: Shape::Fill,
                colors: Some(PartColors {
                    fill: color,
                    ..PartColors::splat(Rgba::NONE)
                }),
                foreground,
            }),
            _ => Err("a look has either a rect (with optional insets, inner and colors) or a color"),
        }
    }
}

/// A metric in `config.yaml`: [side offsets](side_offsets), so one number or a value for each side.
#[derive(Clone, Debug, Deserialize)]
#[serde(transparent)]
struct MetricConfig(#[serde(deserialize_with = "side_offsets")] SideOffsets2D<f32, euclid::UnknownUnit>);

/// The contents of `config.yaml`. format.md documents this format: keep it in sync.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeConfig {
    variant: Variant,
    #[serde(default)]
    font_files: Vec<String>,
    #[serde(default)]
    system_fonts: Vec<String>,
    #[serde(default)]
    code_font_files: Vec<String>,
    #[serde(default)]
    code_system_fonts: Vec<String>,
    fonts: HashMap<String, Font>,
    texture: String,
    texture_scale: f32,
    colors: HashMap<String, Rgba>,
    metrics: HashMap<String, MetricConfig>,
    surfaces: HashMap<String, LookConfig>,
    states: StateRules,
    visuals: HashMap<String, VisualConfig>,
    /// The path of each icon's SVG.
    #[serde(default)]
    icons: HashMap<String, String>,
}

/// A theme: colors and visuals for roles, the atlas their images come from, icons and fonts.
///
/// A theme is only data. `frit` draws its roles. Load one with [`load`](Self::load), or use a built-in one.
///
/// The format of a theme follows.
///
/// Cloning is cheap: the atlas, icons and fonts are shared.
#[doc = include_str!("format.md")]
#[derive(Clone)]
pub struct Theme {
    variant: Variant,
    font_system: FontSystem,
    atlas: Rc<Bitmap>,
    texture_scale: f32,
    colors: HashMap<String, Rgba>,
    fonts: HashMap<String, Font>,
    metrics: HashMap<String, Metric>,
    surfaces: HashMap<String, Look>,
    states: StateRules,
    visuals: HashMap<String, Visual>,
    icons: HashMap<String, Image>,
    /// The app's roles, once the theme has been checked to define them ([`with_roles`](Self::with_roles)). The theme
    /// then panics when it is asked for a role that is neither built in nor one of them.
    roles: Option<RoleSet>,
}

/// The fonts of the built-in themes, embedded once for both: Inter in two weights, and JetBrains Mono for code, in its
/// version without ligatures.
const BUILT_IN_FONTS: [(&str, &[u8]); 3] = [
    ("Inter-Regular.ttf", include_bytes!("../themes/Inter-Regular.ttf")),
    ("Inter-SemiBold.ttf", include_bytes!("../themes/Inter-SemiBold.ttf")),
    (
        "JetBrainsMonoNL-Regular.ttf",
        include_bytes!("../themes/JetBrainsMonoNL-Regular.ttf"),
    ),
];
/// The atlas of the built-in themes. It holds templates, which have no colors, so both themes share it.
const BUILT_IN_ATLAS: &[u8] = include_bytes!("../themes/atlas.png");
/// The icons of the built-in themes, which have no colors either, at the paths their `config.yaml` files name.
macro_rules! built_in_icons {
    ($($name:literal),* $(,)?) => {
        [$((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../themes/icons/", $name, ".svg")) as &[u8])),*]
    };
}
const BUILT_IN_ICONS: [(&str, &[u8]); 25] = built_in_icons![
    "document-open",
    "document-save",
    "edit-clear",
    "edit-copy",
    "edit-cut",
    "edit-delete",
    "edit-find",
    "edit-paste",
    "edit-redo",
    "edit-select-all",
    "edit-undo",
    "go-next",
    "go-previous",
    "go-up",
    "list-add",
    "list-remove",
    "view-refresh",
    "window-close",
    "window-maximize",
    "window-minimize",
    "window-restore",
    "zoom-fit-best",
    "zoom-in",
    "zoom-original",
    "zoom-out",
];

/// `name`, then each shorter name made by removing its last dot-separated part: `a.b.c`, `a.b`, `a`.
fn fallbacks(name: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(name), |name| name.rsplit_once('.').map(|(rest, _)| rest))
}

impl Theme {
    /// The built-in light theme. It is embedded in the program, so it needs no files and reads nothing from the
    /// system.
    pub fn light() -> Self {
        Self::light_with(None)
    }
    /// The built-in dark theme. Like [`light`](Self::light), it needs no files.
    pub fn dark() -> Self {
        Self::dark_with(None)
    }
    /// The built-in light theme, with fonts from `system_fonts` for characters its own fonts lack (see
    /// [`SystemFonts`]). With `None`, the same as [`light`](Self::light).
    pub fn light_with(system_fonts: Option<&SystemFonts>) -> Self {
        Self::built_in(
            "built-in light theme",
            include_bytes!("../themes/light/config.yaml"),
            system_fonts,
        )
    }
    /// The built-in dark theme, with fonts from `system_fonts` for characters its own fonts lack (see
    /// [`SystemFonts`]). With `None`, the same as [`dark`](Self::dark).
    pub fn dark_with(system_fonts: Option<&SystemFonts>) -> Self {
        Self::built_in(
            "built-in dark theme",
            include_bytes!("../themes/dark/config.yaml"),
            system_fonts,
        )
    }
    fn built_in(name: &str, config: &'static [u8], system_fonts: Option<&SystemFonts>) -> Self {
        let mut source = MemorySource::new(name)
            .with("config.yaml", config)
            .with("atlas.png", BUILT_IN_ATLAS);
        for (path, data) in BUILT_IN_FONTS.into_iter().chain(BUILT_IN_ICONS) {
            source = source.with(path, data);
        }
        Self::load_with(&mut source, system_fonts).unwrap_or_else(|error| panic!("the {name} is invalid: {error}"))
    }
    /// Loads a theme from `asset_source`, whose root holds `config.yaml`. System fonts aren't loaded, so the theme
    /// can't name any (see [`load_with`](Self::load_with)).
    ///
    /// # Errors
    ///
    /// Returns an error if a file is missing, a font file isn't a font, `config.yaml` is invalid, a built-in role
    /// ([`ColorRole::BUILT_IN`], [`VisualRole::BUILT_IN`]) is missing, an image isn't inside the atlas, an icon isn't a
    /// valid SVG, or the theme names a system font. The error names the file and the problem.
    pub fn load<S: AssetSource>(asset_source: &mut S) -> Result<Self, AssetError> {
        Self::load_with(asset_source, None)
    }
    /// Loads a theme from `asset_source`, whose root holds `config.yaml`, with fonts from `system_fonts`: the system
    /// font families the theme names, and fonts for characters that the theme's fonts lack (see [`SystemFonts`]).
    /// With `None`, the same as [`load`](Self::load).
    ///
    /// # Errors
    ///
    /// Returns the errors of [`load`](Self::load), except that with system fonts, a theme can name system font
    /// families: it is an error if one isn't installed. The error names the font.
    pub fn load_with<S: AssetSource>(
        asset_source: &mut S,
        system_fonts: Option<&SystemFonts>,
    ) -> Result<Self, AssetError> {
        let config: ThemeConfig = frit_asset::load_yaml(asset_source, "config.yaml")?;
        let invalid = |asset_source: &S, message: String| {
            AssetError::with_path(
                asset_source,
                "config.yaml",
                IoError::new(ErrorKind::InvalidData, message),
            )
        };
        let font_system = Self::load_fonts(&config, asset_source, system_fonts)
            .map_err(|error| error.unwrap_or_else(|message| invalid(asset_source, message)))?;
        let mut visuals = HashMap::new();
        for (name, visual) in config.visuals {
            let looks = [
                Some(visual.normal),
                visual.hover,
                visual.press,
                visual.disabled,
                visual.toggled,
                visual.toggled_hover,
                visual.toggled_press,
                visual.toggled_disabled,
            ]
            .map(|look| look.map(LookConfig::into_look).transpose());
            let mut converted = [None; 8];
            for (slot, look) in converted.iter_mut().zip(looks) {
                *slot = look.map_err(|message| invalid(asset_source, format!("visual {name}: {message}")))?;
            }
            visuals.insert(name, Visual { looks: converted });
        }
        let mut surfaces = HashMap::new();
        for (name, look) in config.surfaces {
            let look = look
                .into_look()
                .map_err(|message| invalid(asset_source, format!("surface {name}: {message}")))?;
            surfaces.insert(name, look);
        }
        let atlas = frit_asset::load_bitmap(asset_source, &config.texture)?;
        let icons = load_icons(asset_source, config.icons)?;
        let theme = Theme {
            variant: config.variant,
            font_system,
            atlas: Rc::new(atlas),
            texture_scale: config.texture_scale,
            colors: config.colors,
            fonts: config.fonts,
            metrics: config
                .metrics
                .into_iter()
                .map(|(name, MetricConfig(sides))| {
                    let sides = [sides.top, sides.right, sides.bottom, sides.left];
                    (name, Metric { sides })
                })
                .collect(),
            surfaces,
            states: config.states,
            visuals,
            icons,
            roles: None,
        };
        theme.check().map_err(|message| invalid(asset_source, message))?;
        Ok(theme)
    }
    /// Loads the theme's font files and system fonts into a font system. The error is an asset error, or the message
    /// of an error in `config.yaml`.
    fn load_fonts<S: AssetSource>(
        config: &ThemeConfig,
        asset_source: &mut S,
        system_fonts: Option<&SystemFonts>,
    ) -> Result<FontSystem, Result<AssetError, String>> {
        if config.font_files.is_empty() && config.system_fonts.is_empty() {
            return Err(Err(
                "the theme has no fonts: it needs font_files, system_fonts or both".to_string()
            ));
        }
        if config.code_font_files.is_empty() && config.code_system_fonts.is_empty() {
            return Err(Err(
                "the theme has no fonts for code: it needs code_font_files, code_system_fonts or both".to_string(),
            ));
        }
        let mut loader = FontLoader::new(system_fonts);
        for (font_use, files) in [
            (FontUse::Text, &config.font_files),
            (FontUse::Code, &config.code_font_files),
        ] {
            loader
                .load_assets(font_use, asset_source, files.iter().map(String::as_str))
                .map_err(Ok)?;
        }
        let text_fonts = config.system_fonts.iter().map(|name| (FontUse::Text, name));
        let code_fonts = config.code_system_fonts.iter().map(|name| (FontUse::Code, name));
        for (font_use, name) in text_fonts.chain(code_fonts) {
            if system_fonts.is_none() {
                let reason = if cfg!(feature = "system") {
                    "the theme wasn't loaded with system fonts"
                } else {
                    "frit-theme was built without its `system` feature"
                };
                return Err(Err(format!(
                    "the theme names the system font {name}, but system fonts aren't available: {reason}"
                )));
            }
            if !loader.add_system_family(font_use, name) {
                return Err(Err(format!("the system font {name} isn't installed")));
            }
        }
        Ok(loader.finish())
    }
    fn check(&self) -> Result<(), String> {
        if !(self.texture_scale > 0.0 && self.texture_scale.is_finite()) {
            return Err(format!(
                "texture_scale: {} is not a positive number",
                self.texture_scale
            ));
        }
        for role in ColorRole::BUILT_IN {
            if self.color(*role).is_none() {
                return Err(format!("the color {} is missing", role.name()));
            }
        }
        for role in VisualRole::BUILT_IN {
            if self.visual(*role).is_none() {
                return Err(format!("the visual {} is missing", role.name()));
            }
        }
        for role in FontRole::BUILT_IN {
            let font = self
                .font(*role)
                .ok_or_else(|| format!("the font {} is missing", role.name()))?;
            if !(font.size > 0.0 && font.line_height > 0.0 && (1..=1000).contains(&font.weight)) {
                return Err(format!(
                    "font {}: {font:?} needs a positive size and line height, and a weight from 1 to 1000",
                    role.name()
                ));
            }
        }
        for role in MetricRole::BUILT_IN {
            let metric = self
                .metric_sides(*role)
                .ok_or_else(|| format!("the metric {} is missing", role.name()))?;
            if metric.sides.iter().any(|side| !side.is_finite() || *side < 0.0) {
                return Err(format!("metric {}: {:?} isn't a size", role.name(), metric.sides));
            }
            if !MetricRole::BUILT_IN_SIDES.contains(role) && metric.value().is_none() {
                return Err(format!("metric {}: must be one number", role.name()));
            }
        }
        let grid = self.metric(MetricRole::GRID).unwrap_or_default();
        if !(grid >= 1.0 && grid.fract() == 0.0) {
            return Err(format!("metric grid: {grid} isn't a whole number of pixels"));
        }
        for role in SurfaceRole::BUILT_IN {
            if self.surface(*role).is_none() {
                return Err(format!("the surface {} is missing", role.name()));
            }
        }
        for role in IconRole::BUILT_IN {
            if self.icon(*role).is_none() {
                return Err(format!("the icon {} is missing", role.name()));
            }
        }
        for (name, visual) in &self.visuals {
            for look in visual.looks.iter().flatten() {
                self.check_look(look)
                    .map_err(|message| format!("visual {name}: {message}"))?;
            }
        }
        for (name, look) in &self.surfaces {
            self.check_look(look)
                .map_err(|message| format!("surface {name}: {message}"))?;
            if let Shape::Image { insets, .. } = look.shape {
                let insets = insets.ok_or(format!("surface {name}: its image must be a nine-slice, with insets"))?;
                let whole = |side: u32| (side as f32 / self.texture_scale).fract() == 0.0;
                if ![insets.top, insets.right, insets.bottom, insets.left]
                    .into_iter()
                    .all(whole)
                {
                    return Err(format!(
                        "surface {name}: insets {insets:?} must be whole logical pixels: multiples of texture_scale"
                    ));
                }
            }
        }
        Ok(())
    }
    fn check_look(&self, look: &Look) -> Result<(), String> {
        let Shape::Image { rect, insets, inner } = look.shape else {
            return Ok(());
        };
        let bounds = AtlasRect::from_size(self.atlas.size());
        for rect in std::iter::once(rect).chain(inner) {
            if rect.is_empty() || !bounds.contains_box(&rect) {
                return Err(format!(
                    "rect {rect:?} is empty or outside the {:?} atlas",
                    self.atlas.size()
                ));
            }
        }
        if let Some(inner) = inner
            && inner.size() != rect.size()
        {
            return Err(format!("inner {inner:?} isn't the same size as the rect {rect:?}"));
        }
        if let Some(insets) = insets
            && (insets.horizontal() > rect.width() || insets.vertical() > rect.height())
        {
            return Err(format!("insets {insets:?} are larger than the rect {rect:?}"));
        }
        Ok(())
    }

    /// Whether the theme is light or dark.
    pub fn variant(&self) -> Variant {
        self.variant
    }
    /// The fonts that labels are measured and drawn with.
    pub fn font_system(&self) -> &FontSystem {
        &self.font_system
    }
    /// The atlas image that every visual's images are in. Each image in it is a template (see [`PartColors`]).
    pub fn atlas(&self) -> &Bitmap {
        &self.atlas
    }
    /// How many atlas pixels make one logical pixel: images are drawn at their size in the atlas divided by this. An
    /// atlas made for high-resolution screens has a scale of 2, for example.
    pub fn texture_scale(&self) -> f32 {
        self.texture_scale
    }
    /// The color for `role`, falling back along its name, or `None` if neither it nor any role it falls back to is
    /// defined. Every built-in role is defined.
    ///
    /// # Panics
    ///
    /// Panics if the theme was given the app's roles ([`with_roles`](Self::with_roles)) and `role` is neither built in
    /// nor one of them, nor falls back to one.
    pub fn color(&self, role: ColorRole) -> Option<Rgba> {
        self.expect_declared("color", role.name(), ColorRole::BUILT_IN, |roles| roles.colors);
        self.find_color(role)
    }
    fn find_color(&self, role: ColorRole) -> Option<Rgba> {
        fallbacks(role.name()).find_map(|name| self.colors.get(name).copied())
    }
    /// The font for `role`, falling back along its name, or `None` if neither it nor any role it falls back to is
    /// defined. Every built-in role is defined.
    ///
    /// # Panics
    ///
    /// Panics if `role` isn't declared, as for [`color`](Self::color).
    pub fn font(&self, role: FontRole) -> Option<Font> {
        self.expect_declared("font", role.name(), FontRole::BUILT_IN, |roles| roles.fonts);
        self.find_font(role)
    }
    fn find_font(&self, role: FontRole) -> Option<Font> {
        fallbacks(role.name()).find_map(|name| self.fonts.get(name).copied())
    }
    /// The metric for `role` as one number, in logical pixels, falling back along its name, or `None` if neither it
    /// nor any role it falls back to is defined, or its sides differ. Every built-in role that isn't side offsets
    /// ([`MetricRole::BUILT_IN_SIDES`]) is one number.
    ///
    /// # Panics
    ///
    /// Panics if `role` isn't declared, as for [`color`](Self::color).
    pub fn metric(&self, role: MetricRole) -> Option<f32> {
        self.metric_sides(role)?.value()
    }
    /// The base grid unit ([`MetricRole::GRID`]) in logical pixels: a whole number, at least 1. Style lengths are in
    /// grid units, so layouts keep to the theme's grid.
    pub fn grid(&self) -> i32 {
        self.metric(MetricRole::GRID).map_or(1, |grid| grid as i32)
    }
    /// The metric for `role`, falling back along its name, or `None` if neither it nor any role it falls back to is
    /// defined. Every built-in role is defined.
    ///
    /// # Panics
    ///
    /// Panics if `role` isn't declared, as for [`color`](Self::color).
    pub fn metric_sides(&self, role: MetricRole) -> Option<Metric> {
        self.expect_declared("metric", role.name(), MetricRole::BUILT_IN, |roles| roles.metrics);
        self.find_metric(role)
    }
    fn find_metric(&self, role: MetricRole) -> Option<Metric> {
        fallbacks(role.name()).find_map(|name| self.metrics.get(name).copied())
    }
    /// The icon for `role`, falling back along its dash-separated name ([`IconRole::fallbacks`]), or `None` if neither
    /// it nor any role it falls back to is defined. Every built-in icon is defined. Icons are templates, drawn in the
    /// foreground color.
    pub fn icon(&self, role: IconRole) -> Option<&Image> {
        role.fallbacks().find_map(|name| self.icons.get(name))
    }
    /// The icon named exactly `name`, without falling back, or `None` if the theme doesn't define it. For looking an
    /// icon up in several places, each name before the shorter one it falls back to.
    pub fn icon_named(&self, name: &str) -> Option<&Image> {
        self.icons.get(name)
    }
    /// The look for `role`, falling back along its name, or `None` if neither it nor any role it falls back to is
    /// defined. Every built-in role is defined.
    ///
    /// # Panics
    ///
    /// Panics if `role` isn't declared, as for [`color`](Self::color).
    pub fn surface(&self, role: SurfaceRole) -> Option<&Look> {
        self.expect_declared("surface", role.name(), SurfaceRole::BUILT_IN, |roles| roles.surfaces);
        self.find_surface(role)
    }
    fn find_surface(&self, role: SurfaceRole) -> Option<&Look> {
        fallbacks(role.name()).find_map(|name| self.surfaces.get(name))
    }
    /// The padding of a container drawn as `role`: the metric named after the surface, `<surface>.padding`, for the
    /// first of `role`'s name and the names it falls back to that has one (`panel.sidebar.padding`, then
    /// `panel.padding`), or else [`MetricRole::PANEL_PADDING`]. A built-in surface's is `window.padding` for
    /// [`SurfaceRole::WINDOW`] and `panel.padding` for the others; an app gives its own surface a padding with a metric
    /// in its extension, such as `bar.padding: titlebar.padding`. `None` only if the theme has no `panel.padding`,
    /// which a loaded theme always has.
    pub fn surface_padding(&self, role: SurfaceRole) -> Option<Metric> {
        fallbacks(role.name())
            .find_map(|name| self.metrics.get(&format!("{name}.padding")).copied())
            .or_else(|| self.metric_sides(MetricRole::PANEL_PADDING))
    }
    /// The width of the border of `role` on each side (top, right, bottom, left), in logical pixels: its nine-slice's
    /// insets divided by [`texture_scale`](Self::texture_scale), or zero for a solid color. `None` if the role isn't
    /// defined. Containers with the surface have this border in layout.
    pub fn surface_border(&self, role: SurfaceRole) -> Option<[i32; 4]> {
        let look = self.surface(role)?;
        Some(match look.shape {
            Shape::Image {
                insets: Some(insets), ..
            } => [insets.top, insets.right, insets.bottom, insets.left]
                .map(|side| (side as f32 / self.texture_scale) as i32),
            _ => [0; 4],
        })
    }
    /// The looks for `role`, falling back along its name, or `None` if neither it nor any role it falls back to is
    /// defined. Every built-in role is defined.
    ///
    /// # Panics
    ///
    /// Panics if `role` isn't declared, as for [`color`](Self::color).
    pub fn visual(&self, role: VisualRole) -> Option<&Visual> {
        self.expect_declared("visual", role.name(), VisualRole::BUILT_IN, |roles| roles.visuals);
        self.find_visual(role)
    }
    fn find_visual(&self, role: VisualRole) -> Option<&Visual> {
        fallbacks(role.name()).find_map(|name| self.visuals.get(name))
    }
    /// How states that visuals don't define are derived.
    pub fn states(&self) -> &StateRules {
        &self.states
    }
    /// The app's roles, which the theme has been checked to define ([`with_roles`](Self::with_roles)), or `None` if
    /// it hasn't been given them.
    pub fn roles(&self) -> Option<RoleSet> {
        self.roles
    }
    /// The theme, checked to define every role in `roles`, the app's own roles. From then on, asking the theme for a
    /// role that is neither built in nor in `roles`, nor falls back to one of them, panics, whether the theme defines
    /// it or not: the app uses a role it didn't declare, which another theme may lack. Icons are the exception, since
    /// the host's icon provider may have them ([`IconRole`]).
    ///
    /// [`Themes::with_roles`] does this for every theme an app uses, and a GUI for its theme.
    ///
    /// # Errors
    ///
    /// Returns an error naming every role in `roles` the theme lacks.
    pub fn with_roles(mut self, roles: RoleSet) -> Result<Self, MissingRoles> {
        self.check_roles(&roles)?;
        self.roles = Some(roles);
        Ok(self)
    }
    /// Panics if the theme has the app's roles and `name`, a role of `kind`, is neither built in nor one of them, nor
    /// falls back to one. This goes by the name alone, so that it fails in every theme, not only in one that lacks the
    /// role.
    fn expect_declared<R: RoleName>(
        &self,
        kind: &str,
        name: &str,
        built_in: &[R],
        declared: impl Fn(&RoleSet) -> &[R],
    ) {
        let Some(roles) = &self.roles else {
            return;
        };
        let known = |name: &str| {
            built_in
                .iter()
                .chain(declared(roles))
                .any(|role| role.role_name() == name)
        };
        if !fallbacks(name).any(known) {
            panic!(
                "the {kind} role `{name}` isn't in the app's RoleSet, and doesn't fall back to a built-in role: add it \
                 to the RoleSet the themes are checked against (Themes::with_roles, Gui::set_roles)"
            );
        }
    }
    /// The look for `role` in `state`, and the tint to draw it with (see [`Visual::look`]), or `None` if the role isn't
    /// defined.
    pub fn look(&self, role: VisualRole, state: VisualState) -> Option<(Look, Tint)> {
        self.visual(role).map(|visual| visual.look(state, &self.states))
    }
}

/// Loads each icon's SVG from `asset_source`. `icons` maps names to paths; names with the same path share its image.
pub(crate) fn load_icons<S: AssetSource>(
    asset_source: &mut S,
    icons: HashMap<String, String>,
) -> Result<HashMap<String, Image>, AssetError> {
    let mut loaded: HashMap<String, Image> = HashMap::new();
    let mut result = HashMap::new();
    for (name, path) in icons {
        let icon = match loaded.get(&path) {
            Some(icon) => icon.clone(),
            None => {
                let icon = Image::from(frit_asset::load_svg(asset_source, &path)?);
                loaded.insert(path, icon.clone());
                icon
            }
        };
        result.insert(name, icon);
    }
    Ok(result)
}

/// Whether a theme is light (dark text on a light background) or dark.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    /// Dark text on a light background.
    Light,
    /// Light text on a dark background.
    Dark,
}

/// The roles an app uses, beyond the built-in ones, which a theme (with its extensions) must define.
///
/// Declare it as a constant, and check themes against it with [`Themes::with_roles`] before the app starts, so that a
/// role can never be missing while the UI runs. A role that falls back to a built-in one, such as `button.publish`,
/// needs no declaring; any other role must be in the set, or the theme panics when the role is used
/// ([`Theme::with_roles`]):
///
/// ```
/// use frit_theme::{ColorRole, RoleSet, VisualRole};
///
/// const STATUS_ERROR: ColorRole = ColorRole::new("status.error");
/// const BUTTON_PUBLISH: VisualRole = VisualRole::new("button.publish");
/// const ROLES: RoleSet = RoleSet {
///     colors: &[STATUS_ERROR],
///     visuals: &[BUTTON_PUBLISH],
///     ..RoleSet::EMPTY
/// };
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoleSet {
    /// The color roles.
    pub colors: &'static [ColorRole],
    /// The font roles.
    pub fonts: &'static [FontRole],
    /// The metric roles.
    pub metrics: &'static [MetricRole],
    /// The surface roles.
    pub surfaces: &'static [SurfaceRole],
    /// The visual roles.
    pub visuals: &'static [VisualRole],
    /// The icon roles.
    pub icons: &'static [IconRole],
}

impl RoleSet {
    /// No roles beyond the built-in ones.
    pub const EMPTY: RoleSet = RoleSet {
        colors: &[],
        fonts: &[],
        metrics: &[],
        surfaces: &[],
        visuals: &[],
        icons: &[],
    };
}

/// The error from checking a theme against a [`RoleSet`]: the roles it doesn't define, even after falling back along
/// their names.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MissingRoles {
    /// The theme's variant.
    pub variant: Variant,
    /// Each missing role, as its kind and name, such as `color status.error`.
    pub roles: Vec<String>,
}

impl fmt::Display for MissingRoles {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the {:?} theme is missing these roles: {}",
            self.variant,
            self.roles.join(", ")
        )
    }
}
impl std::error::Error for MissingRoles {}

impl Theme {
    /// Checks that the theme defines every role in `roles`, or a role each falls back to.
    ///
    /// # Errors
    ///
    /// Returns an error naming every role that is missing.
    pub fn check_roles(&self, roles: &RoleSet) -> Result<(), MissingRoles> {
        let mut missing = Vec::new();
        let mut check = |kind: &str, name: &str, found: bool| {
            if !found {
                missing.push(format!("{kind} {name}"));
            }
        };
        for role in roles.colors {
            check("color", role.name(), self.find_color(*role).is_some());
        }
        for role in roles.fonts {
            check("font", role.name(), self.find_font(*role).is_some());
        }
        for role in roles.metrics {
            check("metric", role.name(), self.find_metric(*role).is_some());
        }
        for role in roles.surfaces {
            check("surface", role.name(), self.find_surface(*role).is_some());
        }
        for role in roles.visuals {
            check("visual", role.name(), self.find_visual(*role).is_some());
        }
        for role in roles.icons {
            check("icon", role.name(), self.icon(*role).is_some());
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(MissingRoles {
                variant: self.variant,
                roles: missing,
            })
        }
    }
}

/// The theme an app is drawn with: one theme, or a light and a dark one, to follow the system's preference, and the
/// app's [`RoleSet`] that they have been checked against.
///
/// `frit_winit::run_app` takes this, and switches between a pair's themes when the system's preference changes. A
/// single theme is used whatever the preference.
#[derive(Clone)]
pub struct Themes {
    light: Rc<Theme>,
    /// The dark theme of a pair, or `None` for one theme.
    dark: Option<Rc<Theme>>,
    roles: RoleSet,
}

/// The error from [`Themes::pair`]: a theme of the wrong variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct VariantMismatch {
    /// The variant the theme should have had.
    pub expected: Variant,
    /// The variant it had.
    pub found: Variant,
}

impl fmt::Display for VariantMismatch {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "expected a {:?} theme, found a {:?} one", self.expected, self.found)
    }
}
impl std::error::Error for VariantMismatch {}

impl Themes {
    /// A light and a dark theme.
    ///
    /// # Errors
    ///
    /// Returns an error if `light` isn't [`Variant::Light`] or `dark` isn't [`Variant::Dark`].
    pub fn pair(light: Theme, dark: Theme) -> Result<Self, VariantMismatch> {
        for (theme, expected) in [(&light, Variant::Light), (&dark, Variant::Dark)] {
            if theme.variant() != expected {
                return Err(VariantMismatch {
                    expected,
                    found: theme.variant(),
                });
            }
        }
        Ok(Themes {
            light: declaring(Rc::new(light)),
            dark: Some(declaring(Rc::new(dark))),
            roles: RoleSet::EMPTY,
        })
    }
    /// The built-in light and dark themes ([`Theme::light`], [`Theme::dark`]).
    pub fn built_in() -> Self {
        Self::built_in_with(None)
    }
    /// The built-in light and dark themes, with fonts from `system_fonts` for characters their own fonts lack
    /// ([`Theme::light_with`], [`Theme::dark_with`]). With `None`, the same as [`built_in`](Self::built_in).
    pub fn built_in_with(system_fonts: Option<&SystemFonts>) -> Self {
        Themes {
            light: declaring(Rc::new(Theme::light_with(system_fonts))),
            dark: Some(declaring(Rc::new(Theme::dark_with(system_fonts)))),
            roles: RoleSet::EMPTY,
        }
    }
    /// The theme to use when the system prefers `variant`: the pair's theme of that variant, or the one theme.
    pub fn get(&self, variant: Variant) -> &Rc<Theme> {
        match (&self.dark, variant) {
            (Some(dark), Variant::Dark) => dark,
            _ => &self.light,
        }
    }
    /// Only the theme for `variant` ([`get`](Self::get)), as one theme that no preference changes, with the same roles.
    pub fn only(&self, variant: Variant) -> Self {
        Themes {
            light: self.get(variant).clone(),
            dark: None,
            roles: self.roles,
        }
    }
    /// Every theme: the one theme, or both of a pair.
    pub fn iter(&self) -> impl Iterator<Item = &Rc<Theme>> {
        std::iter::once(&self.light).chain(&self.dark)
    }
    /// The themes with `extension` added to each (see [`Theme::extend`]).
    ///
    /// # Errors
    ///
    /// Returns the first theme's error, if a reference names no role or references form a cycle.
    pub fn extend(&self, extension: &Extension) -> Result<Self, ExtensionError> {
        Ok(Themes {
            light: Rc::new(self.light.extend(extension)?),
            dark: match &self.dark {
                Some(dark) => Some(Rc::new(dark.extend(extension)?)),
                None => None,
            },
            roles: self.roles,
        })
    }
    /// The themes, checked to define every role in `roles`, which they keep, so that the GUI they are used for checks
    /// any other theme against them too. Each theme is given them ([`Theme::with_roles`]), so that using a role that
    /// isn't declared panics.
    ///
    /// # Errors
    ///
    /// Returns an error naming every missing role, for the first theme that lacks any.
    pub fn with_roles(mut self, roles: RoleSet) -> Result<Self, MissingRoles> {
        let with = |theme: Rc<Theme>| Ok::<_, MissingRoles>(Rc::new(Rc::unwrap_or_clone(theme).with_roles(roles)?));
        self.light = with(self.light)?;
        self.dark = self.dark.map(with).transpose()?;
        self.roles = roles;
        Ok(self)
    }
    /// The app's roles, which the themes define ([`with_roles`](Self::with_roles)). Empty unless it was set.
    pub fn roles(&self) -> RoleSet {
        self.roles
    }
}
impl From<Theme> for Themes {
    fn from(theme: Theme) -> Self {
        Themes::from(Rc::new(theme))
    }
}
impl From<Rc<Theme>> for Themes {
    fn from(theme: Rc<Theme>) -> Self {
        let theme = declaring(theme);
        Themes {
            roles: theme.roles().unwrap_or(RoleSet::EMPTY),
            light: theme,
            dark: None,
        }
    }
}

/// `theme`, given no roles of the app's own if it has none yet, so that it panics on a role that isn't built in.
fn declaring(theme: Rc<Theme>) -> Rc<Theme> {
    if theme.roles.is_some() {
        return theme;
    }
    let mut theme = Rc::unwrap_or_clone(theme);
    theme.roles = Some(RoleSet::EMPTY);
    Rc::new(theme)
}

#[cfg(test)]
mod tests {
    use frit_asset::DirectorySource;

    use super::*;

    #[test]
    fn command_roles_are_button_visuals() {
        const PUBLISH: CommandRole = CommandRole::new("button.publish");
        assert_eq!(PUBLISH.visual(), VisualRole::new("button.publish"));
        assert!(!PUBLISH.is_destructive() && !CommandRole::CREATE.is_destructive());
        assert!(CommandRole::DELETE.is_destructive());
        assert!(CommandRole::new("button.delete.forever").is_destructive());
        assert!(!CommandRole::new("button.deleted").is_destructive());
        // Named like a reserved role, but not after it.
        CommandRole::new("button.tabular");
        for name in [
            "track",
            "button",
            "button.",
            "buttons.publish",
            "button.default",
            "button.tab.small",
        ] {
            assert!(
                std::panic::catch_unwind(|| CommandRole::new(name)).is_err(),
                "{name} isn't a button role"
            );
        }
    }

    #[test]
    fn built_in_themes() {
        for theme in [Theme::light(), Theme::dark()] {
            assert!(theme.atlas().width() > 0);
            let count = |family: &parley::FontFamily| match family {
                parley::FontFamily::List(families) => families.len(),
                _ => 0,
            };
            assert_eq!(count(theme.font_system().family()), 1);
            // Code falls back to the text font.
            assert_eq!(count(theme.font_system().code_family()), 2);
            assert!(theme.font(FontRole::CODE).unwrap().code);
            assert!(!theme.font(FontRole::BODY).unwrap().code);
        }
        assert_ne!(
            Theme::light().color(ColorRole::BACKGROUND),
            Theme::dark().color(ColorRole::BACKGROUND)
        );
    }

    #[test]
    fn metrics_are_numbers_or_sides() {
        let theme = Theme::light();
        assert!(theme.metric(MetricRole::CONTROL_HEIGHT).unwrap() > 0.0);
        // Side offsets have no single value unless their sides are equal.
        let padding = theme.metric_sides(MetricRole::FIELD_PADDING).unwrap();
        assert_eq!(theme.metric(MetricRole::FIELD_PADDING), padding.value());
        assert_eq!(
            Metric {
                sides: [1.0, 2.0, 1.0, 2.0]
            }
            .value(),
            None
        );
        assert_eq!(Metric { sides: [3.0; 4] }.value(), Some(3.0));
        assert_eq!(
            theme.metric(MetricRole::new("control.height.large")),
            theme.metric(MetricRole::CONTROL_HEIGHT)
        );
        assert_eq!(theme.font(FontRole::new("font.body.quote")), theme.font(FontRole::BODY));
    }

    #[test]
    fn surface_borders_are_logical() {
        let theme = Theme::light();
        assert_eq!(theme.surface_border(SurfaceRole::PANEL), Some([1, 1, 1, 1]));
        assert_eq!(theme.surface_border(SurfaceRole::FIELD), Some([2, 1, 2, 1]));
        assert_eq!(theme.surface_border(SurfaceRole::new("unknown")), None);
    }

    #[test]
    fn roles_fall_back_along_their_name() {
        let theme = Theme::light();
        assert_eq!(
            theme.color(ColorRole::new("accent.special")),
            theme.color(ColorRole::ACCENT)
        );
        assert_eq!(theme.color(ColorRole::new("unknown")), None);
        assert_eq!(
            theme.visual(VisualRole::new("button.publish.big")),
            theme.visual(VisualRole::BUTTON)
        );
        assert_eq!(fallbacks("a.b.c").collect::<Vec<_>>(), ["a.b.c", "a.b", "a"]);
    }

    #[test]
    fn icons_fall_back_along_dashes() {
        let theme = Theme::light();
        assert!(theme.icon(IconRole::EDIT_CLEAR).is_some());
        assert_eq!(
            theme.icon(IconRole::new("edit-clear-all")),
            theme.icon(IconRole::EDIT_CLEAR)
        );
        assert_eq!(theme.icon(IconRole::new("no-such-icon")), None);
        assert_eq!(
            IconRole::new("edit-clear-all").fallbacks().collect::<Vec<_>>(),
            ["edit-clear-all", "edit-clear", "edit"]
        );
        assert_eq!(theme.icon_named("edit-clear-all"), None);
        assert_eq!(theme.icon_named("edit-clear"), theme.icon(IconRole::EDIT_CLEAR));
    }

    #[test]
    fn missing_states_are_derived() {
        let look = |shape_x: u32| {
            LookConfig {
                rect: Some(AtlasRect::new(
                    euclid::point2(shape_x, 0),
                    euclid::point2(shape_x + 1, 1),
                )),
                insets: None,
                inner: None,
                colors: None,
                color: None,
                foreground: None,
            }
            .into_look()
            .unwrap()
        };
        let rules = StateRules {
            hover: Tint {
                multiply: 2.0,
                ..Tint::NONE
            },
            press: Tint::NONE,
            disabled: Tint {
                opacity: 0.5,
                ..Tint::NONE
            },
        };
        let mut looks = [None; 8];
        looks[0] = Some(look(0));
        looks[2] = Some(look(1));
        looks[4] = Some(look(2));
        let visual = Visual { looks };
        let state = VisualState::new;
        // Defined looks are drawn as they are.
        assert_eq!(
            visual.look(state(Interaction::Press, false), &rules),
            (look(1), Tint::NONE)
        );
        // Missing interactions are tinted from normal, or from toggled when toggled.
        assert_eq!(
            visual.look(state(Interaction::Hover, false), &rules),
            (look(0), rules.hover)
        );
        assert_eq!(
            visual.look(state(Interaction::Hover, true), &rules),
            (look(2), rules.hover)
        );
        assert_eq!(
            visual.look(state(Interaction::Disabled, true), &rules),
            (look(2), rules.disabled)
        );
    }

    #[test]
    fn looks_are_an_image_or_a_color() {
        let config = |rect: bool, color: bool| LookConfig {
            rect: rect.then(|| AtlasRect::new(euclid::point2(0, 0), euclid::point2(1, 1))),
            insets: None,
            inner: None,
            colors: None,
            color: color.then_some(Rgba::WHITE),
            foreground: None,
        };
        assert!(config(true, false).into_look().is_ok());
        assert_eq!(config(false, true).into_look().unwrap().shape, Shape::Fill);
        assert!(config(true, true).into_look().is_err());
        assert!(config(false, false).into_look().is_err());
        // An inner image is only for a nine-slice.
        let inner = LookConfig {
            inner: Some(AtlasRect::new(euclid::point2(1, 0), euclid::point2(2, 1))),
            ..config(true, false)
        };
        assert!(inner.into_look().is_err());
    }

    #[test]
    fn side_offsets_forms() {
        #[derive(Deserialize)]
        struct Insets {
            #[serde(deserialize_with = "side_offsets")]
            insets: AtlasInsets,
        }
        let parse = |yaml: &'static str| {
            let mut source = MemorySource::new("test").with("a.yaml", yaml.as_bytes());
            frit_asset::load_yaml::<_, Insets>(&mut source, "a.yaml").map(|i| i.insets)
        };
        assert_eq!(parse("insets: 7").unwrap(), AtlasInsets::new_all_same(7));
        assert_eq!(parse("insets: [1, 2]").unwrap(), AtlasInsets::new(1, 2, 1, 2));
        assert_eq!(parse("insets: [1, 2, 3, 4]").unwrap(), AtlasInsets::new(1, 2, 3, 4));
        assert_eq!(
            parse("insets: { top: 5, left: 3 }").unwrap(),
            AtlasInsets::new(5, 0, 0, 3)
        );
        for bad in ["insets: [1, 2, 3]", "insets: { up: 1 }", "insets: abc"] {
            let error = parse(bad).unwrap_err().to_string();
            assert!(error.contains("a list of 2 or 4 numbers"), "{bad}: {error}");
        }
    }

    /// The APCA lightness contrast (Lc, APCA-W3 0.0.98G) of `text` on `background`, two opaque colors (linear
    /// `Rgba`): from about 106 for black on white to about -108 for white on black, negative for light on dark. Below
    /// about 7.5 either way, it is 0.
    fn lightness_contrast(text: Rgba, background: Rgba) -> f32 {
        // APCA's luminance: gamma-encoded channels through a plain 2.4 power curve, rather than the sRGB curve.
        let luminance = |c: Rgba| {
            let c = frit_color::Rgba8Gamma::from(c);
            let channel = |v: u8| (v as f32 / 255.0).powf(2.4);
            let y = 0.2126729 * channel(c.r) + 0.7151522 * channel(c.g) + 0.072175 * channel(c.b);
            // Soft clamp near black.
            if y > 0.022 { y } else { y + (0.022 - y).powf(1.414) }
        };
        let (text, background) = (luminance(text), luminance(background));
        if (background - text).abs() < 0.0005 {
            return 0.0;
        }
        let lc = if background > text {
            let sapc = (background.powf(0.56) - text.powf(0.57)) * 1.14;
            if sapc < 0.1 { 0.0 } else { sapc - 0.027 }
        } else {
            let sapc = (background.powf(0.65) - text.powf(0.62)) * 1.14;
            if sapc > -0.1 { 0.0 } else { sapc + 0.027 }
        };
        lc * 100.0
    }

    #[test]
    fn lightness_contrast_matches_apca() {
        let gray = |v| Rgba::from(frit_color::Rgba8Gamma::new_opaque(v, v, v));
        // APCA's own examples: #888 on white, and white on #888.
        assert!((lightness_contrast(gray(0x88), gray(0xff)) - 63.06).abs() < 0.1);
        assert!((lightness_contrast(gray(0xff), gray(0x88)) + 68.54).abs() < 0.1);
        assert_eq!(lightness_contrast(gray(0xf0), gray(0xf9)), 0.0);
    }

    /// The built-in themes meet APCA's contrast levels (DESIGN.md, Color and contrast): Lc 90 for text on the
    /// background and Lc 75 on everything else it is drawn on, Lc 60 for dim text and links on the background, Lc 45
    /// for the focus indicator on what it surrounds, and Lc 15 for a field's frame on the background.
    #[test]
    fn built_in_themes_meet_contrast_levels() {
        for (name, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            let color = |role| theme.color(role).unwrap();
            let background = color(ColorRole::BACKGROUND);
            let colors_of = |look: &Look| look.colors.unwrap();
            let check = |what: &str, text: Rgba, on: Rgba, level: f32| {
                let lc = lightness_contrast(text, on).abs();
                assert!(lc >= level, "{name}: {what} is Lc {lc:.1}, below {level}");
            };
            let text = |on: Rgba, what: &str| check(&format!("text on {what}"), color(ColorRole::FOREGROUND), on, 75.0);
            let focus = colors_of(&theme.look(VisualRole::FOCUS, VisualState::default()).unwrap().0).fill;
            check("text", color(ColorRole::FOREGROUND), background, 90.0);
            text(color(ColorRole::SELECTION), "the selection");
            check("dim text", color(ColorRole::FOREGROUND_DIM), background, 60.0);
            let code = color(ColorRole::CODE_BACKGROUND);
            text(code, "code's background");
            for (on, what) in [(background, "the background"), (code, "code's background")] {
                check(&format!("a link on {what}"), color(ColorRole::LINK), on, 60.0);
            }
            for on in [background, color(ColorRole::SELECTION)] {
                check("the focus", focus, on, 45.0);
            }
            for role in [
                VisualRole::BUTTON,
                VisualRole::BUTTON_DELETE,
                VisualRole::BUTTON_WARNING,
                VisualRole::BUTTON_CREATE,
                VisualRole::BUTTON_SEND,
                VisualRole::BUTTON_DEFAULT,
                VisualRole::BUTTON_TAB,
                VisualRole::LIST_ROW,
                VisualRole::BUTTON_FLAT_STEPPER,
            ] {
                for interaction in [Interaction::Normal, Interaction::Hover, Interaction::Press] {
                    let state = VisualState {
                        interaction,
                        ..VisualState::default()
                    };
                    let look = theme.look(role, state).unwrap().0;
                    let fill = colors_of(&look).fill;
                    if fill.a == 0.0 {
                        continue;
                    }
                    let what = format!("{} ({interaction:?})", role.name());
                    let foreground = look.foreground.unwrap_or(color(ColorRole::FOREGROUND));
                    check(&format!("text on {what}"), foreground, fill, 75.0);
                    check(&format!("the focus on {what}"), focus, fill, 45.0);
                }
            }
            let field = colors_of(theme.surface(SurfaceRole::FIELD).unwrap());
            text(field.fill, "a field");
            check("the focus on a field", focus, field.fill, 45.0);
            check("a field's frame", field.border, background, 15.0);
        }
    }

    #[test]
    fn themes_come_in_pairs() {
        assert_eq!(Theme::light().variant(), Variant::Light);
        assert_eq!(Theme::dark().variant(), Variant::Dark);
        let themes = Themes::built_in();
        assert_eq!(themes.get(Variant::Dark).variant(), Variant::Dark);
        let error = Themes::pair(Theme::dark(), Theme::light()).err().unwrap();
        assert_eq!(
            error,
            VariantMismatch {
                expected: Variant::Light,
                found: Variant::Dark
            }
        );
        // One theme is used whatever the preference.
        let one = Themes::from(Theme::light());
        assert_eq!(one.get(Variant::Dark).variant(), Variant::Light);
    }

    fn extension(yaml: &'static str) -> Extension {
        let mut source = MemorySource::new("test").with("extension.yaml", yaml.as_bytes());
        Extension::load(&mut source, "extension.yaml").unwrap()
    }

    #[test]
    fn extensions_add_roles() {
        let extension = extension(
            r##"
colors:
  status.error: { light: "#b42318", dark: "#f97066" }
  status.ok: accent
  status.ok.quiet: status.ok
metrics:
  sidebar.width: 240
  sidebar.gap: grid
fonts:
  font.quote: { size: 13, line_height: 20 }
visuals:
  button.publish: button.send
surfaces:
  sidebar: { light: panel, dark: field }
"##,
        );
        let hex = |hex: &str| Rgba::from(hex.parse::<frit_color::Rgba8Gamma>().unwrap());
        for base in [Theme::light(), Theme::dark()] {
            let theme = base.extend(&extension).unwrap();
            let expected = match theme.variant() {
                Variant::Light => hex("#b42318"),
                Variant::Dark => hex("#f97066"),
            };
            assert_eq!(theme.color(ColorRole::new("status.error")), Some(expected));
            // References follow the base theme, and can name the extension's own roles.
            assert_eq!(theme.color(ColorRole::new("status.ok")), theme.color(ColorRole::ACCENT));
            assert_eq!(
                theme.color(ColorRole::new("status.ok.quiet")),
                theme.color(ColorRole::ACCENT)
            );
            assert_eq!(theme.metric(MetricRole::new("sidebar.width")), Some(240.0));
            assert_eq!(
                theme.metric(MetricRole::new("sidebar.gap")),
                theme.metric(MetricRole::GRID)
            );
            assert_eq!(theme.font(FontRole::new("font.quote")).unwrap().size, 13.0);
            assert_eq!(
                theme.visual(VisualRole::new("button.publish")),
                theme.visual(VisualRole::BUTTON_SEND)
            );
            let sidebar = match theme.variant() {
                Variant::Light => SurfaceRole::PANEL,
                Variant::Dark => SurfaceRole::FIELD,
            };
            assert_eq!(theme.surface(SurfaceRole::new("sidebar")), theme.surface(sidebar));
            // The base theme is unchanged.
            assert_eq!(base.color(ColorRole::new("status.error")), None);
        }
    }

    #[test]
    fn a_surface_is_padded_by_the_metric_named_after_it() {
        let extension =
            extension("surfaces: { bar: titlebar, bar.thin: bar }\nmetrics: { bar.padding: titlebar.padding }");
        let theme = Theme::light().extend(&extension).unwrap();
        let padding = |role: &'static str| theme.surface_padding(SurfaceRole::new(role));
        assert_eq!(padding("window"), theme.metric_sides(MetricRole::WINDOW_PADDING));
        assert_eq!(padding("panel"), theme.metric_sides(MetricRole::PANEL_PADDING));
        // An app's surface, and one that falls back to it.
        assert_eq!(padding("bar"), theme.metric_sides(MetricRole::TITLEBAR_PADDING));
        assert_eq!(padding("bar.thin"), theme.metric_sides(MetricRole::TITLEBAR_PADDING));
        // A surface without a padding of its own, or that of a surface it falls back to, is padded like a panel.
        assert_eq!(padding("popup.tooltip"), theme.metric_sides(MetricRole::PANEL_PADDING));
    }

    #[test]
    fn extensions_add_icons() {
        let svg =
            br#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="8" height="8"/></svg>"#;
        let yaml = b"icons:\n  myapp-frobnicate: icons/frobnicate.svg\n  edit-delete: icons/frobnicate.svg\n";
        let mut source = MemorySource::new("test")
            .with("extension.yaml", &yaml[..])
            .with("icons/frobnicate.svg", &svg[..]);
        let extension = Extension::load(&mut source, "extension.yaml").unwrap();
        let base = Theme::light();
        let theme = base.extend(&extension).unwrap();
        let own = theme.icon(IconRole::new("myapp-frobnicate")).unwrap();
        // An icon the theme has is replaced, and others are kept.
        assert_eq!(theme.icon(IconRole::EDIT_DELETE), Some(own));
        assert_eq!(theme.icon(IconRole::LIST_ADD), base.icon(IconRole::LIST_ADD));
        assert!(base.icon(IconRole::new("myapp-frobnicate")).is_none());
        const ROLES: RoleSet = RoleSet {
            icons: &[IconRole::new("myapp-frobnicate")],
            ..RoleSet::EMPTY
        };
        assert!(theme.check_roles(&ROLES).is_ok());

        // From memory, icons are added in code.
        assert!(Extension::from_bytes("test", yaml).is_err());
        let icon = Image::from_svg(svg).unwrap();
        let extension = Extension::default().with_icon("myapp-frobnicate", icon.clone());
        let theme = Theme::light().extend(&extension).unwrap();
        assert_eq!(theme.icon(IconRole::new("myapp-frobnicate-more")), Some(&icon));

        // An icon that isn't an SVG fails the load, naming the file.
        let mut source = MemorySource::new("test")
            .with("extension.yaml", &yaml[..])
            .with("icons/frobnicate.svg", &b"not an svg"[..]);
        let error = Extension::load(&mut source, "extension.yaml").unwrap_err().to_string();
        assert!(error.contains("icons/frobnicate.svg"), "{error}");
    }

    #[test]
    fn extension_errors_name_the_role() {
        let unknown = Theme::light().extend(&extension("colors: { status.error: nothing }"));
        let error = unknown.err().unwrap().to_string();
        assert!(
            error.contains("no color named nothing") && error.contains("status.error"),
            "{error}"
        );
        let cycle = Theme::light().extend(&extension("colors: { a: b, b: a }"));
        assert!(cycle.err().unwrap().to_string().contains("cycle"));
    }

    #[test]
    fn a_theme_with_the_apps_roles_refuses_roles_it_didnt_declare() {
        const STATUS: ColorRole = ColorRole::new("status.error");
        let theme = Theme::light()
            .extend(&extension("colors: { status.error: accent }"))
            .unwrap();
        // Until it has the app's roles, a theme answers for any role.
        assert!(theme.color(STATUS).is_some());
        let declared = theme
            .clone()
            .with_roles(RoleSet {
                colors: &[STATUS],
                ..RoleSet::EMPTY
            })
            .unwrap();
        assert!(declared.color(STATUS).is_some());
        // A role that falls back to a built-in one needs no declaring, nor does one that falls back to a declared one.
        assert!(declared.visual(VisualRole::new("button.publish")).is_some());
        assert!(declared.color(ColorRole::new("status.error.strong")).is_some());
        // Undeclared, the role panics even in a theme that defines it, so that it fails in every theme.
        let undeclared = theme.with_roles(RoleSet::EMPTY).unwrap();
        let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| undeclared.color(STATUS))).unwrap_err();
        let message = error.downcast_ref::<String>().unwrap();
        assert!(message.contains("color role `status.error`"), "{message}");
        // Themes give their themes the app's roles, or none.
        assert_eq!(Themes::built_in().get(Variant::Dark).roles(), Some(RoleSet::EMPTY));
    }

    #[test]
    fn role_sets_name_missing_roles() {
        const ROLES: RoleSet = RoleSet {
            colors: &[ColorRole::new("status.error"), ColorRole::new("accent.strong")],
            visuals: &[VisualRole::new("button.publish")],
            surfaces: &[SurfaceRole::new("sidebar")],
            ..RoleSet::EMPTY
        };
        // `accent.strong` and `button.publish` fall back to built-in roles.
        let error = Themes::built_in().with_roles(ROLES).err().unwrap();
        assert_eq!(error.roles, ["color status.error", "surface sidebar"]);
        let extension = extension("colors: { status.error: \"#ff0000\" }\nsurfaces: { sidebar: panel }");
        let themes = Themes::built_in()
            .extend(&extension)
            .unwrap()
            .with_roles(ROLES)
            .unwrap();
        assert_eq!(themes.roles(), ROLES);
        assert!(themes.iter().all(|theme| theme.check_roles(&ROLES).is_ok()));
    }

    /// The built-in light theme's files, with `extra` added to its `config.yaml`.
    fn light_source(extra: &str) -> MemorySource {
        let config = format!("{}\n{extra}\n", include_str!("../themes/light/config.yaml"));
        let mut source = MemorySource::new("test theme")
            .with("config.yaml", config.leak().as_bytes())
            .with("atlas.png", BUILT_IN_ATLAS);
        for (path, data) in BUILT_IN_FONTS.into_iter().chain(BUILT_IN_ICONS) {
            source = source.with(path, data);
        }
        source
    }

    #[test]
    fn system_fonts_must_be_enabled() {
        let error = Theme::load(&mut light_source("system_fonts: [Example Sans]"))
            .err()
            .unwrap();
        assert!(error.to_string().contains("system font Example Sans"), "{error}");
    }

    #[test]
    fn grid_is_a_whole_number() {
        assert_eq!(Theme::light().grid(), 4);
        for grid in ["2.5", "0"] {
            let config = include_str!("../themes/light/config.yaml").replace("grid: 4", &format!("grid: {grid}"));
            let mut source = MemorySource::new("test theme")
                .with("config.yaml", config.leak().as_bytes())
                .with("atlas.png", BUILT_IN_ATLAS);
            for (path, data) in BUILT_IN_FONTS.into_iter().chain(BUILT_IN_ICONS) {
                source = source.with(path, data);
            }
            let error = Theme::load(&mut source).err().unwrap();
            assert!(error.to_string().contains("metric grid"), "{error}");
        }
    }

    #[test]
    fn a_theme_needs_fonts() {
        let config = include_str!("../themes/light/config.yaml");
        for (line, message) in [
            ("\nfont_files: [Inter-Regular.ttf, Inter-SemiBold.ttf]", "no fonts:"),
            ("\ncode_font_files: [JetBrainsMonoNL-Regular.ttf]", "no fonts for code"),
        ] {
            assert!(config.contains(line));
            let mut source = MemorySource::new("test theme")
                .with("config.yaml", config.replace(line, "").leak().as_bytes())
                .with("atlas.png", BUILT_IN_ATLAS);
            let error = Theme::load(&mut source).err().unwrap();
            assert!(error.to_string().contains(message), "{error}");
        }
    }

    #[test]
    fn a_file_that_is_not_a_font_is_named() {
        let inter = BUILT_IN_FONTS[0].1;
        for (data, message) in [
            (
                &b"<!DOCTYPE html><title>Not found</title>"[..],
                "isn't a TTF or OTF font",
            ),
            (b"", "isn't a TTF or OTF font"),
            (b"wOF2\0\x01\0\0", "web font"),
            // Its names and characters come first, so only its last glyphs are missing.
            (&inter[..inter.len() - 1000], "cut off"),
            (&inter[..1000], "cut off"),
        ] {
            // Among good files too.
            let mut source = MemorySource::new("test fonts")
                .with("good.ttf", inter)
                .with("bad.ttf", data);
            for paths in [&["bad.ttf"][..], &["good.ttf", "bad.ttf"]] {
                let error = FontSystem::with_font_assets(&mut source, paths.iter().copied()).err();
                let error = error.unwrap().to_string();
                assert!(error.contains("bad.ttf") && error.contains(message), "{error}");
            }
        }
        // A theme's, with the same error.
        let mut source = light_source("").with(BUILT_IN_FONTS[0].0, b"text".as_slice());
        let error = Theme::load(&mut source).err().unwrap().to_string();
        assert!(
            error.contains(BUILT_IN_FONTS[0].0) && error.contains("isn't a TTF"),
            "{error}"
        );
        // The same file twice is no error.
        let mut source = MemorySource::new("test fonts").with("good.ttf", inter);
        assert!(FontSystem::with_font_assets(&mut source, ["good.ttf", "good.ttf"]).is_ok());
    }

    #[cfg(feature = "system")]
    #[test]
    fn missing_system_font_names_the_font() {
        let system_fonts = SystemFonts::new();
        let mut source = light_source("system_fonts: [No Such Font Family]");
        let error = Theme::load_with(&mut source, Some(&system_fonts)).err().unwrap();
        assert!(error.to_string().contains("No Such Font Family"), "{error}");
        // Without system families, the theme loads with system fonts for fallback.
        Theme::light_with(Some(&system_fonts));
    }

    #[test]
    fn missing_theme_names_the_file() {
        let mut source = DirectorySource::new("no_such_theme".into());
        let error = Theme::load(&mut source).err().unwrap();
        assert!(error.to_string().contains("config.yaml"), "{error}");
    }
}
