//! 下载配置：下载目录、命名规则与并发数。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染下载配置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Downloads, cx)
}
