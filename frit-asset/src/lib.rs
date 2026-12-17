//! Loading assets that apps bundle (themes, fonts, images, YAML) from directories, from memory (bytes embedded with
//! `include_bytes!` or fetched by the app), and from zip archives with the `zip` cargo feature.
//!
//! An [`AssetSource`] opens files by a `/`-separated path relative to its root. The `load_*` functions read a file
//! from any source and convert it, and every error is an [`AssetError`] naming the source and the path.
//!
//! This crate has no GPU types: PNGs are decoded into CPU [`Bitmap`]s, SVGs are parsed into [`Svg`]s and rendered on
//! the CPU, and the crates that draw them upload what they render. An [`Image`] is either one. It depends only on
//! `frit-color` in the workspace, and renders SVGs with `resvg`. `frit` uses it to load themes (see
//! `frit_theme::Theme::load`).
//!
//! **This crate is part of frit's implementation.** Depend on `frit` (or `frit-theme`), which re-export what
//! apps and hosts need from it, rather than on this crate: its API changes with frit's, without a stability promise
//! of its own.
//!
//! # Cargo features
//!
//! - `zip`: `ArchiveSource`, which loads assets from a zip archive. Off by default.
//!
//! # Example
//!
//! ```no_run
//! use frit_asset::{DirectorySource, SubdirectorySource, load_bytes, load_yaml};
//! use serde::Deserialize;
//!
//! #[derive(Deserialize)]
//! struct Settings {
//!     fonts: Vec<String>,
//! }
//!
//! let mut assets = DirectorySource::new("assets".into());
//! let mut theme = SubdirectorySource::new(&mut assets, "theme".to_string());
//! let settings: Settings = load_yaml(&mut theme, "config.yaml")?;
//! for font in &settings.fonts {
//!     let bytes = load_bytes(&mut theme, font)?;
//!     println!("{font}: {} bytes", bytes.len());
//! }
//! # Ok::<(), frit_asset::AssetError>(())
//! ```

#![warn(missing_docs)]

mod bitmap;
mod image;

use std::{
    borrow::Cow,
    collections::BTreeMap,
    error::Error,
    fmt::Display,
    fs::File,
    io::{BufReader, Error as IoError, ErrorKind, Read, Seek},
    path::{Path, PathBuf},
};

use serde::de::DeserializeOwned;
#[cfg(feature = "zip")]
use zip::{ZipArchive, read::ZipFileSeek};

pub use crate::{bitmap::*, image::*};

type AssetPath = str;

/// An error loading an asset: which source, which path (if known), and the underlying I/O error.
///
/// Decoding errors (bad YAML, a corrupt PNG) are reported as I/O errors of kind `InvalidData` or similar.
#[derive(Debug)]
pub struct AssetError {
    source: String,
    path: Option<String>,
    error: IoError,
}

impl AssetError {
    /// An error that concerns a whole source, such as an archive that can't be opened.
    pub fn new<S: Display, E: Into<IoError>>(source: S, error: E) -> Self {
        AssetError {
            source: source.to_string(),
            path: None,
            error: error.into(),
        }
    }
    /// An error loading the file at `path` from `source`.
    pub fn with_path<S: Display, E: Into<IoError>>(source: S, path: &AssetPath, error: E) -> Self {
        AssetError {
            source: source.to_string(),
            path: Some(path.to_string()),
            error: error.into(),
        }
    }
}
impl Display for AssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(path) = self.path.as_ref() {
            write!(f, "Error loading {} from {}: {}", path, self.source, self.error)
        } else {
            write!(f, "Error loading {}: {}", self.source, self.error)
        }
    }
}
impl Error for AssetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}

/// The result of loading an asset.
pub type Result<T> = std::result::Result<T, AssetError>;

/// Somewhere assets can be loaded from: a directory, a zip archive, or part of another source.
///
/// Paths are relative to the source's root and separated by `/`. The `Display` implementation names the source in
/// error messages.
pub trait AssetSource: Display {
    /// The reader returned by [`load`](Self::load).
    type Reader<'a>: Read + Seek
    where
        Self: 'a;
    /// Opens the file at `path` for reading.
    fn load(&mut self, path: &AssetPath) -> Result<BufReader<Self::Reader<'_>>>;
    /// Lists the files under `path`, sorted, as paths relative to the source's root.
    ///
    /// A [`DirectorySource`] lists only the files directly in the directory. An `ArchiveSource` (with the `zip`
    /// feature) lists every entry whose name starts with `path`, including those in subdirectories.
    fn read_directory(&self, path: &AssetPath) -> Result<Vec<String>>;
}

/// Loads assets from a directory on disk.
#[derive(Debug)]
pub struct DirectorySource(PathBuf);

