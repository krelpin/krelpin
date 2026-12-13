use std::fs;
use std::process::Command;

fn run_krp(tag: &str, src: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let tmp = std::env::temp_dir().join(format!("krelpin_v05_{}_{}.krp", tag, std::process::id()));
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
    let tmp = std::env::temp_dir().join(format!("krelpin_v05_err_{}_{}.krp", tag, std::process::id()));
    fs::write(&tmp, src).unwrap();
    let out = Command::new(bin).args(["check"]).arg(&tmp).output().unwrap();
    let _ = fs::remove_file(&tmp);
    assert!(
        !out.status.success(),
        "expected check failure for {}, but succeeded",
        tag
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn primitive_widths_and_binary_io_work_end_to_end() {
    let tmp_dir = std::env::temp_dir().join(format!("krelpin_binio_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).unwrap();
    let bin_file = tmp_dir.join("payload.bin").display().to_string();
    let copy_file = tmp_dir.join("payload_copy.bin").display().to_string();

    let src = format!(
        r#"
        import core.exception.Assert;
        import core.math.Math;
        import std.encoding.Hex;
        import std.encoding.Base64;
        import std.fs.File;
        import std.fs.IoError;
        import std.net.IpAddress;
        import std.net.SocketAddress;
        import std.net.TcpListener;
        import std.net.TcpStream;
        import std.net.UdpSocket;
        import std.net.NetError;

        public class Main {{
            public static void main() {{
                byte b = 255;
                Assert.eqByte(b, 255);
                int widenedInt = b;
                Assert.eqInt(widenedInt, 255);
                long big = 5000000000;
                Assert.eqLong(big, 5000000000);
                float f32 = 1.5;
                double f64 = f32;
                Assert.eqDouble(f64, 1.5, 0.0001);
                byte narrowed = (300 & 255) as byte;
                Assert.eqByte(narrowed, 44);
                char ch = 'Z';
                Assert.eqInt(ch as int, 90);

                Vec<byte> raw = [0, 1, 127, 0, 255, 65, 66];
                Assert.eqInt(raw.len(), 7);
                Assert.eqByte(raw[0], 0);
                Assert.eqByte(raw[3], 0);
                Assert.eqByte(raw[4], 255);

                String s = "Hi!";
                Vec<byte> sb = s.toBytes();
                Assert.eqInt(sb.len(), 3);
                Assert.eqByte(sb[0], 72);
                Assert.eqByte(sb[1], 105);
                Assert.eqByte(sb[2], 33);
                String restored = String.fromBytes(&sb);
                Assert.eqStr(&restored, "Hi!");

                String hexStr = Hex.encodeBytes(&raw);
                Assert.eqStr(&hexStr, "00017f00ff4142");
                Vec<byte> hexDec = Hex.decodeBytes(&hexStr) ?: new Vec<byte>();
                Assert.eqInt(hexDec.len(), 7);
                Assert.eqByte(hexDec[0], 0);
                Assert.eqByte(hexDec[4], 255);

                String b64Str = Base64.encodeBytes(&raw);
                Vec<byte> b64Dec = Base64.decodeBytes(&b64Str) ?: new Vec<byte>();
                Assert.eqInt(b64Dec.len(), 7);
                Assert.eqByte(b64Dec[3], 0);
                Assert.eqByte(b64Dec[4], 255);

                String p1 = "{}";
                String p2 = "{}";
                try {{
                    File.writeBytes(&p1, &raw);
                    Assert.eqLong(File.size(&p1) ?: -1, 7);
                    File.copy(&p1, &p2);
                    Vec<byte> loaded = File.readBytes(&p2);
                    Assert.eqInt(loaded.len(), 7);
                    Assert.eqByte(loaded[0], 0);
                    Assert.eqByte(loaded[3], 0);
                    Assert.eqByte(loaded[4], 255);
                    Assert.eqByte(loaded[6], 66);
                }} catch (IoError e) {{
                    Assert.fail("binary file io failed");
                }}

                try {{
                    var bindAddr = new SocketAddress(IpAddress.localhost(), 0);
                    var listener = TcpListener.bind(&bindAddr);
                    int port = listener.localPort();
                    var dst = new SocketAddress(IpAddress.localhost(), port);
                    var client = TcpStream.connect(&dst);
                    var server = listener.accept();
                    int sent = client.writeBytes(&raw);
                    Assert.eqInt(sent, 7);
                    Vec<byte> got = server.readBytes(32);
                    Assert.eqInt(got.len(), 7);
                    Assert.eqByte(got[0], 0);
                    Assert.eqByte(got[4], 255);
                    listener.setNonBlocking(true);
                    server.setNonBlocking(true);

                    var u1 = UdpSocket.bind(&bindAddr);
                    var u2 = UdpSocket.bind(&bindAddr);
                    var u2Addr = new SocketAddress(IpAddress.localhost(), u2.localPort());
                    int usent = u1.sendBytesTo(&u2Addr, &raw);
                    Assert.eqInt(usent, 7);
                    Vec<byte> ugot = u2.receiveBytes(32);
                    Assert.eqInt(ugot.len(), 7);
                    Assert.eqByte(ugot[3], 0);
                    Assert.eqByte(ugot[4], 255);
                }} catch (NetError e) {{
                    Assert.fail("binary net io failed");
                }}

                Console.println("binio-ok");
            }}
        }}
        "#,
        bin_file, copy_file
    );

    let out = run_krp("binio", &src);
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(out.contains("binio-ok"), "got:\n{}", out);

    let err = check_fails(
        "narrowing_rejected",
        r#"
        public class Main {
            public static void main() {
                long x = 100;
                int y = x;
            }
        }
        "#,
    );
    assert!(err.contains("expected 'int', found 'long'"), "got:\n{}", err);
}

#[test]
fn extern_c_ffi_custom_static_library_and_unsafe_enforcement_work() {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let proj_dir = std::env::temp_dir().join(format!("krelpin_ffi_proj_{}", std::process::id()));
    let _ = fs::remove_dir_all(&proj_dir);
    let native_dir = proj_dir.join("native");
    let src_dir = proj_dir.join("src");
    fs::create_dir_all(&native_dir).unwrap();
    fs::create_dir_all(&src_dir).unwrap();

    let c_lib_src = r#"
typedef unsigned char uint8_t;
typedef int int32_t;
typedef long long int64_t;

int32_t mycalc_mul_add(int32_t a, int32_t b, int32_t c) {
    return a * b + c;
}

const char* mycalc_greeting(int32_t flag) {
    return flag ? "hello-from-c-lib" : (const char*)0;
}

int32_t mycalc_xor_bytes(uint8_t* data, int32_t len, uint8_t key) {
    int32_t sum = 0;
    for (int32_t i = 0; i < len; i++) {
        data[i] ^= key;
        sum += (int32_t)data[i];
    }
    return sum;
}
"#;
    let c_path = native_dir.join("mycalc.c");
    let o_path = native_dir.join("mycalc.o");
    let a_path = native_dir.join("libmycalc.a");
    fs::write(&c_path, c_lib_src).unwrap();

    let cc_out = Command::new("cc")
        .args(["-std=c99", "-O2", "-c"])
        .arg(&c_path)
        .arg("-o")
        .arg(&o_path)
        .output()
        .expect("cc failed");
    assert!(cc_out.status.success(), "cc failed: {}", String::from_utf8_lossy(&cc_out.stderr));

    let ar_out = Command::new("ar")
        .args(["rcs"])
        .arg(&a_path)
        .arg(&o_path)
        .output()
        .expect("ar failed");
    assert!(ar_out.status.success(), "ar failed: {}", String::from_utf8_lossy(&ar_out.stderr));

    fs::write(
        src_dir.join("Main.krp"),
        r#"
import core.exception.Assert;
import std.io.Console;

public extern "C" class LibC {
    public static int abs(int x);
    public static long strlen(&String s);
    @Symbol("sin")
    public static double cSin(double x);
}

public extern "C" class MyCalc {
    public static int mycalc_mul_add(int a, int b, int c);
    public static String? mycalc_greeting(int flag);
    public static int mycalc_xor_bytes(&mut Vec<byte> data, int len, byte key);
}

public class Main {
    public static void main() {
        mut int r1 = 0;
        mut long slen = 0;
        mut double s0 = 1.0;
        mut int calc = 0;
        mut String? g1 = null;
        mut String? g0 = null;
        mut Vec<byte> buf = [10, 20, 30];
        mut int xsum = 0;

        unsafe {
            r1 = LibC.abs(-42);
            String word = "krelpin-ffi";
            slen = LibC.strlen(&word);
            s0 = LibC.cSin(0.0);
            calc = MyCalc.mycalc_mul_add(6, 7, 3);
            g1 = MyCalc.mycalc_greeting(1);
            g0 = MyCalc.mycalc_greeting(0);
            xsum = MyCalc.mycalc_xor_bytes(&mut buf, buf.len(), 0xFF);
        }

        Assert.eqInt(r1, 42);
        Assert.eqLong(slen, 11);
        Assert.eqDouble(s0, 0.0, 0.0001);
        Assert.eqInt(calc, 45);
        String gs = g1 ?: "";
        Assert.eqStr(&gs, "hello-from-c-lib");
        Assert.isTrue(g0 == null, "null C pointer maps to null");
        Assert.eqByte(buf[0], 245);
        Assert.eqByte(buf[1], 235);
        Assert.eqByte(buf[2], 225);
        Assert.eqInt(xsum, 245 + 235 + 225);
        Console.println("ffi-ok");
    }
}
"#,
    )
    .unwrap();

    let out = Command::new(bin)
        .args(["run", "src/Main.krp", "-L", "native", "-l", "mycalc"])
        .current_dir(&proj_dir)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&proj_dir);
    assert!(
        out.status.success(),
        "ffi project failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("ffi-ok"),
        "got:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );

    let err = check_fails(
        "extern_without_unsafe_rejected",
        r#"
        public extern "C" class LibC {
            public static int abs(int x);
        }
        public class Main {
            public static void main() {
                int x = LibC.abs(-5);
            }
        }
        "#,
    );
    assert!(err.contains("requires an 'unsafe' block"), "got:\n{}", err);
}

#[test]
fn async_await_state_machine_and_custom_executor_work() {
    let bin = env!("CARGO_BIN_EXE_krelpin");
    let ws = std::env::temp_dir().join(format!("krelpin_async_ws_{}", std::process::id()));
    let _ = fs::remove_dir_all(&ws);

    let app_pkg = ws.join("async_app");
    fs::create_dir_all(app_pkg.join("src/async_rt")).unwrap();
    fs::write(
        app_pkg.join("src/async_rt/YieldCounter.krp"),
        r#"
package async_rt;

import core.future.Poll;
import core.future.Future;

public class YieldCounter implements Future<int> {
    private int remaining;
    private int result;

    public YieldCounter(int yields, int result) {
        this.remaining = yields;
        this.result = result;
    }

    public mut Poll<int> poll() {
        if (this.remaining > 0) {
            this.remaining -= 1;
            return Poll<int>.Pending;
        }
        return Poll<int>.Ready(this.result);
    }
}
"#,
    )
    .unwrap();
    fs::write(
        app_pkg.join("src/async_rt/Executor.krp"),
        r#"
package async_rt;

import core.future.Poll;
import core.future.Future;

public class Executor {
    public static int blockOnInt(&mut dyn Future<int> fut) {
        while (true) {
            var p = fut.poll();
            switch (p) {
                Poll.Pending -> {}
                Poll.Ready(v) -> { return v; }
            }
        }
        return 0;
    }

    public static String blockOnString(&mut dyn Future<String> fut) {
        while (true) {
            var p = fut.poll();
            switch (p) {
                Poll.Pending -> {}
                Poll.Ready(v) -> { return v; }
            }
        }
        return "";
    }
}
"#,
    )
    .unwrap();
    fs::write(
        app_pkg.join("src/Main.krp"),
        r#"
import core.exception.Assert;
import core.future.Poll;
import core.future.Future;
import std.io.Console;
import async_rt.YieldCounter;
import async_rt.Executor;

public class Tasks {
    public static async int delayedDouble(int x) {
        int v = await new YieldCounter(2, x);
        return v * 2;
    }

    public static async int sumAsync(int n) {
        mut int acc = 0;
        mut int i = 1;
        while (i <= n) {
            int term = await Tasks.delayedDouble(i);
            if (term > 4) {
                int bonus = await new YieldCounter(1, 10);
                acc += term + bonus;
            } else {
                acc += term;
            }
            i += 1;
        }
        return acc;
    }

    public static async String formatResult(int n) {
        int total = await Tasks.sumAsync(n);
        return "total=" + total;
    }
}

public class Main {
    public static void main() {
        mut var f1 = Tasks.delayedDouble(21);
        var firstPoll = f1.poll();
        Assert.isTrue(firstPoll.isPending(), "first poll yields Pending");
        int r1 = Executor.blockOnInt(&mut f1);
        Assert.eqInt(r1, 42);

        mut var f2 = Tasks.sumAsync(4);
        int r2 = Executor.blockOnInt(&mut f2);
        Assert.eqInt(r2, 40);

        mut var f3 = Tasks.formatResult(4);
        String msg = Executor.blockOnString(&mut f3);
        Assert.eqStr(&msg, "total=40");
        Console.println("async-ok:" + msg);
    }
}
"#,
    )
    .unwrap();

    let out = Command::new(bin)
        .args(["run", "src/Main.krp"])
        .current_dir(&app_pkg)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&ws);
    assert!(
        out.status.success(),
        "async app failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("async-ok:total=40"), "got:\n{}", stdout);

    let err = check_fails(
        "await_outside_async_rejected",
        r#"
        import core.future.Poll;
        import core.future.Future;
        public class Dummy implements Future<int> {
            public Dummy() {}
            public mut Poll<int> poll() { return Poll<int>.Ready(1); }
        }
        public class Main {
            public static void main() {
                int x = await new Dummy();
            }
        }
        "#,
    );
    assert!(
        err.contains("'await' can only be used inside an 'async' method"),
        "got:\n{}",
        err
    );
}
