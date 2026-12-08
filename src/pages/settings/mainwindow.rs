//! 设置窗口的主 shell：左侧分组导航 + 右侧页面。
//!
//! 窗口本身没有自绘标题栏，用的是系统标题栏；shell 只负责两栏布局：
//! 左栏铺侧边栏底色，右栏是内容面板（换一页只换右栏，导航状态留在 `SettingsView`）。
//!
//! 打开入口见 [`super::window::open`]：主窗口侧边栏底部的「设置」和 spotlight
//! 搜索回车都走那里。

use crate::ui::{app_theme, scroll_area::ScrollArea, theme::UiTheme};
use gpui_kit::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, Styled, Window, div, px,
};

use super::{Section, sidebar};

/// 设置窗口的根视图。
pub struct SettingsView {
    /// 当前选中的分区，默认停在第一项「常规设置」。
    section: Section,
}

impl SettingsView {
    /// 建一个停在「常规设置」的视图。
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            section: Section::General,
        }
    }

    /// 当前分区。
    pub fn section(&self) -> Section {
        self.section
    }

    /// 切到另一个分区；切到当前分区时什么也不做，免得白重绘一帧。
    pub fn select(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section == section {
            return;
        }
        self.section = section;
        cx.notify();
    }

    /// 左栏：14 个分区从上到下排开，窗口不够高时自己滚。
    fn sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = UiTheme::read(cx).clone();
        let rows: Vec<AnyElement> = Section::ALL
            .into_iter()
            .map(|section| {
                sidebar::nav_row(
                    section,
                    section == self.section,
                    cx.listener(move |this, _, _, cx| this.select(section, cx)),
                    cx,
                )
            })
            .collect();

        div()
            .w(px(sidebar::WIDTH))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            // 半透明：窗口开了系统模糊，这一栏是玻璃而不是实色（与主窗口一致）。
            .bg(app_theme::glass(&theme))
            .child(
                ScrollArea::new("settings-nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .px(px(8.))
                            .py(px(12.))
                            .children(rows),
                    ),
            )
            .into_any_element()
    }

    /// 右栏：当前分区的页面。
    fn content(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = UiTheme::read(cx).clone();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme.colors.background)
            // 两栏之间只画一条细线：设置窗口没有圆角面板，留白已经够分开了。
            .border_l_1()
            .border_color(theme.colors.sidebar_border)
            .child(self.section.page(cx))
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        // 根节点不铺底色：铺一层实色会把左栏背后的模糊挡住，右栏的页面自己是不透明的。
        div()
            .size_full()
            .flex()
            .text_color(theme.colors.foreground)
            .font_family(theme.fonts.body.clone())
            .child(self.sidebar(cx))
            .child(self.content(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;

    /// 默认停在第一项；导航一屏列全 14 项；点别的项后右栏跟着换页。
    #[gpui_kit::test]
    fn the_shell_lists_every_section_and_switches_pages(cx: &mut gpui_kit::TestAppContext) {
        cx.update(theme::init);
        let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(window, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert_eq!(
            cx.update(|_, cx| view.read(cx).section()),
            Section::General,
            "默认停在常规设置"
        );
        assert!(
            cx.debug_bounds(Section::General.title_selector()).is_some(),
            "右栏应画出常规设置的页头"
        );
        for section in Section::ALL {
            assert!(
                cx.debug_bounds(section.nav_selector()).is_some(),
                "导航里缺了「{}」",
                section.label()
            );
        }

        // 布局检查：导航行撑满侧边栏、自上而下排；页头在导航栏右边，不会压到它身上。
        let general = cx
            .debug_bounds(Section::General.nav_selector())
            .expect("常规设置那一行");
        let about = cx
            .debug_bounds(Section::About.nav_selector())
            .expect("关于软件那一行");
        assert!(
            general.size.width > px(150.),
            "导航行应撑满侧边栏宽度：{general:?}"
        );
        assert!(
            about.top() > general.top(),
            "后面的分区应排在下面：{general:?} / {about:?}"
        );
        let title = cx
            .debug_bounds(Section::General.title_selector())
            .expect("常规设置的页头");
        assert!(
            title.left() > general.right(),
            "页头应落在导航栏右侧：{title:?}"
        );

        // 点最后一项：右栏换成「关于软件」，旧页头的元素不再存在。
        cx.simulate_click(about.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert_eq!(cx.update(|_, cx| view.read(cx).section()), Section::About);
        assert!(
            cx.debug_bounds(Section::About.title_selector()).is_some(),
            "右栏应换成关于软件"
        );
        assert!(
            cx.debug_bounds(Section::General.title_selector()).is_none(),
            "旧页必须整个换掉，不能叠着画"
        );
    }

    /// 外观页：默认「跟随系统」，点「深色」立刻换主题，并把选择写进配置。
    #[gpui_kit::test]
    fn appearance_page_switches_the_theme(cx: &mut gpui_kit::TestAppContext) {
        use crate::services::config;

        cx.update(theme::init);
        let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(window, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));

        // 切到外观页。
        let nav = cx
            .debug_bounds(Section::Appearance.nav_selector())
            .expect("外观设置的导航项");
        cx.simulate_click(nav.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(
            cx.update(|_, cx| view.read(cx).section()),
            Section::Appearance
        );

        assert_eq!(
            cx.update(|_, cx| theme::UiTheme::appearance(cx)),
            theme::Appearance::System,
            "默认跟随系统"
        );
        assert!(
            cx.debug_bounds("settings-appearance-system").is_some(),
            "三个选项都要画出来"
        );

        // 点「深色」：主题立刻切到深色那一套，配置也跟着记住。
        let dark = cx
            .debug_bounds("settings-appearance-dark")
            .expect("深色那一行");
        cx.simulate_click(dark.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert_eq!(
            cx.update(|_, cx| theme::UiTheme::appearance(cx)),
            theme::Appearance::Dark
        );
        assert_eq!(
            cx.update(|_, cx| theme::UiTheme::read(cx).mode),
            theme::ThemeMode::Dark,
            "选中深色后装的必须是深色那一套"
        );
        assert_eq!(
            cx.update(|_, cx| config::current(cx).settings.appearance),
            config::Appearance::Dark,
            "选择要落进配置，下次启动才记得"
        );
    }
}
