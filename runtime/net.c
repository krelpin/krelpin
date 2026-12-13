typedef unsigned char uint8_t;
typedef unsigned short uint16_t;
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
extern void krp_free(void* ptr);
extern void* krp_memset(void* dst, int val, size_t n);
extern int close(int fd);

#if defined(__APPLE__)
#define KRP_SOL_SOCKET 0xffff
#define KRP_SO_REUSEADDR 0x0004
#define KRP_F_GETFL 3
#define KRP_F_SETFL 4
#define KRP_O_NONBLOCK 0x0004
typedef struct {
    uint8_t sin_len;
    uint8_t sin_family;
    uint16_t sin_port;
    uint32_t sin_addr;
    uint8_t sin_zero[8];
} KrpSockAddrIn;
#else
#define KRP_SOL_SOCKET 1
#define KRP_SO_REUSEADDR 2
#define KRP_F_GETFL 3
#define KRP_F_SETFL 4
#define KRP_O_NONBLOCK 0x0800
typedef struct {
    uint16_t sin_family;
    uint16_t sin_port;
    uint32_t sin_addr;
    uint8_t sin_zero[8];
} KrpSockAddrIn;
#endif

extern int fcntl(int fd, int cmd, ...);

extern int socket(int domain, int type, int protocol);
extern int setsockopt(int fd, int level, int optname, const void* optval, uint32_t optlen);
extern int bind(int fd, const void* addr, uint32_t addrlen);
extern int listen(int fd, int backlog);
extern int accept(int fd, void* addr, uint32_t* addrlen);
extern int connect(int fd, const void* addr, uint32_t addrlen);
extern ssize_t send(int fd, const void* buf, size_t len, int flags);
extern ssize_t recv(int fd, void* buf, size_t len, int flags);
extern ssize_t sendto(int fd, const void* buf, size_t len, int flags, const void* addr, uint32_t addrlen);
extern ssize_t recvfrom(int fd, void* buf, size_t len, int flags, void* addr, uint32_t* addrlen);
extern int getsockname(int fd, void* addr, uint32_t* addrlen);

static uint16_t krp_htons(uint16_t v) {
    return (uint16_t)((v >> 8) | (v << 8));
}

static bool krp_parse_ipv4(KrpString host, uint32_t* out_be) {
    if (host.len == 9 && host.data[0] == 'l' && host.data[1] == 'o' && host.data[2] == 'c'
        && host.data[3] == 'a' && host.data[4] == 'l' && host.data[5] == 'h'
        && host.data[6] == 'o' && host.data[7] == 's' && host.data[8] == 't') {
        uint8_t b[4] = { 127, 0, 0, 1 };
        *out_be = (uint32_t)b[0] | ((uint32_t)b[1] << 8) | ((uint32_t)b[2] << 16) | ((uint32_t)b[3] << 24);
        return true;
    }
    uint8_t octets[4];
    int part = 0;
    size_t i = 0;
    while (part < 4) {
        if (i >= host.len) return false;
        uint32_t acc = 0;
        int digits = 0;
        while (i < host.len && host.data[i] >= '0' && host.data[i] <= '9') {
            acc = acc * 10u + (uint32_t)(host.data[i] - '0');
            if (acc > 255u) return false;
            digits++;
            i++;
        }
        if (digits == 0) return false;
        octets[part++] = (uint8_t)acc;
        if (part < 4) {
            if (i >= host.len || host.data[i] != '.') return false;
            i++;
        }
    }
    if (i != host.len) return false;
    *out_be = (uint32_t)octets[0]
        | ((uint32_t)octets[1] << 8)
        | ((uint32_t)octets[2] << 16)
        | ((uint32_t)octets[3] << 24);
    return true;
}

static bool krp_fill_sockaddr(KrpString host, int64_t port, KrpSockAddrIn* out) {
    krp_memset(out, 0, sizeof(*out));
    uint32_t ip = 0;
    if (!krp_parse_ipv4(host, &ip)) return false;
#if defined(__APPLE__)
    out->sin_len = (uint8_t)sizeof(*out);
    out->sin_family = 2;
#else
    out->sin_family = 2;
#endif
    out->sin_port = krp_htons((uint16_t)port);
    out->sin_addr = ip;
    return true;
}

void krp_sys_socket_close(int64_t fd) {
    if (fd >= 0) close((int)fd);
}

int64_t krp_sys_tcp_bind(KrpString host, int64_t port) {
    KrpSockAddrIn addr;
    if (!krp_fill_sockaddr(host, port, &addr)) return -1;
    int fd = socket(2, 1, 0);
    if (fd < 0) return -1;
    int opt = 1;
    setsockopt(fd, KRP_SOL_SOCKET, KRP_SO_REUSEADDR, &opt, (uint32_t)sizeof(opt));
    if (bind(fd, &addr, (uint32_t)sizeof(addr)) != 0 || listen(fd, 128) != 0) {
        close(fd);
        return -1;
    }
    return (int64_t)fd;
}

int64_t krp_sys_tcp_accept(int64_t listener_fd) {
    if (listener_fd < 0) return -1;
    int cfd = accept((int)listener_fd, NULL, NULL);
    return cfd < 0 ? -1 : (int64_t)cfd;
}

