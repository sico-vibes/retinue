# Security policy

> **What this is:** how to report a security problem in Retinue privately, what is in scope and what happens to a report.
> **Status:** current for 0.3.1 and `main` on 24 December 2026. Private reporting uses GitHub's private vulnerability reporting, which the repository owner must switch on (see below).
> **Last updated:** 2026-12-24

## Report a vulnerability privately

Do not report a security problem in a public issue, a pull request or a discussion.

1. Open the repository's **Security** tab and choose **Report a vulnerability**. This uses GitHub's private vulnerability reporting.
2. Describe the problem and the steps to reproduce it. Include the Retinue version (**Settings › About**), your operating system, and whether the problem needs remote access, a paired device or a particular coding agent.
3. Say what an attacker could do and what data would be exposed. A proof of concept helps, but keep it to what is needed to show the problem.

If the **Report a vulnerability** option is not visible, private reporting is not switched on for this repository yet. In that case, open a public issue that says only that you have a security report and asks for a private channel. Do not include any detail in that issue.

## What is in scope

- The Retinue desktop app, its companion window and its tray.
- The `retinued` daemon, its local API and its storage.
- The Remote gateway, Tailscale and Direct (Native) methods, pairing, device access levels and Retinue Web.
- The updater, the installers and the release workflow.
- Retinue's own handling of approvals, secrets, memory, skills and schedules.

The threat model for remote access is in [docs/remote/THREAT_MODEL.md](docs/remote/THREAT_MODEL.md). A report that shows a remote device doing more than that model allows is in scope.

## What is out of scope

- The coding agents themselves (Claude Code, Codex, OpenCode, Antigravity, Grok Build). Report those to their publishers.
- Vulnerabilities in third-party libraries that Retinue merely uses. Report those upstream, and tell us if Retinue's use of them makes the problem worse.
- Problems that need an attacker who already has control of your user account on the computer.

## After a report

Reports are read and triaged by the repository owner. Confirmed problems are fixed on `main`, and the release that contains the fix notes the change in [CHANGELOG.md](CHANGELOG.md). A problem that affects users may also be described in a GitHub security advisory.

This policy does not promise a response time, and it does not offer a reward.

## Supported versions

Fixes are made on `main` and go out in the next release. Earlier versions are not patched; update to the current release. The current release is listed in [CHANGELOG.md](CHANGELOG.md).
