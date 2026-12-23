# Plan

## Decided

- Architecture: `docs/architecture.md`. Rationale and rejected alternatives:
  `docs/adr/0001-direct-drm-from-a-user-session-compositor.md`.
- `waystripd` (root) owns USB mode, device fds, revocation, uinput, Fn and the
  backlight. It never draws.
- `waystrip` (user) is a one-output Wayland compositor that draws directly to
  the Touch Bar's DRM card and runs the shell.
- The shell is stock Quickshell running a user-supplied `touchbar.qml`; any
  layer-shell client can replace it.
- The firmware keys (USB configuration 1) are the only fallback. Display mode
  needs a live, responsive client.
- T2 Macs only. Apple Silicon is not supported for now.

## Built

- `waystrip-proto`: session protocol between `waystripd` and `waystrip`, with
  tests.
- `waystripd`: session socket, peer and session checks, mode switching through
  `waystrip-touchbar-mode`, fd hand-out and revocation, ping/hang detection,
  uinput keys, Fn, backlight, systemd watchdog.
- `waystrip`: DRM output with rotation and damage, touch, layer shell and
  xdg-shell (`wl_shm` only), shell launch and config lookup, QML control
  socket.
- `share/waystrip/touchbar/`: default shell (a control strip with brightness,
  keyboard backlight and volume sliders, and panels beside it for media and, if
  turned on, emoji and words, or every key in groups), its parts
  (`components/`, `services/`, `modules/`) and the `Strip.qml` helper.
- Packaging: Arch `PKGBUILD` (0.6.0) with units, udev rule and install script.

Unit and integration tests pass without hardware (`cargo test`); the tests that
run a real Quickshell are `#[ignore]`d by default.

## Verified on hardware

MacBookPro16,2, Linux 7.3.8, 2026-12-17. The fallback timings were measured
from the USB configuration, driver binding and service state; the rest was
checked by using the bar.

- [x] Modeset and handover: devices reach `waystrip` through `waystripd`, card
      active at 60x2008.
- [x] SIGKILL `waystrip`: restarts within the grace period; on the third crash
      in a minute the firmware keys return (0.3 s) before it comes back.
- [x] SIGSTOP `waystrip`: firmware keys after 4.2 s.
- [x] SIGKILL `waystripd`: firmware keys after 0.4 s. SIGSTOP: 6 s (watchdog, up
      to 10 s). Display returns about 4 s later in both cases.
- [x] SIGSTOP Quickshell: killed and replaced without leaving display mode.
- [x] 10 stop/start cycles of `waystrip`, and stopping `waystripd`: every switch
      succeeded at the first attempt, `hid-appletb-kbd` bound each time.
- [x] Panel orientation, scale and appearance (colours, text, no tearing).
- [x] Real touch: taps, drags, multitouch, coordinates match what is drawn.
- [x] Keys sent from QML reach the focused desktop window; held keys are
      released when the shell exits.
- [x] Fn shows the function keys / changes `Strip.fn` as expected.
- [x] TTY switching away and back: the mode changes both ways and the keys work
      on the TTY.
- [x] Saving a bar reloads it in place on the panel.
- [x] Logout and login, and switching users.
- [x] Minimum brightness (2026-12-21): `waystripd` takes the backlight over, and
      the bar works and doesn't flash at 100 nits. At 50 it still did. It
      follows the light above the minimum, is off during suspend and back
      after, and the driver gets the backlight back when `waystripd` stops.
- [x] Suspend and resume (2026-12-21): display, touch and keys work after waking.
- [x] Upgrade from quickshell-dfr: no leftover rule forces configuration 2 at boot.
- [x] `gpu = true` (2026-12-23): suspend and resume, clips fading between tracks,
      and a clip's full 30 fps. Battery use with a `"full"` clip at 15 fps is the
      same as in software as far as could be told: 7.49 W against 7.44 for the
      whole computer, over four rounds of 3 minutes each, which differed by -0.06
      to +0.18 W.

## To verify on hardware

- [ ] Reboot: firmware keys until login, bar after login, firmware keys at the
      login screen and after shutdown starts.

## Could follow

- A tidier look for QML load errors: a broken `touchbar.qml` shows
  Quickshell's error message on the panel. It works, but it is not pretty.
- Idle dimming from QML (`Strip.backlight("dim")` after a timeout).
- Making `gpu = true` (linear dmabufs from the shell) more than an experiment.
  Letting the GPU rotate the frame into the panel's buffer works (tried
  2026-12-23), but isn't worth it: it takes 0.15 ms of CPU time a frame instead
  of 0.41, for 29 MB of memory and a full-panel update for every small change.
- Forwarding the desktop's toplevels (`ext-foreign-toplevel-list`) into the
  Touch Bar compositor.
- A brightness slider for the bar itself. With `waystripd` holding the backlight
  (as for the minimum brightness) every luminance can be set directly.
- Decide on Apple Silicon: a different fallback, or no support.
