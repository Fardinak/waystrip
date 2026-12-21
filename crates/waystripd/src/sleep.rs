//! logind's sleep signal, through sd-bus. While we hold the backlight, the
//! kernel driver isn't there to turn it off for suspend, so we must, and a
//! delay inhibitor makes logind wait for it (5 s at most by default).

use std::ffi::{c_char, c_int, c_void, CStr};
use std::io;
use std::os::fd::{BorrowedFd, OwnedFd, RawFd};
use std::ptr;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use crate::backlight::Job;

type Bus = c_void;
type Message = c_void;
type Handler = extern "C" fn(*mut Message, *mut c_void, *mut c_void) -> c_int;

#[link(name = "systemd")]
extern "C" {
    fn sd_bus_open_system(bus: *mut *mut Bus) -> c_int;
    fn sd_bus_flush_close_unref(bus: *mut Bus) -> *mut Bus;
    fn sd_bus_match_signal(
        bus: *mut Bus,
        slot: *mut *mut c_void,
        sender: *const c_char,
        path: *const c_char,
        interface: *const c_char,
        member: *const c_char,
        callback: Handler,
        userdata: *mut c_void,
    ) -> c_int;
    fn sd_bus_process(bus: *mut Bus, message: *mut *mut Message) -> c_int;
    fn sd_bus_wait(bus: *mut Bus, timeout_usec: u64) -> c_int;
    fn sd_bus_call_method(
        bus: *mut Bus,
        destination: *const c_char,
        path: *const c_char,
        interface: *const c_char,
        member: *const c_char,
        error: *mut c_void,
        reply: *mut *mut Message,
        types: *const c_char,
        ...
    ) -> c_int;
    fn sd_bus_message_read(message: *mut Message, types: *const c_char, ...) -> c_int;
    fn sd_bus_message_unref(message: *mut Message) -> *mut Message;
}

const LOGIN1: &CStr = c"org.freedesktop.login1";
const PATH: &CStr = c"/org/freedesktop/login1";
const MANAGER: &CStr = c"org.freedesktop.login1.Manager";

fn check(r: c_int) -> io::Result<c_int> {
    if r < 0 {
        Err(io::Error::from_raw_os_error(-r))
    } else {
        Ok(r)
    }
}

struct Connection(*mut Bus);

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: opened by sd_bus_open_system.
        unsafe { sd_bus_flush_close_unref(self.0) };
    }
}

/// `true` before sleep, `false` after.
extern "C" fn prepare_for_sleep(
    message: *mut Message,
    signal: *mut c_void,
    _: *mut c_void,
) -> c_int {
    let mut start: c_int = 0;
    // SAFETY: a valid message; "b" reads into an int.
    if unsafe { sd_bus_message_read(message, c"b".as_ptr(), &mut start as *mut c_int) } > 0 {
        // SAFETY: `watch_once` passes its own Option<bool>, on this thread.
        unsafe { *signal.cast::<Option<bool>>() = Some(start != 0) };
    }
    0
}

impl Connection {
    fn inhibit(&self) -> io::Result<OwnedFd> {
        let mut reply = ptr::null_mut();
        // SAFETY: four C strings, as "ssss" says; reply is an out pointer.
        check(unsafe {
            sd_bus_call_method(
                self.0,
                LOGIN1.as_ptr(),
                PATH.as_ptr(),
                MANAGER.as_ptr(),
                c"Inhibit".as_ptr(),
                ptr::null_mut(),
                &mut reply,
                c"ssss".as_ptr(),
                c"sleep".as_ptr(),
                c"waystripd".as_ptr(),
                c"Turn off the Touch Bar".as_ptr(),
                c"delay".as_ptr(),
            )
        })?;
        let mut fd: RawFd = -1;
        // SAFETY: "h" reads a file descriptor, which the message keeps owning,
        // so it is duplicated before the message goes.
        let lock = unsafe {
            check(sd_bus_message_read(
                reply,
                c"h".as_ptr(),
                &mut fd as *mut c_int,
            ))
            .and_then(|_| BorrowedFd::borrow_raw(fd).try_clone_to_owned())
        };
        // SAFETY: the reply is ours.
        unsafe { sd_bus_message_unref(reply) };
        lock
    }
}

/// Returns `Ok` when nobody listens any more.
fn watch_once(jobs: &Sender<Job>) -> io::Result<()> {
    let mut signal: Option<bool> = None;
    let signal = &raw mut signal;
    let mut bus = ptr::null_mut();
    // SAFETY: out pointer.
    check(unsafe { sd_bus_open_system(&mut bus) })?;
    let bus = Connection(bus);
    // SAFETY: `signal` outlives `bus`, which is dropped first.
    check(unsafe {
        sd_bus_match_signal(
            bus.0,
            ptr::null_mut(),
            LOGIN1.as_ptr(),
            PATH.as_ptr(),
            MANAGER.as_ptr(),
            c"PrepareForSleep".as_ptr(),
            prepare_for_sleep,
            signal.cast(),
        )
    })?;
    let mut lock = Some(bus.inhibit()?);
    loop {
        // SAFETY: a valid bus; we don't want the message.
        let busy = check(unsafe { sd_bus_process(bus.0, ptr::null_mut()) })? > 0;
        // SAFETY: only the callback writes it, inside sd_bus_process.
        match unsafe { (*signal).take() } {
            Some(true) => {
                if let Some(lock) = lock.take() {
                    if jobs.send(Job::Sleep(lock)).is_err() {
                        return Ok(());
                    }
                }
            }
            Some(false) => {
                if jobs.send(Job::Resumed).is_err() {
                    return Ok(());
                }
                if lock.is_none() {
                    lock = Some(bus.inhibit()?);
                }
            }
            None => {}
        }
        if !busy {
            // SAFETY: a valid bus; no timeout.
            match check(unsafe { sd_bus_wait(bus.0, u64::MAX) }) {
                Err(e) if e.kind() != io::ErrorKind::Interrupted => return Err(e),
                _ => {}
            }
        }
    }
}

/// Reports sleep and resume to the backlight worker, from its own thread.
pub fn watch(jobs: Sender<Job>) {
    thread::spawn(move || {
        while let Err(e) = watch_once(&jobs) {
            eprintln!("watching for suspend: {e}; trying again in 10 s");
            thread::sleep(Duration::from_secs(10));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Takes a real delay lock and drops it right away; changes nothing.
    #[test]
    #[ignore = "talks to the running logind"]
    fn takes_an_inhibitor_and_waits() {
        let (jobs, queue) = mpsc::channel();
        let watcher = thread::spawn(move || watch_once(&jobs));
        thread::sleep(Duration::from_millis(500));
        let locks = std::process::Command::new("systemd-inhibit")
            .arg("--list")
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&locks.stdout).contains("waystripd"));
        assert!(!watcher.is_finished());
        assert!(queue.try_recv().is_err());
    }
}
