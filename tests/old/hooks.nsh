; 설치 프로그램에 끼워 넣는 훅 (tauri.conf.json의 bundle > windows > nsis > installerHooks)
;
; "브라우저 확장 프로그램 연결…"을 쓰면 앱(link.rs의 register)이 HKCU에 네이티브 메시징 등록을 만든다.
; "Windows 시작할 때 켜기"를 고르면 앱(autostart.rs)이 HKCU의 Run에 값 하나를 만든다.
; 앱을 제거할 때 그 등록들만 지운다. 값이 이 앱의 등록 파일을 가리킬 때만 지우므로 다른 프로그램의 등록은 그대로 남는다.

!macro RemoveNativeHost ROOT MANIFEST
  ReadRegStr $R9 HKCU "${ROOT}\NativeMessagingHosts\${BUNDLEID}" ""
  ${If} $R9 == "$LOCALAPPDATA\${BUNDLEID}\${MANIFEST}"
    DeleteRegKey HKCU "${ROOT}\NativeMessagingHosts\${BUNDLEID}"
  ${EndIf}
!macroend

!macro RemoveAutostart ROOT EXE
  ReadRegStr $R9 HKCU "${ROOT}\Run" "${BUNDLEID}"
  ${If} $R9 == '"${EXE}"'
    DeleteRegValue HKCU "${ROOT}\Run" "${BUNDLEID}"
    DeleteRegValue HKCU "${ROOT}\Explorer\StartupApproved\Run" "${BUNDLEID}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Push $R8
  Push $R9
  ; 업데이트 중에 이전 버전을 지우는 것이면 등록을 남긴다.
  ; - 자동 업데이트: /UPDATE
  ; - 새 설치 파일을 직접 실행한 경우: /UPDATE 없이 설치 폴더 안의 uninstall.exe를 그 자리에서 실행한다.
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
    !insertmacro RemoveNativeHost "Software\Google\Chrome" "host-chromium.json"
    !insertmacro RemoveNativeHost "Software\Microsoft\Edge" "host-chromium.json"
    !insertmacro RemoveNativeHost "Software\Chromium" "host-chromium.json"
    !insertmacro RemoveNativeHost "Software\Mozilla" "host-firefox.json"
    !insertmacro RemoveAutostart "Software\Microsoft\Windows\CurrentVersion" "$INSTDIR\${MAINBINARYNAME}.exe"
  ${EndIf}
  Pop $R9
  Pop $R8
!macroend
