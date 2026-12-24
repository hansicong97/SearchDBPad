# NSIS Unicode, per-user application. This installer never opens the profile.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 32
CRCCheck force
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include x64.nsh
!define APP "SearchDBPad Native"
!define PRODUCT "SearchDBPad.GPUI.User.v1"
!define REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\SearchDBPad.Native"
!define BIN "searchdbpad-gpui.exe"
!define HERE "$LOCALAPPDATA\Programs\SearchDBPad Native"
!define META "$INSTDIR\native.ini"
!define MUI_ICON "..\resources\app.ico"
!define MUI_UNICON "..\resources\app.ico"
Name "${APP}"
OutFile "${SETUP}"
InstallDir "${HERE}"
VIProductVersion "${NUMBERS}"
VIAddVersionKey /LANG=2052 "ProductName" "${APP}"
VIAddVersionKey /LANG=2052 "FileDescription" "SearchDBPad 原生客户端安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "SearchDBPad contributors"
!define MUI_WELCOMEPAGE_TITLE "安装 SearchDBPad Native ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "将安装独立的 Windows x64 原生客户端，仅当前账户可用。$\r$\n$\r$\n请先退出已打开的原生客户端。安装、升级和卸载均保留本机账户下的原生设置，不读取 Electron 或 Tauri 的用户数据。$\r$\n$\r$\n升级会保留上一版本程序。需要回退时，用 /ROLLBACK 参数启动本安装程序。"
!define MUI_FINISHPAGE_TEXT "从开始菜单打开 SearchDBPad Native。首次使用请创建连接。默认只读，不会自动迁移旧版配置。"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW UpdateWelcome
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW UpdateFinish
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "将移除原生应用和保留的上一版本程序。原生连接库、草稿、历史记录与其他客户端的配置都会保留。"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Var Scope
Var Restore
Var Prior
Var Active
Var Params
Var HomePath
Var InstallerLock
!include "ownership.nsh"
!macro StopInstall reason
  MessageBox MB_ICONSTOP|MB_OK "${reason}" /SD IDOK
  SetErrorLevel 2
  Abort
!macroend

# Keep simultaneous installers from sharing staging files. Windows releases
# the handle when the (un)installer exits, including on a failed callback.
!macro EnterInstaller
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\SearchDBPad.Native.Setup.$Scope")p.s ?e'
  Pop $0
  Pop $InstallerLock
  ${If} $InstallerLock P= 0
  ${OrIf} $0 = 183
    !insertmacro StopInstall "另一个安装或卸载程序正在运行，请稍后重试。"
  ${EndIf}
!macroend

Function UpdateWelcome
  ${If} $Restore = 1
    ${NSD_SetText} $mui.WelcomePage.Title "回退 SearchDBPad Native"
    ${NSD_SetText} $mui.WelcomePage.Text "将恢复升级前保留的上一版本。请先关闭原生客户端。此操作不修改账户中的设置和查询记录，旧程序可能不识别新版本的数据。"
  ${EndIf}
FunctionEnd
Function UpdateFinish
  ${If} $Restore = 1
    ${NSD_SetText} $mui.FinishPage.Title "已恢复 SearchDBPad Native $Active"
    ${NSD_SetText} $mui.FinishPage.Text "从开始菜单打开已恢复的版本。需要升级时，请再次运行新版本安装程序。"
  ${EndIf}
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    !insertmacro StopInstall "需要 64 位 Windows。"
  ${EndIf}
  SetShellVarContext current
  StrCpy $HomePath "${HERE}"
  StrCpy $Scope "user"
  StrCpy $Restore 0
  ${GetParameters} $Params
  ClearErrors
  ${GetOptions} $Params "/ISOLATED" $0
  ${IfNot} ${Errors}
    # The acceptance harness launches a real setup next to a one-use
    # sentinel. Project-local test link and INI only. No HKCU or Start Menu.
    IfFileExists "$EXEDIR\sdbp.setup-test" +3
      SetErrorLevel 3
      Abort
    StrCpy $HomePath "$EXEDIR\Sandbox Native"
    StrCpy $Scope "isolated"
  ${Else}
    !ifdef PRIOR_FIXTURE
      ; The old binary is only a rollback fixture. Never install it globally
      ; or in a real user's application directory, even by double clicking.
      SetErrorLevel 3
      Abort
    !endif
    IfFileExists "$EXEDIR\sdbp.setup-test" 0 +3
      SetErrorLevel 3
      Abort
  ${EndIf}
  !insertmacro EnterInstaller
  ClearErrors
  ${GetOptions} $Params "/ROLLBACK" $0
  ${IfNot} ${Errors}
    StrCpy $Restore 1
    MessageBox MB_ICONQUESTION|MB_YESNO|MB_DEFBUTTON2 "将恢复上一版本程序。新版本创建的记录仍留在原生目录中，旧程序可能无法读取。确认回退？" /SD IDYES IDYES +3
      SetErrorLevel 4
      Abort
  ${EndIf}
FunctionEnd

# Replace one fully written file on this volume. A sharing violation never
# removes the executable that is currently installed.
!macro Publish source target
  System::Call 'kernel32::MoveFileExW(w "${source}", w "${target}", i 9)i.r0'
  StrCmp $0 0 failed
