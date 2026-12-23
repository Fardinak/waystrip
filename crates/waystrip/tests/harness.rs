//! A fake `waystripd` speaking the real session protocol to the real `waystrip`
//! binary, with fake devices (`WAYSTRIP_FAKE_DEVICES=1`): a memfd laid out
//! like the panel's dumb buffer, and a pipe of raw `input_event`s.
//!
//! Tests that need `/usr/bin/quickshell` are `#[ignore]`d; run them with
//! `cargo test -p waystrip --test harness -- --ignored --test-threads=1`.
//! `WAYSTRIP_TEST_GPU=1` runs them all with `gpu = true`; `WAYSTRIP_TEST_LOG`
//! sets waystrip's log filter.
//! Screenshots go to `$WAYSTRIP_TEST_OUT` (default: the target directory).

use std::io::{BufRead, BufReader, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::sys::signal::{kill, Signal};
use nix::sys::socket::{
    accept, bind, listen, socket, AddressFamily, Backlog, SockFlag, SockType, UnixAddr,
};
use nix::unistd::Pid;
use waystrip_proto::{BacklightLevel, ClientMsg, Received, ServerMsg, PROTOCOL_VERSION};

const WIDTH: usize = 2008;
const HEIGHT: usize = 60;
const PITCH: usize = 64;

const KEY_F1: u16 = 59;
const KEY_F12: u16 = 88;
const KEY_VOLUMEUP: u16 = 115;
const KEY_PLAYPAUSE: u16 = 164;
const KEY_PRINT: u16 = 210;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// `config` with the GPU on; `WAYSTRIP_TEST_GPU` already sees to that.
fn with_gpu(config: &str) -> String {
    match std::env::var_os("WAYSTRIP_TEST_GPU").is_some_and(|v| v == "1") {
        true => config.to_owned(),
        false => format!("gpu = true\n{config}"),
    }
}

fn have_quickshell() -> bool {
    Command::new("quickshell")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

pub fn out_dir() -> PathBuf {
    let dir = std::env::var_os("WAYSTRIP_TEST_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_TARGET_TMPDIR")).to_path_buf());
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Harness {
    dir: PathBuf,
    listener: OwnedFd,
    conn: Option<OwnedFd>,
    child: Child,
    panel: Option<OwnedFd>,
    touch: Option<OwnedFd>,
    ping: u64,
    /// `min_brightness` in the config.
    min_nits: u32,
    /// Other processes to stop at the end: the private bus and its player.
    helpers: Vec<Child>,
}

impl Harness {
    /// Starts waystrip in a private runtime dir. `config` is config.toml.
    fn start(config: Option<&str>) -> Harness {
        Harness::start_with(config, None)
    }

    /// With `media`, a player is playing on the harness's session bus; its
    /// items are the player's KEY=VALUE arguments (see fake-player.py).
    fn start_with(config: Option<&str>, media: Option<&[&str]>) -> Harness {
        Harness::start_env(config, media, &[])
    }

    /// With `env` for waystrip.
    fn start_env(config: Option<&str>, media: Option<&[&str]>, env: &[(&str, &str)]) -> Harness {
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").expect("XDG_RUNTIME_DIR"));
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = runtime.join(format!("qwt-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        std::fs::create_dir_all(dir.join("config/waystrip")).unwrap();
        let gpu = std::env::var_os("WAYSTRIP_TEST_GPU").is_some_and(|v| v == "1");
        let config = match gpu {
            true => Some(format!("gpu = true\n{}", config.unwrap_or_default())),
            false => config.map(str::to_owned),
        };
        if let Some(config) = config {
            std::fs::write(dir.join("config/waystrip/config.toml"), config).unwrap();
        }
        let session = dir.join("s.sock");
        let listener = socket(
            AddressFamily::Unix,
            SockType::SeqPacket,
            SockFlag::SOCK_CLOEXEC,
            None,
        )
        .unwrap();
        bind(listener.as_raw_fd(), &UnixAddr::new(&session).unwrap()).unwrap();
        listen(&listener, Backlog::new(4).unwrap()).unwrap();

        // The shell connects to the bus only once, as it starts.
        let helpers = media.map_or_else(Vec::new, |args| play_media(&dir, args));

        let log = std::fs::File::create(dir.join("waystrip.log")).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_waystrip"))
            .env("XDG_RUNTIME_DIR", &dir)
            .env("XDG_CONFIG_HOME", dir.join("config"))
            // Its own bus, which only exists with `media`: what plays on the
            // desktop would show on the bar and move its keys.
            .env("DBUS_SESSION_BUS_ADDRESS", bus_address(&dir))
            .env("WAYSTRIP_DATA_DIR", repo().join("share/waystrip"))
            .env(waystrip_proto::SOCKET_ENV, &session)
            .env("WAYSTRIP_FAKE_DEVICES", "1")
            .envs(env.iter().copied())
            .env(
                "RUST_LOG",
                std::env::var("WAYSTRIP_TEST_LOG").unwrap_or_else(|_| "info".into()),
            )
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        Harness {
            dir,
            listener,
            conn: None,
            child,
            panel: None,
            touch: None,
            ping: 0,
            min_nits: 0,
            helpers,
        }
    }

    /// The controls the player received, one per line.
    fn player_log(&self) -> String {
        std::fs::read_to_string(self.dir.join("player.log")).unwrap_or_default()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("waystrip.log")).unwrap_or_default()
    }

    fn pid(&self) -> i32 {
        self.child.id() as i32
    }

    fn accept(&mut self) {
        assert!(
            readable(self.listener.as_fd(), Duration::from_secs(10)),
            "waystrip never connected\n{}",
            self.log()
        );
        let fd = accept(self.listener.as_raw_fd()).unwrap();
        // SAFETY: accept returned a new fd.
        let fd = unsafe { <OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fd) };
        self.conn = Some(fd);
        assert_eq!(
            self.recv(Duration::from_secs(5)),
            Some(ClientMsg::Hello {
                version: PROTOCOL_VERSION
            })
        );
        self.send(
            &ServerMsg::Hello {
                version: PROTOCOL_VERSION,
            },
            &[],
        );
    }

    fn send(&self, message: &ServerMsg, fds: &[i32]) {
        waystrip_proto::send(self.conn.as_ref().unwrap().as_raw_fd(), message, fds).unwrap();
    }

    /// Next message other than Pong; None on timeout. Panics on EOF.
    fn recv(&mut self, timeout: Duration) -> Option<ClientMsg> {
        let deadline = Instant::now() + timeout;
        loop {
            let fd = self.conn.as_ref().unwrap();
            if !readable(
                fd.as_fd(),
                deadline.saturating_duration_since(Instant::now()),
            ) {
                return None;
            }
            match waystrip_proto::recv::<ClientMsg>(fd.as_raw_fd()).unwrap() {
                Received::Message(ClientMsg::Pong { .. }, _) => continue,
                Received::Message(message, _) => return Some(message),
                Received::Empty => continue,
                Received::Closed => panic!("waystrip disconnected\n{}", self.log()),
            }
        }
    }

    fn expect(&mut self, wanted: ClientMsg, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            match self.recv(deadline.saturating_duration_since(Instant::now())) {
                Some(message) if message == wanted => return,
                Some(other) => eprintln!("(skipping {other:?} while waiting for {wanted:?})"),
                None => panic!("no {wanted:?} within {timeout:?}\n{}", self.log()),
            }
        }
    }

    /// Asserts nothing but pongs arrive for `duration`.
    fn quiet(&mut self, duration: Duration) {
        if let Some(message) = self.recv(duration) {
            panic!("unexpected {message:?}\n{}", self.log());
        }
    }

    /// Pings and waits for the pong, as waystripd's hang detection does.
    fn ping(&mut self) {
        self.ping += 1;
        let seq = self.ping;
        self.send(&ServerMsg::Ping { seq }, &[]);
        let fd = self.conn.as_ref().unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while readable(
            fd.as_fd(),
            deadline.saturating_duration_since(Instant::now()),
        ) {
            if let Received::Message(ClientMsg::Pong { seq: got }, _) =
                waystrip_proto::recv::<ClientMsg>(fd.as_raw_fd()).unwrap()
            {
                if got == seq {
                    return;
                }
            }
        }
        panic!("no pong");
    }

    /// Every handover is answered with the configured minimum brightness.
    fn expect_min_brightness(&mut self) {
        let min_nits = Some(self.min_nits);
        let level = BacklightLevel::On;
        self.expect(
            ClientMsg::Backlight { level, min_nits },
            Duration::from_secs(5),
        );
    }

    /// Sends Devices: a fresh memfd panel and touch pipe.
    fn grant(&mut self) {
        let panel =
            nix::sys::memfd::memfd_create(c"panel", nix::sys::memfd::MemFdCreateFlag::MFD_CLOEXEC)
                .unwrap();
        nix::unistd::ftruncate(&panel, (PITCH * 4 * WIDTH) as i64).unwrap();
        let (touch_read, touch_write) = nix::unistd::pipe().unwrap();
        self.send(
            &ServerMsg::Devices,
            &[panel.as_raw_fd(), touch_read.as_raw_fd()],
        );
        self.panel = Some(panel);
        self.touch = Some(touch_write);
        self.expect_min_brightness();
    }

    fn revoke(&mut self) {
        self.send(
            &ServerMsg::Revoked {
                reason: waystrip_proto::RevokeReason::SessionInactive,
            },
            &[],
        );
        self.touch = None;
    }

    /// The panel contents, rotated back to landscape XRGB.
    fn frame(&self) -> Vec<u32> {
        let mut bytes = vec![0u8; PITCH * 4 * WIDTH];
        nix::sys::uio::pread(self.panel.as_ref().unwrap(), &mut bytes, 0).unwrap();
        let portrait: Vec<u32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        let mut frame = vec![0; WIDTH * HEIGHT];
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                frame[y * WIDTH + x] = portrait[x * PITCH + (HEIGHT - 1 - y)];
            }
        }
        frame
    }

    fn screenshot(&self, name: &str) -> (PathBuf, Vec<u32>) {
        let frame = self.frame();
        let path = out_dir().join(name);
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        let rgb: Vec<u8> = frame
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        writer.write_image_data(&rgb).unwrap();
        eprintln!("screenshot: {}", path.display());
        (path, frame)
    }

    fn touch_events(&self, events: &[(u16, u16, i32)]) {
        let mut bytes = Vec::new();
        for &(kind, code, value) in events {
            bytes.extend_from_slice(&[0u8; 16]);
            bytes.extend_from_slice(&kind.to_ne_bytes());
            bytes.extend_from_slice(&code.to_ne_bytes());
            bytes.extend_from_slice(&value.to_ne_bytes());
        }
        nix::unistd::write(self.touch.as_ref().unwrap(), &bytes).unwrap();
    }

    fn touch_down(&self, slot: i32, x: i32, y: i32) {
        self.touch_events(&[
            (3, 0x2f, slot),
            (3, 0x39, slot + 100),
            (3, 0x35, x),
            (3, 0x36, y),
            (0, 0, 0),
        ]);
    }

    fn touch_move(&self, slot: i32, x: i32) {
        self.touch_events(&[(3, 0x2f, slot), (3, 0x35, x), (0, 0, 0)]);
    }

    fn touch_up(&self, slot: i32) {
        self.touch_events(&[(3, 0x2f, slot), (3, 0x39, -1), (0, 0, 0)]);
    }

    fn tap_expect(&mut self, x: i32, code: u16) {
        self.touch_down(0, x, 30);
        self.expect(
            ClientMsg::Key {
                code,
                pressed: true,
            },
            Duration::from_secs(3),
        );
        self.touch_up(0);
        self.expect(
            ClientMsg::Key {
                code,
                pressed: false,
            },
            Duration::from_secs(3),
        );
    }

    fn control(&self) -> BufReader<UnixStream> {
        let stream = UnixStream::connect(self.dir.join("waystrip/control.sock")).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        BufReader::new(stream)
    }

    /// The shell process (waystrip's only child).
    fn shell_pid(&self) -> Option<i32> {
        let children =
            std::fs::read_to_string(format!("/proc/{0}/task/{0}/children", self.pid())).ok()?;
        children.split_whitespace().next()?.parse().ok()
    }

    fn wait_for_shell(&self, not: Option<i32>, timeout: Duration) -> i32 {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(pid) = self.shell_pid().filter(|&pid| Some(pid) != not) {
                return pid;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("no (new) shell within {timeout:?}\n{}", self.log());
    }

    fn wait_for_content(&self, timeout: Duration) -> Vec<u32> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let frame = self.frame();
            if frame.iter().filter(|&&p| p & 0xffffff != 0).count() > 1000 {
                std::thread::sleep(Duration::from_millis(500));
                return self.frame();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("panel stayed black\n{}", self.log());
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = kill(Pid::from_raw(self.pid()), Signal::SIGTERM);
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && self.child.try_wait().ok().flatten().is_none() {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        for helper in self.helpers.iter_mut().rev() {
            let _ = helper.kill();
            let _ = helper.wait();
        }
        if std::thread::panicking() {
            eprintln!("--- waystrip log ---\n{}", self.log());
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bus_address(dir: &Path) -> String {
    format!("unix:path={}", dir.join("bus").display())
}

/// Starts a session bus and a playing media player on it.
fn play_media(dir: &Path, args: &[&str]) -> Vec<Child> {
    let config = dir.join("bus.conf");
    std::fs::write(
        &config,
        format!(
            r#"<busconfig><type>session</type><listen>{}</listen><policy context="default">
            <allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/>
            </policy></busconfig>"#,
            bus_address(dir)
        ),
    )
    .unwrap();
    let bus = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .arg("--nofork")
        .spawn()
        .unwrap();
    wait_until("the bus", || dir.join("bus").exists());
    let log = dir.join("player.log");
    let player = Command::new("python3")
        .arg(repo().join("crates/waystrip/tests/fake-player.py"))
        .arg(&log)
        .args(args)
        .env("DBUS_SESSION_BUS_ADDRESS", bus_address(dir))
        .spawn()
        .unwrap();
    wait_until("the player", || {
        std::fs::read_to_string(&log).is_ok_and(|l| l.contains("ready"))
    });
    vec![bus, player]
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn readable(fd: std::os::fd::BorrowedFd, timeout: Duration) -> bool {
    let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
    let timeout = PollTimeout::try_from(timeout.as_millis().min(60_000) as i32).unwrap();
    poll(&mut fds, timeout).unwrap_or(0) > 0
}

fn cpu_ticks(pid: i32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let fields: Vec<&str> = stat
        .rsplit_once(')')
        .map(|(_, rest)| rest.split_whitespace().collect())
        .unwrap_or_default();
    // utime and stime are fields 14 and 15; `rest` starts at field 3.
    fields
        .get(11)
        .and_then(|u| u.parse::<u64>().ok())
        .unwrap_or(0)
        + fields
            .get(12)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
}

/// CPU use of each pid over `duration`, in percent of one core.
fn cpu_percent(pids: &[i32], duration: Duration) -> Vec<f64> {
    // SAFETY: sysconf has no preconditions.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    let before: Vec<u64> = pids.iter().map(|&p| cpu_ticks(p)).collect();
    std::thread::sleep(duration);
    pids.iter()
        .zip(before)
        .map(|(&p, b)| (cpu_ticks(p) - b) as f64 / hz / duration.as_secs_f64() * 100.0)
        .collect()
}

/// Time the GPU spent on each pid's work so far, by the i915 and xe drivers'
/// fdinfo. A client's fds are listed once each, so take the largest per client.
fn gpu_time(pid: i32) -> Duration {
    let mut clients = std::collections::HashMap::new();
    let files = std::fs::read_dir(format!("/proc/{pid}/fdinfo"));
    for file in files.into_iter().flatten().flatten() {
        let text = std::fs::read_to_string(file.path()).unwrap_or_default();
        let field = |name| {
            text.lines()
                .find_map(|l| l.strip_prefix(name)?.split_whitespace().next())
                .and_then(|v| v.parse::<u64>().ok())
        };
        if let (Some(id), Some(ns)) = (field("drm-client-id:"), field("drm-engine-render:")) {
            let known = clients.entry(id).or_insert(0);
            *known = ns.max(*known);
        }
    }
    Duration::from_nanos(clients.values().sum())
}

/// Proportional memory use in MiB.
fn pss_mib(pid: i32) -> f64 {
    std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix("Pss:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .map_or(0.0, |kib: f64| kib / 1024.0)
}

// ---- tests that need no shell -------------------------------------------

#[test]
fn without_a_surface_nothing_is_acquired_and_keys_are_refused() {
    let mut h = Harness::start(Some("command = [\"sleep\", \"1000\"]\n"));
    h.accept();
    h.ping();
    let mut control = h.control();
    let mut line = String::new();
    control.read_line(&mut line).unwrap();
    // `needsEsc` follows the machine running the test.
    assert!(
        line.starts_with("{\"type\":\"state\",\"fn\":false,\"display\":false,\"needsEsc\":"),
        "{line}"
    );
    control
        .get_mut()
        .write_all(b"{\"type\":\"key\",\"key\":\"F1\"}\n")
        .unwrap();
    line.clear();
    control.read_line(&mut line).unwrap();
    assert!(line.contains("not active"), "{line}");
    control
        .get_mut()
        .write_all(b"{\"type\":\"backlight\",\"level\":\"dim\"}\n")
        .unwrap();
    line.clear();
    control.read_line(&mut line).unwrap();
    assert!(line.contains("not active"), "{line}");
    h.send(&ServerMsg::Fn { pressed: true }, &[]);
    line.clear();
    control.read_line(&mut line).unwrap();
    assert!(line.contains("\"fn\":true"), "{line}");
    h.quiet(Duration::from_millis(500));
}

#[test]
fn reconnects_when_waystripd_appears_late_and_after_it_restarts() {
    let mut h = Harness::start(Some("command = [\"sleep\", \"1000\"]\n"));
    std::thread::sleep(Duration::from_millis(1500));
    h.accept();
    h.conn = None; // waystripd "crashes"
    h.accept();
    h.ping();
}

#[test]
fn sigterm_exits_fast() {
    let mut h = Harness::start(Some("command = [\"sleep\", \"1000\"]\n"));
    h.accept();
    let shell = h.wait_for_shell(None, Duration::from_secs(5));
    let start = Instant::now();
    kill(Pid::from_raw(h.pid()), Signal::SIGTERM).unwrap();
    let status = h.child.wait().unwrap();
    assert!(status.success(), "{status}");
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
    assert!(kill(Pid::from_raw(shell), None).is_err(), "shell survived");
}

/// This only needs the config and a grant, but a grant needs
/// something mapped, so this runs the default shell.
#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn minimum_brightness_is_sent_and_replaces_dim() {
    if !have_quickshell() {
        return;
    }
    let mut h = Harness::start(Some("[backlight]\nmin_brightness = 60\n"));
    h.min_nits = 60;
    h.accept();
    h.expect(ClientMsg::Acquire, Duration::from_secs(10));
    for _ in 0..2 {
        h.grant();
        h.revoke();
    }
    h.grant();
    h.wait_for_content(Duration::from_secs(5));
    let mut control = h.control();
    control
        .get_mut()
        .write_all(b"{\"type\":\"backlight\",\"level\":\"dim\"}\n")
        .unwrap();
    h.expect(
        ClientMsg::Backlight {
            level: BacklightLevel::On,
            min_nits: None,
        },
        Duration::from_secs(2),
    );
}

// ---- tests that run the real Quickshell ---------------------------------

fn quickshell_harness() -> Option<Harness> {
    if !have_quickshell() {
        eprintln!("quickshell not installed; skipping");
        return None;
    }
    let h = Harness::start(std::env::var("WAYSTRIP_TEST_CONFIG").ok().as_deref());
    Some(show_shell(h))
}

fn can_play_media() -> bool {
    let has_python = Command::new("python3")
        .args(["-c", "from gi.repository import Gio"])
        .status()
        .is_ok_and(|s| s.success());
    let has_bus = Command::new("dbus-daemon")
        .arg("--version")
        .output()
        .is_ok();
    if !have_quickshell() || !has_python || !has_bus {
        eprintln!("needs quickshell, dbus-daemon and python-gobject; skipping");
        return false;
    }
    true
}

fn show_shell(mut h: Harness) -> Harness {
    h.accept();
    h.expect(ClientMsg::Acquire, Duration::from_secs(20));
    h.grant();
    h.wait_for_content(Duration::from_secs(10));
    h
}

/// Centres of keys in the default shell (see share/waystrip/touchbar/shell.qml
/// and modules/ControlStrip.qml). Closed, the strip ends with the chevron, brightness,
/// keyboard backlight and volume keys, 104 wide and 3 apart; open, it ends
/// with volume up.
const CHEVRON_X: i32 = 2008 - 3 * 107 - 73 / 2;
const BRIGHTNESS_X: i32 = 2008 - 52 - 2 * 107;
const OPEN_VOLUMEUP_X: i32 = 2008 - 52;
const OPEN_CLOSE_X: i32 = 40;
/// After the 80 wide close key and one of the five equal gaps, (2008 - 1242) / 5.
const OPEN_SCREENSHOT_X: i32 = 80 + 153 + 52;
/// The three volume keys, a gap and next come after it.
const OPEN_PLAYPAUSE_X: i32 = OPEN_VOLUMEUP_X - 2 * 107 - 104 - 153 - 107;
fn open_strip(h: &Harness) {
    h.touch_down(0, CHEVRON_X, 30);
    h.touch_up(0);
    std::thread::sleep(Duration::from_millis(700));
}
fn f_key_x(n: i32) -> i32 {
    let width = (2008 - 11 * 8) as f64 / 12.0;
    ((n - 1) as f64 * (width + 8.0) + width / 2.0) as i32
}

#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn default_shell_renders_and_sends_keys() {
    let Some(mut h) = quickshell_harness() else {
        return;
    };
    assert!(
        h.log().contains("default") || h.log().contains("share/waystrip"),
        "{}",
        h.log()
    );
    let (_, normal) = h.screenshot("touchbar-normal.png");
    // The keys go up to the edges of the screen.
    for (x, y) in [
        (BRIGHTNESS_X as usize, 0),
        (BRIGHTNESS_X as usize, HEIGHT - 1),
        (WIDTH - 1, HEIGHT / 2),
    ] {
        assert_ne!(normal[y * WIDTH + x] & 0xffffff, 0, "nothing at {x},{y}");
    }
    h.ping();

    // The chevron opens the control strip.
    open_strip(&h);
    let (_, open) = h.screenshot("touchbar-open.png");
    assert_ne!(normal, open, "the chevron did not open the strip");
    h.tap_expect(OPEN_VOLUMEUP_X, KEY_VOLUMEUP);
    h.tap_expect(OPEN_SCREENSHOT_X, KEY_PRINT);
    h.tap_expect(OPEN_PLAYPAUSE_X, KEY_PLAYPAUSE);

    // Sliding off a key releases it; the drag stays with the surface.
    h.touch_down(1, OPEN_PLAYPAUSE_X, 30);
    h.expect(
        ClientMsg::Key {
            code: KEY_PLAYPAUSE,
            pressed: true,
        },
        Duration::from_secs(3),
    );
    h.touch_move(1, 1000);
    h.expect(
        ClientMsg::Key {
            code: KEY_PLAYPAUSE,
            pressed: false,
        },
        Duration::from_secs(3),
    );
    h.touch_up(1);
    h.quiet(Duration::from_millis(300));

    h.send(&ServerMsg::Fn { pressed: true }, &[]);
    std::thread::sleep(Duration::from_millis(700));
    let (_, function) = h.screenshot("touchbar-fn.png");
    assert_ne!(open, function, "Fn did not change the row");
    h.tap_expect(f_key_x(1), KEY_F1);
    h.tap_expect(f_key_x(12), KEY_F12);
    h.send(&ServerMsg::Fn { pressed: false }, &[]);
    std::thread::sleep(Duration::from_millis(700));
    h.tap_expect(OPEN_PLAYPAUSE_X, KEY_PLAYPAUSE);

    // A held key is released when the display goes away; nothing more is sent.
    h.touch_down(0, OPEN_PLAYPAUSE_X, 30);
    h.expect(
        ClientMsg::Key {
            code: KEY_PLAYPAUSE,
            pressed: true,
        },
        Duration::from_secs(3),
    );
    h.revoke();
    std::thread::sleep(Duration::from_millis(500));
    h.grant();
    let again = h.wait_for_content(Duration::from_secs(5));
    let differing: Vec<usize> = (0..again.len()).filter(|&i| again[i] != open[i]).collect();
    if let (Some(first), Some(last)) = (differing.first(), differing.last()) {
        h.screenshot("touchbar-regrant.png");
        panic!(
            "{} pixels differ after the new device, x {}..{}",
            differing.len(),
            first % WIDTH,
            last % WIDTH
        );
    }
    h.quiet(Duration::from_millis(500));

    h.touch_down(0, OPEN_CLOSE_X, 30);
    h.touch_up(0);
    h.quiet(Duration::from_millis(700));
    let closed = h.frame();
    assert_ne!(open, closed, "the strip did not close");
}

/// Tapping the brightness key shows its slider; a tap anywhere else on the bar
/// closes it and does nothing more. (It doesn't touch the slider itself: that
/// would change the machine's real brightness through logind.)
#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn slider_closes_on_a_tap_outside() {
    let Some(mut h) = quickshell_harness() else {
        return;
    };
    std::thread::sleep(Duration::from_millis(500));
    // The clock and battery may change meanwhile.
    let differing = |a: &[u32], b: &[u32]| {
        (0..a.len())
            .filter(|&i| i % WIDTH >= 340 && a[i] != b[i])
            .count()
    };
    let normal = h.frame();

    h.touch_down(0, BRIGHTNESS_X, 30);
    h.touch_up(0);
    std::thread::sleep(Duration::from_millis(600));
    let (_, shown) = h.screenshot("touchbar-slider.png");
    assert!(
        differing(&normal, &shown) > 0,
        "the brightness key showed no slider"
    );

    h.touch_down(0, 200, 30);
    h.touch_up(0);
    std::thread::sleep(Duration::from_millis(600));
    let closed = h.frame();
    let left = differing(&normal, &closed);
    if left > 0 {
        h.screenshot("touchbar-slider-not-closed.png");
        panic!("{left} pixels differ: the slider is still up");
    }
    h.quiet(Duration::from_millis(300));
}

/// The media panel's next key: 28 left of the closed strip. The keys are 84 wide and 3 apart.
const MEDIA_NEXT_X: i32 = 2008 - (73 + 3 * 107) - 28 - 42;
const MEDIA_PLAY_X: i32 = MEDIA_NEXT_X - 87;
const MEDIA_PREVIOUS_X: i32 = MEDIA_PLAY_X - 87;

/// What's playing shows with keys that control that player and a seek bar; a
/// while after pausing it shrinks to the artwork and play/pause.
#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn media_panel_controls_the_player() {
    if !can_play_media() {
        return;
    }
    // Extra fields for the player, one per line, as for a screenshot.
    let fields = std::env::var("WAYSTRIP_TEST_MEDIA").unwrap_or_default();
    let fields: Vec<&str> = fields.lines().collect();
    let mut h = show_shell(Harness::start_with(None, Some(&fields)));
    std::thread::sleep(Duration::from_millis(700));
    let (_, playing) = h.screenshot("touchbar-media.png");

    let tap = |h: &Harness, x| {
        h.touch_down(0, x, 30);
        std::thread::sleep(Duration::from_millis(50));
        h.touch_up(0);
    };
    let received = |h: &Harness, line: &str| {
        wait_until(line, || h.player_log().lines().any(|l| l == line));
    };
    tap(&h, MEDIA_NEXT_X);
    received(&h, "Next");
    tap(&h, MEDIA_PREVIOUS_X);
    received(&h, "Previous");

    // Sliding past the card's end seeks to the end, once the finger lifts.
    h.touch_down(0, 1000, 30);
    h.touch_move(0, 1100);
    h.touch_move(0, 1340);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!h.player_log().contains("SetPosition"), "seeked too early");
    h.touch_up(0);
    received(&h, "SetPosition /track/1 240000000");

    tap(&h, MEDIA_PLAY_X);
    received(&h, "Pause");
    std::thread::sleep(Duration::from_millis(700));
    let (_, paused) = h.screenshot("touchbar-media-paused.png");
    assert_ne!(playing, paused);
    // All of that went to the player, not out as keys.
    h.quiet(Duration::from_millis(300));

    // Where the panel ends, left of the control strip.
    let end = |frame: &[u32]| {
        (0..frame.len())
            .filter(|&i| i % WIDTH < MEDIA_NEXT_X as usize + 50 && frame[i] & 0xffffff != 0)
            .map(|i| i % WIDTH)
            .max()
            .unwrap() as i32
            + 1
    };
    assert_eq!(end(&paused), MEDIA_NEXT_X + 42);
    // NowPlaying's `linger`, then only the artwork and play/pause are left.
    std::thread::sleep(Duration::from_secs(8));
    let (_, small) = h.screenshot("touchbar-media-small.png");
    let small_end = end(&small);
    assert!(small_end < 700, "the panel still ends at {small_end}");
    // The artwork opens it for a while, although nothing plays.
    tap(&h, small_end - 87 - 42);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(
        end(&h.frame()),
        MEDIA_NEXT_X + 42,
        "the artwork didn't open it"
    );
    // PanelHost's `pinTimeout`, and time to slide shut on a busy machine.
    std::thread::sleep(Duration::from_secs(12));
    assert_eq!(end(&h.frame()), small_end, "it stayed open");
    tap(&h, small_end - 42);
    received(&h, "Play");
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(end(&h.frame()), MEDIA_NEXT_X + 42, "playing didn't open it");
    h.quiet(Duration::from_millis(300));
}

/// Images for a pretend clip: `frames` in `colors`, below each other.
fn write_clip(path: &Path, width: usize, colors: &[u32]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, width as u32, (HEIGHT * colors.len()) as u32);
    encoder.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = colors
        .iter()
        .flat_map(|c| {
            std::iter::repeat_n([(c >> 16) as u8, (c >> 8) as u8, *c as u8], width * HEIGHT)
        })
        .flatten()
        .collect();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&rgb).unwrap();
}

