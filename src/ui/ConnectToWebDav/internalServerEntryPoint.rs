//! 内部 WebDAV 登录服务器。
//!
//! 账号密码不该塞进应用窗口里的自绘表单：密码管理器、二步验证、企业 SSO 都在浏览器里，
//! 所以点「WebDAV」卡片时，这里起一个只监听 `127.0.0.1` 的小服务，把 [`connect.html`]
//! 交给系统浏览器，用户填完再把结果收回应用。
//!
//! 生命周期：
//!
//! 1. [`start`] 绑定一个随机端口，生成一次性令牌，页面地址是 `/?t=<令牌>`。
//! 2. 浏览器 GET `/`、`/connect.css`、`/logo.png`，这里直接回打包进二进制的静态文件。
//! 3. 浏览器 POST `/api/connect`，带 `X-FMP-Token` 头；令牌不对一律 403，
//!    防止别的网页借用户浏览器往这个端口塞数据。
//! 4. 校验方式是对目标地址发一次 `PROPFIND`（`Depth: 0`）：207 就算通，
//!    401/403 是账号问题，其他状态码原样报给用户。
//! 5. 结果通过 [`Outcome`] 送回界面；[`Session`] 析构时线程跟着退出。
//!
//! 这个服务只做一次登录，不做目录列表：真正的音乐扫描走应用自己的 WebDAV 客户端。

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// 浏览器页面与样式，随二进制一起打包，运行时不依赖工作目录。
const CONNECT_HTML: &str = include_str!("connect.html");
const CONNECT_CSS: &str = include_str!("connect.css");
/// 应用图标，给页面左上角的品牌标记用。直接取 `assets/icon` 里的图标，
/// 换图标不用再动页面。
const LOGO_PNG: &[u8] = include_bytes!("../../../assets/icon/icon.png");

/// 一次登录最多等这么久。用户放着不管时线程自己收摊，不会一直吊着。
const SESSION_TTL: Duration = Duration::from_secs(10 * 60);
/// 只接受小表单，别让人往本机端口灌数据。
const MAX_BODY: usize = 32 * 1024;
/// 空转时的轮询间隔。
const TICK: Duration = Duration::from_millis(120);

/// `PROPFIND` 的最小请求体：只问这个地址的资源类型，够判断「是不是 WebDAV」。
const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#;

/// 浏览器提交上来的表单。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Form {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub name: String,
}

/// 登录流程的结局。
#[derive(Debug, Clone)]
pub enum Outcome {
    /// 服务器验证通过。
    Connected { name: String, url: String },
    /// 没走到验证就结束了（起不了服务、内部错误等）。
    Failed(String),
    /// 用户在页面上点了取消 / 按了 Esc。
    Cancelled,
}

/// [`Session::poll`] 的结果。
pub enum Poll {
    Outcome(Outcome),
    /// 还在等浏览器。
    Pending,
    /// 监听线程已经退出，之后不会再有结果了。
    Closed,
}

/// 一次登录会话：端口、令牌、结果通道。
pub struct Session {
    port: u16,
    token: String,
    outcome: Receiver<Outcome>,
    stop: Arc<AtomicBool>,
}

impl Session {
    /// 要交给浏览器的地址，令牌在 query 里。
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?t={}", self.port, self.token)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// 问一次有没有结果。界面每 200ms 调一次，不阻塞。
    pub fn poll(&self) -> Poll {
        match self.outcome.try_recv() {
            Ok(outcome) => Poll::Outcome(outcome),
            Err(TryRecvError::Empty) => Poll::Pending,
            Err(TryRecvError::Disconnected) => Poll::Closed,
        }
    }

    /// 用户放弃这次登录：让监听线程尽快退回。
    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 起一次登录会话。端口由系统分配，只绑 `127.0.0.1`。
pub fn start() -> io::Result<Session> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let token = new_token();
    let stop = Arc::new(AtomicBool::new(false));
    let (outcome_tx, outcome_rx) = mpsc::channel();

