//! 首次启动的欢迎流程（OOBE，out-of-box experience）。
//!
//! 什么时候弹：`Fmp-data`（macOS / Linux）或 `data`（Windows）目录还不存在时 ——
//! 也就是这台机器上第一次跑这个程序。点「开始」之后建目录、关掉这一层，主界面露出来。
//!
//! 它不是独立窗口，也不是弹窗，而是主窗口里的一层**整屏**（[`screen`]）：
//! 没有遮罩、没有圆角、没有边距，直接把整个主窗口换成这一屏；
//! 点哪里、按 Esc 都不会关，只有「开始」能把它送走。
//!
//! 版式：整块卡片底色 + 一圈圈同心圆，正中是巨大的「你好」和一行副标题，
//! 底部一条工具条（左边语言选择、中间开始按钮）。配色全部取 shadcn 的中性色
//! token（`background` / `foreground` / `primary` / `muted_foreground` / `border`），
//! 不写死色值：浅色主题是白底黑字 + 黑色按钮，深色主题是近黑底白字 + 近白按钮。
//! 语言下拉也只是个样子 —— 功能还没接，点了不会有反应。

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, FontWeight, Global, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, StatefulInteractiveElement as _, Styled, Window,
    div, px, relative,
};

use crate::ui::dialog::{DialogHandle, modal_focus};
use crate::ui::theme::{UiColors, UiTheme};

/// 同心圆半径，按「中心到窗口四角的距离」取比例，由内到外。
///
/// 用比例而不是写死像素：这一屏铺满窗口，窗口一放大，固定半径的圆环
/// 就缩在中间一小圈里，四角空荡荡的。最外几圈超出窗口，只剩弧线扫过四角。
const RINGS: [f32; 8] = [0.27, 0.44, 0.63, 0.86, 1.13, 1.44, 1.80, 2.21];
/// 圆环的不透明度：用前景色压到 9%。浅色主题下是几道浅灰细线，
/// 深色主题下是几道极淡的白线 —— 一个值同时伺候两套配色。
const RING_ALPHA: f32 = 0.09;

/// 标题背后那团光。
///
/// gpui 没有径向渐变，用一层大半径的模糊投影来凑：一个圆形元素、本身透明，
/// 只把它的投影糊开，落到屏幕上就是一团边缘化得很开的光。
/// 颜色取前景色、不透明度压得很低：浅色主题下是白纸上的一圈柔光（略深于背景），
/// 深色主题下是黑底上的一圈提亮，两套配色共用同一个值。
const GLOW_RADIUS: f32 = 130.;
const GLOW_BLUR: f32 = 110.;
const GLOW_ALPHA: f32 = 0.07;

/// 大标题的字号与行高。
const TITLE_SIZE: f32 = 88.;
const TITLE_LINE: f32 = 96.;
/// 标题与副标题之间的间距、副标题的行高。
const SUBTITLE_GAP: f32 = 26.;
const SUBTITLE_LINE: f32 = 30.;

/// 底栏高度与左右留白。
const FOOTER_HEIGHT: f32 = 84.;
const FOOTER_PADDING: f32 = 32.;
/// 左下语言块的整体宽度（地球图标 + 下拉框）。右侧留一块同样宽的空白，
/// 中间的「开始」按钮才是真的居中，而不是被左边那块挤偏。
const LANGUAGE_BLOCK_WIDTH: f32 = 196.;

/// 大标题用的字体族。
///
/// 内置的 HarmonyOS Sans 只有拉丁字形（没有汉字），中文一直是系统字体兜底；
/// 兜底时请求的字重往往被忽略，标题就出不来设计稿那种「极粗」的观感。
/// 所以这里点名系统的中文字体，让字重（900）真的落到一个粗字面上。
const TITLE_FONT: &str = if cfg!(target_os = "macos") {
    "PingFang SC"
} else if cfg!(target_os = "windows") {
    "Microsoft YaHei UI"
} else {
    "Noto Sans CJK SC"
};

/// 欢迎弹窗的开关。挂在全局，主窗口 render 每一帧都从它取状态。
#[derive(Clone)]
struct WelcomeHandle(DialogHandle);

