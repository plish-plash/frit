//! An image viewer: an image view with zoom commands, for the PNG and SVG files the user opens.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example image
//! cargo run -p frit-winit --example image -- photo.png
//! ```
//!
//! The wheel zooms at the pointer, dragging moves the image, and a double click switches between all of it and 100%.
//! Without a file it shows a small picture with transparent parts: zoom in to see its pixels.
//!
//! It shows how to:
//! - show an image to look at closely with an image view, which does all of the above, and the keys, itself;
//! - offer zooming as commands with the usual shortcuts, in a toolbar;
//! - show the zoom, which the view reports whenever it changes;
//! - open a file from a dialog, the command line or a drop.

use std::path::{Path, PathBuf};

use frit::*;
use frit_winit::{WindowOptions, run};

struct App {
    file: String,
    zoom: f32,
}

/// Reads the image at `path`, or says why it can't. Large files take a while: a real viewer reads them on another
/// thread.
fn read_image(path: &Path) -> Result<Image, String> {
    let error = |error: &dyn std::fmt::Display| format!("Couldn't open {}: {error}", path.display());
    let data = std::fs::read(path).map_err(|e| error(&e))?;
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
    {
        Image::from_svg(&data).map_err(|e| error(&e))
    } else {
        let bitmap = Bitmap::read(std::io::Cursor::new(data)).map_err(|e| error(&e))?;
        Ok(bitmap.into())
    }
}

/// A ring of colors, with nothing in and around it.
fn sample() -> Image {
    const SIZE: usize = 64;
    let mut bitmap = Bitmap::new(SIZE, SIZE);
    for (index, pixel) in bitmap.color_data_mut().iter_mut().enumerate() {
        let place = |x: usize| (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
        let (x, y) = (place(index % SIZE), place(index / SIZE));
        let edge = 0.3 - (x.hypot(y) - 0.65).abs();
        let part = |angle: f32| (127.5 + 127.5 * (y.atan2(x) + angle).cos()) as u8;
        *pixel = Rgba8Gamma {
            r: part(0.0),
            g: part(2.1),
            b: part(4.2),
            a: (edge * SIZE as f32 * 127.5).clamp(0.0, 255.0) as u8,
        };
    }
    bitmap.into()
}

/// Shows the image at `path`, or says why it can't.
fn open(context: &mut EventContext<impl Sized>, view: WidgetId<ImageView>, path: &Path) {
    match read_image(path) {
        Ok(image) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            view.set_image(context.gui(), image);
            context.gui().set_name(view, &name);
            context.app::<App>().file = name;
        }
        Err(message) => context.app::<App>().file = message,
    }
}

fn build_gui(gui: &mut Gui, name: &str, image: Image) -> NodeId {
    // The view reports each change of the zoom, by the user, a command or a new size of the window.
    let view = ImageView::builder(name, image)
        .grow()
        .min_size(Size::new(40, 40))
        .build(gui, |mut context, zoom| context.app::<App>().zoom = zoom);

    let open_file = Command::builder("Open")
        .icon(IconRole::DOCUMENT_OPEN)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::O))
        .build(gui, move |mut context| {
            FileDialog::open_builder("Open")
                .filter("Images", &["*.png", "*.svg"])
                .show(context.gui(), move |mut context, path| {
                    if let Some(path) = path {
                        open(&mut context, view, &path);
                    }
                });
        });
    // Dropping a file does what Open does, so Open is its keyboard alternative.
    let drop = DropTarget::files(open_file, move |mut context, paths: Vec<PathBuf>| {
        if let Some(path) = paths.first() {
            open(&mut context, view, path);
        }
    });
    gui.set_drop_target(view, Some(drop));

    // Zooming is a method of the view. Which commands there are, and where, is up to the app.
    let zoom_in = Command::builder("Zoom In")
        .icon_only(IconRole::ZOOM_IN)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::Equal))
        .build(gui, move |mut context| view.zoom_in(context.gui()));
    let zoom_out = Command::builder("Zoom Out")
        .icon_only(IconRole::ZOOM_OUT)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::Minus))
        .build(gui, move |mut context| view.zoom_out(context.gui()));
    let full_size = Command::builder("Actual Size")
        .icon_only(IconRole::ZOOM_ORIGINAL)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::Digit1))
        .build(gui, move |mut context| {
            view.set_zoom(context.gui(), ImageZoom::Scale(1.0))
        });
    let fit = Command::builder("Zoom to Fit")
        .icon_only(IconRole::ZOOM_FIT_BEST)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::Digit0))
        .build(gui, move |mut context| view.set_zoom(context.gui(), ImageZoom::Fit));
    gui.set_context_menu(view, [zoom_in, zoom_out, full_size, fit]);
    let toolbar = ActionBar::builder()
        .command(open_file)
        .command(zoom_in)
        .command(zoom_out)
        .command(full_size)
        .command(fit)
        .build(gui);

    let file = Label::builder("").ellipsize().grow().build(gui);
    file.follow(gui, |app: &App| app.file.clone());
    let zoom = Label::builder("").build(gui);
    zoom.follow(gui, |app: &App| format!("{}%", (app.zoom * 100.0).round()));
    let status = Gui::row()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(file)
        .child(zoom)
        .build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_RELATED)
        .child(toolbar)
        .child(view)
        .child(status)
        .build(gui)
}

fn main() {
    let (file, image) = match std::env::args_os().nth(1).map(PathBuf::from) {
        Some(path) => match read_image(&path) {
            Ok(image) => (
                path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                image,
            ),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
        None => ("A ring of colors".to_string(), sample()),
    };
    let options = WindowOptions::new("Image").size(LogicalSize::new(800, 600));
    let app = App {
        file: file.clone(),
        zoom: 1.0,
    };
    run(options, Themes::built_in(), app, move |gui| {
        build_gui(gui, &file, image)
    });
}
