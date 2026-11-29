//! 应用页面。
//!
//! 目录结构与窗口一一对应：`mainwindow` 放主窗口的页面，`lyricseditor` 放歌词编辑器
//! 窗口，`settings` 放设置窗口，`desktop_lyrics` 放桌面常驻歌词窗口。主窗口里的页面
//! 由 `main.rs` 依据侧边栏当前选中项分发，另外三个窗口各自在自己模块里开窗。

pub mod desktop_lyrics;

#[path = "mainwindow/lib.rs"]
pub mod mainwindow;

pub mod lyricseditor;

pub mod settings;