/// Spotify's clip plays behind the bar, stops with the music, and is gone in
/// the power saver profile.
#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn spotify_clip_plays_behind_the_bar() {
    if !can_play_media() {
        return;
    }
    const COLORS: [u32; 2] = [0x993311, 0x113399];
    let bar = std::env::temp_dir().join(format!("waystrip-canvas-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bar);
    let copied = Command::new("cp")
        .arg("-r")
        .arg(repo().join("share/waystrip/touchbar"))
        .arg(&bar)
        .status()
        .unwrap();
    assert!(copied.success());
    write_clip(&bar.join("1280.png"), 1280, &COLORS);
    write_clip(&bar.join("2008.png"), 2008, &COLORS);
    write_clip(&bar.join("1080.png"), 1080, &COLORS);
    // Finds the clip at once, and logs what it was asked for.
    std::fs::write(
        bar.join("scripts/canvas.py"),
        format!(
            "import json, sys\nopen('{0}/asked.log', 'a').write(' '.join(sys.argv[1:]) + '\\n')\n\
             print(json.dumps({{w: {{'path': f'{0}/{{w}}.png', 'frames': 2}} for w in ('1080', '1280', '2008')}}))\n",
            bar.display()
        ),
    )
    .unwrap();
    let shell = std::fs::read_to_string(bar.join("shell.qml")).unwrap();
    let on = shell.replace("canvasMode: \"off\"", "canvasMode: \"full\"");
    assert_ne!(shell, on);
    std::fs::write(bar.join("shell.qml"), on).unwrap();

    // The private bus is the system bus too, for a power profile of our own.
    let config = format!(
        "command = [\"sh\", \"-c\", \"DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS \
         exec quickshell -p {}/shell.qml\"]\n",
        bar.display()
    );
    let track = "track=/com/spotify/track/aaaaaaaaaaaaaaaaaaaaaa";
    let next = "next=/com/spotify/track/bbbbbbbbbbbbbbbbbbbbbb";
    let mut h = Harness::start_with(Some(&config), Some(&[track, next]));
    let profile = bar.join("profile");
    let mut daemon = Command::new("python3")
        .arg(repo().join("crates/waystrip/tests/fake-power-profiles.py"))
        .arg(&profile)
        .env("DBUS_SESSION_BUS_ADDRESS", bus_address(&h.dir))
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    BufReader::new(daemon.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready, "ready\n");
    h.helpers.push(daemon);
    let h = show_shell(h);

    // Which of the frames show during a second.
    let seen = |h: &Harness| {
        let mut seen = [false; 2];
        for _ in 0..50 {
            let frame = h.frame();
            for (seen, color) in seen.iter_mut().zip(COLORS) {
                *seen |= frame.iter().filter(|&&p| p & 0xffffff == color).count() > 1000;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        seen
    };
    std::thread::sleep(Duration::from_millis(500));
    h.screenshot("touchbar-canvas.png");
    assert_eq!(seen(&h), [true, true], "the clip doesn't play");
    let asked = std::fs::read_to_string(bar.join("asked.log")).unwrap();
    assert!(asked.starts_with("aaaaaaaaaaaaaaaaaaaaaa "), "{asked}");
    let sizes = match std::env::var_os("WAYSTRIP_TEST_GPU").is_some_and(|v| v == "1") {
        true => " 15 1080x52\n",
        false => " 15 1280x60 2008x60\n",
    };
    assert!(asked.ends_with(sizes), "{asked}");

    let tap = |x| {
        h.touch_down(0, x, 30);
        std::thread::sleep(Duration::from_millis(50));
        h.touch_up(0);
        std::thread::sleep(Duration::from_millis(500));
    };
    tap(MEDIA_PLAY_X);
    let paused = seen(&h);
    assert_ne!(paused[0], paused[1], "one frame stays while paused");
    tap(MEDIA_PLAY_X);
    assert_eq!(seen(&h), [true, true], "it doesn't go on");

    // How much of the clip shows, over a second: red and blue add up to the
    // same in both frames.
    let gap = WIDTH * 30 + (CHEVRON_X - 36 - 14) as usize;
    let levels = |h: &Harness| {
        let mut levels = std::collections::BTreeSet::new();
        for _ in 0..100 {
            let p = h.frame()[gap];
            levels.insert((p >> 16 & 0xff) + (p & 0xff));
            std::thread::sleep(Duration::from_millis(10));
        }
        levels
    };
    // The next track has the same clip, which just goes on.
    h.touch_down(0, MEDIA_NEXT_X, 30);
    std::thread::sleep(Duration::from_millis(50));
    h.touch_up(0);
    assert_eq!(Vec::from_iter(levels(&h)), [0xaa]);
    let asked = std::fs::read_to_string(bar.join("asked.log")).unwrap();
    assert!(asked.contains("\nbbbbbbbbbbbbbbbbbbbbbb "), "{asked}");

    std::fs::write(&profile, "power-saver").unwrap();
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(seen(&h), [false, false], "the clip shows in power saver");
    let lookups = || {
        std::fs::read_to_string(bar.join("asked.log"))
            .unwrap()
            .lines()
            .count()
    };
    assert_eq!(lookups(), 2);
    std::fs::write(&profile, "balanced").unwrap();
    let levels = levels(&h);
    assert_eq!(levels.first(), Some(&0));
    assert_eq!(levels.last(), Some(&0xaa));
    assert!(levels.len() > 4, "no fade in: {levels:?}");
    assert_eq!(seen(&h), [true, true], "the clip didn't come back");
    drop(h);
    let _ = std::fs::remove_dir_all(&bar);
}

/// The control strip's keys are frosted glass over a clip: it shows blurred
/// inside them and sharp between them.
#[test]
#[ignore = "runs /usr/bin/quickshell; needs a GPU"]
fn gpu_keys_are_frosted_glass() {
    if !can_play_media() {
        return;
    }
    let bar = std::env::temp_dir().join(format!("waystrip-glass-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bar);
    let copied = Command::new("cp")
        .arg("-r")
        .arg(repo().join("share/waystrip/touchbar"))
        .arg(&bar)
        .status()
        .unwrap();
    assert!(copied.success());
    // Another clip, as for a screenshot: "FRAMES PATH".
    let other = std::env::var("WAYSTRIP_TEST_CLIP").ok();
    let (frames, clip) = match &other {
        Some(clip) => clip.split_once(' ').unwrap(),
        None => ("1", "stripes.png"),
    };
    // Stripes 8 px wide.
    let file = std::fs::File::create(bar.join("stripes.png")).unwrap();
    let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Grayscale);
    let stripes: Vec<u8> = (0..WIDTH * HEIGHT)
        .map(|i| (i % WIDTH / 8 % 2 * 160) as u8)
        .collect();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&stripes).unwrap();
    writer.finish().unwrap();
    std::fs::write(
        bar.join("scripts/canvas.py"),
        format!(
            "import json\nprint(json.dumps({{'1080': {{'path': '{}', 'frames': {frames}}}}}))\n",
            bar.join(clip).display()
        ),
    )
    .unwrap();
    std::fs::copy(
        repo().join("crates/waystrip/tests/fake-text-input.py"),
        bar.join("scripts/text-input.py"),
    )
    .unwrap();
    std::fs::write(
        bar.join("field"),
        "{\"type\":\"field\",\"id\":7,\"active\":true,\"suggests\":false}\n",
    )
    .unwrap();
    let art = bar.join("art.png");
    write_clip(&art, 200, &[0xe05a9c]);
    let shell = std::fs::read_to_string(bar.join("shell.qml")).unwrap();
    let on = shell
        .replace("canvasMode: \"off\"", "canvasMode: \"full\"")
        .replace("bool emoji: false", "bool emoji: true");
    assert_ne!(shell, on);
    std::fs::write(bar.join("shell.qml"), on).unwrap();
    let config = with_gpu(&format!(
        "command = [\"quickshell\", \"-p\", \"{0}/shell.qml\"]\n[env]\n\
         DBUS_SYSTEM_BUS_ADDRESS = \"unix:path=/nonexistent\"\n\
         WAYSTRIP_DESKTOP_WAYLAND_DISPLAY = \"{0}/field\"\nXDG_STATE_HOME = \"{0}/state\"\n",
        bar.display()
    ));
    let track = "track=/com/spotify/track/aaaaaaaaaaaaaaaaaaaaaa";
    let art = format!("art=file://{}", art.display());
    let h = show_shell(Harness::start_with(Some(&config), Some(&[track, &art])));
    std::thread::sleep(Duration::from_millis(1000));
    let (_, frame) = h.screenshot("touchbar-glass.png");
    h.touch_down(0, BRIGHTNESS_X, 30);
    std::thread::sleep(Duration::from_millis(300));
    let (_, pressed) = h.screenshot("touchbar-glass-pressed.png");
    h.touch_up(0);
    std::thread::sleep(Duration::from_millis(400));
    let (_, slider) = h.screenshot("touchbar-glass-slider.png");
    std::thread::sleep(Duration::from_millis(2200));
    // The key left of the strip opens the emoji.
    h.touch_down(0, CHEVRON_X - 36 - 28 - 52, 30);
    std::thread::sleep(Duration::from_millis(50));
    h.touch_up(0);
    std::thread::sleep(Duration::from_millis(900));
    let (_, emoji) = h.screenshot("touchbar-glass-emoji.png");
    h.send(&ServerMsg::Fn { pressed: true }, &[]);
    std::thread::sleep(Duration::from_millis(400));
    let (_, fn_row) = h.screenshot("touchbar-glass-fn.png");
    assert!(!h.log().contains("ShaderEffect"), "{}", h.log());
    drop(h);
    let _ = std::fs::remove_dir_all(&bar);
    if other.is_some() {
        return;
    }

    // The darkest and brightest of a row below the icons.
    let range = |frame: &[u32], from: i32, to: i32| {
        let row = &frame[WIDTH * 52 + from as usize..WIDTH * 52 + to as usize];
        let blue = row.iter().map(|p| p & 0xff);
        (blue.clone().min().unwrap(), blue.max().unwrap())
    };
    for (what, solid, frame, from, to) in [
        ("key", 0x2e, &frame, BRIGHTNESS_X - 50, BRIGHTNESS_X + 50),
        ("slider", 0x1e, &slider, 2008 - 380, 2008 - 80),
        ("emoji", 0x2e, &emoji, 440, 500),
        ("F1", 0x2e, &fn_row, 20, 120),
    ] {
        let (dark, bright) = range(frame, from, to);
        assert!(bright - dark < 12, "{what} not blurred: {dark} to {bright}");
        assert!(dark > solid, "{what} hides the clip: {dark}");
    }
    // The artwork's corners are cut off, so the clip shows there.
    let art = frame.iter().position(|p| p & 0xffffff == 0xe05a9c).unwrap() % WIDTH;
    let art_at = |x: usize, y: usize| frame[y * WIDTH + x] & 0xffffff;
    let first = (0..WIDTH).find(|&x| art_at(x, 30) == 0xe05a9c).unwrap();
    assert!(art > first, "square corners");
    for (x, y) in [(first, 0), (first + 1, 1), (first, 59)] {
        let p = art_at(x, y);
        assert!((p >> 16).abs_diff(p & 0xff) < 8, "corner {x},{y}: {p:06x}");
    }
    let left = CHEVRON_X - 36;
    assert_eq!(range(&frame, left - 20, left - 2), (0, 160), "beside them");
    // A pressed key is lit, most where the finger is.
    let at = |x: i32| range(&pressed, x, x + 1).0;
    let (middle, side) = (at(BRIGHTNESS_X), at(BRIGHTNESS_X + 48));
    assert!(middle > side + 30, "no glow: {middle}, {side} at the side");
    assert!(side > at(BRIGHTNESS_X + 107) + 20, "only the glow: {side}");
}

/// Centres of the default shell's idle keys that are `width` wide.
fn keys_of_width(frame: &[u32], width: usize) -> Vec<i32> {
    // Below the labels and the emoji, above the rounded corners.
    let row = &frame[WIDTH * 48..WIDTH * 49];
    let mut keys = Vec::new();
    let mut x = 0;
    while x < WIDTH {
        let run = row[x..]
            .iter()
            .take_while(|&&p| p & 0xffffff == 0x2c2c2e)
            .count();
        if run == width {
            keys.push((x + run / 2) as i32);
        }
        x += run.max(1);
    }
    keys
}

#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn writing_panel_offers_words_and_emoji() {
    let has_python = Command::new("python3").arg("--version").output().is_ok();
    if !have_quickshell() || !has_python {
        eprintln!("needs quickshell and python3; skipping");
        return;
    }
    // The default shell with both turned on, and a text field of our own.
    let bar = std::env::temp_dir().join(format!("waystrip-writing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bar);
    let copied = Command::new("cp")
        .arg("-r")
        .arg(repo().join("share/waystrip/touchbar"))
        .arg(&bar)
        .status()
        .unwrap();
    assert!(copied.success());
    std::fs::copy(
        repo().join("crates/waystrip/tests/fake-text-input.py"),
        bar.join("scripts/text-input.py"),
    )
    .unwrap();
    let shell = std::fs::read_to_string(bar.join("shell.qml")).unwrap();
    let on = shell
        .replace("bool emoji: false", "bool emoji: true")
        .replace("bool suggestions: false", "bool suggestions: true");
    assert_ne!(shell, on);
    std::fs::write(bar.join("shell.qml"), on).unwrap();

    let field = bar.join("field");
    let set_with = |typed: bool, mode: &str, word: &str, items: &str, more: &str| {
        let line = format!(
            r#"{{"type":"field","id":7,"active":true,"suggests":true,"typed":{typed},"mode":"{mode}","word":"{word}","items":[{items}]{more}}}"#
        );
        // Never seen half written.
        std::fs::write(bar.join("field.new"), line + "\n").unwrap();
        std::fs::rename(bar.join("field.new"), &field).unwrap();
        std::thread::sleep(Duration::from_millis(900));
    };
    let set =
        |typed: bool, mode: &str, word: &str, items: &str| set_with(typed, mode, word, items, "");
    let told = |line: &str| {
        wait_until(line, || {
            std::fs::read_to_string(bar.join("field.log"))
                .is_ok_and(|log| log.lines().any(|l| l == line))
        });
    };
    std::fs::write(&field, "").unwrap();
    let mut h = show_shell(Harness::start(Some(&format!(
        "command = [\"quickshell\", \"-p\", \"{0}/shell.qml\"]\n[env]\n\
         WAYSTRIP_DESKTOP_WAYLAND_DISPLAY = \"{0}/field\"\nXDG_STATE_HOME = \"{0}/state\"\n",
        bar.display()
    ))));
    let tap = |h: &Harness, x| {
        h.touch_down(0, x, 30);
        std::thread::sleep(Duration::from_millis(50));
        h.touch_up(0);
    };

    // Nothing without a text field.
    std::thread::sleep(Duration::from_millis(700));
    assert!(keys_of_width(&h.frame(), 180).is_empty());
    let keys = keys_of_width(&h.frame(), 104).len();

    set(true, "next", "", r#""seeing","the","it""#);
    let (_, next) = h.screenshot("touchbar-words.png");
    let words = keys_of_width(&next, 180);
    assert_eq!(words.len(), 3);
    let shown = keys_of_width(&next, 104);
    assert_eq!(shown.len(), keys + 1);
    // The likeliest is in the middle.
    tap(&h, words[1]);
    told(r#"{"type":"choose","id":7,"text":"seeing"}"#);

    // The box stays where it is, however many there are.
    set(true, "complete", "wh", r#""what""#);
    assert_eq!(keys_of_width(&h.frame(), 180), words);

    set(true, "fix", "tommorow", r#""tomorrow","morrow""#);
    h.screenshot("touchbar-fix.png");
    tap(&h, words[1]);
    told(r#"{"type":"choose","id":7,"text":"tomorrow"}"#);
    tap(&h, words[0]);
    told(r#"{"type":"keep","id":7}"#);

    let emoji = shown[shown.iter().position(|&x| x > words[2]).unwrap()];
    tap(&h, emoji);
    std::thread::sleep(Duration::from_millis(900));
    let (_, grid) = h.screenshot("touchbar-emoji.png");
    assert!(keys_of_width(&grid, 180).is_empty());
    // Left of where the words were is within the grid, whatever the date's width.
    tap(&h, words[0]);
    wait_until("an emoji", || {
        std::fs::read_to_string(bar.join("field.log"))
            .is_ok_and(|log| log.contains(r#""type":"insert""#))
    });
    // The same key closes it.
    tap(&h, emoji);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(keys_of_width(&h.frame(), 180), words);

    // Emoji for the word being typed share the third word's box.
    set_with(
        true,
        "complete",
        "thinking",
        r#""thinkings""#,
        r#","query":"thinking","emoji":["🤔","💭","🗯️"],"found":["🤔","💭","🗯️","🧐"]"#,
    );
    let (_, strip) = h.screenshot("touchbar-words-emoji.png");
    assert_eq!(keys_of_width(&strip, 180), words[..2]);
    tap(&h, words[2]);
    told(r#"{"type":"emoji","id":7,"text":"💭"}"#);
    // The grid has them first.
    tap(&h, emoji);
    std::thread::sleep(Duration::from_millis(900));
    h.screenshot("touchbar-emoji-found.png");
    // The key left of ✕ opens the sections.
    tap(&h, emoji - 52 - 3 - 42);
    std::thread::sleep(Duration::from_millis(500));
    h.screenshot("touchbar-emoji-sections.png");
    tap(&h, emoji);
    h.quiet(Duration::from_millis(300));
    let _ = std::fs::remove_dir_all(&bar);
}

#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn killed_shell_restarts_then_crash_loop_releases() {
    let Some(mut h) = quickshell_harness() else {
        return;
    };
    let first = h.wait_for_shell(None, Duration::from_secs(1));
    kill(Pid::from_raw(first), Signal::SIGKILL).unwrap();
    let second = h.wait_for_shell(Some(first), Duration::from_secs(5));
    eprintln!("restarted: {first} -> {second}");
    // A single quick restart remaps before the release delay: no flapping.
    let start = Instant::now();
    loop {
        match h.recv(Duration::from_millis(200)) {
            None if start.elapsed() > Duration::from_secs(4) => break,
            None => continue,
            Some(ClientMsg::Release) => {
                // Slow machine: then it must come back.
                eprintln!("released during a single restart (slow start)");
                h.expect(ClientMsg::Acquire, Duration::from_secs(10));
                break;
            }
            Some(other) => panic!("unexpected {other:?}"),
        }
    }

    // Keep killing it: the restart delay grows past the release delay.
    let mut pid = second;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let _ = kill(Pid::from_raw(pid), Signal::SIGKILL);
        if let Some(ClientMsg::Release) = h.recv(Duration::from_millis(100)) {
            break;
        }
        assert!(Instant::now() < deadline, "never released\n{}", h.log());
        if let Some(next) = h.shell_pid().filter(|&p| p != pid) {
            pid = next;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("released after the crash loop");
}

#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn stopped_shell_is_detected_and_replaced() {
    let Some(mut h) = quickshell_harness() else {
        return;
    };
    let first = h.wait_for_shell(None, Duration::from_secs(1));
    assert!(
        h.log().contains("xdg_wm_base"),
        "Quickshell did not bind xdg_wm_base"
    );
    kill(Pid::from_raw(first), Signal::SIGSTOP).unwrap();
    let start = Instant::now();
    let second = h.wait_for_shell(Some(first), Duration::from_secs(15));
    eprintln!(
        "hung shell {first} replaced by {second} after {:.1} s",
        start.elapsed().as_secs_f64()
    );
    assert!(h.log().contains("hung"), "{}", h.log());
    h.ping();
    // It maps again (Acquire is still in force; maybe re-sent after a release).
    std::thread::sleep(Duration::from_secs(2));
    open_strip(&h);
    h.tap_expect(OPEN_PLAYPAUSE_X, KEY_PLAYPAUSE);
}

#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn sigterm_releases() {
    let Some(mut h) = quickshell_harness() else {
        return;
    };
    let shell = h.wait_for_shell(None, Duration::from_secs(1));
    let start = Instant::now();
    kill(Pid::from_raw(h.pid()), Signal::SIGTERM).unwrap();
    h.expect(ClientMsg::Release, Duration::from_secs(2));
    let status = h.child.wait().unwrap();
    assert!(status.success());
    eprintln!("exited {:?} after SIGTERM", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(2));
    std::thread::sleep(Duration::from_millis(100));
    assert!(kill(Pid::from_raw(shell), None).is_err(), "shell survived");
}

#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn toplevel_is_fullscreen_and_gets_touch() {
    if !have_quickshell() {
        return;
    }
    let qml = repo().join("crates/waystrip/tests/toplevel.qml");
    let config = with_gpu(&format!(
        "command = [\"quickshell\", \"-p\", \"{}\"]\n",
        qml.display()
    ));
    let mut h = Harness::start(Some(&config));
    h.accept();
    h.expect(ClientMsg::Acquire, Duration::from_secs(20));
    h.grant();
    let frame = h.wait_for_content(Duration::from_secs(10));
    h.screenshot("touchbar-toplevel.png");
    let blue = 0x204080;
    let corners = [0, WIDTH - 1, (HEIGHT - 1) * WIDTH, HEIGHT * WIDTH - 1];
    for i in corners {
        assert_eq!(frame[i] & 0xffffff, blue, "pixel {i} not covered");
    }

    // Far outside the window's own 300x200, and in the last column.
    let probe = (HEIGHT / 2) * WIDTH + WIDTH - 1;
    let becomes = |h: &Harness, colour: u32| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while h.frame()[probe] & 0xffffff != colour {
            assert!(Instant::now() < deadline, "never became {colour:06x}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    h.touch_down(0, WIDTH as i32 - 50, 30);
    becomes(&h, 0xc02020);
    h.touch_up(0);
    becomes(&h, blue);
}

/// Saving a bar makes Quickshell reload it in place.
#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn editing_the_bar_reloads_without_a_restart() {
    if !have_quickshell() {
        return;
    }
    let bar = std::env::temp_dir().join(format!("waystrip-reload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bar);
    std::fs::create_dir_all(&bar).unwrap();
    let write = |colour: &str| {
        let qml = format!(
            "import Quickshell\nPanelWindow {{\n    anchors {{ left: true; right: true; top: true; bottom: true }}\n    color: \"#{colour}\"\n}}\n"
        );
        std::fs::write(bar.join("shell.qml"), qml).unwrap();
    };
    write("204080");
    let mut h = Harness::start(Some(&format!(
        "command = [\"quickshell\", \"-p\", \"{}/shell.qml\"]\n",
        bar.display()
    )));
    h.accept();
    h.expect(ClientMsg::Acquire, Duration::from_secs(20));
    h.grant();
    h.wait_for_content(Duration::from_secs(10));
    let shell = h.wait_for_shell(None, Duration::from_secs(1));
    for (colour, value) in [("c02020", 0xc02020), ("20c020", 0x20c020)] {
        // A broken version in between keeps the old bar up.
        write("\"; nonsense: \"");
        h.quiet(Duration::from_secs(6));
        assert_eq!(h.shell_pid(), Some(shell), "shell restarted:\n{}", h.log());
        write(colour);
        let deadline = Instant::now() + Duration::from_secs(5);
        while h.frame()[WIDTH * 30 + 1000] & 0xffffff != value {
            assert!(Instant::now() < deadline, "not reloaded:\n{}", h.log());
            std::thread::sleep(Duration::from_millis(20));
        }
        // Quickshell drops the old window a little later.
        h.quiet(Duration::from_secs(4));
        assert_eq!(h.shell_pid(), Some(shell), "shell restarted:\n{}", h.log());
    }
    let _ = std::fs::remove_dir_all(&bar);
}

/// Devices that don't work and aren't revoked would leave the bar dark.
#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn unusable_devices_are_released_then_retried() {
    let Some(mut h) = quickshell_harness() else {
        return;
    };
    // The harness granted good devices; replace them with broken ones.
    let (read, _write) = nix::unistd::pipe().unwrap();
    h.send(&ServerMsg::Devices, &[read.as_raw_fd(), read.as_raw_fd()]);
    h.expect(ClientMsg::Release, Duration::from_secs(3));
    h.expect(ClientMsg::Acquire, Duration::from_secs(13));
    h.grant();
    h.wait_for_content(Duration::from_secs(5));
}

/// The same failure right before a revoke is normal and keeps the claim.
#[test]
#[ignore = "runs /usr/bin/quickshell"]
fn failure_followed_by_revoke_is_not_a_release() {
    let Some(mut h) = quickshell_harness() else {
        return;
    };
    let (read, _write) = nix::unistd::pipe().unwrap();
    h.send(&ServerMsg::Devices, &[read.as_raw_fd(), read.as_raw_fd()]);
    h.expect_min_brightness();
    h.revoke();
    h.quiet(Duration::from_secs(2));
}

/// Runs `command` with `gpu = true` and says how each start was told to draw,
/// once there were `starts`. `{log}` in `command` is where it notes that.
fn backends(command: &str, node: &str, starts: usize) -> (Vec<String>, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let log = std::env::temp_dir().join(format!("waystrip-backends-{}-{n}", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let command = command.replace("{log}", log.to_str().unwrap());
    let config = with_gpu(&format!("command = \"{command}\"\n"));
    let mut h = Harness::start_env(Some(&config), None, &[("WAYSTRIP_RENDER_NODE", node)]);
    h.accept();
    let deadline = Instant::now() + Duration::from_secs(20);
    let seen = loop {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let seen: Vec<String> = text.lines().map(str::to_owned).collect();
        if seen.len() >= starts || Instant::now() > deadline {
            break seen;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    h.quiet(Duration::from_millis(500));
    let _ = std::fs::remove_file(&log);
    (seen, h.log())
}

/// Stays when it is to draw in software, and exits at once otherwise.
const NO_GPU_SHELL: &str =
    "echo $QT_QUICK_BACKEND >> {log}; [ $QT_QUICK_BACKEND = software ] && exec sleep 1000";

#[test]
fn without_a_gpu_the_shell_draws_in_software() {
    let (seen, log) = backends(NO_GPU_SHELL, "/dev/dri/none", 1);
    assert_eq!(seen, ["software"], "{log}");
    assert!(log.contains("/dev/dri/none"), "{log}");
}

#[test]
fn a_shell_that_keeps_exiting_loses_the_gpu() {
    // Any node will do, as nothing draws on it.
    let (seen, log) = backends(NO_GPU_SHELL, "/dev/null", 4);
    assert_eq!(seen, ["rhi", "rhi", "rhi", "software"], "{log}");
}

#[test]
fn an_unreadable_gpu_buffer_is_refused_and_the_next_shell_gets_no_gpu() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("needs python3; skipping");
        return;
    }
    let client = repo().join("crates/waystrip/tests/bad-gpu-client.py");
    let command = format!("exec python3 {} {{log}}", client.display());
    let (seen, log) = backends(&command, "/dev/null", 2);
    assert_eq!(seen, ["rhi", "software"], "{log}");
    assert!(log.contains("refused"), "{log}");
    assert!(log.contains("unusable GPU buffer"), "{log}");
}

#[test]
#[ignore = "runs /usr/bin/quickshell; needs a GPU"]
fn gpu_shell_draws_effects() {
    let qml = repo().join("crates/waystrip/tests/effects.qml");
    let config = format!(
        "command = [\"quickshell\", \"-p\", \"{}\"]\n",
        qml.display()
    );
    let mut h = Harness::start(Some(&with_gpu(&config)));
    h.accept();
    h.expect(ClientMsg::Acquire, Duration::from_secs(20));
    h.grant();
    h.wait_for_content(Duration::from_secs(10));
    let (_, frame) = h.screenshot("touchbar-effects.png");
    let at = |x: usize, y: usize| frame[y * WIDTH + x] & 0xffffff;
    assert_eq!(at(130, 30), 0xe05a9c, "the middle of the circle");
    assert_eq!(at(102, 2), 0, "its masked corner");
    let shell = h.wait_for_shell(None, Duration::from_secs(1));
    assert!(
        gpu_time(shell) > Duration::ZERO,
        "not drawn on the GPU\n{}",
        h.log()
    );
    assert!(!h.log().contains("unusable GPU buffer"), "{}", h.log());
}

#[test]
#[ignore = "runs /usr/bin/quickshell; prints CPU use"]
fn cpu_idle_and_animating() {
    let Some(h) = quickshell_harness() else {
        return;
    };
    let shell = h.wait_for_shell(None, Duration::from_secs(1));
    std::thread::sleep(Duration::from_secs(2));
    let idle = cpu_percent(&[h.pid(), shell], Duration::from_secs(10));
    eprintln!(
        "idle, display active: waystrip {:.2}%  quickshell {:.2}%",
        idle[0], idle[1]
    );
    eprintln!(
        "  memory: waystrip {:.1} MiB  quickshell {:.1} MiB",
        pss_mib(h.pid()),
        pss_mib(shell)
    );
    drop(h);

    let anim = repo().join("crates/waystrip/tests/anim.qml");
    let config = format!(
        "command = [\"quickshell\", \"-p\", \"{}\"]\n",
        anim.display()
    );
    let mut h = Harness::start(Some(&config));
    h.accept();
    h.expect(ClientMsg::Acquire, Duration::from_secs(20));
    h.grant();
    h.wait_for_content(Duration::from_secs(10));
    let shell = h.wait_for_shell(None, Duration::from_secs(1));
    std::thread::sleep(Duration::from_secs(2));
    let gpu = gpu_time(shell);
    let busy = cpu_percent(&[h.pid(), shell], Duration::from_secs(10));
    eprintln!(
        "60 fps animation: waystrip {:.2}%  quickshell {:.2}%",
        busy[0], busy[1]
    );
    eprintln!(
        "  GPU busy {:.2}%, memory: waystrip {:.1} MiB  quickshell {:.1} MiB",
        (gpu_time(shell) - gpu).as_secs_f64() * 10.0,
        pss_mib(h.pid()),
        pss_mib(shell)
    );
    h.screenshot("touchbar-anim.png");
    h.revoke();
    std::thread::sleep(Duration::from_secs(1));
    let revoked = cpu_percent(&[h.pid(), shell], Duration::from_secs(5));
    eprintln!(
        "animation, display revoked: waystrip {:.2}%  quickshell {:.2}%",
        revoked[0], revoked[1]
    );
    let log = h.log();
    let fps: Vec<&str> = log.lines().filter(|l| l.contains("fps")).collect();
    eprintln!("{}", fps.join("\n"));
    // Logged with WAYSTRIP_TEST_LOG=waystrip=debug, which costs CPU time.
    let sent: Vec<usize> = log
        .lines()
        .filter(|l| l.contains("damaged rect(s), "))
        .filter_map(|l| l.split("rect(s), ").nth(1)?.split(' ').next()?.parse().ok())
        .collect();
    if !sent.is_empty() {
        let mean = sent.iter().sum::<usize>() / sent.len();
        eprintln!("{mean} px sent per frame, over {} frames", sent.len());
    }
}
