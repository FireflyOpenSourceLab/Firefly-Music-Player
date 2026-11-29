//! 设置页共用的版式：页头（标题 + 一句说明）+ 可滚动的正文区。
//!
//! 每个分区只负责往正文里填内容，页头与留白都在这里统一，页面之间不会各写一套。

use crate::ui::{scroll_area::ScrollArea, theme::UiTheme};
use gpui_icons::lucide;
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled, div, px,
};

use super::Section;

/// 正文左右留白。
pub const PAGE_PADDING_X: f32 = 32.;
/// 页头的上、下留白。
const HEADER_PADDING_TOP: f32 = 28.;
const HEADER_PADDING_BOTTOM: f32 = 18.;

/// 渲染一页：页头固定，正文自己滚。
///
/// `body` 只填正文内容；需要多段内容时在调用方拼成一个纵向容器。
pub fn section_page(section: Section, body: AnyElement, cx: &mut App) -> AnyElement {
    let theme = UiTheme::read(cx).clone();

    let header = div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(PAGE_PADDING_X))
        .pt(px(HEADER_PADDING_TOP))
        .pb(px(HEADER_PADDING_BOTTOM))
        .border_b_1()
        .border_color(theme.colors.border)
        .child(
            div()
                .debug_selector(move || section.title_selector().to_string())
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.foreground)
                .child(section.label()),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.colors.muted_foreground)
                .child(section.hint()),
        );

    let body = div()
        .w_full()
        .min_w_0()
        .px(px(PAGE_PADDING_X))
        .pt(px(20.))
        .pb(px(PAGE_PADDING_X))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(body);

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(header)
        .child(
            ScrollArea::new(SharedString::from(format!(
                "settings-page-{}",
                section.key()
            )))
            .flex_1()
            .min_h_0()
            .child(body),
        )
        .into_any_element()
}

/// 还没接真实设置项的一整页：页头 + 一张占位卡片。
///
/// 各分区的 `view` 现在都走它；接入真实设置项时改成 [`section_page`] + 自己的正文。
pub fn placeholder(section: Section, cx: &mut App) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    let card = placeholder_card(section, &theme);
    section_page(section, card, cx)
}

/// 还没接真实设置项时用的占位卡片：一个图标 + 一句「还在建设中」+ 这一页的说明。
pub fn placeholder_card(section: Section, theme: &UiTheme) -> AnyElement {
    let muted = theme.colors.muted_foreground;
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(14.))
        .rounded(theme.radius.lg)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.card)
        .px(px(18.))
        .py(px(16.))
        .child(
            div()
                .size(px(36.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.colors.muted)
                .child(
                    lucide(section.icon())
                        .size(px(17.))
                        .text_color(theme.colors.muted_foreground),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.colors.foreground)
                        .child("这一页的设置项还在建设中"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(section.hint()),
                ),
        )
        .into_any_element()
}
