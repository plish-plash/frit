//! The protocols that smithay-client-toolkit doesn't wrap: text input, fractional scaling and viewports, `xdg-foreign`,
//! `xdg-dialog` and toplevel icons. Each object's user data dispatches its events to the [`Runtime`].

use frit_app::{App, WindowId};
use smithay_client_toolkit::dispatch2::Dispatch2;
use wayland_client::{Connection, Proxy, QueueHandle, globals::GlobalList, protocol::wl_surface::WlSurface};
use wayland_protocols::{
    wp::{
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        text_input::zv3::client::{
            zwp_text_input_manager_v3::ZwpTextInputManagerV3,
            zwp_text_input_v3::{self, ZwpTextInputV3},
        },
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    xdg::{
        dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1,
        foreign::zv2::client::{
            zxdg_exported_v2::{self, ZxdgExportedV2},
            zxdg_exporter_v2::ZxdgExporterV2,
            zxdg_importer_v2::ZxdgImporterV2,
        },
        toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1,
    },
};

use crate::runtime::Runtime;

/// User data for objects whose events are ignored, or that have none.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct NoEvents;

impl<I: Proxy, S> Dispatch2<I, S> for NoEvents {
    fn event(&self, _: &mut S, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<S>) {}
}

/// The globals of the protocols in this module, each `None` if the compositor lacks it.
pub(crate) struct Protocols {
    pub text_input: Option<ZwpTextInputManagerV3>,
    pub fractional_scale: Option<WpFractionalScaleManagerV1>,
    pub viewporter: Option<WpViewporter>,
    pub exporter: Option<ZxdgExporterV2>,
    pub importer: Option<ZxdgImporterV2>,
    pub dialog: Option<XdgWmDialogV1>,
    pub icon: Option<XdgToplevelIconManagerV1>,
}

impl Protocols {
    pub fn bind<A: App>(globals: &GlobalList, qh: &QueueHandle<Runtime<A>>) -> Self {
        fn bind<I: Proxy + 'static, A: App>(globals: &GlobalList, qh: &QueueHandle<Runtime<A>>) -> Option<I> {
            globals.bind::<I, Runtime<A>, NoEvents>(qh, 1..=1, NoEvents).ok()
        }
        Protocols {
            text_input: bind(globals, qh),
            fractional_scale: bind(globals, qh),
            viewporter: bind(globals, qh),
            exporter: bind(globals, qh),
            importer: bind(globals, qh),
            dialog: bind(globals, qh),
            icon: bind(globals, qh),
        }
    }
}

/// What scales a surface: its fractional scale and viewport, if the compositor has them. Destroyed with the surface.
pub(crate) struct SurfaceScale {
    pub viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
}

impl SurfaceScale {
    /// The viewport of `surface`, and if `fractional`, the object that reports its preferred scale (to
    /// [`Runtime::preferred_scale`]). Without fractional scaling, the surface's scale is the integer scale its outputs
    /// prefer.
    pub fn new<A: App>(
        protocols: &Protocols,
        qh: &QueueHandle<Runtime<A>>,
        surface: &WlSurface,
        fractional: bool,
    ) -> Self {
        // Fractional scales need a viewport, which sets the surface's size apart from its buffer's.
        let viewport = protocols
            .fractional_scale
            .as_ref()
            .and(protocols.viewporter.as_ref())
            .map(|viewporter| viewporter.get_viewport(surface, qh, NoEvents));
        let fractional = viewport
            .is_some()
            .then_some(protocols.fractional_scale.as_ref())
            .flatten()
            .filter(|_| fractional)
            .map(|manager| manager.get_fractional_scale(surface, qh, FractionalScaleData(surface.clone())));
        SurfaceScale { viewport, fractional }
    }
}

impl Drop for SurfaceScale {
    fn drop(&mut self) {
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
        if let Some(fractional) = self.fractional.take() {
            fractional.destroy();
        }
    }
}

/// User data of a surface's fractional scale: the surface.
pub(crate) struct FractionalScaleData(WlSurface);

impl<A: App> Dispatch2<WpFractionalScaleV1, Runtime<A>> for FractionalScaleData {
    fn event(
        &self,
        runtime: &mut Runtime<A>,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<Runtime<A>>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            runtime.preferred_scale(&self.0, scale as f64 / 120.0);
        }
    }
}

/// User data of the text input object.
pub(crate) struct TextInputData;

impl<A: App> Dispatch2<ZwpTextInputV3, Runtime<A>> for TextInputData {
    fn event(
        &self,
        runtime: &mut Runtime<A>,
        _: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &Connection,
        _: &QueueHandle<Runtime<A>>,
    ) {
        runtime.text_input_event(event);
    }
}

/// User data of a window's exported handle (`xdg-foreign`): the window.
pub(crate) struct ExportData(pub WindowId);

impl<A: App> Dispatch2<ZxdgExportedV2, Runtime<A>> for ExportData {
    fn event(
        &self,
        runtime: &mut Runtime<A>,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &Connection,
        _: &QueueHandle<Runtime<A>>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            runtime.window_exported(self.0, handle);
        }
    }
}
