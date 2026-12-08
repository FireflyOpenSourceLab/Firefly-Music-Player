//! 桌面常驻歌词窗口的开窗与复用。
//!
//! 这个窗口和设置窗口不一样：它没有标题栏、不抢焦点、不出现在任务栏或窗口轮换里，
//! 位置由 [`super::geometry`] 按平台算（macOS 顶栏下方右上，Windows 任务栏上方右下），
//! 层级由 [`super::native`] 钉在桌面层。所以它「常驻」——用户既关不掉，也不会被
//! 别的窗口的正常操作顶掉。

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Global, Pixels, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, px, size,
};

use super::{
    DesktopLyrics,
    geometry::{self, Corner},
};
use crate::ui::theme::follow_system;

/// 窗口标题：系统里显示的名字（不进任务栏也仍然需要）。
pub const TITLE: &str = "桌面歌词";

/// 当前已打开的桌面歌词窗口；窗口被关掉后这个句柄就失效了。
struct OpenWidget(Option<AnyWindowHandle>);

impl Global for OpenWidget {}

/// 开窗（应用启动时调一次）；已经开着就什么都不做。
///
/// 不做「前置」：它本来就该待在所有窗口下面，把它顶上来是反效果。
pub fn open(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenWidget>().and_then(|open| open.0)
        && let Some(window) = handle.downcast::<DesktopLyrics>()
        && window.update(cx, |_, _, _| {}).is_ok()
    {
        return;
    }

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(geometry::window_bounds(
            screen_area(cx),
            Corner::current(),
        ))),
        // 没有标题栏：窗口就是一块透明的画布，卡片自己画圆角和投影。
        titlebar: None,
        // 开窗不抢焦点，否则启动时会把光标从主窗口抢走。
        focus: false,
        show: true,
        // macOS 用面板（点击不激活 App），其他平台用普通窗口再压到 z 序最底。
        kind: desktop_kind(),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        // 透明背景：卡片外面那圈投影边要真的透出桌面。
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    let opened = cx.open_window(options, |window, cx| {
        window.set_window_title(TITLE);
        // 先钉层级再建视图：第一次绘制就已经在桌面层上了，不会闪一下又掉回去。
        super::native::stick_to_desktop(window);
        // 这个窗口也读主题色（卡片的占位底色、文字），系统换深浅色时要跟着换。
        // 它是常驻的：主窗口关掉之后，可能就剩它一个窗口在接系统变化。
        follow_system(window, cx).detach();
        cx.new(|_| DesktopLyrics::new())
    });

    match opened {
        Ok(handle) => cx.set_global(OpenWidget(Some(handle.into()))),
        Err(error) => eprintln!("打开桌面歌词失败: {error:?}"),
    }
}

/// 卡片贴在屏幕哪个角由平台决定，窗口类型也跟着走。
fn desktop_kind() -> WindowKind {
    if cfg!(target_os = "macos") {
        // `NSPanel`：可以设成 `NonactivatingPanel`，点按钮不会激活 App。
        WindowKind::Floating
    } else {
        WindowKind::Normal
    }
}

/// 主屏的可用区域：macOS 已扣掉菜单栏和 Dock，Windows 已扣掉任务栏。
fn screen_area(cx: &App) -> Bounds<Pixels> {
    cx.primary_display()
        .map(|display| display.visible_bounds())
        .unwrap_or_else(|| {
            // 没有显示器信息时（测试环境）给一块常见的桌面尺寸，位置仍然算得出来。
            Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.)))
        })
}
