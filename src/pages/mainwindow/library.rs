//! 音乐库。
//!
//! 页面结构：左上角标题「音乐库」，下面是内容区。
//!
//! - 没有添加文件夹时：空状态占位（「还没有音乐哦」+「添加文件夹」按钮）。
//! - 添加后有左右两栏：左栏切换文件夹，右栏列出该文件夹里识别到的音频文件。
//!
//! 扫描在后台线程做（`cx.background_executor`），用 `generation` 代次丢弃过期结果，
//! 避免切文件夹时慢扫描把旧结果写回来。

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use crate::{
    audio,
    services::covers,
    ui::{
        assets::OSU_ICON,
        button::{Button, ButtonSize, ButtonVariant},
        connect_to_webdav::{self, Outcome, Poll},
        dialog::{
            DialogHandle, dialog_description, dialog_footer, dialog_popup, dialog_title,
            dialog_with,
        },
        menu::{Menu, MenuItem, MenuState},
        now_playing::Track,
        theme::{UiTheme, primitives},
    },
};
use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Entity, FontWeight, Global,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, PathPromptOptions, Rgba,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div,
    prelude::FluentBuilder as _, px, svg,
};

/// 页头与内容区的左右留白。
const PAGE_PADDING_X: f32 = 32.;
/// 底部要给浮动播放栏（70px 高 + 12px 间距）让出的高度。
const BOTTOM_CLEARANCE: f32 = 100.;
/// 左栏（文件夹列表）宽度。
const FOLDER_PANE_WIDTH: f32 = 208.;
/// 文件夹行的行高。
const FOLDER_ROW_HEIGHT: f32 = 34.;
/// 歌曲卡片的行高。
const TRACK_ROW_HEIGHT: f32 = 64.;
/// 歌曲卡片的圆角。
const TRACK_CARD_RADIUS: f32 = 35.;
/// 卡片内左右留白与列间距。
const TRACK_CARD_PADDING: f32 = 16.;
const TRACK_COLUMN_GAP: f32 = 12.;
/// 卡片最左侧的圆形播放按钮直径。
const TRACK_PLAY_SIZE: f32 = 28.;
/// 封面缩略图边长；圆角取 `primitives::COVER_RADIUS`（与浮动播放栏统一的 20px）。
const TRACK_COVER_SIZE: f32 = 40.;
/// 右对齐的固定列宽：专辑 / 操作（收藏）/ 时长 / 大小。
const COL_ALBUM: f32 = 220.;
const COL_ACTION: f32 = 56.;
const COL_DURATION: f32 = 64.;
const COL_SIZE: f32 = 80.;
/// 表头行高。
const TRACK_HEADER_HEIGHT: f32 = 28.;
/// 单次扫描最多收这么多首，防止误选整个磁盘目录时卡死内存。
const MAX_TRACKS: usize = 5000;
/// 递归扫描的最大深度。
const MAX_DEPTH: usize = 8;

/// 识别为音乐的扩展名（小写）。
const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "aiff", "aif", "ape", "wma",
];

/// 扫描到的一首音频文件。
#[derive(Clone, Debug, PartialEq)]
pub struct AudioFile {
    /// 文件完整路径。
    pub path: PathBuf,
    /// 展示用标题（文件名去掉扩展名；`艺人 - 曲名` 形式会拆开）。
    pub title: String,
    /// 艺人：优先取文件标签，没有才从文件名推断。
    pub artist: Option<String>,
    /// 专辑：只有文件标签里带了的才有。
    pub album: Option<String>,
    /// 小写扩展名。
    pub extension: String,
    /// 文件大小（字节）。
    pub size: u64,
}

/// 音乐库状态，存在全局里供无状态的页面函数读取。
#[derive(Clone, Debug, Default)]
pub struct LibraryState {
    /// 用户添加的文件夹，按添加顺序去重。
    pub folders: Vec<PathBuf>,
    /// 左栏当前选中的文件夹下标。
    pub selected: usize,
    /// 选中文件夹里扫描到的音频文件。
    pub files: Vec<AudioFile>,
    /// 每张歌曲卡片各自的右键菜单状态，与 `files` 同序。
    pub menus: Vec<Entity<MenuState>>,
    /// 左栏每个文件夹的右键菜单状态，与 `folders` 同序。
    pub folder_menus: Vec<Entity<MenuState>>,
    /// 是否正在扫描。
    pub scanning: bool,
    /// 扫描代次：每次换文件夹 / 追加文件夹都 +1，旧扫描结果据此丢弃。
    pub generation: u64,
}

impl Global for LibraryState {}

impl LibraryState {
    /// 当前选中的文件夹。
    fn current(&self) -> Option<&Path> {
        self.folders.get(self.selected).map(PathBuf::as_path)
    }
}

/// 读取一份状态快照；没初始化过就是空的。
pub(crate) fn state(cx: &App) -> LibraryState {
    cx.try_global::<LibraryState>().cloned().unwrap_or_default()
}

/// 改全局状态：先取快照，改完写回，省得外面到处 `set_global`。
fn update(cx: &mut App, f: impl FnOnce(&mut LibraryState)) {
    let mut next = state(cx);
    f(&mut next);
    cx.set_global(next);
}

/// 渲染音乐库页。
pub fn view(cx: &mut App) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    // 「添加来源」弹窗的句柄在这里落定：页面是无状态的，句柄只能挂在全局。
    let _ = add_source_handle(cx);
    let mut current = state(cx);
    // 文件夹是运行时增删的：数量对不上就整体重建右键菜单（下标会挪位，不能增量补）。
    if current.folder_menus.len() != current.folders.len() {
        rebuild_folder_menus(cx);
        current = state(cx);
    }
    let state = current;
    // 播放状态用来在列表里标出「正在放的那首」。
    let now = audio::list_mark(cx);

    let mut root = div()
        .size_full()
        .flex()
        .flex_col()
        .text_color(theme.colors.foreground)
        .font_family(theme.fonts.body.clone())
        .child(header(&theme, &state));

    if state.folders.is_empty() {
        root = root.child(empty_state(&theme));
    } else {
        root = root.child(library_body(&state, &theme, &now, cx));
    }

    root.into_any_element()
}

/// 页头：左上角的页面标题，右侧显示文件夹数量。
fn header(theme: &UiTheme, state: &LibraryState) -> AnyElement {
    let mut header = div()
        .flex_shrink_0()
        .px(px(PAGE_PADDING_X))
        .pt(px(26.))
        .pb(px(18.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("音乐库"),
        );

    if !state.folders.is_empty() {
        header = header.child(
            div()
                .text_size(theme.text(12.))
                .text_color(theme.colors.muted_foreground)
                .child(format!("{} 个文件夹", state.folders.len())),
        );
    }

    header.into_any_element()
}

/// 空状态：图标 + 「还没有音乐哦」+ 说明 + 「添加文件夹」按钮。
fn empty_state(theme: &UiTheme) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        // 视觉重心略微上移，避免被底部浮动栏压得偏下。
        .pb(px(BOTTOM_CLEARANCE))
        .child(
            div()
                .size(px(64.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.colors.muted)
                .child(
                    lucide(LucideIcon::Music)
                        .size(px(28.))
                        .text_color(theme.colors.muted_foreground),
                ),
        )
        .child(
            div()
                .mt(px(6.))
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("还没有音乐哦"),
        )
        .child(
            div()
                .max_w(px(360.))
                .text_center()
                .text_size(theme.text(13.))
                .text_color(theme.colors.muted_foreground)
                .child("添加一个存放歌曲的文件夹，里面的音乐会被整理进音乐库。"),
        )
        .child(div().mt(px(10.)).child(add_folder_button(theme)))
        .into_any_element()
}

/// 主操作按钮：打开「添加来源」弹窗。
fn add_folder_button(theme: &UiTheme) -> AnyElement {
    let content = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            lucide(LucideIcon::FolderPlus)
                .size(px(15.))
                .text_color(theme.colors.primary_foreground),
        )
        .child(
            div()
                .text_size(theme.text(13.))
                .font_weight(FontWeight::MEDIUM)
                .child("添加文件夹"),
        );

    div()
        .debug_selector(|| "library-add-folder".into())
        .child(
            Button::new("library-add-folder")
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Default)
                .aria_label("添加文件夹")
                .child(content)
                .on_click(|_, window, cx| open_add_source_dialog(window, cx)),
        )
        .into_any_element()
}

