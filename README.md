<h1 align="center">Waystrip</h1>

<p align="center">
  <b>A Touch Bar for T2 MacBook Pros, written in QML with <a href="https://quickshell.org">Quickshell</a>.</b>
</p>

<p align="center">
  <img src="docs/images/control-strip.png" alt="The default bar: time, date, battery and the control strip" width="100%">
  <br>
  <sub>The default bar: time, date and battery, with a macOS-style control strip</sub>
</p>

<p align="center">
  <img src="docs/images/function-row.png" alt="The function row, F1 to F12, shown while Fn is held" width="100%">
  <br>
  <sub>Hold Fn for F1–F12</sub>
</p>

<p align="center">
  <a href="https://github.com/Fardinak/waystrip/releases/latest"><img src="https://img.shields.io/github/v/release/Fardinak/waystrip?include_prereleases&label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Fardinak/waystrip" alt="License"></a>
</p>

You write the bar in QML, like any other Quickshell panel; it runs in a small
Wayland compositor that drives the Touch Bar's display directly.

When nothing is driving the bar (no one logged in, a text console, a crash, the
services stopped) the Touch Bar goes back to the keys the T2 firmware draws:
Esc, F-keys and media keys.

The project is young. What has and hasn't been checked on real hardware is
listed in [PLAN.md](PLAN.md).

```
touchbar.qml -> Quickshell -> waystrip (your session) -> Touch Bar display
                                 ^ device access, Fn   v keys, backlight
                                   waystripd (root service)
```

- `waystripd` is a root system service. It switches the Touch Bar between the
  firmware keys and display mode, gives `waystrip` access to the display and
  touch device while your graphical session is active, and takes it back when
  it isn't. It also sends key presses and sets the backlight.
- `waystrip` is a user service: a Wayland compositor with one output, the Touch
  Bar. It starts Quickshell with your bar.

Details: [docs/architecture.md](docs/architecture.md),
[docs/adr/0001-direct-drm-from-a-user-session-compositor.md](docs/adr/0001-direct-drm-from-a-user-session-compositor.md).

## Requirements

- A MacBook Pro with a T2 chip and a Touch Bar. Apple Silicon Macs are not
  supported.
