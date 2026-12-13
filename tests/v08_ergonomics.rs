use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn krelpin_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_krelpin"))
}

fn run_cmd(name: &str, subcmd: &str, src: &str) -> std::process::Output {
    let dir = std::env::temp_dir().join(format!("krelpin_v08_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.krp");
    fs::write(&file, src).unwrap();

    let out = Command::new(krelpin_bin())
        .arg(subcmd)
        .arg(&file)
        .output()
        .expect("failed to run krelpin");
    let _ = fs::remove_dir_all(&dir);
    out
}

#[test]
fn foreach_inc_dec_field_defaults_overloading_sam_and_string_format_work() {
    let out = run_cmd(
        "v08_e2e",
        "run",
        r#"
        import core.exception.Assert;
        import std.io.Console;

        public interface IntOp {
            int apply(int x);
        }

        public interface Mapper<T> {
            T transform(T val);
        }

        public class ServerConfig {
            private String host = "127.0.0.1";
            private int port = 8080;

            public &String getHost() { return &this.host; }
            public int getPort() { return this.port; }
        }

        public class CustomConfig {
            private String host = "localhost";
            private int port = 3000;

            public CustomConfig(int port) {
                this.port = port;
            }

            public &String getHost() { return &this.host; }
            public int getPort() { return this.port; }
        }

        public class Calc {
            public static int add(int a, int b) {
                return a + b;
            }

            public static int add(int a, int b, int c) {
                return a + b + c;
            }

            public static double add(double a, double b) {
                return a + b;
            }

            public int scale(int x) { return x * 2; }
            public int scale(int x, int factor) { return x * factor; }
        }

        @ToString
        @AllArgsConstructor
        public class User {
            private String name;
            private int age;
        }

        public class Main {
            public static int applyOp(int x, &dyn IntOp op) {
                return op.apply(x);
            }

            public static int mapInt(int x, &dyn Mapper<int> m) {
                return m.transform(x);
            }

            public static void workload() {
                mut int sum = 0;
                for (mut int i = 0; i < 5; i++) {
                    sum += i;
                }
                Assert.eqInt(sum, 10);
                sum++;
                ++sum;
                sum--;
                --sum;
                Assert.eqInt(sum, 10);

                Vec<int> nums = [10, 20, 30];
                mut int total = 0;
                for (int n : nums) {
                    total += n;
                }
                Assert.eqInt(total, 60);

                mut Vec<String> words = new Vec<String>();
                words.push("alpha");
                words.push("beta");
                mut String joined = "";
                for (var w : words) {
                    if (!joined.isEmpty()) {
                        joined += ",";
                    }
                    joined += w;
                }
                Assert.eqStr(&joined, "alpha,beta");

                mut int totalLen = 0;
                for (&String w : words) {
                    totalLen += w.len();
                }
                Assert.eqInt(totalLen, 9);

                var cfg = new ServerConfig();
                Assert.eqStr(cfg.getHost(), "127.0.0.1");
                Assert.eqInt(cfg.getPort(), 8080);

                var custom = new CustomConfig(9090);
                Assert.eqStr(custom.getHost(), "localhost");
                Assert.eqInt(custom.getPort(), 9090);

                Assert.eqInt(Calc.add(2, 3), 5);
                Assert.eqInt(Calc.add(2, 3, 4), 9);
                Assert.eqDouble(Calc.add(1.5, 2.25), 3.75, 0.0001);
                var calc = new Calc();
                Assert.eqInt(calc.scale(7), 14);
                Assert.eqInt(calc.scale(7, 3), 21);

                Assert.eqInt(Main.applyOp(6, (x) -> x * 7), 42);
                Assert.eqInt(Main.mapInt(5, (v) -> v + 10), 15);

                var u = new User("Ada", 36);
                String formatted = String.format("user={}, count={}, ok={}, {{raw}}", u, 3, true);
                Assert.eqStr(&formatted, "user=User(name=Ada, age=36), count=3, ok=true, {raw}");
            }

            public static void main() {
                long before = Assert.liveAllocs();
                Main.workload();
                long after = Assert.liveAllocs();
                Assert.eqLong(after, before);
                Console.println("v08-ok:" + before + ":" + after);
            }
        }
        "#,
    );
    assert!(
        out.status.success(),
        "v08_e2e failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("v08-ok:0:0"), "got:\n{}", stdout);
}

#[test]
fn duplicate_methods_format_errors_import_spans_and_warnings_work() {
    let dup = run_cmd(
        "dup_method",
        "check",
        r#"
        public class Dup {
            public static int f(int x) { return x; }
            public static int f(int y) { return y + 1; }
        }
        public class Main { public static void main() {} }
        "#,
    );
    assert!(!dup.status.success());
    let dup_err = String::from_utf8_lossy(&dup.stderr);
    assert!(
        dup_err.contains("duplicate method 'Dup.f'"),
        "got:\n{}",
        dup_err
    );

    let bad_fmt = run_cmd(
        "bad_string_format",
        "check",
        r#"
        public class Main {
            public static void main() {
                String _s = String.format("a={} b={}", 1);
            }
        }
        "#,
    );
    assert!(!bad_fmt.status.success());
    let fmt_err = String::from_utf8_lossy(&bad_fmt.stderr);
    assert!(
        fmt_err.contains("String.format expected 2 argument(s)"),
        "got:\n{}",
        fmt_err
    );

    let bad_imp = run_cmd(
        "spanned_bad_import",
        "check",
        r#"
import foo.MissingType;
public class Main {
    public static void main() {}
}
"#,
    );
    assert!(!bad_imp.status.success());
    let imp_err = String::from_utf8_lossy(&bad_imp.stderr);
    assert!(
        imp_err.contains("-->") && imp_err.contains(":2:1"),
        "expected spanned import error at line 2 col 1, got:\n{}",
        imp_err
    );

    let warns = run_cmd(
        "unused_warnings",
        "check",
        r#"
import core.math.Math;
public class Main {
    public static void main() {
        int unusedVar = 42;
        int _ignored = 7;
    }
}
"#,
    );
    assert!(
        warns.status.success(),
        "warnings must not fail compilation:\n{}",
        String::from_utf8_lossy(&warns.stderr)
    );
    let warn_stderr = String::from_utf8_lossy(&warns.stderr);
    assert!(
        warn_stderr.contains("warning: unused import 'core.math.Math'"),
        "expected unused import warning, got:\n{}",
        warn_stderr
    );
    assert!(
        warn_stderr.contains("warning: unused variable 'unusedVar'"),
        "expected unused variable warning, got:\n{}",
        warn_stderr
    );
    assert!(
        !warn_stderr.contains("_ignored"),
        "underscore variable must not warn, got:\n{}",
        warn_stderr
    );

    let sys_blocked = run_cmd(
        "sys_blocked_in_user_code",
        "check",
        r#"
public class Main {
    public static void main() {
        Sys.writeStdout("forbidden");
        Sys.exit(0);
    }
}
"#,
    );
    assert!(
        !sys_blocked.status.success(),
        "user code must not be allowed to call Sys.* intrinsics"
    );
    let sys_err = String::from_utf8_lossy(&sys_blocked.stderr);
    assert!(
        sys_err.contains("internal 'Sys.writeStdout' intrinsic cannot be called directly from user code"),
        "expected Sys.writeStdout rejection, got:\n{}",
        sys_err
    );
    assert!(
        sys_err.contains("internal 'Sys.exit' intrinsic cannot be called directly from user code"),
        "expected Sys.exit rejection, got:\n{}",
        sys_err
    );

    let bare_foreach = run_cmd(
        "bare_foreach_rejected",
        "check",
        r#"
public class Main {
    public static void main() {
        var nums = [1, 2, 3];
        for (x : nums) {
            Console.println(x);
        }
    }
}
"#,
    );
    assert!(
        !bare_foreach.status.success(),
        "bare 'for (x : nums)' without type or 'var' must be rejected"
    );

    let wrong_foreach_ty = run_cmd(
        "wrong_foreach_type_rejected",
        "check",
        r#"
public class Main {
    public static void main() {
        var nums = [1, 2, 3];
        for (String x : nums) {
            Console.println(x);
        }
    }
}
"#,
    );
    assert!(
        !wrong_foreach_ty.status.success(),
        "for-each with mismatched explicit type must be rejected"
    );
    let wrong_ty_err = String::from_utf8_lossy(&wrong_foreach_ty.stderr);
    assert!(
        wrong_ty_err.contains("type mismatch in for-each loop: expected 'String', found 'int'"),
        "expected foreach type mismatch, got:\n{}",
        wrong_ty_err
    );
}