/// 已有文件夹时的主体：左栏文件夹切换 + 右栏歌曲列表。
fn library_body(
    state: &LibraryState,
    theme: &UiTheme,
    now: &audio::ListMark,
    cx: &mut App,
) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .px(px(PAGE_PADDING_X))
        .pb(px(BOTTOM_CLEARANCE))
        .flex()
        .gap(px(18.))
        .child(folder_pane(state, theme))
        .child(track_pane(state, theme, now, cx))
        .into_any_element()
}

/// 左栏：文件夹列表，顶部是「文件夹」标题 + 添加入口。
fn folder_pane(state: &LibraryState, theme: &UiTheme) -> AnyElement {
    let rows: Vec<AnyElement> = state
        .folders
        .iter()
        .enumerate()
        .map(|(index, path)| {
            folder_row(
                index,
                path,
                state.selected,
                state.folder_menus.get(index),
                theme,
            )
        })
        .collect();

    div()
        .w(px(FOLDER_PANE_WIDTH))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex_shrink_0()
                .h(px(28.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(theme.text(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.colors.muted_foreground)
                        .child("文件夹"),
                )
                .child(add_folder_icon_button(theme)),
        )
        .child(
            div()
                .id("library-folder-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(rows),
        )
        .into_any_element()
}

/// 单个文件夹条目：图标 + 名称，选中项用浅底高亮；整行是右键菜单区域。
fn folder_row(
    index: usize,
    path: &Path,
    selected: usize,
    menu: Option<&Entity<MenuState>>,
    theme: &UiTheme,
) -> AnyElement {
    let is_selected = index == selected;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    // 图标与文字同色：选中时亮一档，未选中是次要色。
    let tint = if is_selected {
        theme.colors.foreground
    } else {
        theme.colors.muted_foreground
    };

    let row = div()
        .id(("library-folder", index))
        .h(px(FOLDER_ROW_HEIGHT))
        .flex_shrink_0()
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(theme.radius.sm)
        .cursor_pointer()
        .text_color(tint)
        .when(is_selected, |el| el.bg(theme.colors.muted))
        .when(!is_selected, |el| {
            el.hover(|style| {
                style
                    .bg(theme.colors.muted)
                    .text_color(theme.colors.foreground)
            })
        })
        // 固定宽度的图标位：图标列和文字列各自对齐，长名字也挤不歪图标。
        .child(
            div()
                .size(px(18.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    lucide(if is_selected {
                        LucideIcon::FolderOpen
                    } else {
                        LucideIcon::Folder
                    })
                    .size(px(15.))
                    // 图标不吃继承色，得自己写一遍。
                    .text_color(tint),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(theme.text(13.))
                .text_color(tint)
                .child(name),
        )
        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| select_folder(cx, index));

    match menu {
        Some(menu) => Menu::new(menu, "文件夹操作")
            .context_area(row)
            .into_any_element(),
        None => row.into_any_element(),
    }
}

/// 文件夹的右键提示词：不同平台的文件管理器叫法不一样。
const REVEAL_FOLDER_LABEL: &str = {
    if cfg!(target_os = "macos") {
        "在访达中显示此文件夹"
    } else if cfg!(target_os = "windows") {
        "在文件资源管理器中显示此文件夹"
    } else {
        "在文件管理器中显示此文件夹"
    }
};

/// 操作条按钮高度：`ButtonSize::Sm` 是 28px，这里再加 4px，
/// 让操作条和下面列表的间距看起来不那么挤。
const TOOLBAR_BUTTON_HEIGHT: f32 = 32.0;

/// 操作条上的按钮文案：比右键菜单短，不带「此文件夹」。
const REVEAL_LIBRARY_LABEL: &str = {
    if cfg!(target_os = "macos") {
        "在访达中显示"
    } else if cfg!(target_os = "windows") {
        "在文件资源管理器中显示"
    } else {
        "在文件管理器中显示"
    }
};

/// 左栏文件夹的右键菜单：切换到此文件夹 / 在系统文件管理器里显示 / 取消挂载。
fn folder_menu_items(index: usize, path: &Path) -> Vec<MenuItem> {
    let reveal = path.to_path_buf();
    vec![
        MenuItem::new("folder-switch", "切换到此文件夹")
            .icon(LucideIcon::FolderOpen)
            .on_click(move |_, _, cx| select_folder(cx, index)),
        MenuItem::new("folder-reveal", REVEAL_FOLDER_LABEL)
            .icon(LucideIcon::ExternalLink)
            .on_click(move |_, _, _| reveal_folder_in_file_manager(&reveal)),
        MenuItem::separator(),
        MenuItem::new("folder-unmount", "取消挂载此文件夹")
            .icon(LucideIcon::Unplug)
            .on_click(move |_, _, cx| unmount_folder(cx, index)),
    ]
}

/// 重建左栏每个文件夹的右键菜单。
///
/// 菜单项的回调捕获的是文件夹下标，增删文件夹之后下标会整体挪位，
/// 所以不能「缺几个补几个」，只能整体重建。
fn rebuild_folder_menus(cx: &mut App) {
    let mut next = state(cx);
    let menus = next
        .folders
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let items = folder_menu_items(index, path);
            cx.new(|cx| MenuState::new(items, cx))
        })
        .collect();
    next.folder_menus = menus;
    cx.set_global(next);
}

/// 左栏标题行右侧的小图标按钮：添加文件夹。
fn add_folder_icon_button(theme: &UiTheme) -> AnyElement {
    div()
        .id("library-add-folder-mini")
        .debug_selector(|| "library-add-folder-mini".into())
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.radius.sm)
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.muted))
        .child(
            lucide(LucideIcon::FolderPlus)
                .size(px(14.))
                .text_color(theme.colors.muted_foreground),
        )
        .on_click(|_: &ClickEvent, window: &mut Window, cx: &mut App| {
            open_add_source_dialog(window, cx);
        })
        .into_any_element()
}

/// 右栏：标题（文件夹名 + 数量）+ 歌曲列表。
fn track_pane(
    state: &LibraryState,
    theme: &UiTheme,
    now: &audio::ListMark,
    cx: &mut App,
) -> AnyElement {
    let folder_name = state
        .current()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "音乐库".to_string());

    let mut count = format!("{} 首", state.files.len());
    if state.scanning {
        count.push_str(" · 扫描中…");
    }

    let body = if state.files.is_empty() {
        let hint = if state.scanning {
            "正在扫描这个文件夹…"
        } else {
            "这个文件夹里还没有识别到音乐（mp3 / wav / flac / m4a 等）"
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(theme.text(13.))
            .text_color(theme.colors.muted_foreground)
            .child(hint)
            .into_any_element()
    } else {
        let rows: Vec<AnyElement> = state
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| track_row(index, file, state.menus.get(index), theme, now, cx))
            .collect();
        div()
            .id("library-track-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            // 卡片之间有缝，圆角边框才不会连成一条。
            .gap(px(6.))
            .pb(px(6.))
            .children(rows)
            .into_any_element()
    };

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_shrink_0()
                .h(px(28.))
                .pb(px(6.))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme.text(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(folder_name),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .pl(px(12.))
                        .text_size(theme.text(11.))
                        .text_color(theme.colors.muted_foreground)
                        .child(count),
                ),
        )
        .child(track_toolbar(state, theme))
        .child(track_header(theme))
        .child(body)
        .into_any_element()
}

