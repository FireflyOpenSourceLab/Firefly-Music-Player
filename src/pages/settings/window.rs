//! 设置窗口的开窗与复用。
//!
//! 设置是独立窗口，和主窗口共用同一套主题；开过一次之后再次打开只把已有窗口提到
//! 最前，不会开出一堆重复的设置窗口。

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Global, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, px, size,
};

use crate::ui::theme::follow_system;

use super::{SettingsView, TITLE};

/// 当前已打开的设置窗口；窗口关掉后这个句柄就失效了。
struct OpenSettings(Option<AnyWindowHandle>);

impl Global for OpenSettings {}

/// 打开设置窗口；已经开着就只前置。
pub fn open(cx: &mut App) {
    // 先看有没有还活着的窗口：`update` 在窗口已关闭时会返回 Err。
    if let Some(handle) = cx.try_global::<OpenSettings>().and_then(|open| open.0)
        && let Some(window) = handle.downcast::<SettingsView>()
    {
        let alive = window.update(cx, |_, window, _| window.activate_window());
        if alive.is_ok() {
            cx.activate(true);
            return;
        }
    }

    let options = WindowOptions {
        // 两栏布局至少要放得下 216px 的导航栏和一段正文。
        window_min_size: Some(size(px(760.), px(520.))),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(940.), px(660.)),
            cx,
        ))),
        // 与主窗口同一套毛玻璃：左栏画半透明底色，窗口背后的模糊透出来。
        window_background: WindowBackgroundAppearance::Blurred,
        ..Default::default()
    };

    let opened = cx.open_window(options, |window, cx| {
        window.set_window_title(TITLE);
        // 跟随系统深浅色，和主窗口保持同一套主题。
        follow_system(window, cx).detach();
        cx.new(|cx| SettingsView::new(window, cx))
    });

    match opened {
        Ok(handle) => cx.set_global(OpenSettings(Some(handle.into()))),
        Err(error) => eprintln!("打开设置窗口失败: {error:?}"),
    }
}
