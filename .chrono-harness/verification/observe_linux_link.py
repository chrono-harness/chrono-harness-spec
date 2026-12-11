"""Observe the native link in the official template's Ubuntu setup job."""

import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import subprocess
import sys
from collections import deque
from copy import deepcopy
from pathlib import Path

HEX_STRING = rb'"((?:\\x[0-9a-f]{2})*)"'
EXEC = re.compile(rb"^execve\(" + HEX_STRING + rb", \[([^]]*)\], .+\)\s+= 0$")
OPEN = re.compile(rb"^openat\(AT_FDCWD, " + HEX_STRING + rb", .+\)\s+= \d+$")
CONFIG = Path(".chrono-harness/config-linux-x86_64.json")


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def run(output, name, argv, *, executable=None, show=False):
    with (output / f"{name}.stdout").open("wb") as stdout, (
        output / f"{name}.stderr"
    ).open("wb") as stderr:
        result = subprocess.run(
            argv, executable=executable, stdout=stdout, stderr=stderr, check=False
        )
    write_json(output / f"{name}.json", {
        "argv": argv, "executable": executable, "returncode": result.returncode
    })
    if show or result.returncode:
        sys.stdout.buffer.write((output / f"{name}.stdout").read_bytes())
        sys.stderr.buffer.write((output / f"{name}.stderr").read_bytes())
    if result.returncode:
        raise SystemExit(result.returncode if result.returncode > 0 else 128 - result.returncode)
    return (output / f"{name}.stdout").read_bytes()


def file_identity(name):
    requested = Path(name).absolute()
    terminal = Path(requested.anchor)
    pending = deque(requested.parts[1:])
    links = []
    while pending:
        component = pending.popleft()
        if component == "..":
            terminal = terminal.parent
            continue
        entry = terminal / component
        if entry.is_symlink():
            raw_target = os.readlink(entry)
            target = Path(raw_target)
            links.append({"path": str(entry), "target": raw_target})
            if len(links) > 40:
                raise ValueError(f"too many symlinks for {name!r}")
            if target.is_absolute():
                terminal = Path(target.anchor)
            pending.extendleft(reversed(target.parts[1:] if target.is_absolute() else target.parts))
        else:
            terminal = entry
    size = terminal.stat().st_size
    if not terminal.is_file():
        raise ValueError(f"expected a regular file at {terminal}")
    with terminal.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    return {
        "path": str(name), "links": links, "resolved": str(terminal),
        "length": size, "sha256": digest,
    }


def trace_text(value):
    # strace -xx prints every byte of a quoted string as a hex escape.
    return os.fsdecode(bytes.fromhex(value.replace(b"\\x", b"").decode("ascii")))


def one(items, role):
    unique = list(dict.fromkeys(items))
    if len(unique) != 1:
        raise ValueError(f"expected one {role} from the proof trace, observed {unique!r}")
    return unique[0]


def link_commands(traces, marker):
    drivers, linkers, launchers, rust_drivers = [], [], [], []
    for trace in traces:
        for line in trace.read_bytes().splitlines():
            if opened := OPEN.fullmatch(line):
                path = trace_text(opened[1])
                if re.fullmatch(r"librustc_driver-[^/]+\.so", Path(path).name):
                    rust_drivers.append(path)
            if executed := EXEC.fullmatch(line):
                path = trace_text(executed[1])
                argv = tuple(map(trace_text, re.findall(HEX_STRING, executed[2])))
                if f"-Wl,{marker}" in argv:
                    drivers.append((path, argv))
                elif marker in argv:
                    # Rust's gcc-ld wrapper execs rust-lld with the same marker.
                    if Path(path).name == "collect2" or Path(path).parent.name == "gcc-ld":
                        launchers.append(path)
                    else:
                        linkers.append((path, argv))
    return (
        one(drivers, "compiler driver"),
        one(linkers, "linker"),
        list(dict.fromkeys(launchers)),
        one(rust_drivers, "Rust compiler driver library"),
    )


def linker_inputs(depfile, stage):
    # Like the retained Ubuntu observation, read the target's first dependency
    # rule. GNU ld also writes phony rules for each input after that rule.
    rule = depfile.read_text(encoding="utf-8").replace("\\\n", " ").splitlines()[0]
    _, prerequisites = rule.split(":", 1)
    names = list(dict.fromkeys(shlex.split(prerequisites)))
    if not names:
        raise ValueError("the linker reported no prerequisites")
    result = []
    for name in names:
        try:
            result.append(file_identity(name))
        except FileNotFoundError:
            if not Path(name).absolute().is_relative_to(stage):
                raise
            result.append({"path": name, "state": "temporary input removed after compilation"})
    return result


def checkout_commit(expected):
    commit = subprocess.check_output(["git", "rev-parse", "--verify", "HEAD"], text=True).strip()
    if not re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", commit):
        raise ValueError(f"invalid template checkout commit: {commit!r}")
    if expected is not None and commit != expected:
        raise ValueError(f"template checkout is {commit}, expected {expected}")
    return commit


