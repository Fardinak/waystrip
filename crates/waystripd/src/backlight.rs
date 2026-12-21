//! The Touch Bar's backlight, optionally with a minimum brightness.
//!
//! Without a minimum, the level goes through the kernel driver
//! (hid-appletb-bl), and the T2 picks the luminance behind it from its light
//! sensor. Indoors that is 25-32 nits, and the panel flashes when it is dim:
//! often at 39 nits and below, and now and then above that, hence the
//! minimum. The T2 has a minimum of its own (report 4,
//! bytes 4-7), but ignores writes to it (2026-12-21).
//!
//! The driver can neither read nor set the luminance and creates no hidraw
//! node, and the bar goes dark each time it is detached. So with a minimum we
//! take the interface over through usbfs and keep it: [`Held`] does the
//! driver's job too, including turning the bar off for suspend. The driver
//! gets the interface back when the minimum is removed, on errors, and on
//! exit.
//!
//! Report layout: "Touch Bar backlight on T2 Macs" in the hid-appletb-bl
//! repository.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};

use waystrip_proto::BacklightLevel;

use crate::devices::{self, read_trimmed, Paths};
use crate::sleep;

const PRODUCT: &str = "8102";
/// Start of interface 0's report descriptor: usage page 0xff12, usage 1.
const DESCRIPTOR: [u8; 7] = [0x06, 0x12, 0xff, 0x09, 0x01, 0xa1, 0x01];
const INTERFACE: u16 = 0;

const STATE_REPORT: u8 = 1;
const STATE_LEN: usize = 11;
const LUMINANCE_REPORT: u8 = 3;
const LUMINANCE_LEN: usize = 14;
const CONFIG_REPORT: u8 = 4;
const CONFIG_LEN: usize = 116;
const MANUAL: u8 = 1;
const AUTOMATIC: u8 = 2;
/// Millinits. The device reads back values off by one.
const TOLERANCE: u32 = 10;
const SETTLE: Duration = Duration::from_millis(200);

/// How often to look at the luminance in automatic mode, and at the light
/// sensor while holding the minimum.
const FOLLOW: Duration = Duration::from_secs(1);
const HOLD: Duration = Duration::from_secs(2);
/// Back in automatic mode the T2 gets this many looks to reach the minimum.
const GRACE: u32 = 6;
const GRACE_LOOK: Duration = Duration::from_millis(250);

/// Right after a resume the device may not answer yet.
const RETRY: Duration = Duration::from_secs(2);
const ATTEMPTS: u32 = 3;
/// Holding the device this long proves it works; forget earlier failures.
const STABLE: Duration = Duration::from_secs(30);
/// How long a stopping daemon waits for the worker to give the driver back.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

// ---- reports ---------------------------------------------------------------

trait Reports {
    fn get(&mut self, id: u8, len: usize) -> io::Result<Vec<u8>>;
    fn set(&mut self, report: &[u8]) -> io::Result<()>;
}

fn invalid(message: String) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

fn u32_at(report: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(report[offset..offset + 4].try_into().expect("four bytes"))
}

/// Report 4, refused unless it looks exactly as documented: the T2 keeps
/// what is written back to it.
fn get_config(dev: &mut impl Reports) -> io::Result<Vec<u8>> {
    let config = dev.get(CONFIG_REPORT, CONFIG_LEN)?;
    let ok = config.len() == CONFIG_LEN
        && config[..3] == [CONFIG_REPORT, 1, 0]
        && (config[3] == MANUAL || config[3] == AUTOMATIC)
        && u32_at(&config, 4) > 0
        && u32_at(&config, 8) > u32_at(&config, 4);
    if !ok {
        return Err(invalid(format!(
            "unexpected brightness configuration {config:02x?}; not changing it"
        )));
    }
    Ok(config)
}

fn set_mode(dev: &mut impl Reports, mode: u8) -> io::Result<()> {
    let mut config = get_config(dev)?;
    if config[3] != mode {
        config[3] = mode;
        dev.set(&config)?;
        if get_config(dev)?[3] != mode {
            return Err(invalid("the device kept its brightness mode".into()));
        }
    }
    Ok(())
}

