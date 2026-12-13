typedef unsigned char uint8_t;
typedef int int32_t;
typedef unsigned int uint32_t;
typedef long long int64_t;
typedef unsigned long size_t;
typedef long ssize_t;
typedef _Bool bool;
#define true 1
#define false 0
#define NULL ((void*)0)

typedef struct { const char* data; size_t len; size_t cap; } KrpString;

extern void* krp_alloc(size_t size);
extern void* krp_realloc(void* ptr, size_t new_size);
extern void krp_free(void* ptr);
extern void* krp_memcpy(void* dst, const void* src, size_t n);
extern size_t krp_strlen(const char* s);
extern KrpString krp_str_lit(const char* s);
extern char* krp_str_cstr(KrpString s);
extern void krp_str_push(KrpString* s, KrpString add);

#if defined(__APPLE__)
#define KRP_O_RDONLY 0
#define KRP_O_WRONLY 1
#define KRP_O_CREAT 0x0200
#define KRP_O_TRUNC 0x0400
#define KRP_O_APPEND 0x0008
#define KRP_CLOCK_MONOTONIC 6
#else
#define KRP_O_RDONLY 0
#define KRP_O_WRONLY 1
#define KRP_O_CREAT 0x0040
#define KRP_O_TRUNC 0x0200
#define KRP_O_APPEND 0x0400
#define KRP_CLOCK_MONOTONIC 1
#endif

typedef struct { long tv_sec; long tv_nsec; } KrpTimespec;

extern int open(const char* path, int flags, ...);
extern ssize_t read(int fd, void* buf, size_t count);
extern ssize_t write(int fd, const void* buf, size_t count);
extern int close(int fd);
extern int64_t lseek(int fd, int64_t offset, int whence);
extern int unlink(const char* path);
extern int rename(const char* oldp, const char* newp);
extern int mkdir(const char* path, uint32_t mode);
extern int rmdir(const char* path);
extern void* opendir(const char* name);
extern void* readdir(void* dirp);
extern int closedir(void* dirp);
extern char* getcwd(char* buf, size_t size);
extern char* getenv(const char* name);
extern int setenv(const char* name, const char* value, int overwrite);
extern int unsetenv(const char* name);
extern long time(long* t);
extern int clock_gettime(int clk_id, KrpTimespec* tp);
extern int nanosleep(const KrpTimespec* req, KrpTimespec* rem);
extern int pipe(int fds[2]);
extern int fork(void);
extern int dup2(int oldfd, int newfd);
extern int execl(const char* path, const char* arg, ...);
extern int waitpid(int pid, int* status, int options);
extern void _exit(int status);

static void krp_write_all(int fd, const char* data, size_t len) {
    size_t off = 0;
    while (off < len) {
        ssize_t n = write(fd, data + off, len - off);
        if (n <= 0) break;
        off += (size_t)n;
    }
}

void krp_sys_write_stdout(KrpString s) {
    if (s.len > 0) krp_write_all(1, s.data, s.len);
}

void krp_sys_write_stderr(KrpString s) {
    if (s.len > 0) krp_write_all(2, s.data, s.len);
}

void krp_sys_flush_stdout(void) {}

KrpString krp_sys_read_line(void) {
    size_t cap = 128, len = 0;
    char* buf = (char*)krp_alloc(cap);
    char ch = 0;
    while (read(0, &ch, 1) == 1 && ch != '\n') {
        if (len + 1 >= cap) { cap *= 2; buf = (char*)krp_realloc(buf, cap); }
        buf[len++] = ch;
    }
    if (len > 0 && buf[len - 1] == '\r') len--;
    buf[len] = '\0';
    return (KrpString){ buf, len, cap };
}

bool krp_sys_file_exists(KrpString path) {
    char* p = krp_str_cstr(path);
    int fd = open(p, KRP_O_RDONLY);
    krp_free(p);
    if (fd < 0) return false;
    close(fd);
    return true;
}

bool krp_sys_write_file(KrpString path, KrpString content) {
    char* p = krp_str_cstr(path);
    int fd = open(p, KRP_O_WRONLY | KRP_O_CREAT | KRP_O_TRUNC, 0644);
    krp_free(p);
    if (fd < 0) return false;
    size_t off = 0;
    while (off < content.len) {
        ssize_t n = write(fd, content.data + off, content.len - off);
        if (n <= 0) { close(fd); return false; }
        off += (size_t)n;
    }
    close(fd);
    return true;
}

bool krp_sys_append_file(KrpString path, KrpString content) {
    char* p = krp_str_cstr(path);
    int fd = open(p, KRP_O_WRONLY | KRP_O_CREAT | KRP_O_APPEND, 0644);
    krp_free(p);
    if (fd < 0) return false;
    size_t off = 0;
    while (off < content.len) {
        ssize_t n = write(fd, content.data + off, content.len - off);
        if (n <= 0) { close(fd); return false; }
        off += (size_t)n;
    }
    close(fd);
    return true;
}

