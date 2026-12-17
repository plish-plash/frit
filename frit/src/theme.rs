//! Drawing the theme's roles.
//!
//! The theme itself is data ([`Theme`], from `frit-theme`): colors and visuals named by roles. The renderer draws
//! them, so widgets never choose colors or images themselves.

use euclid::{Box2D, SideOffsets2D};
use frit_theme::{AtlasRect, Look, Shape, Tint};
use frit_wgpu::{Uv, draw::*};

use crate::{
    ColorRole, Font, FontRole, IconRole, Interaction, MetricRole, PartColors, Physical, PhysicalRect, Rgba,
    SurfaceRole, Theme, VisualRole, VisualState,
    render::{GuiRenderer, TemplateQuad},
};

/// The color of `role` in `theme`, or transparent, with a warning, if the theme defines neither it nor a role it falls
/// back to. Built-in roles are always defined, and the theme panics on an app's role that isn't in its role set, so
/// the warning is only for a theme that wasn't given the set, which a GUI's always is.
pub(crate) fn role_color(theme: &Theme, role: ColorRole) -> Rgba {
    theme.color(role).unwrap_or_else(|| {
        log::warn!("the theme has no color for {role:?}");
        Rgba::NONE
    })
}

/// The font of `role` in `theme`. A role the theme doesn't define falls back to [`FontRole::BODY`], and logs a warning.
pub(crate) fn font(theme: &Theme, role: FontRole) -> Font {
    theme.font(role).unwrap_or_else(|| {
        log::warn!("the theme has no font for {role:?}");
        theme.font(FontRole::BODY).expect("every theme defines font.body")
    })
}