fn get_luminance(dev: &mut impl Reports) -> io::Result<Vec<u8>> {
    let report = dev.get(LUMINANCE_REPORT, LUMINANCE_LEN)?;
    if report.len() != LUMINANCE_LEN || report[0] != LUMINANCE_REPORT {
        return Err(invalid(format!(
            "unexpected luminance report {report:02x?}"
        )));
    }
    Ok(report)
}

/// Manual mode at `target` millinits, writing only what differs.
fn fix_luminance(dev: &mut impl Reports, target: u32) -> io::Result<()> {
    set_mode(dev, MANUAL)?;
    let off = |report: &[u8]| u32_at(report, 2).abs_diff(target) > TOLERANCE;
    let mut report = get_luminance(dev)?;
    if off(&report) {
        report[1] = 2; // the "set" command
        report[2..6].copy_from_slice(&target.to_le_bytes());
        dev.set(&report)?;
        if off(&get_luminance(dev)?) {
            thread::sleep(SETTLE);
            let now = get_luminance(dev)?;
            if off(&now) {
                return Err(invalid(format!(
                    "asked for {target} millinits, the device says {}",
                    u32_at(&now, 2)
                )));
            }
        }
    }
    Ok(())
}

/// What the kernel driver writes: "apply", the state, and zeros.
fn set_state(dev: &mut impl Reports, level: BacklightLevel) -> io::Result<()> {
    let mut report = [0; STATE_LEN];
    report[0] = STATE_REPORT;
    report[1] = 1;
    report[2] = match level {
        BacklightLevel::On => 1,
        BacklightLevel::Dim => 3,
        BacklightLevel::Off => 4,
    };
    dev.set(&report)
}

// ---- the minimum -----------------------------------------------------------

/// Lets the T2 choose the luminance while that is bright enough, and fixes
/// it at the minimum otherwise.
///
/// While it is fixed, the T2 doesn't say what it would choose. But the
/// surroundings have to get brighter than they were when its choice was too
/// dark, so that is when it is asked again.
#[derive(Debug)]
struct Floor {
    /// Millinits.
    min: u32,
    mode: FloorMode,
}

#[derive(Debug, PartialEq)]
enum FloorMode {
    /// Automatic mode. `grace`: looks left before too dark counts.
    Following { grace: u32 },
    /// Manual mode at the minimum, until it's brighter than `above` lux.
    /// Without a light sensor that is forever.
    Holding { above: f64 },
}

impl Floor {
    /// Starts bright enough, and asks the T2 at the first step.
    fn start(dev: &mut impl Reports, nits: u32) -> io::Result<Floor> {
        let config = get_config(dev)?;
        let min = nits
            .saturating_mul(1000)
            .clamp(u32_at(&config, 4), u32_at(&config, 8));
        fix_luminance(dev, min)?;
        Ok(Floor {
            min,
            mode: FloorMode::Holding { above: -1.0 },
        })
    }

    /// Suspend may have changed the device's mode behind us.
    fn resync(&mut self, dev: &mut impl Reports) -> io::Result<()> {
        match &mut self.mode {
            FloorMode::Holding { .. } => fix_luminance(dev, self.min),
            FloorMode::Following { grace } => {
                *grace = GRACE;
                set_mode(dev, AUTOMATIC)
            }
        }
    }

    /// Look, change the mode if needed, and say when to look again.
    fn step(
        &mut self,
        dev: &mut impl Reports,
        lux: impl FnOnce() -> Option<f64>,
    ) -> io::Result<Duration> {
        match self.mode {
            FloorMode::Holding { above } => {
                if lux().is_none_or(|lux| lux <= above) {
                    return Ok(HOLD);
                }
                set_mode(dev, AUTOMATIC)?;
                self.mode = FloorMode::Following { grace: GRACE };
                Ok(GRACE_LOOK)
            }
            FloorMode::Following { grace } => {
                if u32_at(&get_luminance(dev)?, 2) + TOLERANCE >= self.min {
                    self.mode = FloorMode::Following { grace: 0 };
                    return Ok(FOLLOW);
                }
                if grace > 0 {
                    self.mode = FloorMode::Following { grace: grace - 1 };
                    return Ok(GRACE_LOOK);
                }
                fix_luminance(dev, self.min)?;
                // Noticeably brighter than now, so it doesn't go back and forth.
                let above = lux().map_or(f64::INFINITY, |lux| lux * 1.25 + 5.0);
                self.mode = FloorMode::Holding { above };
                Ok(HOLD)
            }
        }
    }
}

