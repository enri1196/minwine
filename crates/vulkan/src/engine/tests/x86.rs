//! The engine's tests as a 32-bit program (D1160): each call's data is
//! narrowed to the x86 layouts, goes through [`crate::x86::call`], and what
//! came back is widened again. The narrowing below is the converter's
//! opposite, written apart from it; both read the same tables, which nt-types
//! checks against the C compiler.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use nt_types::vulkan::x86::{Field, Kind, LAYOUTS, Layout, Len, PLANS, Plan, To, UNIONS, by_stype};
use nt_types::vulkan::{BLOCK_SLOTS, Dispatch};

use super::*;
use crate::layout::{field_u32, field_u64, set_field_u32, set_field_u64};
use crate::memory::fake::{High, Low};
use crate::x86::tests::Table;

thread_local! {
    /// The 32-bit program's handles, while this thread runs as one.
    static PROGRAM: RefCell<Option<Rc<Table>>> = const { RefCell::new(None) };
}

pub(super) fn program() -> Option<Rc<Table>> {
    PROGRAM.with(|p| p.borrow().clone())
}

/// A structure or array of the test's and its x86 twin.
struct Twin {
    wide: u64,
    narrow: u64,
    n: usize,
    what: What,
    sent: Vec<u8>,
}

#[derive(Clone, Copy)]
enum What {
    Struct(&'static Layout),
    Word(To),
}

impl What {
    fn sizes(self) -> (usize, usize) {
        match self {
            What::Struct(l) => (l.size32 as usize, l.size64 as usize),
            What::Word(_) => (4, 8),
        }
    }
}

struct Narrow<'a> {
    m: &'a FakeMemory,
    handles: &'a Table,
    twins: Vec<Twin>,
    /// A looped chain has a looped twin.
    done: HashMap<u64, u64>,
}

fn variant(index: u16, selector: u32) -> Option<&'static [Field]> {
    let v = UNIONS[usize::from(index)].variants;
    v.iter().find(|v| v.when.contains(&selector)).or_else(|| v.iter().find(|v| v.when.is_empty())).map(|v| v.fields)
}

fn dispatchable(object_type: u32) -> Option<Dispatch> {
    [Dispatch::Instance, Dispatch::PhysicalDevice, Dispatch::Device, Dispatch::Queue]
        .get((object_type as usize).wrapping_sub(1))
        .copied()
        .or((object_type == 6).then_some(Dispatch::CommandBuffer))
}

