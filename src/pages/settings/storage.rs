//! 本地与缓存：缓存位置、容量上限与清理。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染本地与缓存设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Storage, cx)
}
