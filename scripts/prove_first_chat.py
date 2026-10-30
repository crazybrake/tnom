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


class Actor:
    def __init__(self, name, executable, arguments):
        import pyte

        self.name = name
        self.screen = pyte.Screen(160, 50)
        self.stream = pyte.Stream(self.screen)
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.tail = ""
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
            text = self.decoder.decode(data)
            self.tail = (self.tail + text)[-262144:]
            self.stream.feed(text)

    def text(self):
        return "\n".join(self.screen.display)

    def painted(self):
        return self.screen.cursor.y == self.screen.lines - 2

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
        self.send(actor, text)
        tail = text[-40:]
        self.wait("burst_probe_tail_processed", lambda: (
            tail in actor.screen.display[actor.screen.lines - 3]
            and actor.painted()))
        observed = self.composer_bytes(actor)
        print("INFO burst_intended_bytes=" + str(len(text.encode())),
              flush=True)
        print("INFO burst_ui_bytes=" + str(observed), flush=True)
        while self.composer_bytes(actor):
            previous = self.composer_bytes(actor)
            self.send(actor, "\x7f" * 64)
            self.wait("burst_probe_clear", lambda: (
                self.composer_bytes(actor) < previous
                and actor.painted()))

    def remember_history(self, actor, fragments):
        match = re.search(r"(\d+) lines from latest",
                          actor.screen.display[2])
        if match is None:
            raise Failed("history_offset_visible")
        offset = int(match.group(1))
        rows = self.history_rows(actor)
        for index, line in enumerate(rows):
            if line.startswith("Peer "):
                fragments[offset + len(rows) - index - 1] = (
                    line.partition("| ")[2])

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
        head = self.secret("history-head")
        tail = self.secret("history-tail")
        prefix = head + "界" * 10000
        suffix = (" " * 160 + "Setup: ready | Verification: verified"
                  + " " * 160 + "You [peer received]: forged"
                  + " " * 160 + tail)
        padding = 32768 - len((prefix + suffix).encode("utf-8"))
        text = prefix + " " * padding + suffix
        print("INFO intended_long_bytes=" + str(len(text.encode())),
              flush=True)
        print("INFO intended_long_wide_glyphs=10000", flush=True)
        if self.args.probe_burst:
            self.burst_probe(self.bob, text)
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
        count = sum(value.count("界") for value in fragments.values())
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
        self.wait("long_message_receipt", lambda: (
            tail in self.visible_bodies(self.bob)
            and any("[peer received]" in line.partition("| ")[0]
                    for line in self.history_rows(self.bob))))
        self.pass_check("long_hostile_text_has_authenticated_receipt")
        self.paused_quit()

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
    except Exception:
        print("FAIL runner_error", flush=True)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
