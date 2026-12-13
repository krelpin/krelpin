typedef unsigned char uint8_t;
typedef unsigned int uint32_t;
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
extern void* krp_memcpy(void* dst, const void* src, size_t n);
extern int krp_memcmp(const void* a, const void* b, size_t n);
extern size_t krp_strlen(const char* s);

KrpString krp_str_lit(const char* s) {
    return (KrpString){ s, krp_strlen(s), 0 };
}

void krp_str_drop(KrpString* s) {
    if (s && s->cap > 0 && s->data) {
        krp_free((void*)s->data);
        s->data = "";
        s->len = 0;
        s->cap = 0;
    }
}

KrpString krp_str_clone(KrpString s) {
    if (s.cap == 0) return s;
    size_t cap = s.len + 1;
    char* buf = (char*)krp_alloc(cap);
    if (s.len > 0) krp_memcpy(buf, s.data, s.len);
    buf[s.len] = '\0';
    return (KrpString){ buf, s.len, cap };
}

char* krp_str_cstr(KrpString s) {
    char* buf = (char*)krp_alloc(s.len + 1);
    if (s.len > 0) krp_memcpy(buf, s.data, s.len);
    buf[s.len] = '\0';
    return buf;
}

void krp_str_reserve(KrpString* s, int64_t additional) {
    if (additional <= 0) return;
    size_t needed = s->len + (size_t)additional + 1;
    if (s->cap >= needed) return;
    size_t next_cap = s->cap == 0 ? 32 : s->cap * 2;
    while (next_cap < needed) next_cap *= 2;
    if (s->cap == 0) {
        char* buf = (char*)krp_alloc(next_cap);
        if (s->len > 0) krp_memcpy(buf, s->data, s->len);
        buf[s->len] = '\0';
        s->data = buf;
    } else {
        s->data = (char*)krp_realloc((void*)s->data, next_cap);
    }
    s->cap = next_cap;
}

void krp_str_push(KrpString* s, KrpString add) {
    if (add.len == 0) return;
    krp_str_reserve(s, (int64_t)add.len);
    char* dst = (char*)s->data;
    krp_memcpy(dst + s->len, add.data, add.len);
    s->len += add.len;
    dst[s->len] = '\0';
}

static size_t krp_fmt_i64(int64_t v, char* out) {
    char rev[32];
    size_t n = 0;
    uint64_t u;
    bool neg = v < 0;
    if (neg) {
        u = (uint64_t)(-(v + 1)) + 1u;
    } else {
        u = (uint64_t)v;
    }
    if (u == 0) {
        rev[n++] = '0';
    } else {
        while (u > 0) {
            rev[n++] = (char)('0' + (u % 10u));
            u /= 10u;
        }
    }
    size_t pos = 0;
    if (neg) out[pos++] = '-';
    while (n > 0) out[pos++] = rev[--n];
    out[pos] = '\0';
    return pos;
}

void krp_str_push_int(KrpString* s, int64_t v) {
    char tmp[32];
    size_t n = krp_fmt_i64(v, tmp);
    krp_str_push(s, (KrpString){ tmp, n, 0 });
}

void krp_str_push_byte(KrpString* s, int64_t b) {
    krp_str_reserve(s, 1);
    char* dst = (char*)s->data;
    dst[s->len++] = (char)(uint8_t)(b & 0xff);
    dst[s->len] = '\0';
}

void krp_str_push_line(KrpString* s, KrpString add) {
    krp_str_reserve(s, (int64_t)(add.len + 1));
    char* dst = (char*)s->data;
    if (add.len > 0) {
        krp_memcpy(dst + s->len, add.data, add.len);
        s->len += add.len;
    }
    dst[s->len++] = '\n';
    dst[s->len] = '\0';
}

void krp_str_clear(KrpString* s) {
    if (s->cap > 0) {
        ((char*)s->data)[0] = '\0';
        s->len = 0;
    } else {
        s->data = "";
        s->len = 0;
    }
}

KrpString krp_str_concat(KrpString a, KrpString b) {
    size_t t = a.len + b.len;
    size_t cap = t + 1;
    char* buf = (char*)krp_alloc(cap);
    if (a.len > 0) krp_memcpy(buf, a.data, a.len);
    if (b.len > 0) krp_memcpy(buf + a.len, b.data, b.len);
    buf[t] = '\0';
    return (KrpString){ buf, t, cap };
}

