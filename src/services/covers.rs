//! 封面缓存。
//!
//! 音乐库卡片和浮动播放栏都要显示内嵌封面，但一张图动辄几百 KB：
//! 不能在渲染路径里同步读盘，也不能一次把整个音乐库的图都读进内存。
//!
//! 做法是按需加载 —— 渲染时只查缓存，命中就画，没命中就排进队列并先画占位，
//! 由**唯一一个**后台任务按批次读文件，读回来再重绘。缓存区分三种状态，
//! 所以「查过但没有封面」的歌曲不会每帧重新读一遍。

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::services::tags;

use gpui_kit::{App, Global, Image, ImageFormat, ImageSource};

/// 一批读多少张就回去重绘一次。
const BATCH: usize = 8;
/// 两次重绘之间至少隔这么久：几千首歌时逐张重绘会把界面拖住。
const REPAINT_INTERVAL: Duration = Duration::from_millis(120);
/// 已缓存的图片总字节上限。超过之后只画占位，不再往内存里堆图
/// （无损大图有几 MB 一张，几千首全读进来会吃掉几个 GB）。
const BYTE_BUDGET: usize = 64 * 1024 * 1024;

/// 磨砂版（整屏背景用）的长边像素。
///
/// 这张图会被拉伸到整块窗口，所以既不能太小（不然放大成一格一格的色块），
/// 也不能大（模糊是要在后台算的）。一百八十已经足够铺满 5K 屏。
const FROSTED_EDGE: u32 = 180;
/// 磨砂版的高斯模糊半径：越大越像隔着毛玻璃，越大也越看不出封面的形状。
const FROSTED_SIGMA: f32 = 5.;
/// 磨砂版的饱和度倍数。
///
/// 糊掉之后颜色会互相摊薄，看着像一层灰；提一点饱和，玻璃后面才透得出封面的主色。
const FROSTED_SATURATION: f32 = 1.45;

/// 一首歌的封面状态。
enum Entry {
    /// 排进队列了，还没读回来。
    Pending,
    /// 读完了：`art` 是原图，`frosted` 是缩小 + 模糊过的版本。
    Done {
        art: Option<ImageSource>,
        frosted: Option<ImageSource>,
    },
}

/// 封面缓存的全局状态。
#[derive(Default)]
pub struct Covers {
    entries: HashMap<PathBuf, Entry>,
    queue: VecDeque<PathBuf>,
    /// 后台任务是否在跑：只允许一个，避免几千条请求各开一个任务。
    working: bool,
    /// 已经缓存住的图片字节数，用来守住 [`BYTE_BUDGET`]。
    bytes: usize,
}

impl Global for Covers {}

/// 装好封面缓存；应用启动时调一次。
pub fn init(cx: &mut App) {
    cx.set_global(Covers::default());
}

/// 取已经解好的封面（渲染路径专用：命中不了就返回 `None`，不会等）。
pub fn get(cx: &App, path: &Path) -> Option<ImageSource> {
    match cx.try_global::<Covers>()?.entries.get(path)? {
        Entry::Done {
            art: Some(source), ..
        } => Some(source.clone()),
        _ => None,
    }
}

/// 取磨砂版封面：缩小再模糊过，铺满整屏当背景用。
///
/// 和 [`get`] 一样只查缓存；没命中返回 `None`，界面先画纯色底。
pub fn frosted(cx: &App, path: &Path) -> Option<ImageSource> {
    match cx.try_global::<Covers>()?.entries.get(path)? {
        Entry::Done {
            frosted: Some(source),
            ..
        } => Some(source.clone()),
        _ => None,
    }
}

/// 渲染时用这一个就够：有封面直接给，没查过就顺手排进后台队列。
pub fn thumb(cx: &mut App, path: &Path) -> Option<ImageSource> {
    request(cx, path);
    get(cx, path)
}

/// 请后台读某一首的封面。重复调用只排一次，渲染里可以放心每帧调。
pub fn request(cx: &mut App, path: &Path) {
    if cx.try_global::<Covers>().is_none() {
        return;
    }
    let start = {
        let covers = cx.global_mut::<Covers>();
        if covers.entries.contains_key(path) {
            return;
        }
        covers.entries.insert(path.to_path_buf(), Entry::Pending);
        covers.queue.push_back(path.to_path_buf());
        // 已经有任务在跑的话，它下一批就会把这条捡走。
        let start = !covers.working;
        covers.working = true;
        start
    };
    if start {
        start_worker(cx);
    }
}