impl Narrow<'_> {
    /// The program's value for a handle; a wrong one stays wrong.
    fn value(&self, kind: Dispatch, handle: u64) -> u32 {
        self.handles.value(kind, handle).unwrap_or(handle as u32)
    }

    /// The x86-64 offset of what starts at `at32` in the program's layout.
    fn at64(fields: &[Field], at32: u16) -> usize {
        let f = fields
            .iter()
            .find(|f| match f.kind {
                Kind::Same(n) => (f.at32..f.at32 + n).contains(&at32),
                _ => f.at32 == at32,
            })
            .expect("a field");
        usize::from(f.at64 + (at32 - f.at32))
    }

    fn len(&self, len: Len, fields: &[Field], wide: &[u8]) -> usize {
        let at = |o: u16| field_u64(wide, Self::at64(fields, o));
        let n = match len {
            Len::One => Ok(1),
            Len::At(o) => Ok(field_u32(wide, Self::at64(fields, o))),
            Len::Behind(o) => self.m.read_u32(at(o)),
            // vkAllocateCommandBuffers' commandBufferCount.
            Len::Within { pointer, .. } => {
                self.m.read_u32(at(pointer) + offset_of!(CommandBufferAllocateInfo, command_buffer_count) as u64)
            }
        };
        n.unwrap_or(0) as usize
    }

    fn fields(&mut self, fields: &'static [Field], wide: &[u8], base: usize, narrow: &mut [u8], base32: usize) {
        for f in fields {
            let (from, to) = (base + usize::from(f.at64), base32 + usize::from(f.at32));
            let word = || field_u64(wide, from);
            let v = match f.kind {
                Kind::Same(n) => {
                    narrow[to..to + usize::from(n)].copy_from_slice(&wide[from..from + usize::from(n)]);
                    continue;
                }
                Kind::HostAddress | Kind::Deferred => {
                    set_field_u64(narrow, to, word());
                    continue;
                }
                Kind::Object { type_at } => {
                    let ty = field_u32(narrow, base32 + usize::from(type_at));
                    let h = dispatchable(ty).map_or(word(), |k| self.value(k, word()).into());
                    set_field_u64(narrow, to, h);
                    continue;
                }
                Kind::Dispatchables { kind, max, .. } => {
                    for i in 0..usize::from(max) {
                        let h = field_u64(wide, from + i * size_of::<u64>());
                        set_field_u32(narrow, to + i * size_of::<u32>(), self.value(kind, h));
                    }
                    continue;
                }
                Kind::Union { index, selector64, .. } => {
                    if let Some(v) = variant(index, field_u32(wide, base + usize::from(selector64))) {
                        self.fields(v, wide, from, narrow, to);
                    }
                    continue;
                }
                Kind::Size | Kind::Handle | Kind::Address | Kind::Name | Kind::Refused => word() as u32,
                Kind::Dispatchable(kind) => self.value(kind, word()),
                Kind::Next | Kind::Chain => self.chain(word()),
                Kind::Pointer { to, len, .. } => {
                    let n = self.len(len, fields, &wide[base..]);
                    self.array(word(), to, n)
                }
            };
            set_field_u32(narrow, to, v);
        }
    }

    /// The twin of `n` of these, or the address as it is where they are not.
    fn array(&mut self, at: u64, to: To, n: usize) -> u32 {
        let what = match to {
            To::Struct(l) => What::Struct(&LAYOUTS[usize::from(l)]),
            _ => What::Word(to),
        };
        self.twin(at, what, n).unwrap_or(at as u32)
    }

    fn chain(&mut self, at: u64) -> u32 {
        let layout = self.m.read_u32(at).ok().and_then(by_stype);
        layout.and_then(|l| self.twin(at, What::Struct(l), 1)).unwrap_or(at as u32)
    }

    fn twin(&mut self, at: u64, what: What, n: usize) -> Option<u32> {
        if let Some(&t) = self.done.get(&at) {
            return Some(t as u32);
        }
        let (size32, size64) = what.sizes();
        if n == 0 || n > 1000 {
            return None;
        }
        let mut wide = vec![0u8; n * size64];
        self.m.read(at, &mut wide).ok()?;
        let narrow_at = self.m.zeroed(n * size32);
        self.done.insert(at, narrow_at);
        let mut narrow = vec![0u8; n * size32];
        for i in 0..n {
            match what {
                What::Struct(l) => self.fields(l.fields, &wide, i * size64, &mut narrow, i * size32),
                What::Word(to) => {
                    let w = field_u64(&wide, i * size64);
                    let v = match to {
                        To::Dispatchable(kind) => self.value(kind, w),
                        To::Structs(l) => self.array(w, To::Struct(l), 1),
                        _ => w as u32,
                    };
                    set_field_u32(&mut narrow, i * size32, v);
                }
            }
        }
        self.m.write(narrow_at, &narrow).unwrap();
        self.twins.push(Twin { wide: at, narrow: narrow_at, n, what, sent: narrow });
        Some(narrow_at as u32)
    }

    fn handle(&self, kind: Dispatch, value: u32) -> u64 {
        if value == 0 { 0 } else { crate::x86::Handles::to_driver(self.handles, kind, value).expect("a live handle") }
    }

    /// What the call wrote to the twins, to the test's own.
    fn widen(self) {
        for t in &self.twins {
            let (size32, size64) = t.what.sizes();
            let mut now = vec![0u8; t.sent.len()];
            self.m.read(t.narrow, &mut now).unwrap();
            if now == t.sent {
                continue;
            }
            let mut wide = vec![0u8; t.n * size64];
            self.m.read(t.wide, &mut wide).unwrap();
            for i in 0..t.n {
                match t.what {
                    What::Struct(l) => self.back(l.fields, &t.sent, &now, i * size32, &mut wide, i * size64),
                    What::Word(to) => {
                        let v = field_u32(&now, i * size32);
                        if v != field_u32(&t.sent, i * size32) {
                            let v = if let To::Dispatchable(kind) = to { self.handle(kind, v) } else { v.into() };
                            set_field_u64(&mut wide, i * size64, v);
                        }
                    }
                }
            }
            self.m.write(t.wide, &wide).unwrap();
        }
    }

    fn back(&self, fields: &[Field], sent: &[u8], now: &[u8], base32: usize, wide: &mut [u8], base: usize) {
        for f in fields {
            let (from, to) = (base32 + usize::from(f.at32), base + usize::from(f.at64));
            match f.kind {
                Kind::Same(n) => {
                    for i in (0..usize::from(n)).filter(|i| sent[from + i] != now[from + i]) {
                        wide[to + i] = now[from + i];
                    }
                }
                Kind::Dispatchables { kind, max, count32, .. } => {
                    let n = field_u32(now, base32 + usize::from(count32)).min(max.into());
                    for i in 0..n as usize {
                        let h = self.handle(kind, field_u32(now, from + i * size_of::<u32>()));
                        set_field_u64(wide, to + i * size_of::<u64>(), h);
                    }
                }
                Kind::Union { .. } | Kind::Object { .. } | Kind::HostAddress => {
                    assert_eq!(sent[from..from + 4], now[from..from + 4], "no answer the tests ask for has one");
                }
                kind if field_u32(sent, from) != field_u32(now, from) => {
                    assert!(matches!(kind, Kind::Size | Kind::Handle | Kind::Address | Kind::Name), "{kind:?} changed");
                    set_field_u64(wide, to, field_u32(now, from).into());
                }
                _ => {}
            }
        }
    }
}