/// The T2's ambient light sensor, through its IIO driver.
fn read_lux(paths: &Paths) -> Option<f64> {
    devices::entries(paths.sysfs.join("bus/iio/devices")).find_map(|(_, dev)| {
        let number = |name| read_trimmed(dev.join(name))?.parse::<f64>().ok();
        let raw = number("in_illuminance_raw")?;
        let offset = number("in_illuminance_offset").unwrap_or(0.0);
        Some((raw + offset) * number("in_illuminance_scale").unwrap_or(1.0))
    })
}

// ---- usbfs -----------------------------------------------------------------

mod ioctl {
    use libc::{c_int, c_uint, c_void};

    #[repr(C)]
    pub struct Control {
        pub request_type: u8,
        pub request: u8,
        pub value: u16,
        pub index: u16,
        pub length: u16,
        pub timeout_ms: u32,
        pub data: *mut c_void,
    }

    #[repr(C)]
    pub struct Interface {
        pub number: c_int,
        pub code: c_int,
        pub data: *mut c_void,
    }

    nix::ioctl_readwrite!(control, b'U', 0, Control);
    nix::ioctl_read!(claim, b'U', 15, c_uint);
    nix::ioctl_read!(release, b'U', 16, c_uint);
    nix::ioctl_readwrite!(interface, b'U', 18, Interface);
    pub const DISCONNECT: c_int = nix::request_code_none!(b'U', 22) as c_int;
    pub const CONNECT: c_int = nix::request_code_none!(b'U', 23) as c_int;
}

/// Where the backlight interface is right now.
struct Device {
    interface: PathBuf,
    node: PathBuf,
}

fn find(paths: &Paths) -> Option<Device> {
    let usb = devices::find_product(paths, PRODUCT)?;
    let number = |name| read_trimmed(usb.join(name))?.parse::<u32>().ok();
    let node = format!("bus/usb/{:03}/{:03}", number("busnum")?, number("devnum")?);
    // Named `5-7:1.0`: configuration 1, interface 0.
    let (_, interface) = devices::entries(&usb)
        .find(|(name, _)| name.contains(':') && name.ends_with(&format!(".{INTERFACE}")))?;
    Some(Device {
        interface,
        node: paths.dev.join(node),
    })
}

impl Device {
    fn open(&self) -> io::Result<File> {
        OpenOptions::new().read(true).write(true).open(&self.node)
    }

    fn has_driver(&self) -> bool {
        self.interface.join("driver").exists()
    }

    fn is_backlight(&self) -> bool {
        devices::entries(&self.interface).any(|(_, hid)| {
            fs::read(hid.join("report_descriptor")).is_ok_and(|d| d.starts_with(&DESCRIPTOR))
        })
    }
}

fn interface_ioctl(usb: &File, code: libc::c_int) -> nix::Result<()> {
    let mut request = ioctl::Interface {
        number: INTERFACE.into(),
        code,
        data: std::ptr::null_mut(),
    };
    // SAFETY: usbfs copies the struct; neither code uses `data`.
    unsafe { ioctl::interface(usb.as_raw_fd(), &mut request) }?;
    Ok(())
}

/// A predecessor killed in mid-change leaves the interface without a driver.
fn ensure_driver(device: &Device) -> io::Result<()> {
    if !device.has_driver() {
        eprintln!("the Touch Bar backlight has no driver; reattaching it");
        interface_ioctl(&device.open()?, ioctl::CONNECT)?;
    }
    Ok(())
}

/// The interface, taken from its kernel driver, which returns on drop.
struct Detached {
    usb: File,
}