bool krp_sys_delete_file(KrpString path) {
    char* p = krp_str_cstr(path);
    int rc = unlink(p);
    krp_free(p);
    return rc == 0;
}

bool krp_sys_rename_file(KrpString from, KrpString to) {
    char* a = krp_str_cstr(from);
    char* b = krp_str_cstr(to);
    int rc = rename(a, b);
    krp_free(a);
    krp_free(b);
    return rc == 0;
}

bool krp_sys_file_size_raw(KrpString path, int64_t* out_size) {
    char* p = krp_str_cstr(path);
    int fd = open(p, KRP_O_RDONLY);
    krp_free(p);
    if (fd < 0) return false;
    int64_t sz = lseek(fd, 0, 2);
    close(fd);
    if (sz < 0) return false;
    *out_size = sz;
    return true;
}

bool krp_sys_read_file_raw(KrpString path, KrpString* out_str) {
    char* p = krp_str_cstr(path);
    int fd = open(p, KRP_O_RDONLY);
    krp_free(p);
    if (fd < 0) return false;
    int64_t sz = lseek(fd, 0, 2);
    if (sz < 0) { close(fd); return false; }
    lseek(fd, 0, 0);
    char* buf = (char*)krp_alloc((size_t)sz + 1);
    size_t off = 0;
    while (off < (size_t)sz) {
        ssize_t n = read(fd, buf + off, (size_t)sz - off);
        if (n <= 0) break;
        off += (size_t)n;
    }
    close(fd);
    buf[off] = '\0';
    *out_str = (KrpString){ buf, off, (size_t)sz + 1 };
    return true;
}

bool krp_sys_read_bytes_raw(KrpString path, uint8_t** out_data, size_t* out_len, size_t* out_cap) {
    char* p = krp_str_cstr(path);
    int fd = open(p, KRP_O_RDONLY);
    krp_free(p);
    if (fd < 0) return false;
    int64_t sz = lseek(fd, 0, 2);
    if (sz < 0) { close(fd); return false; }
    lseek(fd, 0, 0);
    size_t cap = sz > 0 ? (size_t)sz : 1;
    uint8_t* buf = (uint8_t*)krp_alloc(cap);
    size_t off = 0;
    while (off < (size_t)sz) {
        ssize_t n = read(fd, buf + off, (size_t)sz - off);
        if (n <= 0) break;
        off += (size_t)n;
    }
    close(fd);
    *out_data = buf;
    *out_len = off;
    *out_cap = cap;
    return true;
}

bool krp_sys_write_bytes(KrpString path, const uint8_t* data, size_t len) {
    char* p = krp_str_cstr(path);
    int fd = open(p, KRP_O_WRONLY | KRP_O_CREAT | KRP_O_TRUNC, 0644);
    krp_free(p);
    if (fd < 0) return false;
    size_t off = 0;
    while (off < len) {
        ssize_t n = write(fd, data + off, len - off);
        if (n <= 0) { close(fd); return false; }
        off += (size_t)n;
    }
    close(fd);
    return true;
}

bool krp_sys_dir_exists(KrpString path) {
    char* p = krp_str_cstr(path);
    void* d = opendir(p);
    krp_free(p);
    if (!d) return false;
    closedir(d);
    return true;
}

bool krp_sys_create_dir(KrpString path) {
    char* p = krp_str_cstr(path);
    int rc = mkdir(p, 0755);
    krp_free(p);
    return rc == 0;
}

bool krp_sys_remove_dir(KrpString path) {
    char* p = krp_str_cstr(path);
    int rc = rmdir(p);
    krp_free(p);
    return rc == 0;
}

static void* krp_dir_handles[64];

int64_t krp_sys_dir_open(KrpString path) {
    char* p = krp_str_cstr(path);
    void* d = opendir(p);
    krp_free(p);
    if (!d) return -1;
    for (int i = 0; i < 64; i++) {
        if (krp_dir_handles[i] == NULL) {
            krp_dir_handles[i] = d;
            return (int64_t)i;
        }
    }
    closedir(d);
    return -1;
}

bool krp_sys_dir_next_raw(int64_t handle, KrpString* out_str) {
    if (handle < 0 || handle >= 64 || krp_dir_handles[handle] == NULL) return false;
    uint8_t* ent = (uint8_t*)readdir(krp_dir_handles[handle]);
    if (!ent) return false;
#if defined(__APPLE__)
    const char* name = (const char*)(ent + 21);
#else
    const char* name = (const char*)(ent + 19);
#endif
    size_t len = krp_strlen(name);
    char* buf = (char*)krp_alloc(len + 1);
    krp_memcpy(buf, name, len + 1);
    *out_str = (KrpString){ buf, len, len + 1 };
    return true;
}

