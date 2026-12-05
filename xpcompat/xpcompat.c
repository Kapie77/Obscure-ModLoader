/*
 * xpcompat.dll - Windows XP compatibility shim for the Obscure Mod Loader.
 *
 * The mod loader is built with a modern Rust toolchain whose standard library
 * imports a handful of APIs that only exist on Windows Vista/8/10.  The loader
 * is still useful on Windows XP (the Chinese retail release of Obscure 1 is an
 * XP-era SafeDisc build), so this small DLL exports the missing entry points
 * and forwards every other kernel32 import to the real kernel32.
 *
 * The main dinput8.dll is patched so its kernel32/bcryptprimitives/
 * api-ms-win-core-synch import descriptors resolve against this DLL instead.
 *
 * Implemented here (not present on XP):
 *   InitializeCriticalSectionEx
 *   FlsAlloc / FlsGetValue / FlsSetValue / FlsFree
 *   SetFileInformationByHandle
 *   GetFileInformationByHandleEx
 *   ProcessPrng
 *   WaitOnAddress / WakeByAddressSingle / WakeByAddressAll
 *
 * Everything else is a forwarder generated into xpcompat.def.
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>

/* The shim is linked without the C runtime so it stays loadable on XP (the
 * modern MSVC CRT itself imports FLS/InitializeCriticalSectionEx).  Keep the
 * few byte helpers local. */
static int xp_memcmp(const void *a, const void *b, SIZE_T n)
{
    const unsigned char *pa = (const unsigned char *)a;
    const unsigned char *pb = (const unsigned char *)b;
    SIZE_T i;
    for (i = 0; i < n; ++i) {
        if (pa[i] != pb[i]) {
            return (int)pa[i] - (int)pb[i];
        }
    }
    return 0;
}

static void xp_memset(void *dst, int value, SIZE_T n)
{
    unsigned char *p = (unsigned char *)dst;
    SIZE_T i;
    for (i = 0; i < n; ++i) {
        p[i] = (unsigned char)value;
    }
}

static void xp_memcpy(void *dst, const void *src, SIZE_T n)
{
    unsigned char *pd = (unsigned char *)dst;
    const unsigned char *ps = (const unsigned char *)src;
    SIZE_T i;
    for (i = 0; i < n; ++i) {
        pd[i] = ps[i];
    }
}

#ifndef FLS_OUT_OF_INDEXES
#define FLS_OUT_OF_INDEXES ((DWORD)0xFFFFFFFF)
#endif

#ifndef ERROR_NOT_EQUAL
#define ERROR_NOT_EQUAL 0x80070057L
#endif

typedef VOID (WINAPI *FLS_CALLBACK)(PVOID);

/* ------------------------------------------------------------------------- */
/* FLS (Fiber Local Storage) emulation                                       */
/* ------------------------------------------------------------------------- */

#define XPCOMPAT_MAX_FLS 256

typedef struct FlsThreadBlock {
    PVOID values[XPCOMPAT_MAX_FLS];
} FlsThreadBlock;

typedef struct FlsSlot {
    FLS_CALLBACK callback;
    BOOL used;
} FlsSlot;

static DWORD g_fls_tls = TLS_OUT_OF_INDEXES;
static FlsSlot g_fls_slots[XPCOMPAT_MAX_FLS];
static CRITICAL_SECTION g_fls_lock;

static FlsThreadBlock *fls_block(BOOL create)
{
    FlsThreadBlock *block = (FlsThreadBlock *)TlsGetValue(g_fls_tls);
    if (block == NULL && create) {
        block = (FlsThreadBlock *)HeapAlloc(GetProcessHeap(),
                                            HEAP_ZERO_MEMORY,
                                            sizeof(FlsThreadBlock));
        if (block != NULL) {
            TlsSetValue(g_fls_tls, block);
        }
    }
    return block;
}

