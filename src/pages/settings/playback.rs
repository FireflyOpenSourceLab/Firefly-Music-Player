//! 播放设置：播放模式、音质与音频输出设备。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染播放设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Playback, cx)
}