impl Global for WelcomeHandle {}

/// 取（必要时创建）弹窗句柄。全局只存一份，重渲染不会丢开关状态。
fn handle(cx: &mut App) -> DialogHandle {
    if let Some(state) = cx.try_global::<WelcomeHandle>() {
        return state.0.clone();
    }
    let handle = DialogHandle::new(false);
    cx.set_global(WelcomeHandle(handle.clone()));
    handle
}

/// 弹出欢迎流程。由 `main` 在首次启动时、主窗口建好之后调用。
pub fn open(window: &mut Window, cx: &mut App) {
    handle(cx).open(window, cx);
}

/// 现在是不是还盖着欢迎流程。
pub fn is_open(cx: &mut App) -> bool {
    handle(cx).is_open()
}

/// 挂在主窗口最外层的整屏。`Player::render` 每帧都调它，关着时什么也不画。
///
/// 这一层铺满整个窗口：不画遮罩、不缩进、不圆角，直接把主界面换成欢迎页。
/// 鼠标事件由 `occlude` 挡住，落不到底下的侧边栏和播放条上；Tab 用
/// [`modal_focus`] 圈在屏内，关掉之后焦点还给原来的控件。
pub fn screen(window: &mut Window, cx: &mut App) -> AnyElement {
    let handle = handle(cx);
    let open = handle.is_open();
    // 关着也要调一次：`prepare` 负责把焦点还给打开之前的那个控件。
    let focus = modal_focus::prepare("oobe-screen".into(), open, window, cx);
    if !open {
        return div().into_any_element();
    }

    let theme = UiTheme::read(cx).clone();
    let colors = theme.colors;
    let scope = modal_focus::ModalFocus::new("oobe-screen".into());
    let viewport = window.viewport_size();
    let width = f32::from(viewport.width);
    let height = f32::from(viewport.height);

    div()
        .id("oobe-screen")
        .debug_selector(|| "oobe-screen".into())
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
        .child(
            scope
                .trap(div().size_full().flex().flex_col(), true)
                .child(stage(&theme, width, height))
                .child(footer(&theme, handle)),
        )
        .child(scope.boundary(true))
        // 顶部一条隐形拖动区：这一屏把自绘标题栏也盖住了，没它窗口就挪不动。
        // 高度与主窗口标题栏一致，双击同样切换最大化。
        .child(
            div()
                .id("oobe-drag")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(crate::TITLEBAR_HEIGHT))
                .on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 {
                        window.titlebar_double_click();
                    } else {
                        window.start_window_move();
                    }
                }),
        )
        .into_any_element()
}

/// 舞台：圆环铺底，正中是标题和副标题。
fn stage(theme: &UiTheme, width: f32, height: f32) -> AnyElement {
    let colors = theme.colors;
    let extent = ring_extent(width, height);
    // 字号也跟着卡片放大一点，上限 1.25 倍：窗口再大，字再大就喧宾夺主了。
    let scale = (extent / 443.).clamp(1., 1.25);
    let (title, title_line) = (TITLE_SIZE * scale, TITLE_LINE * scale);
    let (gap, sub_line) = (SUBTITLE_GAP * scale, SUBTITLE_LINE * scale);
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        // 圆环只在这块里出现，不会越过底栏那条线。
        .overflow_hidden()
        .child(decor(&colors, extent))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                // 副标题挂在标题下面，所以整块要往下让半个副标题的高度：
                // 这样「你好」的中心才正好落在圆环的圆心上（设计稿就是这样）。
                .mt(px((gap + sub_line) / 2.))
                .child(
                    div()
                        .font_family(TITLE_FONT)
                        .text_size(px(title))
                        .line_height(px(title_line))
                        .font_weight(FontWeight::BLACK)
                        .text_color(colors.foreground)
                        .child("你好"),
                )
                .child(
                    div()
                        .mt(px(gap))
                        .line_height(px(sub_line))
                        .text_size(px(20. * scale))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.muted_foreground)
                        .child("欢迎使用 Firefly Music"),
                ),
        )
        .into_any_element()
}