static void fls_thread_detach(void)
{
    FlsThreadBlock *block = fls_block(FALSE);
    DWORD i;

    if (block == NULL) {
        return;
    }
    for (i = 0; i < XPCOMPAT_MAX_FLS; ++i) {
        PVOID value = block->values[i];
        if (value != NULL && g_fls_slots[i].used && g_fls_slots[i].callback != NULL) {
            block->values[i] = NULL;
            g_fls_slots[i].callback(value);
        }
    }
    HeapFree(GetProcessHeap(), 0, block);
    TlsSetValue(g_fls_tls, NULL);
}

DWORD WINAPI XpFlsAlloc(PFLS_CALLBACK_FUNCTION callback)
{
    DWORD i;
    (void)callback;
    EnterCriticalSection(&g_fls_lock);
    for (i = 0; i < XPCOMPAT_MAX_FLS; ++i) {
        if (!g_fls_slots[i].used) {
            g_fls_slots[i].used = TRUE;
            g_fls_slots[i].callback = (FLS_CALLBACK)callback;
            LeaveCriticalSection(&g_fls_lock);
            return i;
        }
    }
    LeaveCriticalSection(&g_fls_lock);
    SetLastError(ERROR_NO_MORE_ITEMS);
    return FLS_OUT_OF_INDEXES;
}

BOOL WINAPI XpFlsFree(DWORD index)
{
    if (index >= XPCOMPAT_MAX_FLS) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
    EnterCriticalSection(&g_fls_lock);
    if (!g_fls_slots[index].used) {
        LeaveCriticalSection(&g_fls_lock);
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
    g_fls_slots[index].used = FALSE;
    g_fls_slots[index].callback = NULL;
    LeaveCriticalSection(&g_fls_lock);
    return TRUE;
}

PVOID WINAPI XpFlsGetValue(DWORD index)
{
    FlsThreadBlock *block;
    if (index >= XPCOMPAT_MAX_FLS) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return NULL;
    }
    block = fls_block(FALSE);
    if (block == NULL) {
        return NULL;
    }
    return block->values[index];
}

BOOL WINAPI XpFlsSetValue(DWORD index, PVOID value)
{
    FlsThreadBlock *block;
    if (index >= XPCOMPAT_MAX_FLS) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
    block = fls_block(TRUE);
    if (block == NULL) {
        SetLastError(ERROR_NOT_ENOUGH_MEMORY);
        return FALSE;
    }
    block->values[index] = value;
    return TRUE;
}

/* ------------------------------------------------------------------------- */
/* InitializeCriticalSectionEx                                               */
/* ------------------------------------------------------------------------- */

BOOL WINAPI XpInitializeCriticalSectionEx(LPCRITICAL_SECTION section,
                                        DWORD spin_count,
                                        DWORD flags)
{
    (void)spin_count;
    (void)flags;
    InitializeCriticalSection(section);
    return TRUE;
}

/* ------------------------------------------------------------------------- */
/* File information by handle                                               */
/* ------------------------------------------------------------------------- */

typedef struct XpFileBasicInfo {
    LARGE_INTEGER CreationTime;
    LARGE_INTEGER LastAccessTime;
    LARGE_INTEGER LastWriteTime;
    LARGE_INTEGER ChangeTime;
    DWORD FileAttributes;
} XpFileBasicInfo;

typedef struct XpFileStandardInfo {
    LARGE_INTEGER AllocationSize;
    LARGE_INTEGER EndOfFile;
    DWORD NumberOfLinks;
    BOOLEAN DeletePending;
    BOOLEAN Directory;
} XpFileStandardInfo;

typedef struct XpFileAttributeTagInfo {
    DWORD FileAttributes;
    DWORD ReparseTag;
} XpFileAttributeTagInfo;

typedef struct XpFileIdInfo {
    ULONGLONG VolumeSerialNumber;
    BYTE FileId[16];
} XpFileIdInfo;

