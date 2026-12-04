; Retinue's installer hooks, included by installer.nsi (Tauri's `installerHooks`).
; Tauri renders the template into its own build folder, so the template cannot
; find files next to it; this file is included from where it lives, and
; `__FILEDIR__` names this folder for the installer's own art.
!define RETINUE_INSTALLER_DIR "${__FILEDIR__}"
