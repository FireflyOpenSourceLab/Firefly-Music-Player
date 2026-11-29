//! 设置窗口。
//!
//! 主窗口侧边栏底部的「设置」不占主窗口的页面，点它开一个独立窗口：
//! `mainwindow` 是窗口的主 shell（左侧分组导航 + 右侧页面），`sidebar` 画导航行，
//! `window` 负责开窗与复用，`page` 是各页共用的版式骨架。
//!
//! 导航项与页面一一对应，顺序和设计稿一致：
//!
//! | 分区（[`Section`]） | 页面模块         |
//! | ------------------- | ---------------- |
//! | `General`           | `general`        |
//! | `Appearance`        | `appearance`     |
//! | `Playback`          | `playback`       |
//! | `Lyrics`            | `lyrics`         |
//! | `ExternalLyrics`    | `external_lyrics`|
//! | `Shortcuts`         | `shortcuts`      |
//! | `Network`           | `network`        |
//! | `Ai`                | `ai`             |
//! | `MediaSources`      | `media_sources`  |
//! | `Downloads`         | `downloads`      |
//! | `Storage`           | `storage`        |
//! | `Plugins`           | `plugins`        |
//! | `Misc`              | `misc`           |
//! | `About`             | `about`          |
//!
//! 各页统一暴露 `pub fn view(cx: &mut App) -> AnyElement`，由 [`Section::page`] 分发；
//! 现在都还是占位版式，接入真实设置项时只改各自的 `view` 函数体。

pub mod about;
pub mod ai;
pub mod appearance;
pub mod downloads;
pub mod external_lyrics;
pub mod general;
pub mod lyrics;
pub mod mainwindow;
pub mod media_sources;
pub mod misc;
pub mod network;
pub mod page;
pub mod playback;
pub mod plugins;
pub mod shortcuts;
pub mod sidebar;
pub mod storage;
pub mod window;

use gpui_icons::LucideIcon;
use gpui_kit::{AnyElement, App};

pub use mainwindow::SettingsView;
pub use window::open;

/// 窗口标题（系统标题栏上显示的文字）。
pub const TITLE: &str = "设置";

/// 设置窗口里的一个分区，也就是左侧导航的一行 + 右侧的一页。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// 常规设置：启动、语言、默认行为。
    General,
    /// 外观设置：主题、字体、动效。
    Appearance,
    /// 播放设置：播放模式、音质、输出设备。
    Playback,
    /// 歌词设置：歌词来源、对齐与滚动。
    Lyrics,
    /// 外部歌词：外部歌词文件的读取与编码。
    ExternalLyrics,
    /// 快捷键配置：全局快捷键与按键映射。
    Shortcuts,
    /// 网络与服务：代理、超时、在线账号。
    Network,
    /// AI 集成：模型服务与大模型接入。
    Ai,
    /// 媒体源配置：本地与在线媒体源的挂载。
    MediaSources,
    /// 下载配置：下载目录、命名与并发。
    Downloads,
    /// 本地与缓存：缓存位置、容量与清理。
    Storage,
    /// 插件管理：已安装插件与权限。
    Plugins,
    /// 其他设置：暂未归类的杂项。
    Misc,
    /// 关于软件：版本、许可与更新。
    About,
}

impl Section {
    /// 全部分区，按导航栏从上到下的顺序排列。
    pub const ALL: [Self; 14] = [
        Self::General,
        Self::Appearance,
        Self::Playback,
        Self::Lyrics,
        Self::ExternalLyrics,
        Self::Shortcuts,
        Self::Network,
        Self::Ai,
        Self::MediaSources,
        Self::Downloads,
        Self::Storage,
        Self::Plugins,
        Self::Misc,
        Self::About,
    ];

