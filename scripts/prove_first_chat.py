#!/usr/bin/env python3
"""Prove first chat through real processes and memory-only PTYs."""

import argparse
import base64
import codecs
import errno
import fcntl
import importlib.metadata
import importlib.util
import os
from pathlib import Path
import platform
import pty
import re
import resource
import secrets
import select
import signal
import struct
import sys
import tempfile
import termios
import time
import traceback

ROOT = Path(__file__).resolve().parents[1]
if importlib.util.find_spec("pyte") is None:
    sys.path.insert(0, str(ROOT / ".cache" / "pty"))


class Failed(Exception):
    pass


CODE_PREFIX = "tnom:"


def complete_invitation(text):
    if len(text) > 4096 or not re.fullmatch(
            re.escape(CODE_PREFIX) + r"[A-Za-z0-9_-]+", text):
        return False
    value = text[len(CODE_PREFIX):]
    try:
        data = base64.urlsafe_b64decode(value + "=" * (-len(value) % 4))
    except ValueError:
        return False
    if base64.urlsafe_b64encode(data).decode().rstrip("=") != value:
        return False
    # since stage D a code is a code envelope: a 16-byte salt and a cipher
    # of 384, 768, 1536, or 2944 bytes with a 16-byte tag. the proof cannot
    # open it (the app does); it checks the sealed length.
    return len(data) - 32 in (384, 768, 1536, 2944)


def projection_screen(pyte):
    from wcwidth import wcwidth

    class ProjectionScreen(pyte.Screen):
        def scroll_up(self, count=None):
            top, bottom = self.margins or (0, self.lines - 1)
            saved = self.cursor.y, self.cursor.x
            self.cursor.y = bottom
            for _ in range(min(count or 1, bottom - top + 1)):
                self.index()
            self.cursor.y, self.cursor.x = saved

        def scroll_down(self, count=None):
            top, bottom = self.margins or (0, self.lines - 1)
            saved = self.cursor.y, self.cursor.x
            self.cursor.y = top
            for _ in range(min(count or 1, bottom - top + 1)):
                self.reverse_index()
            self.cursor.y, self.cursor.x = saved

        def clear_split(self, column):
            if not 0 < column < self.columns:
                return
            line = self.buffer[self.cursor.y]
            if not line[column].data:
                previous = line[column - 1]
                line[column - 1] = previous._replace(data=" ")
                line[column] = line[column]._replace(data=" ")

        def draw(self, data):
            for character in data:
                size = wcwidth(character)
                if size > 0 and self.cursor.x < self.columns:
                    self.clear_split(self.cursor.x)
                    self.clear_split(self.cursor.x + size)
                super().draw(character)

        def delete_characters(self, count=None):
            self.clear_split(self.cursor.x)
            self.clear_split(self.cursor.x + (count or 1))
            super().delete_characters(count)

        def insert_characters(self, count=None):
            self.clear_split(self.cursor.x)
            super().insert_characters(count)

        def erase_characters(self, count=None):
            self.clear_split(self.cursor.x)
            self.clear_split(self.cursor.x + (count or 1))
            super().erase_characters(count)

        @property
        def display(self):
            result = []
            for row in range(self.lines):
                output = []
                wide = False
                for column in range(self.columns):
                    if wide:
                        wide = False
                        continue
                    value = self.buffer[row][column].data or " "
                    wide = wcwidth(value[0]) == 2
                    output.append(value)
                result.append("".join(output))
            return result
    return ProjectionScreen


def projection_stream(pyte):
    class ProjectionStream(pyte.Stream):
        csi = dict(pyte.Stream.csi, S="scroll_up", T="scroll_down")
        events = pyte.Stream.events | {"scroll_up", "scroll_down"}

    return ProjectionStream


def projection_self_tests(pyte):
    cases = (
        ("界\rA", "A "),
        ("界\x1b[2GZ", " Z"),
        ("界Z\x1b[2G\x1b[P", " Z"),
        ("界Z\x1b[2G\x1b[@", "   Z"),
        ("界Z\x1b[2G\x1b[X", "  Z"),
    )
    for sequence, expected in cases:
        screen = projection_screen(pyte)(8, 1)
        projection_stream(pyte)(screen).feed(sequence)
        if not screen.display[0].startswith(expected):
            raise Failed("projection_wide_character_range")
    for code, expected in (("S", ["A", "C", "D", "", "E"]),
                           ("T", ["A", "", "B", "C", "E"])):
        screen = projection_screen(pyte)(8, 5)
        stream = projection_stream(pyte)(screen)
        for row, letter in enumerate("ABCDE", 1):
            stream.feed("\x1b[" + str(row) + ";1H" + letter)
        stream.feed("\x1b[2;4r\x1b[3;2H\x1b[" + code)
        if [line.strip() for line in screen.display] != expected:
            raise Failed("projection_scroll_margins")
        if (screen.cursor.y, screen.cursor.x) != (2, 1):
            raise Failed("projection_scroll_preserves_cursor")
    print("PASS projection_self_tests checks=7", flush=True)


class Actor:
    def __init__(self, name, executable, arguments, extra=None):
        import pyte

        self.name = name
        self.screen = projection_screen(pyte)(161, 50)
        self.stream = projection_stream(pyte)(self.screen)
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.tail = ""
        self.rep_sequences = 0
        self.rep_cells = 0
        self.scroll_up_sequences = 0
        self.scroll_down_sequences = 0
        self.escape_tail = ""
        self.last_output = time.monotonic()
        self.exit_code = None
        self.scroll_offset = 0
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            size = struct.pack("HHHH", 50, 161, 0, 0)
            fcntl.ioctl(0, termios.TIOCSWINSZ, size)
            environment = dict(os.environ)
            environment["TERM"] = "xterm-256color"
            locale = ("C.UTF-8" if sys.platform == "linux"
                      else "en_US.UTF-8")
            environment["LC_ALL"] = locale
            environment["LANG"] = locale
            environment.update(extra or {})
            argv = [str(executable), *map(str, arguments)]
            try:
                os.execve(str(executable), argv, environment)
            except Exception:
                os._exit(127)
        os.set_blocking(self.fd, False)

    def poll(self):
        if self.exit_code is not None:
            return self.exit_code
        try:
            pid, status = os.waitpid(self.pid, os.WNOHANG)
        except ChildProcessError:
            self.exit_code = 1
            return self.exit_code
        if pid:
            self.exit_code = os.waitstatus_to_exitcode(status)
        return self.exit_code

    def read(self):
        try:
            data = os.read(self.fd, 65536)
        except BlockingIOError:
            return
        except OSError as error:
            if error.errno == errno.EIO:
                self.poll()
                return
            raise Failed("pty_read") from None
        if data:
            self.last_output = time.monotonic()
            text = self.decoder.decode(data)
            joined = self.escape_tail + text
            for match in re.finditer(r"\x1b\[(\d*)b", joined):
                if match.end() > len(self.escape_tail):
                    self.rep_sequences += 1
                    self.rep_cells += int(match.group(1) or "1")
            for match in re.finditer(r"\x1b\[(\d*)([ST])", joined):
                if match.end() > len(self.escape_tail):
                    if match.group(2) == "S":
                        self.scroll_up_sequences += 1
                    else:
                        self.scroll_down_sequences += 1
            self.escape_tail = joined[-32:]
            self.tail = (self.tail + text)[-262144:]
            self.stream.feed(text)

    def text(self):
        return "\n".join(self.screen.display)

    def painted(self):
        return time.monotonic() - self.last_output >= 0.05

    def no_echo(self):
        try:
            return not termios.tcgetattr(self.fd)[3] & termios.ECHO
        except termios.error:
            return False

    def resize(self, rows, columns):
        self.screen.resize(lines=rows, columns=columns)
        size = struct.pack("HHHH", rows, columns, 0, 0)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, size)

    def signal(self, number):
        if self.poll() is None:
            try:
                os.killpg(self.pid, number)
            except ProcessLookupError:
                self.poll()

    def close(self):
        try:
            os.close(self.fd)
        except OSError:
            pass


