; Retinue's installer pages (owner decision, 4 December 2026: a styled one-window
; installer like DeepSeek's, from the mock-up in design/mock.html).
;
; One window, three pages: Welcome (folder, desktop shortcut, Install),
; Installing (a thin bar) and Finished (Open Retinue now, Finish). The window
; keeps its native title bar, coloured like the body through DWM, so it still
; drags, minimizes and closes as Windows does. Colours follow Windows' app
; light/dark setting. Silent installs (the in-app updater runs `/S`) never show
; any of this; passive installs (`/P`) show only the Installing page.
;
; Layout numbers are design pixels at 96 DPI, scaled by the window's DPI.

!define RT_W 520
!define RT_H 400

Var RtDpi
Var RtLight
Var RtWantDesktop
Var RtOpenNow
Var RtMark
Var RtFontBody
Var RtFontSmall
Var RtFontTitle
Var RtFontButton
Var RtFontGlyph
Var RtPathLabel
Var RtBox
Var RtOpenBox

; Colours. SetCtlColors takes its colours when the script is compiled, so each
; look has its own constants and RtColors picks between them at run time.
!define RT_DARK_BG 1F1F22
!define RT_DARK_T1 F4F4F6
!define RT_DARK_T2 B0B0B3
!define RT_DARK_T3 7C7C7F
!define RT_DARK_FILL 2A2A2D
!define RT_DARK_PRIMARY F4F4F6
!define RT_DARK_ONPRIMARY 1C1C1F
!define RT_DARK_OFF 38383C
!define RT_LIGHT_BG FFFFFF
!define RT_LIGHT_T1 1C1C1F
!define RT_LIGHT_T2 727274
!define RT_LIGHT_T3 A0A0A2
!define RT_LIGHT_FILL F1F1F3
!define RT_LIGHT_PRIMARY 1C1C1F
!define RT_LIGHT_ONPRIMARY FFFFFF
!define RT_LIGHT_OFF E4E4E6

!macro RtColors hwnd fg bg
  ${If} $RtLight = 1
    SetCtlColors ${hwnd} ${RT_LIGHT_${fg}} ${RT_LIGHT_${bg}}
  ${Else}
    SetCtlColors ${hwnd} ${RT_DARK_${fg}} ${RT_DARK_${bg}}
  ${EndIf}
!macroend

; Scale a design pixel value to the window's DPI.
!macro RtPx out value
  IntOp ${out} ${value} * $RtDpi
  IntOp ${out} ${out} / 96
!macroend

; Clip a control to a rounded rectangle of its own size.
!macro RtRound hwnd w h r
  Push $0
  Push $1
  Push $2
  Push $3
  !insertmacro RtPx $1 ${w}
  !insertmacro RtPx $2 ${h}
  !insertmacro RtPx $3 ${r}
  IntOp $1 $1 + 1
  IntOp $2 $2 + 1
  System::Call 'gdi32::CreateRoundRectRgn(i 0, i 0, i r1, i r2, i r3, i r3) p.r0'
  System::Call 'user32::SetWindowRgn(p ${hwnd}, p r0, i 1)'
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend

; A label at design coordinates; the handle is left on the stack.
!macro RtLabel x y w h text
  !insertmacro RtPx $R1 ${x}
  !insertmacro RtPx $R2 ${y}
  !insertmacro RtPx $R3 ${w}
  !insertmacro RtPx $R4 ${h}
  ${NSD_CreateLabel} $R1 $R2 $R3 $R4 "${text}"
!macroend

Function RtChooseColours
  ; AppsUseLightTheme: 0 is dark; a missing value is Windows' light default.
  ClearErrors
  ReadRegDWORD $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Themes\Personalize" "AppsUseLightTheme"
  ${If} ${Errors}
  ${OrIf} $0 <> 0
    StrCpy $RtLight 1
  ${Else}
    StrCpy $RtLight 0
  ${EndIf}
FunctionEnd

