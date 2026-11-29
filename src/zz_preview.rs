//! 临时脚手架：把桌面歌词卡片离屏渲染成 PPM，用来和设计稿对版式。
//! 只在 `FIREFLY_PREVIEW` 环境变量存在时跑一次，核对完就删。

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_icons::LucideAssetSource;
use gpui_kit::{
    AppContext as _, Bounds, HeadlessAppContext, ParentElement as _, Styled as _, WindowBounds,
    WindowOptions, px, size,
    test::TestWindowExt as _,
};

/// 品红底衬：卡片没盖住的地方会留下品红，用它判断「透明」到底透没透。
struct Backdrop {
    inner: gpui_kit::Entity<crate::pages::desktop_lyrics::DesktopLyrics>,
}

impl gpui_kit::Render for Backdrop {
    fn render(
        &mut self,
        _window: &mut gpui_kit::Window,
        _cx: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
            .size_full()
            .bg(gpui_kit::rgb(0xFF00FF))
            .child(self.inner.clone())
    }
}

pub fn run() {
    if std::env::var("FIREFLY_PREVIEW").as_deref() == Ok("dialog") {
        run_dialog();
        return;
    }
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(LucideAssetSource),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(|cx| {
        cx.text_system()
            .add_fonts(crate::ui::app::bundled_fonts())
            .expect("load fonts");
        crate::ui::theme::init(cx);
    });
    cx.update(crate::services::covers::init);

    // 造一个带封面的 WAV：封面用设计稿里内嵌的那张专辑图，走真实的读标签链路。
    let wav = PathBuf::from(".tmp-shot.wav");
    write_wav(&wav);
    // FIREFLY_PREVIEW_NOCOVER=1：不写封面，用来看「没有底图」时的空卡状态。
    if std::env::var("FIREFLY_PREVIEW_NOCOVER").is_err() {
        let cover_bytes = std::fs::read(".tmp-img1.png").expect("封面素材");
        crate::services::tags::write_all(
            &wav,
            &crate::services::tags::Tags::default(),
            crate::services::tags::CoverChange::Set(&crate::services::tags::Cover {
                bytes: cover_bytes,
                mime: "image/png".into(),
            }),
        )
        .expect("写封面");
    }

    cx.update(|cx| {
        let mut now = crate::audio::state(cx);
        now.queue = vec![
            crate::ui::now_playing::Track::new(wav.clone(), "山鬼").with_artist("Winky诗")
        ];
        now.index = 0;
        now.position = 96.;
        now.duration = 245.;
        now.playing = true;
        now.lyrics = crate::ui::now_playing::parse_lrc("[00:00.00]第一行歌词");
        now.error = None;
        cx.set_global(now);
    });

    // 卡片 356×199 + 四周 12px 投影留边。
    let width = 380.;
    let height = 223.;
    let handle = cx
        .update(|cx| {
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(width), px(height)),
                    ))),
                    focus: false,
                    show: false,
                    // 和真实窗口一致：透明底，卡片外面必须真的是 alpha 0。
                    window_background: gpui_kit::WindowBackgroundAppearance::Transparent,
                    ..Default::default()
                },
                |_, cx| {
                    let inner = cx.new(|_| crate::pages::desktop_lyrics::DesktopLyrics::new());
                    cx.new(|_| Backdrop { inner })
                },
            )
        })
        .unwrap();

    // 第一帧只把封面排进后台队列，跑完任务再画一次才有图。
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();

    let shot = cx.capture_screenshot(handle.into()).expect("离屏渲染");
    let (w, h) = shot.dimensions();
    let raw = shot.into_raw();
    let mut ppm = Vec::with_capacity((w * h * 3) as usize + 32);
    write!(ppm, "P6\n{w} {h}\n255\n").unwrap();
    for pixel in raw.chunks_exact(4) {
        ppm.extend_from_slice(&pixel[..3]);
    }
    std::fs::write(".tmp-shot.ppm", ppm).expect("写 PPM");
    // 单独的 alpha 通道（PGM）：圆角外应该是 0。
    let mut pgm = Vec::with_capacity((w * h) as usize + 32);
    write!(pgm, "P5\n{w} {h}\n255\n").unwrap();
    pgm.extend(raw.chunks_exact(4).map(|pixel| pixel[3]));
    std::fs::write(".tmp-shot-alpha.pgm", pgm).expect("写 alpha");
    eprintln!("wrote .tmp-shot.ppm {w}x{h}");

    let at = |x: u32, y: u32| {
        let i = ((y * u32::from(w) + x) * 4) as usize;
        (raw[i], raw[i + 1], raw[i + 2], raw[i + 3])
    };
    // 卡片在窗口里的位置：12px 投影留边，2x 屏。
    let s = 2u32;
    let (cx0, cy0) = (12 * s, 12 * s);
    let (cw, ch) = (356 * s, 199 * s);
    for (name, x, y) in [
        ("左上角外(28,24)", cx0 + 4, cy0 + 4),
        ("右上角外", cx0 + cw - 5, cy0 + 4),
        ("左下角外", cx0 + 4, cy0 + ch - 5),
        ("右下角外", cx0 + cw - 5, cy0 + ch - 5),
        ("左下角内(圆弧里)", cx0 + 30, cy0 + ch - 12),
        ("右下角内(圆弧里)", cx0 + cw - 31, cy0 + ch - 12),
        ("卡片中心", cx0 + cw / 2, cy0 + ch / 2),
    ] {
        let (r, g, b, _) = at(x, y);
        let leaked = r > 200 && g < 80 && b > 200;
        eprintln!(
            "{name}: rgba={:?} {}",
            (r, g, b, at(x, y).3),
            if leaked { "← 透明（露出品红）" } else { "← 被盖住" }
        );
    }
}

