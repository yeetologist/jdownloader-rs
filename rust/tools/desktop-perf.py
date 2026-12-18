#!/usr/bin/env python3
import argparse
import contextlib
import ctypes as c
import json
import math
import os
import signal
import subprocess as sp
import tempfile
import time
from pathlib import Path


@contextlib.contextmanager
def child(args, env, **kwargs):
    p = sp.Popen(args, env=env, cwd=env["HOME"], start_new_session=True, **kwargs)
    try:
        yield p
    finally:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(p.pid, signal.SIGTERM)
            try:
                p.wait(2)
            except sp.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
        p.wait()


def wait(check, timeout=8):
    deadline = time.monotonic() + timeout
    while not (result := check()):
        if time.monotonic() > deadline:
            raise TimeoutError(check)
        time.sleep(0.01)
    return result


class Image(c.Structure):
    _fields_ = [("header", c.c_int * 4), ("data", c.c_void_p)]


class Screen:
    def __init__(self, display):
        self.x = c.CDLL("libX11.so.6")
        self.test = c.CDLL("libXtst.so.6")
        self.x.XOpenDisplay.restype = c.c_void_p
        self.x.XGetImage.restype = c.POINTER(Image)
        self.d = c.c_void_p(self.x.XOpenDisplay(display.encode()))
        if not self.d:
            raise RuntimeError("private display unavailable")
        self.root = self.x.XDefaultRootWindow(self.d)

    def resize(self):
        ids = c.POINTER(c.c_ulong)()
        n = c.c_uint()
        root, parent = c.c_ulong(), c.c_ulong()
        self.x.XQueryTree(
            self.d, self.root, c.byref(root), c.byref(parent), c.byref(ids), c.byref(n)
        )
        for window in ids[: n.value]:
            attrs = (c.c_int * 128)()
            self.x.XGetWindowAttributes(self.d, window, attrs)
            if attrs[2] >= 500:
                self.x.XResizeWindow(self.d, window, 1440, 1080)
                self.x.XSetInputFocus(self.d, window, 1, 0)
        self.x.XFree(ids)
        self.x.XSync(self.d, 0)

    def pixels(self, x, y, w, h):
        image = self.x.XGetImage(self.d, self.root, x, y, w, h, -1, 2)
        if not image:
            raise RuntimeError("cannot sample private display")
        data = c.string_at(image.contents.data, w * h * 4)
        self.x.XDestroyImage(image)
        return data

    def move(self, x, y):
        self.test.XTestFakeMotionEvent(self.d, 0, x, y, 0)
        self.x.XFlush(self.d)

    def send(self, code=1):
        fake = (
            self.test.XTestFakeButtonEvent if code <= 5 else self.test.XTestFakeKeyEvent
        )
        fake(self.d, code, 1, 0)
        fake(self.d, code, 0, 0)
        self.x.XFlush(self.d)


@contextlib.contextmanager
def session(home):
    env = {k: os.environ[k] for k in ("PATH", "LD_LIBRARY_PATH") if k in os.environ}
    for key in [
        "HOME",
        "XDG_RUNTIME_DIR",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "TMPDIR",
    ]:
        env[key] = str(home)
    env.update(
        LIBGL_ALWAYS_SOFTWARE="1",
        LP_NUM_THREADS="3",
        DBUS_SESSION_BUS_ADDRESS="disabled:",
    )
    auth = home / "auth"
    auth.write_bytes(b"\xff\xff\0\0\0\0\0\x12MIT-MAGIC-COOKIE-1\0\x10" + os.urandom(16))
    os.environ["XAUTHORITY"] = env["XAUTHORITY"] = str(auth)
    cmd = [
        "Xvfb",
        "-displayfd",
        "1",
        "-auth",
        auth,
        "-nolisten",
        "tcp",
        "-screen",
        "0",
        "1440x1080x24",
    ]
    with child(cmd, env, stdout=sp.PIPE) as x:
        display = ":" + str(int(x.stdout.readline()))
        screen = Screen(display)
        config = home / "config.kdl"

        config.write_text("""xwayland-satellite { off; }
hotkey-overlay { skip-at-startup; }
animations { off; }
layout {
    gaps 0
    focus-ring { off; }
    default-column-width { proportion 1.0; }
}
""")
        with child(["niri", "-c", config], dict(env, DISPLAY=display)):
            env["WAYLAND_DISPLAY"] = wait(
                lambda: next(home.glob("wayland-[0-9]"), None)
            ).name
            time.sleep(0.3)
            screen.resize()
            time.sleep(0.3)
            yield env, screen
        screen.x.XCloseDisplay(screen.d)


