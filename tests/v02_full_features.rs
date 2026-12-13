use std::fs;
use std::process::Command;

fn run_krp_source(tag: &str, src: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let tmp = std::env::temp_dir().join(format!("krelpin_{}_{}.krp", tag, std::process::id()));
    fs::write(&tmp, src).unwrap();
    let output = Command::new(bin).args(["run"]).arg(&tmp).output().unwrap();
    let _ = fs::remove_file(&tmp);
    assert!(
        output.status.success(),
        "krelpin run failed for {}:\n{}",
        tag,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn check_krp_fails(tag: &str, src: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let tmp = std::env::temp_dir().join(format!("krelpin_err_{}_{}.krp", tag, std::process::id()));
    fs::write(&tmp, src).unwrap();
    let output = Command::new(bin).args(["check"]).arg(&tmp).output().unwrap();
    let _ = fs::remove_file(&tmp);
    assert!(
        !output.status.success(),
        "expected krelpin check to fail for {}, but it passed",
        tag
    );
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn core_design_programs_compile_and_run_natively() {
    let cases = [
        (
            "basics_and_oop",
            r#"
            public interface Printable {
                String toText();
                default void printLine() { Console.println(this.toText()); }
            }
            public class BankAccount implements Printable {
                private String owner;
                private long balanceCents;
                public BankAccount(String owner, long initialCents) {
                    this.owner = owner;
                    this.balanceCents = initialCents;
                }
                public long getBalance() { return this.balanceCents; }
                public mut void deposit(long amount) { this.balanceCents += amount; }
                public move long closeAndWithdrawAll() { return this.balanceCents; }
                public String toText() { return "Account(" + this.owner + ": " + this.balanceCents + "c)"; }
            }
            public class BankService {
                public static void transfer(&mut BankAccount from, &mut BankAccount to, long amount) {
                    if (from.getBalance() >= amount) {
                        from.deposit(-amount);
                        to.deposit(amount);
                    }
                }
            }
            public class Main {
                public static void main() {
                    mut var alice = new BankAccount("Alice", 1000);
                    mut var bob = new BankAccount("Bob", 500);
                    BankService.transfer(&mut alice, &mut bob, 250);
                    alice.printLine();
                    bob.printLine();
                    long finalBalance = alice.closeAndWithdrawAll();
                    Console.println("Kapanan bakiye: " + finalBalance);
                }
            }
            "#,
            "Account(Bob: 750c)",
        ),
        (
            "generics_and_ownership",
            r#"
            public interface Drop { mut void drop(); }
            public class Node<T> {
                public T value;
                public Box<Node<T>>? next;
                public Node(T value, Box<Node<T>>? next) { this.value = value; this.next = next; }
            }
            public class LinkedStack<T> {
                private Box<Node<T>>? head;
                private int count;
                public LinkedStack() { this.head = null; this.count = 0; }
                public mut void push(T value) {
                    Box<Node<T>>? oldHead = this.head;
                    this.head = new Box(new Node<T>(value, oldHead));
                    this.count += 1;
                }
                public mut T? pop() {
                    if (this.head == null) { return null; }
                    Node<T> node = this.head.unbox();
                    this.head = node.next;
                    this.count -= 1;
                    return node.value;
                }
                public int len() { return this.count; }
            }
            public class FileHandle implements Drop {
                private String path;
                public FileHandle(String path) { this.path = path; }
                public mut void drop() { Console.println("Dosya otomatik kapatildi: " + this.path); }
            }
            public class Main {
                public static void main() {
                    mut var stack = new LinkedStack<int>();
                    stack.push(10);
                    stack.push(20);
                    stack.push(30);
                    var top = stack.pop() ?: -1;
                    Console.println("Pop: " + top + ", kalan: " + stack.len());
                    { var file = new FileHandle("config.toml"); }
                }
            }
            "#,
            "Pop: 30, kalan: 2",
        ),
        (
            "annotation_macros",
            r#"
            public macro @Route {
                private String method;
                private String path;
                public Route(String method, String path) { this.method = method; this.path = path; }
                public void onMethod(&mut MethodContext ctx) {
                    Compiler.registerRoute(this.method, this.path, ctx.symbol());
                }
            }
            @Getters
            @Builder
            public class Product {
                private int id;
                private String title;
                private long priceCents;
                public Product(int id, String title, long priceCents) {
                    this.id = id; this.title = title; this.priceCents = priceCents;
                }
            }
            public class ProductController {
                @Route("GET", "/products")
                public String listProducts() { return "[]"; }
            }
            public class Main {
                public static void main() {
                    var p = new Product(1, "Mechanical Keyboard", 12900);
                    Console.println("Urun: " + p.getTitle());
                }
            }
            "#,
            "Urun: Mechanical Keyboard",
        ),
    ];

    for (name, src, expected_substr) in cases {
        let stdout = run_krp_source(name, src);
        assert!(
            stdout.contains(expected_substr),
            "case {} stdout did not contain '{}', got:\n{}",
            name,
            expected_substr,
            stdout
        );
    }
}

#[test]
fn dyn_interface_vtable_dispatch_works_at_runtime() {
    let out = run_krp_source(
        "dyn_dispatch",
        r#"
        public interface Greeter {
            String greet();
        }
        public class Dog implements Greeter {
            private String name;
            public Dog(String name) { this.name = name; }
            public String greet() { return "Hav: " + this.name; }
        }
        public class Cat implements Greeter {
            private String name;
            public Cat(String name) { this.name = name; }
            public String greet() { return "Miyav: " + this.name; }
        }
        public class Main {
            public static void say(&dyn Greeter g) {
                Console.println(g.greet());
            }
            public static void main() {
                var d = new Dog("Karabas");
                var c = new Cat("Pamuk");
                Main.say(&d);
                Main.say(&c);
            }
        }
        "#,
    );
    assert!(out.contains("Hav: Karabas"), "got:\n{}", out);
    assert!(out.contains("Miyav: Pamuk"), "got:\n{}", out);
}

#[test]
fn builtin_data_and_builder_macros_eliminate_java_boilerplate() {
    let out = run_krp_source(
        "builtin_data_builder",
        r#"
        @AllArgsConstructor
        @Getters
        @ToString
        @Equals
        @Builder
        public class Person {
            private int id;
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

            public static void main() {
                var p = new Person(7, "Ada");
                Console.println(p.getName());
                Console.println(p.toString());

                Person.Builder b = Person.builder();
                var p2 = b.id(42).name("Grace").build();
                Console.println(p2.toString());

                var p3 = p2.toBuilder().id(99).build();
                Console.println(p3.toString());

                var t = Testing.builder().test(31).test2("Naber").build();
                Console.println(t.getTest2());
                var t2 = t.toBuilder().test(62).build();
                Console.println("" + t2.getTest() + ":" + t2.getTest2());
            }
        }
        "#,
    );
    assert!(out.contains("Ada"), "got:\n{}", out);
    assert!(out.contains("Person(id=7, name=Ada)"), "got:\n{}", out);
    assert!(out.contains("Person(id=42, name=Grace)"), "got:\n{}", out);
    assert!(out.contains("Person(id=99, name=Grace)"), "got:\n{}", out);
    assert!(out.contains("Naber"), "got:\n{}", out);
    assert!(out.contains("62:Naber"), "got:\n{}", out);
}

#[test]
fn multi_file_import_works() {
    let dir = std::env::temp_dir().join(format!("krelpin_mod_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let math_path = dir.join("math.krp");
    let main_path = dir.join("main.krp");

    fs::write(
        &math_path,
        r#"
        public class MathUtil {
            public static int square(int x) { return x * x; }
        }
        "#,
    )
    .unwrap();
    fs::write(
        &main_path,
        r#"
        import "math.krp";
        public class Main {
            public static void main() {
                Console.println("sq=" + MathUtil.square(9));
            }
        }
        "#,
    )
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_krelpin");
    let out = Command::new(bin)
        .args(["run"])
        .arg(&main_path)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);

    assert!(
        out.status.success(),
        "import test failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("sq=81"));
}

#[test]
fn safe_call_and_break_continue_with_drop_work() {
    let out = run_krp_source(
        "safe_and_loops",
        r#"
        public class Profile {
            public String? nick;
            public Profile(String? nick) { this.nick = nick; }
        }
        public class Tag {
            private int id;
            public Tag(int id) { this.id = id; }
            public mut void drop() { Console.println("drop:" + this.id); }
        }
        public class Main {
            public static void main() {
                Profile? empty = null;
                String n1 = empty?.nick ?: "misafir";
                Console.println("n1=" + n1);

                Profile? p = new Profile("krelpin");
                String n2 = p?.nick ?: "misafir";
                Console.println("n2=" + n2);

                mut int i = 0;
                while (i < 5) {
                    i += 1;
                    var t = new Tag(i);
                    if (i == 2) {
                        continue;
                    }
                    if (i == 3) {
                        break;
                    }
                    Console.println("iter:" + i);
                }
            }
        }
        "#,
    );
    assert!(out.contains("n1=misafir"), "got:\n{}", out);
    assert!(out.contains("n2=krelpin"), "got:\n{}", out);
    assert!(out.contains("iter:1"), "got:\n{}", out);
    assert!(out.contains("drop:1"), "got:\n{}", out);
    assert!(out.contains("drop:2"), "got:\n{}", out);
    assert!(out.contains("drop:3"), "got:\n{}", out);
    assert!(!out.contains("iter:2"), "got:\n{}", out);
    assert!(!out.contains("iter:3"), "got:\n{}", out);
}

#[test]
fn fmt_and_validation_errors_work() {
    let err_iface = check_krp_fails(
        "missing_iface_method",
        r#"
        public interface Foo { int bar(); }
        public class Bad implements Foo {}
        public class Main { public static void main() {} }
        "#,
    );
    assert!(err_iface.contains("must implement method 'bar'"), "got:\n{}", err_iface);

    let err_macro = check_krp_fails(
        "wrong_macro_target",
        r#"
        public macro @OnlyMethod {
            public void onMethod(&mut MethodContext ctx) {}
        }
        @OnlyMethod
        public class Bad {}
        public class Main { public static void main() {} }
        "#,
    );
    assert!(
        err_macro.contains("cannot be applied to a class"),
        "got:\n{}",
        err_macro
    );

    let err_break = check_krp_fails(
        "break_outside_loop",
        r#"
        public class Main {
            public static void main() { break; }
        }
        "#,
    );
    assert!(
        err_break.contains("'break' used outside of a loop"),
        "got:\n{}",
        err_break
    );
}

#[test]
fn enum_methods_and_pure_krelpin_std_math_work() {
    let out = run_krp_source(
        "enum_methods_std",
        r#"
        public enum Shape {
            Square(int side),
            Rect(int w, int h);

            public int area() {
                return switch (this) {
                    Shape.Square(s) -> s * s,
                    Shape.Rect(w, h) -> w * h,
                };
            }
        }
        public class Main {
            public static void main() {
                var a = Shape.Square(6);
                var b = Shape.Rect(4, 9);
                Console.println("a=" + a.area() + ",b=" + b.area());
                Console.println("clamp=" + Math.clamp(-5, 0, 10) + ",abs=" + Math.abs(-42));
            }
        }
        "#,
    );
    assert!(out.contains("a=36,b=36"), "got:\n{}", out);
    assert!(out.contains("clamp=0,abs=42"), "got:\n{}", out);
}

#[test]
fn string_instance_methods_work() {
    let out = run_krp_source(
        "string_methods",
        r#"
        public class Main {
            public static void main() {
                String empty = "";
                String word = "ab";
                String rep = word.repeat(3);
                Console.println("empty=" + empty.isEmpty() + ",nonEmpty=" + word.isEmpty());
                Console.println("rep=" + rep + ",len=" + rep.len());
            }
        }
        "#,
    );
    assert!(out.contains("empty=true,nonEmpty=false"), "got:\n{}", out);
    assert!(out.contains("rep=ababab,len=6"), "got:\n{}", out);
}

#[test]
fn std_three_layer_packages_and_no_std_work() {
    let out = run_krp_source(
        "std_packages",
        r#"
        import core.math.Math;
        import alloc.collections.Stack;
        import std.io.Console;

        public class Main {
            public static void main() {
                mut var st = new Stack<int>();
                st.push(10);
                st.push(20);
                var top = st.pop() ?: -1;
                Console.println("top=" + top + ",pow=" + Math.pow(2, 5));
            }
        }
        "#,
    );
    assert!(out.contains("top=20,pow=32"), "got:\n{}", out);

    let reexport_out = run_krp_source(
        "std_reexport",
        r#"
        import std.collections.Stack;
        public class Main {
            public static void main() {
                mut var st = new Stack<int>();
                st.push(99);
                Console.println(st.pop() ?: -1);
            }
        }
        "#,
    );
    assert!(reexport_out.contains("99"), "got:\n{}", reexport_out);

    let bin = env!("CARGO_BIN_EXE_krelpin");
    let nostd_ok = std::env::temp_dir().join(format!("krelpin_nostd_ok_{}.krp", std::process::id()));
    fs::write(
        &nostd_ok,
        r#"
        import core.math.Math;
        import alloc.collections.Stack;

        @NoStd
        public class Main {
            public static void main() {
                mut var st = new Stack<int>();
                st.push(Math.pow(2, 4));
                int v = st.pop() ?: 0;
            }
        }
        "#,
    )
    .unwrap();
    let res = Command::new(bin).args(["run"]).arg(&nostd_ok).output().unwrap();
    let _ = fs::remove_file(&nostd_ok);
    assert!(
        res.status.success(),
        "@NoStd program failed:\n{}",
        String::from_utf8_lossy(&res.stderr)
    );

    let nostd_err = check_krp_fails(
        "nostd_blocks_std",
        r#"
        import std.io.Console;
        @NoStd
        public class Main {
            public static void main() {
                Console.println("nope");
            }
        }
        "#,
    );
    assert!(
        nostd_err.contains("cannot import 'std.io.Console' in --no-std / @NoStd mode"),
        "got:\n{}",
        nostd_err
    );

    let nostd_cli = std::env::temp_dir().join(format!("krelpin_nostd_cli_{}.krp", std::process::id()));
    fs::write(
        &nostd_cli,
        r#"
        public class Main {
            public static void main() {
                Console.println("should fail under --no-std");
            }
        }
        "#,
    )
    .unwrap();
    let cli_res = Command::new(bin)
        .args(["check", "--no-std"])
        .arg(&nostd_cli)
        .output()
        .unwrap();
    let _ = fs::remove_file(&nostd_cli);
    assert!(!cli_res.status.success(), "--no-std should not load Console");

    let root = std::env::temp_dir().join(format!("krelpin_pkg_test_{}", std::process::id()));
    let app_dir = root.join("myapp");
    let util_dir = app_dir.join("util");
    let _ = fs::create_dir_all(&util_dir);

    fs::write(
        util_dir.join("Greeter.krp"),
        r#"
        package myapp.util;
        public class Greeter {
            public static String hello(String who) {
                return "Selam " + who;
            }
        }
        "#,
    )
    .unwrap();
    let main_file = app_dir.join("Main.krp");
    fs::write(
        &main_file,
        r#"
        package myapp;
        import myapp.util.Greeter;
        public class Main {
            public static void main() {
                Console.println(Greeter.hello("Paket"));
            }
        }
        "#,
    )
    .unwrap();

    let run = Command::new(bin).args(["run"]).arg(&main_file).output().unwrap();
    let _ = fs::remove_dir_all(&root);

    assert!(
        run.status.success(),
        "user package import failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(String::from_utf8_lossy(&run.stdout).contains("Selam Paket"));

    let err = check_krp_fails(
        "bad_std_pkg",
        r#"
        import std.nonexistent.Foo;
        public class Main { public static void main() {} }
        "#,
    );
    assert!(
        err.contains("unknown library type 'std.nonexistent.Foo'"),
        "got:\n{}",
        err
    );
}

#[test]
fn generic_console_and_bounded_static_methods_work() {
    let out = run_krp_source(
        "generic_methods",
        r#"
        public interface Formatter {
            String format();
        }

        @AllArgsConstructor
        @Getters
        @ToString
        @Equals
        public class Item implements Formatter {
            private int id;
            private String label;

            public String format() {
                return "[" + this.id + ":" + this.label + "]";
            }
        }

        public class Printer {
            public static void show<T: Formatter>(&T x) {
                Console.println(x.format());
            }
        }

        public class Main {
            public static void main() {
                Console.print("num=");
                Console.println(42);
                Console.print("flag=");
                Console.println(true);

                var item = new Item(3, "book");
                Printer.show(&item);
                Console.println(&item);
            }
        }
        "#,
    );
    assert!(out.contains("num=42"), "got:\n{}", out);
    assert!(out.contains("flag=true"), "got:\n{}", out);
    assert!(out.contains("[3:book]"), "got:\n{}", out);
    assert!(out.contains("Item(id=3, label=book)"), "got:\n{}", out);

    let bound_err = check_krp_fails(
        "generic_bound_violation",
        r#"
        public interface Formatter {
            String format();
        }
        public class Plain {
            public int x;
            public Plain(int x) { this.x = x; }
        }
        public class Printer {
            public static void show<T: Formatter>(&T x) {
                Console.println(x.format());
            }
        }
        public class Main {
            public static void main() {
                var p = new Plain(1);
                Printer.show(&p);
            }
        }
        "#,
    );
    assert!(
        bound_err.contains("does not satisfy interface bound 'Formatter'"),
        "got:\n{}",
        bound_err
    );
}
