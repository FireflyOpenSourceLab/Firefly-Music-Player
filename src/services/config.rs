//! 配置文件：`config.json` + 它所在的 data 目录。
//!
//! 目录按平台规则走：
//!
//! | 平台    | 位置 |
//! | ------- | ---- |
//! | Windows | 程序所在目录下的 `data\`（绿色版：整个文件夹拷走，设置跟着走） |
//! | macOS   | `~/Library/Application Support/Fmp-data/` |
//! | Linux   | `$XDG_DATA_HOME/Fmp-data/`，没设就是 `~/.local/share/Fmp-data/` |
//!
//! 文件里只放「下次启动还要用的东西」：挂载过的音乐库文件夹、音量、循环模式、外观。
//! 播放队列、播放位置、搜索框内容这类一次性的界面状态不写。
//!
//! 两条写盘规矩：
//!
//! - **防抖**：拖音量会连着改几十次，所以走 [`touch`] —— 最后一次改动 400ms 后才落盘；
//! - **原子替换**：先写 `config.json.tmp` 再改名，中途掉电也不会留下半个 JSON。

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

use crate::audio;
use crate::pages::mainwindow::library;
use crate::ui::now_playing::RepeatMode;
use crate::ui::theme::{Appearance as UiAppearance, UiTheme};

/// 文件名。
pub const FILE_NAME: &str = "config.json";
/// Windows 的目录名：程序目录下的 `data`。
const DIR_PORTABLE: &str = "data";
/// macOS / Linux 的目录名：系统应用数据目录下的 `Fmp-data`。
const DIR_SYSTEM: &str = "Fmp-data";
/// 文件格式版本：以后结构变了，靠它决定怎么迁移旧文件。
const FORMAT_VERSION: u32 = 1;
/// 防抖窗口：安静这么久才真正写盘。
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// 整份配置。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 格式版本，见 [`FORMAT_VERSION`]。
    pub version: u32,
    /// 音乐库。
    pub library: Library,
    /// 设置项。
    pub settings: Settings,
}

/// 音乐库：挂了哪些文件夹、上次选的是哪一个。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// 挂载的文件夹，按添加顺序。
    pub folders: Vec<PathBuf>,
    /// 左栏上次选中的下标。
    pub selected: usize,
}

/// 设置项。
///
/// 只放已经有真实实现、能被读回来应用的项；设置页里还是占位的分类
/// （插件、下载……）等接了实现再往这里加字段。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 音量，`0..=1`。
    pub volume: f32,
    /// 循环模式。
    pub repeat: Repeat,
    /// 亮暗色：默认跟随系统。
    pub appearance: Appearance,
}

/// 亮暗色的三种选法。
///
/// 默认 [`Appearance::System`]：系统换到深色，程序跟着换，用户不用管。
/// 选 [`Appearance::Light`] / [`Appearance::Dark`] 才是钉死一个。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// 跟随操作系统。
    #[default]
    System,
    /// 始终浅色。
    Light,
    /// 始终深色。
    Dark,
}

impl From<Appearance> for UiAppearance {
    fn from(appearance: Appearance) -> Self {
        match appearance {
            Appearance::System => UiAppearance::System,
            Appearance::Light => UiAppearance::Light,
            Appearance::Dark => UiAppearance::Dark,
        }
    }
}

impl From<UiAppearance> for Appearance {
    fn from(appearance: UiAppearance) -> Self {
        match appearance {
            UiAppearance::System => Appearance::System,
            UiAppearance::Light => Appearance::Light,
            UiAppearance::Dark => Appearance::Dark,
        }
    }
}

/// 循环模式在文件里的写法：`"off"` / `"all"` / `"one"`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    /// 不循环。
    #[default]
    Off,
    /// 列表循环。
    All,
    /// 单曲循环。
    One,
}

impl From<RepeatMode> for Repeat {
    fn from(mode: RepeatMode) -> Self {
        match mode {
            RepeatMode::Off => Self::Off,
            RepeatMode::All => Self::All,
            RepeatMode::One => Self::One,
        }
    }
}

