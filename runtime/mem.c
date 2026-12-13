typedef signed char int8_t;
typedef unsigned char uint8_t;
typedef short int16_t;
typedef unsigned short uint16_t;
typedef int int32_t;
typedef unsigned int uint32_t;
typedef long long int64_t;
typedef unsigned long long uint64_t;
typedef unsigned long size_t;
typedef long ssize_t;
typedef _Bool bool;
#define true 1
#define false 0
#define NULL ((void*)0)
#define INT64_MAX 9223372036854775807LL
#define INT64_MIN (-9223372036854775807LL - 1LL)

typedef struct { const char* data; size_t len; size_t cap; } KrpString;

#ifdef _WIN32
extern void* __stdcall VirtualAlloc(void* addr, size_t size, uint32_t alloc_type, uint32_t protect);
extern int __stdcall VirtualFree(void* addr, size_t size, uint32_t free_type);
extern void __stdcall ExitProcess(uint32_t code);
#else
extern void* mmap(void* addr, size_t len, int prot, int flags, int fd, int64_t offset);
extern int munmap(void* addr, size_t len);
extern ssize_t write(int fd, const void* buf, size_t count);
extern void _exit(int status);
#endif

static void* krp_os_map(size_t size) {
#ifdef _WIN32
    return VirtualAlloc(NULL, size, 0x3000u, 0x04u);
#elif defined(__APPLE__)
    void* p = mmap(NULL, size, 3, 0x1002, -1, 0);
    return p == (void*)-1 ? NULL : p;
#else
    void* p = mmap(NULL, size, 3, 0x0022, -1, 0);
    return p == (void*)-1 ? NULL : p;
#endif
}

static void krp_os_unmap(void* ptr, size_t size) {
#ifdef _WIN32
    (void)size;
    VirtualFree(ptr, 0, 0x8000u);
#else
    munmap(ptr, size);
#endif
}

static void krp_oom_abort(void) {
#ifndef _WIN32
    const char msg[] = "krelpin panic: out of memory\n";
    (void)write(2, msg, sizeof(msg) - 1);
    _exit(1);
#else
    ExitProcess(1);
#endif
}

void krp_exception(const char* msg) {
#ifndef _WIN32
    const char prefix[] = "krelpin exception: ";
    (void)write(2, prefix, sizeof(prefix) - 1);
    if (msg) {
        size_t n = 0;
        while (msg[n] != '\0') n++;
        (void)write(2, msg, n);
    }
    (void)write(2, "\n", 1);
    _exit(1);
#else
    (void)msg;
    ExitProcess(1);
#endif
}

void* krp_memcpy(void* dst, const void* src, size_t n) {
    uint8_t* d = (uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    for (size_t i = 0; i < n; i++) d[i] = s[i];
    return dst;
}

void* krp_memset(void* dst, int val, size_t n) {
    uint8_t* d = (uint8_t*)dst;
    uint8_t v = (uint8_t)val;
    for (size_t i = 0; i < n; i++) d[i] = v;
    return dst;
}

int krp_memcmp(const void* a, const void* b, size_t n) {
    const uint8_t* pa = (const uint8_t*)a;
    const uint8_t* pb = (const uint8_t*)b;
    for (size_t i = 0; i < n; i++) {
        if (pa[i] != pb[i]) return (int)pa[i] - (int)pb[i];
    }
    return 0;
}

uint64_t krp_hash_bytes(const void* data, size_t len) {
    const uint8_t* p = (const uint8_t*)data;
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < len; i++) {
        h ^= (uint64_t)p[i];
        h *= 1099511628211ULL;
    }
    return h;
}

size_t krp_strlen(const char* s) {
    size_t n = 0;
    if (!s) return 0;
    while (s[n] != '\0') n++;
    return n;
}

typedef struct KrpFreeNode {
    struct KrpFreeNode* next;
} KrpFreeNode;

typedef struct {
    size_t size;
    size_t mapped;
    int32_t bin;
    int32_t _pad;
} KrpAllocHeader;

#define KRP_NUM_BINS 12
static const size_t krp_bin_sizes[KRP_NUM_BINS] = {
    32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536
};

