//! Icons and pictures: every built-in icon as an icon-only button, an icon of the app's own, a button with an icon and
//! a label, and pictures.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example icons
//! ```
//!
//! It shows how to:
//! - show the theme's icons, named as in the freedesktop icon naming specification, which follow the theme and are
//!   drawn in the text color (dimmed on a disabled button);
//! - name icon-only buttons for assistive technology, which the builder requires;
//! - add a symbolic icon of the app's own with a theme extension, and check that the themes have it;
//! - show an image that is content, which keeps its own colors, with alt text for assistive technology;
//! - show a color SVG as a picture, sharp at any size, at a size set in grid units;
//! - show a file's icon from the user's icon theme where the backend provides one (`frit-wayland`), with an image of
//!   the app's own as the fallback (shown here, since winit has no icon theme).

use frit::*;
use frit_winit::{WindowOptions, run};

/// The app's own icon, named after the app so that it never takes the name of an icon in an icon theme.
const STAR: IconRole = IconRole::new("icons-example-star");
/// The roles the app uses beyond the built-in ones, which its themes are checked to have.
const ROLES: RoleSet = RoleSet {
    icons: &[STAR],
    ..RoleSet::EMPTY
};
/// The star's SVG, drawn like the built-in icons: 1.5-unit strokes with round joins on a 16-unit canvas. It is drawn in
/// the text color, whatever color the SVG has. An app would usually keep it in a file of its own.
const STAR_SVG: &[u8] = br##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">
  <path d="M8,2.35 L9.62,6.38 L13.94,6.67 L10.62,9.45 L11.67,13.66 L8,11.35 L4.33,13.66 L5.38,9.45 L2.06,6.67 L6.38,6.38 Z"
    fill="none" stroke="#000" stroke-width="1.5" stroke-linejoin="round"/>
</svg>"##;

/// A full-color document, standing in for a file's icon, drawn on a 32-unit canvas.
const DOCUMENT_SVG: &[u8] = br##"<svg width="32" height="32" viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg">
  <path d="M7,3 H20 L26,9 V29 H7 Z" fill="#f5f5f5" stroke="#9e9e9e"/>
  <path d="M20,3 V9 H26" fill="#e0e0e0" stroke="#9e9e9e"/>
  <rect x="10" y="13" width="13" height="2" fill="#4285f4"/>
  <rect x="10" y="18" width="10" height="2" fill="#34a853"/>
  <rect x="10" y="23" width="12" height="2" fill="#ea4335"/>
</svg>"##;

/// A colorful image made in code, standing in for a photo or an app's own artwork.
fn gradient(width: usize, height: usize) -> Bitmap {
    let mut image = Bitmap::new(width, height);
    for (index, pixel) in image.color_data_mut().iter_mut().enumerate() {
        let (x, y) = (index % width, index / width);
        pixel.r = (255 * x / width) as u8;
        pixel.g = (255 * y / height) as u8;
        pixel.b = 192;
        pixel.a = 255;
    }
    image
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let status = Label::builder("Each icon is an icon-only button. Assistive technology reads its name.").build(gui);
    // Every icon the built-in themes have, each on an icon-only button named after what it does.
    let buttons: Vec<NodeId> = IconRole::BUILT_IN
        .iter()
        .map(|role| {
            let name = role.name();
            Button::icon_builder(name, *role)
                .build(gui, move |mut context| {
                    status.set_text(context.gui(), &format!("Pressed {name}."));
                })
                .into()
        })
        .collect();
    let icons = Gui::grid(Columns::Fixed(13))
        .gap(MetricRole::SPACING_RELATED)
        .children(buttons)
        .build(gui);
    // The app's own icon is used like any other.
    let star = Button::builder("Add to favorites")
        .icon(STAR)
        .build(gui, move |mut context| {
            status.set_text(context.gui(), "Added to favorites.")
        });
    // Icons dim with the button they are on.
    let save = Button::builder("Save")
        .icon(IconRole::DOCUMENT_SAVE)
        .build(gui, move |mut context| status.set_text(context.gui(), "Saved."));
    let disabled = Button::builder("Delete")
        .icon(IconRole::EDIT_DELETE)
        .enabled(false)
        .build(gui, |_| {});
    let labeled = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .child(save)
        .child(disabled)
        .child(star)
        .build(gui);
    // A picture keeps its own colors, and shrinks to fit if there isn't room for its natural size.
    let picture = Picture::builder(gradient(240, 120), "A gradient from blue to pink and green").build(gui);
    // An SVG is drawn in its colors at the size it is shown, here 16 grid units square rather than its own 32 pixels.
    let document = Image::from_svg(DOCUMENT_SVG).unwrap();
    let large = Picture::builder(document.clone(), "A document")
        .size(Size::new(16, 16))
        .build(gui);
    // A file's icon: the icon theme's for its mime type, or its generic one, if the backend has an icon theme, and
    // otherwise the app's own document.
    let file = Picture::builder(document, "A Rust source file")
        .named(&["text-rust", "text-x-generic"])
        .size(Size::new(8, 8))
        .build(gui);
    let pictures = Gui::row()
        .cross_align(Align::Center)
        .gap(MetricRole::SPACING_UNRELATED)
        .child(picture)
        .child(large)
        .child(file)
        .build(gui);
    Gui::column()
        .cross_align(Align::Start)
        .gap(MetricRole::SPACING_SECTION)
        .child(icons)
        .child(labeled)
        .child(pictures)
        .child(status)
        .build(gui)
}

fn main() {
    let options = WindowOptions::new("Icons Example");
    // The built-in themes, with the app's icon added and checked: a missing icon stops the app here.
    let star = Image::from_svg(STAR_SVG).unwrap();
    let extension = Extension::default().with_icon(STAR.name(), star);
    let themes = Themes::built_in()
        .extend(&extension)
        .unwrap()
        .with_roles(ROLES)
        .unwrap();
    run(options, themes, (), build_gui);
}