impl From<Repeat> for RepeatMode {
    fn from(repeat: Repeat) -> Self {
        match repeat {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            library: Library::default(),
            settings: Settings::default(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: audio::DEFAULT_VOLUME,
            repeat: Repeat::Off,
            appearance: Appearance::System,
        }
    }
}

impl Global for Config {}

// ---- 启动与读盘 ----

/// 读配置并放进全局；目录已经在了就顺手保证文件存在（`data/config.json` 可看可改）。
///
/// **目录本身不在这里建**：首次启动的欢迎流程还没被确认，提前把目录落下来会让
/// `is_first_run()` 立刻变假 —— 用户中途退出，下次启动就不再欢迎他了。
/// 建目录是 [`ensure_data_dir`] 的事，由「开始」按钮触发。
pub fn init(cx: &mut App) -> Config {
    let path = config_path();
    let config = read(&path);
    let dir_exists = path.parent().is_some_and(Path::exists);
    if dir_exists
        && !path.exists()
        && let Err(error) = write(&path, &config)
    {
        eprintln!("创建配置文件失败（{}）：{error}", path.display());
    }
    cx.set_global(config.clone());
    config
}

/// 当前内存里的那份配置。
pub fn current(cx: &App) -> Config {
    cx.try_global::<Config>().cloned().unwrap_or_default()
}

/// 从磁盘读一份。文件不存在就是默认值；内容坏了也退到默认值，
/// 但会先把原文件留一份 `config.json.bak`，免得用户手改的东西被下一次写盘冲掉。
pub fn read(path: &Path) -> Config {
    let Ok(text) = fs::read_to_string(path) else {
        return Config::default();
    };
    match serde_json::from_str::<Config>(&text) {
        Ok(mut config) => {
            config.normalize();
            config
        }
        Err(error) => {
            eprintln!(
                "配置文件解析失败，改用默认值（{}）：{error}",
                path.display()
            );
            let _ = fs::copy(path, path.with_extension("json.bak"));
            Config::default()
        }
    }
}

/// 写一份：建目录 → 写临时文件 → 改名覆盖。
pub fn write(path: &Path, config: &Config) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|error| format!("建目录 {} 失败：{error}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(config).map_err(|error| error.to_string())?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text.as_bytes())
        .map_err(|error| format!("写 {} 失败：{error}", temp.display()))?;
    fs::rename(&temp, path).map_err(|error| format!("改名到 {} 失败：{error}", path.display()))
}

impl Config {
    /// 把读进来的值修回合法范围：音量夹到 `0..=1`、文件夹去空去重、选中下标别越界。
    fn normalize(&mut self) {
        self.version = FORMAT_VERSION;

        if !self.settings.volume.is_finite() {
            self.settings.volume = audio::DEFAULT_VOLUME;
        }
        self.settings.volume = self.settings.volume.clamp(0., 1.);

        let mut unique: Vec<PathBuf> = Vec::with_capacity(self.library.folders.len());
        for path in self.library.folders.drain(..) {
            if path.as_os_str().is_empty() || unique.contains(&path) {
                continue;
            }
            unique.push(path);
        }
        self.library.folders = unique;

        if self.library.selected >= self.library.folders.len() {
            self.library.selected = 0;
        }
    }
}

// ---- 写盘的触发 ----

/// 有一趟写盘在等：这期间再改只更新内存，不重复排队。
///
/// 放在全局里而不是 `static`：它跟着 App 一起销毁，测试里换一个 App 就是一份新的。
#[derive(Default)]
struct SaveQueue(std::cell::Cell<bool>);

impl Global for SaveQueue {}

/// 「配置变了」——立刻更新全局，安排一次防抖写盘。
///
/// 音量、循环模式、挂载的文件夹都在全局状态里，所以这里直接从全局收一份快照，
/// 调用方不需要自己拼 [`Config`]。
pub fn touch(cx: &mut App) {
    cx.set_global(snapshot(cx));
    if cx.try_global::<SaveQueue>().is_none() {
        cx.set_global(SaveQueue::default());
    }
    if cx.global_mut::<SaveQueue>().0.replace(true) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.update(|cx| {
            if let Some(queue) = cx.try_global::<SaveQueue>() {
                queue.0.set(false);
            }
            let config = snapshot(cx);
            cx.set_global(config.clone());
            if let Err(error) = write(&config_path(), &config) {
                eprintln!("写配置文件失败：{error}");
            }
        });
    })
    .detach();
}

/// 立刻写盘，不等防抖（测试和「马上要退出」的场合用）。
pub fn flush(cx: &mut App) -> Result<(), String> {
    let config = snapshot(cx);
    cx.set_global(config.clone());
    write(&config_path(), &config)
}

/// 从全局状态拼出要落盘的那份配置。
fn snapshot(cx: &App) -> Config {
    let library = library::state(cx);
    Config {
        version: FORMAT_VERSION,
        library: Library {
            folders: library.folders,
            selected: library.selected,
        },
        settings: Settings {
            volume: audio::volume(cx),
            repeat: audio::state(cx).repeat.into(),
            appearance: UiTheme::appearance(cx).into(),
        },
    }
}