    let worker_stop = stop.clone();
    let worker_token = token.clone();
    thread::Builder::new()
        .name("fmp-webdav-login".into())
        .spawn(move || serve(listener, worker_token, outcome_tx, worker_stop))?;

    Ok(Session {
        port,
        token,
        outcome: outcome_rx,
        stop,
    })
}

/// 用系统默认浏览器打开地址。测试里直接跳过——`cargo test` 不该弹窗口。
pub fn open_in_browser(url: &str) -> bool {
    if cfg!(test) {
        return true;
    }
    browser_command(url).spawn().is_ok()
}

/// 一次性令牌。只用在本机防跨站提交，不需要密码学强度。
fn new_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let mut value = (nanos as u64) ^ ((nanos >> 64) as u64) ^ (u64::from(std::process::id()) << 32);
    // xorshift 打散：高位为零时纯时间戳看着像可猜的序号。
    value ^= value << 13;
    value ^= value >> 7;
    value ^= value << 17;
    format!("{value:016x}")
}

// ---- 监听线程 ----

fn serve(listener: TcpListener, token: String, outcome: Sender<Outcome>, stop: Arc<AtomicBool>) {
    let deadline = Instant::now() + SESSION_TTL;
    // 非阻塞 accept + 小睡：既能及时响应 `stop`，也不用额外开线程去踢醒它。
    let _ = listener.set_nonblocking(true);

    while !stop.load(Ordering::SeqCst) && Instant::now() < deadline {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                if serve_one(stream, &token, &outcome) {
                    return;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => thread::sleep(TICK),
            Err(_) => return,
        }
    }
}

/// 处理一个连接。返回 `true` 表示这次登录已经结束，线程可以收摊。
fn serve_one(mut stream: TcpStream, token: &str, outcome: &Sender<Outcome>) -> bool {
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(_) => {
            let _ = respond(
                &mut stream,
                400,
                "Bad Request",
                "text/plain; charset=utf-8",
                b"bad request",
            );
            return false;
        }
    };

    match (request.method.as_str(), request.path.as_str()) {
        ("GET" | "HEAD", "/") | ("GET" | "HEAD", "/connect.html") => {
            let _ = respond(
                &mut stream,
                200,
                "OK",
                "text/html; charset=utf-8",
                CONNECT_HTML.as_bytes(),
            );
            false
        }
        ("GET" | "HEAD", "/connect.css") => {
            let _ = respond(
                &mut stream,
                200,
                "OK",
                "text/css; charset=utf-8",
                CONNECT_CSS.as_bytes(),
            );
            false
        }
        ("GET" | "HEAD", "/favicon.ico") => {
            let _ = respond(
                &mut stream,
                204,
                "No Content",
                "text/plain; charset=utf-8",
                b"",
            );
            false
        }
        ("GET" | "HEAD", "/logo.png") => {
            let _ = respond(&mut stream, 200, "OK", "image/png", LOGO_PNG);
            false
        }
        ("POST", "/api/cancel") => {
            let _ = outcome.send(Outcome::Cancelled);
            write_json(&mut stream, 200, &serde_json::json!({ "ok": true }));
            true
        }
        ("POST", "/api/connect") => {
            // 令牌是唯一凭证：别的网页不知道它，就发不进来。
            if request.header("x-fmp-token") != Some(token) {
                write_json(
                    &mut stream,
                    403,
                    &serde_json::json!({
                        "ok": false,
                        "message": "这次连接已经失效，请回到 FireflyMusic 重新点一次 WebDAV。"
                    }),
                );
                return false;
            }

            let form: Form = match serde_json::from_slice(&request.body) {
                Ok(form) => form,
                Err(_) => {
                    write_json(
                        &mut stream,
                        400,
                        &serde_json::json!({ "ok": false, "message": "请求格式不对。" }),
                    );
                    return false;
                }
            };

            match connect(&form) {
                Ok((name, url)) => {
                    let _ = outcome.send(Outcome::Connected {
                        name: name.clone(),
                        url: url.clone(),
                    });
                    write_json(
                        &mut stream,
                        200,
                        &serde_json::json!({ "ok": true, "name": name, "url": url }),
                    );
                    true
                }
                // 失败不结束会话：用户改个密码可以接着提交。
                Err(message) => {
                    write_json(
                        &mut stream,
                        200,
                        &serde_json::json!({ "ok": false, "message": message }),
                    );
                    false
                }
            }
        }
        _ => {
            let _ = respond(
                &mut stream,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                b"not found",
            );
            false
        }
    }
}

