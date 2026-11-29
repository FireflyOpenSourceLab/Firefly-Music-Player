//! 网络与服务：代理、超时与在线服务账号。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染网络与服务设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Network, cx)
}