def fixture(home, n):
    (home / "links").write_text(
        "".join(
            f"{i} https://h{(i - 1) // 25:03}.test/file-{i:05}.zip\n"
            for i in range(1, n + 1)
        )
    )
    (home / "jobs").write_text(
        "".join(f"{i} Queued folder/file-{i:05}.zip\n" for i in range(1, n + 1))
    )
    shim = home / "fixture"
    shim.write_text("""#!/usr/bin/env bash
case $3 in
start) touch started; exec sleep 240;;
status) if [[ -f started ]]; then echo . >> polls; echo "$N Running $(wc -l < polls)00000/1000000000 bytes (200000 B/s, ETA 3000s)"; fi;;
tools) echo '{"ytdlp":{"available":false},"ffmpeg":{"available":false},"ffprobe":{"available":false}}';;
list) cat jobs;;
links) cat links;;
daemon-status) echo stopped;;
media) echo '[]';;
esac
""")
    shim.chmod(0o700)
    return shim


clock = time.monotonic


def usage(pid):
    proc = Path("/proc") / str(pid)
    fields = (proc / "stat").read_text().split()
    memory = (proc / "status").read_text().split("VmHWM:")[1].split()[0]
    return sum(map(int, fields[13:15])) / os.sysconf("SC_CLK_TCK"), int(memory)


def real_queue(env, home, n):
    def cli(*args, data=None):
        return sp.check_output(
            [env["JD_CLI"], "--state", home / "state", *args],
            env=env,
            cwd=home,
            input=data,
            text=True,
            timeout=60,
        ).splitlines()

    cli(
        "grab",
        "-",
        data="".join(
            f"http://127.0.0.1/group/file-{i:05}.zip\n" for i in range(1, n + 2)
        ),
    )
    cli("add-links", f"2-{n + 1}")
    cli("remove-links", str(n + 1))
    if len(cli("list")) != n or len(cli("links")) != n:
        raise RuntimeError("fixture size mismatch")
    return cli



def scan_row_boxes(s, x0, x1, y0, y1, bg):
    w = x1 - x0
    h = y1 - y0
    buf = s.pixels(x0, y0, w, h)
    cols = []
    for x in range(w):
        hit = 0
        for y in range(h):
            i = (y * w + x) * 4
            if abs(buf[i + 2] - bg[0]) + abs(buf[i + 1] - bg[1]) + abs(buf[i] - bg[2]) > 22:
                hit += 1
        cols.append(hit >= 3)
    segs = []
    in_seg = False
    sx = 0
    for x, v in enumerate(cols):
        if v and not in_seg:
            in_seg = True
            sx = x
        elif not v and in_seg:
            if x - sx >= 8:
                segs.append((x0 + sx, x0 + x))
            in_seg = False
    if in_seg and w - sx >= 8:
        segs.append((x0 + sx, x0 + w))
    return segs


def locate_downloads_group_pick(s):
    px = s.pixels(10, 250, 1, 1)
    bg = (px[2], px[1], px[0])
    boxes = scan_row_boxes(s, 200, 480, 236, 266, bg)
    for x0, x1 in boxes:
        if x1 - x0 >= 100:
            return (x0 + x1) // 2, x0, x1 - x0
    return 320, 245, 150