!macroend
Section "SearchDBPad Native"
  StrCpy $INSTDIR $HomePath
  StrCpy $Prior ""
  StrCpy $Active ""
  ${If} ${FileExists} "$INSTDIR\*.*"
    ReadINIStr $0 "${META}" "Application" "Product"
    ReadINIStr $1 "${META}" "Application" "Scope"
    ${If} $0 != "${PRODUCT}"
    ${OrIf} $1 != $Scope
      !insertmacro StopInstall "目标目录不属于此安装程序，未更改其中的文件。"
    ${EndIf}
    ReadINIStr $Active "${META}" "Application" "Version"
    ReadINIStr $Prior "${META}" "Application" "Previous"
  ${EndIf}
  !insertmacro CheckShortcut
  !insertmacro CheckRegistration
  ${If} $ShortcutState == "foreign"
  ${OrIf} $RegistrationState == "foreign"
    Goto conflict
  ${EndIf}
  ${If} $Prior == ""
    IfFileExists "$INSTDIR\prior.exe" conflict
  ${EndIf}
  IfFileExists "$INSTDIR\native.pending" busy
  IfFileExists "$INSTDIR\remove.pending" busy
  IfFileExists "$INSTDIR\prior.pending" busy
  # A running client or an exclusive lock must not replace the retained backup.
  IfFileExists "$INSTDIR\${BIN}" 0 ready
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${BIN}",i 0x80010000,i 0,p 0,i 3,i 0,p 0)p.r0'
  StrCmp $0 -1 locked
  System::Call 'kernel32::CloseHandle(p r0)'
  ready:
  ${If} $Restore = 1
    StrCmp $Prior "" unavailable
    IfFileExists "$INSTDIR\prior.exe" 0 unavailable
    !insertmacro Publish "$INSTDIR\prior.exe" "$INSTDIR\${BIN}"
    StrCpy $Active $Prior
    StrCpy $Prior ""
    Goto registration
  ${EndIf}
  ClearErrors
  SetOutPath "$INSTDIR"
  IfErrors failed
  SetOverwrite off
  File "/oname=native.pending" "${PAYLOAD}"
  IfErrors failed
  WriteUninstaller "$INSTDIR\remove.pending"
  IfErrors failed
  ${If} $Active != ""
  ${AndIf} $Active != "${VERSION}"
  ${AndIf} ${FileExists} "$INSTDIR\${BIN}"
    System::Call 'kernel32::CopyFileW(w "$INSTDIR\${BIN}",w "$INSTDIR\prior.pending",i 1)i.r0'
    StrCmp $0 0 failed
    !insertmacro Publish "$INSTDIR\prior.pending" "$INSTDIR\prior.exe"
    StrCpy $Prior $Active
  ${EndIf}
  !insertmacro Publish "$INSTDIR\remove.pending" "$INSTDIR\Uninstall.exe"
  !insertmacro Publish "$INSTDIR\native.pending" "$INSTDIR\${BIN}"
  StrCpy $Active "${VERSION}"
  registration:
  ClearErrors
  WriteINIStr "${META}" "Application" "Product" "${PRODUCT}"
  WriteINIStr "${META}" "Application" "Scope" "$Scope"
  WriteINIStr "${META}" "Application" "Version" "$Active"
  WriteINIStr "${META}" "Application" "Previous" "$Prior"
  IfErrors failed
  !insertmacro RegisterApplication
  SetErrorLevel 0
  Goto done
  conflict:
    !insertmacro StopInstall "存在其他程序或用户创建的同名快捷方式、卸载信息或保留文件。请检查目标后重试。"
  unavailable:
    !insertmacro StopInstall "没有可回退的版本。请使用上个版本的独立安装包。"
  locked:
    !insertmacro StopInstall "已安装的程序正在使用中，请关闭后重试。"
  busy:
    !insertmacro StopInstall "安装目录有未完成的安装文件，请先检查目录。"
  failed:
    Delete "$INSTDIR\native.pending"
    Delete "$INSTDIR\remove.pending"
    Delete "$INSTDIR\prior.pending"
    !insertmacro StopInstall "无法完成安装。请关闭正在运行的原生客户端，并检查目录权限与剩余空间。"
  done:
SectionEnd

Function un.onInit
  SetShellVarContext current
  ReadINIStr $0 "${META}" "Application" "Product"
  ReadINIStr $Scope "${META}" "Application" "Scope"
  StrCmp $0 "${PRODUCT}" 0 refused
  ${If} $Scope == "isolated"
    IfFileExists "$INSTDIR\..\sdbp.setup-test" accepted refused
  ${ElseIf} $Scope == "user"
    StrCmp $INSTDIR "${HERE}" accepted refused
  ${EndIf}
  refused:
    !insertmacro StopInstall "安装目录身份不符，已停止卸载。"
  accepted:
    !insertmacro EnterInstaller
FunctionEnd

Section "Uninstall"
  !insertmacro CheckShortcut
  !insertmacro CheckRegistration
  ReadINIStr $Prior "${META}" "Application" "Previous"
  ClearErrors
  Delete "$INSTDIR\${BIN}"
  IfErrors blocked
  ${If} $Prior != ""
    Delete "$INSTDIR\prior.exe"
    IfFileExists "$INSTDIR\prior.exe" blocked
  ${EndIf}
  !insertmacro UnregisterApplication
  Delete "${META}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  SetErrorLevel 0
  Goto done
  blocked:
    !insertmacro StopInstall "客户端可能仍在使用中，请关闭后重试。"
  done:
SectionEnd