KrpString krp_str_repeat(KrpString s, int64_t times) {
    if (times <= 0 || s.len == 0) return krp_str_lit("");
    size_t n = (size_t)times;
    size_t total = s.len * n;
    size_t cap = total + 1;
    char* buf = (char*)krp_alloc(cap);
    for (size_t i = 0; i < n; i++) krp_memcpy(buf + i * s.len, s.data, s.len);
    buf[total] = '\0';
    return (KrpString){ buf, total, cap };
}

KrpString krp_int_to_str(int64_t v) {
    char* buf = (char*)krp_alloc(32);
    size_t n = krp_fmt_i64(v, buf);
    return (KrpString){ buf, n, 32 };
}

KrpString krp_bool_to_str(bool v) {
    return krp_str_lit(v ? "true" : "false");
}

KrpString krp_char_to_str(uint32_t cp) {
    char* buf = (char*)krp_alloc(5);
    size_t len = 0;
    if (cp <= 0x7Fu) {
        buf[len++] = (char)cp;
    } else if (cp <= 0x7FFu) {
        buf[len++] = (char)(0xC0u | (cp >> 6));
        buf[len++] = (char)(0x80u | (cp & 0x3Fu));
    } else if (cp <= 0xFFFFu) {
        buf[len++] = (char)(0xE0u | (cp >> 12));
        buf[len++] = (char)(0x80u | ((cp >> 6) & 0x3Fu));
        buf[len++] = (char)(0x80u | (cp & 0x3Fu));
    } else if (cp <= 0x10FFFFu) {
        buf[len++] = (char)(0xF0u | (cp >> 18));
        buf[len++] = (char)(0x80u | ((cp >> 12) & 0x3Fu));
        buf[len++] = (char)(0x80u | ((cp >> 6) & 0x3Fu));
        buf[len++] = (char)(0x80u | (cp & 0x3Fu));
    } else {
        buf[len++] = '?';
    }
    buf[len] = '\0';
    return (KrpString){ buf, len, 5 };
}

bool krp_str_eq(KrpString a, KrpString b) {
    return a.len == b.len && krp_memcmp(a.data, b.data, a.len) == 0;
}

bool krp_str_starts_with(KrpString s, KrpString prefix) {
    return prefix.len <= s.len && (prefix.len == 0 || krp_memcmp(s.data, prefix.data, prefix.len) == 0);
}

bool krp_str_ends_with(KrpString s, KrpString suffix) {
    return suffix.len <= s.len && (suffix.len == 0 || krp_memcmp(s.data + (s.len - suffix.len), suffix.data, suffix.len) == 0);
}

bool krp_str_contains(KrpString s, KrpString needle) {
    if (needle.len == 0) return true;
    if (needle.len > s.len) return false;
    for (size_t i = 0; i + needle.len <= s.len; i++) {
        if (krp_memcmp(s.data + i, needle.data, needle.len) == 0) return true;
    }
    return false;
}

KrpString krp_str_trim(KrpString s) {
    size_t start = 0, end = s.len;
    while (start < end && (s.data[start] == ' ' || s.data[start] == '\t' || s.data[start] == '\n' || s.data[start] == '\r')) start++;
    while (end > start && (s.data[end - 1] == ' ' || s.data[end - 1] == '\t' || s.data[end - 1] == '\n' || s.data[end - 1] == '\r')) end--;
    size_t len = end - start, cap = len + 1;
    char* buf = (char*)krp_alloc(cap);
    if (len > 0) krp_memcpy(buf, s.data + start, len);
    buf[len] = '\0';
    return (KrpString){ buf, len, cap };
}

KrpString krp_str_to_upper(KrpString s) {
    size_t cap = s.len + 1;
    char* buf = (char*)krp_alloc(cap);
    for (size_t i = 0; i < s.len; i++) {
        char c = s.data[i];
        buf[i] = (c >= 'a' && c <= 'z') ? (char)(c - 32) : c;
    }
    buf[s.len] = '\0';
    return (KrpString){ buf, s.len, cap };
}

KrpString krp_str_to_lower(KrpString s) {
    size_t cap = s.len + 1;
    char* buf = (char*)krp_alloc(cap);
    for (size_t i = 0; i < s.len; i++) {
        char c = s.data[i];
        buf[i] = (c >= 'A' && c <= 'Z') ? (char)(c + 32) : c;
    }
    buf[s.len] = '\0';
    return (KrpString){ buf, s.len, cap };
}