/// The call as the 32-bit program `handles` belong to makes it.
pub(super) fn call(
    e: &Engine<&'static str>,
    h: &FakeHost,
    handles: &Table,
    index: u16,
    args: &[u64; BLOCK_SLOTS],
) -> Result<u64, CallError> {
    let mut n = Narrow { m: h.mem, handles, twins: Vec::new(), done: HashMap::new() };
    let mut block = *args;
    let command = nt_types::vulkan::command(index).unwrap();
    match PLANS[usize::from(index)] {
        Plan::Passes if command.dispatch == Dispatch::Global => {}
        Plan::Passes => block[0] = n.value(command.dispatch, args[0]).into(),
        Plan::Converts(fields, _) => {
            let wide: Vec<u8> = args.iter().flat_map(|a| a.to_le_bytes()).collect();
            let mut narrow = vec![0u8; wide.len()];
            n.fields(fields, &wide, 0, &mut narrow, 0);
            for (i, slot) in block.iter_mut().enumerate() {
                *slot = field_u64(&narrow, i * size_of::<u64>());
            }
        }
        Plan::Unconverted => panic!("{} has no conversion", command.name),
    }
    let mut next = |m: &dyn Memory, s: &mut dyn Scratch, i: u16, b: &[u64; BLOCK_SLOTS]| e.call(h, m, s, i, b);
    // Neither side reaches the other's part, as in a process.
    let (program, mut scratch) = (Low(h.mem), High(h.mem));
    let r = crate::x86::call(&mut next, &program, &mut scratch, handles, index, &block);
    n.widen();
    match r {
        Ok(v) => Ok(v),
        Err(crate::x86::Error::Call(e)) => Err(e),
        Err(e) => panic!("{}: {e:?}", command.name),
    }
}

