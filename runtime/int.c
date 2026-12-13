typedef int int32_t;
typedef long long int64_t;
typedef unsigned long long uint64_t;
typedef _Bool bool;
#define true 1
#define false 0
#define INT32_MAX 2147483647
#define INT32_MIN (-2147483647 - 1)
#define INT64_MAX 9223372036854775807LL
#define INT64_MIN (-9223372036854775807LL - 1LL)

extern void krp_exception(const char* msg);

int32_t krp_div_i32(int32_t a, int32_t b) {
    if (b == 0) krp_exception("ArithmeticException: division by zero");
    if (a == INT32_MIN && b == -1) krp_exception("ArithmeticException: integer overflow in division");
    return a / b;
}

int32_t krp_mod_i32(int32_t a, int32_t b) {
    if (b == 0) krp_exception("ArithmeticException: modulo by zero");
    if (a == INT32_MIN && b == -1) return 0;
    return a % b;
}

int64_t krp_div_i64(int64_t a, int64_t b) {
    if (b == 0) krp_exception("ArithmeticException: division by zero");
    if (a == INT64_MIN && b == -1) krp_exception("ArithmeticException: integer overflow in division");
    return a / b;
}

int64_t krp_mod_i64(int64_t a, int64_t b) {
    if (b == 0) krp_exception("ArithmeticException: modulo by zero");
    if (a == INT64_MIN && b == -1) return 0;
    return a % b;
}

bool krp_i32_checked_add_raw(int32_t a, int32_t b, int32_t* out) {
    int64_t r = (int64_t)a + (int64_t)b;
    if (r > INT32_MAX || r < INT32_MIN) return false;
    *out = (int32_t)r;
    return true;
}

bool krp_i32_checked_sub_raw(int32_t a, int32_t b, int32_t* out) {
    int64_t r = (int64_t)a - (int64_t)b;
    if (r > INT32_MAX || r < INT32_MIN) return false;
    *out = (int32_t)r;
    return true;
}

bool krp_i32_checked_div_raw(int32_t a, int32_t b, int32_t* out) {
    if (b == 0 || (a == INT32_MIN && b == -1)) return false;
    *out = a / b;
    return true;
}

int32_t krp_i32_saturating_add(int32_t a, int32_t b) {
    int64_t r = (int64_t)a + (int64_t)b;
    if (r > INT32_MAX) return INT32_MAX;
    if (r < INT32_MIN) return INT32_MIN;
    return (int32_t)r;
}

int32_t krp_i32_saturating_sub(int32_t a, int32_t b) {
    int64_t r = (int64_t)a - (int64_t)b;
    if (r > INT32_MAX) return INT32_MAX;
    if (r < INT32_MIN) return INT32_MIN;
    return (int32_t)r;
}

int64_t krp_int_abs(int64_t x) { return x < 0 ? -x : x; }

int64_t krp_int_signum(int64_t x) { return x < 0 ? -1 : (x > 0 ? 1 : 0); }

bool krp_int_checked_add_raw(int64_t a, int64_t b, int64_t* out) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) return false;
    *out = a + b;
    return true;
}

bool krp_int_checked_sub_raw(int64_t a, int64_t b, int64_t* out) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) return false;
    *out = a - b;
    return true;
}

bool krp_int_checked_div_raw(int64_t a, int64_t b, int64_t* out) {
    if (b == 0 || (a == INT64_MIN && b == -1)) return false;
    *out = a / b;
    return true;
}

int64_t krp_int_saturating_add(int64_t a, int64_t b) {
    if (b > 0 && a > INT64_MAX - b) return INT64_MAX;
    if (b < 0 && a < INT64_MIN - b) return INT64_MIN;
    return a + b;
}

int64_t krp_int_saturating_sub(int64_t a, int64_t b) {
    if (b < 0 && a > INT64_MAX + b) return INT64_MAX;
    if (b > 0 && a < INT64_MIN + b) return INT64_MIN;
    return a - b;
}

int64_t krp_int_abs_diff(int64_t a, int64_t b) {
    return a >= b ? (a - b) : (b - a);
}

int64_t krp_int_div_ceil(int64_t a, int64_t b) {
    if (b <= 0) return 0;
    int64_t q = a / b, r = a % b;
    return r > 0 ? q + 1 : q;
}

bool krp_int_is_pow2(int64_t x) {
    return x > 0 && ((uint64_t)x & ((uint64_t)x - 1u)) == 0;
}

int64_t krp_int_next_pow2(int64_t x) {
    if (x <= 1) return 1;
    uint64_t p = 1, u = (uint64_t)x;
    while (p < u) p <<= 1;
    return (int64_t)p;
}

int64_t krp_int_count_ones(int64_t x) {
    uint64_t u = (uint64_t)x;
    int64_t c = 0;
    while (u) { c += (int64_t)(u & 1u); u >>= 1; }
    return c;
}
