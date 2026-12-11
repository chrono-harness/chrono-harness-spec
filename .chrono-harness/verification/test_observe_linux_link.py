import hashlib
import io
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import observe_linux_link as observer


def quote(value):
    return '"' + "".join(r"\x" + f"{byte:02x}" for byte in value.encode()) + '"'


def execve(path, argv, status="0"):
    args = ", ".join(map(quote, argv))
    return f"execve({quote(path)}, [{args}], 0x0 /* 5 vars */) = {status}\n"


class ObserveLinuxLinkTests(unittest.TestCase):
    def setUp(self):
        tmp = self.enterContext(tempfile.TemporaryDirectory())
        self.root = Path(tmp).resolve()
        self.stage = self.root / "stage"
        self.stage.mkdir()
        self.output = self.root / "result"
        self.tools = self.root / "tools"
        self.tools.mkdir()
        self.verus = self.file("verus", b"selected Verus")
        self.registered = self.root / "registered-verus"
        self.registered.symlink_to(self.verus)
        self.version = (
            "Verus\n  Version: 0.2026.04.24.f8e1704\n  Profile: release\n"
            "  Platform: linux_x86_64\n  Toolchain: 1.95.0-x86_64-unknown-linux-gnu"
        )
        self.config = self.root / "config.json"
        self.pin = hashlib.sha256(b"selected Verus").hexdigest()
        self.config.write_text(json.dumps({
            "tools": [{"id": "verus", "program": str(self.registered),
                       "expected_version": self.version, "version_argv": ["--version"]}],
            "environment": {"inputs": [{"id": "proof-verus-launcher", "location": str(self.registered),
                                       "sha256": self.pin}]},
        }))
        self.enterContext(patch.object(observer, "CONFIG", self.config))
        self.enterContext(patch.object(observer.shutil, "which", return_value=str(self.verus)))
        self.args = ["--no-cheating", "--no-external-by-default", "--compile", "--edition=2021",
                     "-o", str(self.stage / "template-setup"), "template_setup.rs"]
        self.stdout, self.stderr = io.BytesIO(), io.BytesIO()

    def file(self, name, contents):
        path = self.tools / name
        path.write_bytes(contents)
        return path

    def observe(self, commands):
        with (
            patch.object(observer.subprocess, "run", side_effect=commands) as command,
            patch.object(observer.sys, "stdout", SimpleNamespace(buffer=self.stdout)),
            patch.object(observer.sys, "stderr", SimpleNamespace(buffer=self.stderr)),
        ):
            observer.observe(self.output, self.stage, self.args, "a" * 40)
        return command

    def test_observes_executed_linker_and_preserves_raw_outputs(self):
        gcc = self.file("gcc", b"gcc bytes")
        gcc_alias = self.tools / "cc"
        gcc_alias.symlink_to(gcc.name)
        bin_alias = self.root / "bin"
        bin_alias.symlink_to(self.tools, target_is_directory=True)
        driver = str(bin_alias / "cc")
        helper = self.file("collect2", b"collect2")
        wrapper_dir = self.tools / "gcc-ld"
        wrapper_dir.mkdir()
        wrapper = wrapper_dir / "ld.lld"
        wrapper.write_bytes(b"wrapper")
        linker = self.file("rust-lld", b"actual lld")
        rust_driver = self.file("librustc_driver-ab.so", b"driver")
        library = self.file("liba.so", b"system library")
        alias = self.tools / "lib alias.so"
        alias.symlink_to(library.name)
        depfile = self.output / "link.d"
        marker = f"--dependency-file={depfile}"
        proof_stderr = b"\x1b[33mproof warning\x1b[0m\n"
        self.assertNotEqual(driver, str(gcc))
        expected = [
            ([str(self.verus), "--version"], None, self.version.encode() + b"\n\n", b""),
            (["strace", "--version"], None, b"strace -- version 6.8\n", b""),
            (["strace", "-ff", "-qq", "-xx", "-s", "65535", "-e", "trace=execve,openat",
              "-o", str(self.output / "trace"), "--", str(self.verus), *self.args,
              "-C", f"link-arg=-Wl,{marker}"], None, b"6 verified\n", proof_stderr),
            ([driver, "--version"], None, b"gcc 13\n", b""),
            ([driver, "-dumpmachine"], None, b"x86_64-linux-gnu\n", b""),
            ([linker.name, "-flavor", "gnu", "--version"], str(linker), b"LLD 22\n", b""),
        ]
        calls = []

        def command(argv, *, executable, stdout, stderr, check):
            wanted_argv, wanted_executable, out, err = expected[len(calls)]
            calls.append(argv)
            self.assertEqual((argv, executable, check), (wanted_argv, wanted_executable, False))
            stdout.write(out)
            stderr.write(err)
            if argv[0] == "strace" and "-ff" in argv:
                trace = (
                    execve("/missing/cc", ["cc", f"-Wl,{marker}"], "-1 ENOENT (No such file)")
                    + execve(driver, ["cc", f"-Wl,{marker}"])
                    + execve(str(helper), [str(helper), marker])
                    + execve(str(wrapper), [str(wrapper), marker])
                    + execve(str(linker), [linker.name, "-flavor", "gnu", marker,
                                           "-dynamic-linker", str(alias)])
                    + f'openat(AT_FDCWD, {quote(str(rust_driver))}, O_RDONLY|O_CLOEXEC) = 3\n'
                )
                (self.output / "trace.42").write_text(trace)
                escaped = str(alias).replace(" ", r"\ ")
                depfile.write_text(f"template-setup: {escaped} \\\n {self.stage}/symbols.o\n\n{escaped}:\n")
            return subprocess.CompletedProcess(argv, 0)

        self.assertEqual(self.observe(command).call_count, len(expected))
        result = json.loads((self.output / "observation.json").read_bytes())
        self.assertEqual(result["python"]["version"], observer.platform.python_version())
        self.assertEqual(result["python"]["executable"]["resolved"], str(Path(observer.sys.executable).resolve()))
        self.assertEqual(result["commit"], "a" * 40)
        self.assertEqual(result["target"], "x86_64-unknown-linux-gnu")
        self.assertEqual(result["compiler_driver"]["links"], [
            {"path": str(bin_alias), "target": str(self.tools)},
            {"path": str(gcc_alias), "target": "gcc"},
        ])
        self.assertEqual(result["compiler_driver"]["resolved"], str(gcc))
        self.assertEqual(result["linker"]["resolved"], str(linker))
        self.assertEqual(result["linker"]["sha256"], hashlib.sha256(b"actual lld").hexdigest())
        self.assertEqual(result["linker"]["length"], len(b"actual lld"))
        self.assertEqual([tool["path"] for tool in result["linker_launchers"]],
                         [str(helper), str(wrapper)])
        self.assertEqual(result["rust_compiler_driver"]["path"], str(rust_driver))
        self.assertEqual(result["linker_inputs"][0]["path"], str(alias))
        self.assertEqual(result["linker_inputs"][0]["links"], [
            {"path": str(alias), "target": "liba.so"},
        ])
        self.assertEqual(result["linker_inputs"][1]["state"],
                         "temporary input removed after compilation")
        self.assertEqual(result["interpreters"], [result["linker_inputs"][0]])
        self.assertEqual((self.output / "proof.stderr").read_bytes(), proof_stderr)
        self.assertEqual(self.stderr.getvalue(), proof_stderr)
        self.assertEqual(self.stdout.getvalue(), b"6 verified\n")

    def test_commit_comes_from_the_checkout_and_must_match_a_release_request(self):
        sha = "b" * 40
        with patch.object(observer.subprocess, "check_output", return_value=sha + "\n") as git:
            self.assertEqual(observer.checkout_commit(None), sha)
            self.assertEqual(observer.checkout_commit(sha), sha)
            with self.assertRaisesRegex(ValueError, "expected"):
                observer.checkout_commit("a" * 40)
        git.assert_called_with(["git", "rev-parse", "--verify", "HEAD"], text=True)

    def test_records_when_the_release_has_no_compiler_alias(self):
        self.output.mkdir()
        documents = {"linux": {"environment": {"inputs": []}}}
        with patch.object(observer.subprocess, "run") as process:
            observer.check_compiler_origin(self.output, "selector", documents, "linux")
        process.assert_not_called()
        self.assertEqual(json.loads((self.output / "compiler-origin.json").read_bytes()),
                         {"registered": False})

    def test_checks_compiler_digest_drift_on_a_copy_of_the_declaration(self):
        self.output.mkdir()
        digest = "a" * 64
        compiler = {"id": "proof-link-cc", "location": "/usr/bin/cc", "length": 50, "sha256": digest,
                    "system_alias": {"platform": "linux-x86_64"}}
        documents = {"linux": {"environment": {"inputs": [compiler]}}}
        def command(argv, *, input, stdout, stderr, check):
            self.assertEqual(argv, ["chrono-judge-registration", "capture-plan-v1"])
            query = json.loads(input)
            self.assertEqual(query["required"], ["proof-link-cc"])
            row = query["documents"]["linux"]["environment"]["inputs"][0]
            if row["sha256"] != digest:
                stderr.write(b"/usr/bin/cc: system alias endpoint digest or length changed")
                return subprocess.CompletedProcess(argv, 2)
            reply = {"system_aliases": {"proof-link-cc": {
                "alias": compiler["system_alias"], "sha256": digest, "length": 50}}}
            stdout.write(json.dumps(reply).encode())
            return subprocess.CompletedProcess(argv, 0)
        with patch.object(observer.subprocess, "run", side_effect=command) as process:
            observer.check_compiler_origin(self.output, "selector", documents, "linux")
        self.assertEqual(process.call_count, 2)
        self.assertEqual(compiler["sha256"], digest)
        self.assertEqual(json.loads((self.output / "compiler-changed-digest.json").read_bytes()),
                         {"returncode": 2})

    def test_rejects_a_different_mise_selection_before_running_verus(self):
        self.registered.unlink()
        self.registered.symlink_to(self.file("other-verus", b"some other Verus"))
        with self.assertRaisesRegex(ValueError, "different from the Linux registration"):
            self.observe(lambda *_args, **_kwargs: self.fail("unexpected process"))
        self.assertFalse((self.output / "observation.json").exists())

    def test_retains_failed_proof_status_and_stderr(self):
        def command(argv, *, executable, stdout, stderr, check):
            if argv[0] == str(self.verus):
                stdout.write(self.version.encode() + b"\n")
            if "-ff" in argv:
                stderr.write(b"\x1b[31mlink failed\x1b[0m\n")
                return subprocess.CompletedProcess(argv, 7)
            return subprocess.CompletedProcess(argv, 0)

        with self.assertRaises(SystemExit) as failure:
            self.observe(command)
        self.assertEqual(failure.exception.code, 7)
        self.assertEqual((self.output / "proof.stderr").read_bytes(), self.stderr.getvalue())
        self.assertEqual(json.loads((self.output / "proof.json").read_bytes())["returncode"], 7)
        self.assertFalse((self.output / "observation.json").exists())

    def test_disappearing_non_temporary_dependency_fails_observation(self):
        depfile = self.root / "link.d"
        depfile.write_text(f"template-setup: {self.root}/missing.so\n")
        with self.assertRaises(FileNotFoundError):
            observer.linker_inputs(depfile, self.stage)


if __name__ == "__main__":
    unittest.main()
