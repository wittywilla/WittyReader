; The Windows setup, made with NSIS:
;   makensis /DVERSION=0.10.0 /DDIST=<what build.sh made> /DOUT=<setup.exe> installer.nsi
; It installs for the person who runs it, with no administrator. Removing the app removes the files this setup put there
; and nothing else, and asks whether the notes and settings go too. Silently (/S) they stay, unless /RemoveData is given. Setting
; up a newer version never asks and never removes them.
Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh

!define NAME "WittyReader"
!define EXE "wittyreader.exe"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
!define CLASS "WittyReader.Book"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "Software\${NAME}" "Folder"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"

!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Stops when the app is open: its files can't be replaced then.
!macro NotRunning un
Function ${un}NotRunning
  again:
  IfFileExists "$INSTDIR\${EXE}" 0 done
  ClearErrors
  FileOpen $0 "$INSTDIR\${EXE}" a
  ${If} ${Errors}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NAME} is open. Quit it, then try again." /SD IDCANCEL IDRETRY again
    SetErrorLevel 2
    Abort "${NAME} is open. Nothing was changed."
  ${EndIf}
  FileClose $0
  done:
FunctionEnd
!macroend
!insertmacro NotRunning ""
!insertmacro NotRunning "un."

!macro Opens ENDING
  WriteRegStr HKCU "Software\Classes\.${ENDING}\OpenWithProgids" "${CLASS}" ""
  WriteRegStr HKCU "Software\${NAME}\Capabilities\FileAssociations" ".${ENDING}" "${CLASS}"
!macroend
!macro OpensNoMore ENDING
  DeleteRegValue HKCU "Software\Classes\.${ENDING}\OpenWithProgids" "${CLASS}"
!macroend
!macro EveryEnding DO
  !insertmacro ${DO} epub
  !insertmacro ${DO} pdf
  !insertmacro ${DO} cbz
!macroend

Section
  Call NotRunning
  SetOutPath "$INSTDIR"
  File "${DIST}\${EXE}"
  File "${DIST}\LICENSE"
  File "${DIST}\NOTICE"
  File "..\icons\icon.ico"
  ; The readers of an older version go first, so that none of its files stay behind.
  RMDir /r "$INSTDIR\modules"
  RMDir /r "$INSTDIR\credits"
  RMDir /r "$INSTDIR\dictionaries"
  File /r "${DIST}\modules"
  File /r "${DIST}\credits"
  File /r "${DIST}\dictionaries"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\icon.ico"

  ; Offered under "Open with"; what opens these files now stays as it is.
  WriteRegStr HKCU "Software\Classes\${CLASS}" "" "Book, PDF or comic"
  WriteRegStr HKCU "Software\Classes\${CLASS}\DefaultIcon" "" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "Software\Classes\${CLASS}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  WriteRegStr HKCU "Software\${NAME}\Capabilities" "ApplicationName" "${NAME}"
  WriteRegStr HKCU "Software\${NAME}\Capabilities" "ApplicationDescription" "Read books, PDFs and comics on your own device"
  WriteRegStr HKCU "Software\RegisteredApplications" "${NAME}" "Software\${NAME}\Capabilities"
  !insertmacro EveryEnding Opens

  WriteRegStr HKCU "Software\${NAME}" "Folder" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "WittyWilla"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Uninstall"
  Call un.NotRunning
  ; Only what the setup put there, by name: a folder someone chose may hold other things.
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\icon.ico"
  RMDir /r "$INSTDIR\modules"
  RMDir /r "$INSTDIR\credits"
  RMDir /r "$INSTDIR\dictionaries"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  !insertmacro EveryEnding OpensNoMore
  DeleteRegKey HKCU "Software\Classes\${CLASS}"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${NAME}"
  DeleteRegKey HKCU "Software\${NAME}"
  DeleteRegKey HKCU "${UNINSTALL}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RemoveData" $1
  ${IfNot} ${Errors}
    Goto data
  ${EndIf}
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 \
    "Remove your notes, bookmarks and settings too? This cannot be undone.$\r$\n$\r$\nThey are in $APPDATA\${NAME}. Your books are not touched." \
    /SD IDNO IDYES data
  Goto kept
  data:
  RMDir /r "$APPDATA\${NAME}"
  kept:
SectionEnd
