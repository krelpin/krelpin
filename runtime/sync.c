typedef unsigned char uint8_t;
typedef int int32_t;
typedef long long int64_t;
typedef unsigned long long uint64_t;
typedef unsigned long size_t;
typedef _Bool bool;
#define true 1
#define false 0
#define NULL ((void*)0)

typedef struct { const char* data; size_t len; size_t cap; } KrpString;

extern void* krp_alloc(size_t size);
extern void* krp_realloc(void* ptr, size_t new_size);
extern void krp_free(void* ptr);
extern void* krp_memset(void* dst, int val, size_t n);
extern void* krp_memcpy(void* dst, const void* src, size_t n);

extern int pthread_create(void** tid, const void* attr, void* (*fn)(void*), void* arg);
extern int pthread_join(void* tid, void** retval);
extern int pthread_mutex_init(void* mutex, const void* attr);
extern int pthread_mutex_lock(void* mutex);
extern int pthread_mutex_unlock(void* mutex);
extern int pthread_mutex_destroy(void* mutex);
extern int pthread_cond_init(void* cond, const void* attr);
extern int pthread_cond_wait(void* cond, void* mutex);
extern int pthread_cond_signal(void* cond);
extern int pthread_cond_broadcast(void* cond);
extern int pthread_cond_destroy(void* cond);
extern int sched_yield(void);

typedef struct {
    void (*fn)(void*);
    void* env;
} KrpThreadTask;

static void* krp_thread_entry(void* raw) {
    KrpThreadTask* task = (KrpThreadTask*)raw;
    void (*fn)(void*) = task->fn;
    void* env = task->env;
    krp_free(task);
    fn(env);
    return NULL;
}

int64_t krp_sys_thread_spawn(void (*fn)(void*), void* env) {
    KrpThreadTask* task = (KrpThreadTask*)krp_alloc(sizeof(KrpThreadTask));
    task->fn = fn;
    task->env = env;
    void* tid = NULL;
    if (pthread_create(&tid, NULL, krp_thread_entry, task) != 0) {
        krp_free(task);
        return 0;
    }
    return (int64_t)(size_t)tid;
}

void krp_sys_thread_join(int64_t handle) {
    if (handle == 0) return;
    pthread_join((void*)(size_t)handle, NULL);
}

void krp_sys_thread_yield(void) {
    (void)sched_yield();
}

typedef struct {
    uint64_t raw[12];
} KrpOsMutex;

typedef struct {
    uint64_t raw[12];
} KrpOsCond;

int64_t krp_sys_mutex_new(void) {
    KrpOsMutex* m = (KrpOsMutex*)krp_alloc(sizeof(KrpOsMutex));
    krp_memset(m, 0, sizeof(KrpOsMutex));
    pthread_mutex_init(m, NULL);
    return (int64_t)(size_t)m;
}

void krp_sys_mutex_lock(int64_t handle) {
    if (handle == 0) return;
    pthread_mutex_lock((void*)(size_t)handle);
}

void krp_sys_mutex_unlock(int64_t handle) {
    if (handle == 0) return;
    pthread_mutex_unlock((void*)(size_t)handle);
}

void krp_sys_mutex_free(int64_t handle) {
    if (handle == 0) return;
    pthread_mutex_destroy((void*)(size_t)handle);
    krp_free((void*)(size_t)handle);
}

int64_t krp_sys_atomic_new(int64_t initial) {
    int64_t* slot = (int64_t*)krp_alloc(sizeof(int64_t));
    __atomic_store_n(slot, initial, __ATOMIC_SEQ_CST);
    return (int64_t)(size_t)slot;
}

int64_t krp_sys_atomic_load(int64_t handle) {
    if (handle == 0) return 0;
    return __atomic_load_n((int64_t*)(size_t)handle, __ATOMIC_SEQ_CST);
}

void krp_sys_atomic_store(int64_t handle, int64_t value) {
    if (handle == 0) return;
    __atomic_store_n((int64_t*)(size_t)handle, value, __ATOMIC_SEQ_CST);
}

int64_t krp_sys_atomic_fetch_add(int64_t handle, int64_t delta) {
    if (handle == 0) return 0;
    return __atomic_fetch_add((int64_t*)(size_t)handle, delta, __ATOMIC_SEQ_CST);
}

int64_t krp_sys_atomic_fetch_sub(int64_t handle, int64_t delta) {
    if (handle == 0) return 0;
    return __atomic_fetch_sub((int64_t*)(size_t)handle, delta, __ATOMIC_SEQ_CST);
}

bool krp_sys_atomic_cas(int64_t handle, int64_t expected, int64_t desired) {
    if (handle == 0) return false;
    int64_t exp = expected;
    return __atomic_compare_exchange_n(
        (int64_t*)(size_t)handle,
        &exp,
        desired,
        false,
        __ATOMIC_SEQ_CST,
        __ATOMIC_SEQ_CST
    );
}

void krp_sys_atomic_free(int64_t handle) {
    if (handle == 0) return;
    krp_free((void*)(size_t)handle);
}

typedef struct KrpChanNode {
    int64_t int_val;
    KrpString str_val;
    struct KrpChanNode* next;
} KrpChanNode;

