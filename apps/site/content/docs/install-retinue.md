---
title: Install Retinue
description: Download Retinue for Windows or Linux, check the download, and let it find the coding agents already on your computer.
section: Getting started
order: 1
---

# Install Retinue

Retinue runs on Windows and on Linux. You install it like any other app, and it finds the coding agents you already use. You do not need to create an account with Retinue.

## Before you start

- Install at least one coding agent and sign in to it once. Retinue works with Claude Code, Codex and OpenCode. Grok Build and Antigravity are optional and stay off until you switch them on.

## Windows

1. Open the [Retinue releases page](https://github.com/sico-vibes/retinue/releases) and download `Retinue_<version>_x64-setup.exe` for the latest version.
2. If the release page lists a `SHA256SUMS.txt` file, download it too and check that the installer's SHA-256 hash matches the line for it. This shows the file is the one the release published.
3. Run the installer and follow the steps.
4. If Windows warns you, see the note below. The Windows installer is not code-signed yet.
5. Open Retinue. It looks for your coding agents and lists the ones it finds. If nothing appears, choose **Scan again**.

## Linux

Choose the package that suits your system from the same releases page:

- **Debian or Ubuntu 22.04 and newer:** download `Retinue_<version>_amd64.deb`, then run `sudo apt install ./Retinue_<version>_amd64.deb` in a terminal.
- **Fedora:** download the `.rpm` file, then run `sudo dnf install ./Retinue-*.rpm`.
- **Any other distribution with glibc 2.35 or newer:** download `Retinue_<version>_amd64.AppImage`, make it executable with `chmod +x`, and run it.

Open Retinue, then choose **Scan again** if your coding agents do not appear.

## If Windows stops the installer

The Windows installer is not code-signed yet, so Windows may stop it. This is expected for this stage of the beta.

- **Microsoft Defender** may flag the file. If you trust the download, open Windows Security, go to Protection history, select the entry and choose **Allow on device**.
- **SmartScreen** may say Windows protected your PC. Choose **More info**, then **Run anyway**.
- If **Smart App Control** is on, Windows may block an unsigned installer with no option to run it. Retinue can be installed there once the releases are signed.

## Updates

Retinue checks for updates while it is open and shows the update when one is ready. You do not need to download the installer again. You can check at any time under **Settings › Updates**.

## Good to know

- Retinue keeps its data on your computer. Back it up from **Settings › Backup**.
- If a coding agent is not listed, it is probably not installed or not on your computer's path. Install it, sign in, then choose **Scan again**.
