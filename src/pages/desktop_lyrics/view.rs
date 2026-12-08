//! 桌面常驻歌词卡片本体。
//!
//! 版式照着 `assets/桌面歌词组件.svg` 复刻：一张 356×199、圆角 40 的卡片，
//! 封面铺满当底图，压一层 `#8C8484` 55% 的蒙版；左上 45px 圆封面，
//! 下面是「当前歌词 + 《曲名》- 制作人 · 时间」两行，一条进度线，底部三颗控制按钮。
//! 没有封面时退回和浮动播放栏一样的近黑底。
//!
//! 这个窗口是自绘的，没有标题栏也没有背景：外面的 12px 透明边只用来盛投影。

use std::cell::Cell;
use std::rc::Rc;

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, FontWeight, ImageSource, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, Pixels, Render, StatefulInteractiveElement as _,
    Styled, StyledImage as _, Window, div, img, prelude::FluentBuilder as _, px, relative, rgb,
    rgba,
};

use crate::audio::{self, BarView};
use crate::services;
use crate::tray_menu;
use crate::ui::theme::{UiTheme, primitives};

use super::geometry::{self, CARD_HEIGHT, CARD_RADIUS, CARD_WIDTH};

// ---- 卡片内部尺寸（设计稿 1x；加起来正好是 199 高）----
/// 封面圆的直径。
const COVER_SIZE: f32 = 45.;
const PAD_X: f32 = 24.;
const PAD_TOP: f32 = 31.;
const PAD_BOTTOM: f32 = 15.;
/// 封面与歌词行之间（设计稿里歌词墨迹顶在 87.8，按这个字体的行盒反推是 10）。
const GAP_COVER_LYRIC: f32 = 10.;
const LYRIC_SIZE: f32 = 14.;
const LYRIC_LINE_HEIGHT: f32 = 20.;
const SUBTITLE_SIZE: f32 = 13.;
const SUBTITLE_LINE_HEIGHT: f32 = 17.;
/// 说明行与进度线之间。
const GAP_SUBTITLE_PROGRESS: f32 = 4.;
/// 进度线本身的高度，以及给鼠标留的点击高度。
const PROGRESS_HEIGHT: f32 = 4.;
const PROGRESS_HIT_HEIGHT: f32 = 20.;
/// 进度线与按钮行之间。
const GAP_PROGRESS_CONTROLS: f32 = 5.;
/// 控制按钮的点击区、图标尺寸与间距（间距 18 + 32 = 中心距 50，与设计稿一致）。
const CONTROL_SIZE: f32 = 32.;
/// 上一曲 / 下一曲是「竖线 + 尖角」，lucide 的 chevron-first / last 与设计稿的墨迹几乎一样大。
const CONTROL_CHEVRON_ICON: f32 = 24.;
/// 播放 / 暂停的墨迹比尖角高，缩到 20 才和设计稿的 12.5×17.3 对齐。
const CONTROL_TOGGLE_ICON: f32 = 20.;
const CONTROL_GAP: f32 = 18.;

/// 没有封面时的卡身底色，与浮动播放栏一致。
const CARD_BG: u32 = 0x0018_181B;
/// 圆形封面的占位底色，与浮动播放栏的封面占位一致（不透明）。
const PLACEHOLDER_BG: u32 = 0x002E_2E35;
/// 进度线轨道色 `#D5B4B4`，已播部分是纯白。
const TRACK_COLOR: u32 = 0xD5_B4B4;
/// 说明行的字色 `#FFF0F0`。
const SUBTITLE_COLOR: u32 = 0xFF_F0F0;
/// 没有媒体时控制按钮的图标色：35% 白，在卡片蒙版上读起来是「灰掉」而不是消失。
const CONTROL_DISABLED_COLOR: u32 = 0xFFFF_FF59;

/// 桌面常驻歌词卡片。
pub struct DesktopLyrics {
    /// 进度条轨道在窗口里的位置：点哪儿按比例跳到哪儿。
    ///
    /// `on_prepaint` 里写、点击里读，所以用 `Rc<Cell<_>>` 绕开借用检查。
    track: Rc<Cell<Bounds<Pixels>>>,
}

impl DesktopLyrics {
    pub fn new() -> Self {
        Self {
            track: Rc::new(Cell::new(Bounds::default())),
        }
    }

