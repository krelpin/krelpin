use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn krelpin_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_krelpin"))
}

fn check_fails(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("krelpin_v07_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.krp");
    fs::write(&file, src).unwrap();

    let out = Command::new(krelpin_bin())
        .arg("check")
        .arg(&file)
        .output()
        .expect("failed to run krelpin check");
    let _ = fs::remove_dir_all(&dir);
    assert!(
        !out.status.success(),
        "expected '{}' to fail krelpin check, but it succeeded!\nstdout: {}\nstderr: {}",
        name,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !stderr.contains("C compiler failed"),
        "'{}' leaked to C compiler instead of failing in sema:\n{}",
        name,
        stderr
    );
    stderr
}

fn run_output(name: &str, src: &str) -> std::process::Output {
    let dir = std::env::temp_dir().join(format!("krelpin_v07_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.krp");
    fs::write(&file, src).unwrap();

    let out = Command::new(krelpin_bin())
        .arg("run")
        .arg(&file)
        .output()
        .expect("failed to run krelpin run");
    let _ = fs::remove_dir_all(&dir);
    out
}

fn run_ok(name: &str, src: &str) -> String {
    let out = run_output(name, src);
    assert!(
        out.status.success(),
        "expected '{}' to succeed, failed!\nstdout:\n{}\nstderr:\n{}",
        name,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a1_a3_a4_a9_sema_and_parser_rejections_never_leak_to_c() {
    let e_bogus_nested = check_fails(
        "a1_unknown_nested_macro",
        r#"
        public class Main {
            @Bogus
            public class Inner { private int x; }
            public static void main() {}
        }
        "#,
    );
    assert!(
        e_bogus_nested.contains("unknown annotation macro '@Bogus'"),
        "got:\n{}",
        e_bogus_nested
    );

    let e_missing_ret = check_fails(
        "a3_missing_return",
        r#"
        public class Main {
            public static int f() {}
            public static void main() {}
        }
        "#,
    );
    assert!(
        e_missing_ret.contains("not all control paths return a value"),
        "got:\n{}",
        e_missing_ret
    );

    let e_missing_ret_branch = check_fails(
        "a3_missing_return_if_branch",
        r#"
        public class Main {
            public static int f(bool flag) {
                if (flag) {
                    return 1;
                }
            }
            public static void main() {}
        }
        "#,
    );
    assert!(
        e_missing_ret_branch.contains("not all control paths return a value"),
        "got:\n{}",
        e_missing_ret_branch
    );

    let e_enum_println = check_fails(
        "a4_println_enum_without_tostring",
        r#"
        import std.io.Console;
        public enum Color { Red, Green; }
        public class Main {
            public static void main() {
                Console.println(Color.Red);
            }
        }
        "#,
    );
    assert!(
        e_enum_println.contains("cannot convert enum 'Color' to 'String'"),
        "got:\n{}",
        e_enum_println
    );

    let e_class_println = check_fails(
        "a4_println_class_without_tostring",
        r#"
        import std.io.Console;
        public class Point {
            private int x;
            public Point(int x) { this.x = x; }
        }
        public class Main {
            public static void main() {
                Console.println(new Point(1));
            }
        }
        "#,
    );
    assert!(
        e_class_println.contains("cannot convert type 'Point' to 'String'"),
        "got:\n{}",
        e_class_println
    );

    let e_str_lt = check_fails(
        "a4_string_less_than",
        r#"
        public class Main {
            public static void main() {
                bool b = "a" < "b";
            }
        }
        "#,
    );
    assert!(
        e_str_lt.contains("comparison operator requires numeric operands"),
        "got:\n{}",
        e_str_lt
    );

    let e_no_ctor_with_fields = check_fails(
        "a4_no_ctor_with_fields",
        r#"
        public class HasFields {
            private int x;
        }
        public class Main {
            public static void main() {
                var h = new HasFields();
            }
        }
        "#,
    );
    assert!(
        e_no_ctor_with_fields.contains("has no constructor"),
        "got:\n{}",
        e_no_ctor_with_fields
    );

    let e_final = check_fails(
        "a9_static_final",
        r#"
        public class Main {
            public static final int K = 5;
            public static void main() {}
        }
        "#,
    );
    assert!(
        e_final.contains("'final' is not a keyword in Krelpin"),
        "got:\n{}",
        e_final
    );
}

#[test]
fn a2_integer_division_and_modulo_by_zero_raise_exception() {
    let out_div = run_output(
        "a2_div_zero",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                int z = 0;
                int r = 10 / z;
                Console.println(r);
            }
        }
        "#,
    );
    assert!(!out_div.status.success(), "10 / 0 must fail!");
    let err_div = String::from_utf8_lossy(&out_div.stderr);
    assert!(
        err_div.contains("ArithmeticException: division by zero"),
        "got stderr:\n{}",
        err_div
    );

    let out_mod = run_output(
        "a2_mod_zero",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                int z = 0;
                int r = 10 % z;
                Console.println(r);
            }
        }
        "#,
    );
    assert!(!out_mod.status.success(), "10 % 0 must fail!");
    let err_mod = String::from_utf8_lossy(&out_mod.stderr);
    assert!(
        err_mod.contains("ArithmeticException: modulo by zero"),
        "got stderr:\n{}",
        err_mod
    );
}

