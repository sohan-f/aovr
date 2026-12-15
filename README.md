# AOVR

![AOVR demo](assets/demo.png)

TUI for managing Android Runtime Overlays (RRO) in Termux: targets grouped with overlay counts, toggle with `Space`, apply with `Enter`. Shipped binary: zero dependencies (no std, no libc; raw syscalls, static) at under 100KB.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/sohan-f/aovr/master/install.sh | sh
aovr
```

Rooted device required; root is handled internally via `su -c`.

## Keys

| Key | Action |
| :--- | :--- |
| `↑`/`↓`, `j`/`k` | Move cursor |
| `g`/`G`, `Home`/`End` | First / last item |
| `PgUp`/`PgDn`, `Ctrl-u`/`Ctrl-d` | Page / half-page |
| `h`/`←`/`Esc` | Clear search, go back |
| `l`/`→`/`Enter` | Open detail / apply and go back |
| `Space` | Toggle overlay in Detail |
| `/` | Smart-case search (target + overlay names; bar is clickable) |
| Wheel / click | Scroll; focus search bar, `×` clears |
| `r` | Refresh (`cmd overlay list`) |
| `a` | About / keyboard reference |
| `q` | Quit |

## How it works

Wraps `su -c cmd overlay list|enable|disable <pkg>`, parsing output into targets with enabled/disabled/broken overlays. Binder failures (e.g. `Failed transaction`) show as a status message; press `r` to retry instead of restarting.

## Building

Needs Rust >= 1.98 on a Linux aarch64/x86_64 host. The Android release is cross-compiled in CI (NDK there); locally you build the host binary.

```bash
cargo test

# Ship build: static, no std, no libc (raw syscalls only)
RUSTFLAGS="-C link-arg=-nostdlib -C link-arg=-static -C link-arg=-Wl,-z,max-page-size=16384 --cfg aovr_nostd" \
  cargo build --locked --release --no-default-features

# Dev build: larger std-linked binary, virtual mode off-Android
cargo build --release
```

## Virtual mode (dev)

On non-Android hosts the UI replays a bundled real-device capture (31 targets / 126 overlays, `virtual ·` badge); toggles stay in-memory.

| Variable | Effect |
| :--- | :--- |
| `AOVR_TARGETS_FILE` | Replay a recorded `cmd overlay list` capture (highest priority) |
| `AOVR_SU` | Force the real `su -c` path even off-device |

Priority: `AOVR_TARGETS_FILE` → `AOVR_SU` → Android `/system/bin/su` → bundled list.

## License

MIT
