// Builds on any host for development; CI cross-compiles release binaries for
// `aarch64-linux-android`. See README "Building".
// Ship builds (`--cfg aovr_nostd`, see README) are no_std/no_libc and
// start at `_start`; plain builds keep std for tests/debugging.
#![cfg_attr(aovr_nostd, no_std)]
#![cfg_attr(aovr_nostd, no_main)]

#[cfg(aovr_nostd)]
#[macro_use]
extern crate alloc;
#[cfg(not(aovr_nostd))]
extern crate alloc;

mod app;
mod error;
mod event;
mod keys;
mod parsers;
mod screens;
mod shell;
mod sys;
mod term;
mod ui;

use alloc::format;

use app::App;
use error::Result;
use event::Outcome;
use term::Terminal;
use ui::{Buffer, Renderer, theme::Rect};

#[cfg(aovr_nostd)]
#[global_allocator]
static ALLOCATOR: sys::MmapAllocator = sys::MmapAllocator::new();

#[cfg(aovr_nostd)]
#[panic_handler]
fn panic_handler(_: &core::panic::PanicInfo) -> ! {
    sys::restore_terminal_best_effort();
    sys::exit_group(134);
}

// sysroot alloc objects reference the unwind personality even with
// panic=abort; these stubs satisfy the linker, never unwind.
#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub extern "C" fn _Unwind_Resume() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn _start() -> ! {
    core::arch::naked_asm!("mov x0, sp", "bl {}", sym entry_from_stack)
}

#[cfg(aovr_nostd)]
extern "C" fn entry_from_stack(sp: *const usize) -> ! {
    sys::init_environ(sp);
    let code = run();
    sys::exit_group(code);
}

#[cfg(not(aovr_nostd))]
fn main() {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        sys::restore_terminal_best_effort();
        original_hook(info);
    }));
    let code = run();
    if code != 0 {
        std::process::exit(code);
    }
}

fn run() -> i32 {
    let mut term = Terminal::new();
    if let Err(err) = term.enable_raw() {
        let _ = sys::write_all(2, format!("aovr: {err}\n").as_bytes());
        return 1;
    }

    let result = run_app(&mut term);
    term.restore();

    match result {
        Ok(()) => 0,
        Err(err) => {
            let _ = sys::write_all(2, format!("aovr: {err}\n").as_bytes());
            1
        }
    }
}

fn run_app(term: &mut Terminal) -> Result<()> {
    let mut renderer = Renderer::new()?;
    let mut app = App::load();

    // Redraw only on change; idle blocks in poll until the status deadline
    // instead of repainting at 20 fps on a battery-powered device.
    let mut dirty = true;
    loop {
        if dirty {
            let (width, height) = term.size();
            let mut buf = Buffer::new(width, height);
            ui::draw(&mut buf, &mut app, Rect::new(0, 0, width, height));
            renderer.draw(buf)?;
            dirty = false;
        }

        if app.tick() {
            dirty = true;
            continue;
        }

        let timeout = app.poll_timeout();
        match event::handle(&mut app, term, timeout)? {
            Outcome::Quit => break,
            Outcome::Changed => dirty = true,
            Outcome::Unchanged => {}
        }
    }

    Ok(())
}