/// 底栏：左语言、中开始、右留白（等宽占位）。
fn footer(theme: &UiTheme, handle: DialogHandle) -> AnyElement {
    let colors = theme.colors;
    div()
        .flex_shrink_0()
        .h(px(FOOTER_HEIGHT))
        .flex()
        .items_center()
        .px(px(FOOTER_PADDING))
        .border_t_1()
        .border_color(colors.border)
        .child(language_picker(&colors))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .justify_center()
                .child(start_button(&colors, handle)),
        )
        .child(div().w(px(LANGUAGE_BLOCK_WIDTH)).flex_shrink_0())
        .into_any_element()
}

/// 圆环的「单位长度」：舞台中心到四角的距离。所有半径都按它取比例。
fn ring_extent(width: f32, height: f32) -> f32 {
    (width * width + height * height).sqrt() / 2.
}

/// 圆环 + 柔光：都绝对定位在舞台正中，不参与文字的排版。
fn decor(colors: &UiColors, extent: f32) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .child(
            // 零尺寸的定位原点：`left/top 50%` 落在舞台中心，
            // 子元素再用负偏移以自己为圆心摊开。
            div()
                .absolute()
                .left(relative(0.5))
                .top(relative(0.5))
                .size(px(0.))
                .child(glow(colors, extent))
                .children(rings(colors, extent)),
        )
        .into_any_element()
}

/// 标题背后的柔光：一个透明的圆，靠它糊开的投影出效果。
fn glow(colors: &UiColors, extent: f32) -> AnyElement {
    // 光斑跟着卡片放大：窗口越大，那团光也该越铺得开，否则标题周围会显得空。
    let scale = (extent / 443.).clamp(1., 2.);
    let radius = GLOW_RADIUS * scale;
    div()
        .absolute()
        .left(px(-radius))
        .top(px(-radius))
        .size(px(radius * 2.))
        .rounded_full()
        .shadow(vec![BoxShadow {
            color: colors.foreground.opacity(GLOW_ALPHA).into(),
            offset: Default::default(),
            blur_radius: px(GLOW_BLUR * scale),
            spread_radius: px(0.),
            inset: false,
        }])
        .into_any_element()
}

/// 同心圆：只有描边，没有填充。
fn rings(colors: &UiColors, extent: f32) -> Vec<AnyElement> {
    let line = colors.foreground.opacity(RING_ALPHA);
    RINGS
        .iter()
        .map(|ratio| {
            let radius = extent * ratio;
            div()
                .absolute()
                .left(px(-radius))
                .top(px(-radius))
                .size(px(radius * 2.))
                .rounded_full()
                // 2px：1px 在 2x 屏上太细，几圈叠起来像扫描线；加粗到 2px 才像「圆」。
                .border_2()
                .border_color(line)
                .into_any_element()
        })
        .collect()
}

/// 语言选择：画一个下拉框。功能还没接，故意不做点击与悬停。
fn language_picker(colors: &UiColors) -> AnyElement {
    div()
        .w(px(LANGUAGE_BLOCK_WIDTH))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            lucide(LucideIcon::Globe)
                .size(px(18.))
                .text_color(colors.muted_foreground),
        )
        .child(
            div()
                .debug_selector(|| "oobe-language".into())
                .h(px(40.))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .px(px(14.))
                .rounded(px(8.))
                .border_1()
                .border_color(colors.input)
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(colors.foreground)
                        .child("简体中文"),
                )
                .child(
                    lucide(LucideIcon::ChevronDown)
                        .size(px(14.))
                        .text_color(colors.muted_foreground),
                ),
        )
        .into_any_element()
}

