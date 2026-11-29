//! 歌词设置：歌词来源、逐字对齐与滚动方式。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染歌词设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Lyrics, cx)
}
