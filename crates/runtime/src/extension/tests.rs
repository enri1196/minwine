//! The host-extension table and call (D837), over `VecMemory`.

use std::sync::Mutex;

use guest_mem::VecMemory;

use super::*;

/// An extension that sums its block's bytes plus the operation, reads a
/// `u64` at the address its first eight bytes name for operation 2, and
/// refuses operation 9.
#[derive(Default)]
struct Sum(Mutex<Vec<u64>>);

impl Extension for Sum {
    fn call(&self, c: &Call<'_>) -> Result<u64, NtStatus> {
        self.0.lock().unwrap().push(c.operation);
        match c.operation {
            9 => Err(NtStatus::INVALID_PARAMETER_2),
            2 => {
                let at = u64::from_le_bytes(c.block.get(..8).ok_or(NtStatus::INVALID_PARAMETER)?.try_into().unwrap());
                c.mem.read_u64(at).map_err(|_| NtStatus::ACCESS_VIOLATION)
            }
            op => Ok(c.block.iter().map(|&b| u64::from(b)).sum::<u64>() + op),
        }
    }
}

const RESULT: u64 = 0x1000;
const DATA: u64 = 0x2000;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(RESULT, 0x100);
    m.map(DATA, 0x100);
    m
}

fn table() -> (Table, Arc<Sum>) {
    let sum = Arc::new(Sum::default());
    let mut t = Table::default();
    t.insert(7, sum.clone());
    (t, sum)
}

#[test]
fn a_registered_extension_gets_the_call_and_its_result_is_written() {
    let (t, sum) = table();
    let m = mem();
    let s = call(Some(&t), &|_| {}, &m, (7, 3, &[1, 2, 3]), GuestPtr::new(RESULT));
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(m.read_u64(RESULT).unwrap(), 9);
    assert_eq!(*sum.0.lock().unwrap(), [3]);
    // It reads guest memory through the call.
    m.write_u64(DATA, 0x1234).unwrap();
    let s = call(Some(&t), &|_| {}, &m, (7, 2, &DATA.to_le_bytes()), GuestPtr::new(RESULT));
    assert_eq!((s, m.read_u64(RESULT).unwrap()), (NtStatus::SUCCESS, 0x1234));
}

#[test]
fn an_unregistered_id_is_not_implemented() {
    let (t, sum) = table();
    let m = mem();
    m.write_u64(RESULT, 0xAA).unwrap();
    for (table, id) in [(Some(&t), 8), (None, 7), (Some(&Table::default()), 7)] {
        assert_eq!(call(table, &|_| {}, &m, (id, 0, &[]), GuestPtr::new(RESULT)), NtStatus::NOT_IMPLEMENTED);
    }
    assert_eq!(m.read_u64(RESULT).unwrap(), 0xAA, "the slot stays unwritten");
    assert!(sum.0.lock().unwrap().is_empty());
}

#[test]
fn failures_leave_the_slot_unwritten_and_never_crash() {
    let (t, _) = table();
    let m = mem();
    m.write_u64(RESULT, 0xAA).unwrap();
    // The extension's own status.
    assert_eq!(call(Some(&t), &|_| {}, &m, (7, 9, &[]), GuestPtr::new(RESULT)), NtStatus::INVALID_PARAMETER_2);
    // A bad pointer inside the block is the extension's to refuse.
    let s = call(Some(&t), &|_| {}, &m, (7, 2, &0xdead_0000u64.to_le_bytes()), GuestPtr::new(RESULT));
    assert_eq!(s, NtStatus::ACCESS_VIOLATION);
    assert_eq!(m.read_u64(RESULT).unwrap(), 0xAA);
    // An unwritable result slot.
    assert_eq!(call(Some(&t), &|_| {}, &m, (7, 0, &[]), GuestPtr::new(0xdead_0000)), NtStatus::ACCESS_VIOLATION);
}

#[test]
fn a_table_is_built_from_ids_by_the_provider() {
    let provider = |id: u32| (id == 7).then(|| Arc::new(Sum::default()) as Arc<dyn Extension>);
    let lines = Mutex::new(Vec::new());
    let t = Table::from_ids(&[7, 5], &provider, &|l| lines.lock().unwrap().push(l.to_string()));
    assert_eq!(t.ids(), [7]);
    assert!(t.get(5).is_none() && t.get(7).is_some());
    assert_eq!(*lines.lock().unwrap(), ["host extension 5 is not provided by this embedder; its calls fail (D837)"]);
    assert_eq!(format!("{t:?}"), "Table { ids: [7] }");
    // A second insert under one id replaces the first.
    let mut t = t;
    t.insert(7, Arc::new(Sum::default()));
    assert_eq!(t.ids(), [7]);
}