; Unpacks the mark for both looks and every scale; GuiInit picks one.
Function RtUnpackArt
  InitPluginsDir
  File "/oname=$PLUGINSDIR\mark-dark-64.bmp" "${RETINUE_INSTALLER_DIR}\mark-dark-64.bmp"
  File "/oname=$PLUGINSDIR\mark-dark-80.bmp" "${RETINUE_INSTALLER_DIR}\mark-dark-80.bmp"
  File "/oname=$PLUGINSDIR\mark-dark-96.bmp" "${RETINUE_INSTALLER_DIR}\mark-dark-96.bmp"
  File "/oname=$PLUGINSDIR\mark-dark-128.bmp" "${RETINUE_INSTALLER_DIR}\mark-dark-128.bmp"
  File "/oname=$PLUGINSDIR\mark-light-64.bmp" "${RETINUE_INSTALLER_DIR}\mark-light-64.bmp"
  File "/oname=$PLUGINSDIR\mark-light-80.bmp" "${RETINUE_INSTALLER_DIR}\mark-light-80.bmp"
  File "/oname=$PLUGINSDIR\mark-light-96.bmp" "${RETINUE_INSTALLER_DIR}\mark-light-96.bmp"
  File "/oname=$PLUGINSDIR\mark-light-128.bmp" "${RETINUE_INSTALLER_DIR}\mark-light-128.bmp"
FunctionEnd

; Hide everything the stock window draws around a page: header, branding,
; separators and the Back/Next/Cancel buttons. NSIS shows Back again on each
; page, so every page calls this.
Function RtHideChrome
  Push $0
  Push $1
  StrCpy $0 0
  rt_hide_loop:
    FindWindow $0 "" "" $HWNDPARENT $0
    StrCmp $0 0 rt_hide_done
    System::Call 'user32::GetDlgCtrlID(p r0) i .r1'
    ${If} $1 <> 1018
      System::Call 'user32::GetClassNameW(p r0, w .r1, i 64)'
      ${If} $1 != "#32770"
        ShowWindow $0 ${SW_HIDE}
      ${EndIf}
    ${EndIf}
    Goto rt_hide_loop
  rt_hide_done:
  Pop $1
  Pop $0
FunctionEnd

Function RtGuiInit
  System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r0'
  ${If} $0 < 96
    StrCpy $0 96
  ${EndIf}
  StrCpy $RtDpi $0

  ; The title bar takes the body's colour (Windows 11) or Windows' dark frame
  ; (Windows 10), with a quiet caption text and a border the colour of a line.
  ${If} $RtLight = 1
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 0, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i 0x00FFFFFF, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 36, *i 0x00A2A0A0, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 34, *i 0x00E6E4E4, i 4)'
  ${Else}
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i 0x00221F1F, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 36, *i 0x007F7C7C, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 34, *i 0x00363633, i 4)'
  ${EndIf}

  ; Size the client area to the design and keep the window centred where NSIS put it.
  System::Call '*(i, i, i, i) p .r5'
  System::Call 'user32::GetWindowRect(p $HWNDPARENT, p r5)'
  System::Call '*$5(i .r6, i .r7, i .r8, i .r9)'
  System::Call 'user32::GetClientRect(p $HWNDPARENT, p r5)'
  System::Call '*$5(i, i, i .r2, i .r3)'
  System::Free $5
  IntOp $8 $8 - $6
  IntOp $9 $9 - $7
  IntOp $2 $8 - $2
  IntOp $3 $9 - $3
  !insertmacro RtPx $0 ${RT_W}
  !insertmacro RtPx $1 ${RT_H}
  IntOp $2 $2 + $0
  IntOp $3 $3 + $1
  IntOp $4 $2 - $8
  IntOp $4 $4 / 2
  IntOp $6 $6 - $4
  IntOp $4 $3 - $9
  IntOp $4 $4 / 2
  IntOp $7 $7 - $4
  System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i r6, i r7, i r2, i r3, i 0x14)'
  GetDlgItem $4 $HWNDPARENT 1018
  System::Call 'user32::SetWindowPos(p r4, p 0, i 0, i 0, i r0, i r1, i 0x14)'
  !insertmacro RtColors $HWNDPARENT T1 BG
  Call RtHideChrome

  CreateFont $RtFontBody "Segoe UI" 10 400
  CreateFont $RtFontSmall "Segoe UI" 9 400
  CreateFont $RtFontTitle "Segoe UI Semibold" 16 600
  CreateFont $RtFontButton "Segoe UI Semibold" 10 600
  CreateFont $RtFontGlyph "Segoe UI Symbol" 8 700

  ; The mark at the nearest scale that is not smaller than it will be drawn.
  !insertmacro RtPx $0 64
  ${If} $0 <= 64
    StrCpy $1 64
  ${ElseIf} $0 <= 80
    StrCpy $1 80
  ${ElseIf} $0 <= 96
    StrCpy $1 96
  ${Else}
    StrCpy $1 128
  ${EndIf}
  ${If} $RtLight = 1
    StrCpy $2 "$PLUGINSDIR\mark-light-$1.bmp"
  ${Else}
    StrCpy $2 "$PLUGINSDIR\mark-dark-$1.bmp"
  ${EndIf}
  System::Call 'user32::LoadImageW(p 0, w r2, i 0, i r0, i r0, i 0x10) p .r3'
  StrCpy $RtMark $3