/// 列表上方的操作条：全部播放 / 新建歌单 + 批量管理 / 在系统文件管理器里显示。
///
/// 「新建歌单」「批量管理」背后的功能还没做，这里先禁用，避免点下去没反应。
fn track_toolbar(state: &LibraryState, theme: &UiTheme) -> AnyElement {
    let has_files = !state.files.is_empty();
    let folder = state.current().map(Path::to_path_buf);

    let play_all = Button::new("library-play-all")
        .variant(ButtonVariant::Default)
        .size(ButtonSize::Sm)
        .h(px(TOOLBAR_BUTTON_HEIGHT))
        .aria_label("全部播放（按顺序）")
        .disabled(!has_files)
        .on_click(|_, _, cx| play_all(cx))
        .child(toolbar_content(
            LucideIcon::Play,
            "全部播放（按顺序）",
            theme.colors.primary_foreground,
        ));

    // 两颗连在一起的按钮：外角保留圆角，相邻的两个角压平、右边框去掉，
    // 让中间只剩一条 1px 分隔线。
    let new_playlist = Button::new("library-new-playlist")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .h(px(TOOLBAR_BUTTON_HEIGHT))
        .aria_label("新建歌单")
        .disabled(true)
        .rounded_tr(px(0.))
        .rounded_br(px(0.))
        .border_r(px(0.))
        .child(toolbar_content(
            LucideIcon::ListPlus,
            "新建歌单",
            theme.colors.foreground,
        ));
    let batch_manage = Button::new("library-batch-manage")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .h(px(TOOLBAR_BUTTON_HEIGHT))
        .aria_label("批量管理")
        .disabled(true)
        .rounded_tl(px(0.))
        .rounded_bl(px(0.))
        .child(toolbar_content(
            LucideIcon::ListChecks,
            "批量管理",
            theme.colors.foreground,
        ));

    let reveal = Button::new("library-reveal")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .h(px(TOOLBAR_BUTTON_HEIGHT))
        .aria_label(REVEAL_LIBRARY_LABEL)
        .disabled(folder.is_none())
        .on_click(move |_, _, _| {
            if let Some(path) = folder.as_deref() {
                reveal_folder_in_file_manager(path);
            }
        })
        .child(toolbar_content(
            LucideIcon::FolderOpen,
            REVEAL_LIBRARY_LABEL,
            theme.colors.foreground,
        ));

    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .pb(px(10.))
        .child(
            div()
                .debug_selector(|| "library-play-all".into())
                .child(play_all),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(
                    div()
                        .debug_selector(|| "library-new-playlist".into())
                        .child(new_playlist),
                )
                .child(
                    div()
                        .debug_selector(|| "library-batch-manage".into())
                        .child(batch_manage),
                ),
        )
        .child(
            div()
                .debug_selector(|| "library-reveal".into())
                .child(reveal),
        )
        .into_any_element()
}

/// 操作条按钮里的「图标 + 文案」。
fn toolbar_content(icon: LucideIcon, label: &'static str, color: Rgba) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(lucide(icon).size(px(15.)).text_color(color))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .into_any_element()
}

/// 列表表头：`# / 标题 / 专辑 / 操作 / 时长 / 大小`，列宽与卡片内一致。
fn track_header(theme: &UiTheme) -> AnyElement {
    let label = |text: &'static str| {
        div()
            .text_size(px(11.))
            .text_color(theme.colors.muted_foreground)
            .child(text)
    };

    div()
        .flex_shrink_0()
        .h(px(TRACK_HEADER_HEIGHT))
        .px(px(TRACK_CARD_PADDING))
        .flex()
        .items_center()
        .gap(px(TRACK_COLUMN_GAP))
        .child(
            div()
                .w(px(TRACK_PLAY_SIZE))
                .flex_shrink_0()
                .child(label("#")),
        )
        .child(
            div()
                .w(px(TRACK_COVER_SIZE))
                .flex_shrink_0()
                .child(label("标题")),
        )
        .child(div().flex_1().min_w_0())
        .child(div().w(px(COL_ALBUM)).flex_shrink_0().child(label("专辑")))
        .child(
            div()
                .w(px(COL_ACTION))
                .flex_shrink_0()
                .text_center()
                .child(label("操作")),
        )
        .child(
            div()
                .w(px(COL_DURATION))
                .flex_shrink_0()
                .text_right()
                .child(label("时长")),
        )
        .child(
            div()
                .w(px(COL_SIZE))
                .flex_shrink_0()
                .text_right()
                .child(label("大小")),
        )
        .into_any_element()
}

/// 单首歌曲：卡片形态（播放按钮 + 封面 + 标题/艺人 + 专辑 + 收藏 + 时长 + 大小），
/// 整张卡片是一个右键菜单区域。
fn track_row(
    index: usize,
    file: &AudioFile,
    menu: Option<&Entity<MenuState>>,
    theme: &UiTheme,
    now: &audio::ListMark,
    cx: &mut App,
) -> AnyElement {
    let artist = file
        .artist
        .clone()
        .unwrap_or_else(|| "未知艺术家".to_string());
    let badge = file.extension.to_uppercase();
    // 这一首是不是正在播 / 暂停的那首：按钮图形与卡片边框跟着变。
    let is_current = now.path.as_deref() == Some(file.path.as_path());
    let is_playing = is_current && now.playing;
    // 封面缩略图：缓存里有就画图，没有先画音符占位 —— `thumb` 会顺手把这首
    // 排进后台队列，读回来重绘一次就换成真图。
    let cover = match covers::thumb(cx, &file.path) {
        Some(source) => div()
            .size(px(TRACK_COVER_SIZE))
            .flex_shrink_0()
            // 圆角钉死 20px：父容器裁切只是保底，图片本身也圆一遍才不漏直角。
            .rounded(primitives::COVER_RADIUS)
            .overflow_hidden()
            .child(
                primitives::image(source)
                    .size_full()
                    .rounded(primitives::COVER_RADIUS)
                    .object_fit(ObjectFit::Cover),
            ),
        None => div()
            .size(px(TRACK_COVER_SIZE))
            .flex_shrink_0()
            .rounded(primitives::COVER_RADIUS)
            .bg(theme.colors.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                lucide(LucideIcon::Music)
                    .size(px(18.))
                    .text_color(theme.colors.muted_foreground),
            ),
    };
    let card = div()
        .id(("library-track", index))
        .h(px(TRACK_ROW_HEIGHT))
        .flex_shrink_0()
        .px(px(TRACK_CARD_PADDING))
        .flex()
        .items_center()
        .gap(px(TRACK_COLUMN_GAP))
        .rounded(px(TRACK_CARD_RADIUS))
        .bg(theme.colors.sidebar)
        .border_1()
        .border_color(theme.colors.border)
        .hover(|style| style.bg(theme.colors.muted))
        // 正在播的那首用高亮边框标出来。
        .when(is_current, |el| el.border_color(theme.colors.foreground))
        // 圆形播放按钮：正在播放时显示暂停图标。
        .child(
            div()
                .id(("library-track-play", index))
                .size(px(TRACK_PLAY_SIZE))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(theme.colors.border)
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(theme.colors.accent)
                        .border_color(theme.colors.muted_foreground)
                })
                .child(
                    lucide(if is_playing {
                        LucideIcon::Pause
                    } else {
                        LucideIcon::Play
                    })
                    .size(px(12.))
                    .text_color(theme.colors.foreground),
                )
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    play_from_library(cx, index)
                }),
        )
        .child(cover)
        // 标题 + 格式徽章 + 艺人
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .text_size(theme.text(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(file.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .px(px(4.))
                                .py(px(1.))
                                .rounded(px(3.))
                                .bg(theme.colors.muted)
                                .text_size(px(9.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.colors.muted_foreground)
                                .child(badge),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(theme.text(11.))
                                .text_color(theme.colors.muted_foreground)
                                .child(artist),
                        ),
                ),
        )
        // 专辑：标签里没有就显示「未知专辑」
        .child(
            div()
                .w(px(COL_ALBUM))
                .flex_shrink_0()
                .truncate()
                .text_size(theme.text(11.))
                .text_color(theme.colors.muted_foreground)
                .child(file.album.clone().unwrap_or_else(|| "未知专辑".to_string())),
        )
        // 收藏
        .child(
            div()
                .id(("library-track-like", index))
                .w(px(COL_ACTION))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| style.text_color(theme.colors.foreground))
                .child(
                    lucide(LucideIcon::Heart)
                        .size(px(16.))
                        .text_color(theme.colors.muted_foreground),
                ),
        )
        // 时长（还没解析，先占位）
        .child(
            div()
                .w(px(COL_DURATION))
                .flex_shrink_0()
                .text_right()
                .text_size(theme.text(11.))
                .text_color(theme.colors.muted_foreground)
                .child("--:--"),
        )
        // 文件大小
        .child(
            div()
                .w(px(COL_SIZE))
                .flex_shrink_0()
                .text_right()
                .text_size(theme.text(11.))
                .text_color(theme.colors.muted_foreground)
                .child(size_label(file.size)),
        );

    match menu {
        Some(menu) => Menu::new(menu, "曲目操作")
            .context_area(card)
            .into_any_element(),
        None => card.into_any_element(),
    }
}

