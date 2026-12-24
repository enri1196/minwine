//! The Concurrency runtime helpers that `<ppltasks.h>` and `<future>`
//! import from msvcp140 (D911): the thread-pool chores behind
//! `std::async` and `concurrency::task`, `task_continuation_context`,
//! `_ContextCallback`, `_TaskEventLogger`, `_ExceptionHolder` and the
//! unobserved-exception report.
//!
//! Behaviour was read from the STL's `ppltasks.cpp`, `pplerror.cpp` and
//! `taskscheduler.cpp` (not observed on Windows). Desktop msvcp140 is not
//! the Windows Runtime build (`_CRT_APP`): there, `_ContextCallback`
//! captures no COM context and calls in place, the task event logger
//! writes no trace, and `ReportUnhandledError` reports nothing; those
//! bodies are empty in the STL too. A chore is a thread-pool work object
//! (`CreateThreadpoolWork`); while it is queued it holds a reference to
//! the module of its callback, which the pool drops when the callback
//! returns (`FreeLibraryWhenCallbackReturns`), as the STL's DLL build does.

use guest_common::field;
use guest_common::ptr::{GuestFn, GuestPtr, addr_of};
use nt_types::{Ptr, narrow, wide};

use crate::layout::{ContextCallback, Slot, StdFunction, ThreadpoolChore, vfn};
use crate::{imports, ptr};

/// `GET_MODULE_HANDLE_EX_FLAG_*`.
const GMH_UNCHANGED_REFCOUNT: u32 = 2;
const GMH_FROM_ADDRESS: u32 = 4;
/// `FAST_FAIL_INVALID_ARG`.
const FAST_FAIL_INVALID_ARG: u32 = 5;
/// `std::_Func_base`'s slots: `_Do_call` and `_Delete_this`.
const DO_CALL: usize = 2;
const DELETE_THIS: usize = 4;

fn chore(c: u64) -> GuestPtr<ThreadpoolChore> {
    GuestPtr::new(c)
}

/// The module whose code is at `addr`, with a new reference if `add_ref`;
/// 0 if none.
fn module_of(addr: u64, add_ref: bool) -> u64 {
    let mut h: Ptr = 0;
    let flags = GMH_FROM_ADDRESS | if add_ref { 0 } else { GMH_UNCHANGED_REFCOUNT };
    if imports::GetModuleHandleExW(flags, addr, addr_of(&mut h)) == 0 {
        return 0;
    }
    wide(h)
}

/// The thread-pool callback of every chore: the reference
/// `_Schedule_chore` took on the callback's module is dropped when this
/// returns, then the chore's callback runs on its data. The chore is not
/// touched after the call, which may free it.
extern "system" fn chore_callback(instance: Ptr, context: Ptr, _work: Ptr) {
    let c = chore(wide(context));
    let callback = field!(c, ThreadpoolChore.callback).get();
    let data = field!(c, ThreadpoolChore.data).get();
    let module = module_of(callback, false);
    if module != 0 {
        imports::FreeLibraryWhenCallbackReturns(wide(instance), module);
    }
    GuestFn::<extern "C" fn(Ptr)>::new(callback).call((narrow(data),));
}

/// `int Concurrency::details::_Schedule_chore(_Threadpool_chore *)`: a work
/// object for the chore (its callback and data already set, its work
/// null), a reference on the callback's module, and the work submitted; 0,
/// or the last error when no work object could be made.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Schedule_chore@details@Concurrency@@YAHPEAU_Threadpool_chore@12@@Z")
)]
pub extern "C" fn schedule_chore(c: u64) -> i32 {
    let ch = chore(c);
    let work = wide(imports::CreateThreadpoolWork(chore_callback as *const () as u64, c, 0));
    if work == 0 {
        return imports::RtlGetLastWin32Error() as i32;
    }
    field!(ch, ThreadpoolChore.work).put(work);
    module_of(field!(ch, ThreadpoolChore.callback).get(), true);
    imports::SubmitThreadpoolWork(work);
    0
}

/// `void Concurrency::details::_Release_chore(_Threadpool_chore *)`: close
/// the chore's work object, if it has one, and forget it.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Release_chore@details@Concurrency@@YAXPEAU_Threadpool_chore@12@@Z")
)]
pub extern "C" fn release_chore(c: u64) {
    let work = field!(chore(c), ThreadpoolChore.work);
    if work.get() != 0 {
        imports::CloseThreadpoolWork(work.get());
        work.put(0);
    }
}