FunctionEnd

; The mark, a title and a line under it, shared by all three pages.
!macro RtHeading parent title sub
  !insertmacro RtLabel 228 28 64 64 ""
  Pop $0
  System::Call 'user32::SetWindowLongW(p r0, i -16, i 0x5000000E)'
  SendMessage $0 0x172 0 $RtMark
  !insertmacro RtLabel 0 106 ${RT_W} 34 "${title}"
  Pop $0
  ${NSD_AddStyle} $0 ${SS_CENTER}
  !insertmacro RtColors $0 T1 BG
  SendMessage $0 ${WM_SETFONT} $RtFontTitle 1
  !insertmacro RtLabel 40 142 440 20 "${sub}"
  Pop $0
  ${NSD_AddStyle} $0 ${SS_CENTER}
  !insertmacro RtColors $0 T2 BG
  SendMessage $0 ${WM_SETFONT} $RtFontBody 1
!macroend

; A check box drawn as a rounded square with a tick.
!macro RtCheckDraw box on
  ${If} ${on} = 1
    !insertmacro RtColors ${box} ONPRIMARY PRIMARY
    ${NSD_SetText} ${box} "✓"
  ${Else}
    !insertmacro RtColors ${box} OFF OFF
    ${NSD_SetText} ${box} ""
  ${EndIf}
  ShowWindow ${box} ${SW_HIDE}
  ShowWindow ${box} ${SW_SHOW}
!macroend

!macro RtButton x y w h text font fg bg onclick
  !insertmacro RtLabel ${x} ${y} ${w} ${h} "${text}"
  Pop $0
  ${NSD_AddStyle} $0 ${SS_CENTER}|${SS_CENTERIMAGE}
  !insertmacro RtColors $0 ${fg} ${bg}
  SendMessage $0 ${WM_SETFONT} ${font} 1
  !insertmacro RtRound $0 ${w} ${h} 10
  ${NSD_OnClick} $0 ${onclick}
!macroend

Function RtNext
  Pop $0
  SendMessage $HWNDPARENT 0x408 1 0
FunctionEnd

; --- 1. Welcome ---------------------------------------------------------------

Function RtWelcomePage
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  Call RtHideChrome
  nsDialogs::Create 1018
  Pop $R0
  ${If} $R0 == error
    Abort
  ${EndIf}
  !insertmacro RtColors $R0 T1 BG
  !insertmacro RtHeading $R0 "${PRODUCTNAME}" "Your coding agents, working as a team."

  !insertmacro RtLabel 48 210 424 18 "Install in"
  Pop $0
  !insertmacro RtColors $0 T3 BG
  SendMessage $0 ${WM_SETFONT} $RtFontSmall 1

  !insertmacro RtLabel 48 232 330 34 ""
  Pop $0
  !insertmacro RtColors $0 T2 FILL
  !insertmacro RtRound $0 330 34 10
  !insertmacro RtLabel 58 232 312 34 "$INSTDIR"
  Pop $RtPathLabel
  ${NSD_AddStyle} $RtPathLabel ${SS_CENTERIMAGE}|0x8000
  !insertmacro RtColors $RtPathLabel T2 FILL
  SendMessage $RtPathLabel ${WM_SETFONT} $RtFontSmall 1
  !insertmacro RtButton 386 232 86 34 "Change…" $RtFontBody T1 FILL RtChangeFolder

  !insertmacro RtLabel 48 284 16 16 ""
  Pop $RtBox
  ${NSD_AddStyle} $RtBox ${SS_CENTER}|${SS_CENTERIMAGE}
  SendMessage $RtBox ${WM_SETFONT} $RtFontGlyph 1
  !insertmacro RtRound $RtBox 16 16 5
  !insertmacro RtCheckDraw $RtBox $RtWantDesktop
  ${NSD_OnClick} $RtBox RtToggleDesktop
  !insertmacro RtLabel 73 282 300 20 "Create a desktop shortcut"
  Pop $0
  ${NSD_AddStyle} $0 ${SS_CENTERIMAGE}
  !insertmacro RtColors $0 T2 BG
  SendMessage $0 ${WM_SETFONT} $RtFontBody 1
  ${NSD_OnClick} $0 RtToggleDesktop

  !insertmacro RtButton 190 330 140 40 "Install" $RtFontButton ONPRIMARY PRIMARY RtNext
  nsDialogs::Show
