# Remote access

> **What this is:** reach your employees from a phone or another computer with Tailscale or Direct, and know what a paired device may do.
> **Status:** current for 0.3.1 and `main` on 25 December 2026. The access levels and the never-remote list were checked against `apps/desktop/src/remote/tiers.json`, and the pairing code and ports against `crates/retinue-daemon/src/remote/`, on this date. The Direct steps are from the 22 October 2026 text.
> **Last updated:** 2026-12-25

## Before you start

Remote is off by default. You need:

- Retinue running on the host computer, with the employees you want to reach;
- for Tailscale, Tailscale installed and signed in on both the host and the device;
- for Direct, a username and password you choose, and the host reachable from the device (the same network, or a forwarded port you understand).

Only one method is active at a time. To switch, turn Remote off first.

Remote gives a device a web app, not a remote desktop. It shows the conversations and lets the device act within its permission level. It does not expose your settings or your files.

## Tailscale

1. Open **Settings › Remote access** and turn on **Allow remote devices**.
2. Choose **Tailscale** as the method.
3. Retinue publishes a private HTTPS address through Tailscale. It never makes the address public and never changes another app's Tailscale settings.
4. Choose **Pair a device**. Retinue shows an eight-character code in two groups (for example `K7QM-4XPD`), a link and a QR code. The offer lasts five minutes and allows five wrong attempts.
5. On the phone, open the link, enter the code, and give the device a name.
6. On the desktop, approve the request and choose a level: viewer, chat or operator.
7. The phone confirms and stores a secure sign-in. The desktop lists the device under Devices.

If Tailscale is not ready, Retinue changes nothing and names the fix: not installed, not running, signed out, HTTPS disabled, port in use, or public access turned on. Starting a new pairing code cancels the previous one.

## Direct

The Direct method (the code calls it Native) serves a secure HTTPS address from this computer. It is the only Retinue connection that is reachable beyond this computer, and only while it is on.

1. Turn Remote off, choose **Direct**, then turn it on.
2. Set the port (default 48621) and, if you need one, the external address. Retinue generates a certificate for this computer.
3. Set a username and password. Retinue stores the password in a form that cannot be read back, never the password itself.
4. Open the address the page shows. The device signs in with the username and password; a new device then waits for your approval, exactly like a Tailscale pairing.
5. Choose a level and approve.

Direct refuses an unsecured connection. A device sees a one-time certificate warning and can compare the fingerprint shown in Settings › Remote access. Router port mapping (UPnP) happens only with your consent and removes only its own mapping. A firewall rule is added only through an elevated prompt you accept.

Retinue limits repeated sign-in attempts, locks out a source after too many failures and pauses temporarily during a burst. The activity list records a short, content-free line for each.

## What a device may do

| Level | May |
| --- | --- |
| Viewer | Read state, conversations, usage, coding agents and models, and the memory and automation lists. |
| Chat | Everything viewer can, plus start a conversation, send prompts, steer, cancel, queue, rename and archive conversations, and continue one that a restart cut off. |
| Operator | Everything chat can, plus answer permission requests and decide the CEO's cards, and only while **Approve requests from remote devices** is on. The phone shows each of the CEO's cards in full and you approve or reject it as it stands; to change something first, use the computer. A new project without a folder, or a group without a project, can only be rejected on the phone. An edit that waits for you shows its first lines, and the rest behind a tap. Two things wait for the computer: deleting for good, and a request to use a connected service. |

**Never remote**, at every level: changing settings, creating, editing, archiving or deleting employees (including permanent deletion) and projects, the Tasks board (every task action, and the task list itself, which is not built for phones yet), changing coding-agent profiles, refreshing coding agents, reverting files, writing automations or memory, shutting Retinue down, attachments, and the app's own native commands.

The same access rules apply to both methods, and every action has an explicit rule.

## Safety and privacy

- Remote is off by default, and Retinue's own connection stays on this computer.
- A paired device signs in with a secure cookie; Retinue stores only a secure fingerprint of that sign-in, not the sign-in itself.
- Every request checks the sign-in, whether the device was revoked, and where the request came from. Tailscale's own login is checked when it is available.
- Message text never appears in logs, notifications or the activity list.
- A device can be renamed, given a different level or revoked at once. A revoked device is refused on its next request.
- Approvals from remote are off by default; turning them off leaves operator devices unable to approve until it is on again.

How it works: [remote access in depth](../reference/remote-gateway.md).

## Check the result

- The Remote page shows the listening state, the address and the method.
- The phone loads the web app, signs in or pairs, and shows the same conversations as the desktop.
- A viewer device cannot send a prompt; a chat device can; only an operator device can answer an approval, and only with approvals from remote on.
- Revoking a device makes its next request fail.
- Turning Remote off stops the connection and removes only Retinue's own Tailscale setting.

## If something fails

**Tailscale says the port is in use.** Another program owns the usual secure port. Retinue tries the next one; if that is also taken, stop the other service or choose Direct.

**A pairing code is rejected.** It expired after five minutes, was burned after five wrong attempts, or a new code replaced it. Start a new one.

**The phone cannot load the link.** For Tailscale, check both devices are on the same Tailscale network and the host is online. For Direct, check the port is reachable, the firewall rule is present and the address starts with `https://` and uses the exact port.

**The certificate warning appears again after a network change.** The certificate's addresses changed. Regenerate it on the host; the fingerprint changes, so compare the new one.

**The device sees no approvals.** Its level is viewer or chat, or approvals from remote is off. Change the level, then turn approvals on.

**Remote devices are visible but do nothing.** Check the activity list for a rate limit or a lockout. A global pause is temporary; a revoked device stays revoked until it is paired again.