/// `[[noreturn]] void Concurrency::details::_ReportUnobservedException()`:
/// a task's exception nobody observed ends the process with
/// `__fastfail(FAST_FAIL_INVALID_ARG)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_ReportUnobservedException@details@Concurrency@@YAXXZ"))]
pub extern "C" fn report_unobserved_exception() -> ! {
    crate::ptr::fast_fail(FAST_FAIL_INVALID_ARG)
}

/// `long Concurrency::details::platform::GetCurrentThreadId()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?GetCurrentThreadId@platform@details@Concurrency@@YAJXZ"))]
pub extern "C" fn get_current_thread_id() -> i32 {
    crate::thread::_Thrd_id() as i32
}

/// `Concurrency::task_continuation_context::task_continuation_context()`:
/// `_ContextCallback(false)` (no context captured, not deferred), then
/// `_M_RunInline` false.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0task_continuation_context@Concurrency@@AEAA@XZ"))]
pub extern "C" fn task_continuation_context_ctor(this: u64) -> u64 {
    let t = GuestPtr::<ContextCallback>::new(this);
    field!(t, ContextCallback.context).put(0);
    field!(t, ContextCallback.run_inline).write(0);
    this
}

/// `void _ContextCallback::_CallInContext(std::function<void()> func, bool
/// ignore_disconnect) const`: with no captured context, call `func` in
/// place. `func` arrives by reference to the caller's temporary, which the
/// callee destroys (Microsoft's x64 convention for a class by value). An
/// empty `func` throws `bad_function_call`, as its `operator()` does.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_CallInContext@_ContextCallback@details@Concurrency@@QEBAXV?$function@$$A6AXXZ@std@@_N@Z")
)]
pub extern "C" fn call_in_context(_this: u64, func: u64, _ignore_disconnect: u64) {
    let f = GuestPtr::<StdFunction>::new(func);
    let imp = field!(f, StdFunction.impl_).get();
    if imp == 0 {
        crate::except::x_bad_function_call();
    }
    ptr::member(vfn(imp, DO_CALL), imp);
    // `_Tidy()`: `_Delete_this(!_Local())`, then empty.
    let local = imp == func;
    ptr::member_flag(vfn(imp, DELETE_THIS), imp, u8::from(!local));
    field!(f, StdFunction.impl_).put(0);
}

/// `void _ContextCallback::_Capture()`: desktop msvcp140 captures no
/// apartment context, so the object stays as it is.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Capture@_ContextCallback@details@Concurrency@@AEAAXXZ"))]
pub extern "C" fn capture(_this: u64) {}

/// `void _ContextCallback::_Reset()`: no context was captured, so there is
/// no reference to release.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Reset@_ContextCallback@details@Concurrency@@AEAAXXZ"))]
pub extern "C" fn reset(_this: u64) {}

/// `void _ExceptionHolder::ReportUnhandledError()`: desktop msvcp140 has no
/// Windows Runtime error to report; the holder's destructor then calls
/// `_ReportUnobservedException`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?ReportUnhandledError@_ExceptionHolder@details@Concurrency@@AEAAXXZ")
)]
pub extern "C" fn report_unhandled_error(_this: u64) {}

// `_TaskEventLogger`: desktop msvcp140 writes no task trace, so each
// event is accepted and nothing is recorded.

/// `void _TaskEventLogger::_LogScheduleTask(bool isContinuation)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_LogScheduleTask@_TaskEventLogger@details@Concurrency@@QEAAX_N@Z")
)]
pub extern "C" fn log_schedule_task(_this: u64, _continuation: u64) {}

/// `void _TaskEventLogger::_LogCancelTask()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_LogCancelTask@_TaskEventLogger@details@Concurrency@@QEAAXXZ")
)]
pub extern "C" fn log_cancel_task(_this: u64) {}

/// `void _TaskEventLogger::_LogTaskCompleted()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_LogTaskCompleted@_TaskEventLogger@details@Concurrency@@QEAAXXZ")
)]
pub extern "C" fn log_task_completed(_this: u64) {}

/// `void _TaskEventLogger::_LogTaskExecutionCompleted()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_LogTaskExecutionCompleted@_TaskEventLogger@details@Concurrency@@QEAAXXZ")
)]
pub extern "C" fn log_task_execution_completed(_this: u64) {}

/// `void _TaskEventLogger::_LogWorkItemStarted()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_LogWorkItemStarted@_TaskEventLogger@details@Concurrency@@QEAAXXZ")
)]
pub extern "C" fn log_work_item_started(_this: u64) {}

/// `void _TaskEventLogger::_LogWorkItemCompleted()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_LogWorkItemCompleted@_TaskEventLogger@details@Concurrency@@QEAAXXZ")
)]
pub extern "C" fn log_work_item_completed(_this: u64) {}
