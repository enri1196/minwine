//! Job objects (D798): `NtCreateJobObject`, `NtOpenJobObject`,
//! `NtAssignProcessToJobObject` and the limit classes of
//! `NtSetInformationJobObject` and `NtQueryInformationJobObject`.
//!
//! What minwine does with a job is what its games use one for: tie helper
//! processes to their creator so that they end with it. A job records the
//! limits it is given and its members; of the limits only
//! `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` acts: when the job's last handle
//! closes, or the process holding it ends, its member children are
//! terminated (Learn's `JOBOBJECT_BASIC_LIMIT_INFORMATION`). The other
//! limits are kept and read back but not enforced (`limit job-limits`).
//!
//! - A job [`Job`] is what handles hold; its [`JobCore`] (limits and
//!   members) is shared with the process's own membership.
//! - Members are this process's children, and the process itself; a
//!   family member or host process is `STATUS_NOT_SUPPORTED` (`limit
//!   job-members`). A child created later joins the job its creator is in,
//!   unless the job allows silent breakaway (Learn).
//! - A process may be assigned to more than one job (Windows 8's nested
//!   jobs), without their hierarchy's checks (`limit job-nesting`).
//! - Names are this process's own, like completion ports (D267): a job is
//!   not visible to other processes by name, nor inherited (`limit
//!   job-names`).
//! - A job is not waitable here (`limit job-wait`): Windows signals one
//!   when a time limit ends, which minwine does not enforce.

use std::sync::{Arc, Mutex, MutexGuard};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes, Output};
use nt_types::abi::{JobObjectBasicLimitInformation as Basic, JobObjectExtendedLimitInformation as Extended, Plain};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::sync::{OBJ_OPENIF, job, process as pr};
use nt_types::{Handle, NtStatus};

use crate::family::{Family, MemberRef, Started};
use crate::process::{ChildProcess, Proc};
use crate::waits::{Named, Use, new_entry, object_name};
use crate::{NtLayer, Object};

/// A job's state: its limits (the basic structure is the extended one's
/// first part) and its member children.
#[derive(Debug)]
struct State {
    limits: Extended,
    members: Vec<Member>,
}

/// A member child, and the processes it had already created when it was
/// assigned: those are not in the job.
#[derive(Debug)]
struct Member {
    child: Arc<ChildProcess>,
    outside: Vec<MemberRef>,
}

