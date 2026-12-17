//! Theme extensions: an app's own roles, added on top of a base theme.

use std::{
    collections::HashMap,
    fmt,
    io::{Error as IoError, ErrorKind},
};

use frit_asset::{AssetError, AssetSource, MemorySource};
use frit_color::Rgba;
use serde::Deserialize;

use crate::{Font, Image, Look, Metric, MetricConfig, Theme, Variant, Visual, fallbacks, load_icons};

/// A value in an extension: a literal, or the name of another role of the same kind.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Value<T> {
    Literal(T),
    Reference(String),
}

/// A role's entry in an extension: one value, or one for each variant.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Entry<V> {
    Variants(Variants<V>),
    Same(V),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Variants<V> {
    light: V,
    dark: V,
}

impl<V> Entry<V> {
    fn get(&self, variant: Variant) -> &V {
        match (self, variant) {
            (Entry::Same(value), _) => value,
            (Entry::Variants(variants), Variant::Light) => &variants.light,
            (Entry::Variants(variants), Variant::Dark) => &variants.dark,
        }
    }
}

/// The name of another role, the only value visuals and surfaces can have in an extension: their images are in the
/// base theme's atlas, which an extension can't add to.
#[derive(Clone, Debug, Deserialize)]
#[serde(transparent)]
struct Reference(String);

impl Reference {
    fn value<T>(&self) -> Value<T> {
        Value::Reference(self.0.clone())
    }
}

/// The contents of an extension file. format.md documents this format: keep it in sync.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct ExtensionConfig {
    colors: HashMap<String, Entry<Value<Rgba>>>,
    fonts: HashMap<String, Entry<Value<Font>>>,
    metrics: HashMap<String, Entry<Value<MetricConfig>>>,
    surfaces: HashMap<String, Entry<Reference>>,
    visuals: HashMap<String, Entry<Reference>>,
    /// The path of each icon's SVG, in the asset source the extension is loaded from.
    icons: HashMap<String, String>,
}

/// An app's own roles, added on top of a base theme with [`Theme::extend`].
///
/// No theme can know every role an app needs, such as `status.warning` or `button.publish`. Instead of drawing those
/// with literal colors, the app ships an extension that defines them, so its UI code still names roles and every theme
/// still decides how they look. A value can be a literal, a reference to another role of the same kind (so it follows
/// whichever theme is loaded), or a value for each variant (light and dark). Visuals and surfaces can only be
/// references, since their images are in the base theme's atlas.
///
/// An extension also adds icons: symbolic icons of the app's own, or replacements for the theme's. Their SVGs are
/// files next to the extension's, or added in code with [`with_icon`](Self::with_icon).
///
/// The format is described in the docs of [`Theme`].
#[derive(Debug, Default)]
pub struct Extension {
    config: ExtensionConfig,
    icons: HashMap<String, Image>,
}

/// The error from [`Theme::extend`]: a reference that names no role, or references that form a cycle. It names the
/// role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionError {
    message: String,
}

impl fmt::Display for ExtensionError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "theme extension: {}", self.message)
    }
}
impl std::error::Error for ExtensionError {}

impl Extension {
    /// Loads an extension from the YAML file at `path` in `asset_source`, and the SVGs of its icons, whose paths are
    /// relative to the root of `asset_source`.
    ///
    /// # Errors
    ///
    /// Returns an error if a file is missing, the extension isn't valid, or an icon isn't a valid SVG. The error names
    /// the file.
    pub fn load<S: AssetSource>(asset_source: &mut S, path: &str) -> Result<Self, AssetError> {
        let mut config: ExtensionConfig = frit_asset::load_yaml(asset_source, path)?;
        let icons = load_icons(asset_source, std::mem::take(&mut config.icons))?;
        Ok(Extension { config, icons })
    }
    /// Reads an extension from YAML in memory, such as a file embedded in the program with `include_bytes!`. `name`
    /// names it in errors. It has no files to load icons from, so add its icons with [`with_icon`](Self::with_icon).
    ///
    /// # Errors
    ///
    /// Returns an error if `yaml` isn't a valid extension, or it has an `icons` section. The error names `name`.
    pub fn from_bytes(name: &str, yaml: &'static [u8]) -> Result<Self, AssetError> {
        let mut source = MemorySource::new(name).with("extension.yaml", yaml);
        let config: ExtensionConfig = frit_asset::load_yaml(&mut source, "extension.yaml")?;
        if !config.icons.is_empty() {
            let message =
                "an extension read from memory has no files for its icons: add them with Extension::with_icon";
            return Err(AssetError::with_path(
                &source,
                "extension.yaml",
                IoError::new(ErrorKind::InvalidData, message),
            ));
        }
        Ok(Extension {
            config,
            icons: HashMap::new(),
        })
    }
    /// The extension with the icon `name` added, or replaced, such as an SVG embedded in the program and parsed with
    /// [`Image::from_svg`]. Name it as in the freedesktop icon naming specification, starting with the app's name
    /// for an icon of its own (`myapp-frobnicate`), so that it never takes the name of an icon of an icon theme.
    pub fn with_icon(mut self, name: impl Into<String>, icon: Image) -> Self {
        self.icons.insert(name.into(), icon);
        self
    }
}