/// 单曲卡片的右键菜单项：播放、下一首播放 / 修改歌词、编辑元数据、打开文件位置、删除文件。
fn track_menu_items(index: usize, file: &AudioFile) -> Vec<MenuItem> {
    let reveal = file.path.clone();
    let target = file.clone();
    let queued = track_from(file);
    // 「修改歌词」要把这首歌带进编辑器的独立窗口，编辑器才知道歌词写回哪个文件。
    let lyric_song = crate::pages::lyricseditor::Song {
        path: file.path.clone(),
        title: file.title.clone(),
        artist: file.artist.clone(),
    };
    vec![
        MenuItem::new("track-play", "播放")
            .icon(LucideIcon::Play)
            .on_click(move |_, _, cx| play_from_library(cx, index)),
        MenuItem::new("track-play-next", "下一首播放")
            .icon(LucideIcon::ListPlus)
            .on_click(move |_, _, cx| audio::insert_next(cx, queued.clone())),
        MenuItem::separator(),
        MenuItem::new("track-edit-lyrics", "修改歌词")
            .icon(LucideIcon::FileText)
            .on_click(move |_, _, cx| {
                crate::pages::lyricseditor::window::open_for_song(cx, lyric_song.clone())
            }),
        MenuItem::new("track-edit-meta", "编辑元数据")
            .icon(LucideIcon::Tags)
            .on_click(move |_, window, cx| super::metadata::open(window, cx, &target)),
        MenuItem::new("track-reveal", "打开文件位置")
            .icon(LucideIcon::FolderOpen)
            .on_click(move |_, _, _| reveal_in_file_manager(&reveal)),
        MenuItem::new("track-delete", "删除文件")
            .icon(LucideIcon::Trash)
            .danger(true)
            // 删除涉及真实文件，先不接实现，避免误删。
            .on_click(|_, _, _| {}),
    ]
}

/// 在系统文件管理器里**打开**这个文件夹（进到目录里，而不是选中它）。
fn reveal_folder_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// 在系统文件管理器里选中这个文件。
fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

// ---- 交互 ----

/// 把音乐库条目转成播放队列里的一项。
fn track_from(file: &AudioFile) -> Track {
    let mut track = Track::new(file.path.clone(), file.title.clone());
    if let Some(artist) = &file.artist {
        track = track.with_artist(artist.clone());
    }
    track
}

/// 点某首的播放按钮：正在放这首就暂停 / 继续，否则整个文件夹入队、从这首开播。
fn play_from_library(cx: &mut App, index: usize) {
    let state = state(cx);
    let Some(file) = state.files.get(index) else {
        return;
    };
    // 同一首：按暂停 / 继续处理，不要从头重放。
    let now = audio::state(cx);
    if now
        .current()
        .map(|track| track.path == file.path)
        .unwrap_or(false)
    {
        audio::toggle(cx);
        return;
    }
    // 队列就是当前文件夹的全部曲目，左右切歌才有意义。
    let queue: Vec<Track> = state.files.iter().map(track_from).collect();
    audio::play(cx, queue, index);
}

/// 「全部播放（按顺序）」：整个文件夹从第一首开始，按列表顺序入队。
fn play_all(cx: &mut App) {
    let state = state(cx);
    if state.files.is_empty() {
        return;
    }
    let queue: Vec<Track> = state.files.iter().map(track_from).collect();
    audio::play(cx, queue, 0);
}

// ---- 添加音乐来源 ----

/// 来源卡片左侧图标方块的边长。
const SOURCE_ICON_SIZE: f32 = 38.;
/// 两张来源卡片之间的间距。
const SOURCE_CARD_GAP: f32 = 8.;

/// 「添加来源」弹窗的句柄。
///
/// 音乐库页是无状态函数（`view(cx)`），拿不到 `Window` 就挂不了弹窗：
/// 页面里的按钮只负责把它打开，弹窗本体由主窗口 render 时渲染。
#[derive(Clone)]
struct AddSourceDialog(DialogHandle);

impl Global for AddSourceDialog {}

/// 取（必要时创建）弹窗句柄。全局只存一份，重渲染不会丢开关状态。
pub(crate) fn add_source_handle(cx: &mut App) -> DialogHandle {
    if let Some(state) = cx.try_global::<AddSourceDialog>() {
        return state.0.clone();
    }
    let handle = DialogHandle::new(false);
    cx.set_global(AddSourceDialog(handle.clone()));
    handle
}

/// WebDAV 这一支走到哪一步。
#[derive(Clone, PartialEq, Eq)]
enum WebDavStep {
    /// 还在选来源。
    Choose,
    /// 浏览器里正等着用户填表。
    Waiting,
    /// 验证通过。
    Connected { name: String, url: String },
    /// 连浏览器都没打开（起不了本机服务）。
    Failed(String),
}

/// 登录流程的全局状态。
///
/// 弹窗内容是每帧重建的，「现在画哪一屏」「浏览器那边的会话」都得活在全局里，
/// 否则一次重绘就把等待状态丢了。
struct WebDavFlow {
    step: RefCell<WebDavStep>,
    session: RefCell<Option<Rc<connect_to_webdav::Session>>>,
    url: RefCell<Option<String>>,
}

impl Global for WebDavFlow {}

/// 取（必要时创建）登录状态。
fn webdav_flow(cx: &mut App) -> &WebDavFlow {
    if cx.try_global::<WebDavFlow>().is_none() {
        cx.set_global(WebDavFlow {
            step: RefCell::new(WebDavStep::Choose),
            session: RefCell::new(None),
            url: RefCell::new(None),
        });
    }
    cx.global::<WebDavFlow>()
}

fn webdav_step(cx: &App) -> WebDavStep {
    cx.try_global::<WebDavFlow>()
        .map(|flow| flow.step.borrow().clone())
        .unwrap_or(WebDavStep::Choose)
}

fn set_webdav_step(cx: &mut App, step: WebDavStep) {
    {
        let flow = webdav_flow(cx);
        *flow.step.borrow_mut() = step;
    }
    cx.refresh_windows();
}

/// 页面在浏览器里的地址，用来显示和「重新打开浏览器」。
fn webdav_url(cx: &App) -> Option<String> {
    cx.try_global::<WebDavFlow>()
        .and_then(|flow| flow.url.borrow().clone())
}

/// 打开「添加来源」弹窗。每次打开都回到第一屏，不带上一次的残留状态。
fn open_add_source_dialog(window: &mut Window, cx: &mut App) {
    {
        let flow = webdav_flow(cx);
        // 上一个会话先收掉，端口和线程都不留。
        flow.session.borrow_mut().take();
        flow.url.borrow_mut().take();
        *flow.step.borrow_mut() = WebDavStep::Choose;
    }
    add_source_handle(cx).open(window, cx);
}

/// 点「WebDAV」：起本机服务 → 拉起浏览器 → 界面切到等待。
fn start_webdav_login(cx: &mut App) {
    // 测试里不真开端口、不真弹浏览器；只验证界面切到了等待那一屏。
    if cfg!(test) {
        set_webdav_step(cx, WebDavStep::Waiting);
        return;
    }

    let session = match connect_to_webdav::start() {
        Ok(session) => Rc::new(session),
        Err(error) => {
            set_webdav_step(
                cx,
                WebDavStep::Failed(format!("没能启动本机登录服务：{error}")),
            );
            return;
        }
    };

    let url = session.url();
    connect_to_webdav::open_in_browser(&url);

    {
        let flow = webdav_flow(cx);
        *flow.session.borrow_mut() = Some(session.clone());
        *flow.url.borrow_mut() = Some(url);
    }
    set_webdav_step(cx, WebDavStep::Waiting);
    watch_webdav(cx, session);
}