/// What a job is, shared by its handles and its members.
#[derive(Debug)]
pub struct JobCore {
    state: Mutex<State>,
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl JobCore {
    fn new() -> JobCore {
        JobCore { state: Mutex::new(State { limits: Extended::default(), members: Vec::new() }) }
    }

    fn flags(&self) -> u32 {
        lock(&self.state).limits.basic.limit_flags
    }

    /// Add a child (once), with the children it already has.
    pub(crate) fn add(&self, c: &Arc<ChildProcess>, outside: &[MemberRef]) {
        let mut st = lock(&self.state);
        st.members.retain(|m| m.child.running());
        if !st.members.iter().any(|m| Arc::ptr_eq(&m.child, c)) {
            st.members.push(Member { child: c.clone(), outside: outside.to_vec() });
        }
    }

    /// Is `c` a member?
    fn has(&self, c: &Arc<ChildProcess>) -> bool {
        lock(&self.state).members.iter().any(|m| Arc::ptr_eq(&m.child, c))
    }

    /// Terminate the member children (exit code 0, inferred). The process
    /// itself is not ended from here (`limit job-members`).
    fn kill_members(&self) {
        let members = std::mem::take(&mut lock(&self.state).members);
        for m in members {
            let _ = m.child.terminate(0);
        }
    }

    /// `NtTerminateJobObject` (D1113): end the member children with `code`,
    /// and the processes they created in turn, which are in the job as
    /// their creators are (documented), unless the job lets processes break
    /// away: who did is not known here. A process whose creator in the job
    /// has already ended is not found (`limit job-orphans`).
    fn terminate(&self, family: Option<&Family>, code: u32) {
        let members = {
            let mut st = lock(&self.state);
            st.members.retain(|m| m.child.running());
            st.members.iter().map(|m| (m.child.clone(), m.outside.clone())).collect::<Vec<_>>()
        };
        let follow = self.flags() & (job::LIMIT_BREAKAWAY_OK | job::LIMIT_SILENT_BREAKAWAY_OK) == 0;
        let mut parents = Vec::new();
        let mut done: Vec<MemberRef> = Vec::new();
        for (c, outside) in &members {
            // Taken before the kill, which frees its slot.
            if follow
                && let Some(member) = family.and_then(|f| f.live_member_of_pid(c.pid))
                && let Some(ticks) = sys::process::live_start_ticks(member.host_pid)
            {
                parents.push(Started { member, ticks });
                done.push(member);
            }
            done.extend(outside);
            let _ = c.terminate(code);
        }
        let Some(f) = family else { return };
        while !parents.is_empty() {
            parents = f.children_of(&parents);
            parents.retain(|s| !done.iter().any(|d| (d.index, d.generation) == (s.member.index, s.member.generation)));
            for s in &parents {
                f.kill_member(&s.member, code);
                done.push(s.member);
            }
        }
    }
}

/// A job, as handles see it. When the last handle goes, a kill-on-close
/// job ends its member children.
#[derive(Debug)]
pub struct Job {
    pub core: Arc<JobCore>,
    /// The full NT name, for a named job.
    pub name: Option<String>,
}

impl Drop for Job {
    fn drop(&mut self) {
        if self.core.flags() & job::LIMIT_KILL_ON_JOB_CLOSE != 0 {
            self.core.kill_members();
        }
    }
}

/// `NtCreateJobObject`: a new job with no limits, or with `OBJ_OPENIF` the
/// job of that name (`STATUS_OBJECT_NAME_EXISTS`).
pub(crate) fn create(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
) -> Result<NtReply, NtStatus> {
    let attributes = object.map_or(0, |o| o.attributes);
    let name = match object {
        Some(o) => object_name(b, o, Use::Create)?,
        None => None,
    };
    let granted = job::MAPPING.map(access);
    if let Some(n) = &name
        && let Some(existing) = b.names.find(n, attributes & OBJ_CASE_INSENSITIVE != 0)
    {
        if attributes & OBJ_OPENIF == 0 {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        let Named::Job(j) = existing else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let handle = b.handles.insert_entry(new_entry(Object::Job(j), granted, attributes))?;
        return Ok(NtReply::Handle { status: NtStatus::OBJECT_NAME_EXISTS, handle, handle_out, extra: Vec::new() });
    }
    let j = Arc::new(Job { core: Arc::new(JobCore::new()), name: name.clone() });
    let handle = b.handles.insert_entry(new_entry(Object::Job(j.clone()), granted, attributes))?;
    if let Some(n) = &name
        && let Err(s) = b.names.insert(n, Named::Job(j))
    {
        let _ = b.handles.remove(handle);
        return Err(s);
    }
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// `NtOpenJobObject`: the job of that name.
pub(crate) fn open(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    let name = object_name(b, object, Use::Open)?.ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
    let found =
        b.names.find(&name, object.attributes & OBJ_CASE_INSENSITIVE != 0).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let Named::Job(j) = found else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let handle = b.handles.insert_entry(new_entry(Object::Job(j), job::MAPPING.map(access), object.attributes))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The job behind `h`, with `needed` access.
fn job_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Arc<Job>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::Job(j) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(j.clone())
}

/// `NtAssignProcessToJobObject`: the job needs `JOB_OBJECT_ASSIGN_PROCESS`,
/// the process `PROCESS_SET_QUOTA` and `PROCESS_TERMINATE` (Learn's
/// `AssignProcessToJobObject`). A process already in the job stays in it
/// (inferred); one that has ended is `STATUS_PROCESS_IS_TERMINATING`
/// (inferred).
pub(crate) fn assign(b: &mut NtLayer, job_h: Handle, process: Handle) -> Result<NtReply, NtStatus> {
    let j = job_of(b, job_h, job::ASSIGN_PROCESS)?;
    match crate::process::process_of(b, process, pr::SET_QUOTA | pr::TERMINATE)? {
        Proc::Current => b.own_job = Some(j.core.clone()),
        Proc::Child(c) => {
            if c.member.is_some() {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            if !c.running() {
                return Err(NtStatus::PROCESS_IS_TERMINATING);
            }
            let has: Vec<MemberRef> = b
                .engine
                .family()
                .and_then(|f| {
                    let member = f.live_member_of_pid(c.pid)?;
                    let ticks = sys::process::live_start_ticks(member.host_pid)?;
                    Some(f.children_of(&[Started { member, ticks }]).iter().map(|s| s.member).collect())
                })
                .unwrap_or_default();
            j.core.add(&c, &has);
        }
    }
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// The job of a job list attribute (D1110): it needs
/// `JOB_OBJECT_ASSIGN_PROCESS`, as an assignment does.
pub(crate) fn assignable(b: &NtLayer, job_h: Handle) -> Result<Arc<Job>, NtStatus> {
    job_of(b, job_h, job::ASSIGN_PROCESS)
}

/// `NtTerminateJobObject` (D1113): the job needs `JOB_OBJECT_TERMINATE`.
/// Its processes end with `code`; this process last, when it is in the job
/// (`true`: the caller ends it).
pub(crate) fn terminate(b: &NtLayer, job_h: Handle, code: u32) -> Result<bool, NtStatus> {
    let j = job_of(b, job_h, job::TERMINATE)?;
    j.core.terminate(b.engine.family().map(|f| &**f), code);
    Ok(b.own_job.as_ref().is_some_and(|own| Arc::ptr_eq(own, &j.core)))
}

/// `NtIsProcessInJob` (D907): `STATUS_PROCESS_IN_JOB` or
/// `STATUS_PROCESS_NOT_IN_JOB`, both success statuses. The process handle
/// needs `PROCESS_QUERY_LIMITED_INFORMATION` and a job handle
/// `JOB_OBJECT_QUERY` (Learn's `IsProcessInJob`); a NULL job asks for any
/// job. The jobs looked at are this process's own and those its handles
/// name (`limit job-nesting`: a job no handle of this process names is not
/// seen). A family member's jobs are not known: `STATUS_NOT_SUPPORTED`
/// (`limit job-members`).
pub(crate) fn is_in_job(b: &NtLayer, process: Handle, job_h: Handle) -> Result<NtReply, NtStatus> {
    let p = crate::process::process_of(b, process, pr::QUERY_LIMITED_INFORMATION)?;
    let wanted = if job_h == Handle::NULL { None } else { Some(job_of(b, job_h, job::QUERY)?.core.clone()) };
    let in_job = match p {
        Proc::Current => match (&b.own_job, &wanted) {
            (Some(own), Some(w)) => Arc::ptr_eq(own, w),
            (own, None) => own.is_some(),
            (None, Some(_)) => false,
        },
        Proc::Child(c) => {
            if c.member.is_some() {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            match &wanted {
                Some(w) => w.has(&c),
                None => {
                    b.own_job.as_ref().is_some_and(|o| o.has(&c))
                        || b.handles.values().into_iter().any(|h| {
                            b.handles.get(h).is_ok_and(|e| matches!(&e.object, Object::Job(j) if j.core.has(&c)))
                        })
                }
            }
        }
    };
    Ok(NtReply::Status(if in_job { NtStatus::PROCESS_IN_JOB } else { NtStatus::PROCESS_NOT_IN_JOB }))
}

/// A child this process just created joins the job the process is in,
/// unless that job allows silent breakaway (Learn's
/// `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`). `CREATE_BREAKAWAY_FROM_JOB` is
/// not read (`limit job-breakaway`).
pub(crate) fn join_own(b: &NtLayer, c: &Arc<ChildProcess>) {
    if let Some(core) = &b.own_job
        && core.flags() & job::LIMIT_SILENT_BREAKAWAY_OK == 0
    {
        core.add(c, &[]);
    }
}

/// `c` joins the jobs process `parent` is in, as far as this process knows
/// them (D1110): its own job and those its handles name.
pub(crate) fn join_jobs_of(b: &NtLayer, parent: &Arc<ChildProcess>, c: &Arc<ChildProcess>) {
    let mut cores: Vec<Arc<JobCore>> = b.own_job.iter().cloned().collect();
    for h in b.handles.values() {
        if let Ok(e) = b.handles.get(h)
            && let Object::Job(j) = &e.object
            && !cores.iter().any(|k| Arc::ptr_eq(k, &j.core))
        {
            cores.push(j.core.clone());
        }
    }
    for core in cores {
        if core.has(parent) && core.flags() & job::LIMIT_SILENT_BREAKAWAY_OK == 0 {
            core.add(c, &[]);
        }
    }
}

/// The process is ending: every handle it holds closes, so the
/// kill-on-close jobs it holds end their member children (Learn: the job
/// closes with the last handle, and a process's handles close when it
/// ends; minwine's jobs have no handles in other processes).
pub(crate) fn process_exit(b: &NtLayer) {
    for h in b.handles.values() {
        if let Ok(e) = b.handles.get(h)
            && let Object::Job(j) = &e.object
            && j.core.flags() & job::LIMIT_KILL_ON_JOB_CLOSE != 0
        {
            j.core.kill_members();
        }
    }
}

/// Check and store a limit structure of `class`: the right length
/// (`STATUS_INFO_LENGTH_MISMATCH` otherwise, inferred), flags of that
/// structure only (Learn: the extended flags need the extended structure;
/// the status is inferred), a scheduling class from 0 to 9 when its flag is
/// set (Learn). The extended structure's `IoInfo` (reserved) and peak
/// usages are not taken; a basic set leaves the memory limits zero.
fn store(limits: &mut Extended, class: u32, data: &[u8]) -> Result<(), NtStatus> {
    let (new, valid) = match class {
        job::BASIC_LIMIT_INFORMATION if data.len() == Basic::SIZE => (
            Extended { basic: Basic::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?, ..Extended::default() },
            job::BASIC_LIMIT_VALID,
        ),
        job::EXTENDED_LIMIT_INFORMATION if data.len() == Extended::SIZE => {
            let e = Extended::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
            let kept = Extended {
                basic: e.basic,
                process_memory_limit: e.process_memory_limit,
                job_memory_limit: e.job_memory_limit,
                ..Extended::default()
            };
            (kept, job::EXTENDED_LIMIT_VALID)
        }
        _ => return Err(NtStatus::INFO_LENGTH_MISMATCH),
    };
    let flags = new.basic.limit_flags;
    if flags & !valid != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if flags & job::LIMIT_SCHEDULING_CLASS != 0 && new.basic.scheduling_class > 9 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    *limits = new;
    Ok(())
}

/// `NtSetInformationJobObject` (`JOB_OBJECT_SET_ATTRIBUTES`): the basic and
/// extended limits; another named class is `STATUS_NOT_IMPLEMENTED`
/// (`limit job-classes`), an unnamed one `STATUS_INVALID_INFO_CLASS`.
pub(crate) fn set_information(b: &mut NtLayer, job_h: Handle, class: u32, data: &[u8]) -> Result<NtReply, NtStatus> {
    let j = job_of(b, job_h, job::SET_ATTRIBUTES)?;
    match class {
        job::BASIC_LIMIT_INFORMATION | job::EXTENDED_LIMIT_INFORMATION => {
            let mut st = lock(&j.core.state);
            store(&mut st.limits, class, data)?;
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        1..=job::MAX_CLASS => Err(NtStatus::NOT_IMPLEMENTED),
        _ => Err(NtStatus::INVALID_INFO_CLASS),
    }
}

/// `NtQueryInformationJobObject` (`JOB_OBJECT_QUERY`): the limits stored
/// (peak usages zero, `limit job-limits`). A NULL handle is the job this
/// process is in, `STATUS_INVALID_HANDLE` when it is in none (D738 item 7's
/// answer, kept).
pub(crate) fn query_information(
    b: &NtLayer,
    job_h: Handle,
    class: u32,
    buffer: GuestPtr<u8>,
    length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let core = if job_h == Handle::NULL {
        b.own_job.clone().ok_or(NtStatus::INVALID_HANDLE)?
    } else {
        job_of(b, job_h, job::QUERY)?.core.clone()
    };
    let size = match class {
        job::BASIC_LIMIT_INFORMATION => job::BASIC_LIMIT_SIZE,
        job::EXTENDED_LIMIT_INFORMATION => job::EXTENDED_LIMIT_SIZE,
        1..=job::MAX_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if length as usize != size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if buffer.addr() == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let limits = lock(&core.state).limits;
    let mut data = guest_mem::to_bytes(&limits);
    data.truncate(size);
    let mut outputs = vec![Output::new(buffer.addr(), data)];
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, size as u32));
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn basic(flags: u32) -> Vec<u8> {
        guest_mem::to_bytes(&Basic { limit_flags: flags, ..Basic::default() })
    }

    fn extended(e: Extended) -> Vec<u8> {
        guest_mem::to_bytes(&e)
    }

    #[test]
    fn limits_are_checked_and_stored() {
        let mut l = Extended::default();
        // Kill-on-close needs the extended structure.
        assert_eq!(store(&mut l, job::BASIC_LIMIT_INFORMATION, &basic(0x2000)), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(store(&mut l, job::BASIC_LIMIT_INFORMATION, &basic(0x20)), Ok(()));
        assert_eq!(l.basic.limit_flags, 0x20);
        let e = Extended {
            basic: Basic { limit_flags: 0x3000, ..Basic::default() },
            process_memory_limit: 1,
            peak_process_memory_used: 7,
            ..Extended::default()
        };
        assert_eq!(store(&mut l, job::EXTENDED_LIMIT_INFORMATION, &extended(e)), Ok(()));
        assert_eq!(l.basic.limit_flags, 0x3000);
        // The peak usage is not taken.
        assert_eq!((l.process_memory_limit, l.peak_process_memory_used), (1, 0));
        // Wrong lengths, unknown flags, a scheduling class above 9.
        assert_eq!(store(&mut l, job::EXTENDED_LIMIT_INFORMATION, &basic(0)), Err(NtStatus::INFO_LENGTH_MISMATCH));
        let unknown = Extended { basic: Basic { limit_flags: 0x10000, ..Basic::default() }, ..Extended::default() };
        assert_eq!(
            store(&mut l, job::EXTENDED_LIMIT_INFORMATION, &extended(unknown)),
            Err(NtStatus::INVALID_PARAMETER)
        );
        let mut sched = Basic { limit_flags: 0x80, scheduling_class: 10, ..Basic::default() };
        assert_eq!(
            store(&mut l, job::BASIC_LIMIT_INFORMATION, &guest_mem::to_bytes(&sched)),
            Err(NtStatus::INVALID_PARAMETER)
        );
        sched.scheduling_class = 9;
        assert_eq!(store(&mut l, job::BASIC_LIMIT_INFORMATION, &guest_mem::to_bytes(&sched)), Ok(()));
        // A basic set clears the extended memory limits.
        assert_eq!(l.process_memory_limit, 0);
    }
}