impl DirectorySource {
    /// A source rooted at the directory `path`. Relative paths are relative to the current directory.
    pub fn new(path: PathBuf) -> Self {
        DirectorySource(path)
    }
    /// The root directory.
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Display for DirectorySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.display().fmt(f)
    }
}
impl AssetSource for DirectorySource {
    type Reader<'a> = File;
    fn load(&mut self, path: &AssetPath) -> Result<BufReader<Self::Reader<'_>>> {
        let file_path = self.0.join(path);
        Ok(BufReader::new(
            File::open(file_path).map_err(|e| AssetError::with_path(self.0.display(), path, e))?,
        ))
    }
    fn read_directory(&self, path: &AssetPath) -> Result<Vec<String>> {
        let dir_path = self.0.join(path);
        let mut entries: Vec<_> = std::fs::read_dir(dir_path)
            .map_err(|e| AssetError::with_path(self.0.display(), path, e))?
            .filter_map(|res| {
                res.ok().filter(|e| e.file_type().unwrap().is_file()).map(|e| {
                    e.path()
                        .strip_prefix(&self.0)
                        .expect("invalid path")
                        .to_str()
                        .expect("path not UTF-8")
                        .to_string()
                })
            })
            .collect();
        entries.sort_unstable();
        Ok(entries)
    }
}

/// Assets held in memory: bytes embedded in the program with `include_bytes!`, or fetched by the app (on the web, for
/// example).
///
/// ```
/// use frit_asset::{MemorySource, load_string};
///
/// let mut source = MemorySource::new("built-in theme")
///     .with("config.yaml", b"fonts: []".as_slice())
///     .with("fonts/readme.txt", b"No fonts.".as_slice());
/// assert_eq!(load_string(&mut source, "config.yaml")?, "fonts: []");
/// # Ok::<(), frit_asset::AssetError>(())
/// ```
#[derive(Debug)]
pub struct MemorySource {
    name: String,
    files: BTreeMap<String, Cow<'static, [u8]>>,
}

impl MemorySource {
    /// An empty source. `name` names it in errors.
    pub fn new(name: impl Into<String>) -> Self {
        MemorySource {
            name: name.into(),
            files: BTreeMap::new(),
        }
    }
    /// Adds a file at `path` (`/`-separated, relative to the root) with the contents `data`, replacing any file at that
    /// path. Static data, such as from `include_bytes!`, isn't copied.
    pub fn with(mut self, path: impl Into<String>, data: impl Into<Cow<'static, [u8]>>) -> Self {
        self.insert(path, data);
        self
    }
    /// Adds a file, like [`with`](Self::with).
    pub fn insert(&mut self, path: impl Into<String>, data: impl Into<Cow<'static, [u8]>>) {
        self.files.insert(path.into(), data.into());
    }
}
impl Display for MemorySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.name.fmt(f)
    }
}
impl AssetSource for MemorySource {
    type Reader<'a> = std::io::Cursor<&'a [u8]>;
    fn load(&mut self, path: &AssetPath) -> Result<BufReader<Self::Reader<'_>>> {
        let data = self.files.get(path).ok_or_else(|| {
            AssetError::with_path(&self.name, path, IoError::new(ErrorKind::NotFound, "no such file"))
        })?;
        Ok(BufReader::new(std::io::Cursor::new(data.as_ref())))
    }
    /// Lists the files directly in the directory `path`, like a [`DirectorySource`].
    fn read_directory(&self, path: &AssetPath) -> Result<Vec<String>> {
        let prefix = match path.trim_end_matches('/') {
            "" => String::new(),
            directory => format!("{directory}/"),
        };
        Ok(self
            .files
            .keys()
            .filter(|file| file.strip_prefix(&prefix).is_some_and(|name| !name.contains('/')))
            .cloned()
            .collect())
    }
}

/// Loads assets from a zip archive on disk. Requires the `zip` cargo feature.
#[cfg(feature = "zip")]
#[derive(Debug)]
pub struct ArchiveSource {
    path: PathBuf,
    archive: ZipArchive<BufReader<File>>,
}

#[cfg(feature = "zip")]
impl ArchiveSource {
    /// Opens the zip archive at `path` and reads its index.
    pub fn new(path: PathBuf) -> Result<Self> {
        let reader = BufReader::new(File::open(&path).map_err(|e| AssetError::new(path.display(), e))?);
        let archive = ZipArchive::new(reader).map_err(|e| AssetError::new(path.display(), e))?;
        Ok(ArchiveSource { path, archive })
    }
}
#[cfg(feature = "zip")]
impl Display for ArchiveSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.path.display().fmt(f)
    }
}
#[cfg(feature = "zip")]
impl AssetSource for ArchiveSource {
    type Reader<'a> = ZipFileSeek<'a, BufReader<File>>;
    fn load(&mut self, path: &AssetPath) -> Result<BufReader<Self::Reader<'_>>> {
        self.archive
            .by_name_seek(path)
            .map(BufReader::new)
            .map_err(|e| AssetError::with_path(self.path.display(), path, e))
    }
    fn read_directory(&self, path: &AssetPath) -> Result<Vec<String>> {
        let mut entries = Vec::new();
        for index in 0..self.archive.len() {
            if let Some(name) = self.archive.name_for_index(index) {
                let name = name.map_err(|e| AssetError::with_path(self.path.display(), path, e))?;
                if name.starts_with(path) {
                    entries.push(name.to_string());
                }
            }
        }
        entries.sort_unstable();
        Ok(entries)
    }
}