void krp_sys_dir_close(int64_t handle) {
    if (handle < 0 || handle >= 64 || krp_dir_handles[handle] == NULL) return;
    closedir(krp_dir_handles[handle]);
    krp_dir_handles[handle] = NULL;
}

static int krp_saved_argc = 0;
static char** krp_saved_argv = NULL;

void krp_sys_init_args(int argc, char** argv) {
    krp_saved_argc = argc;
    krp_saved_argv = argv;
}

int64_t krp_sys_arg_count(void) {
    return (int64_t)krp_saved_argc;
}

bool krp_sys_arg_at_raw(int64_t index, KrpString* out_str) {
    if (index < 0 || index >= (int64_t)krp_saved_argc || !krp_saved_argv) return false;
    *out_str = krp_str_lit(krp_saved_argv[index]);
    return true;
}

KrpString krp_sys_current_dir(void) {
    char buf[4096];
    if (!getcwd(buf, sizeof(buf))) return krp_str_lit("");
    size_t len = krp_strlen(buf);
    char* out = (char*)krp_alloc(len + 1);
    krp_memcpy(out, buf, len + 1);
    return (KrpString){ out, len, len + 1 };
}

KrpString krp_sys_temp_dir(void) {
    const char* t = getenv("TMPDIR");
    if (!t || !t[0]) t = getenv("TEMP");
    if (!t || !t[0]) t = getenv("TMP");
    if (!t || !t[0]) t = "/tmp";
    return krp_str_lit(t);
}

KrpString krp_sys_os_name(void) {
#if defined(__APPLE__)
    return krp_str_lit("macos");
#elif defined(_WIN32)
    return krp_str_lit("windows");
#elif defined(__linux__)
    return krp_str_lit("linux");
#else
    return krp_str_lit("unknown");
#endif
}

bool krp_sys_env_get_raw(KrpString key, KrpString* out_str) {
    char* k = krp_str_cstr(key);
    const char* v = getenv(k);
    krp_free(k);
    if (!v) return false;
    *out_str = krp_str_lit(v);
    return true;
}

bool krp_sys_env_set(KrpString key, KrpString value) {
    char* k = krp_str_cstr(key);
    char* v = krp_str_cstr(value);
    int rc = setenv(k, v, 1);
    krp_free(k);
    krp_free(v);
    return rc == 0;
}

bool krp_sys_env_remove(KrpString key) {
    char* k = krp_str_cstr(key);
    int rc = unsetenv(k);
    krp_free(k);
    return rc == 0;
}

int64_t krp_sys_now_millis(void) {
    return (int64_t)time(NULL) * 1000LL;
}

int64_t krp_sys_monotonic_millis(void) {
    KrpTimespec ts;
    if (clock_gettime(KRP_CLOCK_MONOTONIC, &ts) != 0) return 0;
    return (int64_t)ts.tv_sec * 1000LL + (int64_t)(ts.tv_nsec / 1000000L);
}

void krp_sys_sleep_millis(int64_t ms) {
    if (ms <= 0) return;
    KrpTimespec ts;
    ts.tv_sec = (long)(ms / 1000LL);
    ts.tv_nsec = (long)((ms % 1000LL) * 1000000LL);
    nanosleep(&ts, NULL);
}

int64_t krp_sys_exec_status(KrpString cmd) {
    char* c = krp_str_cstr(cmd);
    int pid = fork();
    if (pid < 0) { krp_free(c); return -1; }
    if (pid == 0) {
        execl("/bin/sh", "sh", "-c", c, (void*)0);
        _exit(127);
    }
    krp_free(c);
    int st = 0;
    if (waitpid(pid, &st, 0) < 0) return -1;
    return (int64_t)((st >> 8) & 0xff);
}

bool krp_sys_exec_output_raw(KrpString cmd, KrpString* out_str) {
    int fds[2];
    if (pipe(fds) != 0) return false;
    char* c = krp_str_cstr(cmd);
    int pid = fork();
    if (pid < 0) {
        krp_free(c);
        close(fds[0]);
        close(fds[1]);
        return false;
    }
    if (pid == 0) {
        close(fds[0]);
        dup2(fds[1], 1);
        close(fds[1]);
        execl("/bin/sh", "sh", "-c", c, (void*)0);
        _exit(127);
    }
    krp_free(c);
    close(fds[1]);
    KrpString acc = krp_str_lit("");
    char chunk[512];
    ssize_t n;
    while ((n = read(fds[0], chunk, sizeof(chunk))) > 0) {
        krp_str_push(&acc, (KrpString){ chunk, (size_t)n, 0 });
    }
    close(fds[0]);
    int st = 0;
    waitpid(pid, &st, 0);
    *out_str = acc;
    return true;
}

void krp_sys_exit(int64_t code) {
    _exit((int)code);
}
