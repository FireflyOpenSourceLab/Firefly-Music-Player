//! 其他设置：暂未归类的其他开关。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染其他设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Misc, cx)
}