/// 底栏正中的开始按钮：点一下就算「配置完成」，关掉这层，主界面露出来。
fn start_button(colors: &UiColors, handle: DialogHandle) -> AnyElement {
    div()
        .id("oobe-start")
        .debug_selector(|| "oobe-start".into())
        .aria_label("开始")
        .w(px(180.))
        .h(px(44.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .bg(colors.primary)
        .text_color(colors.primary_foreground)
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        // shadcn 的 hover 是 `primary/90`：往背景里让一成，浅色变浅、深色变深。
        .hover(|style| style.bg(colors.primary.opacity(0.9)))
        .on_click(move |_: &ClickEvent, window, cx| {
            // 先把 data 目录落下来：用户点「开始」的这一刻就算「初始化完成」了，
            // 下次启动不会再被当成第一次跑。
            if let Err(error) = crate::services::config::ensure_data_dir() {
                eprintln!("创建数据目录失败：{error}");
            }
            handle.close(window, cx);
        })
        .child("开始")
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, Render, TestAppContext, VisualTestContext, point};

    use super::*;

    /// 主窗口那一层的最小替身：只负责把欢迎整屏挂上去。
    struct Harness;

    impl Render for Harness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(screen(window, cx))
        }
    }

    /// 建一个只有欢迎整屏的窗口，并把它打开。
    fn harness(cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(crate::ui::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Harness);
        cx.update(|window, cx| {
            open(window, cx);
            window.draw(cx).clear(cx);
        });
        cx
    }

    /// 这一层要铺满整个窗口：没有边距、没有圆角，就是换了一屏。
    #[gpui_kit::test]
    fn the_welcome_screen_fills_the_window(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let screen = cx.debug_bounds("oobe-screen").expect("整屏要画出来");
        let viewport = cx.update(|window, _| window.viewport_size());

        assert!(
            (screen.size.width - viewport.width).abs() < px(1.)
                && (screen.size.height - viewport.height).abs() < px(1.),
            "整屏应铺满窗口：{:?} / {viewport:?}",
            screen.size
        );
        assert!(
            (screen.origin.x).abs() < px(1.) && (screen.origin.y).abs() < px(1.),
            "整屏应从窗口左上角开始：{:?}",
            screen.origin
        );
    }

    /// 三个控件都画出来了，而且位置对：语言在左下角、开始按钮在底栏正中。
    #[gpui_kit::test]
    fn the_welcome_screen_centers_its_parts(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let start = cx.debug_bounds("oobe-start").expect("开始按钮要画出来");
        let language = cx.debug_bounds("oobe-language").expect("语言下拉要画出来");
        let viewport = cx.update(|window, _| window.viewport_size());

        // 整屏铺满窗口：按钮中心也落在窗口中线上。
        let center = start.center().x;
        assert!(
            (center - viewport.width / 2.).abs() < px(1.),
            "开始按钮应水平居中：{center:?} / {:?}",
            viewport.width / 2.
        );
        // 语言块在按钮左边，两者在同一行。
        assert!(
            language.left() < start.left(),
            "语言下拉应在按钮左边：{:?} / {:?}",
            language.left(),
            start.left()
        );
        assert!(
            (language.center().y - start.center().y).abs() < px(1.),
            "语言下拉与按钮在同一行"
        );
    }

    /// 点哪儿、按 Esc 都不会关：这屏是给用户确认用的，误触不能跳过。
    #[gpui_kit::test]
    fn the_welcome_screen_cannot_be_dismissed(cx: &mut TestAppContext) {
        let cx = harness(cx);

        // 点空白处（避开顶部那条拖动区，测试窗口没实现拖动）。
        cx.simulate_click(point(px(6.), px(120.)), Default::default());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| is_open(cx)), "点空白处不该把欢迎流程关掉");

        // Esc / Cancel 没有接收者，同样关不掉。
        cx.update(|window, cx| {
            window.dispatch_action(Box::new(gpui_kit::base::actions::Cancel), cx);
        });
        cx.run_until_parked();
        assert!(cx.update(|_, cx| is_open(cx)), "Esc 不该把欢迎流程关掉");
    }

    /// 点「开始」：data 目录落下来、弹窗关掉。
    #[gpui_kit::test]
    fn start_creates_the_data_dir_and_closes(cx: &mut TestAppContext) {
        let cx = harness(cx);

        let start = cx.debug_bounds("oobe-start").expect("开始按钮要画出来");
        cx.simulate_click(start.center(), Default::default());
        cx.run_until_parked();

        assert!(
            !cx.update(|_, cx| is_open(cx)),
            "点「开始」之后这一层该收起来"
        );
        assert!(
            crate::services::config::data_dir().exists(),
            "点「开始」的这一刻 data 目录就该在，否则下次启动又被当成首次运行"
        );
    }
}