    /// 整张卡片：底色 / 封面 / 蒙版 / 内容。
    fn card(
        &self,
        theme: &UiTheme,
        now: &BarView,
        artwork: Option<ImageSource>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .debug_selector(|| "desktop-lyrics-card".into())
            .relative()
            .w(px(CARD_WIDTH))
            .h(px(CARD_HEIGHT))
            .flex_shrink_0()
            .rounded(px(CARD_RADIUS))
            .overflow_hidden()
            .bg(rgb(CARD_BG))
            .shadow(theme.shadows.lg.to_vec())
            // 封面铺满当壁纸；没有封面就留纯色底。
            // 用裸 `img`：`primitives::image` 会按图源生成 element id，底图和左上角的圆
            // 用的是同一张封面，两次调用会撞在同一个 id 上。
            //
            // `overflow_hidden` 只按矩形裁，圆角得自己画在图上：否则铺满的封面是方角，
            // 会把卡片四角盖住，一播放（有封面）圆角就没了。
            .when_some(artwork.clone(), |card, source| {
                card.child(
                    div().absolute().top(px(0.)).left(px(0.)).size_full().child(
                        img(source)
                            .size_full()
                            // 必须显式给比例：`Img` 只在 `aspect_ratio` 为空时把图片自身比例
                            // （正方形封面 = 1）写进去，元素就会被撑成 356×356，底边两个圆角
                            // 跑到卡片外面去 —— 圆弧外的封面像素照样画出来，这就是那两块白。
                            .aspect_ratio(CARD_WIDTH / CARD_HEIGHT)
                            .rounded(px(CARD_RADIUS))
                            .object_fit(ObjectFit::Cover),
                    ),
                )
            })
            // 蒙版只在真有底图时才压：没有封面时它等于把近黑卡涂成一块灰板。
            .when(artwork.is_some(), |card| card.child(scrim()))
            .child(self.body(now, artwork, cx))
            .into_any_element()
    }

    /// 卡片正文：封面 → 歌词 → 说明 → 进度 → 控制按钮。
    ///
    /// 间距全按设计稿钉死，不用弹性空隙，这样每一行的基线都跟 SVG 对得上。
    fn body(
        &self,
        now: &BarView,
        artwork: Option<ImageSource>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let loaded = now.loaded;
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .flex_col()
            .pt(px(PAD_TOP))
            .px(px(PAD_X))
            .pb(px(PAD_BOTTOM))
            .child(self.cover(artwork))
            .child(div().h(px(GAP_COVER_LYRIC)).flex_shrink_0())
            .child(self.lyric(now))
            .when(loaded, |body| {
                body.child(self.subtitle(now))
                    .child(div().h(px(GAP_SUBTITLE_PROGRESS)).flex_shrink_0())
                    .child(self.progress(now.progress, cx))
                    .child(div().h(px(GAP_PROGRESS_CONTROLS)).flex_shrink_0())
            })
            // 没有曲目时中间留白，但控制按钮照样画出来：灰掉、点不动。
            // 按钮位置固定在卡片底部，不会因为没歌就整块塌下去。
            .when(!loaded, |body| {
                body.child(div().flex_1())
                    .child(div().h(px(GAP_PROGRESS_CONTROLS)).flex_shrink_0())
            })
            .child(self.controls(loaded, now.playing, cx))
            .into_any_element()
    }

    /// 左上角的圆形封面；没有封面时放一个音符占位。
    ///
    /// 设计稿里的封面没有描边，直接坐在蒙版上。
    ///
    /// 圆盘先铺一层不透明底色再叠图：图解码失败时 `Img` 什么都不画，只留底下那层，
    /// 否则会露出下面的蒙版，看着像「圆上又蒙了一层」。
    fn cover(&self, artwork: Option<ImageSource>) -> AnyElement {
        let frame = div()
            .size(px(COVER_SIZE))
            .flex_shrink_0()
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(PLACEHOLDER_BG));
        match artwork {
            Some(source) => frame
                .child(
                    primitives::image(source)
                        .size_full()
                        .rounded_full()
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element(),
            None => frame
                .flex()
                .items_center()
                .justify_center()
                .child(
                    lucide(LucideIcon::Music)
                        .size(px(20.))
                        .text_color(rgba(0xFFFFFFB8)),
                )
                .into_any_element(),
        }
    }