def observe(output, stage, proof_args, commit):
    output.mkdir(parents=True, exist_ok=False)
    config = json.loads(CONFIG.read_bytes())
    tool = next(row for row in config["tools"] if row["id"] == "verus")
    pin = next(row for row in config["environment"]["inputs"] if row.get("location") == tool["program"])
    selected = shutil.which("verus")
    if selected is None:
        raise ValueError("Verus is missing from the mise execution environment")
    launcher = Path(selected).absolute()
    verus = file_identity(launcher)
    if not launcher.samefile(tool["program"]) or verus["sha256"] != pin["sha256"]:
        raise ValueError("mise selected a Verus executable different from the Linux registration")
    version = run(output, "verus-version", [str(launcher), *tool["version_argv"]]).decode()
    if version.rstrip() != tool["expected_version"]:
        raise ValueError("selected Verus version differs from the Linux registration")
    toolchain = next(line.split(": ", 1)[1] for line in version.splitlines()
                     if line.startswith("  Toolchain: "))

    run(output, "strace-version", ["strace", "--version"])
    depfile = output.resolve() / "link.d"
    marker = f"--dependency-file={depfile}"
    run(output, "proof", [
        "strace", "-ff", "-qq", "-xx", "-s", "65535", "-e", "trace=execve,openat",
        "-o", str(output / "trace"), "--", str(launcher), *proof_args,
        "-C", f"link-arg=-Wl,{marker}",
    ], show=True)

    (driver, _), (linker, linker_argv), launchers, rust_driver = link_commands(
        sorted(output.glob("trace.*")), marker
    )
    files = linker_inputs(depfile, stage.resolve())
    driver_identity = file_identity(driver)
    linker_identity = file_identity(linker)
    rust_driver_identity = file_identity(rust_driver)
    helper_identities = [file_identity(path) for path in launchers]
    interpreters = []
    for index, arg in enumerate(linker_argv):
        flag, equals, value = arg.partition("=")
        if flag in ("-dynamic-linker", "--dynamic-linker"):
            interpreters.append(file_identity(value if equals else linker_argv[index + 1]))
    run(output, "driver-version", [driver, "--version"])
    run(output, "driver-target", [driver, "-dumpmachine"])
    flavor = linker_argv[1:3] if linker_argv[1:2] == ("-flavor",) else ()
    run(output, "linker-version", [linker_argv[0], *flavor, "--version"], executable=linker)
    write_json(output / "observation.json", {
        "commit": commit,
        "runner_image": os.environ.get("ImageVersion"),
        "python": {"version": platform.python_version(), "executable": file_identity(sys.executable)},
        "toolchain": toolchain,
        "target": toolchain.split("-", 1)[1],
        "verus": verus,
        "compiler_driver": driver_identity,
        "linker": linker_identity,
        "linker_launchers": helper_identities,
        "rust_compiler_driver": rust_driver_identity,
        "interpreters": interpreters,
        "linker_inputs": files,
    })


def check_compiler_origin(output, entry, documents, effective):
    # A query takes fixed documents as data. The checkout and installed files stay intact.
    if not any(row["id"] == "proof-link-cc" for row in documents[effective]["environment"]["inputs"]):
        write_json(output / "compiler-origin.json", {"registered": False})
        return
    documents = deepcopy(documents)
    rows = documents[effective]["environment"]["inputs"]
    compiler = next(row for row in rows if row["id"] == "proof-link-cc")
    request = {"config": entry, "documents": documents, "required": [compiler["id"]]}
    for name, expected in (("compiler-origin", 0), ("compiler-changed-digest", 2)):
        if expected:
            digest = compiler["sha256"]
            compiler["sha256"] = ("0" if digest[0] != "0" else "1") + digest[1:]
        write_json(output / (name + ".input.json"), compiler)
        with (output / (name + ".stdout")).open("wb") as stdout, (
            output / (name + ".stderr")
        ).open("wb") as stderr:
            result = subprocess.run(["chrono-judge-registration", "capture-plan-v1"],
                                    input=json.dumps(request).encode(), stdout=stdout, stderr=stderr, check=False)
        write_json(output / (name + ".json"), {"returncode": result.returncode})
        diagnostic = (output / (name + ".stderr")).read_text()
        if result.returncode != expected:
            raise ValueError(f"{name}: exit {result.returncode}, expected {expected}: {diagnostic}")
        if expected:
            if compiler["location"] not in diagnostic or "digest or length changed" not in diagnostic:
                raise ValueError(f"{name}: missing compiler digest diagnostic: {diagnostic}")
        else:
            returned = json.loads((output / (name + ".stdout")).read_bytes())
            if returned["system_aliases"][compiler["id"]] != {
                "alias": compiler["system_alias"], "sha256": compiler["sha256"], "length": compiler["length"]
            }:
                raise ValueError(f"{name}: registered compiler observation differs")


if __name__ == "__main__":
    results, stage, *proof_args = sys.argv[1:]
    commit = checkout_commit(os.environ.get("TEMPLATE_COMMIT"))
    observe(Path(results), Path(stage), proof_args, commit)
    entry = ".chrono-harness/config.json"
    requests = [{"mode": "config", "config": entry, "base": commit, "candidate": commit},
                {"op": "registry-snapshot", "endpoint": "candidate"}]
    replies = subprocess.run(["chrono-harness", "git-facts-v1"], check=True, stdout=subprocess.PIPE,
                             input="".join(json.dumps(request) + "\n" for request in requests).encode())
    _, endpoint = (json.loads(line)["Ok"] for line in replies.stdout.splitlines())
    check_compiler_origin(Path(results), entry, endpoint["values"], endpoint["effective_path"])
