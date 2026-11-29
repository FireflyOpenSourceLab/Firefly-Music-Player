//! 外部歌词：外部歌词文件的查找、编码与匹配。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染外部歌词设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::ExternalLyrics, cx)
}