impl Detached {
    fn new(device: &Device) -> io::Result<Detached> {
        let usb = device.open()?;
        interface_ioctl(&usb, ioctl::DISCONNECT)?;
        // From here on, drop puts the driver back.
        let detached = Detached { usb };
        let mut number = INTERFACE.into();
        // SAFETY: usbfs reads the interface number.
        unsafe { ioctl::claim(detached.usb.as_raw_fd(), &mut number) }?;
        Ok(detached)
    }

    fn control(&self, request_type: u8, request: u8, id: u8, data: &mut [u8]) -> io::Result<usize> {
        let mut transfer = ioctl::Control {
            request_type,
            request,
            value: 3 << 8 | u16::from(id), // a feature report
            index: INTERFACE,
            length: data.len() as u16,
            timeout_ms: 1000,
            data: data.as_mut_ptr().cast(),
        };
        // SAFETY: `data` is valid for `length` bytes during the call.
        let n = unsafe { ioctl::control(self.usb.as_raw_fd(), &mut transfer) }?;
        Ok(n as usize)
    }
}

impl Reports for Detached {
    fn get(&mut self, id: u8, len: usize) -> io::Result<Vec<u8>> {
        let mut report = vec![0; len];
        let n = self.control(0xa1, 0x01, id, &mut report)?;
        report.truncate(n);
        Ok(report)
    }

    fn set(&mut self, report: &[u8]) -> io::Result<()> {
        let n = self.control(0x21, 0x09, report[0], &mut report.to_vec())?;
        if n != report.len() {
            return Err(invalid(format!("short write of report {}", report[0])));
        }
        Ok(())
    }
}

impl Drop for Detached {
    fn drop(&mut self) {
        let mut number = INTERFACE.into();
        // SAFETY: usbfs reads the interface number.
        let _ = unsafe { ioctl::release(self.usb.as_raw_fd(), &mut number) };
        for _ in 0..3 {
            match interface_ioctl(&self.usb, ioctl::CONNECT) {
                Ok(()) => return,
                Err(e) => eprintln!("reattaching the backlight driver: {e}"),
            }
            thread::sleep(SETTLE);
        }
    }
}

/// The backlight in our hands instead of the kernel driver's.
struct Held {
    dev: Detached,
    floor: Floor,
    since: Instant,
}

impl Held {
    fn take(paths: &Paths, nits: u32) -> io::Result<Held> {
        let device = find(paths)
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "no Touch Bar backlight device"))?;
        ensure_driver(&device)?;
        if !device.is_backlight() {
            return Err(invalid("not the expected backlight interface".into()));
        }
        let mut dev = Detached::new(&device)?;
        let floor = Floor::start(&mut dev, nits)?;
        Ok(Held {
            dev,
            floor,
            since: Instant::now(),
        })
    }

    /// Leave the T2 the way it comes: following its light sensor.
    fn give_back(mut self) {
        if let Err(e) = set_mode(&mut self.dev, AUTOMATIC) {
            eprintln!("restoring automatic brightness: {e}");
        }
    }
}

// ---- worker ----------------------------------------------------------------

pub enum Job {
    Level(BacklightLevel),
    /// In nits; 0 for none.
    Minimum(u32),
    /// Suspend waits until the inhibitor lock is dropped.
    Sleep(OwnedFd),
    Resumed,
    Stop,
}

/// USB requests can block for seconds, so a thread does them.
pub struct Backlight {
    jobs: Sender<Job>,
    done: Receiver<()>,
    watch_sleep: Once,
}

impl Backlight {
    pub fn start(paths: Paths) -> Self {
        let (jobs, queue) = mpsc::channel();
        let (finished, done) = mpsc::channel();
        thread::spawn(move || {
            Worker::new(paths).run(&queue);
            drop(finished);
        });
        Backlight {
            jobs,
            done,
            watch_sleep: Once::new(),
        }
    }

    fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    pub fn set_level(&self, level: BacklightLevel) {
        self.send(Job::Level(level));
    }