def locate_inbox_group_toggle(s):
    px = s.pixels(10, 187, 1, 1)
    bg = (px[2], px[1], px[0])
    boxes = scan_row_boxes(s, 900, 1240, 176, 194, bg)
    for x0, x1 in boxes:
        if 10 <= x1 - x0 <= 20:
            return (x0 + x1) // 2, (x0, 177, x1 - x0, 16)
    raise RuntimeError("LinkGrabber group checkbox not found")


def locate_queue_selected(s):
    px = s.pixels(10, 1030, 1, 1)
    bg = (px[2], px[1], px[0])
    boxes = [b for b in scan_row_boxes(s, 700, 1430, 966, 986, bg) if b[1] - b[0] >= 60]
    if len(boxes) < 2:
        raise RuntimeError("Queue selected button not found")
    x0, x1 = boxes[-2]
    return (x0 + x1) // 2, (x0 + 4, 968, x1 - x0 - 8, 16)


def pixel_diff(a, b):
    return sum(1 for x, y in zip(a, b) if abs(x - y) > 8)


def find_menu_span(before, after, w, h, y0):
    ys = [
        y0 + y
        for y in range(h)
        if before[y * w * 4 : (y + 1) * w * 4] != after[y * w * 4 : (y + 1) * w * 4]
    ]
    if not ys:
        raise RuntimeError("group dropdown menu did not open")
    return min(ys), max(ys)


