use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn krelpin_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_krelpin"))
}

fn check_fails(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("krelpin_v06_{}_{}", name, std::process::id()));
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
        "expected '{}' to fail borrowck, but it SUCCEEDED!\nstdout: {}\nstderr: {}",
        name,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn run_ok(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("krelpin_v06_{}_{}", name, std::process::id()));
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
fn borrowck_rustc_soundness_rejections() {
    let err_e0597_block = check_fails(
        "e0597_inner_block_escape",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                String outer = "long";
                mut var r = &outer;
                {
                    String inner = "short";
                    r = &inner;
                }
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_e0597_block.contains("does not live long enough"),
        "got:\n{}",
        err_e0597_block
    );

    let err_e0597_if = check_fails(
        "e0597_if_escape",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                String outer = "long";
                mut var r = &outer;
                if (true) {
                    String inner = "short";
                    r = &inner;
                }
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_e0597_if.contains("does not live long enough"),
        "got:\n{}",
        err_e0597_if
    );

    let err_e0597_loop = check_fails(
        "e0597_loop_break_escape",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                String outer = "long";
                mut var r = &outer;
                for (mut int i = 0; i < 3; i += 1) {
                    String inner = "loop_" + i;
                    r = &inner;
                    break;
                }
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_e0597_loop.contains("does not live long enough"),
        "got:\n{}",
        err_e0597_loop
    );

    let err_mut_reborrow_alias = check_fails(
        "mut_reborrow_alias",
        r#"
        public class Counter {
            public int n;
            public Counter(int n) { this.n = n; }
            public mut void inc() { this.n += 1; }
        }
        public class Main {
            public static void main() {
                mut var c = new Counter(0);
                mut var r1 = &mut c;
                mut var r2 = r1;
                r1.inc();
                r2.inc();
            }
        }
        "#,
    );
    assert!(
        err_mut_reborrow_alias.contains("cannot mutate")
            || err_mut_reborrow_alias.contains("already mutably borrowed")
            || err_mut_reborrow_alias.contains("mutable borrow"),
        "got:\n{}",
        err_mut_reborrow_alias
    );

    let err_closure_move = check_fails(
        "closure_moves_owned_capture",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                String s = "owned";
                var f = () -> s.len();
                Console.println(&s);
                int n = f();
            }
        }
        "#,
    );
    assert!(
        err_closure_move.contains("moved"),
        "got:\n{}",
        err_closure_move
    );

    let err_closure_ref = check_fails(
        "closure_cannot_capture_ref",
        r#"
        public class Main {
            public static void main() {
                String s = "local";
                var r = &s;
                var f = () -> r.len();
                int n = f();
            }
        }
        "#,
    );
    assert!(
        err_closure_ref.contains("cannot capture borrowed reference"),
        "got:\n{}",
        err_closure_ref
    );

    let err_wrap_nullable = check_fails(
        "wrap_nullable_moves_owned",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                String s = "hello";
                String? opt = s;
                Console.println(&s);
            }
        }
        "#,
    );
    assert!(
        err_wrap_nullable.contains("moved"),
        "got:\n{}",
        err_wrap_nullable
    );

    let err_elvis_move = check_fails(
        "elvis_moves_owned_nullable",
        r#"
        public class Main {
            public static void main() {
                String? opt = "hello";
                String val = opt ?: "fallback";
                bool wasNull = opt == null;
            }
        }
        "#,
    );
    assert!(
        err_elvis_move.contains("moved"),
        "got:\n{}",
        err_elvis_move
    );

    let err_vec_idx_move = check_fails(
        "vec_index_move_rejected",
        r#"
        public class Main {
            public static void main() {
                mut Vec<String> v = new Vec<String>();
                v.push("alpha");
                String s = v[0];
            }
        }
        "#,
    );
    assert!(
        err_vec_idx_move.contains("cannot move out of index"),
        "got:\n{}",
        err_vec_idx_move
    );

    let err_vec_borrow_push = check_fails(
        "vec_elem_borrow_blocks_push",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                mut Vec<String> v = new Vec<String>();
                v.push("alpha");
                var r = &v[0];
                v.push("beta");
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_vec_borrow_push.contains("cannot mutate 'v' while immutable borrow 'r' is active"),
        "got:\n{}",
        err_vec_borrow_push
    );

    let err_vec_borrow_pop = check_fails(
        "vec_elem_borrow_blocks_pop",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                mut Vec<String> v = new Vec<String>();
                v.push("alpha");
                var r = &v[0];
                String? popped = v.pop();
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_vec_borrow_pop.contains("cannot mutate 'v' while immutable borrow 'r' is active"),
        "got:\n{}",
        err_vec_borrow_pop
    );

    let err_e0505_call = check_fails(
        "e0505_same_call_move_and_borrow",
        r#"
        public class Util {
            public static int takeAndBorrow(String a, &String b) {
                return a.len() + b.len();
            }
        }
        public class Main {
            public static void main() {
                String s = "hello";
                int n = Util.takeAndBorrow(s, &s);
            }
        }
        "#,
    );
    assert!(
        err_e0505_call.contains("already borrowed")
            || err_e0505_call.contains("moved")
            || err_e0505_call.contains("cannot borrow"),
        "got:\n{}",
        err_e0505_call
    );

    let err_e0505_rev = check_fails(
        "e0505_same_call_borrow_and_move",
        r#"
        public class Util {
            public static int borrowAndTake(&String a, String b) {
                return a.len() + b.len();
            }
        }
        public class Main {
            public static void main() {
                String s = "hello";
                int n = Util.borrowAndTake(&s, s);
            }
        }
        "#,
    );
    assert!(
        err_e0505_rev.contains("already borrowed") || err_e0505_rev.contains("cannot borrow"),
        "got:\n{}",
        err_e0505_rev
    );

    let err_e0506_overwrite = check_fails(
        "e0506_overwrite_while_borrowed",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                mut String s = "old";
                var r = &s;
                s = "new";
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_e0506_overwrite.contains("cannot mutate 's' while immutable borrow 'r' is active"),
        "got:\n{}",
        err_e0506_overwrite
    );

    let err_e0506_struct_overwrite = check_fails(
        "e0506_overwrite_struct_while_field_borrowed",
        r#"
        import std.io.Console;
        public class Holder {
            public String first;
            public String second;
            public Holder(String a, String b) { this.first = a; this.second = b; }
        }
        public class Main {
            public static void main() {
                mut var h = new Holder("a", "b");
                var r = &h.first;
                h = new Holder("c", "d");
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_e0506_struct_overwrite.contains("cannot mutate 'h' while immutable borrow 'r' is active"),
        "got:\n{}",
        err_e0506_struct_overwrite
    );

    let err_e0507_ref_param_field = check_fails(
        "e0507_move_field_behind_ref_param",
        r#"
        public class Holder {
            public String name;
            public Holder(String n) { this.name = n; }
        }
        public class Main {
            public static String steal(&Holder h) {
                return h.name;
            }
            public static void main() {}
        }
        "#,
    );
    assert!(
        err_e0507_ref_param_field.contains("behind a reference"),
        "got:\n{}",
        err_e0507_ref_param_field
    );

    let err_ternary_ref = check_fails(
        "ternary_ref_joins_both_borrows",
        r#"
        import std.io.Console;
        public class Main {
            public static void main() {
                mut String a = "one";
                mut String b = "two";
                var r = true ? &a : &b;
                b.push("!");
                Console.println(r);
            }
        }
        "#,
    );
    assert!(
        err_ternary_ref.contains("cannot mutate 'b' while immutable borrow 'r' is active"),
        "got:\n{}",
        err_ternary_ref
    );

    let err_dangling_ternary_return = check_fails(
        "dangling_ternary_return_ref",
        r#"
        public class Main {
            public static &String bad(&String param, bool flag) {
                String local = "boom";
                var r = flag ? param : &local;
                return r;
            }
            public static void main() {}
        }
        "#,
    );
    assert!(
        err_dangling_ternary_return.contains("cannot return reference to local"),
        "got:\n{}",
        err_dangling_ternary_return
    );
}

#[test]
fn borrowck_nll_reborrow_and_vec_index_borrow_allowed() {
    let stdout = run_ok(
        "nll_reborrow_and_vec_borrow",
        r#"
        import std.io.Console;
        import core.exception.Assert;

        public class Counter {
            private int value;
            public Counter(int v) { this.value = v; }
            public mut void inc() { this.value += 1; }
            public int get() { return this.value; }
        }

        public class Main {
            public static void main() {
                mut var c = new Counter(10);
                mut var r1 = &mut c;
                mut var r2 = r1;
                r2.inc();
                r2.inc();
                r1.inc();
                Assert.eqInt(c.get(), 13);

                mut Vec<String> names = new Vec<String>();
                names.push("alpha");
                names.push("beta");
                var first = &names[0];
                Assert.eqStr(first, "alpha");
                mut var second = &mut names[1];
                second.push("!");
                names.push("gamma");
                Assert.eqInt(names.len(), 3);
                Assert.eqStr(&names[1], "beta!");
                Console.println("nll-ok");
            }
        }
        "#,
    );
    assert_eq!(stdout.trim(), "nll-ok");
}

#[test]
fn zero_leak_raii_drop_glue_stress_test() {
    let stdout = run_ok(
        "zero_leak_raii_stress",
        r#"
        import alloc.collections.LinkedList;
        import alloc.collections.Pair;
        import alloc.collections.Stack;
        import std.io.Console;
        import core.exception.Assert;

        public class Boom {
            public String reason;
            public Boom(String reason) { this.reason = reason; }
        }

        public class Node {
            public String label;
            public Box<Node>? next;
            public Node(String label, Box<Node>? next) {
                this.label = label;
                this.next = next;
            }
        }

        public class Tracked {
            public static mut int dropCount = 0;
            private String name;
            private Vec<String> tags;

            public Tracked(String name) {
                this.name = name;
                mut Vec<String> t = new Vec<String>();
                t.push("t1_" + &this.name);
                t.push("t2_" + &this.name);
                this.tags = t;
            }

            public mut void drop() {
                Tracked.dropCount += 1;
            }
        }

        public enum Payload {
            Empty,
            Text(String body),
            Bundle(String title, Vec<String> items);
        }

        public class Stress {
            public static void sink(String s) {
                int _n = s.len();
            }

            public static String makeTemp(int i) {
                return "temp_" + i + "_" + (i * 2);
            }

            public static String mayFail(int i) throws Boom {
                String local = "unwind_" + i;
                mut Vec<String> buf = new Vec<String>();
                buf.push("a_" + i);
                buf.push("b_" + i);
                var tracked = new Tracked("tr_" + i);
                if (i % 2 == 0) {
                    throw new Boom("boom_" + i);
                }
                return local + "_" + buf.len();
            }

            public static void runWorkload() {
                for (mut int i = 0; i < 150; i += 1) {
                    mut String s = "iter_" + i + "_val_" + (i * 1.5);
                    s.push("_tail");
                    String upper = s.trim().toUpper();
                    Assert.isTrue(upper.startsWith("ITER_"), "startsWith");
                    s = s + "_reassigned_" + i;
                    s = "fresh_" + i;

                    if (i % 2 == 0) {
                        Stress.sink(s);
                    }
                    if (i % 3 == 0) {
                        s = "reborn_" + i;
                    }

                    Stress.makeTemp(i);

                    mut Vec<String> vs = new Vec<String>();
                    vs.push("one_" + i);
                    vs.push("two_" + i);
                    vs.push("three_" + i);
                    vs.set(1, "TWO_" + i);
                    String? g0 = vs.get(0);
                    String g0v = g0 ?: ("never_" + i);
                    Assert.isTrue(g0v.startsWith("one_"), "get cloned");
                    var sl = vs.slice(0, 2);
                    Assert.eqInt(sl.len(), 2);
                    var filt = vs.filter((x) -> x.len() > 4);
                    Assert.isTrue(filt.len() >= 1, "filter");
                    String? rem = vs.remove(0);
                    Assert.isTrue(rem != null, "remove");
                    vs.clear();
                    vs.push("after_clear_" + i);

                    mut Vec<Vec<String>> nested = new Vec<Vec<String>>();
                    mut Vec<String> inner = new Vec<String>();
                    inner.push("nest_" + i);
                    nested.push(inner);

                    mut HashMap<String, String> map = new HashMap<String, String>();
                    String k1 = "k1_" + i;
                    map.put(k1, "v1_" + i);
                    map.put("k1_" + i, "v1_updated_" + i);
                    String k2 = "k2_" + i;
                    map.put(&k2, "v2_" + i);
                    String got = map.get(&k2) ?: ("fallback_" + i);
                    Assert.eqStr(&got, "v2_" + i);
                    var ks = map.keys();
                    var vals = map.values();
                    Assert.eqInt(ks.len(), 2);
                    Assert.eqInt(vals.len(), 2);
                    String? removed = map.remove("k1_" + i);
                    Assert.isTrue(removed != null, "map remove");
                    map.clear();
                    map.put("final_" + i, "ok_" + i);

                    mut HashSet<String> set = new HashSet<String>();
                    String e1 = "e1_" + i;
                    set.insert(e1);
                    set.insert("e1_" + i);
                    String e2 = "e2_" + i;
                    set.insert(&e2);
                    Assert.eqInt(set.len(), 2);
                    var sv = set.toVec();
                    Assert.eqInt(sv.len(), 2);
                    set.remove("e1_" + i);
                    set.clear();
                    set.insert("end_" + i);

                    mut Box<Node>? chain = null;
                    for (mut int j = 0; j < 6; j += 1) {
                        chain = new Box<Node>(new Node("n_" + i + "_" + j, chain));
                    }

                    mut var list = new LinkedList<String>();
                    list.pushFront("a_" + i);
                    list.pushFront("b_" + i);
                    String popped = list.popFront() ?: "";
                    Assert.eqStr(&popped, "b_" + i);

                    mut var stack = new Stack<String>();
                    stack.push("s1_" + i);
                    stack.push("s2_" + i);
                    String top = stack.pop() ?: "";
                    Assert.eqStr(&top, "s2_" + i);

                    var pair = new Pair<String, String>("left_" + i, "right_" + i);
                    var swapped = pair.swap();
                    String firstOnly = swapped.intoFirst();
                    Assert.eqStr(&firstOnly, "right_" + i);

                    Payload p1 = Payload.Text("hello_" + i);
                    int len1 = switch (p1) {
                        Payload.Text(txt) -> txt.len(),
                        _ -> 0
                    };
                    Assert.isTrue(len1 > 0, "enum switch");

                    mut Vec<String> bvec = new Vec<String>();
                    bvec.push("item_" + i);
                    Payload p2 = Payload.Bundle("title_" + i, bvec);
                    int wild = switch (p2) {
                        Payload.Empty -> 1,
                        _ -> 2
                    };
                    Assert.eqInt(wild, 2);

                    try {
                        String ok = Stress.mayFail(i);
                        Assert.isTrue(ok.startsWith("unwind_"), "ok path");
                    } catch (Boom b) {
                        Assert.isTrue(b.reason.startsWith("boom_"), "catch path");
                    }

                    mut int k = 0;
                    while (k < 4) {
                        String loopTmp = "loop_" + i + "_" + k;
                        k += 1;
                        if (k == 2) {
                            continue;
                        }
                        if (k == 3) {
                            break;
                        }
                        Assert.isTrue(loopTmp.len() > 0, "loopTmp");
                    }

                    bool sc = (i < 0) && (("never_alloc_" + i).len() > 0);
                    Assert.isFalse(sc, "short circuit and");
                    bool sc2 = (i >= 0) || (("never_alloc2_" + i).len() > 0);
                    Assert.isTrue(sc2, "short circuit or");
                }
            }
        }

        public class Main {
            public static void main() {
                long before = Assert.liveAllocs();
                Stress.runWorkload();
                long after = Assert.liveAllocs();
                Assert.eqInt(Tracked.dropCount, 150);
                Assert.eqLong(after, before);
                Console.println("zero-leak-ok:" + before + ":" + after + ":" + Tracked.dropCount);
            }
        }
        "#,
    );
    assert!(
        stdout.trim().starts_with("zero-leak-ok:"),
        "unexpected stdout:\n{}",
        stdout
    );
    let parts: Vec<&str> = stdout.trim().split(':').collect();
    assert_eq!(parts[1], parts[2], "leaked allocations! stdout={}", stdout);
    assert_eq!(parts[3], "150", "drop count mismatch! stdout={}", stdout);
}