    /// 第一行：当前歌词；没有曲目时是粗体的「没有媒体」。
    fn lyric(&self, now: &BarView) -> AnyElement {
        let (text, selector) = if now.loaded {
            (now.lyric.clone(), "desktop-lyrics-lyric")
        } else {
            ("没有媒体".to_string(), "desktop-lyrics-idle")
        };
        div()
            .debug_selector(move || selector.into())
            .w_full()
            .min_w_0()
            .truncate()
            .h(px(LYRIC_LINE_HEIGHT))
            .text_size(px(LYRIC_SIZE))
            .line_height(px(LYRIC_LINE_HEIGHT))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(0x00FF_FFFF))
            .child(text)
            .into_any_element()
    }

    /// 第二行：《曲名》- 制作人 · 当前时间/总时长；出错时优先说出原因。
    fn subtitle(&self, now: &BarView) -> AnyElement {
        let text = match now.error.as_deref() {
            Some(error) => error.to_string(),
            None => {
                let mut line = format!("《{}》", now.title);
                if !now.subtitle.is_empty() {
                    line.push_str(&format!(" - {}", now.subtitle));
                }
                line.push_str(&format!(" · {}/{}", now.elapsed, now.duration));
                line
            }
        };
        div()
            .debug_selector(|| "desktop-lyrics-subtitle".into())
            .w_full()
            .min_w_0()
            .truncate()
            .h(px(SUBTITLE_LINE_HEIGHT))
            .text_size(px(SUBTITLE_SIZE))
            .line_height(px(SUBTITLE_LINE_HEIGHT))
            .text_color(rgb(SUBTITLE_COLOR))
            .child(text)
            .into_any_element()
    }

    /// 进度线：点任意位置跳到对应时刻。
    fn progress(&self, value: f32, cx: &mut Context<Self>) -> AnyElement {
        let track = self.track.clone();
        let value = value.clamp(0., 1.);
        div()
            .id("desktop-lyrics-progress")
            .debug_selector(|| "desktop-lyrics-progress".into())
            .aria_label("播放进度")
            .w_full()
            .h(px(PROGRESS_HIT_HEIGHT))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_prepaint(move |bounds, _, _| track.set(bounds))
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                let progress = geometry::progress_at(this.track.get(), event.position().x);
                audio::seek_progress(cx, progress);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(PROGRESS_HEIGHT))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(rgb(TRACK_COLOR))
                    .child(
                        div()
                            .h_full()
                            .w(relative(value))
                            .rounded_full()
                            .bg(rgb(0x00FF_FFFF)),
                    ),
            )
            .into_any_element()
    }

    /// 底部三颗按钮：上一曲 / 播放暂停 / 下一曲。
    ///
    /// 没有曲目时三颗都画成灰色禁用态（`enabled == false`）：没有悬停反馈，也不接点击。
    fn controls(&self, loaded: bool, playing: bool, cx: &mut Context<Self>) -> AnyElement {
        div()
            .w_full()
            .flex()
            .justify_center()
            .gap(px(CONTROL_GAP))
            .child(icon_button(
                "desktop-lyrics-prev",
                LucideIcon::ChevronFirst,
                CONTROL_CHEVRON_ICON,
                loaded,
                cx.listener(|_, _: &ClickEvent, _, cx| {
                    audio::prev(cx);
                    // 托盘菜单上有曲目和播放状态，改完推到本轮 effect 之后再重建。
                    cx.defer(|cx| tray_menu::refresh(cx));
                }),
            ))
            .child(icon_button(
                "desktop-lyrics-play",
                if playing {
                    LucideIcon::Pause
                } else {
                    LucideIcon::Play
                },
                CONTROL_TOGGLE_ICON,
                loaded,
                cx.listener(|_, _: &ClickEvent, _, cx| {
                    audio::toggle(cx);
                    cx.defer(|cx| tray_menu::refresh(cx));
                }),
            ))
            .child(icon_button(
                "desktop-lyrics-next",
                LucideIcon::ChevronLast,
                CONTROL_CHEVRON_ICON,
                loaded,
                cx.listener(|_, _: &ClickEvent, _, cx| {
                    audio::next(cx);
                    cx.defer(|cx| tray_menu::refresh(cx));
                }),
            ))
            .into_any_element()
    }
}

impl Render for DesktopLyrics {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let now = audio::bar_view(cx);
        // 缓存里没有会顺手排进后台队列，读回来重绘一次这里就有图了。
        let artwork = now
            .path
            .as_deref()
            .and_then(|path| services::covers::thumb(cx, path));

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme.fonts.body.clone())
            .child(self.card(&theme, &now, artwork, cx))
    }
}

/// 设计稿压在封面上的那层暖灰蒙版：`#8C8484`、55% 不透明（整片，不分上下）。
///
/// 它存在的唯一理由是把整幅铺满的封面色压掉一半，白字才压得住；底下没图时不要画，
/// 否则 55% 的浅灰糊在 `#18181B` 上就是一块没有任何内容的灰色板子。
///
/// 圆角和底图一样自己画：铺满的方块会把卡片四角盖掉。
fn scrim() -> AnyElement {
    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .rounded(px(CARD_RADIUS))
        .bg(rgba(0x8C84_848C))
        .into_any_element()
}

/// 小号图标按钮：32px 点击区、24px 图标，悬停时铺一层很淡的白。
///
/// `enabled == false` 时图标换成 35% 白，去掉悬停底色与手型光标，也不接点击。
fn icon_button(
    id: &'static str,
    icon: LucideIcon,
    size: f32,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let color = if enabled {
        rgb(0x00FF_FFFF)
    } else {
        rgba(CONTROL_DISABLED_COLOR)
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .size(px(CONTROL_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|style| style.bg(rgba(0xFFFFFF1F)))
        })
        .child(lucide(icon).size(px(size)).text_color(color))
        .when(enabled, |el| el.on_click(on_click))
        .into_any_element()
}