// ---- 请求 / 响应 ----

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

fn read_request(stream: &mut TcpStream) -> io::Result<Request> {
    // 克隆出来读：BufReader 会多读一段，之后写响应还得用原来的流。
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut start = String::new();
    if reader.read_line(&mut start)? == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "空请求"));
    }
    let mut parts = start.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let path = target.split('?').next().unwrap_or("/").to_string();

    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            headers.push((key.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }

    let length = headers
        .iter()
        .find(|(key, _)| key == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0)
        .min(MAX_BODY);

    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body)?;
    }

    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

fn respond(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn write_json(stream: &mut TcpStream, status: u16, value: &serde_json::Value) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        _ => "Error",
    };
    let body = value.to_string();
    let _ = respond(
        stream,
        status,
        reason,
        "application/json; charset=utf-8",
        body.as_bytes(),
    );
}

// ---- 校验 WebDAV ----

/// 地址合法就先打一次 `PROPFIND`，成功才认为这个来源可用。
fn connect(form: &Form) -> Result<(String, String), String> {
    let url = form.url.trim();
    if url.is_empty() {
        return Err("请填写服务器地址。".into());
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("服务器地址要以 http:// 或 https:// 开头。".into());
    }

    probe(url, form.username.trim(), &form.password)?;
    Ok((display_name(&form.name, url), url.to_string()))
}

fn probe(url: &str, username: &str, password: &str) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .build();

    let mut request = agent
        .request("PROPFIND", url)
        .set("Depth", "0")
        .set("Content-Type", "application/xml; charset=utf-8");
    if !username.is_empty() || !password.is_empty() {
        request = request.set(
            "Authorization",
            &format!("Basic {}", base64(&format!("{username}:{password}"))),
        );
    }

    match request.send_string(PROPFIND_BODY) {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(401 | 403, _)) => {
            Err("用户名或密码不正确，或者这个账号没有读取权限。".into())
        }
        Err(ureq::Error::Status(404, _)) => {
            Err("服务器上没有这个目录，请检查地址末尾的路径。".into())
        }
        Err(ureq::Error::Status(code, _)) => Err(format!(
            "服务器返回 {code}，请确认地址指向的是一个 WebDAV 目录。"
        )),
        Err(ureq::Error::Transport(error)) => {
            Err(format!("连不上服务器：{error}。请检查地址和网络。"))
        }
    }
}

/// 没填名字就拿主机名顶上，总比在音乐库里显示一串 URL 好。
fn display_name(given: &str, url: &str) -> String {
    let given = given.trim();
    if !given.is_empty() {
        return given.to_string();
    }
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or_default();
    if host.is_empty() {
        "WebDAV".into()
    } else {
        host.to_string()
    }
}

/// `HTTP Basic` 里用的 base64。只为这一处，不引依赖。
fn base64(input: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);

        out.push(TABLE[(first >> 2) as usize] as char);
        out.push(TABLE[((first & 0b0000_0011) << 4 | second >> 4) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((second & 0b0000_1111) << 2 | third >> 6) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(third & 0b0011_1111) as usize] as char
        } else {
            '='
        });
    }
    out
}

// ---- 打开浏览器 ----

#[cfg(target_os = "macos")]
fn browser_command(url: &str) -> Command {
    let mut command = Command::new("open");
    command.arg(url);
    command
}

