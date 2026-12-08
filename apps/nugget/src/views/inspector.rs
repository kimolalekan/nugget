//! The right assistant rail wrapping the `AssistantPanel` entity.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px};

use crate::app::NuggetApp;

pub fn render(app: &mut NuggetApp, _cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    div()
        .w(px(360.))
        .h_full()
        .border_l_1()
        .border_color(theme.border)
        .bg(theme.panel_bg)
        .child(app.assistant.clone())
        .into_any_element()
}
