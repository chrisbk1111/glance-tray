; 설치 프로그램에 끼워 넣는 훅 (tauri.conf.json의 bundle > windows > nsis > installerHooks). tests/setup_test.py가 진짜로 돌려 본다.
;
; 설치: 아무것도 묻지 않고 진행 화면만 보여 준다. 이미 있으면 그 자리에서 바꾸고 설정을 그대로 둔다. 상태창은 늘 하나만 남는다.
;   1. 깔려 있던 앱을 --setup으로 불러, 켜져 있는 상태창과 브라우저 중계를 모두 끈다 (old.rs)
;   2. 새 파일을 놓은 뒤 새 앱을 --setup으로 불러, 예전 이름의 앱까지 끄고 자동 시작을 옮긴다
;   3. 예전 이름(Taskbar Status, 0.2.0-beta.6까지)으로 깔린 앱을 조용히 제거한다
;   4. 새 앱을 켠다
;
; 제거: "브라우저 확장 프로그램 연결…"을 쓰면 앱(link.rs)이 HKCU에 네이티브 메시징 등록을 만들고, "Windows 시작할 때 켜기"를 고르면
; 앱(autostart.rs)이 HKCU의 Run에 값 하나를 만든다. 그 등록들만 지운다. 값이 이 앱의 것을 가리킬 때만 지우므로 다른 프로그램의 등록은 남는다.

!define OLDID "com.winterproject.taskbarstatus"
!define OLDNAME "Taskbar Status"
!define OLDUNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDNAME}"

; ---------- 설치 ----------

; 창이 뜨기 직전에 불린다. /S로 켜면 창이 없어 불리지 않는다.
!define MUI_CUSTOMFUNCTION_GUIINIT StartWithoutAsking

; 여기서는 쓸 변수들이 이미 선언돼 있다
!macro NSIS_HOOK_PREFINISHPAGE
  Function StartWithoutAsking
    StrCpy $PassiveMode 1
    ReadRegStr $R9 HKCU "${UNINSTKEY}" "UninstallString"
    ${If} $R9 != ""
      ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
        ; 있던 것을 지우지 않고 덮어쓴다. 처음 설치할 때 켜면 WebView2가 없는 PC에서 받지 않고 넘어간다.
        StrCpy $UpdateMode 1
      ${Else}
        ; 폴더만 지워 등록이 남은 것이다. 그대로 두면 없는 제거 프로그램을 부르다 멈춘다.
        DeleteRegKey HKCU "${UNINSTKEY}"
      ${EndIf}
    ${EndIf}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; 여기서 끄지 않으면 Tauri의 스크립트가 끄는데, 창이 없는 브라우저 중계 때문에 30초를 기다린다
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --setup'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $R8
  Push $R9
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --setup'

  ReadRegStr $R9 HKCU "${OLDUNINSTKEY}" "UninstallString"
  ${If} $R9 != ""
    ; 따옴표를 떼고 폴더를 얻는다
    StrCpy $R9 $R9 -1 1
    ${GetParent} $R9 $R8
    ${If} ${FileExists} "$R8\uninstall.exe"
      ; _?=로 그 자리에서 돌리면 끝날 때까지 기다릴 수 있고, 예전 앱의 훅은 새 버전 설치 중으로 보고 확장 연결과 자동 시작 등록을 남긴다
      ExecWait '"$R8\uninstall.exe" /S _?=$R8'
      Delete "$R8\uninstall.exe"
      RMDir "$R8"
    ${EndIf}
    ${IfNot} ${FileExists} "$R8\${MAINBINARYNAME}.exe"
      DeleteRegKey HKCU "${OLDUNINSTKEY}"
      DeleteRegKey HKCU "Software\winterproject\${OLDNAME}"
      DeleteRegKey /ifempty HKCU "Software\winterproject"
    ${EndIf}
  ${EndIf}

  ${IfNot} ${Silent}
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
  ${EndIf}
  Pop $R9
  Pop $R8
!macroend

; ---------- 제거 ----------

