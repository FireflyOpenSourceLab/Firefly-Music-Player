//! 桌面歌词卡片的几何：卡片多大、贴在屏幕哪个角。
//!
//! 这些数字只跟设计稿和屏幕可用区域有关，不碰任何平台 API，所以单独放一份、
//! 单独测：位置算错了测试里一眼就能看出来，不用真开窗口去量。

use gpui_kit::{Bounds, Pixels, point, px, size};

/// 卡片尺寸，取自 `assets/桌面歌词组件.svg`（356×199）。
pub const CARD_WIDTH: f32 = 356.;
pub const CARD_HEIGHT: f32 = 199.;
/// 卡片圆角：设计稿外层矩形的 `rx` 就是 40，比一般卡片钝得多。
pub const CARD_RADIUS: f32 = 40.;
/// 卡片到屏幕可用区域边缘的留白。
pub const MARGIN: f32 = 24.;
/// 卡片四周留给投影的透明边。
///
/// 窗口裁剪到自己的矩形，投影画在卡片外就会被切掉；窗口比卡片大一圈，
/// 这一圈透明区域专门喂给 `shadow`。
pub const SHADOW_PAD: f32 = 12.;
/// 窗口尺寸 = 卡片 + 一圈投影边。
pub const WINDOW_WIDTH: f32 = CARD_WIDTH + SHADOW_PAD * 2.;
pub const WINDOW_HEIGHT: f32 = CARD_HEIGHT + SHADOW_PAD * 2.;

/// 卡片贴屏幕的哪个角。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// 右上：macOS，顶栏下方。
    TopRight,
    /// 右下：Windows，任务栏上方。
    BottomRight,
}

impl Corner {
    /// 本平台固定用哪个角。
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::BottomRight
        } else {
            Self::TopRight
        }
    }
}

/// 卡片在屏幕可用区域里的位置。
///
/// `area` 传 `PlatformDisplay::visible_bounds()`：macOS 已经扣掉菜单栏和 Dock，
/// Windows 已经扣掉任务栏，所以这里只要留出 [`MARGIN`]，卡片就不会压到系统栏。
/// 屏幕比卡片还小时退回左上角，不产生负坐标。
pub fn card_bounds(area: Bounds<Pixels>, corner: Corner) -> Bounds<Pixels> {
    let card = size(px(CARD_WIDTH), px(CARD_HEIGHT));
    let left = (area.right() - px(MARGIN) - card.width).max(area.left());
    let top = match corner {
        Corner::TopRight => area.top() + px(MARGIN),
        Corner::BottomRight => (area.bottom() - px(MARGIN) - card.height).max(area.top()),
    };
    Bounds::new(point(left, top), card)
}

/// 窗口的位置：卡片外扩一圈投影边。
pub fn window_bounds(area: Bounds<Pixels>, corner: Corner) -> Bounds<Pixels> {
    card_bounds(area, corner).dilate(px(SHADOW_PAD))
}

/// 进度条上 `x` 处的归一化进度（`0..=1`）。
pub fn progress_at(track: Bounds<Pixels>, x: Pixels) -> f32 {
    let width = track.size.width;
    if width <= px(0.) {
        return 0.;
    }
    ((x - track.left()) / width).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1440×900 的一块可用区域，原点在左上角。
    fn area() -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.)))
    }

    /// macOS：顶栏下方、桌面右上角。
    #[test]
    fn the_macos_card_sits_below_the_menu_bar_on_the_right() {
        let card = card_bounds(area(), Corner::TopRight);
        assert_eq!(card.origin, point(px(1440. - 24. - 356.), px(24.)));
        assert_eq!(card.size, size(px(CARD_WIDTH), px(CARD_HEIGHT)));
        assert_eq!(card.right(), px(1416.), "右边留 24px");
        assert_eq!(card.top(), px(24.), "上边留 24px");
    }

    /// Windows：任务栏上方、桌面右下角。
    #[test]
    fn the_windows_card_sits_above_the_taskbar_on_the_right() {
        let card = card_bounds(area(), Corner::BottomRight);
        assert_eq!(
            card.origin,
            point(
                px(1440. - 24. - 356.),
                px(900. - 24. - CARD_HEIGHT)
            )
        );
        assert_eq!(
            card.bottom(),
            px(876.),
            "下边留 24px（任务栏在可见区域之外）"
        );
    }

    /// 窗口比卡片大一圈，多出来的是投影的位置。
    #[test]
    fn the_window_leaves_room_for_the_shadow() {
        let window = window_bounds(area(), Corner::TopRight);
        assert_eq!(window.size, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)));
        assert_eq!(
            window.origin,
            point(px(1440. - 24. - 356. - 12.), px(12.)),
            "卡片仍在原来的位置，窗口往外让出 12px"
        );
        let card = card_bounds(area(), Corner::TopRight);
        assert!(
            window.contains(&card.origin) && window.right() > card.right(),
            "卡片要整个落在窗口里"
        );
    }

    /// 可用区域带负原点（副屏在左边）时，位置跟着原点走，不贴到 0。
    #[test]
    fn a_display_with_a_negative_origin_is_respected() {
        let secondary = Bounds::new(point(px(-1920.), px(0.)), size(px(1920.), px(1080.)));
        let card = card_bounds(secondary, Corner::TopRight);
        assert_eq!(card.right(), px(-24.), "贴着这块屏的右边缘");
    }

    /// 屏幕比卡片还小时不产生负坐标。
    #[test]
    fn a_tiny_display_clamps_to_the_origin() {
        let tiny = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(120.)));
        let card = card_bounds(tiny, Corner::BottomRight);
        assert_eq!(card.origin, point(px(0.), px(0.)));
    }

    /// 进度条：点哪儿就是哪儿，越界夹到 0 / 1。
    #[test]
    fn the_progress_follows_the_click_position() {
        let track = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(20.)));
        assert!((progress_at(track, px(100.)) - 0.).abs() < 1e-6);
        assert!((progress_at(track, px(200.)) - 0.5).abs() < 1e-6);
        assert!((progress_at(track, px(300.)) - 1.).abs() < 1e-6);
        assert!(
            (progress_at(track, px(20.)) - 0.).abs() < 1e-6,
            "左边越界夹到 0"
        );
        assert!(
            (progress_at(track, px(900.)) - 1.).abs() < 1e-6,
            "右边越界夹到 1"
        );
    }

    /// 宽度为 0 时不除以 0。
    #[test]
    fn a_collapsed_track_reports_the_start() {
        let track = Bounds::new(point(px(10.), px(10.)), size(px(0.), px(4.)));
        assert_eq!(progress_at(track, px(50.)), 0.);
    }
}
