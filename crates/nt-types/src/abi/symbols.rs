//! dbghelp's module and symbol records (`dbghelp.h`), the same in both
//! widths (D1202).

crate::abi_struct! {
    #[layout(size = 1680, x86 = 1680, no_padding, plain)]
    /// `IMAGEHLP_MODULE64`: what SymGetModuleInfo64 tells of a module. A
    /// caller built with an older `dbghelp.h` gives a smaller SizeOfStruct
    /// and has the first members only.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ImagehlpModule64 {
        pub size_of_struct: u32 = 0 | 0,
        pub _pad0: u32 = 4 | 4,
        pub base_of_image: u64 = 8 | 8,
        pub image_size: u32 = 16 | 16,
        pub time_date_stamp: u32 = 20 | 20,
        pub check_sum: u32 = 24 | 24,
        pub num_syms: u32 = 28 | 28,
        /// A `SYM_TYPE`.
        pub sym_type: u32 = 32 | 32,
        pub module_name: [u8; 32] = 36 | 36,
        pub image_name: [u8; 256] = 68 | 68,
        pub loaded_image_name: [u8; 256] = 324 | 324,
        pub loaded_pdb_name: [u8; 256] = 580 | 580,
        pub cv_sig: u32 = 836 | 836,
        pub cv_data: [u8; 780] = 840 | 840,
        pub pdb_sig: u32 = 1620 | 1620,
        pub pdb_sig70: [u32; 4] = 1624 | 1624,
        pub pdb_age: u32 = 1640 | 1640,
        pub pdb_unmatched: u32 = 1644 | 1644,
        pub dbg_unmatched: u32 = 1648 | 1648,
        pub line_numbers: u32 = 1652 | 1652,
        pub global_symbols: u32 = 1656 | 1656,
        pub type_info: u32 = 1660 | 1660,
        pub source_indexed: u32 = 1664 | 1664,
        pub publics: u32 = 1668 | 1668,
        pub machine_type: u32 = 1672 | 1672,
        pub reserved: u32 = 1676 | 1676,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 32, no_padding, plain)]
    /// `IMAGEHLP_SYMBOL64`: a symbol, its name running past the end for
    /// `MaxNameLength` characters.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ImagehlpSymbol64 {
        pub size_of_struct: u32 = 0 | 0,
        pub _pad0: u32 = 4 | 4,
        pub address: u64 = 8 | 8,
        pub size: u32 = 16 | 16,
        pub flags: u32 = 20 | 20,
        pub max_name_length: u32 = 24 | 24,
        pub name: [u8; 4] = 28 | 28,
    }
}
