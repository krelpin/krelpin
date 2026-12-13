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
extern void* krp_memcpy(void* dst, const void* src, size_t n);
extern KrpString krp_str_lit(const char* s);

extern double fabs(double x);
extern double floor(double x);
extern double ceil(double x);
extern double round(double x);
extern double sqrt(double x);
extern double pow(double x, double y);
extern double sin(double x);
extern double cos(double x);
extern double tan(double x);
extern double atan2(double y, double x);
extern double log(double x);
extern double log10(double x);
extern double exp(double x);
extern double fmod(double x, double y);

static uint64_t krp_f64_bits(double v) {
    uint64_t u = 0;
    krp_memcpy(&u, &v, sizeof(u));
    return u;
}

bool krp_f64_isnan(double x) {
    return x != x;
}

bool krp_f64_isinf(double x) {
    uint64_t u = krp_f64_bits(x);
    return (u & 0x7fffffffffffffffULL) == 0x7ff0000000000000ULL;
}

double krp_f64_abs(double x) { return fabs(x); }
double krp_f64_floor(double x) { return floor(x); }
double krp_f64_ceil(double x) { return ceil(x); }
double krp_f64_round(double x) { return round(x); }
double krp_f64_sqrt(double x) { return sqrt(x); }
double krp_f64_pow(double x, double y) { return pow(x, y); }
double krp_f64_sin(double x) { return sin(x); }
double krp_f64_cos(double x) { return cos(x); }
double krp_f64_tan(double x) { return tan(x); }
double krp_f64_atan2(double y, double x) { return atan2(y, x); }
double krp_f64_log(double x) { return log(x); }
double krp_f64_log10(double x) { return log10(x); }
double krp_f64_exp(double x) { return exp(x); }
double krp_f64_fmod(double x, double y) { return fmod(x, y); }

KrpString krp_double_to_str(double v) {
    if (krp_f64_isnan(v)) return krp_str_lit("NaN");
    if (krp_f64_isinf(v)) return v < 0.0 ? krp_str_lit("-Infinity") : krp_str_lit("Infinity");

    char buf[128];
    size_t pos = 0;
    if (v < 0.0) {
        buf[pos++] = '-';
        v = -v;
    }

    if (v >= 1e15 || (v > 0.0 && v < 1e-6)) {
        int exp10 = 0;
        double m = v;
        while (m >= 10.0) { m /= 10.0; exp10++; }
        while (m < 1.0 && m > 0.0) { m *= 10.0; exp10--; }
        int64_t scaled = (int64_t)(m * 1000000.0 + 0.5);
        if (scaled >= 10000000LL) { scaled /= 10; exp10++; }
        int64_t ip = scaled / 1000000LL;
        int64_t fp = scaled % 1000000LL;
        buf[pos++] = (char)('0' + ip);
        if (fp > 0) {
            buf[pos++] = '.';
            char fbuf[8];
            for (int i = 5; i >= 0; i--) {
                fbuf[i] = (char)('0' + (fp % 10));
                fp /= 10;
            }
            int flen = 6;
            while (flen > 1 && fbuf[flen - 1] == '0') flen--;
            for (int i = 0; i < flen; i++) buf[pos++] = fbuf[i];
        }
        buf[pos++] = 'e';
        if (exp10 < 0) {
            buf[pos++] = '-';
            exp10 = -exp10;
        }
        char ebuf[16];
        int elen = 0;
        if (exp10 == 0) {
            ebuf[elen++] = '0';
        } else {
            while (exp10 > 0) { ebuf[elen++] = (char)('0' + (exp10 % 10)); exp10 /= 10; }
        }
        for (int i = elen - 1; i >= 0; i--) buf[pos++] = ebuf[i];
    } else {
        uint64_t ip = (uint64_t)v;
        double rem = v - (double)ip;
        uint64_t fp = (uint64_t)(rem * 1000000.0 + 0.5);
        if (fp >= 1000000ULL) {
            ip += 1ULL;
            fp -= 1000000ULL;
        }
        char ibuf[32];
        int ilen = 0;
        if (ip == 0) {
            ibuf[ilen++] = '0';
        } else {
            while (ip > 0) {
                ibuf[ilen++] = (char)('0' + (ip % 10ULL));
                ip /= 10ULL;
            }
        }
        for (int i = ilen - 1; i >= 0; i--) buf[pos++] = ibuf[i];
        buf[pos++] = '.';
        char fbuf[8];
        for (int i = 5; i >= 0; i--) {
            fbuf[i] = (char)('0' + (fp % 10ULL));
            fp /= 10ULL;
        }
        int flen = 6;
        while (flen > 1 && fbuf[flen - 1] == '0') flen--;
        for (int i = 0; i < flen; i++) buf[pos++] = fbuf[i];
    }

    char* out = (char*)krp_alloc(pos + 1);
    krp_memcpy(out, buf, pos);
    out[pos] = '\0';
    return (KrpString){ out, pos, pos + 1 };
}

bool krp_sys_parse_double_raw(KrpString s, double* out_val) {
    size_t i = 0, end = s.len;
    while (i < end && (s.data[i] == ' ' || s.data[i] == '\t' || s.data[i] == '\r' || s.data[i] == '\n')) i++;
    while (end > i && (s.data[end - 1] == ' ' || s.data[end - 1] == '\t' || s.data[end - 1] == '\r' || s.data[end - 1] == '\n')) end--;
    if (i >= end) return false;

    bool neg = false;
    if (s.data[i] == '-') { neg = true; i++; }
    else if (s.data[i] == '+') { i++; }
    if (i >= end) return false;

    double val = 0.0;
    bool has_digits = false;
    while (i < end && s.data[i] >= '0' && s.data[i] <= '9') {
        val = val * 10.0 + (double)(s.data[i] - '0');
        has_digits = true;
        i++;
    }
    if (i < end && s.data[i] == '.') {
        i++;
        double place = 0.1;
        while (i < end && s.data[i] >= '0' && s.data[i] <= '9') {
            val += (double)(s.data[i] - '0') * place;
            place *= 0.1;
            has_digits = true;
            i++;
        }
    }
    if (!has_digits) return false;
    if (i < end && (s.data[i] == 'e' || s.data[i] == 'E')) {
        i++;
        bool eneg = false;
        if (i < end && s.data[i] == '-') { eneg = true; i++; }
        else if (i < end && s.data[i] == '+') { i++; }
        if (i >= end || s.data[i] < '0' || s.data[i] > '9') return false;
        int exp_v = 0;
        while (i < end && s.data[i] >= '0' && s.data[i] <= '9') {
            if (exp_v < 1000) exp_v = exp_v * 10 + (int)(s.data[i] - '0');
            i++;
        }
        double scale = pow(10.0, eneg ? (double)(-exp_v) : (double)exp_v);
        val *= scale;
    }
    if (i != end) return false;
    *out_val = neg ? -val : val;
    return true;
}
