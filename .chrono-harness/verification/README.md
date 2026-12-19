# Verify the inherited setup scripts

[简体中文](README.zh-CN.md) · [Tool guide](../USAGE.md)

The template verifier in `template_setup.rs` generates the shell and mise recipes used by this repository. Run `sh .chrono-harness/verification/check.sh` to verify and compare them. The optional `--write` projects the same verified outputs back to their registered paths. The green template's dedicated Ubuntu installation observations are maintained by its acceptance repository. [Template verification sources](https://github.com/chrono-harness/chrono-harness-template/tree/main/.chrono-harness/verification)
