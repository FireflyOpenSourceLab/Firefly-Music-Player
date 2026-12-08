//! 应用自带图标的资源表。
//!
//! Lucide 图标由 `LucideAssetSource` 提供；`assets/icon` 下的图标也走同一个
//! `AssetSource`，这样窗口只需要注册一次资源，`svg()` 就能按路径取到图。
//!
//! 路径统一挂在 `icons/app/` 命名空间下，避免和 Lucide 的 `icons/lucide/` 撞车。

use std::borrow::Cow;

use gpui_icons::LucideAssetSource;
use gpui_kit::{AssetSource, Result, SharedString};

/// 应用图标在资源表里的路径前缀。
pub const APP_ICON_NAMESPACE: &str = "icons/app/";

/// osu! 谱面来源卡片用的图标。
pub const OSU_ICON: &str = "icons/app/osu.svg";

/// `assets/icon` 与 Lucide 图标合并后的资源表。
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path.strip_prefix(APP_ICON_NAMESPACE) {
            Some("osu.svg") => Ok(Some(Cow::Borrowed(include_bytes!(
                "../../assets/icon/osu.svg"
            )))),
            _ => LucideAssetSource.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        LucideAssetSource.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_osu_icon_is_embedded_and_lucide_still_resolves() {
        let svg = AppAssets
            .load(OSU_ICON)
            .expect("读图标不该出错")
            .expect("osu.svg 应该打包进二进制");
        assert!(
            svg.starts_with(b"<svg") || svg.starts_with(b"<?xml"),
            "取到的应该是 SVG 源码"
        );

        // Lucide 的图标仍然从这个资源表里出。
        let lucide = AppAssets
            .load("icons/lucide/folder.svg")
            .expect("读 Lucide 图标不该出错")
            .expect("folder 图标应该存在");
        assert!(!lucide.is_empty());

        // 未知路径按「没有」处理，而不是报错。
        assert!(AppAssets.load("icons/app/missing.svg").unwrap().is_none());
    }
}
