# Keep the package entry, uninstall record and user files independent. The
# isolated mode exercises actual shell link creation under the test sentinel,
# and records the uninstall fields in an INI instead of touching the registry.
!include Win\COM.nsh
Var MenuPath
Var ShortcutState
Var RegistrationState
!define LOCAL_REG "$INSTDIR\..\sandbox-registration.ini"

# An existing link only belongs to us if the raw target, empty arguments and
# product comment agree. Read the link without opening its target or resolving
# a missing file. An unreadable or edited link is treated as unrelated.
!macro CheckShortcut
  StrCpy $ShortcutState "absent"
  ${If} $Scope == "isolated"
    StrCpy $MenuPath "$INSTDIR\..\${APP}.lnk"
  ${Else}
    StrCpy $MenuPath "$SMPROGRAMS\${APP}.lnk"
  ${EndIf}
  ${If} ${FileExists} "$MenuPath"
    StrCpy $ShortcutState "foreign"
    StrCpy $0 0
    !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
    ${If} $0 P<> 0
      StrCpy $1 0
      ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
      ${If} $1 P<> 0
        ${IPersistFile::Load} $1 '("$MenuPath",0).r2'
        ${If} $2 = 0
          ${IShellLink::GetPath} $0 '(.r3,${NSIS_MAX_STRLEN},0,4).r4'
          ${IShellLink::GetArguments} $0 '(.r5,${NSIS_MAX_STRLEN}).r6'
          ${IShellLink::GetDescription} $0 '(.r7,${NSIS_MAX_STRLEN}).r8'
          ${If} $4 = 0
          ${AndIf} $6 = 0
          ${AndIf} $8 = 0
          ${AndIf} $3 == "$INSTDIR\${BIN}"
          ${AndIf} $5 == ""
          ${AndIf} $7 == "${APP}"
            StrCpy $ShortcutState "owned"
          ${EndIf}
        ${EndIf}
        ${IUnknown::Release} $1 ""
      ${EndIf}
      ${IUnknown::Release} $0 ""
    ${EndIf}
  ${EndIf}
!macroend

!macro CheckRegistration
  StrCpy $RegistrationState "absent"
  ${If} $Scope == "isolated"
    ${If} ${FileExists} "${LOCAL_REG}"
      StrCpy $RegistrationState "foreign"
      ReadINIStr $0 "${LOCAL_REG}" "Native" "InstallLocation"
      ReadINIStr $1 "${LOCAL_REG}" "Native" "Product"
    ${EndIf}
  ${Else}
    ClearErrors
    EnumRegValue $2 HKCU "${REG}" 0
    ${If} ${Errors}
      ClearErrors
      EnumRegKey $2 HKCU "${REG}" 0
    ${EndIf}
    ${IfNot} ${Errors}
      StrCpy $RegistrationState "foreign"
      ReadRegStr $0 HKCU "${REG}" "InstallLocation"
      ReadRegStr $1 HKCU "${REG}" "Product"
    ${EndIf}
  ${EndIf}
  ${If} $RegistrationState == "foreign"
  ${AndIf} $0 == "$INSTDIR"
  ${AndIf} $1 == "${PRODUCT}"
    StrCpy $RegistrationState "owned"
  ${EndIf}
  ClearErrors
!macroend

!macro WriteEntry name value
  ${If} $Scope == "user"
    WriteRegStr HKCU "${REG}" "${name}" '${value}'
  ${Else}
    WriteINIStr "${LOCAL_REG}" "Native" "${name}" '${value}'
  ${EndIf}
!macroend

!macro RegisterApplication
  !insertmacro CheckShortcut
  !insertmacro CheckRegistration
  ${If} $ShortcutState == "foreign"
  ${OrIf} $RegistrationState == "foreign"
    Goto conflict
  ${EndIf}
  ${If} $ShortcutState == "absent"
    InitPluginsDir
    SetOutPath "$INSTDIR"
    CreateShortCut "$PLUGINSDIR\owned.lnk" "$INSTDIR\${BIN}" "" "" 0 SW_SHOWNORMAL "" "${APP}"
    IfErrors failed
    # Refuse to overwrite a file created between the checks and publication.
    System::Call 'kernel32::CopyFileW(w "$PLUGINSDIR\owned.lnk",w "$MenuPath",i 1)i.r0'
    StrCmp $0 0 failed
  ${EndIf}
  ${If} $Scope == "isolated"
  ${AndIf} $RegistrationState == "absent"
    # WritePrivateProfileString otherwise creates an ANSI INI, losing any
    # character outside the current code page. Reserve our own file and
    # start with the UTF-16LE BOM before the first key is written.
    System::Call 'kernel32::CreateFileW(w "${LOCAL_REG}",i 0x40000000,i 0,p 0,i 1,i 0x80,p 0)p.r0'
    StrCmp $0 -1 failed
    FileWriteWord $0 65279
    FileClose $0
    IfErrors failed
  ${EndIf}
  !insertmacro WriteEntry "Product" "${PRODUCT}"
  !insertmacro WriteEntry "InstallLocation" "$INSTDIR"
  !insertmacro WriteEntry "DisplayName" "${APP}"
  !insertmacro WriteEntry "DisplayVersion" "$Active"
  !insertmacro WriteEntry "DisplayIcon" "$INSTDIR\${BIN}"
  !insertmacro WriteEntry "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  ${If} $Scope == "user"
    WriteRegDWORD HKCU "${REG}" "NoModify" 1
    WriteRegDWORD HKCU "${REG}" "NoRepair" 1
  ${Else}
    WriteINIStr "${LOCAL_REG}" "Native" "NoModify" "1"
    WriteINIStr "${LOCAL_REG}" "Native" "NoRepair" "1"
  ${EndIf}
  IfErrors failed
!macroend

!macro RemoveEntry name
  ${If} $Scope == "user"
    DeleteRegValue HKCU "${REG}" "${name}"
  ${Else}
    DeleteINIStr "${LOCAL_REG}" "Native" "${name}"
  ${EndIf}
!macroend

!macro UnregisterApplication
  ${If} $ShortcutState == "owned"
    Delete "$MenuPath"
    IfFileExists "$MenuPath" blocked
  ${EndIf}
  ${If} $RegistrationState == "owned"
    !insertmacro RemoveEntry "DisplayName"
    !insertmacro RemoveEntry "DisplayVersion"
    !insertmacro RemoveEntry "DisplayIcon"
    !insertmacro RemoveEntry "UninstallString"
    !insertmacro RemoveEntry "NoModify"
    !insertmacro RemoveEntry "NoRepair"
    !insertmacro RemoveEntry "InstallLocation"
    !insertmacro RemoveEntry "Product"
    ${If} $Scope == "user"
      DeleteRegKey /ifempty HKCU "${REG}"
    ${Else}
      Delete "${LOCAL_REG}"
    ${EndIf}
  ${EndIf}
  ClearErrors
!macroend