/// 每 200ms 问一次浏览器那边的结果，直到有结论或会话被关掉。
fn watch_webdav(cx: &mut App, session: Rc<connect_to_webdav::Session>) {
    cx.spawn(async move |cx| {
        loop {
            match session.poll() {
                Poll::Outcome(outcome) => {
                    cx.update(|cx| settle_webdav(cx, outcome));
                    return;
                }
                Poll::Closed => {
                    cx.update(|cx| {
                        // 用户点了「取消」时界面已经不是等待态，这里别再报错。
                        if webdav_step(cx) == WebDavStep::Waiting {
                            set_webdav_step(
                                cx,
                                WebDavStep::Failed("本机登录服务已经关闭，请重试。".into()),
                            );
                        }
                    });
                    return;
                }
                Poll::Pending => {}
            }
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
        }
    })
    .detach();
}

/// 浏览器给了结论：落到对应的那一屏。
fn settle_webdav(cx: &mut App, outcome: Outcome) {
    if webdav_step(cx) != WebDavStep::Waiting {
        return;
    }

    if let Some(flow) = cx.try_global::<WebDavFlow>() {
        // 流程结束，监听线程跟着 Session 一起走。
        flow.session.borrow_mut().take();
    }

    let step = match outcome {
        Outcome::Connected { name, url } => WebDavStep::Connected { name, url },
        Outcome::Failed(message) => WebDavStep::Failed(message),
        // 用户在页面上取消了：退回第一屏，让它重新选。
        Outcome::Cancelled => WebDavStep::Choose,
    };
    set_webdav_step(cx, step);
}

/// 放弃这次登录：关掉本机服务，回到第一屏。
fn cancel_webdav(cx: &mut App) {
    if let Some(flow) = cx.try_global::<WebDavFlow>() {
        flow.session.borrow_mut().take();
        *flow.step.borrow_mut() = WebDavStep::Choose;
    }
    cx.refresh_windows();
}

/// 添加音乐来源的弹窗：先选来源，再走各自的接入流程。
///
/// 挂在主窗口最外层，和音量警告同一层。「本地文件夹」拉起系统目录选择器；
/// 「WebDAV」起本机登录服务，把表单交给浏览器。
pub fn add_source_dialog(window: &mut Window, cx: &mut App) -> AnyElement {
    let handle = add_source_handle(cx);
    let builder = handle.clone();

    dialog_with(
        "add-source",
        &handle,
        move |_window, cx| {
            let theme = UiTheme::read(cx).clone();
            match webdav_step(cx) {
                WebDavStep::Choose => choose_source_popup(&theme, cx),
                WebDavStep::Waiting => webdav_waiting_popup(&theme, cx),
                WebDavStep::Connected { name, url } => {
                    webdav_done_popup(&theme, &name, &url, cx, &builder)
                }
                WebDavStep::Failed(message) => webdav_failed_popup(&message, cx, &builder),
            }
            .into_any_element()
        },
        window,
        cx,
    )
    .into_any_element()
}

/// 第一屏：两张来源卡片。
fn choose_source_popup(theme: &UiTheme, cx: &mut App) -> gpui_kit::Stateful<gpui_kit::Div> {
    dialog_popup("add-source-popup", "添加音乐来源", cx)
        .debug_selector(|| "add-source-popup".into())
        .max_w(px(420.))
        .child(dialog_title("add-source-title", cx).child("添加音乐来源"))
        .child(
            dialog_description("add-source-desc", cx)
                .child("先选择音乐资源的来源，再添加具体的文件夹。"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(SOURCE_CARD_GAP))
                .child(source_card(
                    "add-source-local",
                    theme,
                    SourceIcon::Lucide(LucideIcon::Folder),
                    "本地文件夹",
                    "从本地电脑文件夹中添加音乐资源",
                    move |_, window, cx| {
                        cancel_source_dialog(window, cx);
                        // 目录面板要等弹窗让出焦点之后再开，
                        // 否则会被弹窗收尾时的焦点恢复抢走。
                        cx.defer(|cx| pick_folders(cx));
                    },
                ))
                .child(source_card_soon(
                    "add-source-osu",
                    theme,
                    SourceIcon::App(OSU_ICON),
                    "从 osu！谱面中听音乐",
                    "从本机osu!（lazer/stable）实例的 songs文件夹中获取谱面以播放音乐",
                ))
                .child(source_card(
                    "add-source-webdav",
                    theme,
                    SourceIcon::Lucide(LucideIcon::Server),
                    "WebDAV",
                    "从 WebDAV 服务器中添加音乐资源",
                    |_, _, cx| start_webdav_login(cx),
                )),
        )
        .child(
            dialog_footer(cx).child(
                div().debug_selector(|| "add-source-cancel".into()).child(
                    Button::new("add-source-cancel")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .child("取消")
                        .on_click(move |_, window, cx| cancel_source_dialog(window, cx)),
                ),
            ),
        )
}

/// 关掉弹窗，顺手把 WebDAV 会话收干净（下次打开从第一屏开始）。
fn cancel_source_dialog(window: &mut Window, cx: &mut App) {
    cancel_webdav(cx);
    add_source_handle(cx).close(window, cx);
}

/// 第二屏：浏览器里正在填表，这里只留一句提示和地址。
fn webdav_waiting_popup(theme: &UiTheme, cx: &mut App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let address = webdav_url(cx);

    dialog_popup("add-source-popup", "请在浏览器中完成操作", cx)
        .debug_selector(|| "add-source-popup".into())
        .max_w(px(420.))
        .child(dialog_title("add-source-title", cx).child("请在浏览器中完成操作"))
        .child(
            dialog_description("add-source-desc", cx)
                .child("已拉起 webdav 连接前端服务器，将自动打开浏览器，请在浏览器中完成操作。"),
        )
        .child(
            div()
                .debug_selector(|| "add-source-waiting".into())
                .w_full()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(10.))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.colors.border)
                .bg(theme.colors.muted)
                .child(
                    lucide(LucideIcon::LoaderCircle)
                        .size(px(15.))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme.colors.popover_foreground)
                                .child("等待浏览器返回…"),
                        )
                        .when_some(address, |column, url| {
                            column.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.colors.muted_foreground)
                                    .child(url),
                            )
                        }),
                ),
        )
        .child(
            dialog_footer(cx)
                .child(
                    div().debug_selector(|| "add-source-reopen".into()).child(
                        Button::new("add-source-reopen")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .child("重新打开浏览器")
                            .on_click(|_, _, cx| {
                                if let Some(url) = webdav_url(cx) {
                                    connect_to_webdav::open_in_browser(&url);
                                }
                            }),
                    ),
                )
                .child(
                    div().debug_selector(|| "add-source-cancel".into()).child(
                        Button::new("add-source-cancel")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .child("取消")
                            .on_click(move |_, window, cx| {
                                cancel_source_dialog(window, cx);
                            }),
                    ),
                ),
        )
}

/// 第三屏：连上了。
fn webdav_done_popup(
    theme: &UiTheme,
    name: &str,
    url: &str,
    cx: &mut App,
    handle: &DialogHandle,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let done = handle.clone();

    dialog_popup("add-source-popup", "WebDAV 已连接", cx)
        .debug_selector(|| "add-source-popup".into())
        .max_w(px(420.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(9.))
                .child(
                    lucide(LucideIcon::CircleCheck)
                        .size(px(17.))
                        .text_color(theme.colors.success),
                )
                .child(dialog_title("add-source-title", cx).child("WebDAV 已连接")),
        )
        .child(dialog_description("add-source-desc", cx).child(format!(
            "{name} 连接成功。曲目抓取接入之后，就能在音乐库里浏览服务器上的音乐。"
        )))
        .child(
            div()
                .debug_selector(|| "add-source-connected".into())
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(12.))
                .py(px(9.))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.colors.border)
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.colors.muted_foreground)
                        .child("服务器地址"),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.colors.popover_foreground)
                        .child(url.to_string()),
                ),
        )
        .child(
            dialog_footer(cx).child(
                Button::new("add-source-done")
                    .variant(ButtonVariant::Default)
                    .size(ButtonSize::Sm)
                    .child("完成")
                    .on_click(move |_, window, cx| {
                        cancel_webdav(cx);
                        done.close(window, cx);
                    }),
            ),
        )
}

