//! AI 集成：模型服务与 AI 辅助能力。

use super::{Section, page};
use gpui_kit::{AnyElement, App};

/// 渲染 AI 集成设置。
pub fn view(cx: &mut App) -> AnyElement {
    page::placeholder(Section::Ai, cx)
}
