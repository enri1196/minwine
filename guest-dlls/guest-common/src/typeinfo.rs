//! `__std_type_info_name`: one core for vcruntime140's export and
//! ucrtbase's (D897), each DLL passing its allocator and its
//! `InterlockedPushEntrySList`.

use crt::cxxeh::undname;

use crate::ptr::{GuestPtr, compare_exchange_ptr, strlen};

/// The bytes before the text in a list node: its `SLIST_ENTRY` (D897, r3
/// `typeinfo-*-node-offset=16`), one pointer on x86 (D1150).
const NODE_HEAD: u64 = nt_types::pick(16, 4) as u64;

/// `const char *__std_type_info_name(__std_type_info_data *data,
/// __type_info_node *root)` (D897): `data->_UndecoratedName` when it is
/// set (r3 `typeinfo-*-preset-field returned=field depth-change=0`); else
/// the undecorated name ([`undname::type_info_name`]) in a node `alloc`
/// gives, the text after its [`NODE_HEAD`], stored in `_UndecoratedName` and the node
/// pushed on `root` (r3 `filled=yes field=same depth-change=1`). A thread
/// that loses the race for the field frees its node and returns the
/// winner's (inferred). NULL when the node cannot be allocated (inferred).
pub fn name(
    data: u64,
    root: u64,
    alloc: impl FnOnce(u64) -> u64,
    free: impl FnOnce(u64),
    push: impl FnOnce(u64, u64),
) -> u64 {
    let have = crate::ptr::read_ptr(data);
    if have != 0 {
        return have;
    }
    let decorated = data + crate::ptr::PTR_BYTES;
    let len = strlen(decorated);
    let room = undname::type_info_name_room(len);
    let node = alloc(NODE_HEAD + room as u64 + 1);
    if node == 0 {
        return 0;
    }
    let text = node + NODE_HEAD;
    let src = GuestPtr::<u8>::new(decorated);
    let mut name = [0u8; 512];
    let n = if len <= name.len() {
        let mut dec = [0u8; 512];
        for (i, b) in dec[..len].iter_mut().enumerate() {
            *b = src.add(i).read();
        }
        undname::type_info_name(&dec[..len], &mut name)
    } else {
        None
    };
    let dst = GuestPtr::<u8>::new(text);
    match n {
        Some(n) => {
            for (i, &b) in name[..n].iter().enumerate() {
                dst.add(i).write(b);
            }
            dst.add(n).write(0);
        }
        None => {
            // Longer than this core reads: the decorated name without its
            // dot, as for a name the undecorator cannot read.
            let skip = usize::from(src.read() == b'.');
            for i in skip..len {
                dst.add(i - skip).write(src.add(i).read());
            }
            dst.add(len - skip).write(0);
        }
    }
    let prev = compare_exchange_ptr(data, 0, text);
    if prev != 0 {
        free(node);
        return prev;
    }
    push(root, node);
    text
}
