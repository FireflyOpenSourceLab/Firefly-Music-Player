//! 桌面常驻歌词：贴在桌面上、永远待在其他窗口下面的小卡片。
//!
//! 位置（macOS 顶栏下方右上 / Windows 任务栏上方右下）见 [`geometry`]，
//! 层级（压到桌面层）见 [`native`]，卡片本身见 [`view`]。
//!
//! ```text
//! desktop_lyrics/
//! ├── geometry.rs  卡片多大、贴哪个角（纯计算，单独可测）
//! ├── native.rs    macOS / Windows 的原生窗口层级调整
//! ├── view.rs      卡片版式与播放控制
//! └── window.rs    开窗（单例、透明、无标题栏）
//! ```

mod geometry;
mod native;
mod view;
mod window;

pub use view::DesktopLyrics;
pub use window::open;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio;
    use crate::ui::now_playing::{Track, parse_lrc};
    use gpui_kit::px;

    /// 造一份「正在放一首 200 秒的歌」的状态：不出声，只验证卡片画什么。
    fn play_a_track(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let mut now = audio::state(cx);
            now.queue = vec![Track::new(
                std::path::PathBuf::from("/music/测试.mp3"),
                "测试",
            )];
            now.index = 0;
            now.position = 0.;
            now.duration = 200.;
            now.lyrics = parse_lrc("[00:00.00]第一行歌词");
            now.error = None;
            cx.set_global(now);
        });
    }

    /// 有曲目时：卡片尺寸对、歌词在、进度条和三颗按钮都在。
    #[gpui_kit::test]
    fn the_card_shows_the_lyric_and_the_controls(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        play_a_track(cx);
        let (_, cx) = cx.add_window_view(|_, _| DesktopLyrics::new());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let card = cx
            .debug_bounds("desktop-lyrics-card")
            .expect("窗口里应该画出卡片");
        assert_eq!(
            card.size,
            gpui_kit::size(
                px(super::geometry::CARD_WIDTH),
                px(super::geometry::CARD_HEIGHT)
            ),
            "卡片尺寸应和设计稿一致：{card:?}"
        );

        assert!(
            cx.debug_bounds("desktop-lyrics-lyric").is_some(),
            "有曲目时第一行是当前歌词"
        );
        assert!(
            cx.debug_bounds("desktop-lyrics-idle").is_none(),
            "有曲目时不该出现「没有媒体」"
        );
        let progress = cx
            .debug_bounds("desktop-lyrics-progress")
            .expect("有曲目时应有进度线");
        assert!(
            progress.size.width < card.size.width,
            "进度线要在卡片左右留白之内：progress={progress:?} card={card:?}"
        );
        for id in [
            "desktop-lyrics-prev",
            "desktop-lyrics-play",
            "desktop-lyrics-next",
        ] {
            let button = cx.debug_bounds(id).unwrap_or_else(|| panic!("缺了 {id}"));
            assert!(
                button.bottom() <= card.bottom() && button.top() >= progress.bottom(),
                "{id} 应排在进度线下方、卡片之内：button={button:?}"
            );
        }
    }

    /// 没有曲目时：一行粗体「没有媒体」，不画进度线，但三颗控制按钮留在原位（灰色禁用）。
    #[gpui_kit::test]
    fn an_idle_card_only_says_there_is_no_media(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| DesktopLyrics::new());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let card = cx
            .debug_bounds("desktop-lyrics-card")
            .expect("窗口里应该画出卡片");
        assert!(
            cx.debug_bounds("desktop-lyrics-idle").is_some(),
            "没曲目时该显示「没有媒体」"
        );
        assert!(cx.debug_bounds("desktop-lyrics-lyric").is_none());
        assert!(
            cx.debug_bounds("desktop-lyrics-progress").is_none(),
            "没曲目时不该有进度线"
        );
        // 按钮仍然画出来，只是灰掉、点不动：卡片底部不会因为没歌而塌一块。
        for id in [
            "desktop-lyrics-prev",
            "desktop-lyrics-play",
            "desktop-lyrics-next",
        ] {
            let button = cx.debug_bounds(id).unwrap_or_else(|| panic!("缺了 {id}"));
            assert!(
                button.bottom() <= card.bottom() && button.top() >= card.top(),
                "{id} 应仍排在卡片之内：button={button:?} card={card:?}"
            );
        }
    }

    /// 点进度线：按比例跳转（1/4 ≈ 50 秒）。
    #[gpui_kit::test]
    fn clicking_the_progress_line_seeks(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        play_a_track(cx);
        let (_, cx) = cx.add_window_view(|_, _| DesktopLyrics::new());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let track = cx.debug_bounds("desktop-lyrics-progress").expect("进度线");
        let at = gpui_kit::point(track.left() + track.size.width * 0.25, track.center().y);
        cx.simulate_click(at, Default::default());

        let position = cx.update(|_, cx| audio::state(cx).position);
        assert!(
            (position - 50.).abs() < 0.6,
            "点 1/4 处应跳到 50 秒，实际 {position}"
        );
    }

    /// 常驻窗口只开一个：重复调用不会叠出第二张卡片。
    #[gpui_kit::test]
    fn the_widget_window_opens_once(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        let before = cx.update(|cx| cx.windows().len());
        cx.update(open);
        assert_eq!(
            cx.update(|cx| cx.windows().len()),
            before + 1,
            "第一次调用应该开出桌面歌词窗口"
        );
        cx.update(open);
        assert_eq!(
            cx.update(|cx| cx.windows().len()),
            before + 1,
            "桌面歌词是常驻窗口，只该有一个"
        );
    }
}
