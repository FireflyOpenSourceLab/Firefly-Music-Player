//! 常规设置：启动行为、界面语言与默认打开方式。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染常规设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::General, cx)
}
