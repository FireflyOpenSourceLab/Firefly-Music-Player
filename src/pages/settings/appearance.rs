//! 外观设置：主题、字体、动效与界面密度。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染外观设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Appearance, cx)
}