WIDTH = 161
HEIGHT = 50
GUTTER = 18
PEER_ROW = re.compile(r"^(?:\d\d:\d\d| {5}) peer ")
YOU_ROW = re.compile(r"^(?:\d\d:\d\d| {5}) you  ")
MARKS = {"queued": "·", "server accepted": "✓", "peer received": "✓✓"}
SYMBOL_PAIRS = re.findall(
    r'\("([^"]+)", "([a-z]+)"\)',
    (ROOT / "crates/im-core/src/identity/symbols.rs").read_text("utf-8"))
SYMBOL_WORDS = {word for _, word in SYMBOL_PAIRS}
NAME_ROW = re.compile(r"\s*\d\d:\d\d\s+([a-z]+-[a-z]+)\b")
REQUEST_ROW = re.compile(r"\d+\.?\s+([a-z]+-[a-z]+)(?:\s+note:.*?)?\s+code:")
CTRL_C = "\x03"
CTRL_F = "\x06"
CTRL_J = "\n"
CTRL_O = "\x0f"
CTRL_Q = "\x11"
ESC = "\x1b"
UP = "\x1b[A"
ALT_UP = "\x1b[1;3A"
DELETE = "\x1b[3~"
CTRL_U = "\x15"
PAGE_UP = "\x1b[5~"
PAGE_DOWN = "\x1b[6~"
DOWN = "\x1b[B"
PASTE_START = "\x1b[200~"
PASTE_END = "\x1b[201~"
LEAVE_ALT = "\x1b[?1049l"