/// 第四屏：没成。
fn webdav_failed_popup(
    message: &str,
    cx: &mut App,
    handle: &DialogHandle,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let close = handle.clone();

    dialog_popup("add-source-popup", "连接失败", cx)
        .debug_selector(|| "add-source-popup".into())
        .max_w(px(420.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(9.))
                .child(
                    lucide(LucideIcon::TriangleAlert)
                        .size(px(17.))
                        .text_color(UiTheme::read(cx).colors.destructive),
                )
                .child(dialog_title("add-source-title", cx).child("连接失败")),
        )
        .child(dialog_description("add-source-desc", cx).child(message.to_string()))
        .child(
            dialog_footer(cx)
                .child(
                    Button::new("add-source-back")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .child("重新选择")
                        .on_click(|_, _, cx| cancel_webdav(cx)),
                )
                .child(
                    Button::new("add-source-cancel")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .child("关闭")
                        .on_click(move |_, window, cx| {
                            cancel_webdav(cx);
                            close.close(window, cx);
                        }),
                ),
        )
}

/// 来源卡片的图标：Lucide 内置图标，或应用自带（`assets/icon`）的 SVG。
///
/// 自带 SVG 走 `svg()` + [`AppAssets`](crate::ui::assets::AppAssets) 的资源路径，
/// 和 Lucide 共用一张资源表。
#[derive(Clone, Copy)]
enum SourceIcon {
    Lucide(LucideIcon),
    App(&'static str),
}

impl SourceIcon {
    /// 图标方块里那一枚 18px 的图标。
    ///
    /// 自带 SVG 的墨迹通常只占画布的一半（比如 osu! 的圆标在 100×100 里只占 48），
    /// 按 18px 画会缩成一小点，所以给它们更大的盒子再靠方块居中。
    fn element(self, theme: &UiTheme) -> AnyElement {
        let color = theme.colors.muted_foreground;
        match self {
            Self::Lucide(icon) => lucide(icon)
                .size(px(18.))
                .text_color(color)
                .into_any_element(),
            Self::App(path) => svg()
                .path(path)
                .size(px(32.))
                .text_color(color)
                .into_any_element(),
        }
    }
}

/// 来源卡片的共同骨架：图标方块 + 标题 + 说明。
fn source_card_shell(
    id: &'static str,
    theme: &UiTheme,
    icon: SourceIcon,
    title: &'static str,
    description: &'static str,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string().into())
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(12.))
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.colors.border)
        .child(
            div()
                .size(px(SOURCE_ICON_SIZE))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.radius.sm)
                .bg(theme.colors.muted)
                .child(icon.element(theme)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.colors.popover_foreground)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(theme.colors.muted_foreground)
                        .child(description),
                ),
        )
}

/// 已经接通的来源：整块可点，悬停时抬成 accent。
fn source_card(
    id: &'static str,
    theme: &UiTheme,
    icon: SourceIcon,
    title: &'static str,
    description: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let accent = theme.colors.accent;
    let ring = theme.colors.ring;
    source_card_shell(id, theme, icon, title, description)
        .cursor_pointer()
        .hover(move |style| style.bg(accent).border_color(ring))
        .on_click(on_click)
        .into_any_element()
}

/// 还没接通的来源：整块压淡、右侧标「施工中」，不接点击。
fn source_card_soon(
    id: &'static str,
    theme: &UiTheme,
    icon: SourceIcon,
    title: &'static str,
    description: &'static str,
) -> AnyElement {
    source_card_shell(id, theme, icon, title, description)
        .opacity(0.55)
        .child(
            div()
                .flex_shrink_0()
                .px(px(6.))
                .py(px(2.))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.colors.border)
                .text_size(px(10.))
                .line_height(px(14.))
                .text_color(theme.colors.muted_foreground)
                .child("施工中"),
        )
        .into_any_element()
}

/// 弹系统目录对话框，把选中的文件夹并入音乐库，并切到新加的那个。
fn pick_folders(cx: &mut App) {
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: true,
        prompt: Some("选择音乐文件夹".into()),
    });

    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = receiver.await else {
            return;
        };
        let mut index = None;
        cx.update(|cx| {
            update(cx, |state| {
                for path in paths {
                    if !state.folders.contains(&path) {
                        state.folders.push(path);
                    }
                }
                // 切到新加的那个（去重后可能没变，取末尾兜底）。
                state.selected = state.folders.len().saturating_sub(1);
                index = Some(state.selected);
            });
        });
        if let Some(index) = index {
            cx.update(|cx| {
                // 文件夹列表变了，先补齐左栏右键菜单再扫描。
                rebuild_folder_menus(cx);
                scan(cx, index);
                // 挂载关系写进配置文件，下次启动直接恢复。
                crate::services::config::touch(cx);
            });
        }
    })
    .detach();
}

/// 左栏点选文件夹：切换选中并重新扫描。
fn select_folder(cx: &mut App, index: usize) {
    let mut changed = false;
    update(cx, |state| {
        if state.selected != index && index < state.folders.len() {
            state.selected = index;
            changed = true;
        }
    });
    if changed {
        // 记住切到的是哪一栏，下次启动直接落在同一栏。
        crate::services::config::touch(cx);
        scan(cx, index);
    }
}

/// 取消挂载：把这个文件夹从音乐库里摘掉，**不动磁盘上的任何文件**。
fn unmount_folder(cx: &mut App, index: usize) {
    let mut unmounted = false;
    update(cx, |state| {
        if index >= state.folders.len() {
            return;
        }
        state.folders.remove(index);
        // 选中项的落点：删掉的是选中的那栏就顺位接上下一个（没有就退到最后一个），
        // 删的是它前面的那栏就整体前移一位。
        if state.selected > index {
            state.selected -= 1;
        } else if state.selected >= state.folders.len() {
            state.selected = state.folders.len().saturating_sub(1);
        }
        // 列表里剩下的是被摘掉那栏的歌，先清空；代次 +1 让还在跑的扫描作废。
        state.files.clear();
        state.menus.clear();
        state.scanning = false;
        state.generation += 1;
        unmounted = true;
    });
    if !unmounted {
        return;
    }

    rebuild_folder_menus(cx);
    // 摘掉之后就写盘：下次启动不该还挂着它。
    crate::services::config::touch(cx);
    if state(cx).folders.is_empty() {
        // 全摘光了：回到「还没有音乐哦」的空状态。
        cx.refresh_windows();
        return;
    }
    scan(cx, state(cx).selected);
}

/// 启动时把配置文件里挂载过的文件夹装回去，并扫描选中那一栏。
///
/// 在 [`crate::services::config::init`] 之后调用：没存过东西就什么都不做，
/// 音乐库停在「还没有音乐哦」的空状态。
pub(crate) fn restore(cx: &mut App, saved: &crate::services::config::Library) {
    if saved.folders.is_empty() {
        return;
    }
    update(cx, |state| {
        state.folders = saved.folders.clone();
        state.selected = saved.selected.min(state.folders.len().saturating_sub(1));
    });
    rebuild_folder_menus(cx);
    scan(cx, state(cx).selected);
}