#[test]
fn a4_a5_a6_a7_a8_end_to_end_and_zero_leak() {
    let stdout = run_ok(
        "all_real_fixes_e2e",
        r#"
        import core.exception.Assert;
        import std.io.Console;
        import std.thread.Thread;

        public enum Maybe<T> {
            Some(T value),
            None;
            public bool isSome() { return switch (this) { Maybe.Some(v) -> true, Maybe.None -> false }; }
            public bool isNone() { return !this.isSome(); }
            public move T unwrapOr(T fallback) { return switch (this) { Maybe.Some(v) -> v, Maybe.None -> fallback }; }
        }

        public enum Color {
            Red,
            Green;

            public String toString() {
                return switch (this) {
                    Color.Red -> "Red",
                    Color.Green -> "Green"
                };
            }
        }

        public class EmptyService {
            public int answer() { return 42; }
        }

        @ToString
        @AllArgsConstructor
        public class Tag {
            private String name;
        }

        public class Main {
            @Builder
            @Getters
            @AllArgsConstructor
            public class Testing {
                private int test;
                private String test2;
            }

            public static void runAll() {
                var t = Testing.builder().test(31).test2("Naber").build();
                Assert.eqInt(t.getTest(), 31);
                Assert.eqStr(t.getTest2(), "Naber");
                var t2 = t.toBuilder().test(62).build();
                Assert.eqInt(t2.getTest(), 62);
                Assert.eqStr(t2.getTest2(), "Naber");

                var svc = new EmptyService();
                Assert.eqInt(svc.answer(), 42);

                mut String s = "hello";
                s += " ";
                s += "world";
                Assert.eqStr(&s, "hello world");

                Color c = Color.Red;
                Assert.isTrue(c == Color.Red, "unit enum eq");
                Assert.isTrue(c != Color.Green, "unit enum neq");
                String cstr = "" + c;
                Assert.eqStr(&cstr, "Red");

                var tag = new Tag("v1");
                String tstr = "" + tag;
                Assert.eqStr(&tstr, "Tag(name=v1)");

                mut HashMap<String, int> m = new HashMap<String, int>();
                m.put("alpha", 10);
                m.put("beta", 20);
                Assert.eqInt(m.get("alpha") ?: -1, 10);
                Assert.eqInt(m.keys().len(), 2);

                mut HashSet<int> set = new HashSet<int>();
                set.insert(7);
                set.insert(9);
                Assert.eqInt(set.len(), 2);
                Assert.eqInt(set.toVec().len(), 2);

                mut Vec<int> v = new Vec<int>();
                v.push(1);
                v.push(2);
                v.forEach((int x) -> Console.println(x));

                mut var th = Thread.spawn(() -> Console.println("from-thread"));
                th.join();

                char ch = 'a';
                String chs = "" + ch;
                Assert.eqStr(&chs, "a");
                Console.println(ch);

                Maybe<int> some = Maybe.Some(99);
                Maybe<int> none = Maybe.None;
                Assert.isTrue(some.isSome(), "some");
                Assert.isTrue(none.isNone(), "none");
                Assert.eqInt(some.unwrapOr(0), 99);
                Assert.eqInt(none.unwrapOr(-1), -1);
            }

            public static void main() {
                long before = Assert.liveAllocs();
                Main.runAll();
                long after = Assert.liveAllocs();
                Assert.eqLong(after, before);
                Console.println("v07-ok:" + before + ":" + after);
            }
        }
        "#,
    );
    assert!(stdout.contains("1\n2\n"), "forEach stdout:\n{}", stdout);
    assert!(stdout.contains("from-thread"), "thread stdout:\n{}", stdout);
    assert!(stdout.contains("\na\n"), "char stdout:\n{}", stdout);
    assert!(stdout.contains("v07-ok:"), "leak check stdout:\n{}", stdout);
}