KrpString krp_str_replace(KrpString s, KrpString from, KrpString to) {
    if (from.len == 0 || from.len > s.len) {
        size_t cap = s.len + 1;
        char* buf = (char*)krp_alloc(cap);
        if (s.len > 0) krp_memcpy(buf, s.data, s.len);
        buf[s.len] = '\0';
        return (KrpString){ buf, s.len, cap };
    }
    KrpString out = krp_str_lit("");
    size_t i = 0;
    while (i < s.len) {
        if (i + from.len <= s.len && krp_memcmp(s.data + i, from.data, from.len) == 0) {
            krp_str_push(&out, to);
            i += from.len;
        } else {
            krp_str_push(&out, (KrpString){ s.data + i, 1, 0 });
            i++;
        }
    }
    return out;
}

bool krp_str_index_of_raw(KrpString s, KrpString needle, int64_t* out_idx) {
    if (needle.len == 0) { *out_idx = 0; return true; }
    if (needle.len > s.len) return false;
    for (size_t i = 0; i + needle.len <= s.len; i++) {
        if (krp_memcmp(s.data + i, needle.data, needle.len) == 0) { *out_idx = (int64_t)i; return true; }
    }
    return false;
}

bool krp_str_last_index_of_raw(KrpString s, KrpString needle, int64_t* out_idx) {
    if (needle.len == 0) { *out_idx = (int64_t)s.len; return true; }
    if (needle.len > s.len) return false;
    for (size_t i = s.len - needle.len + 1; i > 0; i--) {
        size_t pos = i - 1;
        if (krp_memcmp(s.data + pos, needle.data, needle.len) == 0) { *out_idx = (int64_t)pos; return true; }
    }
    return false;
}

KrpString krp_str_slice(KrpString s, int64_t start, int64_t end) {
    if (start < 0) start = 0;
    if (end < start) end = start;
    if ((size_t)start > s.len) start = (int64_t)s.len;
    if ((size_t)end > s.len) end = (int64_t)s.len;
    size_t len = (size_t)(end - start), cap = len + 1;
    char* buf = (char*)krp_alloc(cap);
    if (len > 0) krp_memcpy(buf, s.data + start, len);
    buf[len] = '\0';
    return (KrpString){ buf, len, cap };
}

bool krp_str_byte_at_raw(KrpString s, int64_t index, int64_t* out_byte) {
    if (index < 0 || (size_t)index >= s.len) return false;
    *out_byte = (int64_t)(uint8_t)s.data[index];
    return true;
}

void krp_str_to_bytes_raw(KrpString s, uint8_t** out_data, size_t* out_len, size_t* out_cap) {
    size_t cap = s.len > 0 ? s.len : 1;
    uint8_t* buf = (uint8_t*)krp_alloc(cap);
    if (s.len > 0) krp_memcpy(buf, s.data, s.len);
    *out_data = buf;
    *out_len = s.len;
    *out_cap = cap;
}

KrpString krp_str_from_bytes(const uint8_t* data, size_t len) {
    size_t cap = len + 1;
    char* buf = (char*)krp_alloc(cap);
    if (len > 0) krp_memcpy(buf, data, len);
    buf[len] = '\0';
    return (KrpString){ buf, len, cap };
}

KrpString krp_str_from_cstr(const char* s) {
    if (!s) return krp_str_lit("");
    size_t len = krp_strlen(s);
    size_t cap = len + 1;
    char* buf = (char*)krp_alloc(cap);
    if (len > 0) krp_memcpy(buf, s, len);
    buf[len] = '\0';
    return (KrpString){ buf, len, cap };
}

bool krp_sys_parse_int_raw(KrpString s, int64_t* out_val) {
    size_t start = 0, end = s.len;
    while (start < end && (s.data[start] == ' ' || s.data[start] == '\t' || s.data[start] == '\n' || s.data[start] == '\r')) start++;
    while (end > start && (s.data[end - 1] == ' ' || s.data[end - 1] == '\t' || s.data[end - 1] == '\n' || s.data[end - 1] == '\r')) end--;
    if (start >= end) return false;
    size_t i = start;
    bool neg = false;
    if (s.data[i] == '-') { neg = true; i++; }
    else if (s.data[i] == '+') { i++; }
    if (i >= end) return false;
    uint64_t acc = 0;
    uint64_t limit = neg ? 9223372036854775808ULL : 9223372036854775807ULL;
    while (i < end) {
        char c = s.data[i];
        if (c < '0' || c > '9') return false;
        uint64_t d = (uint64_t)(c - '0');
        if (acc > (limit - d) / 10u) return false;
        acc = acc * 10u + d;
        i++;
    }
    if (neg) {
        if (acc == 9223372036854775808ULL) *out_val = (-9223372036854775807LL - 1LL);
        else *out_val = -(int64_t)acc;
    } else {
        *out_val = (int64_t)acc;
    }
    return true;
}