def exercise(s, n, samples, cli, move, change, log):
    if n:
        for i in range(samples + 1):
            move(310, 452 if i % 2 == 0 else 495)
            change("focus", (104, 440, 32, 69), warm=i == 0)
        move(310, 452)
        for i in range(samples + 1):
            change("menu", (1220, 236, 120, 90), 3, warm=i == 0)
            change("dismiss", (1220, 236, 120, 90), 1, warm=i == 0)
    if cli:
        move(36, 330)
        for i in range(samples + 1):
            change("check_job", (27, 322, 18, 17), warm=i == 0)
            change("uncheck_job", (27, 322, 18, 17), warm=i == 0)
        pick_x, pick_left, pick_w = locate_downloads_group_pick(s)
        menu_before = s.pixels(pick_left, 268, pick_w, 130)
        move(pick_x, 250)
        change("open_groups", (pick_left + 10, 276, min(80, pick_w - 20), 36))
        menu_after = s.pixels(pick_left, 268, pick_w, 130)
        y_top, y_bot = find_menu_span(menu_before, menu_after, pick_w, 130, 268)
        option_count = 4 if (y_bot - y_top) >= 88 else 3
        folder_idx = 2 if option_count == 4 else 1
        y_folder = y_top + (y_bot - y_top) * (2 * folder_idx + 1) // (2 * option_count)
        move(pick_x, y_folder)
        change("folder", (28, 320, 120, 20))
        move(63, 327)
        before_fold = s.pixels(25, 360, 140, 24)
        folded = None
        for i in range(samples + 1):
            change("fold", (25, 360, 140, 24), warm=i == 0)
            if i == 0:
                folded = s.pixels(25, 360, 140, 24)
            change("unfold", (25, 360, 140, 24), warm=i == 0)
        after_unfold = s.pixels(25, 360, 140, 24)
        if pixel_diff(before_fold, folded) == 0 or pixel_diff(after_unfold, before_fold) >= pixel_diff(folded, before_fold):
            raise RuntimeError("folder unfold did not restore state")
    tabs = (22, 178, 88, 23)
    for i in range(samples + 1):
        move(235, 136)
        change("links", tabs, warm=i == 0)
        move(70, 136)
        change("downloads", tabs, warm=i == 0)
    if not n:
        return
    move(235, 136)
    change("open", tabs)
    rows = (250, 296, 18, 36)
    for i in range(samples + 1):
        move(400, 301)
        change("link", rows, warm=i == 0)
        move(400, 327)
        change("uncheck", rows, warm=i == 0)
    if cli:
        move(400, 301)
        change("select", rows)
        queue_x, queue_marker = locate_queue_selected(s)
        move(queue_x, 976)
        change("queue", queue_marker)
        wait(lambda: len(cli("list")) == n + 1)
        time.sleep(0.5)
        if "file-00001.zip" not in cli("list")[-1]:
            raise RuntimeError("wrong queue target")
        log("verified", jobs=n + 1)
        return
    group_x, group_marker = locate_inbox_group_toggle(s)
    move(group_x, 187)
    before_group_cb = s.pixels(*group_marker)
    before_group_list = s.pixels(240, 262, 500, 100)
    change("group", group_marker)
    if s.pixels(240, 262, 500, 100) == before_group_list:
        raise RuntimeError("group toggle did not switch LinkGrabber package grouping")
    grouped_cb = s.pixels(*group_marker)
    change("ungroup", group_marker)
    after_ungroup = s.pixels(*group_marker)
    if pixel_diff(after_ungroup, before_group_cb) >= pixel_diff(grouped_cb, before_group_cb):
        raise RuntimeError("second group toggle did not restore checkbox state")
    move(254, 274)
    before_collapse = s.pixels(300, 318, 200, 18)
    collapsed = None
    for i in range(samples + 1):
        change("collapse", (300, 318, 200, 18), warm=i == 0)
        if i == 0:
            collapsed = s.pixels(300, 318, 200, 18)
        change("expand", (300, 318, 200, 18), warm=i == 0)
    after_expand = s.pixels(300, 318, 200, 18)
    if pixel_diff(before_collapse, collapsed) == 0 or pixel_diff(after_expand, before_collapse) >= pixel_diff(collapsed, before_collapse):
        raise RuntimeError(
            "package expand did not restore state: "
            f"{pixel_diff(before_collapse, collapsed)} {pixel_diff(after_expand, before_collapse)}"
        )
    move(250, 214)
    s.send()
    time.sleep(0.15)
    before_type = s.pixels(124, 205, 120, 18)
    typed = None
    for i in range(samples + 1):
        change("type", (124, 205, 120, 18), 41, warm=i == 0)
        if i == 0:
            typed = s.pixels(124, 205, 120, 18)
        change("erase", (124, 205, 120, 18), 22, warm=i == 0)
    after_erase = s.pixels(124, 205, 120, 18)
    if pixel_diff(before_type, typed) == 0 or pixel_diff(after_erase, before_type) >= pixel_diff(typed, before_type):
        raise RuntimeError("search erase did not restore state")
    if n * 26 + 28 * (n // 25 + 1) < 700:
        log("scroll", skipped="list fits without scrolling")
        return
    move(700, 600)
    change("wheel", (240, 480, 300, 80), 5)
    change("reverse", (240, 480, 300, 80), 4)
    prev = s.pixels(240, 480, 300, 80)
    t = clock()
    frame = t
    sent = 0
    frames = 0
    while clock() - t < 2.3:
        if sent < 120 and clock() - t >= sent / 60:
            s.send(5 if (sent // 6) % 2 == 0 else 4)
            sent += 1
        current = s.pixels(240, 480, 300, 80)
        if current != prev:
            now = clock()
            log("frame", ms=round((now - frame) * 1000, 2), at=round(now - t, 3))
            frame = now
            prev = current
            frames += 1
        time.sleep(0.001)
    if frames == 0:
        raise RuntimeError("scroll loop observed zero frame changes")


def run(s, p, n, active, samples, start, out, home, cli):
    def log(action, **values):
        print(
            json.dumps(
                dict(n=n, active=active, cli=bool(cli), action=action, **values)
            ),
            file=out,
            flush=True,
        )

    def change(name, marker, code=1, warm=False, onset=None):
        before = s.pixels(*marker)
        t = onset or clock()
        if code:
            s.send(code)
        while s.pixels(*marker) == before:
            if clock() - t > 8 or p.poll() is not None:
                raise TimeoutError(name)
            time.sleep(0.001)
        elapsed = clock() - t
        log(name, warm=warm, ms=round(elapsed * 1000, 2))
        time.sleep(0.035)

    def move(x, y):
        s.move(x, y)
        time.sleep(0.075)

    change("startup", (70, 60, 64, 16), None, onset=start)
    time.sleep(1)
    move(600, 80)
    s.send()
    time.sleep(0.2)
    if active:
        move(1350, 70)
        change("start", (1288, 52, 25, 38))
        wait((home / "polls").exists)
    cpu0, _ = usage(p.pid)
    t0 = clock()
    time.sleep(2)
    cpu1, rss = usage(p.pid)
    t1 = clock()
    log("rest", cpu=round(100 * (cpu1 - cpu0) / (t1 - t0), 2), rss_kib=rss)
    try:
        exercise(s, n, samples, cli, move, change, log)
    finally:
        cpu2, rss = usage(p.pid)
        polls = home / "polls"
        log(
            "work",
            cpu=round(100 * (cpu2 - cpu1) / (clock() - t1), 2),
            rss_kib=rss,
            polls=len(polls.read_text().splitlines()) if polls.exists() else 0,
        )


def report(path):
    groups = {}
    for line in path.read_text().splitlines():
        row = json.loads(line)
        if row["action"] == "timeout":
            raise RuntimeError(row)
        group = groups.setdefault(row["n"], {})
        if "ms" in row and not row.get("warm"):
            group.setdefault(row["action"], []).append(row["ms"])
        elif row["action"] in ("rest", "work"):
            print(
                row["n"],
                row["action"],
                row["cpu"],
                "% core",
                row["rss_kib"],
                "KiB peak",
            )
    print("size action count p50_ms p95_ms p99_ms")
    for n, actions in groups.items():
        for name, samples in actions.items():
            samples.sort()
            count = len(samples)
            print(
                n,
                name,
                count,
                *(samples[math.ceil(p * count) - 1] for p in (0.5, 0.95, 0.99)),
            )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--samples", type=int, default=10)
    parser.add_argument(
        "--sizes", type=int, nargs="+", default=[0, 10, 67, 100, 1000, 10000]
    )
    parser.add_argument("--active", action="store_true")
    parser.add_argument(
        "--cli",
        type=Path,
        help="Use a real offline CLI with --sizes 67 for folder and queue checks",
    )
    args = parser.parse_args()
    if args.cli and (args.active or args.sizes != [67]):
        parser.error("--cli requires --sizes 67 without --active")
    if not 1 <= args.samples <= 100:
        parser.error("choose 1..100 samples")
    errors = []
    with args.output.open("x") as out:
        for n in args.sizes:
            if n == 0 and args.active:
                continue
            if not 0 <= n <= 10000:
                raise ValueError(n)
            with tempfile.TemporaryDirectory() as tmp:
                home = Path(tmp)
                with session(home) as (env, s):
                    env.update(
                        JD_CLI=str(
                            args.cli.resolve() if args.cli else fixture(home, n)
                        ),
                        N=str(n),
                    )
                    cli = real_queue(env, home, n) if args.cli else None
                    cmd = [
                        "prlimit",
                        "--as=6442450944",
                        "--cpu=180",
                        "--",
                        args.binary.resolve(),
                        "--state",
                        home / "state",
                    ]
                    start = clock()
                    with child(cmd, env) as p:
                        try:
                            run(
                                s,
                                p,
                                n,
                                args.active,
                                args.samples,
                                start,
                                out,
                                home,
                                cli,
                            )
                        except TimeoutError as error:
                            errors.append((n, str(error)))
                            print(
                                json.dumps(
                                    {
                                        "n": n,
                                        "action": "timeout",
                                        "operation": str(error),
                                    }
                                ),
                                file=out,
                                flush=True,
                            )
    if errors:
        raise SystemExit(str(errors))
    report(args.output)


if __name__ == "__main__":
    main()