FunctionEnd

Function RtToggleDesktop
  Pop $0
  IntOp $RtWantDesktop $RtWantDesktop ^ 1
  !insertmacro RtCheckDraw $RtBox $RtWantDesktop
FunctionEnd

Function RtChangeFolder
  Pop $0
  nsDialogs::SelectFolderDialog "Choose where to install ${PRODUCTNAME}" "$INSTDIR"
  Pop $0
  ${If} $0 == error
  ${OrIf} $0 == ""
    Return
  ${EndIf}
  ; Like the stock folder page: a chosen parent gets the product's own folder.
  ${GetFileName} "$0" $1
  ${If} $1 != "${PRODUCTNAME}"
    StrCpy $0 "$0\${PRODUCTNAME}"
  ${EndIf}
  StrCpy $INSTDIR $0
  ${NSD_SetText} $RtPathLabel "$INSTDIR"
FunctionEnd

; A static control on a page NSIS drew itself; the handle is left in $0.
!macro RtStatic parent x y w h text style
  !insertmacro RtPx $R1 ${x}
  !insertmacro RtPx $R2 ${y}
  !insertmacro RtPx $R3 ${w}
  !insertmacro RtPx $R4 ${h}
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "${text}", i ${style}, i R1, i R2, i R3, i R4, p ${parent}, p 0, p 0, p 0) p .r0'
!macroend

; --- 2. Installing ------------------------------------------------------------
; The stock progress page, restyled: its log and "Show details" are hidden and
; its bar becomes a thin rounded line. On a failure the log comes back.

Function RtInstFilesShow
  Call RtHideChrome
  FindWindow $R0 "#32770" "" $HWNDPARENT
  !insertmacro RtColors $R0 T1 BG
  !insertmacro RtPx $0 ${RT_W}
  !insertmacro RtPx $1 ${RT_H}
  System::Call 'user32::SetWindowPos(p R0, p 0, i 0, i 0, i r0, i r1, i 0x14)'
  GetDlgItem $0 $R0 1016
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $R0 1027
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $R0 1006
  ShowWindow $0 ${SW_HIDE}

  GetDlgItem $0 $R0 1004
  System::Call 'uxtheme::SetWindowTheme(p r0, w "", w "")'
  ; Smooth, with no border or edge: just the bar and its track.
  System::Call 'user32::GetWindowLongW(p r0, i -16) i .r1'
  IntOp $1 $1 | 1
  IntOp $1 $1 & 0xFF7FFFFF
  System::Call 'user32::SetWindowLongW(p r0, i -16, i r1)'
  System::Call 'user32::GetWindowLongW(p r0, i -20) i .r1'
  IntOp $1 $1 & 0xFFFDFDFF
  System::Call 'user32::SetWindowLongW(p r0, i -20, i r1)'
  ${If} $RtLight = 1
    SendMessage $0 0x409 0 0x001F1C1C
    SendMessage $0 0x2001 0 0x00F3F1F1
  ${Else}
    SendMessage $0 0x409 0 0x00F6F4F4
    SendMessage $0 0x2001 0 0x002D2A2A
  ${EndIf}
  !insertmacro RtPx $1 48
  !insertmacro RtPx $2 300
  !insertmacro RtPx $3 424
  !insertmacro RtPx $4 6
  System::Call 'user32::SetWindowPos(p r0, p 0, i r1, i r2, i r3, i r4, i 0x34)'
  !insertmacro RtRound $0 424 6 6

  !insertmacro RtStatic $R0 228 28 64 64 "" 0x5000000E
  SendMessage $0 0x172 0 $RtMark
  !insertmacro RtStatic $R0 0 106 ${RT_W} 34 "Installing ${PRODUCTNAME}" 0x50000001
  !insertmacro RtColors $0 T1 BG
  SendMessage $0 ${WM_SETFONT} $RtFontTitle 1
  !insertmacro RtStatic $R0 40 142 440 20 "This takes about a minute." 0x50000001
  !insertmacro RtColors $0 T2 BG
  SendMessage $0 ${WM_SETFONT} $RtFontBody 1
  !insertmacro RtStatic $R0 48 314 424 18 "Copying files…" 0x50000000
  !insertmacro RtColors $0 T3 BG
  SendMessage $0 ${WM_SETFONT} $RtFontSmall 1
  !insertmacro RtStatic $R0 40 352 440 18 "You can keep working while this runs." 0x50000001
  !insertmacro RtColors $0 T3 BG
  SendMessage $0 ${WM_SETFONT} $RtFontSmall 1
