//! ntdll's compression functions (D1165), over [`rtl::compress`].

use nt_types::status::NtStatus;
use nt_types::{Ptr, wide};
use rtl::compress::{self as lz, Buffer, CHUNK, Format, UNSUPPORTED_COMPRESSION};

use crate::mem::Guest;
use crate::ptr::write_u32;

fn buffer(at: Ptr, len: u32) -> Buffer {
    Buffer { at: wide(at), len }
}

/// Store a size, unless the program does not ask for it.
fn answer(out: Ptr, size: u32) {
    if out != 0 {
        write_u32(wide(out), size);
    }
}

fn finish(size_out: Ptr, result: Result<u32, NtStatus>) -> u32 {
    match result {
        Ok(size) => {
            answer(size_out, size);
            NtStatus::SUCCESS.0
        }
        Err(status) => status.0,
    }
}

/// `NTSTATUS RtlGetCompressionWorkSpaceSize(USHORT CompressionFormatAndEngine, PULONG CompressBufferWorkSpaceSize, PULONG CompressFragmentWorkSpaceSize)`:
/// a chunk's size, a choice of ours (D1166). The functions use memory of
/// their own instead, so a program with its own idea of the size is safe.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCompressionWorkSpaceSize(format_and_engine: u16, compress: Ptr, fragment: Ptr) -> u32 {
    if let Err(status) = lz::format_and_engine(format_and_engine) {
        return status.0;
    }
    answer(compress, CHUNK);
    answer(fragment, CHUNK);
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlCompressBuffer(USHORT CompressionFormatAndEngine, PUCHAR UncompressedBuffer, ULONG UncompressedBufferSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, ULONG UncompressedChunkSize, PULONG FinalCompressedSize, PVOID WorkSpace)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompressBuffer(
    format_and_engine: u16,
    src: Ptr,
    src_size: u32,
    dst: Ptr,
    dst_size: u32,
    _chunk_size: u32,
    size_out: Ptr,
    _work_space: Ptr,
) -> u32 {
    let (format, maximum) = match lz::format_and_engine(format_and_engine) {
        Ok(f) => f,
        Err(status) => return status.0,
    };
    let (status, size) = lz::compress(&mut Guest, format, maximum, buffer(dst, dst_size), buffer(src, src_size));
    if status.is_success() {
        answer(size_out, size);
    }
    status.0
}

/// `NTSTATUS RtlDecompressBuffer(USHORT CompressionFormat, PUCHAR UncompressedBuffer, ULONG UncompressedBufferSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, PULONG FinalUncompressedSize)`:
/// not for `COMPRESSION_FORMAT_XPRESS_HUFF`, which needs a work space.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecompressBuffer(
    format: u16,
    dst: Ptr,
    dst_size: u32,
    src: Ptr,
    src_size: u32,
    size_out: Ptr,
) -> u32 {
    if lz::format(format) == Ok(Format::XpressHuff) {
        return UNSUPPORTED_COMPRESSION.0;
    }
    RtlDecompressBufferEx(format, dst, dst_size, src, src_size, size_out, 0)
}

/// `NTSTATUS RtlDecompressBufferEx(USHORT CompressionFormat, PUCHAR UncompressedBuffer, ULONG UncompressedBufferSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, PULONG FinalUncompressedSize, PVOID WorkSpace)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecompressBufferEx(
    format: u16,
    dst: Ptr,
    dst_size: u32,
    src: Ptr,
    src_size: u32,
    size_out: Ptr,
    _work_space: Ptr,
) -> u32 {
    let (dst, src) = (buffer(dst, dst_size), buffer(src, src_size));
    finish(size_out, lz::format(format).and_then(|format| lz::decompress(&mut Guest, format, dst, src)))
}

/// `NTSTATUS RtlDecompressFragment(USHORT CompressionFormat, PUCHAR UncompressedFragment, ULONG UncompressedFragmentSize, PUCHAR CompressedBuffer, ULONG CompressedBufferSize, ULONG FragmentOffset, PULONG FinalUncompressedSize, PVOID WorkSpace)`:
/// only for `COMPRESSION_FORMAT_LZNT1`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecompressFragment(
    format: u16,
    dst: Ptr,
    dst_size: u32,
    src: Ptr,
    src_size: u32,
    offset: u32,
    size_out: Ptr,
    _work_space: Ptr,
) -> u32 {
    let (dst, src) = (buffer(dst, dst_size), buffer(src, src_size));
    let result = match lz::format(format) {
        Ok(Format::Lznt1) => lz::decompress_fragment(&mut Guest, dst, src, offset),
        Ok(_) => Err(UNSUPPORTED_COMPRESSION),
        Err(status) => Err(status),
    };
    finish(size_out, result)
}