/// Every test above, again as a 32-bit program.
#[test]
fn the_engines_tests_pass_for_a_32_bit_program() {
    let tests: &[(&str, fn())] = &[
        ("a_d3d12_fence_is_a_shared_timeline_semaphore", super::a_d3d12_fence_is_a_shared_timeline_semaphore),
        (
            "a_fifo_present_the_driver_would_hang_in_is_dropped",
            super::a_fifo_present_the_driver_would_hang_in_is_dropped,
        ),
        (
            "a_handle_the_driver_hands_out_again_keeps_its_new_entry",
            super::a_handle_the_driver_hands_out_again_keeps_its_new_entry,
        ),
        (
            "a_paced_device_has_no_immediate_where_the_host_has_mailbox",
            super::a_paced_device_has_no_immediate_where_the_host_has_mailbox,
        ),
        (
            "a_present_to_a_destroyed_window_signals_its_fences",
            super::a_present_to_a_destroyed_window_signals_its_fences,
        ),
        (
            "a_swapchain_gets_the_mode_that_stands_for_immediate",
            super::a_swapchain_gets_the_mode_that_stands_for_immediate,
        ),
        (
            "a_swapchain_the_window_outran_is_out_of_date_at_its_first_acquire",
            super::a_swapchain_the_window_outran_is_out_of_date_at_its_first_acquire,
        ),
        (
            "a_wait_for_a_present_ends_when_the_window_changes_its_size",
            super::a_wait_for_a_present_ends_when_the_window_changes_its_size,
        ),
        (
            "a_wait_for_a_present_ends_when_the_window_is_not_drawn",
            super::a_wait_for_a_present_ends_when_the_window_is_not_drawn,
        ),
        ("a_win32_surface_always_has_immediate", super::a_win32_surface_always_has_immediate),
        (
            "a_window_goes_back_to_gdi_only_after_its_last_swapchain",
            super::a_window_goes_back_to_gdi_only_after_its_last_swapchain,
        ),
        ("a_window_has_one_swapchain", super::a_window_has_one_swapchain),
        (
            "an_undrawn_window_s_swapchain_has_a_mode_for_fifo_everywhere",
            super::an_undrawn_window_s_swapchain_has_a_mode_for_fifo_everywhere,
        ),
        ("create_instance_refusals", super::create_instance_refusals),
        ("create_instance_rewrites_its_create_info", super::create_instance_rewrites_its_create_info),
        ("debug_utils_must_be_enabled", super::debug_utils_must_be_enabled),
        (
            "debug_utils_names_and_labels_reach_a_host_that_has_them",
            super::debug_utils_names_and_labels_reach_a_host_that_has_them,
        ),
        ("debug_utils_without_the_hosts", super::debug_utils_without_the_hosts),
        (
            "destroying_an_instance_or_device_forgets_what_was_under_it",
            super::destroying_an_instance_or_device_forgets_what_was_under_it,
        ),
        ("devices_queues_and_command_buffers", super::devices_queues_and_command_buffers),
        ("direct_commands", super::direct_commands),
        (
            "external_properties_are_asked_and_answered_in_win32_types",
            super::external_properties_are_asked_and_answered_in_win32_types,
        ),
        ("guest_counts_are_read_before_they_size_anything", super::guest_counts_are_read_before_they_size_anything),
        ("instance_extensions_are_filtered", super::instance_extensions_are_filtered),
        ("kmt_handles_live_while_their_memory_does", super::kmt_handles_live_while_their_memory_does),
        ("long_device_chains_reach_the_driver", super::long_device_chains_reach_the_driver),
        (
            "memory_is_exported_as_an_nt_handle_and_imported_from_it",
            super::memory_is_exported_as_an_nt_handle_and_imported_from_it,
        ),
        ("no_lock_is_held_across_a_failed_device_creation", super::no_lock_is_held_across_a_failed_device_creation),
        ("no_lock_is_held_across_a_window_release", super::no_lock_is_held_across_a_window_release),
        (
            "only_presents_the_driver_may_wait_in_are_asked_about",
            super::only_presents_the_driver_may_wait_in_are_asked_about,
        ),
        ("proc_addrs", super::proc_addrs),
        (
            "surface_queries_about_immediate_are_about_its_stand_in",
            super::surface_queries_about_immediate_are_about_its_stand_in,
        ),
        ("the_adapter_luid_is_filled_in", super::the_adapter_luid_is_filled_in),
        ("the_display_card_comes_first", super::the_display_card_comes_first),
        ("the_display_cards_group_comes_first", super::the_display_cards_group_comes_first),
        ("the_win32_extensions_are_the_hosts_fd_ones", super::the_win32_extensions_are_the_hosts_fd_ones),
        ("versions_are_clamped", super::versions_are_clamped),
        ("win32_surface_needs_the_extension", super::win32_surface_needs_the_extension),
        ("win32_surfaces", super::win32_surfaces),
        ("without_a_loader", super::without_a_loader),
    ];
    let marker = concat!("#[", "test]\n");
    assert_eq!(tests.len(), include_str!("../tests.rs").matches(marker).count(), "every test is here");
    for (name, test) in tests {
        println!("{name}");
        PROGRAM.with(|p| *p.borrow_mut() = Some(Rc::new(Table::default())));
        test();
        PROGRAM.with(|p| *p.borrow_mut() = None);
    }
}
