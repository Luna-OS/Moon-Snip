; Moon Snip – Installer-Erweiterungen
; Nach der Installation: mit Windows starten (unsichtbar im Tray).
; Bei der Deinstallation: Autostart-Eintrag wieder entfernen.

; Vor dem Installieren: laufendes Moon Snip schließen, damit es ersetzt werden kann.
!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /IM "${MAINBINARYNAME}.exe"'
  Sleep 500
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --hidden'
  ; Falls Autostart im Task-Manager früher deaktiviert wurde: wieder aktivieren.
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
  ; Neue Version gleich starten (im stillen Modus/Update).
  IfSilent 0 +2
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  DeleteRegValue HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
!macroend
