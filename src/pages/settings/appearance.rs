//! 外观设置：亮暗色。
//!
//! 只有「跟随系统 / 浅色 / 深色」三选一，默认跟随系统。选中后立刻换主题
//! （[`UiTheme::set_appearance`] 会重绘所有窗口），并交给 [`config::touch`]
//! 防抖写进 `config.json`，下次启动照旧。
//!
//! 跟随系统那一路不靠这里的按钮：系统在浅色与深色之间切换时，每个窗口的
//! `observe_window_appearance` 会把它接住（见 `ui::theme::follow_system`）。

use super::{Section, page};
use crate::services::config;
use crate::ui::theme::{Appearance, UiTheme};
use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};

/// 三个选项，从上到下的顺序。
const CHOICES: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

/// 渲染外观设置。
pub fn view(cx: &mut App) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    let current = UiTheme::appearance(cx);

    // 一张卡片装三行，行间用 1px 分隔线，省得三个独立卡片各占一块留白。
    let mut card = div()
        .w_full()
        .min_w_0()
        .rounded(theme.radius.lg)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.card)
        .overflow_hidden();

    for (index, choice) in CHOICES.into_iter().enumerate() {
        if index > 0 {
            card = card.child(div().h(px(1.)).bg(theme.colors.border));
        }
        card = card.child(option_row(choice, current == choice, &theme));
    }

    let body = div().flex().flex_col().gap(px(12.)).child(card).child(
        div()
            .text_size(px(12.))
            .text_color(theme.colors.muted_foreground)
            .child(
                "选「跟随系统」时，系统在浅色与深色之间切换，程序会立刻跟着换；\
                     另外两项会把主题钉死，不再理会系统。",
            ),
    );

    page::section_page(Section::Appearance, body.into_any_element(), cx)
}

/// 一行选项：图标 + 标题/说明 + 选中勾。
fn option_row(choice: Appearance, selected: bool, theme: &UiTheme) -> AnyElement {
    let (key, icon, title, hint) = match choice {
        Appearance::System => (
            "system",
            LucideIcon::Monitor,
            "跟随系统",
            "系统切到深色时，程序自动跟着换",
        ),
        Appearance::Light => ("light", LucideIcon::Sun, "浅色", "始终使用浅色主题"),
        Appearance::Dark => ("dark", LucideIcon::Moon, "深色", "始终使用深色主题"),
    };

    // 闭包要 'static，颜色先拷出来。
    let hover = theme.colors.muted;
    let selected_bg = theme.colors.muted;
    let border = theme.colors.border;
    let accent = theme.colors.primary;
    let muted = theme.colors.muted_foreground;
    let foreground = theme.colors.foreground;
    let icon_bg = if selected {
        theme.colors.primary
    } else {
        theme.colors.muted
    };
    let icon_fg = if selected {
        theme.colors.primary_foreground
    } else {
        theme.colors.muted_foreground
    };

    div()
        .id(key)
        .debug_selector(move || format!("settings-appearance-{key}"))
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(14.))
        .px(px(18.))
        .py(px(14.))
        .cursor_pointer()
        .when(selected, move |el| el.bg(selected_bg))
        .hover(move |style| style.bg(hover))
        .on_click(move |_, _, cx| {
            // 先换主题再写盘：`touch` 的快照会读当前的 `Appearance`。
            UiTheme::set_appearance(cx, choice);
            config::touch(cx);
        })
        .child(
            div()
                .size(px(34.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.radius.md)
                .bg(icon_bg)
                .child(lucide(icon).size(px(16.)).text_color(icon_fg)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(div().text_size(px(13.)).text_color(foreground).child(title))
                .child(div().text_size(px(12.)).text_color(muted).child(hint)),
        )
        .when(selected, move |el| {
            el.child(lucide(LucideIcon::Check).size(px(16.)).text_color(accent))
        })
        .when(!selected, move |el| {
            // 占位保持三行右侧宽度一致，勾出现时文字不会横跳。
            el.child(
                div()
                    .size(px(16.))
                    .border_1()
                    .border_color(border)
                    .rounded_full(),
            )
        })
        .into_any_element()
}