/// 音乐库空状态 + 「添加来源」弹窗的离屏预览。
fn run_dialog() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(LucideAssetSource),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(|cx| {
        cx.text_system()
            .add_fonts(crate::ui::app::bundled_fonts())
            .expect("load fonts");
        crate::ui::theme::init(cx);
    });

    let handle = cx
        .update(|cx| {
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(720.), px(520.)),
                    ))),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                |window, cx| {
                    let dialog = crate::pages::mainwindow::library::add_source_handle(cx);
                    dialog.open(window, cx);
                    cx.new(|_| DialogProbe)
                },
            )
        })
        .unwrap();

    // 入场动画靠时钟推进，headless 下要手动把表拨快。
    for _ in 0..10 {
        cx.background_executor()
            .advance_clock(std::time::Duration::from_millis(40));
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    let shot = cx.capture_screenshot(handle.into()).expect("离屏渲染");
    let (w, h) = shot.dimensions();
    let raw = shot.into_raw();
    let mut ppm = Vec::with_capacity((w * h * 3) as usize + 32);
    write!(ppm, "P6\n{w} {h}\n255\n").unwrap();
    for pixel in raw.chunks_exact(4) {
        ppm.extend_from_slice(&pixel[..3]);
    }
    std::fs::write(".tmp-dialog.ppm", ppm).expect("写 PPM");
    eprintln!("wrote .tmp-dialog.ppm {w}x{h}");
}

/// 音乐库空状态 + 弹窗，按主窗口里的方式叠起来。
struct DialogProbe;

impl gpui_kit::Render for DialogProbe {
    fn render(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
            .size_full()
            .bg(gpui_kit::rgb(0xF7F7F8))
            .child(crate::pages::mainwindow::library::view(cx))
            .child(crate::pages::mainwindow::library::add_source_dialog(
                window, cx,
            ))
    }
}

fn write_wav(path: &std::path::Path) {    const RATE: u32 = 44_100;
    let samples = RATE;
    let data_len = samples * 2;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.extend_from_slice(&vec![0u8; data_len as usize]);
    std::fs::write(path, bytes).expect("写测试音频");
}