class Proof:
    def __init__(self, args, directory):
        self.args = args
        self.directory = Path(directory)
        self.actors = []
        self.markers = []
        self.checks = 0
        self.server = None
        self.alice = None
        self.bob = None
        self.passwords = {}
        self.endpoint = None
        self.pin = None
        self.enrollment = None
        self.code = None
        self.logs = self.directory / "logs"
        self.logs.mkdir()
        for name in ("server", "alice", "bob"):
            self.passwords[name] = self.secret("pw")
        self.forward = (self.secret("a")
                        + " Привет из первого чата")
        self.reverse = self.secret("b") + " Ответ по-русски"
        self.reconnect = self.secret("reconnect")
        self.draft = (self.secret("draft")
                      + " Сохранённый черновик")
        self.chat_name = self.secret("name") + " Анна"

    def secret(self, prefix):
        value = prefix + "-" + secrets.token_hex(20)
        self.markers.append(value.encode("utf-8"))
        return value

    def pass_check(self, name):
        self.checks += 1
        print("PASS " + name, flush=True)

    def require(self, name, condition):
        if not condition:
            self.diagnose(name)
            raise Failed(name)
        self.pass_check(name)

    def pump(self, timeout=0.1):
        descriptors = [actor.fd for actor in self.actors]
        if not descriptors:
            return
        ready, _, _ = select.select(descriptors, [], [], timeout)
        for actor in self.actors:
            if actor.fd in ready:
                actor.read()

    def wait(self, name, predicate, seconds=45, reject=None):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if predicate():
                return
            if reject is not None and reject():
                self.diagnose(name)
                raise Failed(name)
            self.pump(min(0.1, max(0, deadline - time.monotonic())))
        self.diagnose(name)
        raise Failed(name)

    def settle(self, seconds):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.pump(0.05)

    # Reports only flags and counts, because a screen can hold user data.
    def diagnose(self, phase):
        for actor in self.actors:
            text = actor.text()
            rows = self.history_rows(actor)
            flags = {
                "alive": actor.poll() is None,
                "form": "encrypted profile" in text,
                "panel": any(line.lstrip().startswith("╭ ")
                             for line in actor.screen.display),
                "setup_pending": "setup pending" in text,
                "verified": "✓ verified" in text,
                "unverified": "! unverified" in text,
                "online": "● online" in text,
                "offline": "● offline" in text,
                "connecting": "● connecting" in text,
                "peer_rows": sum(bool(PEER_ROW.match(line))
                                 for line in rows),
                "you_rows": sum(bool(YOU_ROW.match(line))
                                for line in rows),
                "cursor_y": actor.screen.cursor.y,
                "composer_bytes": self.composer_bytes(actor),
            }
            fields = " ".join(name + "=" + str(int(value))
                              for name, value in flags.items())
            print("INFO phase=" + phase + " actor=" + actor.name
                  + " " + fields, flush=True)

    def send(self, actor, text):
        pending = memoryview(text.encode("utf-8"))
        deadline = time.monotonic() + 30
        while pending:
            if actor.poll() is not None:
                print("INFO exit_code=" + str(actor.exit_code), flush=True)
                raise Failed("pty_write_process_ended")
            if time.monotonic() >= deadline:
                print("INFO unwritten_bytes=" + str(len(pending)),
                      flush=True)
                raise Failed("pty_write_timeout")
            try:
                count = os.write(actor.fd, pending[:4096])
                pending = pending[count:]
            except BlockingIOError:
                self.pump()

    def spawn(self, name, executable, arguments, environment=None):
        actor = Actor(name, executable, arguments, environment)
        self.actors.append(actor)
        return actor

    def masked(self, actor, label, value):
        self.wait(name=actor.name + "_" + label.split(":")[0].lower(),
                  predicate=lambda: label in actor.text()
                  and actor.no_echo())
        self.send(actor, value + "\r")

    def stop(self, actor, abrupt=False):
        actor.signal(signal.SIGKILL if abrupt else signal.SIGTERM)
        try:
            self.wait("process_exit", lambda: actor.poll() is not None, 15)
        except Failed:
            actor.signal(signal.SIGKILL)
            self.wait("process_kill", lambda: actor.poll() is not None, 10)
        actor.close()
        self.actors.remove(actor)

    def quit_client(self, actor):
        self.send(actor, CTRL_Q)
        self.wait("normal_client_exit", lambda: actor.poll() is not None)
        self.settle(0.1)
        self.require("normal_client_exit", actor.exit_code == 0)
        self.require("no_scrollback_after_exit", LEAVE_ALT in actor.tail)
        actor.close()
        self.actors.remove(actor)

    def log_arguments(self, name):
        return ["-vvv", "--log-file", self.logs / (name + ".log")]

    def start_server(self, setup):
        arguments = ["--profile", self.directory / "server",
                     "--listen", self.endpoint or "127.0.0.1:0",
                     *self.log_arguments("server")]
        if setup:
            arguments.append("--setup")
        actor = self.spawn("server", self.args.bin_dir / "tnomd", arguments)
        self.server = actor
        self.masked(actor, "Password:", self.passwords["server"])
        self.wait("server_listening", lambda: "Listening:" in actor.text())
        text = actor.text()
        pin = re.search(r"Pin: ([A-Za-z0-9_-]{43})", text)
        address = re.search(r"Listening: (127\.0\.0\.1:\d+)", text)
        self.require("public_listener_fields", bool(pin and address))
        if setup:
            enrollment = re.search(
                r"Enrollment: ([A-Za-z0-9_-]{43})", text)
            self.require("explicit_setup_enrollment", bool(enrollment))
            self.enrollment = enrollment.group(1)
            self.markers.append(self.enrollment.encode("ascii"))
            self.pin = pin.group(1)
            self.endpoint = address.group(1)
        else:
            self.require("stable_certificate_pin",
                         pin.group(1) == self.pin)
            self.require("stable_listening_port",
                         address.group(1) == self.endpoint)
            self.require("ordinary_start_has_no_enrollment",
                         "Enrollment:" not in actor.tail)
        self.require("server_password_not_echoed",
                     self.passwords["server"] not in actor.tail)
        return actor

    def start_client(self, name, setup):
        actor = self.spawn(name, self.args.bin_dir / "tnom",
                           ["--profile", self.directory / name,
                            *self.log_arguments(name)])
        self.masked(actor, "Password:", self.passwords[name])
        if setup:
            self.masked(actor, "Confirm password:", self.passwords[name])
            self.wait(name + "_endpoint", lambda:
                      "Server, voucher, link or chat code, or host:port"
                      in actor.text())
            self.send(actor, self.endpoint + "\r")
            self.wait(name + "_pin", lambda: "TLS pin:" in actor.text())
            self.send(actor, self.pin + "\r")
            self.masked(actor, "Enrollment:", self.enrollment)
        self.wait(name + "_profile_ready", lambda: (
            "/ commands" in actor.text()
            or "Profile unlocked" in actor.text()), reject=lambda: any(
                reason in actor.text() for reason in (
                    "Unlock or setup failed", "Profile could not open")))
        self.require(name + "_password_not_echoed",
                     self.passwords[name] not in actor.tail)
        if setup:
            self.require(name + "_enrollment_not_echoed",
                         self.enrollment not in actor.tail)
        return actor

    def default_profile_start(self):
        home = self.directory / "home"
        home.mkdir()
        actor = self.spawn(
            "default", self.args.bin_dir / "tnom", [],
            {"HOME": str(home), "XDG_DATA_HOME": "", "TNOM_PROFILE": ""})
        self.wait("default_profile_form", lambda:
                  "Create encrypted profile" in actor.text())
        parent = home / ".local" / "share" / "tnom"
        mode = parent.stat().st_mode & 0o777
        self.require("default_profile_start", mode == 0o700)
        self.send(actor, CTRL_Q)
        self.wait("default_profile_exit", lambda:
                  actor.poll() is not None)
        actor.close()
        self.actors.remove(actor)

    def server_secret(self, flag, name):
        # Runs tnomd once with a flag that shows the enrollment secret.
        actor = self.spawn(name, self.args.bin_dir / "tnomd",
                           ["--profile", self.directory / "server",
                            "--listen", self.endpoint, flag])
        self.masked(actor, "Password:", self.passwords["server"])
        self.wait(name + "_secret", lambda: re.search(
            r"Enrollment: [A-Za-z0-9_-]{43}", actor.text()) is not None)
        found = re.search(r"Enrollment: ([A-Za-z0-9_-]{43})",
                          actor.text()).group(1)
        if flag == "--show-enrollment":
            self.wait(name + "_exit", lambda: actor.poll() is not None)
            actor.close()
            self.actors.remove(actor)
        else:
            self.wait(name + "_listening", lambda: "Listening:"
                      in actor.text())
            self.stop(actor)
        return found

    def enrollment_is_kept(self):
        shown = self.server_secret("--show-enrollment", "show")
        self.require("show_enrollment_prints_the_secret",
                     shown == self.enrollment)
        again = self.server_secret("--setup", "setup_again")
        self.require("setup_again_keeps_the_secret",
                     again == self.enrollment)

    def enroll_after_rotation(self):
        self.quit_client(self.alice)
        self.stop(self.server)
        fresh = self.server_secret("--rotate-enrollment", "rotate")
        self.markers.append(fresh.encode("ascii"))
        self.require("rotation_makes_a_new_secret",
                     fresh != self.enrollment)
        self.start_server(False)
        self.alice = alice = self.start_client("alice", False)
        self.send(alice, "/group refused\r")
        self.wait("old_secret_refused", lambda:
                  "Enrollment rejected" in alice.text()
                  and "/enroll" in alice.text())
        self.send(alice, "/enroll\r")
        self.masked(alice, "Enrollment:", fresh)
        self.wait("enroll_saved", lambda: "Enrollment secret updated"
                  in alice.text())
        self.require("enroll_secret_not_echoed", fresh not in alice.tail)
        title = self.secret("after-enroll")[:40]
        self.send(alice, "/group " + title + "\r")
        self.wait("enroll_lets_the_client_create", lambda: title
                  in self.top(alice))
        self.pass_check("enroll_lets_the_client_create")
        self.markers.append(title.encode())

    def imd_ctrl_c_restores_terminal(self):
        # Ctrl-C at the password prompt must not leave the terminal with
        # no signals, or the next program there cannot be stopped.
        actor = self.spawn("interrupted", self.args.bin_dir / "tnomd",
                           ["--profile", self.directory / "interrupted",
                            "--setup", "--listen", "127.0.0.1:0"])
        self.wait("imd_password_prompt", lambda: "Password:"
                  in actor.text())
        self.settle(0.5)
        self.send(actor, "\x03")
        self.wait("imd_interrupted_exit", lambda: actor.poll() is not None)
        flags = termios.tcgetattr(actor.fd)[3]
        self.require("imd_ctrl_c_restores_terminal", (
            flags & termios.ISIG and flags & termios.ECHO
            and actor.exit_code == 130))
        actor.close()
        self.actors.remove(actor)

    def imd_default_listen(self):
        import subprocess

        output = subprocess.run(
            [self.args.bin_dir / "tnomd", "--help"], capture_output=True,
            text=True, check=False).stdout
        self.require("imd_default_listen", "127.0.0.1:7443" in output)

    def panel_rows(self, actor):
        rows = []
        for line in actor.screen.display:
            parts = line.split("│")
            if len(parts) >= 3:
                rows.append(parts[1].strip())
        return rows

    def code_rows(self, actor):
        return [row for row in self.panel_rows(actor)
                if re.fullmatch(r"[A-Za-z0-9_:-]+", row)]

    def invitation(self, command="/contact peer"):
        actor = self.alice
        self.send(actor, command + "\r")
        self.wait("invitation_view", lambda: "y copy" in actor.text())
        self.wait("invitation_painted", lambda: (
            self.code_rows(actor) and actor.painted()))
        rows = self.code_rows(actor)
        for _ in range(4096):
            if complete_invitation("".join(rows)):
                break
            previous = list(actor.screen.display)
            self.send(actor, DOWN)
            self.wait("invitation_next_row", lambda: (
                actor.screen.display != previous and actor.painted()))
            rows.append(self.code_rows(actor)[-1])
        invitation = "".join(rows)
        self.require("complete_invitation_from_ui",
                     complete_invitation(invitation))
        self.markers.append(invitation.encode("ascii"))
        return invitation

    def code_view(self, actor):
        self.send(actor, "/verify\r")
        self.wait("identity_code_view", lambda: "Verify identity"
                  in actor.text())
        self.wait("identity_code_painted", actor.painted)
        # The panel starts with emoji; h twice shows the hexadecimal code.
        for _ in range(2):
            previous = list(actor.screen.display)
            self.send(actor, "h")
            self.wait("verification_view_changed", lambda: (
                actor.screen.display != previous and actor.painted()))
        code = " ".join(self.panel_rows(actor))
        result = "".join(re.findall(r"\b[0-9a-f]{4}\b", code))
        self.require("full_real_identity_code", len(result) == 64)
        return result

    def confirm_codes(self):
        left = self.code_view(self.alice)
        right = self.code_view(self.bob)
        self.require("both_real_codes_match", left == right)
        self.code = left
        self.alice.resize(10, 20)
        self.wait("narrow_terminal_redrawn", lambda: "too small"
                  in self.alice.text())
        self.send(self.alice, "\r")
        self.alice.resize(12, 80)
        self.wait("short_terminal_hides_code", lambda: "Enlarge the window"
                  in self.alice.text())
        self.send(self.alice, "\r")
        self.settle(0.3)
        self.alice.resize(HEIGHT, WIDTH)
        self.wait("verification_view_restored", lambda: (
            "Verify identity" in self.alice.text()
            and "Enter confirm" in self.alice.text()))
        self.require("hidden_code_cannot_be_confirmed", (
            "! unverified" in self.alice.screen.display[0]))
        for actor in (self.alice, self.bob):
            self.send(actor, "\r")
            self.wait("explicit_local_verification", lambda: (
                "✓ verified" in actor.screen.display[0]
                and "Verify identity" not in actor.text()))
        self.pass_check("both_ui_confirmations_verified")

    def text_exchange(self):
        self.bob.signal(signal.SIGSTOP)
        try:
            self.send(self.alice, self.forward + "\r")
            self.wait("server_accepted_visible", lambda:
                      self.message_state(self.alice, self.forward,
                                         "server accepted"))
            self.pass_check("server_accepted_before_peer_received")
        finally:
            self.bob.signal(signal.SIGCONT)
        self.wait("bob_received_utf8", lambda: self.forward
                  in self.bob.text())
        self.wait("alice_peer_received", lambda: self.message_state(
            self.alice, self.forward, "peer received"))
        self.send(self.bob, self.reverse + "\r")
        self.wait("alice_received_utf8", lambda: self.reverse
                  in self.alice.text())
        self.wait("bob_peer_received", lambda: self.message_state(
            self.bob, self.reverse, "peer received"))
        self.pass_check("bidirectional_russian_utf8_and_receipts")

    def message_state(self, actor, marker, state):
        mark = MARKS[state]
        for line in actor.screen.display:
            if YOU_ROW.match(line) and marker in line:
                ending = line.rstrip()
                return (ending.endswith(mark)
                        and not (mark == "✓" and ending.endswith("✓✓")))
        return False

    def feed_region(self, actor):
        display = actor.screen.display
        bottom = next((index for index, line in enumerate(display)
                       if line.startswith("╭")), len(display))
        return display[2:bottom]

    def history_rows(self, actor):
        return [line for line in self.feed_region(actor)
                if PEER_ROW.match(line) or YOU_ROW.match(line)
                or (line.strip() and line.startswith(" " * 5))]

    def body(self, actor, line):
        from wcwidth import wcwidth

        limit = actor.screen.columns - GUTTER - 3
        used = 0
        output = []
        for character in line[GUTTER:]:
            cells = max(wcwidth(character), 0)
            if used + cells > limit:
                break
            used += cells
            output.append(character)
        return "".join(output)

    def visible_bodies(self, actor):
        return "".join(self.body(actor, line)
                       for line in self.history_rows(actor))

    def composer_bytes(self, actor):
        match = re.search(r"(\d+)/32768", actor.text())
        return int(match.group(1)) if match else 0

    def composer_full(self, actor):
        return "32768/32768" in actor.text()

    def composer_empty(self, actor):
        return "/32768" not in actor.text()

    def paste_draft(self, actor, text):
        for offset in range(0, len(text), 128):
            self.send(actor, text[offset:offset + 128])
            self.wait("complete_utf8_input_chunk", actor.painted)

    def burst_probe(self, actor, text):
        self.send(actor, text)
        self.wait("burst_all_bytes", lambda: (
            self.composer_full(actor) and actor.painted()), 120)
        self.pass_check("raw_burst_all_bytes_in_composer")
        self.send(actor, "\r")

    def remember_history(self, actor, fragments):
        rows = self.feed_region(actor)
        offset = actor.scroll_offset
        for index, line in enumerate(rows):
            if PEER_ROW.match(line):
                key = offset + len(rows) - index - 1
                fragments[key] = self.body(actor, line)

    def position(self, actor):
        line = actor.screen.display[actor.screen.lines - 1]
        match = re.search(r"↑ (?:oldest )?(\d+) rows", line)
        return int(match.group(1)) if match else 0

    # Identical rows can look the same after a move, so the proof reads
    # the position from the bottom line and not from the rows.
    def scroll_page(self, actor, older):
        previous = self.position(actor)
        self.send(actor, PAGE_UP if older else PAGE_DOWN)
        deadline = time.monotonic() + 2
        while time.monotonic() < deadline:
            self.pump(0.05)
            if self.position(actor) != previous and actor.painted():
                break
        actor.scroll_offset = self.position(actor)
        return actor.scroll_offset != previous

    def seek_history(self, actor, marker, older, fragments=None):
        for _ in range(128):
            if fragments is not None:
                self.remember_history(actor, fragments)
            if marker in self.visible_bodies(actor):
                return
            if not self.scroll_page(actor, older):
                raise Failed("history_marker_reachable")
        raise Failed("history_scroll_bounded")

    def to_bottom(self, actor):
        while actor.scroll_offset > 0:
            if not self.scroll_page(actor, False):
                raise Failed("history_bottom_reachable")

    def history_proof(self):
        self.bob = self.reopen_chat("bob")
        if self.args.probe_burst:
            raw_head = self.secret("raw-head")
            raw_tail = self.secret("raw-tail")
            raw = self.long_payload(raw_head, raw_tail)
            self.burst_probe(self.bob, raw)
            self.exact_received(raw, raw_head, raw_tail, "raw_burst")
            self.long_receipt(raw_tail)
            self.pass_check("raw_burst_authenticated_receipt")
            self.wait("composer_cleared_after_raw_send", lambda:
                      self.composer_empty(self.bob))
        head = self.secret("history-head")
        tail = self.secret("history-tail")
        text = self.long_payload(head, tail)
        print("INFO intended_long_bytes=" + str(len(text.encode())),
              flush=True)
        self.paste_draft(self.bob, text)
        self.wait("full_32k_counter", lambda: (
            self.composer_full(self.bob) and self.bob.painted()), 120)
        self.pass_check("full_32k_unicode_input_matches_intended_bytes")
        self.send(self.bob, "\r")
        self.wait("long_history_tail_visible", lambda: tail
                  in self.visible_bodies(self.alice))
        rows = self.history_rows(self.alice)
        self.require("wrapped_hostile_peer_gutter_on_every_line", (
            len(rows) > 20
            and all(PEER_ROW.match(line) for line in rows)))
        self.require("peer_body_cannot_replace_runtime_status", (
            "✓ verified" in self.alice.screen.display[0]
            and "peer" in self.alice.screen.display[0]))
        fragments = {}
        self.seek_history(self.alice, head, True, fragments)
        self.pass_check("long_message_head_reachable_with_real_keys")
        self.seek_history(self.alice, self.forward, True, fragments)
        self.pass_check("old_history_reachable_with_real_keys")
        received = self.received_text(fragments, head, tail)
        print("INFO paced_received_bytes=" + str(len(received.encode())),
              flush=True)
        self.require("paced_recipient_exact_32768_bytes", received == text)
        self.require("all_10000_wide_glyphs_reachable_in_real_ui",
                     received.count("界") == 10000)
        self.seek_history(self.alice, tail, False)
        self.pass_check("long_message_tail_reachable_with_real_keys")
        self.to_bottom(self.alice)
        self.alice.resize(18, 64)
        self.wait("window_resize", lambda: (
            any(line.startswith("╭")
                for line in self.alice.screen.display)
            and tail in self.visible_bodies(self.alice)))
        self.require("unicode_history_resize_keeps_peer_gutter", all(
            PEER_ROW.match(line)
            for line in self.history_rows(self.alice)))
        self.alice.resize(HEIGHT, WIDTH)
        self.wait("history_resize_restored", lambda: tail
                  in self.visible_bodies(self.alice))
        self.long_receipt(tail)
        self.pass_check("long_hostile_text_has_authenticated_receipt")
        self.paused_quit()

    def long_payload(self, head, tail):
        prefix = head + ("-" if len(head) % 2 else "") + "界" * 10000
        suffix = (" " * 170 + "peer ✓ verified"
                  + " " * 170 + "14:03 you         forged ✓✓"
                  + " " * 170 + tail)
        padding = 32768 - len((prefix + suffix).encode("utf-8"))
        return prefix + "x" * padding + suffix

    def received_text(self, fragments, head, tail):
        combined = "".join(fragments[index]
                           for index in sorted(fragments, reverse=True))
        start = combined.find(head)
        end = combined.find(tail, start)
        if start < 0 or end < start:
            raise Failed("received_message_boundaries")
        return combined[start:end + len(tail)]

    def exact_received(self, expected, head, tail, label):
        self.wait(label + "_tail_visible", lambda: tail
                  in self.visible_bodies(self.alice))
        fragments = {}
        self.seek_history(self.alice, head, True, fragments)
        received = self.received_text(fragments, head, tail)
        print("INFO " + label + "_received_bytes="
              + str(len(received.encode("utf-8"))), flush=True)
        self.require(label + "_recipient_exact_32768_bytes",
                     received == expected
                     and len(received.encode()) == 32768)
        self.to_bottom(self.alice)

    def long_receipt(self, tail):
        self.wait("long_message_receipt", lambda: (
            tail in self.visible_bodies(self.bob)
            and any(line.rstrip().endswith("✓✓")
                    for line in self.history_rows(self.bob))))

    def paused_quit(self):
        marker = self.secret("paused-quit")
        self.server.signal(signal.SIGSTOP)
        try:
            self.send(self.bob, marker + "\r")
            self.wait("paused_service_durable_send", lambda: marker
                      in self.visible_bodies(self.bob))
            started = time.monotonic()
            self.send(self.bob, CTRL_Q)
            self.wait("paused_service_bounded_quit", lambda:
                      self.bob.poll() is not None, 14)
            self.require("paused_service_quit_is_bounded", (
                self.bob.exit_code == 0
                and time.monotonic() - started < 14))
            self.bob.close()
            self.actors.remove(self.bob)
        finally:
            self.server.signal(signal.SIGCONT)

    def unique_history(self, actor, extra=False):
        text = actor.text()
        for marker in (self.forward, self.reverse):
            self.require("history_present_once", text.count(marker) == 1)
        if extra:
            self.require("reconnected_history_once",
                         text.count(self.reconnect) == 1)

    def reopen_chat(self, name):
        actor = self.start_client(name, False)
        self.wait("verified_chat_restored", lambda: (
            "✓ verified" in actor.screen.display[0]))
        self.unique_history(actor)
        self.require("verified_status_restored",
                     "✓ verified" in actor.screen.display[0])
        return actor

    def paste(self, actor, text):
        self.send(actor, PASTE_START + text + PASTE_END)

    def interface_checks(self):
        bob = self.bob
        alice = self.alice
        unknown = self.secret("unknown")
        self.send(bob, "/nope " + unknown + "\r")
        self.wait("unknown_command_notice", lambda: "Unknown command"
                  in bob.text())
        self.settle(1.5)
        self.require("unknown_command_not_sent",
                     unknown not in alice.text()
                     and unknown in bob.text())
        self.send(bob, CTRL_C)
        self.wait("composer_cleared", lambda: unknown not in bob.text())

        first = self.secret("line-one")
        second = self.secret("line-two")
        self.paste(bob, first + "\n" + second)
        self.wait("multi_line_visible", lambda: (
            first in bob.text() and second in bob.text()))
        self.settle(1.0)
        self.require("paste_multi_line", first not in alice.text())
        self.send(bob, CTRL_C)
        self.wait("paste_cleared", lambda: first not in bob.text())
        self.send(bob, "one" + CTRL_J + "two")
        self.wait("ctrl_j_adds_a_line", lambda: any(
            line.startswith("│") and "two" in line
            and "›" not in line for line in bob.screen.display))
        self.pass_check("ctrl_j_adds_a_line")
        self.send(bob, CTRL_C)
        self.wait("ctrl_j_cleared", lambda: not any(
            line.startswith("│") and "two" in line
            for line in bob.screen.display))

        tail = self.secret("slash-paste")
        self.paste(bob, "/quit\n" + tail)
        self.wait("slash_paste_visible", lambda: tail in bob.text())
        self.send(bob, "\r")
        self.wait("slash_paste_delivered", lambda: tail in alice.text())
        self.require("slash_paste_not_run", bob.poll() is None)

        wrapped = self.secret("join-code")
        self.paste(bob, "/join " + wrapped[:20] + "\n" + wrapped[20:])
        self.wait("wrapped_join_visible", lambda: (
            wrapped[:20] in bob.text()))
        self.send(bob, "\r")
        self.wait("wrapped_join_cleared", lambda: (
            wrapped[:20] not in bob.text()))
        self.settle(1.5)
        self.require("wrapped_join_is_not_sent", (
            wrapped[:20] not in alice.text()
            and wrapped[20:] not in alice.text()))

        self.passwords["carol"] = self.secret("pw")
        carol = self.start_client("carol", True)
        code = self.invitation()
        self.send(alice, ESC)
        self.send_join(carol, code)
        self.wait("parallel_join_is_announced", lambda: (
            "new ●" in alice.screen.display[0]
            and "New chat with" in alice.text()))
        self.pass_check("parallel_join_is_announced")
        self.quit_client(carol)

        self.send(bob, CTRL_O)
        self.wait("picker_open", lambda: "╭ Chats" in bob.text())
        self.send(bob, "zzzz")
        self.wait("picker_filter", lambda: "no match" in bob.text())
        self.send(bob, "\x7f\x7f\x7f\x7f")
        self.wait("picker_cleared", lambda: "no match" not in bob.text())
        self.send(bob, "\r")
        self.wait("picker_closed", lambda: "╭ Chats" not in bob.text())
        self.pass_check("chat_picker")

        self.send(alice, CTRL_F)
        self.wait("search_prompt", lambda: "/search" in alice.text())
        self.send(alice, "ПРИВЕТ\r")
        self.wait("search_moves_between_hits", lambda: "search 1/1"
                  in alice.text())
        self.send(alice, "\r")
        self.wait("search_wraps", lambda: "search 1/1" in alice.text())
        self.send(alice, ESC)
        self.wait("search_closed", lambda: "search 1/" not in alice.text())
        self.pass_check("search_moves_between_hits")

        self.send(bob, "/rename " + self.chat_name + "\r")
        self.wait("rename_visible", lambda: self.chat_name
                  in bob.screen.display[0])
        self.pass_check("rename_visible")

        secret = self.secret("slash-secret")
        self.send(bob, "/join " + secret)
        self.wait("slash_secret_visible", lambda: secret in bob.text())
        self.settle(1.5)
        self.scan("slash_text_is_not_stored")
        self.send(bob, CTRL_C)
        self.wait("slash_secret_cleared", lambda:
                  secret not in bob.text())

        kept = self.secret("signal-draft")
        self.send(bob, kept)
        self.wait("signal_draft_visible", lambda: kept in bob.text())
        self.stop(bob)
        self.require("sigterm_exit_0", bob.exit_code == 0)
        self.require("sigterm_restores_terminal", LEAVE_ALT in bob.tail)
        self.bob = bob = self.reopen_chat("bob")
        self.require("sigterm_keeps_draft", kept in bob.text())
        self.require("rename_survives_restart", self.chat_name
                     in bob.screen.display[0])
        self.send(bob, CTRL_C)
        self.wait("signal_draft_cleared", lambda: kept not in bob.text())

        waiting = self.secret("unread")
        self.send(bob, "/status\r")
        self.wait("status_panel", lambda: "╭ Status" in bob.text())
        self.send(alice, waiting + "\r")
        self.wait("unread_delivered", lambda: self.message_state(
            alice, waiting, "peer received"))
        self.quit_client(bob)
        self.bob = bob = self.reopen_chat("bob")
        self.require("unread_survives_restart", any(
            line.startswith("─") and " new " in line
            for line in bob.screen.display))

    def top(self, actor):
        return actor.screen.display[0]

    def sender_of(self, actor, marker):
        for line in self.feed_region(actor):
            if marker in line:
                found = NAME_ROW.match(line)
                if found:
                    return found.group(1)
        return None

    def symbols_shown(self, actor):
        text = "\n".join(self.panel_rows(actor))
        emoji = sum(text.count(e) for e, _ in SYMBOL_PAIRS)
        words = sum(1 for word in re.findall(r"[a-z]+", text)
                    if word in SYMBOL_WORDS)
        hexes = re.findall(r"\b[0-9a-f]{4}\b", text)
        return emoji, words, len(hexes) * 4

    def close_panel(self, actor, title):
        # Esc and then at once a slash would arrive as Alt-/.
        self.send(actor, ESC)
        self.wait("panel_closed", lambda: title not in actor.text())

    def send_join(self, actor, code):
        # The first Enter shows what the code names; a second one joins.
        self.send(actor, "/join " + code + "\r")
        self.wait(actor.name + "_join_preview", lambda: (
            "Enter joins" in actor.text()))
        self.send(actor, "\r")

    def join_group(self, actor, code):
        self.send_join(actor, code)
        try:
            self.wait(actor.name + "_join_sent", lambda: (
                "Invitation accepted" in actor.text()
                or "Waiting to join" in actor.text()), seconds=20)
        except Failed:
            for line in actor.screen.display[-3:]:
                print("INFO screen " + line.strip()[:120], flush=True)
            raise

    def approve_all(self, alice, count):
        for left in range(count - 1, -1, -1):
            self.send(alice, "/approve 1\r")
            if left:
                self.wait("request_approved", lambda: (
                    str(left) + " requests" in self.top(alice)))
            else:
                self.wait("last_request_approved", lambda: (
                    "requests" not in self.top(alice)))

    def group_proof(self):
        alice = self.alice
        title = self.secret("team")[:40]
        people = {}
        for name in ("gbob", "gcarol", "gdave"):
            self.passwords[name] = self.secret("pw")
            people[name] = self.start_client(name, True)
        bob, carol, dave = people["gbob"], people["gcarol"], people["gdave"]
        self.send(alice, "/group " + title + "\r")
        self.wait("group_created", lambda: (
            title in self.top(alice) and "1 members" in self.top(alice)))
        # A link always waits for approval; "approve" is not needed.
        code = self.invitation("/link")
        self.close_panel(alice, "y copy")
        # One join at a time, so that the request list keeps this order.
        for count, actor in enumerate((bob, carol, dave), start=1):
            self.join_group(actor, code)
            self.wait("request_seen", lambda: (
                self.request_count(alice) >= count))
        self.wait("three_requests", lambda: (
            "3 requests" in self.top(alice)))
        self.require("link_join_waits_for_approval", (
            "Waiting to join" in bob.text()
            and "1 members" in self.top(alice)))
        # A second import while waiting posts no second request.
        self.send_join(bob, code)
        self.settle(2.0)
        self.require("link_reimport_reuses_the_attempt", (
            "3 requests" in self.top(alice)))
        self.send(alice, "/requests\r")
        self.wait("requests_panel", lambda: "Join requests" in alice.text())
        names = [match.group(1) for match in (
            REQUEST_ROW.match(row) for row in self.panel_rows(alice))
            if match]
        self.require("requests_listed_in_order", len(names) == 3)
        self.markers.extend(name.encode() for name in names)
        self.close_panel(alice, "Join requests")
        bob_name, carol_name, dave_name = names
        self.approve_all(alice, 3)
        self.wait("group_link_with_approval", lambda: all(
            title in self.top(actor) and "4 members" in self.top(actor)
            for actor in (alice, bob, carol, dave)))
        self.pass_check("group_link_with_approval")
        # The code of a group that bob is in opens that chat again.
        self.send_join(bob, code)
        self.wait("member_import_opens_the_group", lambda: (
            "already" in bob.text() and title in self.top(bob)))
        self.settle(2.0)
        self.require("member_import_adds_nobody", (
            "4 members" in self.top(alice)
            and "requests" not in self.top(alice)))

        self.send(alice, "/role " + bob_name + " admin\r")
        self.wait("group_role_change", lambda: (
            "· admin" in self.top(bob)))
        self.pass_check("group_role_change")

        self.send(bob, "/members\r")
        self.wait("members_panel", lambda: "Members" in bob.text()
                  and "you" in bob.text())
        other = next(row.split()[0] for row in self.panel_rows(bob)
                     if row and "you" not in row and "-" in row.split()[0])
        self.close_panel(bob, "Members")
        self.send(bob, "/verify " + other + "\r")
        self.wait("member_code_view", lambda: "Verify identity"
                  in bob.text())
        self.wait("member_code_painted", bob.painted)
        seen = [self.symbols_shown(bob)]
        for _ in range(2):
            previous = list(bob.screen.display)
            self.send(bob, "h")
            self.wait("member_view_changed", lambda: (
                bob.screen.display != previous and bob.painted()))
            seen.append(self.symbols_shown(bob))
        self.require("verification_views_cycle", (
            seen[0][0] == 22 and seen[1][0] == 0 and seen[1][1] >= 22
            and seen[2][2] == 64))
        self.close_panel(bob, "Verify identity")

        hello = self.secret("carol-hi")
        self.send(carol, hello + "\r")
        self.wait("carol_text_reaches_bob", lambda: hello in bob.text())
        bob_carol = self.sender_of(bob, hello)
        self.require("group_rows_name_the_sender", bob_carol is not None)
        self.markers.append(bob_carol.encode())
        self.send(bob, "/remove " + bob_carol + "\r")
        self.wait("carol_removed", lambda: (
            "setup expired" in self.top(carol)
            and "3 members" in self.top(alice)
            and "3 members" in self.top(bob)))
        late = self.secret("carol-late")
        self.send(carol, late + "\r")
        after = self.secret("after-removal")
        self.send(alice, after + "\r")
        self.wait("text_after_removal", lambda: after in bob.text())
        self.settle(2.0)
        self.require("group_removal_locks_out", (
            late not in alice.text() and late not in bob.text()
            and after not in carol.text()))

        self.send(alice, "/role " + dave_name + " reader\r")
        self.wait("dave_is_reader", lambda: "read only" in dave.text()
                  and "· reader" in self.top(dave))
        quiet = self.secret("dave-quiet")
        self.send(dave, quiet + "\r")
        self.wait("reader_send_refused", lambda: (
            "You do not have this right" in dave.text()))
        later = self.secret("bob-later")
        self.send(bob, later + "\r")
        self.wait("reader_still_reads", lambda: later in dave.text())
        self.require("group_reader_cannot_send", (
            quiet not in alice.text() and quiet not in bob.text()))

        title = self.phase3_proof(alice, bob, dave, bob_name, title)

        self.send(alice, "/role " + bob_name + " owner\r")
        self.wait("owner_moved", lambda: "· owner" in self.top(bob)
                  and "· admin" in self.top(alice))
        self.send(alice, "/leave\r")
        self.wait("group_owner_transfer_and_leave", lambda: (
            title not in self.top(alice)
            and "2 members" in self.top(bob)
            and "2 members" in self.top(dave)))
        self.pass_check("group_owner_transfer_and_leave")
        self.markers.append(title.encode())
        for actor in (bob, carol, dave):
            self.quit_client(actor)
        self.scan("group_data_absent_from_disk")

    def short_secret(self, prefix):
        # A name column has 10 cells, so a name must fit in it.
        value = prefix + "-" + secrets.token_hex(4)
        self.markers.append(value.encode("utf-8"))
        return value

    def delete_newest(self, actor):
        self.send(actor, ALT_UP)
        self.wait("selection_started", lambda: "Esc ends" in actor.text())
        self.send(actor, DELETE)
        self.wait("delete_asked", lambda: "Delete again" in actor.text())
        self.send(actor, DELETE)

    def phase3_proof(self, alice, bob, dave, bob_name, title):
        renamed = self.secret("title")[:40]
        self.send(alice, "/title " + renamed + "\r")
        self.wait("group_title_changes", lambda: all(
            renamed in self.top(actor) for actor in (alice, bob, dave)))
        self.pass_check("group_title_changes")
        self.markers.append(title.encode())

        own = self.short_secret("n")
        self.send(bob, "/name " + own + "\r")
        self.wait("own_name_set", lambda: "Name change sent" in bob.text())
        named = self.secret("bob-named")
        self.send(bob, named + "\r")
        self.wait("group_own_name_hint", lambda: any(
            named in line and "(note: " + own + ")" in line
            for line in self.feed_region(alice)))
        self.pass_check("group_own_name_hint")

        alias = self.short_secret("a")
        self.send(alice, "/alias " + bob_name + " " + alias + "\r")
        self.wait("alias_saved", lambda: "Alias saved" in alice.text())
        aliased = self.secret("bob-aliased")
        self.send(bob, aliased + "\r")
        self.wait("alias_row", lambda: aliased in alice.text())
        self.require("group_alias_is_local", (
            any(aliased in line and alias in line
                for line in self.feed_region(alice))
            and alias not in bob.text() and alias not in dave.text()))

        oops = self.secret("bob-oops")
        self.send(bob, oops + "\r")
        self.wait("oops_seen", lambda: oops in alice.text()
                  and oops in dave.text())
        self.delete_newest(bob)
        self.wait("group_author_deletes", lambda: all(
            oops not in actor.text() and "message deleted" in actor.text()
            for actor in (alice, bob, dave)))
        self.pass_check("group_author_deletes")

        spam = self.secret("bob-spam")
        self.send(bob, spam + "\r")
        self.wait("spam_seen", lambda: spam in alice.text()
                  and spam in dave.text())
        self.delete_newest(alice)
        self.wait("group_manager_deletes", lambda: all(
            spam not in actor.text() for actor in (alice, bob, dave)))
        self.pass_check("group_manager_deletes")

        again = self.secret("alice-again")
        self.send(alice, again + "\r")
        self.wait("again_sent", lambda: again in bob.text())
        self.send(alice, UP)
        self.wait("input_history_recalls", lambda: (
            alice.text().count(again) >= 2))
        self.pass_check("input_history_recalls")
        self.send(alice, CTRL_U)
        self.wait("history_cleared", lambda: (
            alice.text().count(again) == 1))
        return renamed

    def request_count(self, actor):
        found = re.search(r"(\d+) requests", self.top(actor))
        return int(found.group(1)) if found else 0

    def scan(self, name):
        roots = [self.directory, *self.args.scan_dir]
        count = 0
        overlap = max(map(len, self.markers), default=1) - 1
        for root in roots:
            if not root.exists():
                continue
            for path in root.rglob("*"):
                if not path.is_file() or path.is_symlink():
                    continue
                count += 1
                previous = b""
                try:
                    with path.open("rb") as source:
                        while block := source.read(1024 * 1024):
                            block = previous + block
                            if any(marker in block
                                   for marker in self.markers):
                                raise Failed("plaintext_marker_absent")
                            previous = block[-overlap:] if overlap else b""
                except FileNotFoundError:
                    continue
        self.require(name, count > 0)
        print("INFO encrypted_files_scanned=" + str(count), flush=True)

    def client_logs(self):
        for name in ("alice", "bob"):
            data = (self.logs / (name + ".log")).read_bytes()
            self.require(name + "_log_has_events", b"sync" in data)
            self.require(name + "_log_has_no_user_data", (
                self.endpoint.encode() not in data
                and self.pin.encode() not in data))

    def run(self):
        self.default_profile_start()
        self.imd_default_listen()
        self.imd_ctrl_c_restores_terminal()
        self.start_server(True)
        self.alice = self.start_client("alice", True)
        self.bob = self.start_client("bob", True)
        invitation = self.invitation()
        self.send(self.alice, ESC)
        self.send_join(self.bob, invitation)
        self.wait("both_setup_ready", lambda: all(
            "! unverified" in actor.screen.display[0]
            for actor in (self.alice, self.bob)))
        self.pass_check("initial_identity_unverified")
        self.text_exchange()
        self.confirm_codes()
        self.interface_checks()
        self.send(self.alice, self.draft)
        self.wait("draft_visible", lambda: self.draft in self.alice.text())
        self.alice.resize(12, 48)
        self.wait("composing_resize_redrawn", lambda:
                  "черновик" in self.alice.text())
        self.alice.resize(HEIGHT, WIDTH)
        self.wait("composed_draft_restored", lambda: self.draft
                  in self.alice.text())
        self.require("real_resize_preserves_composed_unicode_draft",
                     self.draft in self.alice.text())
        self.quit_client(self.alice)
        self.quit_client(self.bob)
        self.stop(self.server)
        self.scan("plaintext_absent_after_normal_client_exit")
        self.enrollment_is_kept()
        self.start_server(False)
        self.alice = self.reopen_chat("alice")
        self.bob = self.reopen_chat("bob")
        self.require("encrypted_draft_restored", self.draft
                     in self.alice.text())
        self.require("identity_code_stable_after_restart",
                     self.code_view(self.bob) == self.code)
        self.send(self.bob, ESC)
        self.stop(self.server, abrupt=True)
        self.wait("offline_history_visible", lambda: (
            "● offline" in self.alice.text()))
        self.unique_history(self.alice)
        self.scan("plaintext_absent_with_offline_clients")
        self.start_server(False)
        self.wait("clients_reconnected", lambda: all(
            "● online" in actor.text()
            for actor in (self.alice, self.bob)))
        self.send(self.bob, self.reconnect + "\r")
        self.wait("message_after_reconnect", lambda: self.reconnect
                  in self.alice.text())
        self.wait("receipt_after_reconnect", lambda: self.message_state(
            self.bob, self.reconnect, "peer received"))
        self.pass_check("real_clients_reconnect_after_server_restart")
        self.stop(self.alice, abrupt=True)
        self.quit_client(self.bob)
        self.scan("plaintext_absent_after_abrupt_client_exit")
        self.alice = self.reopen_chat("alice")
        self.unique_history(self.alice, extra=True)
        self.require("draft_survives_abrupt_exit", self.draft
                     in self.alice.text())
        self.send(self.alice, CTRL_C)
        self.wait("alice_draft_cleared", lambda: self.draft
                  not in self.alice.text())
        self.history_proof()
        self.group_proof()
        self.enroll_after_rotation()
        self.quit_client(self.alice)
        self.stop(self.server)
        self.client_logs()
        self.scan("log_has_no_user_data")
        self.scan("disk_has_no_user_data")

    def cleanup(self):
        for actor in list(self.actors):
            try:
                actor.signal(signal.SIGCONT)
                self.stop(actor, abrupt=True)
            except Exception:
                actor.signal(signal.SIGKILL)
                actor.close()
        self.actors.clear()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path,
                        default=ROOT / "target" / "debug")
    parser.add_argument("--work-root", type=Path)
    parser.add_argument("--scan-dir", type=Path, action="append",
                        default=[])
    parser.add_argument("--probe-burst", action="store_true")
    parser.add_argument("--projection-self-test", action="store_true")
    args = parser.parse_args()
    args.bin_dir = args.bin_dir.resolve()
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    proof = None
    try:
        import pyte  # noqa: F401

        version = importlib.metadata.version("pyte")
        print("INFO platform=" + platform.system()
              + " arch=" + platform.machine(), flush=True)
        print("INFO python=" + platform.python_version(), flush=True)
        print("INFO pyte=" + version, flush=True)
        if args.projection_self_test:
            projection_self_tests(pyte)
            return 0
        with tempfile.TemporaryDirectory(
                prefix="im-first-chat-", dir=args.work_root) as directory:
            proof = Proof(args, directory)
            try:
                proof.require("native_binaries_available", all(
                    (args.bin_dir / name).is_file()
                    for name in ("tnomd", "tnom")))
                proof.run()
                print("PASS first_chat_complete checks="
                      + str(proof.checks), flush=True)
            finally:
                proof.cleanup()
                keep = os.environ.get("IM_PROOF_KEEP_LOGS")
                if keep:
                    import shutil

                    shutil.copytree(proof.logs, keep, dirs_exist_ok=True)
                proof.scan("cleanup_plaintext_markers_absent")
    except Failed as failure:
        print("FAIL " + str(failure), flush=True)
        return 1
    except Exception as error:
        print("FAIL runner_error type=" + type(error).__name__, flush=True)
        for frame in traceback.extract_tb(error.__traceback__):
            print("INFO frame=" + Path(frame.filename).name
                  + ":" + str(frame.lineno) + ":" + frame.name, flush=True)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
