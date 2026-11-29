//! 设置窗口左侧的分组导航。
//!
//! 一行一个分区：图标 + 文字，选中时整行铺一层底色、文字提亮，并在行的左沿立一条
//! 竖直的强调条——和设计稿一致。导航本身不需要滚动位置，列表交给 shell 装进滚动区。

use super::Section;
use crate::ui::theme::UiTheme;
use gpui_icons::lucide;
use gpui_kit::{
    AnyElement, App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};

/// 导航栏宽度。
pub const WIDTH: f32 = 216.;
/// 导航行的行高。
const ROW_HEIGHT: f32 = 36.;
/// 行内左留白：图标从这儿开始，强调条再往左一点。
const ROW_PADDING_LEFT: f32 = 18.;
/// 图标与文字之间的间距。
const ICON_GAP: f32 = 10.;
/// 图标尺寸。
const ICON_SIZE: f32 = 17.;
/// 选中行左沿那条竖条的尺寸。
const ACCENT_BAR_WIDTH: f32 = 3.;
const ACCENT_BAR_HEIGHT: f32 = 18.;

/// 画一行导航。
///
/// `selected` 只影响颜色：这里不持有选中状态，由 [`super::SettingsView`] 决定。
pub fn nav_row(
    section: Section,
    selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    // 图标不吃继承色，得自己写一遍；选中时和文字同一个色。
    let tint = if selected {
        theme.colors.sidebar_accent_foreground
    } else {
        theme.colors.sidebar_foreground
    };
    let hover_bg = theme.colors.sidebar_accent;

    div()
        .id(SharedString::from(format!(
            "settings-nav-{}",
            section.key()
        )))
        .debug_selector(move || section.nav_selector().to_string())
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .relative()
        .flex()
        .items_center()
        .gap(px(ICON_GAP))
        .pl(px(ROW_PADDING_LEFT))
        .pr(px(10.))
        .rounded(theme.radius.md)
        .cursor_pointer()
        .text_color(tint)
        .when(selected, |row| row.bg(theme.colors.sidebar_accent))
        .when(!selected, |row| row.hover(move |style| style.bg(hover_bg)))
        // 选中标记：贴着行左沿的一条圆角竖线，上下居中。
        .when(selected, |row| {
            row.child(
                div()
                    .absolute()
                    .left(px(6.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(px(ACCENT_BAR_WIDTH))
                            .h(px(ACCENT_BAR_HEIGHT))
                            .rounded_full()
                            .bg(theme.colors.sidebar_accent_foreground),
                    ),
            )
        })
        .child(
            div()
                .size(px(ICON_SIZE))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(lucide(section.icon()).size(px(ICON_SIZE)).text_color(tint)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(tint)
                .child(section.label()),
        )
        .on_click(on_click)
        .into_any_element()
}