/// 扫描指定文件夹：先清空并标记扫描中，再在后台线程遍历目录。
fn scan(cx: &mut App, index: usize) {
    let Some(folder) = state(cx).folders.get(index).cloned() else {
        return;
    };

    let mut generation = 0;
    update(cx, |state| {
        state.generation += 1;
        state.files.clear();
        state.menus.clear();
        state.scanning = true;
        generation = state.generation;
    });
    // 页面是无状态函数，改完全局状态要主动刷新窗口。
    cx.refresh_windows();

    let task = cx
        .background_executor()
        .spawn(async move { scan_folder(&folder) });

    cx.spawn(async move |cx| {
        let files = task.await;
        cx.update(|cx| {
            let mut next = state(cx);
            // 期间又换了文件夹的话，这份结果已经过期了。
            if next.generation != generation {
                return;
            }
            next.scanning = false;
            next.files = files;
            // 每张卡片一个独立的菜单状态，避免多个 context_area 共用同一个弹层。
            let menus = next
                .files
                .iter()
                .enumerate()
                .map(|(index, file)| {
                    let items = track_menu_items(index, file);
                    cx.new(|cx| MenuState::new(items, cx))
                })
                .collect();
            next.menus = menus;
            cx.set_global(next);
            cx.refresh_windows();
        });
    })
    .detach();
}

// ---- 扫描 ----

/// 递归收集一个文件夹下的音频文件，按标题排序。
fn scan_folder(root: &Path) -> Vec<AudioFile> {
    let mut files = Vec::new();
    collect(root, 0, &mut files);
    files.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    files
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<AudioFile>) {
    if depth > MAX_DEPTH || out.len() >= MAX_TRACKS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect(&path, depth + 1, out);
        } else if file_type.is_file() {
            if let Some(file) = audio_file(&path) {
                out.push(file);
                if out.len() >= MAX_TRACKS {
                    return;
                }
            }
        }
    }
}

/// 把路径识别成音频文件；不认识的扩展名返回 `None`。
fn audio_file(path: &Path) -> Option<AudioFile> {
    let extension = path.extension()?.to_string_lossy().to_lowercase();
    if !AUDIO_EXTENSIONS.contains(&extension.as_str()) {
        return None;
    }

    let stem = path.file_stem()?.to_string_lossy().to_string();
    // 常见命名「艺人 - 曲名」，拆成两段；否则整段当标题。
    let (artist, title) = match stem.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => {
            (Some(artist.trim().to_string()), title.trim().to_string())
        }
        _ => (None, stem),
    };

    // 文件里写了标签就按标签走 —— 这样改过的元数据重启后还在。
    let (title, artist, album) = match crate::services::tags::read(path) {
        Ok(tags) => (
            trimmed_or(tags.title, title),
            trimmed_option(tags.artist).or(artist),
            trimmed_option(tags.album),
        ),
        // 标签读不出来（坏文件、不支持的格式）就继续用文件名推断的结果。
        Err(_) => (title, artist, None),
    };

    let size = path.metadata().map(|meta| meta.len()).unwrap_or(0);

    Some(AudioFile {
        path: path.to_path_buf(),
        title,
        artist,
        album,
        extension,
        size,
    })
}

/// 标签值非空就用它，否则退回文件名推断的值。
fn trimmed_or(value: String, fallback: String) -> String {
    if value.trim().is_empty() {
        fallback
    } else {
        value.trim().to_string()
    }
}