    /// 导航行与页头显示的名字。
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "常规设置",
            Self::Appearance => "外观设置",
            Self::Playback => "播放设置",
            Self::Lyrics => "歌词设置",
            Self::ExternalLyrics => "外部歌词",
            Self::Shortcuts => "快捷键配置",
            Self::Network => "网络与服务",
            Self::Ai => "AI 集成",
            Self::MediaSources => "媒体源配置",
            Self::Downloads => "下载配置",
            Self::Storage => "本地与缓存",
            Self::Plugins => "插件管理",
            Self::Misc => "其他设置",
            Self::About => "关于软件",
        }
    }

    /// 稳定的英文键，用来拼元素 id 与调试选择器。
    pub fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Playback => "playback",
            Self::Lyrics => "lyrics",
            Self::ExternalLyrics => "external-lyrics",
            Self::Shortcuts => "shortcuts",
            Self::Network => "network",
            Self::Ai => "ai",
            Self::MediaSources => "media-sources",
            Self::Downloads => "downloads",
            Self::Storage => "storage",
            Self::Plugins => "plugins",
            Self::Misc => "misc",
            Self::About => "about",
        }
    }

    /// 导航行左边的图标。颜色由行自己决定，这里只管形状。
    pub fn icon(self) -> LucideIcon {
        match self {
            Self::General => LucideIcon::Settings,
            Self::Appearance => LucideIcon::Palette,
            Self::Playback => LucideIcon::Play,
            Self::Lyrics => LucideIcon::PenLine,
            Self::ExternalLyrics => LucideIcon::Monitor,
            Self::Shortcuts => LucideIcon::Keyboard,
            Self::Network => LucideIcon::Globe,
            Self::Ai => LucideIcon::Bot,
            Self::MediaSources => LucideIcon::AudioLines,
            Self::Downloads => LucideIcon::Download,
            Self::Storage => LucideIcon::HardDrive,
            Self::Plugins => LucideIcon::Puzzle,
            Self::Misc => LucideIcon::Cog,
            Self::About => LucideIcon::Info,
        }
    }

    /// 导航行的调试选择器（静态字符串：测试只能按 `&'static str` 查位置）。
    pub fn nav_selector(self) -> &'static str {
        match self {
            Self::General => "settings-nav-general",
            Self::Appearance => "settings-nav-appearance",
            Self::Playback => "settings-nav-playback",
            Self::Lyrics => "settings-nav-lyrics",
            Self::ExternalLyrics => "settings-nav-external-lyrics",
            Self::Shortcuts => "settings-nav-shortcuts",
            Self::Network => "settings-nav-network",
            Self::Ai => "settings-nav-ai",
            Self::MediaSources => "settings-nav-media-sources",
            Self::Downloads => "settings-nav-downloads",
            Self::Storage => "settings-nav-storage",
            Self::Plugins => "settings-nav-plugins",
            Self::Misc => "settings-nav-misc",
            Self::About => "settings-nav-about",
        }
    }

    /// 页头标题的调试选择器。
    pub fn title_selector(self) -> &'static str {
        match self {
            Self::General => "settings-title-general",
            Self::Appearance => "settings-title-appearance",
            Self::Playback => "settings-title-playback",
            Self::Lyrics => "settings-title-lyrics",
            Self::ExternalLyrics => "settings-title-external-lyrics",
            Self::Shortcuts => "settings-title-shortcuts",
            Self::Network => "settings-title-network",
            Self::Ai => "settings-title-ai",
            Self::MediaSources => "settings-title-media-sources",
            Self::Downloads => "settings-title-downloads",
            Self::Storage => "settings-title-storage",
            Self::Plugins => "settings-title-plugins",
            Self::Misc => "settings-title-misc",
            Self::About => "settings-title-about",
        }
    }

    /// 页头上那句灰色说明，也是这一页将来放什么的一句话预告。
    pub fn hint(self) -> &'static str {
        match self {
            Self::General => "启动行为、界面语言与默认打开方式",
            Self::Appearance => "主题、字体、动效与界面密度",
            Self::Playback => "播放模式、音质与音频输出设备",
            Self::Lyrics => "歌词来源、逐字对齐与滚动方式",
            Self::ExternalLyrics => "外部歌词文件的查找、编码与匹配",
            Self::Shortcuts => "全局快捷键与播放控制按键",
            Self::Network => "代理、超时与在线服务账号",
            Self::Ai => "模型服务与 AI 辅助能力",
            Self::MediaSources => "本地文件夹与在线媒体源的挂载",
            Self::Downloads => "下载目录、命名规则与并发数",
            Self::Storage => "缓存位置、容量上限与清理",
            Self::Plugins => "已安装插件、更新与权限",
            Self::Misc => "暂未归类的其他开关",
            Self::About => "版本信息、开源许可与更新检查",
        }
    }

    /// 该分区对应的页面内容。
    pub fn page(self, cx: &mut App) -> AnyElement {
        match self {
            Self::General => general::view(cx),
            Self::Appearance => appearance::view(cx),
            Self::Playback => playback::view(cx),
            Self::Lyrics => lyrics::view(cx),
            Self::ExternalLyrics => external_lyrics::view(cx),
            Self::Shortcuts => shortcuts::view(cx),
            Self::Network => network::view(cx),
            Self::Ai => ai::view(cx),
            Self::MediaSources => media_sources::view(cx),
            Self::Downloads => downloads::view(cx),
            Self::Storage => storage::view(cx),
            Self::Plugins => plugins::view(cx),
            Self::Misc => misc::view(cx),
            Self::About => about::view(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// 导航项按设计稿的顺序排，一个不少。
    #[test]
    fn the_sections_follow_the_design_order() {
        let labels: Vec<&str> = Section::ALL.iter().map(|section| section.label()).collect();
        assert_eq!(
            labels,
            [
                "常规设置",
                "外观设置",
                "播放设置",
                "歌词设置",
                "外部歌词",
                "快捷键配置",
                "网络与服务",
                "AI 集成",
                "媒体源配置",
                "下载配置",
                "本地与缓存",
                "插件管理",
                "其他设置",
                "关于软件",
            ]
        );
    }

    /// 键要唯一：导航行、页面、滚动区的元素 id 都拿它拼，撞了两个分区会互相干扰。
    #[test]
    fn every_section_has_a_unique_key() {
        let keys: HashSet<&str> = Section::ALL.iter().map(|section| section.key()).collect();
        assert_eq!(keys.len(), Section::ALL.len(), "分区键重复了");
    }

    /// 每一页的说明都不该是空的：占位卡片就靠它说清这一页将来放什么。
    #[test]
    fn every_section_explains_itself() {
        for section in Section::ALL {
            assert!(
                !section.hint().trim().is_empty(),
                "{} 缺一句说明",
                section.label()
            );
        }
    }
}