impl GuiRenderer<'_> {
    /// The color the theme gives `role`, falling back along its name.
    ///
    /// # Panics
    ///
    /// Panics if `role` is neither built in nor one of the app's roles ([`Gui::set_roles`](crate::Gui::set_roles)), nor
    /// falls back to one.
    pub fn color(&self, role: ColorRole) -> Rgba {
        role_color(&self.theme, role)
    }
    /// Draws `role` in `state` over `rect`: a nine-slice is stretched over it, an icon is drawn at its own size in its
    /// center, and a fill covers it. Parts without colors are drawn in the current foreground color.
    ///
    /// Returns the foreground color for what is drawn on it, such as a button's label: the look's foreground, or the
    /// current one, faded like the look in a derived state.
    ///
    /// Inside a disabled node (see [`Gui::set_enabled`](crate::Gui::set_enabled)), the visual is drawn in its disabled
    /// state, whatever `state` says.
    ///
    /// # Panics
    ///
    /// Panics if `role` is neither built in nor one of the app's roles ([`Gui::set_roles`](crate::Gui::set_roles)), nor
    /// falls back to one.
    pub fn draw_visual(&mut self, role: VisualRole, state: VisualState, rect: PhysicalRect) -> Rgba {
        self.draw_visual_joined(role, state, rect, Sides::NONE)
    }
    /// Draws `role` like [`draw_visual`](Self::draw_visual), joined to its neighbors on the `joined` sides: the cells of
    /// a nine-slice along those sides come from its look's [inner image](Shape::Image::inner), if it has one. This is
    /// how the segments of a segmented control are drawn.
    ///
    /// # Panics
    ///
    /// Panics if `role` is neither built in nor one of the app's roles ([`Gui::set_roles`](crate::Gui::set_roles)), nor
    /// falls back to one.
    pub fn draw_visual_joined(
        &mut self,
        role: VisualRole,
        state: VisualState,
        rect: PhysicalRect,
        joined: Sides,
    ) -> Rgba {
        let state = if self.disabled {
            VisualState {
                interaction: Interaction::Disabled,
                ..state
            }
        } else {
            state
        };
        let Some((look, tint)) = self.theme.look(role, state) else {
            log::warn!("the theme has no visual for {role:?}");
            return self.foreground;
        };
        let foreground = match look.foreground {
            Some(foreground) => tint.apply_opacity(foreground),
            // Inside a disabled node, the current foreground is already faded.
            None if self.disabled => self.foreground,
            None => tint.apply_opacity(self.foreground),
        };
        self.draw_look(&look, tint, rect.to_box2d(), joined, Sides::NONE);
        foreground
    }
    /// Draws the icon `role` in the middle of `rect`, [`MetricRole::ICON_SIZE`] square, in the current foreground
    /// color. It comes from the GUI's [`IconProvider`](crate::IconProvider) or the theme (see there for the order),
    /// and is rasterized at its size in physical pixels the first time it is drawn. An icon neither has (even after
    /// falling back along its name) draws nothing, and logs a warning.
    pub fn draw_icon(&mut self, role: IconRole, rect: PhysicalRect) {
        let logical = self.theme.metric(MetricRole::ICON_SIZE).unwrap_or_default().round();
        let Some(icon) = self.icons.find(&self.theme, role, logical as u32, self.scale) else {
            log::warn!("no icon for {role:?}");
            return;
        };
        let size = (logical * self.scale.get()).round() as i32;
        let origin = rect.center() - euclid::size2(size, size) / 2;
        self.draw_icon_image(&icon, size as u32, origin, self.foreground);
    }
    /// Draws `role` over `rect`, a node's border box, and sets the foreground for the node's content if the surface has
    /// one. A role the theme doesn't define draws nothing, and logs a warning.
    ///
    /// A disabled [field](SurfaceRole::FIELD) (a role named `field` or `field.*`), such as a text field's frame, is
    /// drawn with the theme's rule for disabled looks, flat and faded like a disabled button. Other surfaces, such as a
    /// group box's panel or a scroll area's frame, aren't controls, so they keep their look.
    pub(crate) fn draw_surface(&mut self, role: SurfaceRole, rect: PhysicalRect, open: Sides) {
        let Some(look) = self.theme.surface(role).copied() else {
            log::warn!("the theme has no surface for {role:?}");
            return;
        };
        let field = SurfaceRole::FIELD.name();
        let is_field = role
            .name()
            .strip_prefix(field)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        let tint = if self.disabled && is_field {
            self.theme.states().disabled
        } else {
            Tint::NONE
        };
        self.draw_look(&look, tint, rect.to_box2d(), Sides::NONE, open);
        if let Some(foreground) = look.foreground {
            self.foreground = self.faded_if_disabled(foreground);
        }
    }
    /// `color` faded as the theme fades disabled controls, inside a disabled node; otherwise `color`.
    pub(crate) fn faded_if_disabled(&self, color: Rgba) -> Rgba {
        if self.disabled {
            self.theme.states().disabled.apply_opacity(color)
        } else {
            color
        }
    }
    /// Draws `look` over `rect`: a nine-slice with the cells along the `joined` sides from its inner image, and without
    /// those along the `open` sides.
    fn draw_look(&mut self, look: &Look, tint: Tint, rect: Box2D<i32, Physical>, joined: Sides, open: Sides) {
        let colors = look.colors.unwrap_or(PartColors::splat(self.foreground));
        let colors = tint.apply_parts(colors);
        match look.shape {
            Shape::Fill => self.draw_theme_quad(crate::render::Quad {
                rect,
                uv: GuiRenderer::UV_WHITE,
                color: colors.fill,
            }),
            Shape::Image {
                rect: image,
                insets: Some(insets),
                inner,
            } => {
                let insets = SideOffsets2D::new(insets.top, insets.right, insets.bottom, insets.left);
                let atlas_size = self.theme.atlas().size().cast_unit();
                let scale = self.image_scale();
                let nine_slice = NineSlice::new(atlas_size, image.cast_unit(), insets).scaled(scale);
                match inner {
                    Some(inner) if joined != Sides::NONE => {
                        let inner = NineSlice::new(atlas_size, inner.cast_unit(), insets).scaled(scale);
                        nine_slice.draw_joined(&inner, joined, self, rect, colors);
                    }
                    _ => nine_slice.draw_open(open, self, rect, colors),
                }
            }
            Shape::Image {
                rect: image,
                insets: None,
                ..
            } => self.draw_centered_image(image, rect, colors),
        }
    }
    /// How many times larger than in the atlas the theme's images are drawn: the scale divided by the atlas's.
    fn image_scale(&self) -> f32 {
        self.scale().get() / self.theme.texture_scale()
    }
    /// Draws `image` from the atlas at its own size in logical pixels, centered in `rect`.
    fn draw_centered_image(&mut self, image: AtlasRect, rect: Box2D<i32, Physical>, colors: PartColors) {
        let image_scale = self.image_scale();
        let size = (image.size().to_f32() * image_scale).round().to_i32().cast_unit();
        let atlas_size = self.theme.atlas().size().cast_unit();
        let mut uv = Uv::normalize(image.cast_unit(), atlas_size);
        if image_scale > 1.0 {
            uv = half_texel_inside(uv, atlas_size);
        }
        self.draw_template(TemplateQuad {
            rect: Box2D::from_origin_and_size(rect.center() - (size / 2), size),
            uv,
            colors,
        });
    }
}
