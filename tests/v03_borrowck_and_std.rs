use std::fs;
use std::process::Command;

fn run_krp(tag: &str, src: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let tmp = std::env::temp_dir().join(format!("krelpin_v03_{}_{}.krp", tag, std::process::id()));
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
        std::env::temp_dir().join(format!("krelpin_v03_err_{}_{}.krp", tag, std::process::id()));
    fs::write(&tmp, src).unwrap();
    let out = Command::new(bin).args(["check"]).arg(&tmp).output().unwrap();
    let _ = fs::remove_file(&tmp);
    assert!(!out.status.success(), "expected failure for {}", tag);
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn borrowck_allows_early_return_move_and_mut_through_ref_var() {
    let out = run_krp(
        "borrowck_valid",
        r#"
        public class Boxed {
            private int v;
            public Boxed(int v) { this.v = v; }
            public int get() { return this.v; }
            public mut void inc() { this.v += 1; }
            public move int take() { return this.v; }
        }
        public class Main {
            public static int maybeTake(bool early) {
                var b = new Boxed(10);
                if (early) {
                    return b.take();
                }
                return b.get() + 5;
            }
            public static void main() {
                Console.println("r1=" + Main.maybeTake(true) + ",r2=" + Main.maybeTake(false));

                mut var c = new Boxed(1);
                {
                    var m = &mut c;
                    m.inc();
                    m.inc();
                }
                Console.println("c=" + c.get());
            }
        }
        "#,
    );
    assert!(out.contains("r1=10,r2=15"), "got:\n{}", out);
    assert!(out.contains("c=3"), "got:\n{}", out);
}

#[test]
fn borrowck_catches_ref_reassign_escape_and_owner_mutation_while_borrowed() {
    let err1 = check_fails(
        "escape_reassign",
        r#"
        public class User {
            private String name;
            public User(String name) { this.name = name; }
            public &String bad(bool c) {
                mut var r = &this.name;
                String local = "danger";
                if (c) {
                    r = &local;
                }
                return r;
            }
        }
        public class Main { public static void main() {} }
        "#,
    );
    assert!(
        err1.contains("cannot return reference to local variable"),
        "got:\n{}",
        err1
    );

    let err2 = check_fails(
        "mutate_owner_while_mut_ref_active",
        r#"
        public class Counter {
            private int n;
            public Counter() { this.n = 0; }
            public mut void inc() { this.n += 1; }
        }
        public class Main {
            public static void main() {
                mut var c = new Counter();
                var m = &mut c;
                c.inc();
                m.inc();
            }
        }
        "#,
    );
    assert!(
        err2.contains("cannot mutate 'c' while mutable borrow 'm' is active"),
        "got:\n{}",
        err2
    );
}

#[test]
fn raii_drop_runs_on_propagated_throwing_call() {
    let out = run_krp(
        "raii_propagated_throw",
        r#"
        public class Err {
            public String msg;
            public Err(String msg) { this.msg = msg; }
        }
        public class Guard {
            private String label;
            public Guard(String label) { this.label = label; }
            public mut void drop() {
                Console.println("drop:" + this.label);
            }
        }
        public class Ops {
            public static int inner() throws Err {
                var g1 = new Guard("inner");
                throw new Err("fail");
            }
            public static int outer() throws Err {
                var g2 = new Guard("outer");
                return Ops.inner();
            }
        }
        public class Main {
            public static void main() {
                try {
                    int x = Ops.outer();
                    Console.println(x);
                } catch (Err e) {
                    Console.println("caught:" + e.msg);
                }
            }
        }
        "#,
    );
    assert!(out.contains("drop:inner"), "got:\n{}", out);
    assert!(out.contains("drop:outer"), "got:\n{}", out);
    assert!(out.contains("caught:fail"), "got:\n{}", out);
}

#[test]
fn complete_std_core_alloc_std_packages_work_end_to_end() {
    let test_file = std::env::temp_dir().join(format!("krelpin_fs_io_{}.txt", std::process::id()));
    let missing_file =
        std::env::temp_dir().join(format!("krelpin_fs_missing_{}.txt", std::process::id()));
    let _ = fs::remove_file(&test_file);
    let _ = fs::remove_file(&missing_file);

    let src = format!(
        r#"
        import core.math.Math;
        import core.cmp.Ordering;
        import core.hash.Hasher;
        import core.convert.Parse;
        import core.exception.Assert;
        import alloc.collections.Queue;
        import alloc.collections.Deque;
        import alloc.collections.Pair;
        import std.fs.File;
        import std.path.Path;
        import std.env.Env;
        import std.time.Time;

        public class Main {{
            public static void main() {{
                Assert.eqInt(Math.gcd(48, 18), 6);
                Assert.eqInt(Math.lcm(12, 18), 36);
                Assert.eqInt(Math.signum(-9), -1);
                Assert.isTrue(Math.isPrime(29), "29 is prime");
                Assert.isFalse(Math.isPrime(28), "28 is not prime");
                Assert.isTrue(Math.isEven(42), "42 is even");
                Assert.isTrue(Math.isOdd(7), "7 is odd");

                var ord = Ordering.compareInt(3, 9);
                Assert.isTrue(ord.isLess(), "3 < 9");
                Assert.isTrue(ord.reverse().isGreater(), "rev is greater");
                Assert.isTrue(Ordering.compareBool(false, true).isLess(), "false < true");

                int h1 = Hasher.combine(17, 42);
                int h2 = Hasher.combine(17, 43);
                Assert.neInt(h1, h2);

                Assert.eqInt(Parse.parseInt("  -42 ") ?: 0, -42);
                Assert.isTrue(Parse.parseInt("not-a-num") == null, "bad int is null");
                Assert.eqBool(Parse.parseBool(" true ") ?: false, true);
                Assert.isTrue(Parse.parseBool("maybe") == null, "bad bool is null");

                mut var q = new Queue<int>();
                q.enqueue(100);
                q.enqueue(200);
                q.enqueue(300);
                Assert.eqInt(q.dequeue() ?: -1, 100);
                Assert.eqInt(q.dequeue() ?: -1, 200);
                Assert.eqInt(q.dequeue() ?: -1, 300);
                Assert.isTrue(q.isEmpty(), "queue empty");

                mut var dq = new Deque<int>();
                dq.pushBack(2);
                dq.pushFront(1);
                dq.pushBack(3);
                Assert.eqInt(dq.popFront() ?: -1, 1);
                Assert.eqInt(dq.popBack() ?: -1, 3);
                Assert.eqInt(dq.popFront() ?: -1, 2);
                Assert.isTrue(dq.isEmpty(), "deque empty");

                var pair = new Pair<String, int>("age", 30);
                var swapped = pair.swap();
                Assert.eqStr(swapped.getSecond(), "age");
                Assert.eqInt(swapped.intoFirst(), 30);

                mut String built = "";
                built.reserve(64);
                Assert.isTrue(built.capacity() >= 64, "string reserved capacity");
                built.push("krelpin-");
                built.pushInt(2026);
                Assert.eqStr(&built, "krelpin-2026");
                Assert.isTrue(built.startsWith("krelpin"), "startsWith");
                Assert.isTrue(built.endsWith("2026"), "endsWith");
                Assert.isTrue(built.contains("-20"), "contains");
                built.clear();
                Assert.isTrue(built.isEmpty(), "cleared string empty");
                Assert.isTrue(built.capacity() >= 64, "capacity retained after clear");
                built.pushLine("ok");
                Assert.eqStr(&built, "ok\n");

                String joined = Path.join("/usr/local", "main.krp");
                Assert.eqStr(&joined, "/usr/local/main.krp");
                Assert.isTrue(Path.isAbsolute(&joined), "absolute path");
                Assert.isTrue(Path.hasExtension(&joined, ".krp"), "krp extension");

                String p = "{test_file}";
                try {{
                    File.writeText(&p, "hello-krelpin");
                    File.appendText(&p, "-fs");
                    Assert.isTrue(File.exists(&p), "file exists");
                    String content = File.readText(&p);
                    Assert.eqStr(&content, "hello-krelpin-fs");
                    Console.println("fs=" + content);
                    File.delete(&p);
                    Assert.isFalse(File.exists(&p), "file deleted");
                }} catch (IoError e) {{
                    Assert.fail(e.describe());
                }}

                try {{
                    String nope = File.readText("{missing_file}");
                    Console.println(nope);
                }} catch (IoError e) {{
                    Console.println("missing=" + e.describe());
                }}

                String? missingEnv = Env.get("__KRELPIN_DEFINITELY_UNSET_999__");
                Assert.isTrue(missingEnv == null, "env should be null");
                String fallbackEnv = Env.getOr("__KRELPIN_DEFINITELY_UNSET_999__", "default-val");
                Assert.eqStr(&fallbackEnv, "default-val");
                Assert.isTrue(Time.nowMillis() > 0, "time positive");
                Assert.isTrue(Time.nowSeconds() > 0, "seconds positive");
                Console.println("std-all-ok");
            }}
        }}
        "#,
        test_file = test_file.display().to_string().replace('\\', "\\\\"),
        missing_file = missing_file.display().to_string().replace('\\', "\\\\"),
    );

    let out = run_krp("full_std", &src);
    let _ = fs::remove_file(&test_file);

    assert!(out.contains("fs=hello-krelpin-fs"), "got:\n{}", out);
    assert!(out.contains("missing=file not found:"), "got:\n{}", out);
    assert!(out.contains("std-all-ok"), "got:\n{}", out);
}


#[test]
fn rustc_style_nll_and_disjoint_field_borrows() {
    let out = run_krp(
        "nll_and_disjoint_fields",
        r#"
        public class Counter {
            private int n;
            public Counter(int n) { this.n = n; }
            public int get() { return this.n; }
            public mut void inc() { this.n += 1; }
        }
        public class Pair {
            public Counter a;
            public Counter b;
            public Pair(Counter a, Counter b) {
                this.a = a;
                this.b = b;
            }
        }
        public class Main {
            public static void main() {
                mut var c = new Counter(10);
                var r = &c;
                int before = r.get();
                c.inc();
                Console.println("nll=" + before + ":" + c.get());

                mut var p = new Pair(new Counter(1), new Counter(2));
                var ma = &mut p.a;
                var mb = &mut p.b;
                ma.inc();
                mb.inc();
                mb.inc();
                Console.println("disjoint=" + p.a.get() + ":" + p.b.get());
            }
        }
        "#,
    );
    assert!(out.contains("nll=10:11"), "got:\n{}", out);
    assert!(out.contains("disjoint=2:4"), "got:\n{}", out);

    let err = check_fails(
        "overlapping_field_borrow",
        r#"
        public class Counter {
            private int n;
            public Counter(int n) { this.n = n; }
            public mut void inc() { this.n += 1; }
        }
        public class Pair {
            public Counter a;
            public Counter b;
            public Pair(Counter a, Counter b) { this.a = a; this.b = b; }
        }
        public class Main {
            public static void main() {
                mut var p = new Pair(new Counter(1), new Counter(2));
                var ma = &mut p.a;
                p.a.inc();
                ma.inc();
            }
        }
        "#,
    );
    assert!(
        err.contains("cannot mutate 'p.a' while mutable borrow 'ma' is active"),
        "got:\n{}",
        err
    );
}

#[test]
fn rustc_style_partial_field_moves_and_drop_e0509() {
    let out = run_krp(
        "partial_move_ok",
        r#"
        public class Pair {
            public String first;
            public String second;
            public Pair(String first, String second) {
                this.first = first;
                this.second = second;
            }
        }
        public class Main {
            public static void main() {
                var p = new Pair("alpha", "beta");
                String a = p.first;
                String b = p.second;
                Console.println(a + "+" + b);
            }
        }
        "#,
    );
    assert!(out.contains("alpha+beta"), "got:\n{}", out);

    let err1 = check_fails(
        "partial_move_whole_use",
        r#"
        public class Pair {
            public String first;
            public String second;
            public Pair(String first, String second) {
                this.first = first;
                this.second = second;
            }
            public String tag() { return "pair"; }
        }
        public class Main {
            public static void main() {
                var p = new Pair("alpha", "beta");
                String a = p.first;
                Console.println(p.tag());
            }
        }
        "#,
    );
    assert!(
        err1.contains("use of partially moved value 'p'"),
        "got:\n{}",
        err1
    );

    let err2 = check_fails(
        "partial_move_drop_e0509",
        r#"
        public class GuardPair {
            public String name;
            public GuardPair(String name) { this.name = name; }
            public mut void drop() { Console.println("drop"); }
        }
        public class Main {
            public static void main() {
                var g = new GuardPair("x");
                String n = g.name;
            }
        }
        "#,
    );
    assert!(
        err2.contains("cannot move out of field 'g.name' because type 'GuardPair' implements 'Drop'"),
        "got:\n{}",
        err2
    );
}

#[test]
fn rustc_style_loop_cfg_and_this_field_move_and_mut_string() {
    let out = run_krp(
        "loop_reinit_ok",
        r#"
        public class Boxed {
            private int v;
            public Boxed(int v) { this.v = v; }
            public move int take() { return this.v; }
        }
        public class Main {
            public static void main() {
                mut var b = new Boxed(1);
                mut int sum = 0;
                mut int i = 0;
                while (i < 3) {
                    sum += b.take();
                    b = new Boxed(i + 2);
                    i += 1;
                }
                Console.println("sum=" + sum);
            }
        }
        "#,
    );
    assert!(out.contains("sum=6"), "got:\n{}", out);

    let err_loop = check_fails(
        "loop_continue_move",
        r#"
        public class Boxed {
            private int v;
            public Boxed(int v) { this.v = v; }
            public move int take() { return this.v; }
        }
        public class Main {
            public static void main() {
                mut var b = new Boxed(1);
                mut int i = 0;
                while (i < 3) {
                    int x = b.take();
                    if (i == 0) {
                        i += 1;
                        continue;
                    }
                    b = new Boxed(i);
                    i += 1;
                }
            }
        }
        "#,
    );
    assert!(
        err_loop.contains("moved inside loop in previous iteration"),
        "got:\n{}",
        err_loop
    );

    let err_this = check_fails(
        "mut_this_uninit_exit",
        r#"
        public class Holder {
            public String name;
            public Holder(String name) { this.name = name; }
            public mut String steal() {
                return this.name;
            }
        }
        public class Main { public static void main() {} }
        "#,
    );
    assert!(
        err_this.contains("cannot leave field 'this.name' uninitialized"),
        "got:\n{}",
        err_this
    );

    let err_str_mut = check_fails(
        "immutable_string_push_and_borrowed_push",
        r#"
        public class Main {
            public static void main() {
                mut String s = "hi";
                var r = &s;
                s.push("!");
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_str_mut.contains("cannot mutate 's' while immutable borrow 'r' is active"),
        "got:\n{}",
        err_str_mut
    );
}


#[test]
fn rust_scale_std_core_alloc_os_modules_work_end_to_end() {
    let tmp_dir = std::env::temp_dir().join(format!("krelpin_dir_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);

    let src = format!(
        r#"
        import core.math.Math;
        import core.char.Char;
        import core.ops.Range;
        import core.ops.RangeInclusive;
        import core.time.Duration;
        import core.hash.Hasher;
        import core.convert.Parse;
        import core.random.Random;
        import core.exception.Assert;
        import alloc.collections.LinkedList;
        import alloc.collections.BinaryHeap;
        import alloc.collections.BTreeSet;
        import std.fs.File;
        import std.fs.Dir;
        import std.path.Path;
        import std.env.Env;
        import std.time.Instant;
        import std.process.Command;
        import std.net.IpAddress;
        import std.net.SocketAddress;

        public class Main {{
            public static void main() {{
                Assert.eqInt(Math.intBits(), 32);
                Assert.eqInt(Math.longBits(), 64);
                Assert.eqInt(Math.byteBits(), 8);
                int maxV = Math.maxInt();
                int minV = Math.minInt();
                Assert.isTrue(maxV.checkedAdd(1) == null, "int32 overflow detected");
                Assert.isTrue(minV.checkedSub(1) == null, "int32 underflow detected");
                long maxL = Math.maxLong();
                long minL = Math.minLong();
                Assert.isTrue(maxL.checkedAdd(1) == null, "int64 overflow detected");
                Assert.isTrue(minL.checkedSub(1) == null, "int64 underflow detected");
                int ten = 10;
                Assert.isTrue(ten.checkedDiv(0) == null, "div zero detected");
                Assert.eqInt(maxV.saturatingAdd(50), maxV);
                Assert.eqInt(ten.absDiff(27), 17);
                int seven = 7;
                Assert.eqInt(seven.divCeil(3), 3);
                int s64 = 64;
                int s65 = 65;
                int s33 = 33;
                int s13 = 13;
                int neg = -9;
                Assert.isTrue(s64.isPowerOfTwo(), "64 pow2");
                Assert.isFalse(s65.isPowerOfTwo(), "65 not pow2");
                Assert.eqInt(s33.nextPowerOfTwo(), 64);
                Assert.eqInt(s13.countOnes(), 3);
                Assert.eqInt(neg.abs(), 9);
                Assert.eqInt(neg.signum(), -1);
                Assert.isTrue(s64.isEven(), "64 even");
                Assert.isTrue(s65.isOdd(), "65 odd");

                Assert.isTrue(Char.isAsciiDigit(53), "'5' digit");
                Assert.isTrue(Char.isAsciiAlpha(65), "'A' alpha");
                Assert.eqInt(Char.toAsciiUpper(97), 65);
                Assert.eqInt(Char.toDigit(102, 16) ?: -1, 15);

                mut var r = new Range(1, 5);
                Assert.eqInt(r.len(), 4);
                Assert.isTrue(r.contains(3), "3 in 1..5");
                Assert.isFalse(r.contains(5), "5 not in 1..5");
                mut int rsum = 0;
                mut int? cur = r.next();
                while (cur != null) {{
                    rsum += cur ?: 0;
                    cur = r.next();
                }}
                Assert.eqInt(rsum, 10);

                var ri = new RangeInclusive(1, 5);
                Assert.eqInt(ri.len(), 5);
                Assert.isTrue(ri.contains(5), "5 in 1..=5");

                var d1 = Duration.fromSeconds(2);
                var d2 = Duration.fromMillis(500);
                var d3 = d1.add(&d2);
                Assert.eqLong(d3.asMillis(), 2500);
                Assert.eqLong(d2.saturatingSub(&d1).asMillis(), 0);
                String dstr = d3.toString();
                Assert.eqStr(&dstr, "2500ms");

                Assert.neInt(Hasher.hashString("alpha"), Hasher.hashString("beta"));
                Assert.eqInt(Parse.parseHex("0x2a") ?: -1, 42);
                String hex = Parse.toHex(255);
                Assert.eqStr(&hex, "ff");
                String bin = Parse.toBinary(13);
                Assert.eqStr(&bin, "1101");

                mut var list = new LinkedList<int>();
                list.pushFront(1);
                list.pushFront(2);
                list.pushFront(3);
                list.reverse();
                Assert.eqInt(list.popFront() ?: -1, 1);
                Assert.eqInt(list.popFront() ?: -1, 2);
                Assert.eqInt(list.popFront() ?: -1, 3);

                mut var heap = new BinaryHeap();
                heap.push(40);
                heap.push(10);
                heap.push(30);
                heap.push(20);
                Assert.eqInt(heap.peekMin() ?: -1, 10);
                Assert.eqInt(heap.popMin() ?: -1, 10);
                Assert.eqInt(heap.popMin() ?: -1, 20);
                Assert.eqInt(heap.popMin() ?: -1, 30);
                Assert.eqInt(heap.popMin() ?: -1, 40);
                Assert.isTrue(heap.isEmpty(), "heap drained");

                mut var set = new BTreeSet();
                Assert.isTrue(set.insert(25), "insert 25");
                Assert.isTrue(set.insert(10), "insert 10");
                Assert.isTrue(set.insert(40), "insert 40");
                Assert.isFalse(set.insert(25), "dup 25");
                Assert.isTrue(set.contains(10), "contains 10");
                Assert.isFalse(set.contains(99), "not contains 99");
                Assert.eqInt(set.min() ?: -1, 10);
                Assert.eqInt(set.max() ?: -1, 40);
                Assert.eqInt(set.len(), 3);

                mut HashMap<String, String> smap = new HashMap<String, String>();
                Assert.isTrue(smap.put("lang", "krelpin"), "put lang");
                Assert.isFalse(smap.put("lang", "krelpin-v1"), "update lang");
                String gotLang = smap.get("lang") ?: "";
                Assert.eqStr(&gotLang, "krelpin-v1");
                Assert.isTrue(smap.containsKey("lang"), "has key");

                mut HashMap<String, int> imap = new HashMap<String, int>();
                imap.put("port", 8080);
                Assert.eqInt(imap.get("port") ?: -1, 8080);

                String raw = "  Hello Krelpin  ";
                String up = raw.trim().toUpper();
                Assert.eqStr(&up, "HELLO KRELPIN");
                String lo = up.toLower();
                Assert.eqStr(&lo, "hello krelpin");
                String rep = lo.replace("krelpin", "rust");
                Assert.eqStr(&rep, "hello rust");
                Assert.eqInt(rep.indexOf("rust") ?: -1, 6);

                String fullPath = "/opt/krelpin/src/main.krp";
                String fn = Path.fileName(&fullPath);
                Assert.eqStr(&fn, "main.krp");
                String par = Path.parent(&fullPath);
                Assert.eqStr(&par, "/opt/krelpin/src");
                String ext = Path.extension(&fullPath) ?: "";
                Assert.eqStr(&ext, "krp");
                String cpath = Path.withExtension(&fullPath, "c");
                Assert.eqStr(&cpath, "/opt/krelpin/src/main.c");

                String dirPath = "{tmp_dir}";
                Assert.isTrue(Dir.create(&dirPath), "create dir");
                Assert.isTrue(Dir.exists(&dirPath), "dir exists");
                String f1 = Path.join(&dirPath, "a.txt");
                String f2 = Path.join(&dirPath, "b.txt");
                String f3 = Path.join(&dirPath, "c.txt");
                try {{
                    File.writeText(&f1, "payload");
                    Assert.eqLong(File.size(&f1) ?: -1, 7);
                    File.copy(&f1, &f2);
                    File.rename(&f2, &f3);
                    String c3 = File.readText(&f3);
                    Assert.eqStr(&c3, "payload");
                    File.delete(&f1);
                    File.delete(&f3);
                }} catch (IoError e) {{
                    Assert.fail(e.describe());
                }}
                Assert.isTrue(Dir.remove(&dirPath), "remove dir");

                Assert.isTrue(Env.set("__KRP_TEST_VAR__", "ok42"), "env set");
                String ev = Env.get("__KRP_TEST_VAR__") ?: "";
                Assert.eqStr(&ev, "ok42");
                Assert.isTrue(Env.remove("__KRP_TEST_VAR__"), "env remove");
                Assert.isTrue(Env.get("__KRP_TEST_VAR__") == null, "env cleared");
                Assert.isFalse(Env.osName().isEmpty(), "os name");
                Assert.isFalse(Env.currentDir().isEmpty(), "cwd");
                Assert.isFalse(Env.tempDir().isEmpty(), "temp dir");

                var sw = Instant.now();
                Assert.isTrue(sw.elapsedMillis() >= 0, "instant monotonic");

                mut var cmd = new Command("echo");
                cmd.arg("krelpin-proc");
                var out = cmd.output();
                Assert.isTrue(out.isOk(), "cmd ok");
                String trimmedOut = out.getStdout().trim();
                Assert.eqStr(&trimmedOut, "krelpin-proc");

                var ip = IpAddress.localhost();
                Assert.isTrue(ip.isLoopback(), "localhost loopback");
                var priv = IpAddress.V4(192, 168, 1, 10);
                Assert.isTrue(priv.isPrivate(), "192.168 private");
                var sock = new SocketAddress(ip, 8080);
                String sockStr = sock.toString();
                Assert.eqStr(&sockStr, "127.0.0.1:8080");

                Console.flush();
                Console.println("rust-scale-std-ok");
            }}
        }}
        "#,
        tmp_dir = tmp_dir.display().to_string().replace('\\', "\\\\"),
    );

    let out = run_krp("rust_scale_std", &src);
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(out.contains("rust-scale-std-ok"), "got:\n{}", out);
}


#[test]
fn nested_classes_public_access_and_private_visibility() {
    let out = run_krp(
        "nested_classes_ok",
        r#"
        public class Http {
            public class Request {
                public String method;
                public String path;

                public Request(String method, String path) {
                    this.method = method;
                    this.path = path;
                }

                public static Request get(String path) {
                    return new Request("GET", path);
                }

                public String summary() {
                    return this.method + " " + this.path;
                }
            }

            private class Secret {
                public int token;
                public Secret(int token) { this.token = token; }
            }

            public static int internalToken() {
                var s = new Secret(777);
                return s.token;
            }
        }

        public class Main {
            public static void main() {
                Http.Request req = Http.Request.get("/api/users");
                Console.println("req=" + req.summary());
                var post = new Http.Request("POST", "/api/items");
                Console.println("post=" + post.summary());
                Console.println("tok=" + Http.internalToken());
            }
        }
        "#,
    );
    assert!(out.contains("req=GET /api/users"), "got:\n{}", out);
    assert!(out.contains("post=POST /api/items"), "got:\n{}", out);
    assert!(out.contains("tok=777"), "got:\n{}", out);

    let err = check_fails(
        "nested_private_denied",
        r#"
        public class Vault {
            private class Key {
                public int id;
                public Key(int id) { this.id = id; }
            }
        }
        public class Main {
            public static void main() {
                var k = new Vault.Key(1);
            }
        }
        "#,
    );
    assert!(
        err.contains("nested class 'Vault.Key' is private"),
        "got:\n{}",
        err
    );
}


#[test]
fn native_tcp_and_udp_networking_work_end_to_end() {
    let out = run_krp(
        "native_net_tcp_udp",
        r#"
        import core.exception.Assert;
        import std.net.TcpListener;
        import std.net.UdpSocket;

        public class Main {
            public static void main() {
                try {
                    var bindAddr = new SocketAddress(IpAddress.localhost(), 0);
                    var listener = TcpListener.bind(&bindAddr);
                    int port = listener.localPort();
                    Assert.isTrue(port > 0, "ephemeral tcp port assigned");

                    var connectAddr = new SocketAddress(IpAddress.localhost(), port);
                    var client = TcpStream.connect(&connectAddr);
                    var server = listener.accept();

                    int sent1 = client.write("ping-krelpin");
                    Assert.eqInt(sent1, 12);
                    String req = server.read(64);
                    Assert.eqStr(&req, "ping-krelpin");

                    int sent2 = server.write("pong-krelpin");
                    Assert.eqInt(sent2, 12);
                    String resp = client.read(64);
                    Assert.eqStr(&resp, "pong-krelpin");
                    Console.println("tcp=" + req + "->" + resp);
                } catch (NetError e) {
                    Assert.fail(e.describe());
                }

                try {
                    var udpBind = new SocketAddress(IpAddress.localhost(), 0);
                    var rx = UdpSocket.bind(&udpBind);
                    var tx = UdpSocket.bind(&udpBind);
                    int rxPort = rx.localPort();
                    Assert.isTrue(rxPort > 0, "ephemeral udp port assigned");

                    var dst = new SocketAddress(IpAddress.localhost(), rxPort);
                    int n = tx.sendTo(&dst, "hello-udp-krelpin");
                    Assert.eqInt(n, 17);
                    String dgram = rx.receive(64);
                    Assert.eqStr(&dgram, "hello-udp-krelpin");
                    Console.println("udp=" + dgram);
                } catch (NetError e) {
                    Assert.fail(e.describe());
                }
            }
        }
        "#,
    );
    assert!(out.contains("tcp=ping-krelpin->pong-krelpin"), "got:\n{}", out);
    assert!(out.contains("udp=hello-udp-krelpin"), "got:\n{}", out);
}


#[test]
fn parser_recovers_cleanly_on_missing_semicolon_without_cascading_errors() {
    let err = check_fails(
        "missing_semi_recovery",
        "import std.io.Console;\n\npublic class Main {\n\n    public static void main() {\n        Console.println(\"Hello world!\")\n    }\n}\n",
    );
    assert!(
        err.contains("expected ';', found '}'"),
        "expected clean token name, got:\n{}",
        err
    );
    assert!(
        err.contains(":6:"),
        "expected caret at line 6 end of statement, got:\n{}",
        err
    );
    assert!(
        !err.contains("top-level declarations"),
        "should not emit bogus cascading top-level error:\n{}",
        err
    );
    assert_eq!(
        err.matches("error:").count(),
        1,
        "expected exactly 1 error, got:\n{}",
        err
    );
}


#[test]
fn vec_split_env_args_dir_list_read_lines_and_random_work_end_to_end() {
    let tmp_dir = std::env::temp_dir().join(format!("krelpin_vec_dir_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);

    let src = format!(
        r#"
        import core.exception.Assert;
        import core.random.Random;
        import std.fs.File;
        import std.fs.Dir;
        import std.path.Path;
        import std.env.Env;
        import std.time.Instant;

        public class Main {{
            public static void main() {{
                mut var nums = new Vec<int>();
                nums.reserve(16);
                Assert.isTrue(nums.capacity() >= 16, "vec reserved");
                nums.push(10);
                nums.push(20);
                nums.push(30);
                nums.reverse();
                Assert.eqInt(nums.get(0) ?: -1, 30);
                Assert.eqInt(nums.get(2) ?: -1, 10);
                nums.swap(0, 2);
                Assert.eqInt(nums.get(0) ?: -1, 10);
                Assert.isTrue(nums.set(1, 99), "vec set");
                Assert.eqInt(nums.get(1) ?: -1, 99);
                Assert.eqInt(nums.pop() ?: -1, 30);
                Assert.eqInt(nums.len(), 2);

                String csv = "alpha,beta,gamma";
                var parts = csv.split(",");
                Assert.eqInt(parts.len(), 3);
                String p0 = parts.get(0) ?: "";
                String p2 = parts.get(2) ?: "";
                Assert.eqStr(&p0, "alpha");
                Assert.eqStr(&p2, "gamma");

                var args = Env.args();
                Assert.isTrue(args.len() >= 1, "argv[0] present");

                String dirPath = "{tmp_dir}";
                Assert.isTrue(Dir.create(&dirPath), "create dir");
                String f1 = Path.join(&dirPath, "lines.txt");
                try {{
                    File.writeText(&f1, "first\nsecond\nthird");
                    var lines = File.readLines(&f1);
                    Assert.eqInt(lines.len(), 3);
                    String l1 = lines.get(1) ?: "";
                    Assert.eqStr(&l1, "second");

                    var entries = Dir.list(&dirPath);
                    Assert.eqInt(entries.len(), 1);
                    String e0 = entries.get(0) ?: "";
                    Assert.eqStr(&e0, "lines.txt");

                    File.delete(&f1);
                }} catch (IoError e) {{
                    Assert.fail(e.describe());
                }}
                Assert.isTrue(Dir.remove(&dirPath), "remove dir");

                mut var rng = new Random(12345);
                int r1 = rng.nextRange(10, 20);
                int r2 = rng.nextRange(10, 20);
                Assert.isTrue(r1 >= 10 && r1 < 20, "r1 in range");
                Assert.isTrue(r2 >= 10 && r2 < 20, "r2 in range");

                var sw = Instant.now();
                var dur = sw.elapsed();
                Assert.isTrue(dur.asMillis() >= 0, "instant duration");
                Console.println("vec-std-ok");
            }}
        }}
        "#,
        tmp_dir = tmp_dir.display().to_string().replace('\\', "\\\\"),
    );

    let out = run_krp("vec_dir_args", &src);
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(out.contains("vec-std-ok"), "got:\n{}", out);
}