typedef struct {
    KrpOsMutex mu;
    KrpOsCond cv;
    KrpChanNode* head;
    KrpChanNode* tail;
    int64_t len;
    bool closed;
} KrpChannel;

int64_t krp_sys_chan_new(void) {
    KrpChannel* ch = (KrpChannel*)krp_alloc(sizeof(KrpChannel));
    krp_memset(ch, 0, sizeof(KrpChannel));
    pthread_mutex_init(&ch->mu, NULL);
    pthread_cond_init(&ch->cv, NULL);
    return (int64_t)(size_t)ch;
}

bool krp_sys_chan_send_int(int64_t handle, int64_t value) {
    if (handle == 0) return false;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    if (ch->closed) {
        pthread_mutex_unlock(&ch->mu);
        return false;
    }
    KrpChanNode* n = (KrpChanNode*)krp_alloc(sizeof(KrpChanNode));
    n->int_val = value;
    n->str_val = (KrpString){ NULL, 0, 0 };
    n->next = NULL;
    if (ch->tail) ch->tail->next = n;
    else ch->head = n;
    ch->tail = n;
    ch->len++;
    pthread_cond_signal(&ch->cv);
    pthread_mutex_unlock(&ch->mu);
    return true;
}

bool krp_sys_chan_recv_int_raw(int64_t handle, int64_t* out_val) {
    if (handle == 0) return false;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    while (!ch->head && !ch->closed) {
        pthread_cond_wait(&ch->cv, &ch->mu);
    }
    if (!ch->head) {
        pthread_mutex_unlock(&ch->mu);
        return false;
    }
    KrpChanNode* n = ch->head;
    ch->head = n->next;
    if (!ch->head) ch->tail = NULL;
    ch->len--;
    *out_val = n->int_val;
    krp_free(n);
    pthread_mutex_unlock(&ch->mu);
    return true;
}

bool krp_sys_chan_try_recv_int_raw(int64_t handle, int64_t* out_val) {
    if (handle == 0) return false;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    if (!ch->head) {
        pthread_mutex_unlock(&ch->mu);
        return false;
    }
    KrpChanNode* n = ch->head;
    ch->head = n->next;
    if (!ch->head) ch->tail = NULL;
    ch->len--;
    *out_val = n->int_val;
    krp_free(n);
    pthread_mutex_unlock(&ch->mu);
    return true;
}

bool krp_sys_chan_send_str(int64_t handle, KrpString value) {
    if (handle == 0) return false;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    if (ch->closed) {
        pthread_mutex_unlock(&ch->mu);
        return false;
    }
    char* copy = (char*)krp_alloc(value.len + 1);
    if (value.len > 0) krp_memcpy(copy, value.data, value.len);
    copy[value.len] = '\0';
    KrpChanNode* n = (KrpChanNode*)krp_alloc(sizeof(KrpChanNode));
    n->int_val = 0;
    n->str_val = (KrpString){ copy, value.len, value.len + 1 };
    n->next = NULL;
    if (ch->tail) ch->tail->next = n;
    else ch->head = n;
    ch->tail = n;
    ch->len++;
    pthread_cond_signal(&ch->cv);
    pthread_mutex_unlock(&ch->mu);
    return true;
}

bool krp_sys_chan_recv_str_raw(int64_t handle, KrpString* out_val) {
    if (handle == 0) return false;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    while (!ch->head && !ch->closed) {
        pthread_cond_wait(&ch->cv, &ch->mu);
    }
    if (!ch->head) {
        pthread_mutex_unlock(&ch->mu);
        return false;
    }
    KrpChanNode* n = ch->head;
    ch->head = n->next;
    if (!ch->head) ch->tail = NULL;
    ch->len--;
    *out_val = n->str_val;
    krp_free(n);
    pthread_mutex_unlock(&ch->mu);
    return true;
}

bool krp_sys_chan_try_recv_str_raw(int64_t handle, KrpString* out_val) {
    if (handle == 0) return false;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    if (!ch->head) {
        pthread_mutex_unlock(&ch->mu);
        return false;
    }
    KrpChanNode* n = ch->head;
    ch->head = n->next;
    if (!ch->head) ch->tail = NULL;
    ch->len--;
    *out_val = n->str_val;
    krp_free(n);
    pthread_mutex_unlock(&ch->mu);
    return true;
}

void krp_sys_chan_close(int64_t handle) {
    if (handle == 0) return;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    ch->closed = true;
    pthread_cond_broadcast(&ch->cv);
    pthread_mutex_unlock(&ch->mu);
}

int64_t krp_sys_chan_len(int64_t handle) {
    if (handle == 0) return 0;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    pthread_mutex_lock(&ch->mu);
    int64_t l = ch->len;
    pthread_mutex_unlock(&ch->mu);
    return l;
}

void krp_sys_chan_free(int64_t handle) {
    if (handle == 0) return;
    KrpChannel* ch = (KrpChannel*)(size_t)handle;
    while (ch->head) {
        KrpChanNode* n = ch->head;
        ch->head = n->next;
        krp_free(n);
    }
    pthread_cond_destroy(&ch->cv);
    pthread_mutex_destroy(&ch->mu);
    krp_free(ch);
}