/// A view of a directory inside another source, so that code can load `config.yaml` without knowing where it lives.
#[derive(Debug)]
pub struct SubdirectorySource<'a, S> {
    base: &'a mut S,
    path: String,
}

impl<'a, S> SubdirectorySource<'a, S> {
    /// A source rooted at `path` inside `base`.
    pub fn new(base: &'a mut S, path: String) -> Self {
        SubdirectorySource { base, path }
    }
}
impl<'a, S> Display for SubdirectorySource<'a, S>
where
    S: Display,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.base, self.path)
    }
}
impl<'a, S> AssetSource for SubdirectorySource<'a, S>
where
    S: AssetSource,
{
    type Reader<'b>
        = S::Reader<'b>
    where
        Self: 'b;
    fn load(&mut self, path: &AssetPath) -> Result<BufReader<Self::Reader<'_>>> {
        let path = format!("{}/{}", self.path, path);
        self.base.load(&path)
    }
    fn read_directory(&self, path: &AssetPath) -> Result<Vec<String>> {
        let path = format!("{}/{}", self.path, path);
        self.base.read_directory(&path)
    }
}

/// Reads the whole file at `path`.
pub fn load_bytes<S: AssetSource>(asset_source: &mut S, path: &AssetPath) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let result = asset_source.load(path)?.read_to_end(&mut buf);
    result.map_err(|e| AssetError::with_path(asset_source, path, e))?;
    Ok(buf)
}
/// Reads the whole file at `path` as UTF-8 text.
pub fn load_string<S: AssetSource>(asset_source: &mut S, path: &AssetPath) -> Result<String> {
    let mut buf = String::new();
    let result = asset_source.load(path)?.read_to_string(&mut buf);
    result.map_err(|e| AssetError::with_path(asset_source, path, e))?;
    Ok(buf)
}
/// Reads the file at `path` and deserializes it from YAML.
pub fn load_yaml<S: AssetSource, T: DeserializeOwned + 'static>(asset_source: &mut S, path: &AssetPath) -> Result<T> {
    let reader = asset_source.load(path)?;
    serde_saphyr::from_reader(reader)
        .map_err(|e| AssetError::with_path(asset_source, path, IoError::new(ErrorKind::InvalidData, e)))
}
/// Reads the image at `path`: an SVG if its name ends in `.svg` ([`load_svg`]), and otherwise a PNG
/// ([`load_bitmap`]).
pub fn load_image<S: AssetSource>(asset_source: &mut S, path: &AssetPath) -> Result<Image> {
    if path.ends_with(".svg") {
        load_svg(asset_source, path).map(Image::from)
    } else {
        load_bitmap(asset_source, path).map(Image::from)
    }
}
/// Reads and parses the SVG at `path`. See [`Svg::from_data`].
pub fn load_svg<S: AssetSource>(asset_source: &mut S, path: &AssetPath) -> Result<Svg> {
    let data = load_bytes(asset_source, path)?;
    Svg::from_data(&data)
        .map_err(|e| AssetError::with_path(asset_source, path, IoError::new(ErrorKind::InvalidData, e)))
}
/// Reads and decodes the PNG at `path`. See [`Bitmap::read`] for the supported formats.
pub fn load_bitmap<S: AssetSource>(asset_source: &mut S, path: &AssetPath) -> Result<Bitmap> {
    let reader = asset_source.load(path)?;
    Bitmap::read(reader).map_err(|e| {
        let error = match e {
            png::DecodingError::IoError(error) => error,
            png::DecodingError::Format(_) => IoError::new(ErrorKind::InvalidData, e),
            png::DecodingError::Parameter(_) => IoError::new(ErrorKind::InvalidInput, e),
            png::DecodingError::LimitsExceeded => IoError::new(ErrorKind::FileTooLarge, e),
        };
        AssetError::with_path(asset_source, path, error)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_source() {
        let mut source = MemorySource::new("memory")
            .with("a.txt", b"a".as_slice())
            .with("dir/b.txt", b"b".as_slice())
            .with("dir/sub/c.txt", b"c".as_slice());
        source.insert("dir/d.txt", vec![b'd']);
        assert_eq!(load_string(&mut source, "dir/b.txt").unwrap(), "b");
        assert_eq!(source.read_directory("").unwrap(), ["a.txt"]);
        assert_eq!(source.read_directory("dir/").unwrap(), ["dir/b.txt", "dir/d.txt"]);
        let error = load_bytes(&mut source, "missing.txt").unwrap_err();
        assert!(
            error.to_string().contains("memory") && error.to_string().contains("missing.txt"),
            "{error}"
        );
    }
}
