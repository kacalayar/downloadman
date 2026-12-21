; DownloadMan NSIS installer hooks for Tauri v2
; Registers Native Messaging Host manifests under HKCU for Chrome, Edge, Brave, and Firefox.

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Registering DownloadMan Native Messaging Host..."
  CreateDirectory "$INSTDIR\hosts"

  ; Escape backslashes in $INSTDIR\resources\downloadman-host.exe for valid JSON.
  StrCpy $R0 "$INSTDIR\resources\downloadman-host.exe"
  StrCpy $R1 ""
  StrLen $R3 $R0
  StrCpy $R2 0

  _dm_esc_loop:
    IntCmp $R2 $R3 _dm_esc_done _dm_esc_done
    StrCpy $R4 $R0 1 $R2
    StrCmp $R4 "\" _dm_esc_bs _dm_esc_char
  _dm_esc_bs:
    StrCpy $R1 "$R1\\"
    Goto _dm_esc_next
  _dm_esc_char:
    StrCpy $R1 "$R1$R4"
  _dm_esc_next:
    IntOp $R2 $R2 + 1
    Goto _dm_esc_loop
  _dm_esc_done:

  ; Write Chromium (Chrome/Edge/Brave) manifest
  FileOpen $R2 "$INSTDIR\hosts\com.downloadman.host.chrome.json" w
  FileWrite $R2 '{$\r$\n'
  FileWrite $R2 '  "name": "com.downloadman.host",$\r$\n'
  FileWrite $R2 '  "description": "DownloadMan Native Messaging Host",$\r$\n'
  FileWrite $R2 '  "path": "$R1",$\r$\n'
  FileWrite $R2 '  "type": "stdio",$\r$\n'
  FileWrite $R2 '  "allowed_origins": [$\r$\n'
  FileWrite $R2 '    "chrome-extension://knleigknhccnfafjpjeginlhkijbcbgk/"$\r$\n'
  FileWrite $R2 '  ]$\r$\n'
  FileWrite $R2 '}$\r$\n'
  FileClose $R2

  ; Write Firefox manifest
  FileOpen $R2 "$INSTDIR\hosts\com.downloadman.host.firefox.json" w
  FileWrite $R2 '{$\r$\n'
  FileWrite $R2 '  "name": "com.downloadman.host",$\r$\n'
  FileWrite $R2 '  "description": "DownloadMan Native Messaging Host",$\r$\n'
  FileWrite $R2 '  "path": "$R1",$\r$\n'
  FileWrite $R2 '  "type": "stdio",$\r$\n'
  FileWrite $R2 '  "allowed_extensions": [$\r$\n'
  FileWrite $R2 '    "downloadman@local.dev"$\r$\n'
  FileWrite $R2 '  ]$\r$\n'
  FileWrite $R2 '}$\r$\n'
  FileClose $R2

  ; Register under HKCU (no administrator privileges required)
  WriteRegStr HKCU "Software\Google\Chrome\NativeMessagingHosts\com.downloadman.host" "" "$INSTDIR\hosts\com.downloadman.host.chrome.json"
  WriteRegStr HKCU "Software\Microsoft\Edge\NativeMessagingHosts\com.downloadman.host" "" "$INSTDIR\hosts\com.downloadman.host.chrome.json"
  WriteRegStr HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.downloadman.host" "" "$INSTDIR\hosts\com.downloadman.host.chrome.json"
  WriteRegStr HKCU "Software\Mozilla\NativeMessagingHosts\com.downloadman.host" "" "$INSTDIR\hosts\com.downloadman.host.firefox.json"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DetailPrint "Removing DownloadMan Native Messaging Host registry entries..."
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\com.downloadman.host"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\com.downloadman.host"
  DeleteRegKey HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.downloadman.host"
  DeleteRegKey HKCU "Software\Mozilla\NativeMessagingHosts\com.downloadman.host"
  RMDir /r "$INSTDIR\hosts"
  RMDir /r "$APPDATA\com.downloadman.app\hosts"
!macroend
