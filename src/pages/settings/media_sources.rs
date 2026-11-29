//! 媒体源配置：本地文件夹与在线媒体源的挂载。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染媒体源配置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::MediaSources, cx)
}
