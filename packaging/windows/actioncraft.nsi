; ActionCraft .exe installer (NSIS 3).
; Build:  makensis /DVERSION=0.4.0 /DARCH=x64|x86|arm64 /DBINDIR=<folder with ActionCraft.exe>
;                  /DREPODIR=<repo root> /DOUTFILE=<installer .exe> packaging\windows\actioncraft.nsi
; /DBLENDER adds the bundled Blender folder (BINDIR/blender); otherwise ActionCraft finds the user's own.

Unicode true
!include "MUI2.nsh"
!include "x64.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef ARCH
  !define ARCH "x64"
!endif

Name "ActionCraft ${VERSION}"
OutFile "${OUTFILE}"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
!if "${ARCH}" == "x86"
  InstallDir "$PROGRAMFILES32\ActionCraft"
!else
  InstallDir "$PROGRAMFILES64\ActionCraft"
!endif
InstallDirRegKey HKLM "Software\ActionCraft" "InstallDir"

!define MUI_ICON "${REPODIR}\packaging\icons\actioncraft.ico"
!define MUI_UNICON "${REPODIR}\packaging\icons\actioncraft.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\ActionCraft.exe"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${REPODIR}\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "ActionCraft"
VIAddVersionKey "FileDescription" "ActionCraft installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

Function .onInit
  !if "${ARCH}" != "x86"
    SetRegView 64
  !endif
FunctionEnd

Section "ActionCraft" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${BINDIR}\ActionCraft.exe"
  File /oname=LICENSE.txt "${REPODIR}\LICENSE"
  File "${REPODIR}\README.md"
  File "${REPODIR}\USER_MANUAL.md"
  !ifdef BLENDER
    ; the bundled Blender, with its own GPL licence and notices
    SetOutPath "$INSTDIR\blender"
    File /r "${BINDIR}\blender\*.*"
    SetOutPath "$INSTDIR"
  !endif
  CreateShortcut "$SMPROGRAMS\ActionCraft.lnk" "$INSTDIR\ActionCraft.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKLM "Software\ActionCraft" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft" "DisplayName" "ActionCraft"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft" "Publisher" "ActionCraft contributors"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft" "DisplayIcon" "$INSTDIR\ActionCraft.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\ActionCraft.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\USER_MANUAL.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\blender"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\ActionCraft.lnk"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ActionCraft"
  DeleteRegKey HKLM "Software\ActionCraft"
SectionEnd
