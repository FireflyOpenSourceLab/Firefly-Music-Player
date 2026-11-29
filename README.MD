<div align="center">

<img src="assets/icon/png/icon_256x256.png" width="112" alt="FireflyMusic" />

# FireflyMusic · 萤火音乐

一个用 Rust + GPUI 从零自绘的桌面音乐播放器：本地曲库、内嵌封面、贴桌面的歌词卡片。

[![Rust][badge-rust]][repo]
[![License][badge-license]](LICENSE)
[![Platform][badge-platform]][repo]
[![Status][badge-status]][repo]

[![GPUI][badge-gpui]][repo]
[![gpui-kit][badge-gpui-kit]][repo]
[![rodio][badge-rodio]][repo]
[![lofty][badge-lofty]][repo]

</div>

---

## 这是什么

FireflyMusic 是一个还在搭建中的桌面音乐播放器。界面不用 WebView，也不套 WinUI / AppKit 的原生控件，而是用 [GPUI](https://gpui.rs)（Zed 编辑器的 GPU 渲染 UI 框架）直接画出来：自绘标题栏、自绘侧边栏、自绘浮动播放栏，连滑块和弹窗都是自己的实现。

解码交给 rodio，标签交给 lofty，剩下的——扫描、封面缓存、歌词对齐、桌面层窗口——都在这一个仓库里。

<div align="center">
<table>
<tr><td align="center" width="25%">🎵<br /><b>本地曲库</b><br />多文件夹挂载</td>
<td align="center" width="25%">🖼️<br /><b>内嵌封面</b><br />异步按需读取</td>
<td align="center" width="25%">📝<br /><b>桌面歌词</b><br />贴在最底层</td>
<td align="center" width="25%">🎚️<br /><b>标签可写</b><br />改完写回文件</td></tr>
</table>
</div>

## 功能

| 能力 | 状态 | 说明 |
| --- | :---: | --- |
| 本地曲库 | ✅ | 挂载多个文件夹，后台线程扫描，切换文件夹时按代次丢弃过期结果；识别 mp3 / wav / flac / m4a / aac / ogg / opus / aiff / aif / ape / wma |
| 播放 | ✅ | rodio 解码到系统默认输出；播放 / 暂停、上一首 / 下一首、拖动进度、音量、三态循环（关 → 列表 → 单曲） |
| 内嵌封面 | ✅ | 渲染路径只查缓存，未命中排队让唯一的后台任务批量读盘，三态缓存让「没有封面」的歌不会每帧重读 |
| 元数据编辑 | ✅ | 标题 / 艺术家 / 专辑 / 专辑艺术家 / 年份 / 流派 / 音轨号 / 碟号 + 封面，一起写回 ID3v2 / Vorbis Comments / MP4 ilst |
| 歌词 | ✅ | 读取同目录同名 `.lrc` 并在浮动栏滚动显示；内置编辑器支持 LRC ↔ TTML 互转，保存时写 `.lrc` 与内嵌歌词标签 |
| 桌面歌词 | ✅ | macOS / Windows 上贴到桌面层的卡片：透明无边框、点击不抢焦点、不进任务栏、每个空间都在（Linux 暂为空实现） |
| 媒体来源 | ✅ | 本地文件夹 + WebDAV。WebDAV 的登录在系统浏览器里完成，本机服务用一次性 token 把结果收回应用 |
| 在线匹配 | ✅ | 洛雪生态：咪咕搜索拿曲目与 LRC，`lx-music-api-server` 取直链，网易云公开接口兜底 |
| 配置持久化 | ✅ | `config.json` 防抖 + 原子写入；文件坏了自动备份并退回默认值 |
| 外观 | ✅ | 跟随系统的浅色 / 深色主题、内置 HarmonyOS Sans、Lucide 图标集 |
| 系统托盘 | ✅ | 原生托盘菜单：曲目信息、播放控制、打开窗口、退出 |
| 主页 / 艺术家 / 专辑 / 收藏 | 🚧 | 占位页，版式已定型 |
| 设置项 | 🚧 | 14 个分区的导航与页面骨架已就位，开关还没连到实现 |
| 播放列表 / 搜索 / 全局快捷键 / 插件 / 下载 / AI | 📋 | 规划中 |

## 技术栈

| 层 | 选型 |
| --- | --- |
| 语言 | Rust，edition 2024 |
| UI | [GPUI](https://gpui.rs) 0.3（`gpui-pre-platform`）+ [gpui-kit](https://crates.io/crates/gpui-kit) 0.10 组件层 |
| 音频 | rodio 0.21 + symphonia（额外打开 ALAC / AIFF） |
| 标签 | lofty 0.25（ID3v2 / Vorbis Comments / MP4 ilst / APE，按容器自动选择） |
| 网络 | ureq 2（WebDAV `PROPFIND`、在线歌词与直链） |
| 托盘 | gpui-tray 0.3 |
| 图标 / 字体 | gpui-icons（Lucide）+ HarmonyOS Sans（OFL） |
| 数据 | serde + serde_json |

## 快速开始

需要 Rust **1.85+**（edition 2024）。

```bash
git clone https://github.com/FireflyOpenSourceLab/Firefly-Music-Player.git
cd Firefly-Music-Player
cargo run --release
```

首次运行是空曲库：在「音乐库 → 添加文件夹」里选本地目录，或者选 WebDAV 走浏览器登录。

平台情况：

- **macOS**：主要开发与验证平台，需要 Xcode Command Line Tools。
- **Windows**：可编译运行，桌面歌词用 `WS_EX_NOACTIVATE` + `HWND_BOTTOM` 压到 z 序最底。
- **Linux**：能编译，桌面歌词的层级调序还没实现，行为待验证。

## 配置与数据目录

`config.json` 的位置随平台走：

| 平台 | 目录 |
| --- | --- |
| Windows | `<程序所在目录>/data/`（便携） |
| macOS | `~/Library/Application Support/Fmp-data/` |
| Linux | `$XDG_DATA_HOME/Fmp-data/`，未设置时是 `~/.local/share/Fmp-data/` |

设环境变量 `FMP_DATA_DIR` 可以改道（调试多份配置时很有用）。

```json
{
  "version": 1,
  "library": { "folders": ["/Users/me/Music"], "selected": 0 },
  "settings": { "volume": 0.5, "repeat": "off" }
}
```

`repeat` 取 `off` / `all` / `one`；`volume` 是 `0..=1`。写入是 400ms 防抖后 tmp → rename 的原子替换，退出时还会再 flush 一次。

## 项目结构

```text
src/
├── main.rs                主窗口、浮动播放栏、侧边栏与动作分发
├── audio.rs               rodio 播放引擎：设备、Sink、进度计时器
├── tray_menu.rs           系统托盘菜单
├── pages/
│   ├── mainwindow/        主页 / 音乐库 / 艺术家 / 专辑 / 收藏 / 元数据弹窗
│   ├── desktop_lyrics/    贴桌面的歌词卡片（位置计算 + macOS/Windows 层级调序）
│   ├── lyricseditor/      歌词编辑器（LRC ↔ TTML）
│   └── settings/          设置窗口的 14 个分区
├── services/
│   ├── config.rs          config.json 的读写与防抖落盘
│   ├── covers.rs          封面缓存（按需加载 + 三态）
│   ├── tags.rs            标签读写
│   └── lx.rs              洛雪音源接入
└── ui/                    主题、按钮、输入框、侧边栏、弹窗、WebDAV 登录页
```

运行测试：

```bash
cargo test
```

界面相关测试用 gpui-kit 的 headless 渲染器跑，会真的布局、真的点、真的截图比对。

## 路线图

- [x] 曲库扫描、播放、封面、元数据写回
- [x] 歌词显示 / 编辑 / 桌面歌词
- [x] WebDAV 来源、洛雪音源匹配
- [ ] 主页、艺术家、专辑、收藏的真实内容
- [ ] 设置项接线（外观、播放、歌词、网络……）
- [ ] 播放队列与搜索
- [ ] 全局快捷键、插件、下载

## 参与

项目还在早期，接口和界面都会动。提 issue 之前先看一眼 [docs/lx-source.md](docs/lx-source.md)——洛雪那套「音源」的三层结构在里面写清楚了：搜索、歌词直链、自定义脚本各归谁管。

代码风格跟着仓库现有注释走：写「为什么」，别写「是什么」。

## 许可

[MIT](LICENSE) © 2026 Project Timemium Community & 嘉靖动画公社

## 致谢

界面框架 [GPUI](https://gpui.rs) 与组件库 [gpui-kit](https://crates.io/crates/gpui-kit)、解码 [rodio](https://crates.io/crates/rodio)、标签 [lofty](https://crates.io/crates/lofty)、图标 [Lucide](https://lucide.dev)、字体 [HarmonyOS Sans](https://developer.harmonyos.com)（SIL OFL）。

[repo]: https://github.com/FireflyOpenSourceLab/Firefly-Music-Player
[badge-rust]: https://img.shields.io/badge/Rust-edition%202024-000000?style=flat-square&logo=rust&logoColor=white
[badge-gpui]: https://img.shields.io/badge/UI-GPUI%200.3-4B8BBE?style=flat-square&logo=zedindustries&logoColor=white
[badge-gpui-kit]: https://img.shields.io/badge/components-gpui--kit%200.10-00BFA6?style=flat-square
[badge-rodio]: https://img.shields.io/badge/audio-rodio%200.21-D97757?style=flat-square
[badge-lofty]: https://img.shields.io/badge/tags-lofty%200.25-C9A227?style=flat-square
[badge-license]: https://img.shields.io/badge/license-MIT-22C55E?style=flat-square
[badge-platform]: https://img.shields.io/badge/platform-macOS%20%7C%20Windows-8957E5?style=flat-square
[badge-status]: https://img.shields.io/badge/status-WIP-FF8A3D?style=flat-square
