//! The views in `egui_dock`: the adapter between its `TabViewer` and the
//! view functions.

use bevy_egui::egui;
use egui_dock::{TabStyle, TabViewer};

use crate::view::View;
use crate::views::{self, ViewData};

// ANCHOR: tab_viewer
/// The workbench's `TabViewer`: built for one egui pass from the views' data.
pub struct DockViews<'a, 'w, 's> {
    pub data: &'a mut ViewData<'w, 's>,
}

impl TabViewer for DockViews<'_, '_, '_> {
    type Tab = View;

    /// A view appears at most once, so the view itself is a unique id.
    fn id(&mut self, view: &mut View) -> egui::Id {
        egui::Id::new(*view)
    }

    fn title(&mut self, view: &mut View) -> egui::WidgetText {
        self.data.localization.text(view.title_id()).into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, view: &mut View) {
        views::show(*view, ui, self.data);
    }

    /// The scene tab must stay transparent: the 3D camera has drawn there
    /// before egui, and a filled background would cover it.
    fn clear_background(&self, view: &View) -> bool {
        *view != View::Scene
    }

    /// No margin around the scene, so the 3D view fills its tab.
    fn tab_style_override(&self, view: &View, global: &TabStyle) -> Option<TabStyle> {
        (*view == View::Scene).then(|| {
            let mut style = global.clone();
            style.tab_body.inner_margin = egui::Margin::ZERO;
            style
        })
    }

    /// Every view scrolls itself (tables, plots, the log) or not at all.
    fn scroll_bars(&self, _view: &View) -> [bool; 2] {
        [false, false]
    }

    /// A floating window is drawn above the dock, and the 3D camera renders
    /// below all of egui: the scene cannot float.
    fn allowed_in_windows(&self, view: &mut View) -> bool {
        *view != View::Scene
    }
}
// ANCHOR_END: tab_viewer