/// 忘掉某一首的缓存。封面刚被改写过时调用，下次渲染就会重新读。
pub fn forget(cx: &mut App, path: &Path) {
    if cx.try_global::<Covers>().is_none() {
        return;
    }
    let covers = cx.global_mut::<Covers>();
    // 已经占掉的字节额度不退：图可能还被渲染层引用着，退早了额度就不准了。
    covers.entries.remove(path);
    // 顺手把它从待读队列里摘掉，免得刚写进去的图又被旧内容读一遍。
    covers.queue.retain(|queued| queued != path);
}

/// 起后台任务：循环取一批、读一批、重绘一次，队列空了就退出。
fn start_worker(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut painted = Instant::now() - REPAINT_INTERVAL;
        loop {
            let batch = cx.update(|cx| take_batch(cx));
            if batch.is_empty() {
                // 收尾：最后一批得画上，否则界面会停在占位上。
                cx.refresh();
                return;
            }

            let task = cx
                .background_executor()
                .spawn(async move { read_covers(batch) });
            let results = task.await;
            cx.update(|cx| store(cx, results));
            if painted.elapsed() >= REPAINT_INTERVAL {
                painted = Instant::now();
                cx.refresh();
            }
        }
    })
    .detach();
}

/// 从队列头取一批路径；队列空了顺手把「有任务在跑」的标记落下。
fn take_batch(cx: &mut App) -> Vec<PathBuf> {
    if cx.try_global::<Covers>().is_none() {
        return Vec::new();
    }
    let covers = cx.global_mut::<Covers>();
    let mut batch = Vec::with_capacity(BATCH);
    while batch.len() < BATCH {
        match covers.queue.pop_front() {
            Some(path) => batch.push(path),
            None => break,
        }
    }
    if batch.is_empty() {
        covers.working = false;
    }
    batch
}

/// 后台读完一首歌要交给主线程的东西。
struct Loaded {
    path: PathBuf,
    cover: Option<tags::Cover>,
    /// 磨砂版的编码后字节 + 格式。图片源只能在主线程建，所以先给字节。
    frosted: Option<(ImageFormat, Vec<u8>)>,
}

/// 后台线程：一次读一批文件的内嵌封面（读不到就是 `None`，不算错误）。
///
/// 顺手把磨砂版也做出来：解码 + 缩小 + 模糊都是几十毫秒的活，
/// 放在渲染路径上会卡界面，放在这里正好和读盘一个线程干完。
fn read_covers(paths: Vec<PathBuf>) -> Vec<Loaded> {
    paths
        .into_iter()
        .map(|path| {
            let cover = tags::read_cover(&path);
            let frosted = cover.as_ref().and_then(frosted_bytes);
            Loaded {
                path,
                cover,
                frosted,
            }
        })
        .collect()
}

/// 把封面缩到 [`FROSTED_EDGE`] 再高斯模糊，得到一张「隔着毛玻璃看」的色雾。
fn frosted_bytes(cover: &tags::Cover) -> Option<(ImageFormat, Vec<u8>)> {
    let decoded = image::load_from_memory(&cover.bytes).ok()?;
    let (width, height) = (decoded.width(), decoded.height());
    if width == 0 || height == 0 {
        return None;
    }
    // 等比缩到长边 FROSTED_EDGE：铺满时按 Cover 裁，比例得和原图一致。
    // 本来就比这还小的图不放大，省得把一张小图糊成一片。
    let (target_w, target_h) = if width.max(height) <= FROSTED_EDGE {
        (width, height)
    } else {
        let scale = FROSTED_EDGE as f32 / width.max(height) as f32;
        (
            ((width as f32 * scale).round() as u32).max(1),
            ((height as f32 * scale).round() as u32).max(1),
        )
    };
    let small = decoded.resize_exact(target_w, target_h, image::imageops::FilterType::Triangle);
    let mut small = small.to_rgba8();
    saturate(&mut small, FROSTED_SATURATION);
    let blurred = image::imageops::blur(&small, FROSTED_SIGMA);
    let mut bytes = Vec::new();
    blurred
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .ok()?;
    Some((ImageFormat::Png, bytes))
}

