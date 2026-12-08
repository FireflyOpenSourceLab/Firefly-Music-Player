//! 全窗口歌词屏。
//!
//! 从浮动播放栏右侧那颗全屏按钮打开，整块盖住主窗口（连标题栏一起），
//! 只留一条顶部隐形拖动区。版式参考主流音乐播放器的「全屏歌词」：
//!
//! ```text
//! ┌───────────────────────────────────────────────┐
//! │  ┌────────┐                                    │
//! │  │ 封面   │        上一行                      │
//! │  │        │      当前行（加粗）                │  ▣
//! │  └────────┘        下一行                      │  ▣
//! │   曲名  [LOCAL][FLAC][LRC]                     │  ▣
//! │   ♪ 艺术家                                     │  ▣
//! │   ◎ 专辑                                       │
//! │                                                │
//! │ ♡ ♥ 💬 ⤓         ⏮ ⏯ ⏭        0:33 ━━━ -1:53  │
//! └───────────────────────────────────────────────┘
//! ```
//!
//! 配色全部走 shadcn 的中性色 token，不写死色值：浅色是白底黑字、
//! 深色是近黑底白字；背景那层只是把封面压得很淡，当一层色温用。
//!
//! 和欢迎流程（[`crate::pages::oobe`]）一样，这一屏不是独立窗口，
//! 而是主窗口里的一层整屏；区别是它随时可以退出（Esc、右下角按钮）。

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::ElementExt as _;
use gpui_kit::base::motion::{Easing, Keyframe, Keyframes, Timing, animate_keyframes};
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Div, ElementId, FontWeight, Global,
    InteractiveElement as _, IntoElement, MouseButton, ObjectFit, ParentElement as _, Pixels, Rgba,
    Stateful, StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, point,
    prelude::FluentBuilder as _, px, relative,
};

use crate::audio::{self, LyricsView};
use crate::services::covers;
use crate::ui::dialog::{DialogHandle, modal_focus};
use crate::ui::theme::{ThemeMode, UiColors, UiTheme, primitives};

/// 内容块离屏幕边缘的最小留白：窄窗口里居中之后别贴着边。
const CONTENT_EDGE: f32 = 40.;
/// 封面栏与歌词栏之间的间距。
const COLUMN_GAP: f32 = 88.;
/// 竖排图标条的宽度。
const RAIL_WIDTH: f32 = 34.;
/// 竖排图标条离右边缘的距离。
const RAIL_INSET: f32 = 28.;
/// 歌词栏的宽度：太窄歌词频繁被截断，太宽整块就不像「居中」了。
const LYRICS_MIN_WIDTH: f32 = 200.;
const LYRICS_MAX_WIDTH: f32 = 520.;
/// 歌词栏上下各留多少：整列按屏幕高度铺开，只在最外缘留一点呼吸。
///
/// 高度必须显式给：`h_full()` 在「和封面同一行」的 flex 里会被封面栏的高度顶住，
/// 只有中间几行能画出来，剩下的被 `overflow_hidden` 一刀切掉，看着就是「截断」。
const LYRICS_VERTICAL_EDGE: f32 = 40.;
/// 封面的圆角：35px，比卡片那种 16px 明显更圆，是这一屏的「设计感」来源。
const COVER_RADIUS: f32 = 35.;

/// 歌词行高（两行文字之间的基线距离）与字号。
///
/// 行高固定：当前行字号比其它行大一点，如果按字号自动撑高，换行时整块会上下抖。
const LYRIC_LINE: f32 = 52.;
const LYRIC_SIZE: f32 = 23.;
const LYRIC_ACTIVE_SIZE: f32 = 26.;
/// 当前行上下各画多少行：窗口再高也用不上更多，画满整篇反而拖慢每一帧。
const LYRIC_WINDOW: usize = 8;

/// 歌词用的字体族。
///
/// 主题里的 `Geist` 只有拉丁字形，中文靠系统兜底；兜底时请求的字重常常被忽略，
/// 当前行设了 `BOLD` 也粗不起来。点名系统的中文字体，粗体才真的落到粗字面上。
const LYRICS_FONT: &str = if cfg!(target_os = "macos") {
    "PingFang SC"
} else if cfg!(target_os = "windows") {
    "Microsoft YaHei UI"
} else {
    "Noto Sans CJK SC"
};

/// 底栏高度：窗口矮的时候收一点，免得把封面挤扁。
const BOTTOM_BAR_MIN: f32 = 96.;
const BOTTOM_BAR_MAX: f32 = 132.;

/// 顶部隐形拖动区的高度，与主窗口标题栏一致。
const DRAG_STRIP_HEIGHT: f32 = 40.;

/// 歌词滚动动画时长。
const SCROLL_MS: u64 = 460;

/// 全屏按钮的开关。挂在全局，主窗口每帧都从它取状态。
#[derive(Clone)]
struct LyricsScreenHandle(DialogHandle);

impl Global for LyricsScreenHandle {}

/// 取（必要时创建）开关句柄。
fn handle(cx: &mut App) -> DialogHandle {
    if let Some(state) = cx.try_global::<LyricsScreenHandle>() {
        return state.0.clone();
    }
    let handle = DialogHandle::new(false);
    cx.set_global(LyricsScreenHandle(handle.clone()));
    handle
}

