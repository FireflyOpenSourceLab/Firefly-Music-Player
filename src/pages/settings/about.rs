//! 关于软件：版本信息、开源许可与更新检查。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染关于软件。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::About, cx)
}