static KrpFreeNode* krp_free_lists[KRP_NUM_BINS];
static uint8_t* krp_arena_ptr = NULL;
static size_t krp_arena_rem = 0;
static volatile int krp_alloc_lock = 0;
static volatile int64_t krp_live_alloc_count = 0;

int64_t krp_sys_live_allocs(void) {
    return __atomic_load_n(&krp_live_alloc_count, __ATOMIC_SEQ_CST);
}

static void krp_lock(void) {
    while (__atomic_test_and_set(&krp_alloc_lock, __ATOMIC_ACQUIRE)) {}
}

static void krp_unlock(void) {
    __atomic_clear(&krp_alloc_lock, __ATOMIC_RELEASE);
}

static int32_t krp_bin_for(size_t size) {
    for (int32_t i = 0; i < KRP_NUM_BINS; i++) {
        if (size <= krp_bin_sizes[i]) return i;
    }
    return -1;
}

void* krp_alloc(size_t size) {
    if (size == 0) size = 1;
    int32_t bin = krp_bin_for(size);
    if (bin >= 0) {
        size_t block_size = krp_bin_sizes[bin];
        krp_lock();
        KrpFreeNode* node = krp_free_lists[bin];
        if (node) {
            krp_free_lists[bin] = node->next;
            krp_unlock();
            __atomic_add_fetch(&krp_live_alloc_count, 1, __ATOMIC_RELAXED);
            return (void*)node;
        }
        size_t total = sizeof(KrpAllocHeader) + block_size;
        if (krp_arena_rem < total) {
            size_t chunk = 262144u;
            uint8_t* p = (uint8_t*)krp_os_map(chunk);
            if (!p) {
                krp_unlock();
                krp_oom_abort();
            }
            krp_arena_ptr = p;
            krp_arena_rem = chunk;
        }
        KrpAllocHeader* hdr = (KrpAllocHeader*)krp_arena_ptr;
        hdr->size = block_size;
        hdr->mapped = 0;
        hdr->bin = bin;
        hdr->_pad = 0;
        krp_arena_ptr += total;
        krp_arena_rem -= total;
        krp_unlock();
        __atomic_add_fetch(&krp_live_alloc_count, 1, __ATOMIC_RELAXED);
        return (void*)(hdr + 1);
    }
    size_t aligned = (size + 15u) & ~(size_t)15u;
    size_t total = sizeof(KrpAllocHeader) + aligned;
    size_t pages = (total + 4095u) & ~(size_t)4095u;
    KrpAllocHeader* hdr = (KrpAllocHeader*)krp_os_map(pages);
    if (!hdr) krp_oom_abort();
    hdr->size = aligned;
    hdr->mapped = pages;
    hdr->bin = -1;
    hdr->_pad = 0;
    __atomic_add_fetch(&krp_live_alloc_count, 1, __ATOMIC_RELAXED);
    return (void*)(hdr + 1);
}

void krp_free(void* ptr) {
    if (!ptr) return;
    __atomic_sub_fetch(&krp_live_alloc_count, 1, __ATOMIC_RELAXED);
    KrpAllocHeader* hdr = ((KrpAllocHeader*)ptr) - 1;
    if (hdr->mapped > 0) {
        krp_os_unmap((void*)hdr, hdr->mapped);
        return;
    }
    int32_t bin = hdr->bin;
    if (bin >= 0 && bin < KRP_NUM_BINS) {
        krp_lock();
        KrpFreeNode* node = (KrpFreeNode*)ptr;
        node->next = krp_free_lists[bin];
        krp_free_lists[bin] = node;
        krp_unlock();
    }
}

void* krp_realloc(void* ptr, size_t new_size) {
    if (!ptr) return krp_alloc(new_size);
    KrpAllocHeader* hdr = ((KrpAllocHeader*)ptr) - 1;
    if (new_size <= hdr->size) return ptr;
    void* fresh = krp_alloc(new_size);
    krp_memcpy(fresh, ptr, hdr->size);
    krp_free(ptr);
    return fresh;
}