FunctionEnd


Function .onInstFailed
  ${If} ${Silent}
    Return
  ${EndIf}
  FindWindow $0 "#32770" "" $HWNDPARENT
  GetDlgItem $1 $0 1016
  ShowWindow $1 ${SW_SHOW}
  GetDlgItem $1 $HWNDPARENT 2
  ShowWindow $1 ${SW_SHOW}
FunctionEnd

; --- 3. Finished --------------------------------------------------------------

Function RtFinishPage
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  Call RtHideChrome
  nsDialogs::Create 1018
  Pop $R0
  ${If} $R0 == error
    Abort
  ${EndIf}
  !insertmacro RtColors $R0 T1 BG
  ${If} $RtWantDesktop = 1
    !insertmacro RtHeading $R0 "${PRODUCTNAME} is ready" "It's in your Start menu and on your desktop."
  ${Else}
    !insertmacro RtHeading $R0 "${PRODUCTNAME} is ready" "It's in your Start menu."
  ${EndIf}

  ; NSIS greys the close button once files are in; the last page may close.
  GetDlgItem $0 $HWNDPARENT 2
  EnableWindow $0 1
  System::Call 'user32::GetSystemMenu(p $HWNDPARENT, i 0) p .r0'
  System::Call 'user32::EnableMenuItem(p r0, i 0xF060, i 0)'

  ; The tick and its words line up with the Finish button's left edge.
  !insertmacro RtLabel 190 284 16 16 ""
  Pop $RtOpenBox
  ${NSD_AddStyle} $RtOpenBox ${SS_CENTER}|${SS_CENTERIMAGE}
  SendMessage $RtOpenBox ${WM_SETFONT} $RtFontGlyph 1
  !insertmacro RtRound $RtOpenBox 16 16 5
  !insertmacro RtCheckDraw $RtOpenBox $RtOpenNow
  ${NSD_OnClick} $RtOpenBox RtToggleOpen
  !insertmacro RtLabel 215 282 240 20 "Open ${PRODUCTNAME} now"
  Pop $0
  ${NSD_AddStyle} $0 ${SS_CENTERIMAGE}
  !insertmacro RtColors $0 T2 BG
  SendMessage $0 ${WM_SETFONT} $RtFontBody 1
  ${NSD_OnClick} $0 RtToggleOpen

  !insertmacro RtButton 190 330 140 40 "Finish" $RtFontButton ONPRIMARY PRIMARY RtFinish
  nsDialogs::Show
FunctionEnd

Function RtToggleOpen
  Pop $0
  IntOp $RtOpenNow $RtOpenNow ^ 1
  !insertmacro RtCheckDraw $RtOpenBox $RtOpenNow
FunctionEnd

Function RtFinish
  Pop $0
  ${If} $RtOpenNow = 1
    Call RunMainBinary
  ${EndIf}
  SendMessage $HWNDPARENT 0x408 1 0
FunctionEnd
