//! Original user32 (D233–D236; M9 Task 23 D329 to D334). Window, class and queue
//! state lives behind the private bridge ([`bridge`]); window procedures are called
//! here, in guest code ([`proc`]), with A/W conversion and Windows'
//! exception policies.
//!
//! Handles, messages, their parameters and the program's functions have types of their
//! own (D1499). The files that do not have them yet see the others through [`old`].
#![no_std]
#![allow(non_snake_case)]
// While [`old::imports`] is there: it declares the same imports with numbers.
#![allow(clashing_extern_declarations)]

extern crate alloc;
guest_common::explicit_allocators_only!();

mod accel;
mod bridge;
mod broadcast;
mod caption;
mod class;
mod clipboard;
mod combo;
mod controls;
mod create;
mod cursor;
mod dde;
mod ddeconv;
mod ddeml;
mod default;
mod desktop;
mod devnotify;
mod dialog;
mod dirlist;
mod display_config;
mod dpihost;
mod draw;
mod drawstate;
mod edit;
mod focus;
mod geometry;
mod handle;
mod hooks;
mod iconfile;
mod iconinfo;
mod idle;
mod imports;
mod inject;
mod keyboard;
mod layered;
mod list;
mod listbox;
mod longs;
mod mask;
mod mdi;
mod menu;
mod message;
mod meta;
mod mouse;
mod msgbox;
mod old;
mod paint;
mod pointer;
mod proc;
mod props;
mod ptr;
mod query;
mod queue;
mod rawinput;
mod rect;
mod scroll;
mod send;
mod settings;
mod shape;
mod shutdown;
mod state;
mod station;
mod strings;
mod surface;
mod tabbed;
mod text;
mod window;
mod winevents;

use handle::HModule;
use nt_types::Ptr;

guest_common::dll_entry!(dll_main);

/// user32's DllMain: at process attach it registers its system classes
/// (M9 Task 26, D371, D386). A thread that ends takes what it set with it.
extern "system" fn dll_main(instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    const PROCESS_ATTACH: u32 = 1;
    const THREAD_DETACH: u32 = 3;
    match reason {
        PROCESS_ATTACH => {
            let instance = HModule::from_wide(nt_types::wide(instance));
            state::set_module(instance);
            menu::register_system_classes(instance.wide());
        }
        THREAD_DETACH => {
            hooks::thread_gone();
            winevents::thread_gone();
            shutdown::thread_gone();
        }
        _ => {}
    }
    1
}

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));