- Linux with the T2 drivers: `appletbdrm` (display), `hid-multitouch` (touch),
  `hid-appletb-kbd` (firmware keys) and `hid-appletb-bl` (backlight), as in the
  [t2linux](https://t2linux.org) kernels.
- Quickshell (developed against 0.3.2).
- A graphical session managed by logind on `seat0`. For `waystrip.service` to
  start at login, the session has to import its environment into the user
  manager and then start `graphical-session.target`. uwsm does both. Without it,
  run `dbus-update-activation-environment --systemd --all` from the compositor's
  autostart, then start a user target of your own that has
  `BindsTo=graphical-session.target` (systemd refuses to start that target
  directly).

## Install

On Arch Linux, build the package in `packaging/arch` (see its README), then:

```sh
sudo systemctl enable --now waystripd.service
systemctl --user enable --now waystrip.service
```

Without these services the Touch Bar keeps showing the firmware keys.
`waystrip.service` is started by `graphical-session.target` and stopped with it.

There is no packaging for other distributions. The units expect the binaries in
`/usr/bin` and the mode script at `/usr/lib/waystrip/waystrip-touchbar-mode`;
the `PKGBUILD` shows where everything goes.

After an update, restart both:

```sh
sudo systemctl restart waystripd.service
systemctl --user restart waystrip.service
```

To uninstall, disable them first; stopping `waystripd` brings the firmware keys
back:

```sh
systemctl --user disable --now waystrip.service
sudo systemctl disable --now waystripd.service
sudo pacman -R waystrip
```

## The default bar

The time, date and battery on the left, and a control strip on the right, like the
one on macOS:

![The control strip, closed](docs/images/control-strip.png)

- The battery is filled to the actual charge. It is green with a bolt while
  charging and with a plug once full on external power, yellow below 20% and
  red at 5% or less.
- `‹` opens the strip over the whole row, with every key: a screenshot key
  (Print Screen; your desktop takes the screenshot), screen brightness,
  keyboard backlight, media and volume. `✕` closes it, and so do 10 seconds
  without a key press.

  ![The control strip, open](docs/images/control-strip-open.png)

- The brightness, keyboard backlight and volume keys each have a slider. Press
  one and slide sideways to change the level from where it is: sliding to the
  right edge of the bar gives the maximum, to the slider's left end the
  minimum. Tap brightness or keyboard backlight to just show their slider;
  tap volume to mute. The slider stays up for 2 seconds after you let go, and
  you can touch it directly to keep adjusting.

  ![The screen brightness slider](docs/images/control-strip-slider.png)

- While media plays, the space in the middle shows it: artwork, title and
  artist, and previous, play/pause and next. The background fills up as the
  track plays; touch it or slide on it to seek. All of these control the player
  shown, over MPRIS.

  ![A track playing](docs/images/media.png)

  8 seconds after you pause, it shrinks to the artwork and a play key. Tap the
  artwork to open it again. It goes away after 10 minutes, or when the player
  closes (`linger` and `keep` in `services/NowPlaying.qml`).

  ![A paused track](docs/images/media-small.png)

  The app's icon sits on the artwork, or takes its place when there is none.
  For a browser tab it is the site's own icon, read from the ones Firefox, Zen
  or LibreWolf keep in their profile. That needs `python3`; without it, and
  with other browsers, it is the browser's icon. Artwork given as a web address,
  as Spotify does, is downloaded.

### Spotify clips

Off by default. Spotify has a short looping clip, its Canvas, for many tracks.
Set `canvasMode` at the top of `shell.qml`, in
[your own copy of the bar](#writing-your-own-bar), to play it on the Touch Bar:

- `"full"`: behind the whole bar.

  ![A clip behind the whole bar](docs/images/canvas-full.gif)

- `"bar"`: behind the seek bar.

  ![A clip behind the seek bar](docs/images/canvas-bar.gif)

It needs the Spotify app (the Flatpak or a native package), `python3` and
`ffmpeg`, and the `"strip"` layout.

- `canvasFps` sets the frames per second, 1 to 30. On a MacBookPro16,2 the shell
  and `waystrip` together took this much of one CPU core:

  | | 15 fps (default) | 30 fps |
  |---|---|---|
  | `"bar"` | 2.6% | 5% |
  | `"full"` | 4.4% | 10% |

  Without a clip it was 0.3%. Memory use goes up by up to about 100 MB.
- With [`gpu = true`](#gpu-rendering-experimental), keys over a `"full"` clip are
  frosted glass.

  ![Frosted keys over a clip](docs/images/canvas-glass.png)

- It is off in the power saver profile of power-profiles-daemon, and holds still
  while the music is paused.
- The clip's address is read from the data the Spotify app keeps on disk, and the
  clip is then downloaded from Spotify, without your account. That data is
  Spotify's own and undocumented, so an update of the app may stop this from
  working. The bar then looks as it does without a clip.
- When the track changes, the clip fades out and the next one in. If they have
  the same clip, it just goes on.
- A new clip took 3 to 11 seconds to show, one seen before a moment. The last
  30 or so are kept, in Quickshell's cache folder.

To switch while the bar runs, until it reloads:

```sh
qs -p ~/.config/quickshell/touchbar ipc --any-display call canvas set full   # or bar, off
```

### Emoji and word suggestions

Off by default. Set `emoji`, and `suggestions` too if you want them, to `true`
at the top of `shell.qml`, in
[your own copy of the bar](#writing-your-own-bar). While you are in a text field
the space in the middle then has:

- An emoji key. It opens a row to swipe through, in sections: the emoji found
  for the word you are typing, which take its place when tapped, then the ones
  you use most, then each category. The key beside `✕` shows the section in
  view; tap it to jump to another. Any other emoji tapped goes in at the
  cursor.

  ![The emoji, found for “thinking”](docs/images/emoji.png)

  ![The sections to jump to](docs/images/emoji-sections.png)

- The three words that may come next, or that finish the one you are typing.
  The likeliest is in the middle.

  ![Word suggestions](docs/images/words.png)

- Up to three emoji, in the third word's box, when the word you are typing is
  a whole word of their names or keywords. A tap puts the emoji in place of
  the word. The ones you use most come first.

  ![Emoji for “thinking”](docs/images/words-emoji.png)

- Fixes, in orange, when the word you just typed is misspelled. Tap the word in
  quotes to keep it, from then on too.

  ![A misspelled word](docs/images/words-fix.png)

Typing takes the space from a media panel, which shrinks beside it. After 15
seconds without typing the panel gets it back.

It needs `python3`, and a desktop that offers `input-method-unstable-v2` to
input methods, such as Hyprland or Sway. The misspelled words also need
`hunspell` and a dictionary for each language in `languages`
(`"en_US,fa_IR"`, one for each script). What to know before turning it on:

- **It is your desktop's input method while it runs**, so it can't be used along
  with Fcitx or IBus. It never grabs the keyboard; what you type goes straight
  to the app.
- **It learns from what you type.** The words, and which ones follow each other,
  are kept in `~/.local/share/waystrip/words.json`, which only you can read, and
  nothing is sent anywhere. Delete the file to forget them. Misspelled words
  aren't learned, nor is anything in password fields.
- **It stays out of terminals and learns nothing in private browser windows**,
  but it can recognise those only on Hyprland.
- **Suggestions need the app to share the text of the field.** GTK apps and
  Firefox do. Chromium and Electron apps often don't, so there you only get the
  emoji key.
- Words that come next are English only. Other languages get fixes, and the
  words you have typed before.
- The emoji are drawn with your default emoji font (`fc-match emoji`). OpenMoji
  Color comes out blank.
- Emoji are found by their English names and keywords. To find them in another
  language too, run `scripts/emoji-data.py add fa` (or `de`, `pt_BR`, …) in
  your own copy of the bar. `scripts/emoji-data.py update` brings the emoji
  and every language there up to date. Both download from Unicode's
  [CLDR](https://cldr.unicode.org) data.

### Other settings

Brightness is set through logind (`SetBrightness` on your session), so it needs
no root or udev rules. Volume is the default PipeWire output.

Set `showStatus` to `false` at the top of `shell.qml` to leave out the time,
date and battery.

The previous layout, every key in groups, is still there: set `layout` to
`"keys"` at the top of `shell.qml`.

![The keys layout](docs/images/keys.png)

Holding Fn shows F1–F12 in either layout.

## Writing your own bar

Put a Quickshell config at `~/.config/waystrip/touchbar.qml` and copy the helper
next to it:

```sh
mkdir -p ~/.config/waystrip
cp /usr/share/waystrip/touchbar/Strip.qml ~/.config/waystrip/
```

The Touch Bar is the only screen, 2008×60 pixels. A minimal bar:

```qml
import QtQuick
import Quickshell
import Quickshell.Wayland

ShellRoot {
    PanelWindow {
        anchors { left: true; right: true; top: true; bottom: true }
        exclusionMode: ExclusionMode.Ignore
        color: "black"

        Row {
            anchors.centerIn: parent
            spacing: 8

            Repeater {
                model: Strip.fn ? ["F1", "F2", "F3", "F4"] : ["MUTE", "VOLUMEDOWN", "VOLUMEUP"]

                Rectangle {
                    id: button
                    required property string modelData
                    width: 120; height: 50; radius: 8
                    color: area.pressed ? "#555" : "#333"

                    Text { anchors.centerIn: parent; text: button.modelData; color: "white" }
                    MouseArea { id: area; anchors.fill: parent; onClicked: Strip.key(button.modelData) }
                }
            }

            Rectangle {
                width: 120; height: 50; radius: 8; color: "#333"
                Text { anchors.centerIn: parent; text: "Copy"; color: "white" }
                MouseArea { anchors.fill: parent; onClicked: Strip.key("C", ["LEFTCTRL"]) }
            }
        }
    }
}
```

`Strip` is a singleton (Quickshell picks it up from the same directory):

| Member | Meaning |
|---|---|
| `fn` | `true` while Fn is held |
| `display` | `true` while the Touch Bar shows the shell |
| `needsEsc` | `true` if the keyboard has no physical Esc key (the 2018 and 2019 models, `MacBookPro15,*`), so the bar should offer one |
| `connected` | `true` while connected to `waystrip` |
| `key(name, modifiers)` | Tap a key. `name` is a Linux `KEY_*` name without the prefix (`F1`, `ESC`, `VOLUMEUP`, `C`); `modifiers` is an optional list such as `["LEFTCTRL"]` |
| `press(name, modifiers)`, `release(name, modifiers)` | Hold a key and let it go. Held keys are released if the shell exits |
| `backlight(level)` | `"on"`, `"dim"` or `"off"`. Goes back to `"on"` whenever the bar is handed over again |

To start from the default bar instead, copy the whole directory:
`cp -r /usr/share/waystrip/touchbar ~/.config/quickshell/touchbar`.
Its parts can be reused in your own bar. Import a folder with
`import qs.components` (and so on) from any file in the directory:

| File | What it is |
|---|---|
| `shell.qml` | The window, and the `layout`, `showStatus`, `emoji`, `suggestions`, `languages`, `canvasMode` and `canvasFps` switches |
| `Strip.qml` | The helper singleton above |
| `components/Key.qml` | A key that holds a Linux key while touched |
| `components/TapKey.qml` | A key-shaped button with an `icon` or a `label` that runs QML when tapped (`onTapped`) |
| `components/KeyGroup.qml` | Keys joined into one group, from a list of `{ name, icon }` |
| `components/LevelSlider.qml` | A slider for any level. It shows `value` (0–1) with `icon`, reports touches through `moved(value)`, and keeps touches from reaching what's under it |
| `components/SliderKey.qml` | A key that drives a control strip's slider when you slide on it |
| `components/Icon.qml` | An icon from `icons/`, by name |
| `components/BatteryIcon.qml` | A battery filled to `level` (0–1), with a bolt while `charging` and a plug when `full`; `upright` stands it on end |
| `components/PanelHost.qml`, `components/Panel.qml` | Share a space between panels of your own: the one with the highest `priority` gets it, the others shrink to `miniWidth`. A panel sets `active` while it has something to show, lays itself out by `full`, and calls `expand()` when tapped |
| `components/EmojiGrid.qml` | The row of emoji, in sections; `picked(emoji, found)` on a tap, `found` if it was found for the word being typed. `use(emoji)` counts a use, `rank(list)` puts the most used first |
| `components/SeekBar.qml` | Where an MPRIS `player` is in its track, as a fill behind other content; slide on it to seek |
| `components/Glass.qml` | Frosted glass over the clip, for a key's background (GPU only). Its shaders are in `shaders/`; run `scripts/build-shaders.sh` after changing them |
| `components/Glow.qml` | Light under the finger on a key (GPU only) |
| `components/PlayPauseIcon.qml` | The play or pause icon; on the GPU, one turns into the other |
| `components/RoundedImage.qml` | An image with rounded corners (GPU only) |
| `components/CanvasClip.qml` | The current frame of a Spotify clip: `sheet` is `SpotifyCanvas.barClip` or `fullClip` |
| `services/SpotifyCanvas.qml` | A singleton with the Spotify clip of `player`'s track: `mode`, `fps`, and `behind` while it is behind the whole bar |
| `services/NowPlaying.qml` | The MPRIS `player` to show: the one playing, or that has paused within 10 minutes; `current` until 8 seconds after |
| `services/Writing.qml` | The desktop's focused text field: `active`, the `items` suggested for it, `choose(word)` and `insert(text)`; the word being typed (`query`), the `emoji` it names and those `found` by its start, and `replace(emoji)` |
| `services/SourceIcon.qml` | Where a `player` plays from: `icon` and, for a browser tab, `siteName` |
| `services/VolumeLevel.qml` | The default PipeWire output's volume: `value`, `set(value)`, `muted`, `toggleMute()`, `icon` |
| `services/BacklightLevel.qml` | A backlight or LED from `/sys/class/backlight` or `/sys/class/leds`, with the same `value`, `set(value)` and `icon`. Pick it with `device`, or a `match` pattern such as `"*kbd_backlight*"` |
| `modules/` | The bar's rows: `Status`, `KeysRow`, `StripRow` with its panels (`MediaPanel`, `WritingPanel`) and `ControlStrip`, and `FnRow` |

A brightness slider of your own, for example:

```qml
import qs.components
import qs.services

BacklightLevel { id: screen; minimum: 0.01 }

LevelSlider {
    width: 460; height: 60
    value: screen.value
    icon: screen.icon
    onMoved: v => screen.set(v)
}
```

The default bar shows an Esc key only where `Strip.needsEsc` is true. To do the
same in your own bar:

```qml
Key { visible: Strip.needsEsc; name: "ESC"; label: "esc" }
```

Keys go to the focused window of your desktop, as if typed on the keyboard.
Modifiers held on the built-in keyboard apply to them, so Ctrl+Alt there and
F2 on the bar switch to the second console; `modifiers` is only for keys the
bar adds itself.
Under the hood `Strip` talks to `waystrip` over the socket in
`$WAYSTRIP_SOCKET`; the protocol is in
[docs/architecture.md](docs/architecture.md#qml-control-socket) if you want to
use it directly.

Quickshell reloads the bar when you save a file; if the new version has an
error, the old one stays up. The log (`journalctl --user -u waystrip.service`)
includes Quickshell's output.

### Which shell runs

The first match wins:

1. `command` in `~/.config/waystrip/config.toml`
2. `~/.config/waystrip/touchbar.qml`
3. `~/.config/quickshell/touchbar/shell.qml`
4. `/usr/share/waystrip/touchbar/shell.qml` (the default bar)

`~/.config` stands for `$XDG_CONFIG_HOME`.

### config.toml

```toml
# Replaces the lookup above. A list is run directly; a string is run with sh -c.
command = ["quickshell", "-p", "/home/me/bars/touchbar.qml"]

# Extra environment for the shell. Overrides waystrip's defaults.
[env]
QS_ICON_THEME = "Papirus-Dark"
```

If the file has an error or an unknown key, no shell is started (the firmware
keys stay) until it is fixed. The shell also gets `WAYLAND_DISPLAY` (the Touch
Bar compositor), `WAYSTRIP_SOCKET`, `QT_QPA_PLATFORM=wayland` and
`QT_QUICK_BACKEND=software` (`rhi` with `gpu = true`).

Programs started from the bar inherit that `WAYLAND_DISPLAY` and would open on
the Touch Bar. Start them through your desktop (for example Hyprland's
`dispatch exec`), or with `WAYLAND_DISPLAY=$WAYSTRIP_DESKTOP_WAYLAND_DISPLAY`.

### Minimum brightness

At low brightness the Touch Bar can flash. The T2 sets the brightness from its
light sensor, and indoors it often picks a level in the range that flashes. A
minimum prevents that:

```toml
[backlight]
min_brightness = 100   # nits; the panel goes up to about 357
```

Restart `waystrip.service` after changing it.

- Above the minimum the bar still follows the light around you.
- 100 is a good start. On the one machine tried (MacBookPro16,2), the bar
  flashed at up to 39 nits and looked steady from 40.3 nits up when each level
  was watched for a minute or more, but in daily use it took 100 to stop the
  flashing. The flashes get rarer as the bar gets brighter, so give a lower
  value some time before trusting it.
- It also applies to the firmware keys while `waystripd` runs, once `waystrip`
  has started. Remove the setting, or stop `waystripd`, and the T2 is back to
  choosing by itself.
- `Strip.backlight("dim")` does nothing while it is set: dim is a tenth of the
  brightness.
- The kernel driver can't do this, so `waystripd` takes the backlight over from
  it. Until it gives it back, `/sys/class/backlight/appletb_backlight` is gone.
  The bar goes dark for a moment when that changes hands.

### Software rendering

Unless you turn on [GPU rendering](#gpu-rendering-experimental), the compositor
accepts only shared-memory (`wl_shm`) buffers, so the shell is started with
`QT_QUICK_BACKEND=software`. Qt Quick works normally with it, but `ShaderEffect`
and effects built on it (`MultiEffect`, `Qt5Compat.GraphicalEffects`) don't
render. To use them without a GPU, override the backend in `config.toml` (tested
without the panel only):

```toml
[env]
QT_QUICK_BACKEND = "rhi"
LIBGL_ALWAYS_SOFTWARE = "1"   # Mesa llvmpipe, presented through wl_shm
```

### GPU rendering (experimental)

```toml
gpu = true   # at the top of config.toml, before any [section]
```

The shell then draws with OpenGL, so shaders and effects work. It is not for
saving power: the Touch Bar is a USB display, so every frame is still read back,
rotated and sent by the CPU. On a MacBookPro16,2, with a [Spotify clip](#spotify-clips)
playing, the shell and `waystrip` together took this much of one CPU core:

| | Software | GPU |
|---|---|---|
| `"bar"`, 15 fps | 2.6% | 3.7% |
| `"full"`, 15 fps | 4.4% | 5.3% |
| `"bar"`, 30 fps | 5.0% | 6.8% |
| `"full"`, 30 fps | 10.0% | 10.4% |

That is with frosted keys in `"full"`. The GPU was also busy for up to 3% of the
time. The shell took about 40 MB more memory without a clip, and up to 80 MB of
graphics memory with one, which may partly overlap.

Restart `waystrip.service` after changing it. With two GPUs, Intel's is used.
Without a usable one, or if the shell exits three times in a row soon after
starting, it draws in software until `waystrip` restarts. To pick a GPU yourself,
set `WAYSTRIP_RENDER_NODE` for the service, to `/dev/dri/renderD129` for example. Put items at whole pixels:
between two, their edges are blended, where the software renderer would snap.

### Other toolkits

The shell is an ordinary Wayland client. Any program that shows a layer-shell or
xdg-shell surface with `wl_shm` buffers, or linear dmabufs with
`gpu = true` (GTK with gtk4-layer-shell, AGS, a
custom client) can replace Quickshell through `command`. It can send keys and
set the backlight through the socket in `$WAYSTRIP_SOCKET`. To replace
`waystrip` itself, see "Writing your own client" in
[docs/architecture.md](docs/architecture.md).

## Troubleshooting

```sh
/usr/lib/waystrip/waystrip-touchbar-mode status         # USB configuration and display state
journalctl -b -u waystripd.service                      # root service
journalctl -b --user -u waystrip.service                # compositor and Quickshell
sudo systemctl stop waystripd.service                   # firmware keys back
sudo /usr/lib/waystrip/waystrip-touchbar-mode keyboard  # the same by hand, if waystripd isn't running
```

**Your bar doesn't start.** If it has an error when it starts, Quickshell exits
and the firmware keys stay. `waystrip` retries after 0.5, 1, 2 and 4 seconds,
then once a minute, and never shows the default bar in place of yours. The error
is in the `waystrip` log. Move your `touchbar.qml` (or `command`) aside to get
the default bar back.

**The bar stays blank.** Failures normally end in the firmware keys. A blank bar
means that either your shell is running but draws nothing, or the switch back to
the firmware keys failed; stop `waystripd` and check `status`, which should say
configuration 1.

**The firmware keys stay although you are logged in.** Check that both
services are running, that `graphical-session.target` is active
(`systemctl --user status graphical-session.target`), and that your session is
the active one on `seat0` (`loginctl`) and of type `wayland`, `x11` or `mir`
(`loginctl show-session <id> -p Type`).

**The bar flashes or flickers.** Set a
[minimum brightness](#minimum-brightness). If there is one and the bar still
flashes, look for `brightness` in the log of `waystripd.service`.

**The bar freezes, or leaves stale pixels behind.** The Touch Bar sometimes
stops answering the updates `appletbdrm` sends it (`journalctl -k | grep
appletbdrm` shows `Failed to read response (-110)`, then `Failed to send
message (-110)` once a second). The driver still reports success, so
`waystrip` judges a flush by its duration: after one that took a second it
repaints the whole panel, and after three in a row it hands the bar to
`waystripd` for a reset (the firmware keys show for a few seconds). Both are
logged as warnings. The driver provokes it with any update whose USB request
is a whole number of 512-byte packets; `waystrip` adds a row of pixels to such
updates, so this should no longer happen. To log every flush and touch, and to
try other update shapes:

```sh
systemctl --user set-environment RUST_LOG=info,waystrip=debug
systemctl --user set-environment WAYSTRIP_CLIPS=bands   # or full; default damage
systemctl --user restart waystrip.service
journalctl --user -u waystrip.service -o short-precise -f
systemctl --user unset-environment RUST_LOG WAYSTRIP_CLIPS  # back to normal
```

## Development

```sh
cargo build
cargo test
# These run the real Quickshell against a fake panel:
cargo test -p waystrip --test harness -- --ignored --test-threads=1
# The bar's Python helpers:
python3 scripts/test-site-icon.py
python3 scripts/test-canvas.py
python3 scripts/test-text-input.py
```

`scripts/build-word-data.py` builds the word statistics in
`share/waystrip/touchbar/data`, and
`share/waystrip/touchbar/scripts/emoji-data.py update` the emoji and their
English names and keywords.

No test touches the Touch Bar. To run `waystrip` from a checkout on the real
one:

```sh
systemctl --user stop waystrip.service
WAYSTRIP_DATA_DIR=$PWD/share/waystrip target/debug/waystrip
```

Its other environment variables are listed at the top of
`crates/waystrip/src/main.rs`.

## Credits

Waystrip grew out of a fork of
[tiny-dfr](https://github.com/AsahiLinux/tiny-dfr) by the Asahi Linux
contributors. The display setup, pixel rotation and udev rules are based on it.
The fork, with its history and an earlier design that kept the daemon, is at
[quickshell-dfr](https://github.com/Fardinak/quickshell-dfr).

The word statistics are made from the English sentences of
[Tatoeba](https://tatoeba.org), by its contributors, under
[CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/). The emoji,
and their names and keywords, are from the
[Unicode](https://www.unicode.org/license.txt) emoji and CLDR data; more English
keywords are from [emojilib](https://github.com/muan/emojilib), © Mu-An Chiou,
under the MIT license.

## License

MIT, see [LICENSE](LICENSE). The data in `share/waystrip/touchbar/data` has its
own terms, see above.
