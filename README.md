# promptrecover

`promptrecover` is a small Linux user daemon that records recent typed text and lets you paste it back with a global keybind. It is designed for Hyprland/Wayland systems, with X11/XWayland fallback paths where practical.

Security model: this is intentionally a local keylogging daemon. History stays on disk under `~/.local/share/promptrecover/history.json`, but any process with access to that file can read it. 

## Features

- Captures keyboard events from `/dev/input/event*` using evdev.
- Decodes text through `libxkbcommon`; set `keyboard_layout` in config if your environment does not export `XKB_DEFAULT_*`.
- Splits prompts when the pause between keystrokes exceeds `pause_threshold_ms` (default: 5000).
- Keeps an atomic JSON history with the newest `history_size` prompts (default: 80).
- Persists the active prompt every `flush_interval_ms`, so recovery works before the idle threshold expires.
- Applies ordinary Backspace and Ctrl+Backspace corrections to the active recovery buffer.
- Supports multiple keyboards and periodic hotplug rescans.
- Supports Hyprland-aware window exclusions through `hyprctl activewindow -j`.
- Pastes with `wtype` on Wayland, `wl-copy` + `wtype` clipboard fallback, or `xdotool` on X11/XWayland.
- Uses `wofi`, `fuzzel`, `rofi`, or Vicinae dmenu mode for history selection.

## Install From Source

Install build and runtime dependencies first:

```sh
# Arch Linux
sudo pacman -S rust libxkbcommon wtype wl-clipboard wofi
```

Build and install into your user-local prefix:

```sh
git clone https://github.com/TheWoomy27/promptrecover.git
cd promptrecover
cargo build --release
install -Dm755 target/release/promptrecover ~/.local/bin/promptrecover
install -Dm644 install/promptrecover-local.service ~/.config/systemd/user/promptrecover.service
```

Create the default config and start the user service:

```sh
~/.local/bin/promptrecover config
systemctl --user daemon-reload
systemctl --user reset-failed promptrecover.service
systemctl --user enable --now promptrecover.service
```

Check that input permissions and helper tools are correct:

```sh
promptrecover doctor
```

If `~/.local/bin` is not in your `PATH`, use the full path:

```sh
~/.local/bin/promptrecover doctor
```

The source-install service file uses:

```ini
ExecStart=%h/.local/bin/promptrecover daemon
```

Do not install `install/promptrecover.service` for a source install. That file is for distro packages that install the binary to `/usr/bin/promptrecover`.

`fuzzel`, `rofi`, and `vicinae` are optional selector alternatives. `notify-send` is optional for notifications.

## Arch Package

`packaging/PKGBUILD` is a release-tarball template for future Arch packaging. It is not needed for a normal source checkout install.

## Hyprland Keybinds

Recommended: let Hyprland own global shortcuts and call the CLI. This avoids duplicate trigger handling and follows the compositor's current binding model.

Hyprland 0.55+ Lua config:

```lua
hl.bind("SUPER + ALT + V", hl.dsp.exec_cmd("promptrecover last --paste"))
hl.bind("SUPER + SHIFT + P", hl.dsp.exec_cmd("promptrecover menu"))
```

Hyprland 0.54 and older hyprlang config:

```ini
bind = SUPER ALT, V, exec, promptrecover last --paste
bind = SUPER SHIFT, P, exec, promptrecover menu
```

Autostart can be handled by systemd, or directly from Hyprland:

```ini
exec-once = systemctl --user start promptrecover.service
```

The config also contains `default_keybind` and `menu_keybind`. Set `daemon_hotkeys = true` only if you want `promptrecover daemon` to detect those chords itself from raw input events.

## CLI

```sh
promptrecover daemon              # run monitor in the foreground
promptrecover history             # print recent prompt previews
promptrecover history --json      # print raw JSON entries
promptrecover last                # print latest prompt
promptrecover last --paste        # paste latest prompt
promptrecover menu                # choose and paste a prompt
promptrecover menu --no-paste     # choose and print a prompt
promptrecover clear               # clear saved history
promptrecover doctor              # diagnose permissions and helpers
```

## Configuration

The daemon reads `~/.config/promptrecover/config.toml`. The packaged example is in `config/promptrecover.toml`.

Important options:

