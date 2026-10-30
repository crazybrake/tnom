#!/usr/bin/env python3
"""Prove first chat through real processes and memory-only PTYs."""

import argparse
import base64
import codecs
import ctypes
import ctypes.util
import errno
import fcntl
import importlib.metadata
import importlib.util
import locale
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


def complete_invitation(text):
    if len(text) > 65536 or not re.fullmatch(r"im1:[A-Za-z0-9_-]+", text):
        return False
    value = text[4:]
    try:
        data = base64.urlsafe_b64decode(value + "=" * (-len(value) % 4))
    except ValueError:
        return False
    if base64.urlsafe_b64encode(data).decode().rstrip("=") != value:
        return False
    if len(data) < 238 or data[:8] != b"IMINV001":
        return False
    endpoint = int.from_bytes(data[88:90], "big")
    offset = 170 + endpoint
    if endpoint > 1024 or offset + 4 > len(data):
        return False
    package = int.from_bytes(data[offset:offset + 4], "big")
    return package <= 16384 and len(data) == offset + 4 + package + 64


def ncurses_setup():
    os.environ["TERM"] = "xterm-256color"
    locale.setlocale(locale.LC_ALL, "en_US.UTF-8"
                     if sys.platform == "darwin" else "C.UTF-8")
    library = ("/usr/lib/libncurses.5.4.dylib"
               if sys.platform == "darwin"
               else ctypes.util.find_library("ncursesw"))
    native = ctypes.CDLL(library)
    native.initscr.restype = ctypes.c_void_p
    window = native.initscr()
    native.raw()
    native.noecho()
    native.curs_set(0)
    native.keypad.argtypes = [ctypes.c_void_p, ctypes.c_bool]
    native.keypad(window, True)
    native.set_escdelay(25)
    native.timeout.argtypes = [ctypes.c_int]
    native.get_wch.argtypes = [ctypes.POINTER(ctypes.c_uint32)]
    native.refresh()
    return native, window


def ncurses_input(done_r, native, window, expected):
    received = bytearray()
    done = False
    index = 0
    last_progress = time.monotonic()
    while True:
        if not done and select.select([done_r], [], [], 0)[0]:
            os.read(done_r, 1)
            done = True
        native.timeout(10 if done else (0 if index else 40))
        value = ctypes.c_uint32()
        status = native.get_wch(ctypes.byref(value))
        index = (index + 1) % 256
        if status == 0:
            received.extend(chr(value.value).encode("utf-8"))
            last_progress = time.monotonic()
        elif status == -1:
            index = 0
            if done:
                pending = fcntl.ioctl(0, termios.FIONREAD,
                                      struct.pack("I", 0))
                empty = struct.unpack("I", pending)[0] == 0
                tail = received.endswith(expected[-40:])
                quiet = time.monotonic() - last_progress >= 0.1
                if empty and (tail or quiet):
                    break
    native.endwin()
    return received