/// 标签值整理成 `Option`，空字符串当成没有。
fn trimmed_option(value: String) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// 字节数转成 `4.2 MB` / `860 KB` 这种展示文本。
fn size_label(bytes: u64) -> String {
    const MB: f64 = 1024. * 1024.;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{} KB", (bytes as f64 / 1024.).round().max(1.) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 音乐库页 + 「添加来源」弹窗，按主窗口里的方式叠在一起。
    struct AddSourceProbe;

    impl gpui_kit::Render for AddSourceProbe {
        fn render(
            &mut self,
            window: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl IntoElement {
            div()
                .size_full()
                .child(view(cx))
                .child(add_source_dialog(window, cx))
        }
    }

    /// 点空状态里的「添加文件夹」：不再直接开系统面板，而是先弹来源选择框。
    #[gpui_kit::test]
    fn add_folder_button_opens_the_source_dialog(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            update(cx, |state| {
                state.folders.clear();
                state.files.clear();
                state.selected = 0;
            });
        });

        let (_, visual) = cx.add_window_view(|_, _| AddSourceProbe);
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let button = visual
            .debug_bounds("library-add-folder")
            .expect("空状态里应该有添加入口");
        visual.simulate_click(button.center(), Default::default());
        visual.run_until_parked();

        assert!(
            visual.update(|_, cx| add_source_handle(cx).is_open()),
            "点「添加文件夹」应该先弹出来源选择框"
        );

        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        let local = visual
            .debug_bounds("add-source-local")
            .expect("弹窗里应该有「本地文件夹」卡片");
        let osu = visual
            .debug_bounds("add-source-osu")
            .expect("弹窗里应该有「从 osu！谱面中听音乐」卡片");
        let webdav = visual
            .debug_bounds("add-source-webdav")
            .expect("弹窗里应该有「WebDAV」卡片");
        assert!(
            local.bottom() <= osu.top() && osu.bottom() <= webdav.top(),
            "卡片顺序应是 本地文件夹 → osu! → WebDAV：local={local:?} osu={osu:?} webdav={webdav:?}"
        );
    }

    /// 点 WebDAV：弹窗不关，换成「请在浏览器中完成操作」，取消能收掉。
    #[gpui_kit::test]
    fn webdav_card_switches_to_the_browser_prompt(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            update(cx, |state| {
                state.folders.clear();
                state.files.clear();
                state.selected = 0;
            });
        });

        let (_, visual) = cx.add_window_view(|_, _| AddSourceProbe);
        visual.update(|window, cx| {
            let handle = add_source_handle(cx);
            handle.open(window, cx);
            window.draw(cx).clear(cx);
        });

        let webdav = visual
            .debug_bounds("add-source-webdav")
            .expect("WebDAV 卡片应该画出来");
        visual.simulate_click(webdav.center(), Default::default());
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        assert!(
            visual.update(|_, cx| add_source_handle(cx).is_open()),
            "点 WebDAV 不该关掉弹窗"
        );
        assert!(
            visual.debug_bounds("add-source-waiting").is_some(),
            "应该切到「请在浏览器中完成操作」那一屏"
        );
        assert!(
            visual.debug_bounds("add-source-webdav").is_none(),
            "等待期间来源卡片应该让位给提示"
        );

        let cancel = visual
            .debug_bounds("add-source-cancel")
            .expect("取消按钮应该画出来");
        visual.simulate_click(cancel.center(), Default::default());
        visual.run_until_parked();
        assert!(
            !visual.update(|_, cx| add_source_handle(cx).is_open()),
            "点取消应该关掉弹窗"
        );
    }

    /// 端到端：点某首的播放按钮 → 队列进引擎 → 真的起播 → 再点一次变暂停。
    ///
    /// 用系统自带的 aiff 当素材，省得造文件；没有音频设备的环境直接跳过。
    #[gpui_kit::test]
    fn play_button_starts_and_toggles_playback(cx: &mut gpui_kit::TestAppContext) {
        let sample = Path::new("/System/Library/Sounds/Ping.aiff");
        if !sample.exists() {
            return;
        }

        cx.update(|cx| {
            crate::audio::init(cx);
            let file = audio_file(sample).expect("应识别为音频");
            update(cx, |state| {
                state.folders = vec![sample.parent().unwrap().to_path_buf()];
                state.selected = 0;
                state.files = vec![file];
            });

            play_from_library(cx, 0);
            let now = crate::audio::state(cx);
            assert!(now.current().is_some(), "队列里应有当前曲目");
            assert!(
                now.playing,
                "点了播放就该开始出声，实际报错：{:?}",
                now.error
            );
            assert!(now.duration > 0., "起播后应读到时长");

            // 刚起播时计时器不该把「还没出声」误判成「已播完」而跳歌。
            for _ in 0..3 {
                crate::audio::tick(cx);
            }
            let ticking = crate::audio::state(cx);
            assert_eq!(ticking.index, 0, "计时器不该跳曲目");
            assert!(ticking.playing, "计时器不该把播放状态改掉");

            // 同一首再点一次：变成暂停，不要从头重播。
            play_from_library(cx, 0);
            let paused = crate::audio::state(cx);
            assert!(!paused.playing, "再点一次应该暂停");
            assert_eq!(paused.index, 0, "暂停不该换曲目");
        });
    }

    #[test]
    fn recognizes_audio_extensions_case_insensitively() {
        let file = audio_file(Path::new("/music/Artist - Title.MP3")).expect("应识别为音频");
        assert_eq!(file.extension, "mp3");
        assert_eq!(file.artist.as_deref(), Some("Artist"));
        assert_eq!(file.title, "Title");
    }

    #[test]
    fn ignores_non_audio_files() {
        assert!(audio_file(Path::new("/music/cover.jpg")).is_none());
        assert!(audio_file(Path::new("/music/notes.txt")).is_none());
    }

    #[test]
    fn keeps_plain_stem_as_title() {
        let file = audio_file(Path::new("/music/夜航.wav")).expect("应识别为音频");
        assert_eq!(file.title, "夜航");
        assert!(file.artist.is_none());
    }

    #[test]
    fn sizes_switch_to_megabytes() {
        assert_eq!(size_label(512), "1 KB");
        assert_eq!(size_label(1024 * 900), "900 KB");
        assert_eq!(size_label(1024 * 1024 * 5), "5.0 MB");
    }

    /// 在 `target/` 下造一棵小目录树，验证递归扫描、扩展名过滤与排序。
    #[test]
    fn scans_subfolders_and_skips_other_files() {
        let root = std::env::current_dir()
            .expect("取工作目录")
            .join("target")
            .join(format!("scan-fixture-{}", std::process::id()));
        let album = root.join("album");
        std::fs::create_dir_all(&album).expect("建测试目录");
        std::fs::write(root.join("b.wav"), b"12345").expect("写测试文件");
        std::fs::write(root.join("cover.jpg"), b"x").expect("写非音频文件");
        std::fs::write(album.join("a.mp3"), b"123").expect("写子目录音频");

        let files = scan_folder(&root);
        let titles: Vec<&str> = files.iter().map(|file| file.title.as_str()).collect();
        assert_eq!(titles, ["a", "b"]);
        assert_eq!(files[0].extension, "mp3");
        assert_eq!(files[1].size, 5);
    }

    /// 渲染一遍左栏（两个文件夹）：右键菜单在渲染路径上补齐，绘制期间不炸。
    #[gpui_kit::test]
    fn folder_pane_renders_with_its_context_menus(cx: &mut gpui_kit::TestAppContext) {
        struct Probe;
        impl gpui_kit::Render for Probe {
            fn render(
                &mut self,
                _: &mut gpui_kit::Window,
                cx: &mut gpui_kit::Context<Self>,
            ) -> impl IntoElement {
                super::view(cx)
            }
        }

        cx.update(|cx| {
            crate::ui::theme::init(cx);
            update(cx, |state| {
                state.folders = vec!["/music/a".into(), "/music/b".into()];
                state.selected = 0;
            });
        });

        let (_, visual) = cx.add_window_view(|_, _| Probe);
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        cx.update(|cx| {
            let now = state(cx);
            assert_eq!(now.folder_menus.len(), 2, "渲染时应顺手把右键菜单补齐");
            assert_eq!(now.selected, 0, "渲染不该改动选中项");
        });
    }

    /// 三个文件夹；`selected` 是当前选中那一栏。用它们当取消挂载的测试素材。
    fn three_folders(cx: &mut gpui_kit::TestAppContext, selected: usize) {
        cx.update(|cx| {
            update(cx, |state| {
                state.folders = vec!["/music/a".into(), "/music/b".into(), "/music/c".into()];
                state.selected = selected;
            });
            rebuild_folder_menus(cx);
        });
    }

    /// 取消挂载选中的那栏：选中顺位接上下一个文件夹，菜单跟着重建。
    #[gpui_kit::test]
    fn unmount_hands_the_selection_to_the_next_folder(cx: &mut gpui_kit::TestAppContext) {
        three_folders(cx, 1);
        cx.update(|cx| unmount_folder(cx, 1));

        cx.update(|cx| {
            let now = state(cx);
            assert_eq!(
                now.folders,
                vec![PathBuf::from("/music/a"), PathBuf::from("/music/c")],
                "只摘掉被取消挂载的那一个"
            );
            assert_eq!(now.selected, 1, "选中应顺位落到原位置的下一个文件夹");
            assert_eq!(
                now.folder_menus.len(),
                now.folders.len(),
                "菜单数量必须跟文件夹数量一致，否则下标会错位"
            );
        });
    }

    /// 取消挂载的是最后一个、而且正被选中：选中退回前一个。
    #[gpui_kit::test]
    fn unmounting_the_selected_tail_falls_back(cx: &mut gpui_kit::TestAppContext) {
        three_folders(cx, 2);
        cx.update(|cx| unmount_folder(cx, 2));

        cx.update(|cx| {
            let now = state(cx);
            assert_eq!(now.selected, 1, "没有下一个了就退回最后一个");
            assert_eq!(now.folders.len(), 2);
        });
    }

    /// 取消挂载选中项**前面**的文件夹：选中整体前移一位，指向的还是同一个文件夹。
    #[gpui_kit::test]
    fn unmounting_an_earlier_folder_keeps_the_same_folder_selected(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        three_folders(cx, 2);
        cx.update(|cx| unmount_folder(cx, 0));

        cx.update(|cx| {
            let now = state(cx);
            assert_eq!(now.selected, 1);
            assert_eq!(
                now.folders.get(now.selected),
                Some(&PathBuf::from("/music/c")),
                "选中的文件夹不该因为摘掉别人而变化"
            );
        });
    }

    /// 全摘光：回到空状态（左栏和列表都不再有内容）。
    #[gpui_kit::test]
    fn unmounting_every_folder_returns_to_the_empty_state(cx: &mut gpui_kit::TestAppContext) {
        three_folders(cx, 0);
        for _ in 0..3 {
            cx.update(|cx| unmount_folder(cx, 0));
        }

        cx.update(|cx| {
            let now = state(cx);
            assert!(now.folders.is_empty(), "全部摘掉后应该没有文件夹了");
            assert_eq!(now.selected, 0);
            assert!(now.files.is_empty());
            assert!(now.folder_menus.is_empty(), "文件夹没了，菜单也不该留着");
        });
    }

    /// 右栏操作条：四颗按钮都在，点「全部播放」按列表顺序从第一首起播。
    #[gpui_kit::test]
    fn the_toolbar_plays_the_whole_folder_in_order(cx: &mut gpui_kit::TestAppContext) {
        struct Probe;
        impl gpui_kit::Render for Probe {
            fn render(
                &mut self,
                _: &mut gpui_kit::Window,
                cx: &mut gpui_kit::Context<Self>,
            ) -> impl IntoElement {
                super::view(cx)
            }
        }

        cx.update(|cx| {
            crate::audio::init(cx);
            crate::ui::theme::init(cx);
            update(cx, |state| {
                state.folders = vec!["/music/专辑".into()];
                state.selected = 0;
                state.files = ["a", "b", "c"]
                    .iter()
                    .map(|title| AudioFile {
                        path: format!("/music/专辑/{title}.flac").into(),
                        title: (*title).into(),
                        artist: None,
                        album: None,
                        extension: "flac".into(),
                        size: 1024,
                    })
                    .collect();
            });
        });

        let (_, visual) = cx.add_window_view(|_, _| Probe);
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        for id in [
            "library-play-all",
            "library-new-playlist",
            "library-batch-manage",
            "library-reveal",
        ] {
            assert!(visual.debug_bounds(id).is_some(), "操作条上应该有 {id}");
        }

        let play = visual
            .debug_bounds("library-play-all")
            .expect("「全部播放」应该画出来");
        visual.simulate_click(play.center(), Default::default());
        visual.run_until_parked();

        visual.update(|_, cx| {
            let now = crate::audio::state(cx);
            assert_eq!(now.queue.len(), 3, "整个文件夹都该进队列");
            assert_eq!(now.index, 0, "应该从第一首开始");
            assert_eq!(
                now.current().map(|track| track.title.as_str()),
                Some("a"),
                "队列顺序应与列表一致"
            );
        });
    }
}