/// 打开歌词屏。
pub fn open(window: &mut Window, cx: &mut App) {
    handle(cx).open(window, cx);
}

/// 关掉歌词屏。
pub fn close(window: &mut Window, cx: &mut App) {
    handle(cx).close(window, cx);
}

/// 现在是不是盖着歌词屏。
pub fn is_open(cx: &mut App) -> bool {
    handle(cx).is_open()
}

/// 歌词滚动的状态。
///
/// 换行时整块要往上滑一行。滑的是一个「小数行号」：`from` → `to`，
/// 渲染时按它算出偏移量。动画用关键帧播，id 里带代次，换一行就换一个 id，
/// 动画才会从头再播。
#[derive(Default)]
struct ScrollState {
    /// 当前曲目的标识（路径）：换歌时直接跳过去，不滑。
    track: String,
    /// 动画起点 / 终点的行号。
    from: usize,
    to: usize,
    /// 每换一行自增。
    generation: u64,
}

impl Global for ScrollState {}

impl ScrollState {
    /// 记下这一帧该停在哪一行。
    fn advance(&mut self, track: &str, line: usize) {
        if self.track != track {
            self.track = track.to_string();
            self.from = line;
            self.to = line;
            return;
        }
        if self.to != line {
            self.from = self.to;
            self.to = line;
            self.generation += 1;
        }
    }
}

fn scroll_state(cx: &mut App) -> &mut ScrollState {
    if cx.try_global::<ScrollState>().is_none() {
        cx.set_global(ScrollState::default());
    }
    cx.global_mut::<ScrollState>()
}

/// 进度条轨道的位置（`on_prepaint` 记下来的），把点击位置换算成进度。
#[derive(Clone)]
struct ProgressAnchor(Rc<Cell<Bounds<Pixels>>>);

impl Global for ProgressAnchor {}

fn progress_anchor(cx: &mut App) -> Rc<Cell<Bounds<Pixels>>> {
    if let Some(state) = cx.try_global::<ProgressAnchor>() {
        return state.0.clone();
    }
    let anchor = Rc::new(Cell::new(Bounds::default()));
    cx.set_global(ProgressAnchor(anchor.clone()));
    anchor
}

/// 挂在主窗口最外层的整屏。`Player::render` 每帧都调它，关着时什么也不画。
pub fn screen(window: &mut Window, cx: &mut App) -> AnyElement {
    let handle = handle(cx);
    let open = handle.is_open();
    // 关着也要调一次：`prepare` 负责把焦点还给打开之前的那个控件。
    let focus = modal_focus::prepare("lyrics-screen".into(), open, window, cx);
    if !open {
        return div().into_any_element();
    }

    let theme = UiTheme::read(cx).clone();
    let colors = theme.colors;
    let view = audio::lyrics_view(cx);
    let viewport = window.viewport_size();
    let width = f32::from(viewport.width);
    let height = f32::from(viewport.height);
    // 封面跟着窗口高度走：矮窗口里别把底栏挤出去，高窗口里也别撑成一整面墙。
    let cover = (height * 0.40).clamp(180., 300.);
    let bottom = (height * 0.20).clamp(BOTTOM_BAR_MIN, BOTTOM_BAR_MAX);
    // 歌词栏的宽度决定整块的宽度 —— 它撑满的话「居中」就等于没居中；
    // 但列比文字宽出来的空白同样会把视觉重心拽向左边，所以按最长的一行来取。
    //
    // 这里要两个宽度：`visual` 是文字实际的宽度，拿来算整块的框，居中的是它；
    // `column` 按当前行的字号算，留出放大 13% 的余量，免得最长那句被截掉半截。
    // 列比框宽出来的一小截溢到框外的空白里，不影响观感。
    let longest = view
        .lyrics
        .iter()
        .map(|line| line.text.chars().count() as f32)
        .fold(0., f32::max);
    let available =
        (width - 2. * CONTENT_EDGE - cover - COLUMN_GAP - RAIL_WIDTH).max(LYRICS_MIN_WIDTH);
    let visual = (longest * LYRIC_SIZE)
        .clamp(LYRICS_MIN_WIDTH, LYRICS_MAX_WIDTH)
        .min(available);
    let column = (longest * LYRIC_ACTIVE_SIZE)
        .clamp(LYRICS_MIN_WIDTH, LYRICS_MAX_WIDTH)
        .min(available);
    // 歌词列按整屏高度铺开：不再被左侧封面栏的高度顶住，
    // 上下各留一点呼吸，超出的行由透明度收掉，不会出现硬边。
    let lyrics_height = (height - 2. * LYRICS_VERTICAL_EDGE).max(LYRIC_LINE * 5.);
    let metrics = Metrics {
        cover,
        visual,
        column,
        lyrics_height,
    };

    let scope = modal_focus::ModalFocus::new("lyrics-screen".into());
    let body = div()
        .size_full()
        .child(backdrop(&theme, &view, cx))
        .child(content(&theme, &view, metrics, window, cx))
        .child(bottom_bar(&theme, &view, bottom, cx));

    let root = div()
        .id("lyrics-screen")
        .debug_selector(|| "lyrics-screen".into())
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .flex_col()
        .bg(colors.background)
        .text_color(colors.foreground)
        .font_family(theme.fonts.body.clone())
        .track_focus(&focus)
        .child(scope.boundary(false))
        .child(scope.trap(body, true))
        .child(scope.boundary(true))
        .child(drag_strip(cx));

    // Esc 退出：`on_escape` 给根节点挂上 key context 与 Dismiss 处理器，
    // 焦点在这一屏里的任何位置都能收到。必须挂在 `track_focus` 的同一个节点上，
    // 焦点元素的上下文链里才包含这个 key context。
    primitives::dismiss::on_escape(root, move |window, cx| {
        handle.close(window, cx);
        true
    })
    .into_any_element()
}

