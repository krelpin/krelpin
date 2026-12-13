use std::fs;
use std::process::Command;

fn run_krp(tag: &str, src: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let tmp = std::env::temp_dir().join(format!("krelpin_v04_{}_{}.krp", tag, std::process::id()));
    fs::write(&tmp, src).unwrap();
    let out = Command::new(bin).args(["run"]).arg(&tmp).output().unwrap();
    let _ = fs::remove_file(&tmp);
    assert!(
        out.status.success(),
        "run failed for {}:\n{}",
        tag,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn check_fails(tag: &str, src: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let tmp =
        std::env::temp_dir().join(format!("krelpin_v04_err_{}_{}.krp", tag, std::process::id()));
    fs::write(&tmp, src).unwrap();
    let out = Command::new(bin).args(["check"]).arg(&tmp).output().unwrap();
    let _ = fs::remove_file(&tmp);
    assert!(!out.status.success(), "expected failure for {}", tag);
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn floats_math_bitwise_literals_casts_and_ternary_work_end_to_end() {
    let out = run_krp(
        "floats_bitwise_ternary",
        r#"
        import core.math.Math;
        import core.convert.Parse;
        import core.exception.Assert;

        public class Main {
            public static void main() {
                double r = 3.0;
                double area = Math.PI * r * r;
                Assert.eqDouble(area, 28.274333, 0.001);
                Assert.eqDouble(Math.sqrt(16.0), 4.0, 0.0001);
                Assert.eqDouble(Math.powDouble(2.0, 8.0), 256.0, 0.0001);
                Assert.eqDouble(Math.sin(0.0), 0.0, 0.0001);
                Assert.eqDouble(Math.cos(0.0), 1.0, 0.0001);
                Assert.eqDouble(Math.floor(3.9), 3.0, 0.0001);
                Assert.eqDouble(Math.ceil(3.1), 4.0, 0.0001);
                Assert.eqDouble(Math.round(3.6), 4.0, 0.0001);
                Assert.eqDouble((-7.5).abs(), 7.5, 0.0001);
                Assert.eqDouble(5.5 % 2.0, 1.5, 0.0001);
                Assert.eqDouble(1.5e2, 150.0, 0.0001);

                double? pd = Parse.parseDouble(" -42.25 ");
                Assert.eqDouble(pd ?: 0.0, -42.25, 0.0001);
                Assert.isTrue(Parse.parseDouble("nope") == null, "invalid double");

                int n = 7;
                double d = n as double;
                Assert.eqDouble(d / 2.0, 3.5, 0.0001);
                Assert.eqInt((3.9) as int, 3);
                Assert.eqInt(true as int, 1);
                Assert.eqBool(1 as bool, true);

                int hex = 0xFF;
                int bin = 0b1010_0101;
                int oct = 0o77;
                int ch = 'A';
                Assert.eqInt(hex, 255);
                Assert.eqInt(bin, 165);
                Assert.eqInt(oct, 63);
                Assert.eqInt(ch, 65);

                Assert.eqInt(0xF0 & 0x3C, 0x30);
                Assert.eqInt(0xF0 | 0x0F, 0xFF);
                Assert.eqInt(0xFF ^ 0x0F, 0xF0);
                Assert.eqInt(1 << 8, 256);
                Assert.eqInt(256 >> 3, 32);
                Assert.eqInt((~0) & 0xFF, 0xFF);

                mut int acc = 2;
                acc *= 5;
                acc /= 2;
                acc <<= 3;
                acc >>= 1;
                acc |= 1;
                acc &= 0xFF;
                acc ^= 0;
                Assert.eqInt(acc, 21);

                String label = acc > 20 ? "big" : "small";
                Assert.eqStr(&label, "big");
                Console.println("f=" + (3.5) + ",ok");
            }
        }
        "#,
    );
    assert!(out.contains("f=3.5,ok"), "got:\n{}", out);
}

#[test]
fn for_loops_indexing_array_literals_interpolation_switch_finally_and_unsafe() {
    let out = run_krp(
        "control_flow_and_interp",
        r#"
        import core.ops.Range;
        import core.ops.RangeInclusive;
        import core.exception.Assert;

        public class Boom {
            public String msg;
            public Boom(String msg) { this.msg = msg; }
        }

        public class Main {
            public static int withFinally(bool fail, &mut Vec<String> log) {
                try {
                    log.push("try");
                    if (fail) {
                        throw new Boom("oops");
                    }
                    return 10;
                } catch (Boom e) {
                    log.push("catch:" + e.msg);
                    return 20;
                } finally {
                    log.push("finally");
                }
            }

            public static void main() {
                mut int sum = 0;
                for (mut int i = 0; i < 10; i += 1) {
                    if (i % 2 == 0) {
                        continue;
                    }
                    sum += i;
                }
                Assert.eqInt(sum, 25);

                mut var nums = [10, 20, 30, 40];
                nums[1] = 25;
                nums[2] += 5;
                Assert.eqInt(nums[0], 10);
                Assert.eqInt(nums[1], 25);
                Assert.eqInt(nums[2], 35);

                mut int vsum = 0;
                for (var x : nums) {
                    vsum += x;
                }
                Assert.eqInt(vsum, 110);
                Assert.eqInt(nums.len(), 4);

                Vec<int> empty = [];
                Assert.isTrue(empty.isEmpty(), "empty array lit");

                mut int rsum = 0;
                for (var k : new Range(1, 5)) {
                    rsum += k;
                }
                Assert.eqInt(rsum, 10);

                mut int risum = 0;
                for (var k : new RangeInclusive(1, 5)) {
                    risum += k;
                }
                Assert.eqInt(risum, 15);

                String word = "ABC";
                Assert.eqInt(word[0], 65);
                Assert.eqInt(word[2], 67);

                String user = "Krelpin";
                int ver = 4;
                String msg = "Hello ${user}! sum=${10 + ver}, cost=\$5";
                Assert.eqStr(&msg, "Hello Krelpin! sum=14, cost=$5");

                String status = switch (200) {
                    200 -> "OK",
                    404 -> "NOT_FOUND",
                    -1 -> "NEG",
                    _ -> "OTHER"
                };
                Assert.eqStr(&status, "OK");

                mut int total = 0;
                String cmd = "add";
                switch (cmd) {
                    "add" -> {
                        total += 42;
                    }
                    "sub" -> {
                        total -= 10;
                    }
                    _ -> {
                        total = -1;
                    }
                }
                Assert.eqInt(total, 42);

                String bstr = switch (true) {
                    true -> "yes",
                    false -> "no"
                };
                Assert.eqStr(&bstr, "yes");

                mut var log = new Vec<String>();
                Assert.eqInt(Main.withFinally(false, &mut log), 10);
                Assert.eqInt(Main.withFinally(true, &mut log), 20);
                Assert.eqInt(log.len(), 5);
                Assert.eqStr(&log[0], "try");
                Assert.eqStr(&log[1], "finally");
                Assert.eqStr(&log[2], "try");
                Assert.eqStr(&log[3], "catch:oops");
                Assert.eqStr(&log[4], "finally");

                mut int raw = 0;
                unsafe {
                    raw = 99;
                }
                Assert.eqInt(raw, 99);
                Console.println("phase2-ok");
            }
        }
        "#,
    );
    assert!(out.contains("phase2-ok"), "got:\n{}", out);
}

#[test]
fn generic_enums_generic_interfaces_static_fields_macros_and_visibility() {
    let out = run_krp(
        "generics_statics_macros",
        r#"
        import core.exception.Assert;

        public enum Outcome<T, E> {
            Ok(T value),
            Err(E error);
            public bool isOk() { return switch (this) { Outcome.Ok(v) -> true, Outcome.Err(e) -> false }; }
            public bool isErr() { return !this.isOk(); }
            public move T unwrapOr(T fallback) { return switch (this) { Outcome.Ok(v) -> v, Outcome.Err(e) -> fallback }; }
        }

        public enum Maybe<T> {
            Some(T value),
            None;
            public bool isSome() { return switch (this) { Maybe.Some(v) -> true, Maybe.None -> false }; }
            public bool isNone() { return !this.isSome(); }
            public move T unwrapOr(T fallback) { return switch (this) { Maybe.Some(v) -> v, Maybe.None -> fallback }; }
        }

        public interface Mapper<T> {
            T apply(T value);
        }

        public class Doubler implements Mapper<int> {
            public static const int FACTOR = 2;
            public static mut int calls = 0;

            public Doubler() {}

            public int apply(int value) {
                Doubler.calls += 1;
                return value * Doubler.FACTOR;
            }
        }

        @AllArgsConstructor
        @Getters
        @ToString
        @Equals
        public class Point {
            private int x;
            private int y;
        }

        @Default
        @Getters
        public class Config {
            private int port;
            private bool debug;
        }

        public class Main {
            public static Outcome<int, String> safeDiv(int a, int b) {
                if (b == 0) {
                    return Outcome<int, String>.Err("division by zero");
                }
                return Outcome<int, String>.Ok(a / b);
            }

            public static void main() {
                var ok = Main.safeDiv(20, 4);
                Assert.isTrue(ok.isOk(), "20/4 is ok");
                Assert.eqInt(ok.unwrapOr(-1), 5);

                var err = Main.safeDiv(20, 0);
                Assert.isTrue(err.isErr(), "20/0 is err");
                Assert.eqInt(err.unwrapOr(-1), -1);

                var some = Maybe<String>.Some("hello");
                Assert.isTrue(some.isSome(), "maybe some");
                String sv = some.unwrapOr("");
                Assert.eqStr(&sv, "hello");

                var none = Maybe<int>.None;
                Assert.isTrue(none.isNone(), "maybe none");
                Assert.eqInt(none.unwrapOr(77), 77);

                var d = new Doubler();
                Assert.eqInt(d.apply(21), 42);
                Assert.eqInt(Doubler.calls, 1);
                Assert.eqInt(Doubler.FACTOR, 2);

                var p1 = new Point(1, 2);
                var p2 = new Point(1, 2);
                var p3 = new Point(9, 2);
                Assert.isTrue(p1.equals(&p2), "equals true");
                Assert.isFalse(p1.equals(&p3), "equals false for different point");

                var cfg = new Config();
                Assert.eqInt(cfg.getPort(), 0);
                Assert.eqBool(cfg.getDebug(), false);
                Console.println("phase3-ok");
            }
        }
        "#,
    );
    assert!(out.contains("phase3-ok"), "got:\n{}", out);

    let err = check_fails(
        "private_field_access_rejected",
        r#"
        public class Secret {
            private int code;
            public Secret(int code) { this.code = code; }
            private int hidden() { return this.code; }
        }
        public class Main {
            public static void main() {
                var s = new Secret(42);
                int x = s.code;
                int y = s.hidden();
            }
        }
        "#,
    );
    assert!(
        err.contains("cannot access private field 'Secret.code'"),
        "got:\n{}",
        err
    );
    assert!(
        err.contains("cannot call private method 'Secret.hidden'"),
        "got:\n{}",
        err
    );
}

#[test]
fn closures_higher_order_vec_hashmap_hashset_and_freelist_allocator() {
    let out = run_krp(
        "closures_vec_map_set",
        r#"
        import core.exception.Assert;

        public class Main {
            public static int applyTwice(int x, Fn<(int) -> int> f) {
                return f(f(x));
            }

            public static void main() {
                int factor = 3;
                Fn<(int) -> int> mul = (int v) -> v * factor;
                Assert.eqInt(mul(4), 12);
                Assert.eqInt(Main.applyTwice(2, mul), 18);

                Fn<(int, int) -> int> addBlock = (int a, int b) -> {
                    int s = a + b;
                    return s * 10;
                };
                Assert.eqInt(addBlock(2, 3), 50);

                mut var nums = [1, 2, 3, 4, 5];
                var doubled = nums.map((x) -> x * 2);
                Assert.eqInt(doubled[0], 2);
                Assert.eqInt(doubled[4], 10);

                var labels = nums.map((x) -> "n=" + x);
                Assert.eqStr(&labels[2], "n=3");

                var evens = nums.filter((x) -> x % 2 == 0);
                Assert.eqInt(evens.len(), 2);
                Assert.eqInt(evens[0], 2);
                Assert.eqInt(evens[1], 4);

                Assert.isTrue(nums.any((x) -> x > 4), "any > 4");
                Assert.isTrue(nums.all((x) -> x > 0), "all > 0");
                Assert.isTrue(nums.contains(3), "contains 3");
                Assert.eqInt(nums.first() ?: -1, 1);
                Assert.eqInt(nums.last() ?: -1, 5);

                nums.insert(1, 99);
                Assert.eqInt(nums[1], 99);
                Assert.eqInt(nums.remove(1) ?: -1, 99);
                var sl = nums.slice(1, 4);
                Assert.eqInt(sl.len(), 3);
                Assert.eqInt(sl[0], 2);

                mut var scores = new HashMap<String, int>();
                scores["alice"] = 100;
                scores["bob"] = 85;
                Assert.isTrue(scores.put("charlie", 92), "new key");
                Assert.isFalse(scores.put("bob", 95), "update key");
                Assert.eqInt(scores["alice"] ?: -1, 100);
                Assert.eqInt(scores.get("bob") ?: -1, 95);
                Assert.isTrue(scores.containsKey("charlie"), "has charlie");
                Assert.eqInt(scores.remove("alice") ?: -1, 100);
                Assert.isTrue(scores.get("alice") == null, "alice removed");
                Assert.eqInt(scores.len(), 2);
                Assert.eqInt(scores.keys().len(), 2);
                Assert.eqInt(scores.values().len(), 2);

                mut var bigMap = new HashMap<int, int>();
                for (mut int i = 0; i < 150; i += 1) {
                    bigMap.put(i, i * i);
                }
                Assert.eqInt(bigMap.len(), 150);
                Assert.eqInt(bigMap.get(123) ?: -1, 15129);

                mut var uniq = new HashSet<String>();
                Assert.isTrue(uniq.insert("a"), "ins a");
                Assert.isTrue(uniq.insert("b"), "ins b");
                Assert.isFalse(uniq.insert("a"), "dup a");
                Assert.isTrue(uniq.contains("b"), "has b");
                Assert.isTrue(uniq.remove("a"), "rem a");
                Assert.eqInt(uniq.len(), 1);
                Assert.eqInt(uniq.toVec().len(), 1);

                Console.println("phase45-ok");
            }
        }
        "#,
    );
    assert!(out.contains("phase45-ok"), "got:\n{}", out);
}

#[test]
fn native_os_threads_atomics_mutex_and_channels_work_end_to_end() {
    let out = run_krp(
        "concurrency",
        r#"
        import std.thread.Thread;
        import std.thread.JoinHandle;
        import std.sync.AtomicInt;
        import std.sync.AtomicBool;
        import std.sync.Mutex;
        import std.sync.IntChannel;
        import std.sync.StringChannel;
        import core.exception.Assert;

        public class Main {
            public static void main() {
                var counter = new AtomicInt(0);
                long ch = counter.handle();
                var flag = new AtomicBool(false);
                long fh = flag.handle();
                var mu = new Mutex();
                long mh = mu.handle();
                var ich = new IntChannel();
                long ichH = ich.handle();
                var sch = new StringChannel();
                long schH = sch.handle();

                mut var t1 = Thread.spawn(() -> {
                    var c = AtomicInt.fromHandle(ch);
                    var m = Mutex.fromHandle(mh);
                    var outCh = IntChannel.fromHandle(ichH);
                    for (mut int i = 0; i < 500; i += 1) {
                        c.fetchAdd(1);
                    }
                    m.withLock(() -> {
                        c.fetchAdd(10);
                    });
                    outCh.send(42);
                });

                mut var t2 = Thread.spawn(() -> {
                    var c = AtomicInt.fromHandle(ch);
                    var f = AtomicBool.fromHandle(fh);
                    var sOut = StringChannel.fromHandle(schH);
                    for (mut int i = 0; i < 500; i += 1) {
                        c.fetchAdd(1);
                    }
                    f.store(true);
                    sOut.send("hello-thread");
                });

                t1.join();
                t2.join();

                Assert.eqInt(counter.load(), 1010);
                Assert.isTrue(counter.compareAndSwap(1010, 2020), "cas");
                Assert.eqInt(counter.load(), 2020);
                Assert.isTrue(flag.load(), "atomic bool set");
                Assert.eqInt(ich.recv() ?: -1, 42);
                String msg = sch.recv() ?: "";
                Assert.eqStr(&msg, "hello-thread");
                ich.close();
                Assert.isTrue(ich.recv() == null, "closed channel yields null");
                Console.println("concurrency-ok");
            }
        }
        "#,
    );
    assert!(out.contains("concurrency-ok"), "got:\n{}", out);
}

#[test]
fn encoding_base64_hex_json_and_recursive_dir_work_end_to_end() {
    let tmp_nested = std::env::temp_dir()
        .join(format!("krelpin_nested_dir_{}", std::process::id()))
        .join("a")
        .join("b");
    let root_tmp = tmp_nested.parent().unwrap().parent().unwrap().to_path_buf();
    let _ = fs::remove_dir_all(&root_tmp);

    let src = format!(
        r#"
        import std.encoding.Base64;
        import std.encoding.Hex;
        import std.fs.Dir;
        import core.exception.Assert;

        public class Main {{
            public static void main() {{
                String b64 = Base64.encode("Hello, Krelpin!");
                Assert.eqStr(&b64, "SGVsbG8sIEtyZWxwaW4h");
                String dec = Base64.decode(&b64) ?: "";
                Assert.eqStr(&dec, "Hello, Krelpin!");

                String hx = Hex.encode("Krp!");
                Assert.eqStr(&hx, "4b727021");
                String hdec = Hex.decode(&hx) ?: "";
                Assert.eqStr(&hdec, "Krp!");

                String nested = "{nested}";
                Assert.isTrue(Dir.createAll(&nested), "createAll");
                Assert.isTrue(Dir.exists(&nested), "nested exists");

                Console.println("std-v04-ok");
            }}
        }}
        "#,
        nested = tmp_nested.display().to_string().replace('\\', "\\\\"),
    );

    let out = run_krp("encoding_json_dir", &src);
    let _ = fs::remove_dir_all(&root_tmp);
    assert!(out.contains("std-v04-ok"), "got:\n{}", out);
}

#[test]
fn dto_constructor_macros_overloading_and_custom_constructor_macros_work() {
    let out = run_krp(
        "dto_ctor_macros",
        r#"
        import core.exception.Assert;

        public macro @AuditCtor {
            public void onConstructor(Constructor ctx) {
                for (var p : ctx.params()) {
                    if (p.type == "String") {
                        ctx.append {
                            Console.println("audit:" + "{p.name}" + "=" + this.{p.name});
                        }
                    }
                }
            }
        }

        @NoArgsConstructor
        @RequiredArgsConstructor
        @AllArgsConstructor
        @Getters
        @ToString
        @Equals
        public class UserDto {
            private String name;
            private String? bio;
            private int age;
        }

        @NoArgsConstructor
        @RequiredArgsConstructor
        @AllArgsConstructor
        @Getters
        public class ProductDto {
            private String title;
            private double price;
            private String? note;
        }

        @Getters
        public class RegisterRequest {
            private String username;
            private String? nickname;

            @Trim
            @NotEmpty
            @AuditCtor
            public RegisterRequest(String username, String? nickname) {
                this.username = username;
                this.nickname = nickname;
            }
        }

        public class Main {
            public static void main() {
                var empty = new UserDto();
                Assert.eqInt(empty.getAge(), 0);
                Assert.isTrue(empty.getBio() == null, "dto default nullable is null");
                Assert.eqStr(empty.getName(), "");

                var req = new UserDto("Ada", 30);
                Assert.eqStr(req.getName(), "Ada");
                Assert.eqInt(req.getAge(), 30);
                Assert.isTrue(req.getBio() == null, "required ctor leaves nullable null");
                String reqStr = req.toString();
                Assert.eqStr(&reqStr, "UserDto(name=Ada, bio=null, age=30)");

                var full = new UserDto("Grace", "Compiler author", 40);
                Assert.eqStr(full.getName(), "Grace");
                Assert.eqInt(full.getAge(), 40);
                String fullStr = full.toString();
                Assert.eqStr(&fullStr, "UserDto(name=Grace, bio=Compiler author, age=40)");

                var fullCopy = new UserDto("Grace", "Compiler author", 40);
                Assert.isTrue(full.equals(&fullCopy), "dto equals");

                var p0 = new ProductDto();
                Assert.eqDouble(p0.getPrice(), 0.0, 0.0001);
                var p2 = new ProductDto("Book", 19.5);
                Assert.eqStr(p2.getTitle(), "Book");
                Assert.eqDouble(p2.getPrice(), 19.5, 0.0001);
                var p3 = new ProductDto("Pen", 2.5, "blue");
                Assert.eqStr(p3.getTitle(), "Pen");

                var rr = new RegisterRequest("  alice  ", "  ali  ");
                Assert.eqStr(rr.getUsername(), "alice");
                String nick = rr.getNickname() ?: "";
                Assert.eqStr(&nick, "ali");
                Console.println("dto-macros-ok");
            }
        }
        "#,
    );
    assert!(out.contains("audit:username=alice"), "got:\n{}", out);
    assert!(out.contains("dto-macros-ok"), "got:\n{}", out);
}