/// Resolves the value of role `name` for `variant`: from the extension's entries if it (or a name it falls back to)
/// is there, otherwise from the base theme's values. `stack` holds the extension roles being resolved, to catch cycles.
fn resolve<T: Clone, V>(
    kind: &str,
    name: &str,
    entries: &HashMap<String, Entry<V>>,
    base: &HashMap<String, T>,
    variant: Variant,
    value: &impl Fn(&V) -> Value<T>,
    stack: &mut Vec<String>,
) -> Result<T, ExtensionError> {
    for candidate in fallbacks(name) {
        if let Some(entry) = entries.get(candidate) {
            if stack.iter().any(|seen| seen == candidate) {
                stack.push(candidate.to_string());
                return Err(ExtensionError {
                    message: format!("the {kind} references form a cycle: {}", stack.join(" -> ")),
                });
            }
            return match value(entry.get(variant)) {
                Value::Literal(literal) => Ok(literal),
                Value::Reference(reference) => {
                    stack.push(candidate.to_string());
                    let resolved = resolve(kind, &reference, entries, base, variant, value, stack);
                    stack.pop();
                    resolved
                }
            };
        }
        if let Some(found) = base.get(candidate) {
            return Ok(found.clone());
        }
    }
    let referrer = stack
        .last()
        .map_or(String::new(), |role| format!(" (referenced by {role})"));
    Err(ExtensionError {
        message: format!("no {kind} named {name}{referrer}"),
    })
}

/// Resolves every entry of an extension's section, and adds them to `base`.
fn apply<T: Clone, V>(
    kind: &str,
    entries: &HashMap<String, Entry<V>>,
    base: &mut HashMap<String, T>,
    variant: Variant,
    value: impl Fn(&V) -> Value<T>,
) -> Result<(), ExtensionError> {
    let mut resolved = Vec::new();
    for name in entries.keys() {
        let mut stack = Vec::new();
        resolved.push((
            name.clone(),
            resolve(kind, name, entries, base, variant, &value, &mut stack)?,
        ));
    }
    base.extend(resolved);
    Ok(())
}

impl Theme {
    /// A copy of the theme with the roles and icons of `extension` added, resolved for this theme's variant. A role or
    /// icon the theme already has is replaced.
    ///
    /// # Errors
    ///
    /// Returns an error if a reference names no role (in the extension or the theme, after falling back along its
    /// name), or references form a cycle. The error names the role.
    pub fn extend(&self, extension: &Extension) -> Result<Theme, ExtensionError> {
        let mut theme = self.clone();
        let config = &extension.config;
        let variant = theme.variant;
        apply("color", &config.colors, &mut theme.colors, variant, Clone::clone)?;
        apply("font", &config.fonts, &mut theme.fonts, variant, Clone::clone)?;
        apply(
            "metric",
            &config.metrics,
            &mut theme.metrics,
            variant,
            |value| match value {
                Value::Literal(MetricConfig(sides)) => Value::Literal(Metric {
                    sides: [sides.top, sides.right, sides.bottom, sides.left],
                }),
                Value::Reference(name) => Value::Reference(name.clone()),
            },
        )?;
        apply::<Look, _>(
            "surface",
            &config.surfaces,
            &mut theme.surfaces,
            variant,
            Reference::value,
        )?;
        apply::<Visual, _>("visual", &config.visuals, &mut theme.visuals, variant, Reference::value)?;
        theme
            .icons
            .extend(extension.icons.iter().map(|(name, icon)| (name.clone(), icon.clone())));
        Ok(theme)
    }
}
