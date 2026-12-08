pub mod app;
pub mod app_theme;
pub mod assets;
pub mod button;
/// WebDAV 登录：本机内部服务器 + 交给浏览器的表单页。
///
/// 目录名是 `ConnectToWebDav`（和设计稿一致），这里显式指路径，
/// 免得模块名跟着目录名变成大驼峰。
#[path = "ConnectToWebDav/internalServerEntryPoint.rs"]
pub mod connect_to_webdav;
pub mod dialog;
pub mod input;
pub mod kbd;
pub mod menu;
pub mod now_playing;
pub mod scroll_area;
pub mod sidebar;
pub mod theme;
pub mod tooltip;