```toml
pause_threshold_ms = 5000
history_size = 80
default_keybind = "Super+Alt+V"
menu_keybind = "Super+Shift+P"
enable_notifications = true
ignore_password_fields = true
daemon_hotkeys = false

paste_backend = "auto" # auto, wtype, clipboard, xdotool
selector = "auto"      # auto, wofi, fuzzel, rofi, vicinae
```

Window filtering:

```toml
capture_window_classes = [] # empty means all non-ignored windows
ignore_window_classes = ["bitwarden", "keepassxc", "pinentry"]
ignore_window_titles = ["password", "passphrase", "secret"]
ignore_device_names = ["virtual", "wtype", "ydotool", "uinput"]
```

Wayland does not provide a global API that tells a background process whether the focused widget is a password field. `ignore_password_fields = true` therefore uses class/title exclusions, not field-level detection. Treat browser password fields as a residual risk.

## Editing Limitations

`promptrecover` observes keyboard events, not the focused application's text buffer. It reliably reconstructs normal linear typing and common Backspace corrections. It cannot reliably detect mouse selection, mouse-driven cursor movement, selected-text replacement, or application-specific text transformations. Wayland intentionally does not expose that editor state to a background client.

If you select words with the mouse and replace or delete them, the recovered prompt may contain the earlier linear keystroke history rather than the final on-screen text. This is a protocol and architecture limit, not a parser bug.

## Input Permissions

The daemon must read keyboard event nodes under `/dev/input/event*`. On many distributions this requires membership in the `input` group:

```sh
sudo usermod -aG input "$USER"
# log out and back in, or terminate the user session
loginctl terminate-user "$USER"
```

This is a serious permission: the `input` group can read all input devices. A narrower alternative is a local udev/ACL rule for specific keyboards, but those rules are machine-specific.

## Other Distributions

The program itself is distribution-neutral. It needs `libxkbcommon`, access to `/dev/input/event*`, and optional helpers such as `wtype`, `wl-clipboard`, and a selector.

For Fedora, RHEL, openSUSE, and other RPM-based distributions, package it as an RPM that installs:

- `/usr/bin/promptrecover`
- `/usr/lib/systemd/user/promptrecover.service`
- `/usr/share/doc/promptrecover/README.md`
- `/usr/share/licenses/promptrecover/LICENSE`

For Debian and Ubuntu, package it as a `.deb` with equivalent paths:

- `/usr/bin/promptrecover`
- `/usr/lib/systemd/user/promptrecover.service`
- `/usr/share/doc/promptrecover/README.md`
- `/usr/share/doc/promptrecover/copyright`

Flatpak is a poor fit because the daemon needs direct input-device access. AppImage can ship the binary, but it still cannot solve service installation or `/dev/input` permissions cleanly. Native distro packages are the correct distribution model here.

## Troubleshooting

`promptrecover doctor` reports readable keyboard devices and helper binaries.

If no keyboard devices are readable, fix `/dev/input/event*` permissions. On Arch, `input` group membership is the usual direct-access route.

If text capture is wrong for your layout, set:

```toml
keyboard_layout = "us"
keyboard_variant = ""
keyboard_options = ""
```

or export `XKB_DEFAULT_LAYOUT`, `XKB_DEFAULT_VARIANT`, and `XKB_DEFAULT_OPTIONS` in the user service environment.

If paste does nothing on Wayland, install `wtype` and confirm your compositor supports the virtual keyboard protocol. Clipboard fallback also needs `wl-clipboard`.

If `promptrecover menu` fails, install one selector backend (`wofi`, `fuzzel`, `rofi`, or `vicinae`) or set `selector` to the backend you use.

If history contains shortcut letters, keep `capture_with_ctrl`, `capture_with_alt`, and `capture_with_super` false. Some AltGr layouts may require `capture_with_alt = true`; that is a layout-specific compromise.

Backspace handling defaults to corrected output:

```toml
backspace_behavior = "apply"
```

Set it to `"preserve"` if you want recovery history to keep deleted mistakes. During paste, `paste_enter_as_shift_enter = true` emits saved newlines as Shift+Enter for `wtype` and `xdotool`, which avoids accidental submission in many chat boxes and prompt fields.

## References

- Hyprland binds: https://wiki.hypr.land/Configuring/Basics/Binds/
- wtype usage: https://github.com/atx/wtype
- systemd unit files: https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html
- Arch input group context: https://wiki.archlinux.org/title/Users