    /// In nits; 0 gives the backlight back to the kernel driver.
    pub fn set_minimum(&self, nits: u32) {
        if nits > 0 {
            // The kernel driver handles suspend by itself.
            self.watch_sleep
                .call_once(|| sleep::watch(self.jobs.clone()));
        }
        self.send(Job::Minimum(nits));
    }

    pub fn resumed(&self) {
        self.send(Job::Resumed);
    }
}

impl Drop for Backlight {
    /// Exiting without giving the device back would leave the backlight
    /// without a driver.
    fn drop(&mut self) {
        self.send(Job::Stop);
        let _ = self.done.recv_timeout(STOP_TIMEOUT);
    }
}

struct Worker {
    paths: Paths,
    minimum: u32,
    level: BacklightLevel,
    /// `level` hasn't been written yet.
    dirty: bool,
    held: Option<Held>,
    /// Left to take the device.
    attempts: u32,
    asleep: bool,
    /// When to look at the luminance, or to try taking the device again.
    next: Option<Instant>,
}

impl Worker {
    fn new(paths: Paths) -> Worker {
        Worker {
            paths,
            minimum: 0,
            level: BacklightLevel::On,
            dirty: false,
            held: None,
            attempts: 0,
            asleep: false,
            next: None,
        }
    }

    fn run(mut self, queue: &Receiver<Job>) {
        if let Some(Err(e)) = find(&self.paths).map(|device| ensure_driver(&device)) {
            eprintln!("backlight driver: {e}");
        }
        loop {
            let job = match self.next {
                Some(at) => queue.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            // Everything queued at once, to skip to the latest level.
            let mut job = match job {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            while let Some(next) = job {
                if matches!(next, Job::Stop) {
                    return self.release();
                }
                self.job(next);
                job = queue.try_recv().ok();
            }
            self.update();
        }
        self.release();
    }

    fn release(&mut self) {
        if let Some(held) = self.held.take() {
            held.give_back();
            eprintln!("backlight given back to the kernel driver");
        }
    }

    fn job(&mut self, job: Job) {
        match job {
            Job::Level(level) => {
                self.level = level;
                self.dirty = true;
            }
            Job::Minimum(nits) if nits == self.minimum => {}
            Job::Minimum(nits) => {
                self.minimum = nits;
                self.attempts = ATTEMPTS;
                if nits == 0 {
                    self.release();
                    self.dirty = true;
                    self.next = None;
                } else {
                    if let Some(held) = &mut self.held {
                        let floor = Floor::start(&mut held.dev, nits);
                        let result = floor.map(|floor| held.floor = floor);
                        self.check(result);
                    }
                    self.next = Some(Instant::now());
                }
            }
            Job::Sleep(_inhibitor) => {
                self.asleep = true;
                self.next = None;
                if let Some(held) = &mut self.held {
                    let result = set_state(&mut held.dev, BacklightLevel::Off);
                    self.check(result);
                    self.next = None;
                }
            }
            Job::Resumed => {
                self.asleep = false;
                if self.minimum > 0 {
                    self.attempts = ATTEMPTS;
                    self.dirty = true;
                    if let Some(held) = &mut self.held {
                        let result = held.floor.resync(&mut held.dev);
                        self.check(result);
                    }
                    self.next = Some(Instant::now());
                }
            }
            Job::Stop => unreachable!("handled by run"),
        }
    }

    /// On an error let the kernel driver have the device, and try again soon.
    fn check(&mut self, result: io::Result<()>) {
        let Err(e) = result else {
            return;
        };
        eprintln!("minimum brightness: {e}");
        if let Some(held) = self.held.take() {
            if held.since.elapsed() >= STABLE {
                self.attempts = ATTEMPTS;
            }
        }
        // A reattached driver starts at "on".
        self.dirty = true;
        self.retry();
    }

    fn retry(&mut self) {
        self.next = (self.attempts > 0).then(|| Instant::now() + RETRY);
        if self.next.is_none() {
            eprintln!("minimum brightness: giving up until the next resume or change");
        }
    }

    fn update(&mut self) {
        // The driver restores its level after a resume, and so do we.
        if self.asleep && self.held.is_some() {
            return;
        }
        if !self.asleep && self.next.is_some_and(|at| at <= Instant::now()) {
            self.next = None;
            self.look();
        }
        if std::mem::take(&mut self.dirty) {
            match &mut self.held {
                Some(held) => {
                    let result = set_state(&mut held.dev, self.level);
                    self.check(result);
                }
                None => self.set_driver_level(),
            }
            // The device was lost just now: this goes to the driver instead.
            if std::mem::take(&mut self.dirty) {
                self.set_driver_level();
            }
        }
    }

    fn set_driver_level(&self) {
        if let Err(e) = devices::set_backlight(&self.paths, self.level) {
            eprintln!("backlight: {e}");
        }
    }

    fn look(&mut self) {
        if let Some(held) = &mut self.held {
            match held.floor.step(&mut held.dev, || read_lux(&self.paths)) {
                Ok(delay) => self.next = Some(Instant::now() + delay),
                Err(e) => self.check(Err(e)),
            }
        } else if self.minimum > 0 && self.attempts > 0 {
            self.attempts -= 1;
            // Detaching the driver turned the bar off, reattaching it on.
            self.dirty = true;
            match Held::take(&self.paths, self.minimum) {
                Ok(held) => {
                    eprintln!(
                        "holding the Touch Bar's brightness at {} nits or more",
                        held.floor.min / 1000
                    );
                    if read_lux(&self.paths).is_none() {
                        eprintln!("no light sensor; the brightness stays at the minimum");
                    }
                    self.held = Some(held);
                    self.next = Some(Instant::now());
                }
                Err(e) => {
                    eprintln!("minimum brightness: {e}");
                    self.retry();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    /// The reports as the T2 answers them. In automatic mode it chooses a
    /// tenth of a nit per lux, 25 nits at least.
    struct Fake {
        config: Vec<u8>,
        luminance: Vec<u8>,
        writes: Vec<u8>,
        lux: f64,
        stuck: bool,
    }

    impl Fake {
        fn new(mode: u8, lux: f64) -> Fake {
            let mut config = vec![0; CONFIG_LEN];
            config[..4].copy_from_slice(&[4, 1, 0, mode]);
            config[4..8].copy_from_slice(&11_899u32.to_le_bytes());
            config[8..12].copy_from_slice(&357_099u32.to_le_bytes());
            config[115] = 0xab; // stands for everything we must not change
            let mut luminance = vec![0; LUMINANCE_LEN];
            luminance[..2].copy_from_slice(&[3, 3]);
            Fake {
                config,
                luminance,
                writes: Vec::new(),
                lux,
                stuck: false,
            }
        }

        fn mnits(&mut self) -> u32 {
            u32_at(&self.get(3, LUMINANCE_LEN).unwrap(), 2)
        }

        fn step(&mut self, floor: &mut Floor) -> Duration {
            let lux = self.lux;
            floor.step(self, || Some(lux)).unwrap()
        }

        /// Step until there is no hurry any more.
        fn settle(&mut self, floor: &mut Floor) {
            for _ in 0..20 {
                if self.step(floor) >= FOLLOW {
                    return;
                }
            }
            panic!("never settled: {floor:?}");
        }
    }

    impl Reports for Fake {
        fn get(&mut self, id: u8, _: usize) -> io::Result<Vec<u8>> {
            if self.config.get(3) == Some(&AUTOMATIC) {
                let mnits = (self.lux * 100.0).max(25_000.0) as u32;
                self.luminance[2..6].copy_from_slice(&mnits.to_le_bytes());
            }
            Ok(match id {
                3 => self.luminance.clone(),
                4 => self.config.clone(),
                _ => panic!("report {id}"),
            })
        }

        fn set(&mut self, report: &[u8]) -> io::Result<()> {
            self.writes.push(report[0]);
            match report[0] {
                4 => self.config = report.to_vec(),
                3 if self.stuck => {}
                3 => {
                    assert_eq!(report[1], 2, "the set command");
                    assert_eq!(self.config[3], MANUAL, "only manual mode takes a luminance");
                    self.luminance = report.to_vec();
                    self.luminance[1] = 3;
                    let off_by_one = u32_at(report, 2) - 1;
                    self.luminance[2..6].copy_from_slice(&off_by_one.to_le_bytes());
                }
                id => panic!("report {id}"),
            }
            Ok(())
        }
    }

    #[test]
    fn a_dark_room_stays_at_the_minimum() {
        let mut fake = Fake::new(AUTOMATIC, 100.0);
        let mut expected = fake.config.clone();
        expected[3] = MANUAL;
        let mut floor = Floor::start(&mut fake, 50).unwrap();
        assert_eq!(fake.mnits(), 49_999, "bright enough from the start");
        fake.settle(&mut floor);
        assert_eq!(fake.mnits(), 49_999);
        assert_eq!(fake.config, expected, "nothing but the mode changed");
        // And no more writes while nothing changes.
        fake.writes.clear();
        for _ in 0..10 {
            assert_eq!(fake.step(&mut floor), HOLD);
        }
        fake.lux = 110.0; // flickering light isn't a brighter room
        fake.step(&mut floor);
        assert!(fake.writes.is_empty());
    }

    #[test]
    fn follows_the_sensor_above_the_minimum() {
        let mut fake = Fake::new(AUTOMATIC, 100.0);
        let mut floor = Floor::start(&mut fake, 50).unwrap();
        fake.settle(&mut floor);
        // Brighter, but not enough: back to the minimum.
        fake.lux = 300.0;
        fake.settle(&mut floor);
        assert_eq!(fake.mnits(), 49_999);
        fake.lux = 2000.0;
        fake.settle(&mut floor);
        assert_eq!(fake.mnits(), 200_000);
        // Automatic mode moves by itself; nothing to write.
        fake.writes.clear();
        fake.lux = 800.0;
        assert_eq!(fake.step(&mut floor), FOLLOW);
        assert!(fake.writes.is_empty());
        assert_eq!(fake.mnits(), 80_000);
        // Too dark now: fixed at once.
        fake.lux = 400.0;
        assert_eq!(fake.step(&mut floor), HOLD);
        assert_eq!(fake.mnits(), 49_999);
    }

    #[test]
    fn without_a_light_sensor_the_minimum_is_fixed() {
        let mut fake = Fake::new(AUTOMATIC, 2000.0);
        let mut floor = Floor::start(&mut fake, 50).unwrap();
        for _ in 0..10 {
            assert_eq!(floor.step(&mut fake, || None).unwrap(), HOLD);
        }
        assert_eq!(fake.mnits(), 49_999);
    }

    #[test]
    fn resync_restores_a_mode_lost_in_suspend() {
        let mut fake = Fake::new(AUTOMATIC, 100.0);
        let mut floor = Floor::start(&mut fake, 50).unwrap();
        fake.settle(&mut floor);
        fake.config[3] = AUTOMATIC;
        floor.resync(&mut fake).unwrap();
        assert_eq!(fake.mnits(), 49_999);
        fake.lux = 2000.0;
        fake.settle(&mut floor);
        fake.config[3] = MANUAL;
        floor.resync(&mut fake).unwrap();
        assert_eq!(fake.config[3], AUTOMATIC);
    }

    #[test]
    fn the_minimum_stays_in_the_devices_range() {
        let mut fake = Fake::new(MANUAL, 0.0);
        assert_eq!(Floor::start(&mut fake, u32::MAX).unwrap().min, 357_099);
        assert_eq!(Floor::start(&mut fake, 1).unwrap().min, 11_899);
    }

    #[test]
    fn an_unexpected_configuration_is_left_alone() {
        let mut broken = [(); 4].map(|()| Fake::new(AUTOMATIC, 100.0));
        broken[0].config[3] = 0;
        broken[1].config.truncate(64);
        broken[2].config[4..8].fill(0);
        broken[3].config[8..12].fill(0);
        for mut fake in broken {
            assert!(Floor::start(&mut fake, 50).is_err());
            assert!(fake.writes.is_empty());
        }
    }

    #[test]
    fn an_ignored_luminance_is_an_error() {
        let mut fake = Fake::new(AUTOMATIC, 100.0);
        fake.stuck = true;
        assert!(Floor::start(&mut fake, 50).is_err());
    }

    #[test]
    fn levels_are_written_like_the_kernel_driver_does() {
        struct Last(Vec<u8>);
        impl Reports for Last {
            fn get(&mut self, _: u8, _: usize) -> io::Result<Vec<u8>> {
                unreachable!()
            }
            fn set(&mut self, report: &[u8]) -> io::Result<()> {
                self.0 = report.to_vec();
                Ok(())
            }
        }
        let mut dev = Last(Vec::new());
        for (level, state) in [
            (BacklightLevel::On, 1),
            (BacklightLevel::Dim, 3),
            (BacklightLevel::Off, 4),
        ] {
            set_state(&mut dev, level).unwrap();
            assert_eq!(dev.0, [1, 1, state, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
    }

    /// No device to take: the driver keeps working, and it gives up in time.
    #[test]
    fn without_the_device_levels_go_to_the_driver() {
        let root = std::env::temp_dir().join(format!("waystripd-worker-{}", std::process::id()));
        let dir = root.join("class/backlight/appletb_backlight");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("brightness"), "0").unwrap();
        let read = || fs::read_to_string(dir.join("brightness")).unwrap();
        let mut worker = Worker::new(Paths {
            sysfs: root.clone(),
            dev: root.clone(),
            udev_data: root.clone(),
        });
        worker.job(Job::Minimum(50));
        worker.job(Job::Level(BacklightLevel::Dim));
        for left in (0..ATTEMPTS).rev() {
            worker.next = Some(Instant::now());
            worker.update();
            assert_eq!((worker.attempts, read().as_str()), (left, "1"));
            fs::write(dir.join("brightness"), "0").unwrap();
        }
        assert_eq!(worker.next, None);
        worker.job(Job::Resumed);
        assert_eq!(worker.attempts, ATTEMPTS);
        assert!(worker.next.is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_the_light_sensor() {
        let root = std::env::temp_dir().join(format!("waystripd-lux-{}", std::process::id()));
        let dev = root.join("bus/iio/devices/iio:device0");
        fs::create_dir_all(&dev).unwrap();
        let paths = Paths {
            sysfs: root.clone(),
            dev: root.clone(),
            udev_data: root.clone(),
        };
        assert_eq!(read_lux(&paths), None);
        fs::write(dev.join("in_illuminance_raw"), "408\n").unwrap();
        fs::write(dev.join("in_illuminance_scale"), "0.500000\n").unwrap();
        assert_eq!(read_lux(&paths), Some(204.0));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_interface_0_of_the_backlight_device() {
        let root = std::env::temp_dir().join(format!("waystripd-backlight-{}", std::process::id()));
        let usb = root.join("devices/5-7");
        let hid = usb.join("5-7:1.0/0003:05AC:8102.0001");
        fs::create_dir_all(&hid).unwrap();
        fs::create_dir_all(usb.join("5-7:1.1")).unwrap();
        fs::create_dir_all(root.join("bus/usb/devices")).unwrap();
        symlink(&usb, root.join("bus/usb/devices/5-7")).unwrap();
        for (name, value) in [
            ("idVendor", "05ac\n"),
            ("idProduct", "8102\n"),
            ("busnum", "5\n"),
            ("devnum", "8\n"),
        ] {
            fs::write(usb.join(name), value).unwrap();
        }
        let paths = Paths {
            sysfs: root.clone(),
            dev: "/dev".into(),
            udev_data: root.clone(),
        };
        let device = find(&paths).unwrap();
        assert_eq!(device.node, Path::new("/dev/bus/usb/005/008"));
        assert!(device.interface.ends_with("5-7:1.0"));
        assert!(!device.has_driver() && !device.is_backlight());
        fs::write(hid.join("report_descriptor"), DESCRIPTOR).unwrap();
        assert!(device.is_backlight());
        fs::remove_dir_all(&root).unwrap();
    }
}