#[cfg(target_os = "windows")]
fn browser_command(url: &str) -> Command {
    let mut command = Command::new("cmd");
    // 第一个空参数是 `start` 的窗口标题位，不能省，否则带引号的 URL 会被当标题。
    command.args(["/C", "start", "", url]);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn browser_command(url: &str) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(url);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_sixteen_hex_digits() {
        let token = new_token();
        assert_eq!(token.len(), 16);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(token, new_token());
    }

    #[test]
    fn base64_matches_the_reference() {
        assert_eq!(base64(""), "");
        assert_eq!(base64("f"), "Zg==");
        assert_eq!(base64("fo"), "Zm8=");
        assert_eq!(base64("foo"), "Zm9v");
        assert_eq!(base64("foob"), "Zm9vYg==");
        assert_eq!(base64("user:pass"), "dXNlcjpwYXNz");
    }

    #[test]
    fn display_name_falls_back_to_the_host() {
        assert_eq!(
            display_name("  我的音乐库 ", "https://dav.example.com/a"),
            "我的音乐库"
        );
        assert_eq!(
            display_name("", "https://dav.example.com/a"),
            "dav.example.com"
        );
        assert_eq!(display_name("", "http://127.0.0.1:8080/"), "127.0.0.1:8080");
    }

    #[test]
    fn connect_rejects_a_bare_host() {
        let form = Form {
            url: "dav.example.com".into(),
            ..Default::default()
        };
        assert!(connect(&form).is_err());
    }

    /// 起一次真会话：页面能取到、样式能取到、没令牌的提交被挡在门外。
    #[test]
    fn a_session_serves_the_page_and_guards_the_api() {
        let session = start().expect("起本机服务");
        let base = format!("http://127.0.0.1:{}", session.port());

        let page = ureq::get(&session.url())
            .call()
            .expect("取登录页")
            .into_string()
            .expect("页面是文本");
        assert!(page.contains("连接 WebDAV 服务器"), "页面里应该有标题");

        let css = ureq::get(&format!("{base}/connect.css"))
            .call()
            .expect("取样式")
            .into_string()
            .expect("样式是文本");
        assert!(css.contains("--foreground"), "样式里应该有主题变量");

        // 品牌标记用的图标得取得到，不然页面上会是个破图。
        let logo = ureq::get(&format!("{base}/logo.png"))
            .call()
            .expect("取图标")
            .into_reader();
        let mut bytes = Vec::new();
        logo.take(64).read_to_end(&mut bytes).expect("读图标");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "回的应该是 PNG");

        let denied = ureq::post(&format!("{base}/api/connect")).send_string("{}");
        match denied {
            Err(ureq::Error::Status(403, _)) => {}
            other => panic!("没带令牌的提交应该 403，实际 {other:?}"),
        }

        assert!(matches!(session.poll(), Poll::Pending));
        session.shutdown();
    }

    /// 带令牌提交到假 WebDAV：验证 → 结果回到应用这一整条路。
    #[test]
    fn a_submission_round_trips_through_the_server() {
        // 假服务器只回 207 Multi-Status，够让 `probe` 认为「这是 WebDAV」。
        let dav = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("假 WebDAV");
        let dav_port = dav.local_addr().expect("端口").port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = dav.accept() {
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(b"HTTP/1.1 207 Multi-Status\r\nContent-Length: 0\r\n\r\n");
            }
        });

        let session = start().expect("起本机服务");
        let token = session
            .url()
            .split("?t=")
            .nth(1)
            .expect("地址里带令牌")
            .to_string();

        let payload = format!(
            r#"{{"url":"http://127.0.0.1:{dav_port}/music","username":"me","password":"pw","name":""}}"#
        );
        let reply = ureq::post(&format!("http://127.0.0.1:{}/api/connect", session.port()))
            .set("X-FMP-Token", &token)
            .set("Content-Type", "application/json")
            .send_string(&payload)
            .expect("提交表单")
            .into_string()
            .expect("回包是文本");
        let reply: serde_json::Value = serde_json::from_str(&reply).expect("回包是 JSON");
        assert_eq!(reply["ok"], true);

        match session.poll() {
            Poll::Outcome(Outcome::Connected { name, url }) => {
                assert!(name.starts_with("127.0.0.1"), "没填名字就用主机名：{name}");
                assert!(url.ends_with("/music"));
            }
            _ => panic!("应该收到 Connected"),
        }
    }
}