int64_t krp_sys_tcp_connect(KrpString host, int64_t port) {
    KrpSockAddrIn addr;
    if (!krp_fill_sockaddr(host, port, &addr)) return -1;
    int fd = socket(2, 1, 0);
    if (fd < 0) return -1;
    if (connect(fd, &addr, (uint32_t)sizeof(addr)) != 0) {
        close(fd);
        return -1;
    }
    return (int64_t)fd;
}

int64_t krp_sys_tcp_write(int64_t fd, KrpString data) {
    if (fd < 0) return -1;
    if (data.len == 0) return 0;
    ssize_t n = send((int)fd, data.data, data.len, 0);
    return n < 0 ? -1 : (int64_t)n;
}

bool krp_sys_tcp_read_raw(int64_t fd, int64_t max_bytes, KrpString* out_str) {
    if (fd < 0 || max_bytes <= 0) return false;
    size_t cap = (size_t)max_bytes + 1;
    char* buf = (char*)krp_alloc(cap);
    ssize_t n = recv((int)fd, buf, (size_t)max_bytes, 0);
    if (n < 0) { krp_free(buf); return false; }
    buf[(size_t)n] = '\0';
    *out_str = (KrpString){ buf, (size_t)n, cap };
    return true;
}

int64_t krp_sys_udp_bind(KrpString host, int64_t port) {
    KrpSockAddrIn addr;
    if (!krp_fill_sockaddr(host, port, &addr)) return -1;
    int fd = socket(2, 2, 0);
    if (fd < 0) return -1;
    if (bind(fd, &addr, (uint32_t)sizeof(addr)) != 0) {
        close(fd);
        return -1;
    }
    return (int64_t)fd;
}

int64_t krp_sys_udp_send_to(int64_t fd, KrpString host, int64_t port, KrpString data) {
    if (fd < 0) return -1;
    KrpSockAddrIn addr;
    if (!krp_fill_sockaddr(host, port, &addr)) return -1;
    ssize_t n = sendto((int)fd, data.data, data.len, 0, &addr, (uint32_t)sizeof(addr));
    return n < 0 ? -1 : (int64_t)n;
}

bool krp_sys_udp_recv_raw(int64_t fd, int64_t max_bytes, KrpString* out_str) {
    if (fd < 0 || max_bytes <= 0) return false;
    size_t cap = (size_t)max_bytes + 1;
    char* buf = (char*)krp_alloc(cap);
    ssize_t n = recvfrom((int)fd, buf, (size_t)max_bytes, 0, NULL, NULL);
    if (n < 0) { krp_free(buf); return false; }
    buf[(size_t)n] = '\0';
    *out_str = (KrpString){ buf, (size_t)n, cap };
    return true;
}

int64_t krp_sys_socket_local_port(int64_t fd) {
    if (fd < 0) return -1;
    KrpSockAddrIn addr;
    uint32_t len = (uint32_t)sizeof(addr);
    krp_memset(&addr, 0, sizeof(addr));
    if (getsockname((int)fd, &addr, &len) != 0) return -1;
    return (int64_t)krp_htons(addr.sin_port);
}

bool krp_sys_socket_set_nonblocking(int64_t fd, bool enabled) {
    if (fd < 0) return false;
    int flags = fcntl((int)fd, KRP_F_GETFL, 0);
    if (flags < 0) return false;
    if (enabled) flags |= KRP_O_NONBLOCK;
    else flags &= ~KRP_O_NONBLOCK;
    return fcntl((int)fd, KRP_F_SETFL, flags) == 0;
}

int64_t krp_sys_tcp_write_bytes(int64_t fd, const uint8_t* data, size_t len) {
    if (fd < 0) return -1;
    if (len == 0) return 0;
    ssize_t n = send((int)fd, data, len, 0);
    return n < 0 ? -1 : (int64_t)n;
}

bool krp_sys_tcp_read_bytes_raw(int64_t fd, int64_t max_bytes, uint8_t** out_data, size_t* out_len, size_t* out_cap) {
    if (fd < 0 || max_bytes <= 0) return false;
    size_t cap = (size_t)max_bytes;
    uint8_t* buf = (uint8_t*)krp_alloc(cap);
    ssize_t n = recv((int)fd, buf, cap, 0);
    if (n < 0) { krp_free(buf); return false; }
    *out_data = buf;
    *out_len = (size_t)n;
    *out_cap = cap;
    return true;
}

int64_t krp_sys_udp_send_bytes_to(int64_t fd, KrpString host, int64_t port, const uint8_t* data, size_t len) {
    if (fd < 0) return -1;
    KrpSockAddrIn addr;
    if (!krp_fill_sockaddr(host, port, &addr)) return -1;
    ssize_t n = sendto((int)fd, data, len, 0, &addr, (uint32_t)sizeof(addr));
    return n < 0 ? -1 : (int64_t)n;
}

bool krp_sys_udp_recv_bytes_raw(int64_t fd, int64_t max_bytes, uint8_t** out_data, size_t* out_len, size_t* out_cap) {
    if (fd < 0 || max_bytes <= 0) return false;
    size_t cap = (size_t)max_bytes;
    uint8_t* buf = (uint8_t*)krp_alloc(cap);
    ssize_t n = recvfrom((int)fd, buf, cap, 0, NULL, NULL);
    if (n < 0) { krp_free(buf); return false; }
    *out_data = buf;
    *out_len = (size_t)n;
    *out_cap = cap;
    return true;
}
