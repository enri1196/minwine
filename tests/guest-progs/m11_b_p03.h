// What the m11_b_p03_* programs share (D1275): ntdll's structures and
// prototypes, as wdm.h, ntddk.h and phnt declare them.

#pragma once
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include "m11_guard.h"

#define NT(type) __declspec(dllimport) type NTAPI

typedef struct {
    ULONG SizeOfBitMap;
    PULONG Buffer;
} BITMAP32;
typedef struct {
    ULONG64 SizeOfBitMap;
    PULONG64 Buffer;
} BITMAP64;
typedef struct {
    ULONG StartingIndex, NumberOfBits;
} BITMAP_RUN;

typedef struct Splay {
    struct Splay *Parent, *LeftChild, *RightChild;
} Splay;
typedef struct Balanced {
    struct Balanced *Children[2];
    ULONG_PTR ParentValue;
} Balanced;
typedef struct {
    Balanced *Root, *Min;
} RbTree;

typedef struct Table Table;
typedef ULONG(NTAPI *TableCompare)(Table *, void *, void *);
typedef void *(NTAPI *TableAllocate)(Table *, ULONG);
typedef void(NTAPI *TableFree)(Table *, void *);
// RTL_GENERIC_TABLE
struct Table {
    Splay *TableRoot;
    LIST_ENTRY InsertOrderList;
    LIST_ENTRY *OrderedPointer;
    ULONG WhichOrderedElement, NumberGenericTableElements;
    TableCompare CompareRoutine;
    TableAllocate AllocateRoutine;
    TableFree FreeRoutine;
    void *TableContext;
};
// RTL_BALANCED_LINKS, RTL_AVL_TABLE
typedef struct AvlLinks {
    struct AvlLinks *Parent, *LeftChild, *RightChild;
    CHAR Balance;
    UCHAR Reserved[3];
} AvlLinks;
typedef struct {
    AvlLinks BalancedRoot;
    void *OrderedPointer;
    ULONG WhichOrderedElement, NumberGenericTableElements, DepthOfTree;
    AvlLinks *RestartKey;
    ULONG DeleteCount;
    TableCompare CompareRoutine;
    TableAllocate AllocateRoutine;
    TableFree FreeRoutine;
    void *TableContext;
} AvlTable;

typedef struct {
    USHORT Length, MaximumLength;
    char *Buffer;
} AnsiString;
typedef struct PrefixTable {
    SHORT NodeTypeCode, NameLength;
    struct PrefixEntry *NextPrefixTree;
} PrefixTable;
typedef struct PrefixEntry {
    SHORT NodeTypeCode, NameLength;
    struct PrefixEntry *NextPrefixTree;
    Splay Links;
    AnsiString *Prefix;
} PrefixEntry;

// RTL_HANDLE_TABLE
typedef struct {
    ULONG MaximumNumberOfHandles, SizeOfHandleTableEntry, HeapAllocated, CommittedHandleCount;
    void *FreeHandles, *CommittedHandles, *UnCommittedHandles, *MaxReservedHandles;
} HandleTable;
// RTL_RESOURCE
typedef struct {
    RTL_CRITICAL_SECTION CriticalSection;
    HANDLE SharedSemaphore;
    volatile ULONG NumberOfWaitingShared;
    HANDLE ExclusiveSemaphore;
    volatile ULONG NumberOfWaitingExclusive;
    volatile LONG NumberOfActive;
    HANDLE ExclusiveOwnerThread;
    ULONG Flags;
    void *DebugInfo;
} Resource;
// RTL_DYNAMIC_HASH_TABLE and its parts
typedef struct {
    LIST_ENTRY Linkage;
    ULONG_PTR Signature;
} HashEntry;
typedef struct {
    LIST_ENTRY *ChainHead, *PrevLinkage;
    ULONG_PTR Signature;
} HashContext;
typedef struct {
    union {
        HashEntry HashEntry;
        LIST_ENTRY *CurEntry;
    };
    LIST_ENTRY *ChainHead;
    ULONG BucketIndex;
} HashEnumerator;
typedef struct {
    ULONG Flags, Shift, TableSize, Pivot, DivisorMask, NumEntries, NonEmptyBuckets, NumEnumerators;
    void *Directory;
} HashTable;
// RTL_MEMORY_ZONE
typedef struct ZoneSegment {
    struct ZoneSegment *NextSegment;
    SIZE_T Size;
    void *Next, *Limit;
} ZoneSegment;
typedef struct {
    ZoneSegment Segment;
    RTL_SRWLOCK Lock;
    ULONG LockCount;
    ZoneSegment *FirstSegment;
} Zone;

// A small generator, the same everywhere.
static ULONG lcg_state = 1;
__attribute__((unused)) static ULONG lcg(ULONG below) {
    lcg_state = lcg_state * 1103515245u + 12345u;
    return (lcg_state >> 16) % below;
}

// What a program printed is there when it ends early.
__attribute__((constructor)) static void unbuffered(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
}

static int fails;

// One line per check; the program's exit code is the number that failed.
__attribute__((unused)) static void check(const char *name, int ok) {
    printf("%s: %s\n", name, ok ? "ok" : "FAILED");
    fails += !ok;
}

// The same without a line when it holds, for loops.
__attribute__((unused)) static void quiet(const char *name, int ok) {
    if (!ok)
        check(name, 0);
}

__attribute__((unused)) static int finish(void) {
    fails += steps_raised;
    printf("%s\n", fails ? "FAILED" : "all ok");
    return fails != 0;
}
