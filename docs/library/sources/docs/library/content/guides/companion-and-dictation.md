# Companion and dictation

> **What this is:** use the floating companion, its chat, approval and activity views, and dictate into the message box on this computer or, if you allow it, through the cloud.
> **Status:** current for 0.3.1 and `main` on 24 December 2026. Sizes, shortcuts and labels were checked against the code on this date. Not verified in a native window; the pictures show an earlier look.
> **Last updated:** 2026-12-24

## Before you start

The companion is a separate window. It can stay open while the main window is in the tray. Dictation needs a microphone. The on-device engine also needs a speech model, which you download once.

Open the companion from the sidebar, from the profile menu, or with **Ctrl+Alt+B**, the companion's global shortcut. You can ask it to open at startup under **Settings › General**. If another app already uses Ctrl+Alt+B, Retinue says so and leaves the companion shortcut off.

## The companion

### What it shows

The companion has a compact form and an expanded form. The compact form shows a face, a name and one line of status. The expanded form is a small copy of the main window: the list of your employees on the left, and the open employee's header and conversation on the right.

The right-hand side shows one of these:

- **Chat:** the conversation with the open employee. It is the same conversation as in the main window. An employee with no conversation yet shows a ready message box, and your first message starts its conversation.
- **Approval or question:** the current approval or question replaces the conversation until you answer it.
- **Activity:** what the team is doing now, including working employees and recent finishes, and the reported usage.
- **Settings:** sounds, focus mode, placement and size, teammates and Remote.
- **File drop:** dropping a file on the companion offers it to the current conversation.

The companion is not a second copy of the app. It shows the same state and sends the same commands as the main window, so both windows agree after each update.

![The companion in its expanded chat state](../../assets/screens/companion.png)

*The companion with a CEO proposal. This picture shows an earlier look and will be replaced. Fixture data.*

### Resize it

Drag any edge or corner of the expanded companion to resize it. It cannot become smaller than 520 by 340 points, or larger than the work area of your screen. It remembers its size across restarts. **Make larger** in its header grows it to a large size, for working beside a game or another app, and the same button restores it. **Reset** in the companion settings returns to the default size. The compact bar keeps its fixed size. The companion stays on top of other windows.

### Move, snap and place it

Drag the window by its surface. It snaps flush to a screen edge when you release it near one, and it remembers its position for each display. **Reset companion position** in **Settings › General** puts it back at the bottom centre of the main display.

Select the name area to open the companion's home. The companion always has a close or collapse control, so the window cannot become impossible to dismiss.

### Focus mode and peeks

When an employee finishes, the companion shows a short "finished" banner with **Open**, and plays a soft cue if sounds are on. **Focus mode** hides those peeks and cues. Approvals and questions stay visible. Focus mode is a switch in the companion settings and in **Settings › General**.

### Keyboard

With the companion focused, `Ctrl+1` to `Ctrl+9` move to the first nine employees in the list, and `N` moves to the next employee waiting for you. These keys do nothing while a text field has focus. Escape closes an error line or a menu.

### Sounds

The companion is the only surface that plays character sounds. Set the volume in **Settings › General**. Zero is silent.

## Dictation

### Turn it on

**Settings › Dictation** has a switch for dictation. When it is on, the message box and the companion show a microphone, and `Ctrl+E` starts and stops a recording. The transcript appears in the message box while you speak, as provisional text that you can edit before you send.

If dictation is off, the shortcut does nothing. If no speech model is installed and the cloud is not allowed, Retinue says that both engines are unavailable, rather than failing silently.

### On-device engine

The default engine runs on this computer. The speech model is downloaded once and checked after the download. It is not included in the installer. The models are:

| Model | Languages | Size | Notes |
| --- | --- | --- | --- |
| Parakeet TDT v3 | 25 European languages | about 671 MB | The recommended model. Punctuation, capitalisation and word timing. |
| Parakeet TDT v2 | English | about 661 MB | Faster, with similar accuracy. |
| Zipformer Streaming EN | English | about 90 MB | Light, with live partial text. |
| Whistle | English, German, French, Spanish, Italian, Dutch and Polish | about 18 MB (a 17 MB model and a 1.5 MB engine) | Very small and quick to download. Less accurate than Parakeet; punctuation is not documented for it. Windows only. |

While you speak, the island shows your words as they arrive. Each on-device model sends a provisional line about once a second and keeps the words in place at each pause. Cloud dictation sends the whole recording when you stop, so its island says "Words appear when you stop."

Whistle runs through Cactus's own Windows engine. Retinue downloads that engine with the model, checks it against a fixed fingerprint, and runs it as a separate local process. Your voice goes to that process as a short temporary file, which is deleted at once. It is never sent anywhere. Retinue does not write your recording to disk. The model and its download progress are managed in **Settings › Dictation**.

### Cloud dictation (opt-in)

Cloud dictation is off until you allow it. The confirmation says what happens: each recording is sent to OpenAI's ChatGPT transcription service, through the Codex sign-in already on this computer and read-only. Retinue does not store or log the recording, the transcript or the sign-in. If the cloud is unavailable, dictation falls back to the on-device model when one is installed.

Retinue identifies itself to the service as Retinue, and does not pretend to be another app. To stop using the cloud, choose **On device** in **Settings › Dictation**. Turning the master switch off stops both engines.

### Privacy

- The on-device path sends nothing anywhere.
- The cloud path sends only the audio of the current recording.
- Retinue saves no audio, no transcript and no cloud sign-in.
- The companion's cues are generated on this computer. They are not recordings of speech.

![The dictation island while recording](../../assets/screens/dictation.png)

*The dictation island in its live state. The preview harness generates the waveform, so it is not a capture. Fixture data.*

## Check the result

- The companion follows the open employee and shows the same approval as the main window.
- Dragging it to an edge and releasing it snaps it there. Restarting Retinue restores its position.
- `Ctrl+1` moves to a teammate, and `N` moves to the next employee waiting for you.
- The microphone appears only when dictation is on.
- A recording produces a transcript in the message box, and leaves no file behind.
- With the cloud not allowed and no model installed, the error names both missing engines.

## If something fails

**The companion is not on screen.** It may be on another display. Use **Reset companion position**, or turn the companion off and on again. Check that it is not hidden behind the main window.

**The companion does not follow a light theme in Stone.** Stone keeps a dark companion by design. The dictation window takes up a theme change only when it is created.

**The companion shows no approvals.** Approvals from remote devices apply only to remote devices. On this computer, the card appears in the companion when the companion is open. Focus mode hides peeks, not approvals.

**`Ctrl+E` does nothing.** Dictation is off, another app owns the shortcut, or no text field has focus. Turn dictation on in **Settings › Dictation** and focus the message box.

**A model download stalls.** Reopen **Settings › Dictation** and resume. The download can resume, and each part is checked. Do not delete the app's speech files by hand while Retinue is running.

**The cloud says verification is required.** That is OpenAI's anti-bot check rejecting the request. It is not a Retinue sign-in failure. Use the on-device engine. Retinue does not try to get past the check.