// ---- 目录 ----

/// data 目录（Windows 是程序目录下的 `data`，其他平台见模块文档）。
///
/// `FMP_DATA_DIR` 可以把它整个指到别处（便携用法、排查问题时用）；
/// 跑测试时永远走 `target/test-data` —— `cargo test` 会把整个 `Player` 建起来，
/// 不能让它去写用户真正的应用数据目录，更不能顺手扫描用户真实的音乐文件夹。
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FMP_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if cfg!(test) {
        return PathBuf::from("target/test-data");
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    resolve_dir(
        exe_dir,
        home_dir(),
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
    )
}

/// 配置文件的完整路径。
pub fn config_path() -> PathBuf {
    data_dir().join(FILE_NAME)
}

/// 是不是第一次跑：data 目录还不存在。
///
/// 用它决定要不要先弹欢迎窗口。注意判断的是**目录**而不是 `config.json`：
/// 目录在、文件被用户删了，说明他至少跑过一次，不该再被当成新手。
pub fn is_first_run() -> bool {
    is_first_run_at(&data_dir())
}

/// 目录不存在就是首次运行。抽出来是为了能在测试里喂一个假路径。
fn is_first_run_at(dir: &Path) -> bool {
    !dir.exists()
}

/// 建 data 目录（欢迎窗口点「开始」时先落一步，免得用户点完什么都没发生）。
pub fn ensure_data_dir() -> Result<PathBuf, String> {
    let dir = data_dir();
    fs::create_dir_all(&dir).map_err(|error| format!("建目录 {} 失败：{error}", dir.display()))?;
    Ok(dir)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// 目录规则本身。参数是为了能在测试里喂假的家目录 / exe 路径。
fn resolve_dir(exe_dir: Option<PathBuf>, home: Option<PathBuf>, xdg: Option<PathBuf>) -> PathBuf {
    if cfg!(target_os = "windows") {
        // 绿色版：程序放哪儿，数据就在哪儿。
        return exe_dir
            .unwrap_or_else(|| PathBuf::from("."))
            .join(DIR_PORTABLE);
    }
    if cfg!(target_os = "macos") {
        return home
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("Library/Application Support")
            .join(DIR_SYSTEM);
    }
    // Linux 及其他 unix：XDG。XDG_DATA_HOME 必须是绝对路径才作数。
    let base = xdg
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| home.join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(DIR_SYSTEM)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试用的临时目录：放在 target 下，不碰系统临时目录。
    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from("target/test-config").join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("建测试目录");
        dir
    }

    #[test]
    fn directory_follows_platform_rules() {
        let dir = resolve_dir(
            Some(PathBuf::from("/opt/firefly")),
            Some(PathBuf::from("/home/me")),
            Some(PathBuf::from("/xdg")),
        );
        if cfg!(target_os = "windows") {
            assert_eq!(dir, PathBuf::from("/opt/firefly").join("data"));
        } else if cfg!(target_os = "macos") {
            assert_eq!(
                dir,
                PathBuf::from("/home/me")
                    .join("Library/Application Support")
                    .join("Fmp-data")
            );
        } else {
            assert_eq!(dir, PathBuf::from("/xdg").join("Fmp-data"));
        }
        assert_eq!(config_path().file_name().unwrap(), FILE_NAME);
    }

    #[test]
    fn linux_ignores_relative_xdg() {
        if !cfg!(target_os = "linux") {
            return;
        }
        let dir = resolve_dir(
            None,
            Some(PathBuf::from("/home/me")),
            Some(PathBuf::from("rel")),
        );
        assert_eq!(dir, PathBuf::from("/home/me/.local/share/Fmp-data"));
    }

    /// 首次运行看的是「目录在不在」，不是「配置文件在不在」。
    #[test]
    fn first_run_follows_the_directory() {
        let dir = scratch("first-run");
        assert!(!is_first_run_at(&dir), "刚建好的目录不算首次运行");
        let missing = dir.join("还没有这个目录");
        assert!(is_first_run_at(&missing), "目录不存在才是首次运行");
    }

    #[test]
    fn round_trip() {
        let config = Config {
            version: FORMAT_VERSION,
            library: Library {
                folders: vec![PathBuf::from("/music/a"), PathBuf::from("/music/b")],
                selected: 1,
            },
            settings: Settings {
                volume: 0.35,
                repeat: Repeat::One,
                appearance: Appearance::Dark,
            },
        };
        let dir = scratch("round-trip");
        let path = dir.join(FILE_NAME);
        write(&path, &config).expect("写盘");
        assert_eq!(read(&path), config);

        // 落盘的是能读的 JSON，而且留了换行与缩进。
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"repeat\": \"one\""));
        assert!(text.contains("\"appearance\": \"dark\""));
        assert!(text.contains('\n'));
    }

    #[test]
    fn missing_fields_use_defaults() {
        let dir = scratch("partial");
        let path = dir.join(FILE_NAME);
        fs::write(&path, r#"{"library":{"folders":["/music/a"]}}"#).unwrap();
        let config = read(&path);
        assert_eq!(config.version, FORMAT_VERSION);
        assert_eq!(config.library.folders, vec![PathBuf::from("/music/a")]);
        assert_eq!(config.library.selected, 0);
        assert_eq!(config.settings.volume, audio::DEFAULT_VOLUME);
        assert_eq!(config.settings.repeat, Repeat::Off);
        assert_eq!(
            config.settings.appearance,
            Appearance::System,
            "老配置没有 appearance 字段，默认跟随系统"
        );
    }

    #[test]
    fn broken_file_falls_back_and_keeps_a_copy() {
        let dir = scratch("broken");
        let path = dir.join(FILE_NAME);
        fs::write(&path, "{ 这不是 JSON").unwrap();
        let config = read(&path);
        assert_eq!(config, Config::default());
        assert!(dir.join("config.json.bak").exists(), "坏文件要留一份备份");
    }

    #[test]
    fn normalize_clamps_out_of_range_values() {
        let dir = scratch("normalize");
        let path = dir.join(FILE_NAME);
        fs::write(
            &path,
            r#"{"library":{"folders":["/a","/a","",""],"selected":9},"settings":{"volume":7.5}}"#,
        )
        .unwrap();
        let config = read(&path);
        assert_eq!(config.settings.volume, 1.0);
        assert_eq!(config.library.folders, vec![PathBuf::from("/a")]);
        assert_eq!(config.library.selected, 0);
    }

    #[test]
    fn repeat_maps_to_playback_mode() {
        for (repeat, mode) in [
            (Repeat::Off, RepeatMode::Off),
            (Repeat::All, RepeatMode::All),
            (Repeat::One, RepeatMode::One),
        ] {
            assert_eq!(RepeatMode::from(repeat), mode);
            assert_eq!(Repeat::from(mode), repeat);
        }
    }

    /// 快照从全局状态里收：音乐库文件夹 + 音量 + 循环模式。
    ///
    /// 只比对内容不写盘：测试进程共用同一个 data 目录，落了盘会串到别的测试里
    /// （`Player::new` 会读它恢复音乐库）。
    #[gpui_kit::test]
    fn snapshot_collects_library_and_settings(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            cx.set_global(library::LibraryState {
                folders: vec![PathBuf::from("/music/a")],
                selected: 0,
                ..Default::default()
            });
            let config = snapshot(cx);
            assert_eq!(config.version, FORMAT_VERSION);
            assert_eq!(config.library.folders, vec![PathBuf::from("/music/a")]);
            assert_eq!(config.settings.volume, audio::DEFAULT_VOLUME);
            assert_eq!(config.settings.repeat, Repeat::Off);
            assert_eq!(config.settings.appearance, Appearance::System);
        });
    }

    /// 外观在配置与 UI 之间一一对应，默认跟随系统。
    #[test]
    fn appearance_maps_both_ways() {
        for (saved, ui) in [
            (Appearance::System, UiAppearance::System),
            (Appearance::Light, UiAppearance::Light),
            (Appearance::Dark, UiAppearance::Dark),
        ] {
            assert_eq!(UiAppearance::from(saved), ui);
            assert_eq!(Appearance::from(ui), saved);
        }
        assert_eq!(Settings::default().appearance, Appearance::System);
    }

    /// 启动时把配置里的文件夹装回音乐库，并扫出里面能认的音频。
    #[gpui_kit::test]
    fn restore_scans_the_saved_folder(cx: &mut gpui_kit::TestAppContext) {
        let dir = scratch("restore");
        fs::write(dir.join("a - b.wav"), b"").expect("造一个空音频文件");

        cx.update(|cx| {
            library::restore(
                cx,
                &Library {
                    folders: vec![dir.clone()],
                    selected: 0,
                },
            );
        });
        cx.run_until_parked();

        cx.update(|cx| {
            let state = library::state(cx);
            assert_eq!(state.folders, vec![dir]);
            assert_eq!(state.files.len(), 1, "扫到了那个 .wav");
            assert_eq!(state.files[0].title, "b", "「艺人 - 曲名」按文件名拆开");
            assert_eq!(state.files[0].artist.as_deref(), Some("a"));
        });
    }
}
