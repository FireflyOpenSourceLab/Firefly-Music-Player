//! 快捷键配置：全局快捷键与播放控制按键。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染快捷键配置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Shortcuts, cx)
}