/// 按亮度把颜色朝外推，`factor > 1` 更艳、`< 1` 更灰。
fn saturate(image: &mut image::RgbaImage, factor: f32) {
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let luma = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
        let push = |channel: u8| (luma + (channel as f32 - luma) * factor).clamp(0., 255.) as u8;
        *pixel = image::Rgba([push(r), push(g), push(b), a]);
    }
}

/// 把读回来的结果放进缓存。图片源在这里建：`ImageSource` 不能跨线程。
fn store(cx: &mut App, results: Vec<Loaded>) {
    if cx.try_global::<Covers>().is_none() {
        return;
    }
    let covers = cx.global_mut::<Covers>();
    for Loaded {
        path,
        cover,
        frosted,
    } in results
    {
        let (art, frosted) = match cover {
            Some(cover) => {
                let size = cover.bytes.len();
                if covers.bytes.saturating_add(size) > BYTE_BUDGET {
                    // 额度用完了：画占位，至少不会把内存吃干净。
                    (None, None)
                } else {
                    covers.bytes += size;
                    let art = source_for(&cover);
                    // 磨砂版只有十几 KB，不占额度。
                    let frosted = frosted.map(|(format, bytes)| {
                        ImageSource::from(Arc::new(Image::from_bytes(format, bytes)))
                    });
                    (art, frosted)
                }
            }
            None => (None, None),
        };
        covers.entries.insert(path, Entry::Done { art, frosted });
    }
}

/// 把原始图片字节变成 gpui 能画的图片源。
///
/// MIME 不可信（有的是空串、有的写错），所以先按内容猜一遍，猜不出来再信标签。
fn source_for(cover: &tags::Cover) -> Option<ImageSource> {
    // 只认从字节里嗅出来的真实格式。标签里的 MIME 经常是空的或抄错的
    //（ID3 上尤其常见），拿它兜底会把一堆根本解不了的字节送进渲染层。
    let mime = tags::sniff_cover_mime(&cover.bytes)?;
    let format = ImageFormat::from_mime_type(mime)?;
    Some(ImageSource::from(Arc::new(Image::from_bytes(
        format,
        cover.bytes.clone(),
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::tags::TINY_PNG;

    /// 按内容的 MIME 优先于标签里写的（标签经常是空的或错的）。
    #[test]
    fn the_cover_format_follows_the_content_not_the_label() {
        let cover = tags::Cover {
            bytes: TINY_PNG.to_vec(),
            mime: String::new(),
        };
        assert!(
            source_for(&cover).is_some(),
            "标签没写 MIME 也要能从内容认出 PNG"
        );

        let wrong = tags::Cover {
            bytes: TINY_PNG.to_vec(),
            mime: "image/jpeg".into(),
        };
        assert!(source_for(&wrong).is_some(), "标签写错了也不该挡住显示");

        let junk = tags::Cover {
            bytes: b"not an image".to_vec(),
            mime: "image/png".into(),
        };
        assert!(source_for(&junk).is_none(), "解不了的字节不要送给渲染层");
    }

    /// 磨砂版：长边缩到 [`FROSTED_EDGE`]、比例保住、能重新解回来。
    #[test]
    fn the_frosted_copy_is_shrunk_and_decodable() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(400, 200, image::Rgba([200, 40, 40, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("编码测试图");
        let cover = tags::Cover {
            bytes: png,
            mime: String::new(),
        };

        let (format, bytes) = frosted_bytes(&cover).expect("应能做出磨砂版");
        assert!(
            matches!(format, ImageFormat::Png),
            "磨砂版按 PNG 交给渲染层"
        );

        let decoded = image::load_from_memory(&bytes).expect("磨砂版要能解回来");
        assert_eq!(decoded.width(), FROSTED_EDGE, "长边缩到 FROSTED_EDGE");
        assert_eq!(decoded.height(), FROSTED_EDGE / 2, "比例要保住");
    }

    /// 提饱和不能把中性灰推出色偏。
    #[test]
    fn saturating_leaves_gray_alone() {
        let mut image = image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 128, 255]));
        saturate(&mut image, 2.);
        assert_eq!(image.get_pixel(0, 0).0, [128, 128, 128, 255]);
    }
}
