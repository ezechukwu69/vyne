//! The Board window itself.

use board_core::{ProjectId, Section};
use gpui::{
    App, Bounds, Context, IntoElement, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, point, prelude::*, px, rgb, size,
};

use crate::night;

/// The size of the window when it opens, in pixels.
const SIZE: (f32, f32) = (1100., 700.);
/// The width of the sidebar, as the design says.
const SIDEBAR: f32 = 200.;

struct Board {
    /// The project asked for, which the sidebar will show once there are projects.
    project: Option<ProjectId>,
    section: Section,
}

/// Opens a Board window, on a project if one is named.
pub fn open(cx: &mut App, project: Option<ProjectId>) -> Result<(), String> {
    let bounds = Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Vyne Board".into()),
            appears_transparent: false,
            traffic_light_position: Some(point(px(9.), px(8.))),
        }),
        ..Default::default()
    };
    cx.open_window(options, |_, cx| {
        cx.new(|_| Board {
            project,
            section: Section::Workflow,
        })
    })
    .map_err(|error| error.to_string())?;
    cx.activate(true);
    Ok(())
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let item = |section: Section| {
            let current = section == self.section;
            div()
                .px(px(12.))
                .py(px(6.))
                .text_color(rgb(if current { night::ACCENT } else { night::TEXT }))
                .when(current, |row| row.bg(rgb(night::RAISED)))
                .child(section.label())
        };
        let title = self
            .project
            .as_ref()
            .map_or("Vyne Board".to_owned(), |project| {
                format!("Vyne Board: {}", project.0)
            });
        div()
            .size_full()
            .flex()
            .bg(rgb(night::BG))
            .text_color(rgb(night::TEXT))
            .child(
                div()
                    .w(px(SIDEBAR))
                    .h_full()
                    .flex()
                    .flex_col()
                    .py(px(8.))
                    .bg(rgb(night::SURFACE))
                    .border_r_1()
                    .border_color(rgb(night::BORDER))
                    .child(
                        div()
                            .px(px(12.))
                            .pb(px(8.))
                            .text_color(rgb(night::MUTED))
                            .child(title),
                    )
                    .children(Section::ALL.map(item)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(night::SUBTLE))
                    .child("No cards yet"),
            )
    }
}
