use krelpin_borrowck::check_borrows;
use krelpin_lexer::lex;
use krelpin_parser::parse;
use krelpin_sema::check_program;
use std::path::PathBuf;
use std::process::Command;

fn full_check(source: &str) -> Result<(), String> {
    let tokens = lex(source).expect("lex failed");
    let ast = parse(&tokens).expect("parse failed");
    let typed = check_program(&ast).map_err(|errs| {
        errs.iter()
            .map(|d| d.render("test.krp", source))
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    check_borrows(&typed).map_err(|errs| {
        errs.iter()
            .map(|d| d.render("test.krp", source))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn check_err(source: &str) -> String {
    full_check(source).expect_err("expected semantic or borrow error, but check passed")
}

const V01_DEMO_SRC: &str = r#"
public enum HttpResponse {
    Ok(String body),
    Redirect(String location, int status),
    NotFound;

    public int statusCode() {
        return switch (this) {
            HttpResponse.Ok(body) -> 200,
            HttpResponse.Redirect(loc, status) -> status,
            HttpResponse.NotFound -> 404,
        };
    }
}

public class BankAccount {
    private String owner;
    private long balance;

    public BankAccount(String owner, long initial) {
        this.owner = owner;
        this.balance = initial;
    }

    public &String getOwner() {
        return &this.owner;
    }

    public long getBalance() {
        return this.balance;
    }

    public mut void deposit(long amount) {
        this.balance += amount;
    }

    public move long closeAndWithdrawAll() {
        return this.balance;
    }

    public mut void drop() {
        Console.println("[Drop] Hesap kapatildi: " + this.owner);
    }
}

public class BankService {
    public static void transfer(&mut BankAccount from, &mut BankAccount to, long amount) {
        if (from.getBalance() >= amount) {
            from.deposit(-amount);
            to.deposit(amount);
        }
    }

    public static HttpResponse buildResponse(int code) {
        if (code == 200) {
            return HttpResponse.Ok("Islem basarili!");
        }
        if (code == 301) {
            return HttpResponse.Redirect("/v2/accounts", 301);
        }
        return HttpResponse.NotFound;
    }
}

public class Main {
    public static void main() {
        Console.println("=== Krelpin Native Demo ===");
        Console.println("Math.clamp(150, 0, 100) = " + Math.clamp(150, 0, 100));

        {
            mut var alice = new BankAccount("Alice", 1000);
            mut var bob = new BankAccount("Bob", 500);

            BankService.transfer(&mut alice, &mut bob, 250);
            Console.println("Alice: " + alice.getBalance() + ", Bob: " + bob.getBalance());

            long closed = alice.closeAndWithdrawAll();
            Console.println("Alice kapatildi, cekilen: " + closed);
        }

        String? maybeNick = null;
        String display = maybeNick ?: "Anonim";
        Console.println("Kullanici: " + display);

        var r1 = BankService.buildResponse(200);
        var r2 = BankService.buildResponse(301);
        var r3 = BankService.buildResponse(404);

        String s1 = switch (r1) {
            HttpResponse.Ok(body) -> "200 -> " + body,
            HttpResponse.Redirect(location, status) -> status + " -> " + location,
            HttpResponse.NotFound -> "404 Not Found",
        };
        Console.println(s1);

        switch (r2) {
            HttpResponse.Ok(body) -> Console.println("200 -> " + body),
            HttpResponse.Redirect(location, status) -> Console.println(status + " -> " + location),
            HttpResponse.NotFound -> Console.println("404"),
        }

        Console.println("r3 status: " + r3.statusCode());
        switch (r3) {
            HttpResponse.Ok(body) -> Console.println("200 -> " + body),
            HttpResponse.Redirect(location, status) -> Console.println(status + " -> " + location),
            HttpResponse.NotFound -> Console.println("404 -> Kaynak bulunamadi"),
        }
    }
}
"#;

fn write_temp_krp(name: &str, src: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("krelpin_v01_{}_{}.krp", name, std::process::id()));
    std::fs::write(&path, src).expect("write temp krp");
    path
}

#[test]
fn runs_v01_demo_native_end_to_end() {
    let demo_path = write_temp_krp("v01_demo", V01_DEMO_SRC);
    let bin = env!("CARGO_BIN_EXE_krelpin");

    let output = Command::new(bin)
        .args(["run", "--release", "-W"])
        .arg(&demo_path)
        .output()
        .expect("failed to run krelpin");
    let _ = std::fs::remove_file(&demo_path);

    assert!(
        output.status.success(),
        "krelpin run failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Alice: 750, Bob: 750"));
    assert!(stdout.contains("Alice kapatildi, cekilen: 750"));
    assert!(stdout.contains("[Drop] Hesap kapatildi: Bob"));
    assert!(!stdout.contains("[Drop] Hesap kapatildi: Alice"));
    assert!(stdout.contains("Kullanici: Anonim"));
    assert!(stdout.contains("200 -> Islem basarili!"));
    assert!(stdout.contains("301 -> /v2/accounts"));
    assert!(stdout.contains("404 -> Kaynak bulunamadi"));
}

#[test]
fn cli_version_and_timings_and_dump_work() {
    let demo_path = write_temp_krp("cli_demo", V01_DEMO_SRC);
    let bin = env!("CARGO_BIN_EXE_krelpin");

    let ver = Command::new(bin).arg("--version").output().unwrap();
    assert!(ver.status.success());
    let ver_str = String::from_utf8_lossy(&ver.stdout);
    assert!(ver_str.contains(env!("CARGO_PKG_VERSION")));
    assert!(ver_str.contains(std::env::consts::ARCH));

    let chk = Command::new(bin)
        .args(["check", "--timings"])
        .arg(&demo_path)
        .output()
        .unwrap();
    assert!(chk.status.success());
    let stderr = String::from_utf8_lossy(&chk.stderr);
    assert!(stderr.contains("borrowck"));
    assert!(stderr.contains("total"));

    let dump = Command::new(bin)
        .args(["dump", "mir"])
        .arg(&demo_path)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&demo_path);
    assert!(dump.status.success());
    let dump_out = String::from_utf8_lossy(&dump.stdout);
    assert!(dump_out.contains("Krp_Main_main"));
}

#[test]
fn rejects_use_after_move() {
    let err = check_err(
        r#"
        public class Boxed {
            private int v;
            public Boxed(int v) { this.v = v; }
            public int get() { return this.v; }
            public move int take() { return this.v; }
        }
        public class Main {
            public static void main() {
                var b = new Boxed(5);
                int x = b.take();
                int y = b.get();
            }
        }
        "#,
    );
    assert!(err.contains("use of moved value 'b'"), "got:\n{}", err);
}

#[test]
fn rejects_conditional_branch_move() {
    let err = check_err(
        r#"
        public class Boxed {
            private int v;
            public Boxed(int v) { this.v = v; }
            public int get() { return this.v; }
            public move int take() { return this.v; }
        }
        public class Main {
            public static void main() {
                var b = new Boxed(5);
                if (true) {
                    int x = b.take();
                }
                int y = b.get();
            }
        }
        "#,
    );
    assert!(
        err.contains("use of possibly-moved value 'b'"),
        "got:\n{}",
        err
    );
}

#[test]
fn rejects_move_inside_loop() {
    let err = check_err(
        r#"
        public class Boxed {
            private int v;
            public Boxed(int v) { this.v = v; }
            public move int take() { return this.v; }
        }
        public class Main {
            public static void main() {
                var b = new Boxed(5);
                mut int i = 0;
                while (i < 2) {
                    int x = b.take();
                    i += 1;
                }
            }
        }
        "#,
    );
    assert!(
        err.contains("moved inside loop in previous iteration"),
        "got:\n{}",
        err
    );
}

#[test]
fn rejects_mutation_while_borrowed_and_allows_after_scope() {
    let err = check_err(
        r#"
        public class Counter {
            private int n;
            public Counter() { this.n = 0; }
            public int get() { return this.n; }
            public mut void inc() { this.n += 1; }
        }
        public class Main {
            public static void main() {
                mut var c = new Counter();
                var r = &c;
                c.inc();
                int x = r.get();
            }
        }
        "#,
    );
    assert!(
        err.contains("cannot mutate 'c' while immutable borrow 'r' is active"),
        "got:\n{}",
        err
    );

    full_check(
        r#"
        public class Counter {
            private int n;
            public Counter() { this.n = 0; }
            public mut void inc() { this.n += 1; }
        }
        public class Main {
            public static void main() {
                mut var c = new Counter();
                {
                    var r = &c;
                }
                c.inc();
            }
        }
        "#,
    )
    .expect("scoped borrow in inner block should expire cleanly");
}

#[test]
fn rejects_dangling_reference_return_but_allows_this_and_param_ref() {
    let err = check_err(
        r#"
        public class Main {
            public static &String bad() {
                String local = "boom";
                return &local;
            }
            public static void main() {}
        }
        "#,
    );
    assert!(
        err.contains("cannot return reference to local variable"),
        "got:\n{}",
        err
    );

    full_check(
        r#"
        public class User {
            private String name;
            public User(String name) { this.name = name; }
            public &String getName() { return &this.name; }
        }
        public class Main {
            public static &String identity(&String s) { return s; }
            public static void main() {}
        }
        "#,
    )
    .expect("returning &this.field and ref param should be valid");
}

#[test]
fn rejects_mut_method_on_immutable_var() {
    let err = check_err(
        r#"
        public class Counter {
            private int n;
            public Counter() { this.n = 0; }
            public mut void inc() { this.n += 1; }
        }
        public class Main {
            public static void main() {
                var c = new Counter();
                c.inc();
            }
        }
        "#,
    );
    assert!(
        err.contains("cannot mutate immutable variable 'c'"),
        "got:\n{}",
        err
    );
}

#[test]
fn rejects_double_mut_borrow_aliasing() {
    let err = check_err(
        r#"
        public class Acc {
            private int n;
            public Acc(int n) { this.n = n; }
            public static void swap(&mut Acc a, &mut Acc b) {}
        }
        public class Main {
            public static void main() {
                mut var a = new Acc(10);
                Acc.swap(&mut a, &mut a);
            }
        }
        "#,
    );
    assert!(
        err.contains("cannot borrow 'a' as mutable because it is already borrowed"),
        "got:\n{}",
        err
    );
}

#[test]
fn rejects_non_exhaustive_enum_switch() {
    let err = check_err(
        r#"
        public enum Color { Red, Green, Blue }
        public class Main {
            public static void main() {
                var c = Color.Red;
                int x = switch (c) {
                    Color.Red -> 1,
                    Color.Green -> 2,
                };
            }
        }
        "#,
    );
    assert!(
        err.contains("non-exhaustive 'switch' on enum 'Color': missing variant(s): Blue"),
        "got:\n{}",
        err
    );
}

#[test]
fn rejects_null_on_non_nullable_and_stored_ref_field() {
    let err1 = check_err(
        r#"
        public class Main {
            public static void main() {
                String s = null;
            }
        }
        "#,
    );
    assert!(err1.contains("type mismatch"), "got:\n{}", err1);

    let err2 = check_err(
        r#"
        public class Holder {
            private &String r;
        }
        public class Main {
            public static void main() {}
        }
        "#,
    );
    assert!(
        err2.contains("cannot hold a reference type"),
        "got:\n{}",
        err2
    );
}

#[test]
fn runs_02_enums_and_errors_native_end_to_end() {
    let src = r#"
public enum ApiError {
    NotFound(String resource),
    Unauthorized,
    InvalidInput(String field, String reason);

    public String describe() {
        return switch (this) {
            ApiError.NotFound(res) -> "Bulunamadi: " + res,
            ApiError.Unauthorized -> "Yetkisiz erisim",
            ApiError.InvalidInput(field, reason) -> field + " gecersiz: " + reason,
        };
    }
}

public enum HttpResponse {
    Ok(String body),
    Redirect(String location, int status),
    Empty;

    public int statusCode() {
        return switch (this) {
            HttpResponse.Ok(body) -> 200,
            HttpResponse.Redirect(loc, status) -> status,
            HttpResponse.Empty -> 204,
        };
    }
}

public class User {
    public int id;
    public String name;
    public String? email;

    public User(int id, String name, String? email) {
        this.id = id;
        this.name = name;
        this.email = email;
    }
}

public class UserService {
    public static User findUser(int id) throws ApiError {
        if (id <= 0) {
            throw ApiError.InvalidInput("id", "pozitif olmali");
        }
        if (id == 1) {
            return new User(1, "Ada", "ada@example.com");
        }
        if (id == 2) {
            return new User(2, "Alan", null);
        }
        throw ApiError.NotFound("user/" + id);
    }

    public static HttpResponse handleRequest(int userId) {
        try {
            User user = UserService.findUser(userId);
            String contact = user.email ?: "eposta-yok";
            return HttpResponse.Ok(user.name + " <" + contact + ">");
        } catch (ApiError err) {
            Console.println("Hata: " + err.describe());
            return HttpResponse.Empty;
        }
    }
}

public class Main {
    public static void main() {
        HttpResponse res = UserService.handleRequest(2);
        Console.println("HTTP " + res.statusCode());
        switch (res) {
            HttpResponse.Ok(body) -> Console.println("200 OK -> " + body),
            HttpResponse.Redirect(location, status) -> Console.println(status + " -> " + location),
            HttpResponse.Empty -> Console.println("204 No Content"),
        }
    }
}
"#;
    let demo_path = write_temp_krp("enums_errors", src);
    let bin = env!("CARGO_BIN_EXE_krelpin");

    let output = Command::new(bin)
        .args(["run", "--release", "-W"])
        .arg(&demo_path)
        .output()
        .expect("failed to run enums_errors");
    let _ = std::fs::remove_file(&demo_path);

    assert!(
        output.status.success(),
        "enums_errors failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("200 OK -> Alan <eposta-yok>"), "got:\n{}", stdout);
}

#[test]
fn supports_class_based_exceptions_and_drop_on_throw() {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let src = r#"
        public class DbError {
            public int code;
            public String msg;
            public DbError(int code, String msg) {
                this.code = code;
                this.msg = msg;
            }
        }
        public class Guard {
            private String name;
            public Guard(String name) { this.name = name; }
            public mut void drop() {
                Console.println("dropped:" + this.name);
            }
        }
        public class Repo {
            public static int query(int id) throws DbError {
                var g = new Guard("conn");
                if (id < 0) {
                    throw new DbError(400, "negatif id");
                }
                return id * 10;
            }
        }
        public class Main {
            public static void main() {
                try {
                    int v = Repo.query(-1);
                    Console.println(v);
                } catch (DbError e) {
                    Console.println("caught:" + e.code + ":" + e.msg);
                }
            }
        }
    "#;
    let tmp = std::env::temp_dir().join(format!("krelpin_exc_test_{}.krp", std::process::id()));
    std::fs::write(&tmp, src).unwrap();

    let output = Command::new(bin)
        .args(["run", "-W"])
        .arg(&tmp)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&tmp);

    assert!(
        output.status.success(),
        "class exception test failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("dropped:conn"), "got:\n{}", stdout);
    assert!(stdout.contains("caught:400:negatif id"), "got:\n{}", stdout);
}

#[test]
fn rejects_unhandled_throwing_call() {
    let err = check_err(
        r#"
        public class MyErr {
            public String msg;
            public MyErr(String msg) { this.msg = msg; }
        }
        public class Main {
            public static void risky() throws MyErr {
                throw new MyErr("boom");
            }
            public static void main() {
                Main.risky();
            }
        }
        "#,
    );
    assert!(
        err.contains("unhandled call to throwing method 'risky'"),
        "got:\n{}",
        err
    );
}
