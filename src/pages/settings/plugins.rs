//! 插件管理：已安装插件、更新与权限。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染插件管理。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Plugins, cx)
}