; 이 앱의 폴더에 있는 파일을 가리키는 등록은 이름과 상관없이 모두 이 앱(link.rs)이 만든 것이다. 예전 ID로 연결한 확장을 위한 것도 여기 든다.
!macro RemoveNativeHosts ROOT
  StrCpy $R8 0
  ${Do}
    EnumRegKey $R7 HKCU "${ROOT}\NativeMessagingHosts" $R8
    ${If} $R7 == ""
      ${Break}
    ${EndIf}
    ReadRegStr $R9 HKCU "${ROOT}\NativeMessagingHosts\$R7" ""
    StrLen $R6 "$LOCALAPPDATA\${BUNDLEID}\"
    StrCpy $R9 $R9 $R6
    ${If} $R9 == "$LOCALAPPDATA\${BUNDLEID}\"
      DeleteRegKey HKCU "${ROOT}\NativeMessagingHosts\$R7"
      ; 지우지 못했으면 다음 것으로 넘어간다
      ReadRegStr $R9 HKCU "${ROOT}\NativeMessagingHosts\$R7" ""
      ${If} $R9 != ""
        IntOp $R8 $R8 + 1
      ${EndIf}
    ${Else}
      IntOp $R8 $R8 + 1
    ${EndIf}
  ${Loop}
!macroend

; 공개 전 시험판은 앱 ID에서 만든 사람 부분만 다르고 같은 폴더에 깔렸다 (old.rs의 ids와 같은 조건).
; 이 폴더에 깔렸던 것의 설정만 지운다. 이름만 같은 다른 앱의 것은 두고 간다.
!macro RemoveEarlierData
  !searchparse "${BUNDLEID}" "" IDHEAD "${MANUFACTURER}" IDTAIL
  StrCpy $R8 0
  ${Do}
    EnumRegKey $R7 HKCU "Software" $R8
    ${If} $R7 == ""
      ${Break}
    ${EndIf}
    IntOp $R8 $R8 + 1
    ReadRegStr $R9 HKCU "Software\$R7\${PRODUCTNAME}" ""
    ${If} $R9 == $INSTDIR
    ${AndIf} $R7 != "${MANUFACTURER}"
      RMDir /r "$APPDATA\${IDHEAD}$R7${IDTAIL}"
      RMDir /r "$LOCALAPPDATA\${IDHEAD}$R7${IDTAIL}"
      DeleteRegKey HKCU "Software\$R7\${PRODUCTNAME}"
      DeleteRegKey /ifempty HKCU "Software\$R7"
      ; 지운 자리로 뒤의 것이 당겨 왔을 수 있다
      StrCpy $R8 0
    ${EndIf}
  ${Loop}
!macroend

!macro RemoveAutostart ROOT EXE
  ReadRegStr $R9 HKCU "${ROOT}\Run" "${BUNDLEID}"
  ${If} $R9 == '"${EXE}"'
    DeleteRegValue HKCU "${ROOT}\Run" "${BUNDLEID}"
    DeleteRegValue HKCU "${ROOT}\Explorer\StartupApproved\Run" "${BUNDLEID}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Push $R6
  Push $R7
  Push $R8
  Push $R9
  ; 업데이트 중에 이전 버전을 지우는 것이면 등록을 남긴다.
  ; - 자동 업데이트: /UPDATE
  ; - 나중에 이름이 또 바뀌어 새 설치 프로그램이 이것을 지울 때: 설치 폴더 안의 uninstall.exe를 그 자리에서 실행한다.
  ;   (평소 제거는 임시 폴더로 복사된 뒤 실행되므로 $EXEDIR와 $INSTDIR가 다르다)
  ;   이때도 "앱 데이터 삭제"를 고르면 등록 파일이 사라지므로 등록도 지운다.
  StrCpy $R8 1
  ${If} $UpdateMode = 1
    StrCpy $R8 0
  ${ElseIf} $EXEDIR == $INSTDIR
  ${AndIf} $DeleteAppDataCheckboxState <> 1
    StrCpy $R8 0
  ${EndIf}
  ${If} $R8 = 1
    !insertmacro RemoveNativeHosts "Software\Google\Chrome"
    !insertmacro RemoveNativeHosts "Software\Microsoft\Edge"
    !insertmacro RemoveNativeHosts "Software\Chromium"
    !insertmacro RemoveNativeHosts "Software\Mozilla"
    !insertmacro RemoveAutostart "Software\Microsoft\Windows\CurrentVersion" "$INSTDIR\${MAINBINARYNAME}.exe"
  ${EndIf}
  Pop $R9
  Pop $R8
  Pop $R7
  Pop $R6
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; 설정까지 지우기로 했으면 예전 ID의 것도 지운다. 남겨 두면 다시 설치했을 때 그 설정이 되살아난다.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    RMDir /r "$APPDATA\${OLDID}"
    RMDir /r "$LOCALAPPDATA\${OLDID}"
    !insertmacro RemoveEarlierData
  ${EndIf}
!macroend