BOOL WINAPI XpGetFileInformationByHandleEx(HANDLE file,
                                         int info_class,
                                         LPVOID buffer,
                                         DWORD buffer_size)
{
    BY_HANDLE_FILE_INFORMATION info;

    if (buffer == NULL) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
    if (!GetFileInformationByHandle(file, &info)) {
        return FALSE;
    }

    switch (info_class) {
    case 0: { /* FileBasicInfo */
        XpFileBasicInfo *out = (XpFileBasicInfo *)buffer;
        if (buffer_size < sizeof(*out)) {
            SetLastError(ERROR_INSUFFICIENT_BUFFER);
            return FALSE;
        }
        out->CreationTime.LowPart = info.ftCreationTime.dwLowDateTime;
        out->CreationTime.HighPart = (LONG)info.ftCreationTime.dwHighDateTime;
        out->LastAccessTime.LowPart = info.ftLastAccessTime.dwLowDateTime;
        out->LastAccessTime.HighPart = (LONG)info.ftLastAccessTime.dwHighDateTime;
        out->LastWriteTime.LowPart = info.ftLastWriteTime.dwLowDateTime;
        out->LastWriteTime.HighPart = (LONG)info.ftLastWriteTime.dwHighDateTime;
        out->ChangeTime.LowPart = out->LastWriteTime.LowPart;
        out->ChangeTime.HighPart = out->LastWriteTime.HighPart;
        out->FileAttributes = info.dwFileAttributes;
        return TRUE;
    }
    case 1: { /* FileStandardInfo */
        XpFileStandardInfo *out = (XpFileStandardInfo *)buffer;
        if (buffer_size < sizeof(*out)) {
            SetLastError(ERROR_INSUFFICIENT_BUFFER);
            return FALSE;
        }
        out->AllocationSize.HighPart = (LONG)info.nFileSizeHigh;
        out->AllocationSize.LowPart = info.nFileSizeLow;
        out->EndOfFile.HighPart = (LONG)info.nFileSizeHigh;
        out->EndOfFile.LowPart = info.nFileSizeLow;
        out->NumberOfLinks = info.nNumberOfLinks;
        out->DeletePending = FALSE;
        out->Directory = (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ? TRUE : FALSE;
        return TRUE;
    }
    case 9: { /* FileAttributeTagInfo */
        XpFileAttributeTagInfo *out = (XpFileAttributeTagInfo *)buffer;
        if (buffer_size < sizeof(*out)) {
            SetLastError(ERROR_INSUFFICIENT_BUFFER);
            return FALSE;
        }
        out->FileAttributes = info.dwFileAttributes;
        out->ReparseTag = 0;
        return TRUE;
    }
    case 18: { /* FileIdInfo */
        XpFileIdInfo *out = (XpFileIdInfo *)buffer;
        if (buffer_size < sizeof(*out)) {
            SetLastError(ERROR_INSUFFICIENT_BUFFER);
            return FALSE;
        }
        xp_memset(out, 0, sizeof(*out));
        out->VolumeSerialNumber = info.dwVolumeSerialNumber;
        out->FileId[0] = (BYTE)(info.nFileIndexHigh >> 24);
        out->FileId[1] = (BYTE)(info.nFileIndexHigh >> 16);
        out->FileId[2] = (BYTE)(info.nFileIndexHigh >> 8);
        out->FileId[3] = (BYTE)(info.nFileIndexHigh);
        out->FileId[4] = (BYTE)(info.nFileIndexLow >> 24);
        out->FileId[5] = (BYTE)(info.nFileIndexLow >> 16);
        out->FileId[6] = (BYTE)(info.nFileIndexLow >> 8);
        out->FileId[7] = (BYTE)(info.nFileIndexLow);
        return TRUE;
    }
    default:
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
}

BOOL WINAPI XpSetFileInformationByHandle(HANDLE file,
                                       int info_class,
                                       LPVOID buffer,
                                       DWORD buffer_size)
{
    if (info_class == 0) { /* FileBasicInfo */
        XpFileBasicInfo *in = (XpFileBasicInfo *)buffer;
        const FILETIME *creation = NULL;
        const FILETIME *access = NULL;
        const FILETIME *write = NULL;

        if (in == NULL || buffer_size < sizeof(*in)) {
            SetLastError(ERROR_INVALID_PARAMETER);
            return FALSE;
        }
        if (in->CreationTime.QuadPart != 0) {
            creation = (const FILETIME *)&in->CreationTime;
        }
        if (in->LastAccessTime.QuadPart != 0) {
            access = (const FILETIME *)&in->LastAccessTime;
        }
        if (in->LastWriteTime.QuadPart != 0) {
            write = (const FILETIME *)&in->LastWriteTime;
        }
        if (!SetFileTime(file, creation, access, write)) {
            return FALSE;
        }
        /* Setting attributes by handle needs NtSetInformationFile.  The mod
         * loader never changes attributes, so accept the request as a no-op
         * instead of failing a caller that only sets times. */
        return TRUE;
    }
    SetLastError(ERROR_INVALID_PARAMETER);
    return FALSE;
}

/* ------------------------------------------------------------------------- */
/* ProcessPrng (RtlGenRandom on XP)                                          */
/* ------------------------------------------------------------------------- */

typedef BOOLEAN (WINAPI *RtlGenRandomFn)(PVOID, ULONG);

static RtlGenRandomFn g_rtl_gen_random = NULL;
static BOOL g_rtl_gen_random_checked = FALSE;
static DWORD g_prng_state = 0;

static DWORD prng_next(void)
{
    DWORD x = g_prng_state;
    if (x == 0) {
        LARGE_INTEGER qpc;
        QueryPerformanceCounter(&qpc);
        x = GetTickCount()
            ^ ((DWORD)GetCurrentProcessId() << 16)
            ^ (DWORD)GetCurrentThreadId()
            ^ (DWORD)qpc.LowPart
            ^ (DWORD)qpc.HighPart;
        if (x == 0) {
            x = 0x9E3779B9UL;
        }
    }
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    g_prng_state = x;
    return x;
}

BOOL WINAPI XpProcessPrng(PBYTE data, SIZE_T size)
{
    if (data == NULL && size != 0) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
    if (!g_rtl_gen_random_checked) {
        HMODULE advapi = LoadLibraryA("advapi32.dll");
        g_rtl_gen_random_checked = TRUE;
        if (advapi != NULL) {
            g_rtl_gen_random = (RtlGenRandomFn)GetProcAddress(advapi, "SystemFunction036");
        }
    }
    if (g_rtl_gen_random != NULL) {
        while (size > 0) {
            ULONG chunk = size > 0xFFFFFFFFUL ? 0xFFFFFFFFUL : (ULONG)size;
            if (!g_rtl_gen_random(data, chunk)) {
                return FALSE;
            }
            data += chunk;
            size -= chunk;
        }
        return TRUE;
    }
    while (size > 0) {
        DWORD value = prng_next();
        SIZE_T n = size < sizeof(value) ? size : sizeof(value);
        xp_memcpy(data, &value, n);
        data += n;
        size -= n;
    }
    return TRUE;
}

/* ------------------------------------------------------------------------- */
/* WaitOnAddress / WakeByAddress* (futex emulation)                          */
/* ------------------------------------------------------------------------- */

typedef struct XpWaiter {
    PVOID address;
    HANDLE event;
    struct XpWaiter *next;
} XpWaiter;

static CRITICAL_SECTION g_wait_lock;
static XpWaiter *g_waiters = NULL;

BOOL WINAPI XpWaitOnAddress(volatile VOID *address,
                          PVOID compare_address,
                          SIZE_T address_size,
                          DWORD milliseconds)
{
    XpWaiter *waiter;
    DWORD result;

    if (address == NULL || compare_address == NULL || address_size == 0) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }

    EnterCriticalSection(&g_wait_lock);
    if (xp_memcmp((const void *)address, compare_address, address_size) != 0) {
        LeaveCriticalSection(&g_wait_lock);
        SetLastError(ERROR_NOT_EQUAL);
        return FALSE;
    }
    if (milliseconds == 0) {
        LeaveCriticalSection(&g_wait_lock);
        SetLastError(ERROR_TIMEOUT);
        return FALSE;
    }

    waiter = (XpWaiter *)HeapAlloc(GetProcessHeap(), 0, sizeof(*waiter));
    if (waiter == NULL) {
        LeaveCriticalSection(&g_wait_lock);
        SetLastError(ERROR_NOT_ENOUGH_MEMORY);
        return FALSE;
    }
    waiter->address = (PVOID)address;
    waiter->event = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (waiter->event == NULL) {
        HeapFree(GetProcessHeap(), 0, waiter);
        LeaveCriticalSection(&g_wait_lock);
        return FALSE;
    }
    waiter->next = g_waiters;
    g_waiters = waiter;
    LeaveCriticalSection(&g_wait_lock);

    result = WaitForSingleObject(waiter->event, milliseconds);

    EnterCriticalSection(&g_wait_lock);
    {
        XpWaiter **link = &g_waiters;
        while (*link != NULL && *link != waiter) {
            link = &(*link)->next;
        }
        if (*link == waiter) {
            *link = waiter->next;
        }
    }
    LeaveCriticalSection(&g_wait_lock);

    CloseHandle(waiter->event);
    HeapFree(GetProcessHeap(), 0, waiter);

    if (result == WAIT_OBJECT_0) {
        return TRUE;
    }
    SetLastError(result == WAIT_TIMEOUT ? ERROR_TIMEOUT : ERROR_INVALID_FUNCTION);
    return FALSE;
}

void WINAPI XpWakeByAddressSingle(PVOID address)
{
    XpWaiter *waiter;
    EnterCriticalSection(&g_wait_lock);
    for (waiter = g_waiters; waiter != NULL; waiter = waiter->next) {
        if (waiter->address == address) {
            SetEvent(waiter->event);
            break;
        }
    }
    LeaveCriticalSection(&g_wait_lock);
}

void WINAPI XpWakeByAddressAll(PVOID address)
{
    XpWaiter *waiter;
    EnterCriticalSection(&g_wait_lock);
    for (waiter = g_waiters; waiter != NULL; waiter = waiter->next) {
        if (waiter->address == address) {
            SetEvent(waiter->event);
        }
    }
    LeaveCriticalSection(&g_wait_lock);
}

/* ------------------------------------------------------------------------- */
/* FindFirstFileExW                                                          */
/* ------------------------------------------------------------------------- */

/* Windows XP's FindFirstFileExW only supports FindExInfoStandard (0) and
 * FindExSearchNameMatch (0).  Modern Rust std asks for FindExInfoBasic (1) and
 * may pass FIND_FIRST_EX_LARGE_FETCH (2), which XP rejects with
 * ERROR_INVALID_PARAMETER (87).  That makes std::fs::read_dir return nothing,
 * so the loader would never find a `~mods` subfolder.  Fall back to the level
 * and search op that XP does understand. */
HANDLE WINAPI XpFindFirstFileExW(LPCWSTR lpFileName,
                                 FINDEX_INFO_LEVELS fInfoLevelId,
                                 LPVOID lpFindFileData,
                                 FINDEX_SEARCH_OPS fSearchOp,
                                 LPVOID lpSearchFilter,
                                 DWORD dwAdditionalFlags)
{
    (void)fInfoLevelId;
    (void)fSearchOp;
    (void)lpSearchFilter;
    (void)dwAdditionalFlags;
    return FindFirstFileExW(lpFileName, FindExInfoStandard, lpFindFileData,
                            FindExSearchNameMatch, NULL, 0);
}

/* ------------------------------------------------------------------------- */
/* DLL entry point                                                           */
/* ------------------------------------------------------------------------- */

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved)
{
    (void)instance;
    (void)reserved;

    switch (reason) {
    case DLL_PROCESS_ATTACH:
        InitializeCriticalSection(&g_fls_lock);
        InitializeCriticalSection(&g_wait_lock);
        g_fls_tls = TlsAlloc();
        if (g_fls_tls == TLS_OUT_OF_INDEXES) {
            return FALSE;
        }
        break;
    case DLL_THREAD_DETACH:
        fls_thread_detach();
        break;
    case DLL_PROCESS_DETACH:
        fls_thread_detach();
        if (g_fls_tls != TLS_OUT_OF_INDEXES) {
            TlsFree(g_fls_tls);
            g_fls_tls = TLS_OUT_OF_INDEXES;
        }
        DeleteCriticalSection(&g_wait_lock);
        DeleteCriticalSection(&g_fls_lock);
        break;
    }
    return TRUE;
}
