//! ntdll's compression functions (D1275), over [`rtl::compress`]. The heap
//! memory that they work in is freed when the program's memory faults (D1430).

use core::ffi::c_void;

use nt_types::NtStatus;
use rtl::compress::{self as lz, Buffer, Format, UNSUPPORTED_COMPRESSION};

use crate::mem::with_heap;
use crate::ptr::GuestPtr;
use crate::secdesc::code;

fn buffer(at: GuestPtr<u8>, len: u32) -> Buffer {
    Buffer { at: at.addr(), len } // raw-address: `rtl`'s compression has numbers
}

/// Store a size, unless the program does not ask for it.
fn answer(out: GuestPtr<u32>, size: u32) {
    if !out.is_null() {
        out.write(size);
    }
}

/// `STATUS_INVALID_USER_BUFFER`.
const INVALID_USER_BUFFER: NtStatus = NtStatus(0xC000_00E8);

/// `NTSTATUS RtlGetCompressionWorkSpaceSize(USHORT CompressionFormatAndEngine, PULONG CompressBufferWorkSpaceSize, PULONG CompressFragmentWorkSpaceSize)`:
/// Windows' sizes (D1400). The functions use memory of their own instead, so
/// a program with its own idea of the size is safe.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCompressionWorkSpaceSize(
    format_and_engine: u16,
    compress: GuestPtr<u32>,
    fragment: GuestPtr<u32>,
) -> NtStatus {
    let (format, maximum) = match lz::format_and_engine(format_and_engine) {
        Ok(f) => f,
        Err(status) => return status,
    };
    let sizes = lz::work_space(format, maximum, size_of::<usize>() == 8);
    answer(compress, sizes.0);
    answer(fragment, sizes.1);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlCompressBuffer(USHORT CompressionFormatAndEngine, PUCHAR UncompressedBuffer, ULONG UncompressedBufferSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, ULONG UncompressedChunkSize, PULONG FinalCompressedSize, PVOID WorkSpace)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompressBuffer(
    format_and_engine: u16,
    src: GuestPtr<u8>,
    src_size: u32,
    dst: GuestPtr<u8>,
    dst_size: u32,
    _chunk_size: u32,
    size_out: GuestPtr<u32>,
    _work_space: GuestPtr<c_void>,
) -> NtStatus {
    let (format, maximum) = match lz::format_and_engine(format_and_engine) {
        Ok(f) => f,
        Err(status) => return status,
    };
    let (status, size) = with_heap(|m| lz::compress(m, format, maximum, buffer(dst, dst_size), buffer(src, src_size)));
    if status.is_success() {
        answer(size_out, size);
    }
    status
}

/// `NTSTATUS RtlDecompressBuffer(USHORT CompressionFormat, PUCHAR UncompressedBuffer, ULONG UncompressedBufferSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, PULONG FinalUncompressedSize)`:
/// not for `COMPRESSION_FORMAT_XPRESS_HUFF`, which needs a work space
/// (`STATUS_INVALID_USER_BUFFER`, run r1).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecompressBuffer(
    format: u16,
    dst: GuestPtr<u8>,
    dst_size: u32,
    src: GuestPtr<u8>,
    src_size: u32,
    size_out: GuestPtr<u32>,
) -> NtStatus {
    if lz::format(format) == Ok(Format::XpressHuff) {
        return INVALID_USER_BUFFER;
    }
    RtlDecompressBufferEx(format, dst, dst_size, src, src_size, size_out, GuestPtr::null())
}

/// `NTSTATUS RtlDecompressBufferEx(USHORT CompressionFormat, PUCHAR UncompressedBuffer, ULONG UncompressedBufferSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, PULONG FinalUncompressedSize, PVOID WorkSpace)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecompressBufferEx(
    format: u16,
    dst: GuestPtr<u8>,
    dst_size: u32,
    src: GuestPtr<u8>,
    src_size: u32,
    size_out: GuestPtr<u32>,
    _work_space: GuestPtr<c_void>,
) -> NtStatus {
    let (dst, src) = (buffer(dst, dst_size), buffer(src, src_size));
    let format = match lz::format(format) {
        Ok(format) => format,
        Err(status) => return status,
    };
    let (status, size) = with_heap(|m| lz::decompress(m, format, dst, src));
    if let Some(size) = size {
        answer(size_out, size);
    }
    status
}

/// `NTSTATUS RtlDecompressFragment(USHORT CompressionFormat, PUCHAR UncompressedFragment, ULONG UncompressedFragmentSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, ULONG FragmentOffset, PULONG FinalUncompressedSize, PVOID WorkSpace)`:
/// only for `COMPRESSION_FORMAT_LZNT1`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecompressFragment(
    format: u16,
    dst: GuestPtr<u8>,
    dst_size: u32,
    src: GuestPtr<u8>,
    src_size: u32,
    offset: u32,
    size_out: GuestPtr<u32>,
    _work_space: GuestPtr<c_void>,
) -> NtStatus {
    let (dst, src) = (buffer(dst, dst_size), buffer(src, src_size));
    let result = match lz::format(format) {
        Ok(Format::Lznt1) => with_heap(|m| lz::decompress_fragment(m, dst, src, offset)),
        Ok(_) => Err(UNSUPPORTED_COMPRESSION),
        Err(status) => Err(status),
    };
    code(result.map(|size| answer(size_out, size)))
}
