//! 把桌面歌词窗口压到桌面层。
//!
//! gpui 的 `WindowOptions` 只有「普通 / 浮层 / 弹窗」三档，没有「贴在桌面上」这一档，
//! 所以位置和层级都得直接调平台 API：
//!
//! - **macOS**：窗口是 `NSPanel`（`WindowKind::Floating`），这里把它改成无边框的
//!   `NonactivatingPanel` —— 点卡片上的按钮不会把整个 App 顶到最前面；层级设成比
//!   桌面图标再高一档（`kCGDesktopIconWindowLevel + 1`）：既在所有 App 窗口之下，
//!   又不会被 Finder 的桌面窗口吃掉点击；`CanJoinAllSpaces` 让它在每个空间里都在。
//! - **Windows**：加 `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`（不抢焦点、不进任务栏和
//!   Alt+Tab），再用 `SetWindowPos(HWND_BOTTOM)` 把它压到 z 序最底。之后新开的窗口
//!   都会插在它上面，所以不需要反复重压。
//!
//! 位置（任务栏上方 / 顶栏下方）不在这里算，见 [`super::geometry`]。

use gpui_kit::Window;

/// 就绪后调用一次即可：开窗时调，之后窗口层级不会被 gpui 改回去。
pub fn stick_to_desktop(window: &mut Window) {
    #[cfg(target_os = "macos")]
    macos::stick_to_desktop(window);
    #[cfg(windows)]
    windows::stick_to_desktop(window);
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = window;
}

#[cfg(target_os = "macos")]
mod macos {
    use gpui_kit::Window;
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};
    use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

    /// `kCGDesktopIconWindowLevel`（桌面图标那一层）。
    const DESKTOP_ICON_LEVEL: isize = -2_147_483_603;
    /// `NSWindowStyleMask::NonactivatingPanel`：点它不激活 App。
    const NONACTIVATING_PANEL: usize = 1 << 7;
    /// `CanJoinAllSpaces | Stationary | IgnoresCycle`：
    /// 每个桌面都出现、切空间时不跟着做动画、也不进 Cmd+` 的窗口轮换。
    const COLLECTION_BEHAVIOR: usize = (1 << 0) | (1 << 4) | (1 << 6);

    pub(super) fn stick_to_desktop(window: &mut Window) {
        let Ok(handle) = window.window_handle() else {
            // 测试后端没有原生窗口，拿到的是 `NotSupported`。
            return;
        };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return;
        };
        // SAFETY: 句柄里的 `ns_view` 是 gpui 刚建好的 NSView，仍在窗口里；
        // 这里只在主线程上用 objc 消息，且不持有任何跨调用的指针。
        unsafe {
            let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
            let ns_window: *mut AnyObject = msg_send![view, window];
            if ns_window.is_null() {
                return;
            }
            // 去掉标题栏：没有红绿灯，窗口本身就是一块透明画布。
            let _: () = msg_send![ns_window, setStyleMask: NONACTIVATING_PANEL];
            let _: () = msg_send![ns_window, setLevel: DESKTOP_ICON_LEVEL + 1];
            let _: () = msg_send![ns_window, setCollectionBehavior: COLLECTION_BEHAVIOR];
            // 面板默认「切走就藏」，桌面组件不行。
            let _: () = msg_send![ns_window, setHidesOnDeactivate: Bool::NO];
            // 点按钮时别把自己变成 key window，免得 App 被激活后主窗口跳出来。
            let _: () = msg_send![ns_window, setBecomesKeyOnlyIfNeeded: Bool::YES];
        }
    }
}

#[cfg(windows)]
mod windows {
    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

    /// Win32 的窗口句柄在 64 位下就是指针宽度，用 `isize` 接住即可。
    type Hwnd = isize;

    /// `HWND_BOTTOM`
    const HWND_BOTTOM: Hwnd = 1;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_NOOWNERZORDER: u32 = 0x0200;
    const GWL_EXSTYLE: i32 = -20;
    /// 不进任务栏、不进 Alt+Tab。
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    /// 不进任务栏（和 TOOLWINDOW 一起用更稳）。
    const WS_EX_APPWINDOW: isize = 0x0004_0000;
    /// 点击不激活窗口，也就不抢焦点。
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowPos(
            hwnd: Hwnd,
            insert_after: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
    }

    pub(super) fn stick_to_desktop(window: &mut Window) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get();
        // SAFETY: hwnd 是 gpui 刚建好的窗口句柄，调用发生在窗口线程上；
        // 传的尺寸都是 0 且带 SWP_NOSIZE / SWP_NOMOVE，不会改动窗口几何。
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let style = (style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}