/// 背景：当前歌曲封面放大铺满，再盖一层半透明底色当磨砂玻璃。
///
/// gpui 没有元素级的模糊，所以「磨砂」是在封面缓存里先做好的：
/// 缩到 180px 再高斯模糊，铺满整屏只剩一片色雾，看不出封面上的线条。
/// 盖在上面那层雾负责两件事：让底下的色雾更像玻璃，也把文字的对比度兜住。
fn backdrop(theme: &UiTheme, view: &LyricsView, cx: &mut App) -> AnyElement {
    let colors = theme.colors;
    // 玻璃雾的浓度：太低会露出封面的色块，太高就退化成纯色底。
    // 深色主题的近黑底压出来的雾更「重」，白字要够亮就得让雾浓一点。
    let glass = colors.background.opacity(match theme.mode {
        ThemeMode::Light => 0.56,
        ThemeMode::Dark => 0.62,
    });
    let mut layer = div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(colors.background);

    let source = view.path.as_deref().and_then(|path| {
        // 没读过就先排队，这一帧画纯色底，读完自然会重绘。
        covers::request(cx, path);
        covers::frosted(cx, path)
    });
    if let Some(source) = source {
        layer = layer
            .child(
                primitives::image(source)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(div().absolute().inset_0().bg(glass));
    }
    layer.into_any_element()
}

/// 主体：封面 + 歌词整块摆在屏幕正中，右侧图标条单独贴边。
///
/// 整块用绝对定位铺满一屏再居中，而不是占住「底栏以上」那一块 ——
/// 后者会让视觉重心比屏幕中心偏上小半个底栏的高度。
///
/// `visual` 是歌词文字的实际宽度（决定整块的外框，居中按它算），
/// `column` 是歌词栏的宽度（留了当前行放大的余量，可以比外框宽一点）。
/// 一屏的尺寸账。参数太多容易传串，捆成一个结构。
#[derive(Clone, Copy)]
struct Metrics {
    /// 封面边长。
    cover: f32,
    /// 歌词文字的实际宽度：整块的外框按它算，居中按它对齐。
    visual: f32,
    /// 歌词栏的宽度（留了当前行放大的余量）。
    column: f32,
    /// 歌词栏的高度：铺满整屏，不受封面栏约束。
    lyrics_height: f32,
}

fn content(
    theme: &UiTheme,
    view: &LyricsView,
    metrics: Metrics,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Metrics {
        cover,
        visual,
        column,
        lyrics_height,
    } = metrics;
    let block = div()
        .debug_selector(|| "lyrics-block".into())
        .w(px(cover + COLUMN_GAP + visual))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .child(cover_column(theme, view, cover, cx))
        .child(
            lyrics_column(theme, view, lyrics_height, window, cx)
                .w(px(column))
                .flex_shrink_0()
                .ml(px(COLUMN_GAP)),
        );

    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(block)
        // 图标条不参与居中：它属于屏幕边缘的装饰，进到内容块里会把重心带偏。
        .child(
            div()
                .absolute()
                .right(px(RAIL_INSET))
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(right_rail(theme)),
        )
        .into_any_element()
}

/// 左栏：封面、曲名、标签、艺术家 / 专辑。
fn cover_column(theme: &UiTheme, view: &LyricsView, cover: f32, cx: &mut App) -> AnyElement {
    let colors = theme.colors;
    let art = match view
        .path
        .as_deref()
        .and_then(|path| covers::thumb(cx, path))
    {
        Some(source) => div()
            .debug_selector(|| "lyrics-cover".into())
            .size(px(cover))
            .flex_shrink_0()
            .rounded(px(COVER_RADIUS))
            .overflow_hidden()
            .shadow(vec![BoxShadow {
                color: gpui_kit::rgba(0x00_00_00_3D).into(),
                offset: point(px(0.), px(14.)),
                blur_radius: px(38.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(
                primitives::image(source)
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            ),
        None => div()
            .debug_selector(|| "lyrics-cover".into())
            .size(px(cover))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(COVER_RADIUS))
            .bg(colors.muted)
            .border_1()
            .border_color(colors.border)
            .child(
                lucide(LucideIcon::Music2)
                    .size(px(cover * 0.22))
                    .text_color(colors.muted_foreground),
            ),
    };

    let mut column = div()
        .debug_selector(|| "lyrics-cover-column".into())
        .w(px(cover))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .child(art)
        .child(
            div()
                .debug_selector(|| "lyrics-title".into())
                .mt(px(20.))
                .truncate()
                .text_size(px(19.))
                .line_height(px(26.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.foreground)
                .child(view.title.clone()),
        )
        .child(badges(theme, view));

    if !view.artist.is_empty() {
        column = column.child(meta_row(theme, LucideIcon::User, view.artist.clone()));
    }
    if !view.album.is_empty() {
        column = column.child(meta_row(theme, LucideIcon::Disc3, view.album.clone()));
    }
    column.into_any_element()
}

/// 曲名下面的一排小标签：来源、格式、歌词。没有曲目时不画。
fn badges(theme: &UiTheme, view: &LyricsView) -> AnyElement {
    let colors = theme.colors;
    if !view.loaded {
        return div().into_any_element();
    }
    let mut labels = vec!["LOCAL".to_string()];
    if !view.extension.is_empty() {
        labels.push(view.extension.clone());
    }
    if !view.lyrics.is_empty() {
        labels.push("LRC".to_string());
    }

    div()
        .mt(px(10.))
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .children(labels.into_iter().map(|label| {
            div()
                .h(px(18.))
                .flex()
                .items_center()
                .px(px(6.))
                .rounded(px(4.))
                .border_1()
                .border_color(colors.border)
                .text_size(px(9.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.muted_foreground)
                .child(label)
        }))
        .into_any_element()
}

/// 封面下面的一行元信息：图标 + 文字。
fn meta_row(theme: &UiTheme, icon: LucideIcon, text: String) -> AnyElement {
    let colors = theme.colors;
    div()
        .mt(px(10.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            lucide(icon)
                .size(px(13.))
                .flex_shrink_0()
                .text_color(colors.muted_foreground),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(colors.muted_foreground)
                .child(text),
        )
        .into_any_element()
}

/// 歌词栏：整篇一起滚，当前行滚到竖直中线上。
///
/// 不建滚动容器：行号是现成的，直接按「小数行号 × 行高」算偏移量。
/// 换行时这个小数行号从上一行动画到这一行，整篇就一起往上滑 ——
/// 当前行也在那一串字里，跟着一起走，滑到位时正好停在竖直中线上。
///
/// 早先的写法是把当前行从串里摘出来、单独钉在中线，滚动层里只留一个
/// 透明占位。结果中间的歌词一动不动，动的只有上下两截，串到中线还缺一行。
fn lyrics_column(
    theme: &UiTheme,
    view: &LyricsView,
    height: f32,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let colors = theme.colors;
    if view.lyrics.is_empty() {
        return div().h_full().flex().flex_col().justify_center().child(
            div()
                .text_size(px(22.))
                .line_height(px(32.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.muted_foreground)
                .child(if view.loaded {
                    "暂无歌词"
                } else {
                    "还没有在播放"
                }),
        );
    }

    let last = view.lyrics.len() - 1;
    let line = view.line.min(last);
    // 换歌的键用路径：同一首歌重新加载时标题没变，但歌词得从头滚。
    let key = view
        .path
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| view.title.clone());
    scroll_state(cx).advance(&key, line);
    let (from, to, generation) = {
        let state = scroll_state(cx);
        (state.from, state.to, state.generation)
    };

    // 小数行号：动画在跑时从 `from` 滑到 `to`，跑完就停在 `to`。
    let shift = if from == to || theme.motion.reduced {
        to as f32
    } else {
        let frames =
            Keyframes::try_new([Keyframe::new(0., from as f32), Keyframe::new(1., to as f32)])
                .expect("两个端点关键帧总是合法的");
        animate_keyframes(
            ElementId::named_usize("lyrics-scroll", generation as usize),
            &frames,
            Timing::new(Duration::from_millis(SCROLL_MS)).ease(Easing::EaseOut),
            window,
            cx,
        )
        .value
    };

    let start = line.saturating_sub(LYRIC_WINDOW);
    let end = (line + LYRIC_WINDOW + 1).min(view.lyrics.len());
    let rows = (start..end).map(|index| {
        let distance = (index as f32 - shift).abs();
        // 越远越淡。距离 1 以内用更陡的一段，好让刚离开中线的旧行平滑退到「上一行」的亮度：
        // 换行动画里它从 1.0 一路降到 0.62，不会先暗一下再动。
        // 末尾必须落到 0 —— 列表比屏幕高，被裁掉的那一行如果还留着一点灰度，
        // 边缘就会出现一条看得见的「断口」。
        let alpha = if distance <= 1.0 {
            1.0 - distance * 0.38
        } else {
            (0.62 - (distance - 1.0) * 0.16).clamp(0.0, 1.0)
        };
        // 字号跟着「到中线的距离」连续长大：滚到哪儿放多大，不会出现
        // 「字还没到中间就已经放大成 26px」的突兀感。
        let size = LYRIC_SIZE
            + (LYRIC_ACTIVE_SIZE - LYRIC_SIZE) * (1.0 - distance).clamp(0.0, 1.0);
        // 字重没法插值，就绑在位置上：最靠近中线的那一行是粗的。
        let bold = distance < 0.5;
        div()
            .debug_selector(move || format!("lyrics-line-{index}"))
            .h(px(LYRIC_LINE))
            .w_full()
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_size(px(size))
                    .line_height(px(LYRIC_LINE))
                    .font_weight(if bold {
                        FontWeight::BOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(colors.foreground.opacity(alpha))
                    // 当前行在这里挂个记号，测试靠它量中线对不对。
                    .when(index == line, |el| {
                        el.debug_selector(|| "lyrics-active".into())
                    })
                    .child(view.lyrics[index].text.clone()),
            )
    });

    div()
        .debug_selector(|| "lyrics-column".into())
        .relative()
        .h(px(height))
        .overflow_hidden()
        .font_family(LYRICS_FONT)
        // 滚动层：整列挂在竖直中线上，再往上让「小数行号」那么多行。
        // 当前行也是这层里的一行，换行时跟整篇一起滑动，滑完正好落在中线上。
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(relative(0.5))
                .flex()
                .flex_col()
                .mt(px(-(shift * LYRIC_LINE + LYRIC_LINE / 2.)))
                .children(rows),
        )
}

/// 右侧竖排图标条：评论、收藏、倍速、人声。功能还没接，先做样子。
fn right_rail(theme: &UiTheme) -> AnyElement {
    let colors = theme.colors;
    let hover = colors.foreground.opacity(0.08);
    div()
        .w(px(RAIL_WIDTH))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .children(
            [
                (LucideIcon::MessageSquare, "评论"),
                (LucideIcon::ListPlus, "添加到歌单"),
                (LucideIcon::Gauge, "倍速"),
                (LucideIcon::Mic, "人声"),
            ]
            .into_iter()
            .enumerate()
            .map(move |(index, (icon, label))| {
                let id: &'static str = match index {
                    0 => "lyrics.rail.comment",
                    1 => "lyrics.rail.add",
                    2 => "lyrics.rail.speed",
                    _ => "lyrics.rail.mic",
                };
                hit_icon(id, icon, 17., 30., colors.muted_foreground, hover)
                    .aria_label(label)
                    .into_any_element()
            }),
        )
        .into_any_element()
}

/// 底栏：左下操作、中间走带 + 进度、右下工具。
fn bottom_bar(theme: &UiTheme, view: &LyricsView, height: f32, cx: &mut App) -> AnyElement {
    let colors = theme.colors;
    let hover = colors.foreground.opacity(0.08);
    let icon_color = colors.muted_foreground;
    let loaded = view.loaded;
    let playing = view.playing;

    let left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .pb(px(12.))
        .children(
            [
                (LucideIcon::ThumbsUp, "喜欢"),
                (LucideIcon::Heart, "收藏"),
                (LucideIcon::MessageSquare, "评论"),
                (LucideIcon::Download, "下载"),
            ]
            .into_iter()
            .enumerate()
            .map(move |(index, (icon, label))| {
                let id: &'static str = match index {
                    0 => "lyrics.like",
                    1 => "lyrics.heart",
                    2 => "lyrics.comment",
                    _ => "lyrics.download",
                };
                hit_icon(id, icon, 16., 30., icon_color, hover)
                    .aria_label(label)
                    .into_any_element()
            }),
        );

    let transport_color = if loaded {
        colors.foreground
    } else {
        colors.muted_foreground.opacity(0.55)
    };
    let transport = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .child(
            hit_icon(
                "lyrics.queue",
                LucideIcon::ListMusic,
                17.,
                32.,
                icon_color,
                hover,
            )
            .into_any_element(),
        )
        .child(
            hit_icon(
                "lyrics.prev",
                LucideIcon::SkipBack,
                20.,
                36.,
                transport_color,
                hover,
            )
            .when(loaded, |el| el.on_click(|_, _, cx| audio::prev(cx)))
            .into_any_element(),
        )
        .child(
            // 播放键是这一屏唯一一颗实心按钮：shadcn 的 primary / primary-foreground，
            // 浅色下是黑底白图标，深色下反过来。
            div()
                .id("lyrics-play")
                .debug_selector(|| "lyrics-play".into())
                .aria_label("播放 / 暂停")
                .size(px(40.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(colors.primary)
                .cursor_pointer()
                .hover(move |style| style.bg(colors.primary.opacity(0.9)))
                .on_click(|_, _, cx| audio::toggle(cx))
                .child(
                    lucide(if playing {
                        LucideIcon::Pause
                    } else {
                        LucideIcon::Play
                    })
                    .size(px(19.))
                    .text_color(colors.primary_foreground),
                )
                .into_any_element(),
        )
        .child(
            hit_icon(
                "lyrics.next",
                LucideIcon::SkipForward,
                20.,
                36.,
                transport_color,
                hover,
            )
            .when(loaded, |el| el.on_click(|_, _, cx| audio::next(cx)))
            .into_any_element(),
        )
        .child(
            hit_icon(
                "lyrics.repeat",
                LucideIcon::Repeat,
                17.,
                32.,
                if view.repeat.is_on() {
                    colors.foreground
                } else {
                    icon_color
                },
                hover,
            )
            .on_click(|_, _, cx| {
                audio::cycle_repeat(cx);
                // 托盘菜单里有循环状态，重建推到本轮 effect 之后。
                cx.defer(crate::tray_menu::refresh);
            })
            .into_any_element(),
        );

    let right = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(4.))
        .pb(px(12.))
        .child(
            hit_icon("lyrics.mic", LucideIcon::Mic, 16., 30., icon_color, hover)
                .aria_label("伴唱")
                .into_any_element(),
        )
        .child(
            hit_icon(
                "lyrics.volume",
                LucideIcon::Volume2,
                16.,
                30.,
                icon_color,
                hover,
            )
            .aria_label("音量")
            .into_any_element(),
        )
        .child(
            hit_icon(
                "lyrics.exit",
                LucideIcon::Minimize2,
                16.,
                30.,
                icon_color,
                hover,
            )
            .aria_label("退出全屏")
            .on_click(|_, window, cx| close(window, cx))
            .into_any_element(),
        )
        .child(
            hit_icon(
                "lyrics.playlist",
                LucideIcon::Rows3,
                16.,
                30.,
                icon_color,
                hover,
            )
            .aria_label("播放列表")
            .into_any_element(),
        );

    div()
        // 底栏浮在内容之上贴住底边：内容块要相对整屏居中，不能被它挤掉一块。
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .h(px(height))
        .flex()
        .items_end()
        .gap(px(24.))
        .px(px(40.))
        .pb(px(18.))
        .child(left)
        .child(
            div()
                .w(px(440.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .child(transport)
                .child(progress_row(theme, view, cx)),
        )
        .child(right)
        .into_any_element()
}

/// 进度行：已播放时间、轨道、剩余时间。点轨道跳到对应时刻。
fn progress_row(theme: &UiTheme, view: &LyricsView, cx: &mut App) -> AnyElement {
    let colors = theme.colors;
    let anchor = progress_anchor(cx);
    let paint_anchor = anchor.clone();
    let track_color = colors.foreground.opacity(0.16);
    let fill_color = colors.foreground;
    let progress = view.progress.clamp(0., 1.);

    let time = |text: String| {
        div()
            .w(px(40.))
            .flex_shrink_0()
            .text_size(px(11.))
            .line_height(px(16.))
            .text_color(colors.muted_foreground)
            .font_family(theme.fonts.mono.clone())
            .child(text)
    };

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(time(view.elapsed.clone()))
        .child(
            div()
                .id("lyrics-progress")
                .debug_selector(|| "lyrics-progress".into())
                .aria_label("播放进度")
                .h(px(16.))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .cursor_pointer()
                .on_prepaint(move |bounds, _, _| paint_anchor.set(bounds))
                .on_click(move |event: &ClickEvent, _, cx| {
                    let progress = progress_at(&anchor.get(), event.position().x);
                    audio::seek_progress(cx, progress);
                })
                .child(
                    div()
                        .w_full()
                        .h(px(3.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(track_color)
                        .child(
                            div()
                                .h_full()
                                .w(relative(progress))
                                .rounded_full()
                                .bg(fill_color),
                        ),
                ),
        )
        .child(time(view.remaining.clone()).flex().justify_end())
        .into_any_element()
}

/// 顶部隐形拖动区：这一屏把自绘标题栏也盖住了，没它窗口就挪不动。
///
/// macOS 的红绿灯是系统画的，永远在最上层；Windows / Linux 的窗口按钮由我们自绘，
/// 所以这里补一组，样式与主标题栏一致。
fn drag_strip(cx: &mut App) -> AnyElement {
    let is_mac = cx.platform_info().is_mac();
    let theme = UiTheme::read(cx).clone();
    let colors = theme.colors;
    let hover = colors.foreground.opacity(0.08);

    div()
        .id("lyrics-drag")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(DRAG_STRIP_HEIGHT))
        .flex()
        .items_center()
        .justify_end()
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
        .when(!is_mac, |el| {
            el.children([
                window_button(
                    "lyrics.window.minimize",
                    LucideIcon::Minus,
                    false,
                    colors,
                    hover,
                    |window, _| window.minimize_window(),
                ),
                window_button(
                    "lyrics.window.zoom",
                    LucideIcon::Maximize2,
                    false,
                    colors,
                    hover,
                    |window, _| window.zoom_window(),
                ),
                window_button(
                    "lyrics.window.close",
                    LucideIcon::X,
                    true,
                    colors,
                    hover,
                    |_, cx| cx.quit(),
                ),
            ])
        })
        .into_any_element()
}

fn window_button(
    id: &'static str,
    icon: LucideIcon,
    danger: bool,
    colors: UiColors,
    hover: Rgba,
    action: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .h_full()
        .w(px(46.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(colors.muted_foreground)
        // 别让按下按钮冒泡成「拖窗口」。
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .hover(move |style| {
            if danger {
                style
                    .bg(gpui_kit::rgb(0xe81123))
                    .text_color(gpui_kit::rgb(0xffffff))
            } else {
                style.bg(hover).text_color(colors.foreground)
            }
        })
        .on_click(move |_, window, cx| action(window, cx))
        .child(lucide(icon).size(px(14.)))
        .into_any_element()
}

/// 屏幕上的图标按钮：`hit` 见方的圆角热区，悬停叠一层淡色。
fn hit_icon(
    id: &'static str,
    icon: LucideIcon,
    icon_size: f32,
    hit: f32,
    color: Rgba,
    hover: Rgba,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .size(px(hit))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(lucide(icon).size(px(icon_size)).text_color(color))
}

/// 点击位置换算成轨道里的比例。
fn progress_at(track: &Bounds<Pixels>, x: Pixels) -> f32 {
    let width = track.size.width;
    if width <= px(0.) {
        return 0.;
    }
    ((x - track.left()) / width).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, Render, TestAppContext, VisualTestContext, point};

    use super::*;

    /// 主窗口那一层的最小替身：只负责把歌词屏挂上去。
    struct Harness;

    impl Render for Harness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(screen(window, cx))
        }
    }

    /// 造一首有歌词、正在播的歌，再建一个只有歌词屏的窗口。
    fn harness(cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(crate::ui::theme::init);
        cx.update(|cx| {
            let mut now = audio::state(cx);
            now.queue = vec![crate::ui::now_playing::Track::new("/music/天命.flac", "天命")
                .with_artist("大羽动画制作组")
                .with_album("同人 cop")];
            now.index = 0;
            now.position = 62.;
            now.duration = 175.;
            now.playing = true;
            now.lyrics = crate::ui::now_playing::parse_lrc(
                "[00:00.00]破阵鼓\n[00:20.00]催马冲锋登城阙\n[00:40.00]烽火燃\n[00:60.00]遍野哀鸿观巨鹿\n[01:20.00]长歌当哭",
            );
            cx.set_global(now);
        });
        let (_, cx) = cx.add_window_view(|_, _| Harness);
        cx.update(|window, cx| {
            open(window, cx);
            window.draw(cx).clear(cx);
        });
        cx
    }

    /// 这一层要铺满整个窗口：没有边距、没有圆角，就是换了一屏。
    #[gpui_kit::test]
    fn the_lyrics_screen_fills_the_window(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let screen = cx.debug_bounds("lyrics-screen").expect("歌词屏要画出来");
        let viewport = cx.update(|window, _| window.viewport_size());

        assert!(
            (screen.size.width - viewport.width).abs() < px(1.)
                && (screen.size.height - viewport.height).abs() < px(1.),
            "歌词屏应铺满窗口：{:?} / {viewport:?}",
            screen.size
        );
        assert!(
            (screen.origin.x).abs() < px(1.) && (screen.origin.y).abs() < px(1.),
            "歌词屏应从窗口左上角开始：{:?}",
            screen.origin
        );
    }

    /// 封面在左、歌词在右，两者不重叠。
    #[gpui_kit::test]
    fn the_cover_sits_left_of_the_lyrics(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let cover = cx.debug_bounds("lyrics-cover").expect("封面要画出来");
        let line = cx.debug_bounds("lyrics-line-3").expect("当前行要画出来");

        assert!(
            cover.right() < line.left(),
            "封面应在歌词左边：cover={cover:?} line={line:?}"
        );
    }

    /// 封面 + 歌词这一整块摆在屏幕正中：左右两边留白一样宽。
    #[gpui_kit::test]
    fn the_block_sits_in_the_middle_of_the_screen(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let block = cx.debug_bounds("lyrics-block").expect("内容块要画出来");
        let viewport = cx.update(|window, _| window.viewport_size());

        let left = block.left();
        let right = viewport.width - block.right();
        assert!(
            (left - right).abs() < px(2.),
            "左右留白应相等：left={left:?} right={right:?}"
        );
    }

    /// 竖直方向同理：封面那一栏的中心落在屏幕中线上。
    #[gpui_kit::test]
    fn the_cover_column_is_vertically_centered(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let column = cx
            .debug_bounds("lyrics-cover-column")
            .expect("封面栏要画出来");
        let viewport = cx.update(|window, _| window.viewport_size());

        assert!(
            (column.center().y - viewport.height / 2.).abs() < px(2.),
            "封面栏应在屏幕竖直中线上：column={:?} viewport={viewport:?}",
            column.center()
        );
    }

    /// 当前行停在歌词栏的竖直中线上。
    #[gpui_kit::test]
    fn the_current_line_is_vertically_centered(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let line = cx.debug_bounds("lyrics-active").expect("当前行要画出来");
        let column = cx.debug_bounds("lyrics-column").expect("歌词栏要画出来");

        assert!(
            (line.center().y - column.center().y).abs() < px(2.),
            "当前行应停在歌词栏中线：line={:?} column={:?}",
            line.center(),
            column.center()
        );
    }

    /// 换行时当前行跟着歌词串一起往上滚，滚完停在列的中线上。
    ///
    /// 当前行不是另钉在中间的一层：它就在串里，跟着整篇移动，
    /// 只是越靠近中线字号越大、字重越粗。
    #[gpui_kit::test]
    fn the_active_line_scrolls_up_with_the_lyrics(cx: &mut TestAppContext) {
        let cx = harness(cx);
        let column = cx.debug_bounds("lyrics-column").expect("歌词栏要画出来");
        let settled = cx.debug_bounds("lyrics-active").expect("当前行要画出来");
        assert!(
            (settled.center().y - column.center().y).abs() < px(2.),
            "当前行应停在歌词栏中线：active={:?} column={:?}",
            settled.center(),
            column.center()
        );

        // 播到下一行：当前行从下方起步，跟着整列往上走。
        cx.update(|_, cx| {
            let mut now = audio::state(cx);
            now.position = 85.;
            cx.set_global(now);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let first = cx
            .debug_bounds("lyrics-active")
            .expect("换行后当前行要画出来");
        assert!(
            first.top() > settled.top() + px(2.),
            "新行应从下方起步：settled={settled:?} first={first:?}"
        );

        // 把模拟时钟推一段：整列正在往上滑。
        cx.background_executor
            .advance_clock(Duration::from_millis(220));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let moved = cx
            .debug_bounds("lyrics-active")
            .expect("动画中当前行要画出来");
        assert!(
            moved.top() < first.top() - px(1.),
            "动画应把当前行往上推：first={first:?} moved={moved:?}"
        );

        // 动画走完：回到中线。
        cx.background_executor
            .advance_clock(Duration::from_millis(400));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let back = cx
            .debug_bounds("lyrics-active")
            .expect("动画结束当前行要画出来");
        assert!(
            (back.center().y - column.center().y).abs() < px(2.),
            "动画结束后当前行应回到中线：back={back:?} column={column:?}"
        );
    }

    /// 滚动途中，中线上始终有字 —— 串里不空着，不会出现「中间空一格」的洞。
    ///
    /// 换行时旧行正从中间往上走、新行从下面补上来，两行的中心应该在
    /// 中线上下两侧，而不是当场跳过去留下一个空位。
    #[gpui_kit::test]
    fn the_column_stays_filled_while_it_scrolls(cx: &mut TestAppContext) {
        let cx = harness(cx);
        let column = cx.debug_bounds("lyrics-column").expect("歌词栏要画出来");

        cx.update(|_, cx| {
            let mut now = audio::state(cx);
            now.position = 85.;
            cx.set_global(now);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        // 动画推到中段：旧行已经离开中线往上，新行还在中线下方。
        cx.background_executor
            .advance_clock(Duration::from_millis(220));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let old = cx.debug_bounds("lyrics-line-3").expect("旧行还在串里");
        let new = cx.debug_bounds("lyrics-line-4").expect("新行也在串里");

        assert!(
            old.center().y < column.center().y,
            "旧行应已滚到中线之上：old={old:?} column={column:?}"
        );
        assert!(
            new.center().y > column.center().y,
            "新行应还在中线之下：new={new:?} column={column:?}"
        );
        assert!(
            (new.center().y - old.center().y - px(LYRIC_LINE)).abs() < px(1.),
            "相邻两行应始终隔着正好一个行高（串是连续的）：old={old:?} new={new:?}"
        );
    }

    /// 歌词列按整屏高度铺开，不受左边封面栏的高度约束。
    ///
    /// 之前用 `h_full()`，高度被封面栏顶住，只有中间几行能画出来，
    /// 剩下的被 `overflow_hidden` 一刀切掉 —— 看着就像歌词被截断。
    #[gpui_kit::test]
    fn the_lyrics_column_spans_the_screen_height(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let column = cx.debug_bounds("lyrics-column").expect("歌词栏要画出来");
        let cover = cx
            .debug_bounds("lyrics-cover-column")
            .expect("封面栏要画出来");
        let viewport = cx.update(|window, _| window.viewport_size());

        assert!(
            column.size.height > cover.size.height,
            "歌词栏应比封面栏高：column={:?} cover={:?}",
            column.size,
            cover.size
        );
        let expected = (viewport.height - px(2. * LYRICS_VERTICAL_EDGE)).max(px(LYRIC_LINE * 5.));
        assert!(
            (column.size.height - expected).abs() < px(1.),
            "歌词栏应铺满整屏（上下各留 {LYRICS_VERTICAL_EDGE}）：{:?} / {viewport:?}",
            column.size
        );
    }

    /// Esc 退出。
    #[gpui_kit::test]
    fn escape_closes_the_screen(cx: &mut TestAppContext) {
        let cx = harness(cx);
        assert!(cx.update(|_, cx| is_open(cx)), "打开后应在");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!cx.update(|_, cx| is_open(cx)), "Esc 应把歌词屏关掉");
    }

    /// 点进度条：跳到对应比例。
    #[gpui_kit::test]
    fn clicking_the_progress_bar_seeks(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let track = cx.debug_bounds("lyrics-progress").expect("进度条要画出来");
        cx.simulate_click(
            point(track.center().x, track.center().y),
            Default::default(),
        );
        cx.run_until_parked();

        let position = cx.update(|_, cx| audio::state(cx).position);
        assert!(
            (position - 87.5).abs() < 3.,
            "点中点应跳到约一半时长（87.5s），实际 {position}"
        );
    }

    /// 右下角那颗按钮也能退出。
    #[gpui_kit::test]
    fn the_exit_button_closes_the_screen(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let exit = cx.debug_bounds("lyrics.exit").expect("退出按钮要画出来");
        cx.simulate_click(exit.center(), Default::default());
        cx.run_until_parked();

        assert!(!cx.update(|_, cx| is_open(cx)), "点退出应关掉歌词屏");
    }
}