def raw_input_control(settings, data, gated, wide=False):
    ready_r, ready_w = os.pipe()
    go_r, go_w = os.pipe()
    done_r, done_w = os.pipe()
    result_r, result_w = os.pipe()
    pid, master = pty.fork()
    if pid == 0:
        try:
            os.close(ready_r)
            os.close(go_w)
            os.close(done_w)
            os.close(result_r)
            fcntl.ioctl(0, termios.TIOCSWINSZ,
                        struct.pack("HHHH", 50, 160, 0, 0))
            native, window = ncurses_setup() if wide else (None, None)
            termios.tcsetattr(0, termios.TCSANOW, settings)
            os.write(ready_w, b"1")
            if gated:
                if not select.select([go_r], [], [], 20)[0]:
                    os._exit(2)
                os.read(go_r, 1)
            if wide:
                received = ncurses_input(done_r, native, window, data)
            else:
                received = bytearray()
                done = False
                while not done:
                    available = select.select([0, done_r], [], [], 20)[0]
                    if not available:
                        os._exit(3)
                    if done_r in available:
                        os.read(done_r, 1)
                        done = True
                    if 0 in available:
                        received.extend(os.read(0, 65536))
                while select.select([0], [], [], 0)[0]:
                    block = os.read(0, 65536)
                    if not block:
                        break
                    received.extend(block)
            result = struct.pack("!QB", len(received), received == data)
            os.write(result_w, result)
            os._exit(0)
        except Exception:
            os._exit(4)
    descriptors = [ready_r, ready_w, go_r, go_w, done_r, done_w,
                   result_r, result_w, master]
    try:
        os.close(ready_w)
        os.close(go_r)
        os.close(done_r)
        os.close(result_w)
        if not select.select([ready_r], [], [], 5)[0]:
            raise Failed("raw_control_ready")
        os.read(ready_r, 1)
        matched = termios.tcgetattr(master) == settings
        os.set_blocking(master, False)
        pending = memoryview(data)
        released = not gated
        blocked = False
        output = 0
        deadline = time.monotonic() + 20
        while pending:
            if time.monotonic() >= deadline:
                raise Failed("raw_control_write")
            try:
                count = os.write(master, pending[:4096])
                pending = pending[count:]
            except BlockingIOError:
                blocked = True
                if not released:
                    os.write(go_w, b"1")
                    released = True
                ready = select.select([master], [master], [], 0.1)[0]
                if ready:
                    output += len(os.read(master, 65536))
        if not released:
            os.write(go_w, b"1")
        os.write(done_w, b"1")
        deadline = time.monotonic() + 5
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise Failed("raw_control_result")
            ready = select.select([result_r, master], [], [], remaining)[0]
            if result_r in ready:
                break
            if master in ready:
                try:
                    output += len(os.read(master, 65536))
                except OSError as error:
                    if error.errno != errno.EIO:
                        raise
        result = os.read(result_r, 9)
        if len(result) != 9:
            raise Failed("raw_control_result_size")
        count, equal = struct.unpack("!QB", result)
        _, status = os.waitpid(pid, 0)
        if os.waitstatus_to_exitcode(status) != 0:
            raise Failed("raw_control_exit")
        pid = None
        return count, bool(equal), matched, blocked, output
    finally:
        if pid is not None:
            try:
                os.kill(pid, signal.SIGKILL)
                os.waitpid(pid, 0)
            except ProcessLookupError:
                pass
        for descriptor in descriptors:
            try:
                os.close(descriptor)
            except OSError:
                pass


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
    def __init__(self, name, executable, arguments):
        import pyte

        self.name = name
        self.screen = projection_screen(pyte)(160, 50)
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
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            size = struct.pack("HHHH", 50, 160, 0, 0)
            fcntl.ioctl(0, termios.TIOCSWINSZ, size)
            environment = dict(os.environ)
            environment["TERM"] = "xterm-256color"
            locale = ("C.UTF-8" if sys.platform == "linux"
                      else "en_US.UTF-8")
            environment["LC_ALL"] = locale
            environment["LANG"] = locale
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
        for name in ("server", "alice", "bob"):
            self.passwords[name] = self.secret("pw")
        self.forward = (self.secret("a")
                        + " Привет из первого чата")
        self.reverse = self.secret("b") + " Ответ по-русски"
        self.reconnect = self.secret("reconnect")
        self.draft = (self.secret("draft")
                      + " Сохранённый черновик")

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

    def diagnose(self, phase):
        for actor in self.actors:
            text = actor.text()
            flags = {
                "alive": actor.poll() is None,
                "chat_list": "Chats" in text,
                "conversation": "Message:" in text,
                "setup_ready": "Setup: ready" in text,
                "setup_pending": "Setup: pending" in text,
                "online": "Connection: online" in text,
                "offline": "Connection: offline" in text,
                "action_failed": "Action failed" in text,
                "history_peer": sum(line.startswith("Peer ")
                                    for line in self.history_rows(actor)),
                "history_you": sum(line.startswith("You ")
                                   for line in self.history_rows(actor)),
                "history_bare": sum(not line.startswith(("Peer ", "You "))
                                    for line in self.history_rows(actor)),
                "composer_bytes": self.composer_bytes(actor) or 0,
                "cursor_y": actor.screen.cursor.y,
                "rep_sequences": actor.rep_sequences,
                "rep_cells": actor.rep_cells,
                "scroll_up": actor.scroll_up_sequences,
                "scroll_down": actor.scroll_down_sequences,
            }
            fields = " ".join(name + "=" + str(int(value))
                              for name, value in flags.items())
            print("INFO phase=" + phase + " actor=" + actor.name
                  + " " + fields, flush=True)

    def send(self, actor, text):
        pending = memoryview(text.encode("utf-8"))
        deadline = time.monotonic() + 20
        while pending:
            if actor.poll() is not None or time.monotonic() >= deadline:
                raise Failed("pty_write")
            try:
                count = os.write(actor.fd, pending[:4096])
                pending = pending[count:]
            except BlockingIOError:
                self.pump()

    def spawn(self, name, executable, arguments):
        actor = Actor(name, executable, arguments)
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
            self.wait("process_exit", lambda: actor.poll() is not None, 10)
        except Failed:
            actor.signal(signal.SIGKILL)
            self.wait("process_kill", lambda: actor.poll() is not None, 10)
        actor.close()
        self.actors.remove(actor)

    def quit_client(self, actor):
        self.send(actor, "\x1b")
        self.wait("chat_list_for_exit", lambda: "Chats" in actor.text())
        self.send(actor, "q")
        self.wait("normal_client_exit", lambda: actor.poll() is not None)
        self.require("normal_client_exit", actor.exit_code == 0)
        actor.close()
        self.actors.remove(actor)

    def start_server(self, setup):
        arguments = ["--profile", self.directory / "server",
                     "--listen", self.endpoint or "127.0.0.1:0"]
        if setup:
            arguments.append("--setup")
        actor = self.spawn("server", self.args.bin_dir / "im-server",
                           arguments)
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
        actor = self.spawn(name, self.args.bin_dir / "im-tui",
                           ["--profile", self.directory / name])
        self.masked(actor, "Password:", self.passwords[name])
        if setup:
            self.masked(actor, "Confirm password:", self.passwords[name])
            self.wait(name + "_endpoint", lambda: "Endpoint:"
                      in actor.text())
            self.send(actor, self.endpoint + "\r")
            self.wait(name + "_pin", lambda: "TLS pin:" in actor.text())
            self.send(actor, self.pin + "\r")
            self.masked(actor, "Enrollment:", self.enrollment)
        self.wait(name + "_profile_ready", lambda: (
            "Chats" in actor.text()
            and "Profile unlocked" in actor.text()), reject=lambda: any(
                reason in actor.text() for reason in (
                    "Unlock or setup failed", "Profile could not open")))
        self.require(name + "_native_chat_list", "Chats" in actor.text())
        self.require(name + "_password_not_echoed",
                     self.passwords[name] not in actor.tail)
        if setup:
            self.require(name + "_enrollment_not_echoed",
                         self.enrollment not in actor.tail)
        return actor

    def invitation(self):
        self.send(self.alice, "i")
        self.wait("invitation_view", lambda: "copy the exact wrapped text"
                  in self.alice.text())
        lines = {}
        total = None
        while total is None or len(lines) < total:
            def painted():
                page = self.invitation_page()
                if page is None:
                    return False
                _, _, count, values = page
                width = self.alice.screen.columns - 1
                return all(len(value) == width if number < count
                           else bool(value)
                           for number, value in values.items())

            self.wait("invitation_page_painted", painted)
            display = self.alice.screen.display
            page = re.search(r"Lines (\d+)-(\d+) of (\d+)", display[4])
            if not page:
                raise Failed("invitation_page_metadata")
            first, last, total = map(int, page.groups())
            for offset, number in enumerate(range(first, last + 1)):
                lines[number] = display[5 + offset].rstrip()
            if len(lines) < total:
                self.send(self.alice, "\x1b[6~")
                def advanced():
                    current = self.invitation_page()
                    return current is not None and current[0] != first

                self.wait("invitation_next_page", advanced)
        def complete():
            page = self.invitation_page()
            if page is None:
                return False
            lines.update(page[3])
            candidate = "".join(lines[index]
                                for index in range(1, total + 1))
            return complete_invitation(candidate)

        self.wait("complete_invitation_painted", complete)
        invitation = "".join(lines[index] for index in range(1, total + 1))
        self.require("complete_invitation_from_ui",
                     complete_invitation(invitation))
        self.markers.append(invitation.encode("ascii"))
        return invitation

    def invitation_page(self):
        display = self.alice.screen.display
        page = re.search(r"Lines (\d+)-(\d+) of (\d+)", display[4])
        if page is None:
            return None
        first, last, total = map(int, page.groups())
        values = {number: display[5 + offset].rstrip()
                  for offset, number in enumerate(range(first, last + 1))}
        return first, last, total, values

    def open_alice_chat(self):
        self.send(self.alice, "\x1b")
        self.wait("alice_chat_ready", lambda: "Setup: ready"
                  in self.alice.text())
        self.send(self.alice, "\r")
        self.wait("alice_conversation", lambda: "Message:"
                  in self.alice.text())

    def code_view(self, actor):
        self.send(actor, "\x16")
        self.wait("identity_code_view", lambda: "Identity verification"
                  in actor.text())
        code = " ".join(actor.screen.display[8:12])
        groups = re.findall(r"\b[0-9a-f]{4}\b", code)
        result = "".join(groups)
        self.require("full_real_identity_code", len(result) == 64)
        return result

    def confirm_codes(self):
        left = self.code_view(self.alice)
        right = self.code_view(self.bob)
        self.require("both_real_codes_match", left == right)
        self.code = left
        self.alice.resize(10, 20)
        self.wait("narrow_terminal_redrawn", lambda: "Enlarge terminal"
                  in self.alice.screen.display[9])
        self.send(self.alice, "\r")
        self.wait("narrow_confirmation_rejected", lambda:
                  "Enlarge terminal" in self.alice.screen.display[8])
        self.alice.resize(50, 160)
        self.wait("verification_view_restored", lambda: (
            "Identity verification" in self.alice.text()
            and "confirm displayed code" in self.alice.text()))
        self.require("real_resize_preserves_unconfirmed_snapshot", (
            "Verification: unverified" in self.alice.text()))
        for actor in (self.alice, self.bob):
            self.send(actor, "\r")
            self.wait("explicit_local_verification", lambda: (
                "Verification: verified" in actor.text()
                and "Message:" in actor.text()))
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
        return any(line.startswith("You ") and marker in line
                   and "[" + state + "]" in line.partition("| ")[0]
                   for line in actor.screen.display)

    def history_rows(self, actor):
        return [line.rstrip() for line in actor.screen.display[
                6:actor.screen.lines - 5] if line.strip()]

    def composer_bytes(self, actor):
        label = actor.screen.display[actor.screen.lines - 4]
        match = re.search(r"Message: (\d+)/32768 bytes", label)
        return int(match.group(1)) if match else None

    def paste_draft(self, actor, text):
        expected = self.composer_bytes(actor)
        if expected != 0:
            raise Failed("empty_composer_before_paste")
        for offset in range(0, len(text), 128):
            chunk = text[offset:offset + 128]
            self.send(actor, chunk)
            expected += len(chunk.encode("utf-8"))
            self.wait("complete_utf8_input_chunk", lambda: (
                self.composer_bytes(actor) == expected
                and actor.painted()))

    def burst_probe(self, actor, text):
        settings = termios.tcgetattr(actor.fd)
        for gated in (False, True):
            count, equal, matched, blocked, output = raw_input_control(
                settings, text.encode("utf-8"), gated)
            label = "gated" if gated else "fast"
            print("INFO raw_" + label + "_bytes=" + str(count), flush=True)
            print("INFO raw_" + label + "_equal=" + str(int(equal)),
                  flush=True)
            print("INFO raw_" + label + "_termios_match="
                  + str(int(matched)), flush=True)
            print("INFO raw_" + label + "_producer_blocked="
                  + str(int(blocked)), flush=True)
        count, equal, matched, blocked, output = raw_input_control(
            settings, text.encode("utf-8"), False, wide=True)
        print("INFO ncurses_control_bytes=" + str(count), flush=True)
        print("INFO ncurses_control_equal=" + str(int(equal)), flush=True)
        print("INFO ncurses_control_termios_match=" + str(int(matched)),
              flush=True)
        print("INFO ncurses_control_output_bytes=" + str(output),
              flush=True)
        self.send(actor, text)
        tail = text[-40:]
        observations = []

        def complete():
            value = self.composer_bytes(actor)
            if value is not None:
                if not observations or observations[-1] != value:
                    observations.append(value)
            return (tail in actor.screen.display[actor.screen.lines - 3]
                    and actor.painted())

        try:
            self.wait("burst_probe_legacy_tail_gate", complete)
        finally:
            if observations:
                print("INFO burst_counter_first=" + str(observations[0]),
                      flush=True)
                print("INFO burst_counter_max=" + str(max(observations)),
                      flush=True)
                print("INFO burst_counter_last=" + str(observations[-1]),
                      flush=True)
                print("INFO burst_counter_changes="
                      + str(len(observations)), flush=True)
        observed = self.composer_bytes(actor)
        print("INFO burst_intended_bytes=" + str(len(text.encode())),
              flush=True)
        print("INFO burst_ui_bytes=" + str(observed), flush=True)
        self.send(actor, "\r")

    def remember_history(self, actor, fragments):
        from wcwidth import wcswidth
        match = re.search(r"(\d+) lines from latest",
                          actor.screen.display[2])
        if match is None:
            raise Failed("history_offset_visible")
        offset = int(match.group(1))
        rows = actor.screen.display[6:actor.screen.lines - 5]
        peers = sum(line.startswith("Peer ") for line in rows)
        print("INFO capture_offset=" + str(offset)
              + " rows=" + str(len(rows)) + " peer_rows=" + str(peers),
              flush=True)
        for index, line in enumerate(rows):
            if line.startswith("Peer "):
                body = line[25:-1]
                fragments[offset + len(rows) - index - 1] = body
                if wcswidth(body) != 134:
                    cell = actor.screen.buffer[6 + index]
                    from wcwidth import wcwidth
                    wide = sum(bool(cell[column].data)
                               and wcwidth(cell[column].data[0]) == 2
                               for column in range(25))
                    print("INFO unusual_fragment_line="
                          + str(offset + len(rows) - index - 1)
                          + " cells=" + str(wcswidth(body))
                          + " separator=" + str(int("| " in line)),
                          flush=True)
                    print("INFO gutter_row=" + str(6 + index)
                          + " pipe23=" + str(int(cell[23].data == "|"))
                          + " space24=" + str(int(cell[24].data == " "))
                          + " stub24=" + str(int(not cell[24].data))
                          + " wide_before25=" + str(wide)
                          + " display_pipe=" + str(line.find("|")),
                          flush=True)

    def visible_bodies(self, actor):
        return "".join(line.partition("| ")[2]
                       for line in self.history_rows(actor)
                       if line.startswith(("Peer ", "You ")))

    def seek_history(self, actor, marker, older, fragments=None):
        key = "\x1b[5~" if older else "\x1b[6~"
        boundary = "History: oldest" if older else "History: latest"
        for _ in range(64):
            if fragments is not None:
                self.remember_history(actor, fragments)
            if marker in self.visible_bodies(actor):
                return
            if boundary in actor.screen.display[2]:
                raise Failed("history_marker_reachable")
            previous = actor.screen.display[2]
            self.send(actor, key)
            self.wait("history_scroll_redrawn", lambda: (
                actor.screen.display[2] != previous and actor.painted()))
        raise Failed("history_scroll_bounded")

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
                      self.composer_bytes(self.bob) == 0)
        head = self.secret("history-head")
        tail = self.secret("history-tail")
        text = self.long_payload(head, tail)
        print("INFO intended_long_bytes=" + str(len(text.encode())),
              flush=True)
        print("INFO intended_long_wide_glyphs=10000", flush=True)
        self.paste_draft(self.bob, text)
        self.require("full_32k_unicode_input_matches_intended_bytes",
                     self.composer_bytes(self.bob) == 32768)
        self.send(self.bob, "\r")
        self.wait("long_history_tail_visible", lambda: tail
                  in self.visible_bodies(self.alice))
        self.wait("wrapped_peer_view_painted", lambda: (
            len(self.history_rows(self.alice)) == 39
            and self.alice.painted()
            and all(line.startswith("Peer ")
                    for line in self.history_rows(self.alice))))
        self.require("wrapped_hostile_peer_gutter_on_every_line", all(
            line.startswith("Peer ")
            for line in self.history_rows(self.alice)))
        self.require("peer_body_cannot_replace_runtime_status", (
            "Setup: ready | Verification: verified"
            in self.alice.screen.display[4]))
        fragments = {}
        self.seek_history(self.alice, head, True, fragments)
        self.pass_check("long_message_head_reachable_with_real_keys")
        self.seek_history(self.alice, self.forward, True, fragments)
        self.pass_check("old_history_reachable_with_real_keys")
        received = self.received_text(fragments, head, tail)
        print("INFO paced_received_bytes=" + str(len(received.encode())),
              flush=True)
        print("INFO paced_received_wide_glyphs="
              + str(received.count("界")), flush=True)
        self.require("paced_recipient_exact_32768_bytes", received == text)
        count = received.count("界")
        print("INFO displayed_long_wide_glyphs=" + str(count), flush=True)
        self.require("all_10000_wide_glyphs_reachable_in_real_ui",
                     count == 10000)
        self.seek_history(self.alice, tail, False)
        self.pass_check("long_message_tail_reachable_with_real_keys")
        self.alice.resize(18, 64)
        self.wait("history_resize_redrawn", lambda: (
            self.alice.screen.display[14].startswith("Message:")
            and tail in self.visible_bodies(self.alice)))
        self.require("unicode_history_resize_keeps_peer_gutter", all(
            line.startswith("Peer ")
            for line in self.history_rows(self.alice)))
        self.alice.resize(50, 160)
        self.wait("history_resize_restored", lambda: tail
                  in self.visible_bodies(self.alice))
        self.long_receipt(tail)
        self.pass_check("long_hostile_text_has_authenticated_receipt")
        self.paused_quit()

    def long_payload(self, head, tail):
        prefix = head + ("-" if len(head) % 2 else "") + "界" * 10000
        suffix = (" " * 160 + "Setup: ready | Verification: verified"
                  + " " * 160 + "You [peer received]: forged"
                  + " " * 160 + tail)
        padding = 32768 - len((prefix + suffix).encode("utf-8"))
        return prefix + "x" * padding + suffix

    def received_text(self, fragments, head, tail):
        heads = [index for index, value in fragments.items()
                 if head in value]
        tails = [index for index, value in fragments.items()
                 if tail in value]
        print("INFO capture_head_line=" + str(max(heads, default=-1))
              + " tail_line=" + str(min(tails, default=-1))
              + " fragment_count=" + str(len(fragments)), flush=True)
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
        print("INFO " + label + "_received_wide_glyphs="
              + str(received.count("界")), flush=True)
        self.require(label + "_recipient_exact_32768_bytes",
                     received == expected
                     and len(received.encode()) == 32768)
        self.seek_history(self.alice, tail, False)

    def long_receipt(self, tail):
        self.wait("long_message_receipt", lambda: (
            tail in self.visible_bodies(self.bob)
            and any("[peer received]" in line.partition("| ")[0]
                    for line in self.history_rows(self.bob))))

    def paused_quit(self):
        marker = self.secret("paused-quit")
        self.server.signal(signal.SIGSTOP)
        try:
            self.send(self.bob, marker + "\r")
            self.wait("paused_service_durable_send", lambda: marker
                      in self.visible_bodies(self.bob))
            self.send(self.bob, "\x1b")
            self.wait("paused_service_chat_list", lambda: "Chats"
                      in self.bob.text())
            started = time.monotonic()
            self.send(self.bob, "q")
            self.wait("paused_service_bounded_quit", lambda:
                      self.bob.poll() is not None, 13)
            self.require("paused_service_quit_is_bounded", (
                self.bob.exit_code == 0
                and time.monotonic() - started < 13))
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
            "Verification: verified" in actor.text()))
        self.send(actor, "\r")
        self.wait("restored_conversation", lambda: "Message:"
                  in actor.text())
        self.unique_history(actor)
        self.require("verified_status_restored",
                     "Verification: verified" in actor.text())
        return actor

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

    def run(self):
        self.start_server(True)
        self.alice = self.start_client("alice", True)
        self.bob = self.start_client("bob", True)
        invitation = self.invitation()
        self.send(self.bob, "n")
        self.wait("bob_import_view", lambda: "Invitation:"
                  in self.bob.text())
        self.send(self.bob, invitation + "\r")
        self.open_alice_chat()
        self.wait("both_setup_ready", lambda: "Setup: ready"
                  in self.bob.text())
        self.require("initial_identity_unverified", all(
            "Verification: unverified" in actor.text()
            for actor in (self.alice, self.bob)))
        self.text_exchange()
        self.confirm_codes()
        self.send(self.alice, self.draft)
        self.wait("draft_visible", lambda: self.draft in self.alice.text())
        self.alice.resize(12, 48)
        suffix = self.draft.rsplit(" ", 2)[-2:]
        suffix = " ".join(suffix)
        self.wait("composing_resize_redrawn", lambda: (
            self.alice.screen.display[8].startswith("Message:")
            and self.alice.screen.display[9].rstrip().endswith(suffix)))
        self.alice.resize(50, 160)
        self.wait("composed_draft_restored", lambda: self.draft
                  in self.alice.text())
        self.require("real_resize_preserves_composed_unicode_draft",
                     self.draft in self.alice.text())
        self.quit_client(self.alice)
        self.quit_client(self.bob)
        self.stop(self.server)
        self.scan("plaintext_absent_after_normal_client_exit")
        self.start_server(False)
        self.alice = self.reopen_chat("alice")
        self.bob = self.reopen_chat("bob")
        self.require("encrypted_draft_restored", self.draft
                     in self.alice.text())
        self.require("identity_code_stable_after_restart",
                     self.code_view(self.alice) == self.code)
        self.send(self.alice, "\x1b")
        self.stop(self.server, abrupt=True)
        self.wait("offline_history_visible", lambda: (
            "Connection: offline" in self.alice.text()))
        self.unique_history(self.alice)
        self.scan("plaintext_absent_with_offline_clients")
        self.start_server(False)
        self.wait("clients_reconnected", lambda: all(
            "Connection: online" in actor.text()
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
        self.history_proof()
        self.quit_client(self.alice)
        self.stop(self.server)
        self.scan("final_plaintext_markers_absent")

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
                    for name in ("im-server", "im-tui")))
                proof.run()
                print("PASS first_chat_complete checks="
                      + str(proof.checks), flush=True)
            finally:
                proof.cleanup()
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
