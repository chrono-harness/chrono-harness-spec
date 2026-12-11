#!/bin/sh
set -eu

# The generated workflow runs on ubuntu-24.04. Local setup already provides mise.
if ! command -v mise >/dev/null 2>&1; then
    : "${RUNNER_TEMP:?install mise to use the checks locally}"
    manager_dir=$(mktemp -d "$RUNNER_TEMP/template-mise.XXXXXXXX")
    curl --fail --silent --show-error --location \
        https://github.com/jdx/mise/releases/download/v2026.11.12/mise-v2026.11.12-linux-x64 \
        --output "$manager_dir/mise"
    (cd "$manager_dir" && printf '%s  mise\n' \
        9c12c24f5eac6b6357e5265e2629166cc3005459037f5d747680a99e375ff2ab | sha256sum -c -)
    chmod 700 "$manager_dir/mise"
    export PATH="$manager_dir:$PATH"
    printf '%s\n' "$manager_dir" >> "${GITHUB_PATH:?missing Actions path file}"
fi

bin=.chrono-harness/bin
mkdir -p "$bin"
# Only the executables declared as host-local entry points need links.
case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) platform=linux-x86_64 ;;
    Darwin-arm64) platform=macos-aarch64 ;;
    *) echo 'Unsupported installation platform.' >&2; exit 1 ;;
esac
config=$(jq -er --arg platform "$platform" '.platforms[$platform]' .chrono-harness/config.json)
programs=$(jq -r '.tools[].program | select(startswith(".chrono-harness/bin/"))' "$config")
[ -n "$programs" ] || { echo 'Missing registered host tools.' >&2; exit 2; }

# The check profile invokes the diagnostics publisher by name.
profile=$(jq -er '.collection.check_config' .chrono-harness/ci/github.json)
if jq -e '.policy.execution_diagnostics == "chrono-log-stderr/v1"' "$profile" >/dev/null; then
    programs="$programs
$bin/chrono-diagnostics"
fi

# Both native unit checks and zero-unit detection capture registered executable inputs.
hosted=false
if [ "$#" -eq 0 ] && [ "${GITHUB_ACTIONS:-}" = true ]; then
    hosted=true
    set -- rust
    while IFS= read -r program; do
        name=${program#"$bin"/}
        case "$name" in */*|""|.|..) echo "Invalid registered tool path: $program" >&2; exit 1 ;; esac
        set -- "$@" "http:$name"
    done <<EOF
$programs
EOF
    mise trust
    mise install "$@"
fi

ci_selected=false
runner_selected=false
while IFS= read -r program; do
    case "${program#"$bin"/}" in */*|""|.|..) echo "Invalid tool path: $program" >&2; exit 1 ;; esac
    name=${program##*/}
    if [ "${1:-}" = --installed ]; then
        selected=$(mise ls --current --json "http:$name")
        if [ "$(printf '%s\n' "$selected" | jq -er 'length')" = 0 ]; then continue; fi
    fi
    installed=$(mise which "$name")
    if [ -e "$program" ] && [ ! -L "$program" ]; then
        echo "A file already occupies the registered tool path: $program" >&2
        exit 1
    fi
    ln -sfn "$installed" "$program"
    case "$name" in
        chrono-ci) ci_selected=true ;;
        chrono-harness) runner_selected=true ;;
    esac
done <<EOF
$programs
EOF
if [ -n "${GITHUB_PATH:-}" ]; then
    if "$hosted"; then
        printf '%s\n' "$PWD/$bin" >> "$GITHUB_PATH"
    else
        mise bin-paths >> "$GITHUB_PATH"
    fi
fi

# Local template setup has now bound the host answers and linked the selected generator and runner.
if [ "${GITHUB_ACTIONS:-}" != true ] && [ "${1:-}" = --installed ] && "$ci_selected" && "$runner_selected"; then
    "$bin/chrono-ci" generate --host-root . --config .chrono-harness/ci/github.json
fi
