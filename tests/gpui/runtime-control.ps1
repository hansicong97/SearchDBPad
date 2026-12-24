#requires -Version 7.0
# Build one small Win32 program with no resources, application code or image
# decoder. Compare fresh processes with no window, hidden and visible windows.
[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
if(!$IsWindows -or ![Environment]::Is64BitProcess){throw 'Use Windows x64'}
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work=(New-Item -ItemType Directory -Path "$root\.orca\gpui-rc2\control-$([guid]::NewGuid().ToString('N'))").FullName
$tools="$root\.orca\phase2-tauri\w64devkit\bin"
$compiler="$tools\gcc.exe"
$prog="$work\blank.exe"
$source="$work\blank.c"
@'
#define UNICODE
#define COBJMACROS
#include <windows.h>
#include <imm.h>
#include <initguid.h>
#include <d3d11.h>
#include <dwrite.h>
#include <string.h>

int WINAPI WinMain(HINSTANCE app, HINSTANCE old, char *args, int show) {
    (void)old;
    (void)show;
    if (strcmp(args, "process") == 0) {
        Sleep(900);
        return 0;
    }
    if (strcmp(args, "graphics") == 0) {
        ID3D11Device *device = NULL;
        if (FAILED(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &device, NULL, NULL))) return 8;
        Sleep(900);
        ID3D11Device_Release(device);
        return 0;
    }
    if (strcmp(args, "fonts") == 0) {
        IUnknown *factory = NULL;
        if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, &factory))) return 9;
        Sleep(900);
        IUnknown_Release(factory);
        return 0;
    }
    int visible = strcmp(args, "visible") == 0;
    int ole = strcmp(args, "ole") == 0;
    int input = strcmp(args, "input") == 0;
    if (!visible && !ole && !input && strcmp(args, "hidden") != 0) return 1;
    if (ole && FAILED(OleInitialize(NULL))) return 10;
    WNDCLASSW cls = {0};
    cls.hInstance = app;
    cls.lpfnWndProc = DefWindowProcW;
    cls.lpszClassName = L"SearchDbPadBlankControl";
    cls.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    if (!RegisterClassW(&cls)) return 2;
    HWND h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, cls.lpszClassName,
        L"SearchDBPad - Win32 check", WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT,
        340, 130, NULL, NULL, app, NULL);
    if (!h) return 3;
    if (input) {
        HWND edit = CreateWindowExW(0, L"EDIT", L"", WS_CHILD, 0, 0, 80, 24, h, NULL, app, NULL);
        if (!edit) return 11;
        HIMC context = ImmGetContext(edit);
        if (!context || !ImmReleaseContext(edit, context)) return 12;
    }
    if (visible) {
        ShowWindow(h, SW_SHOWNOACTIVATE);
        UpdateWindow(h);
    }
    if (!!IsWindowVisible(h) != visible) return 4;
    if (!SetTimer(h, 1, 900, NULL)) return 5;
    MSG msg;
    while (GetMessageW(&msg, h, 0, 0) > 0) {
        if (msg.message == WM_TIMER) {
            KillTimer(h, 1);
            if (!DestroyWindow(h)) return 6;
            if (ole) OleUninitialize();
            return 0;
        }
        DispatchMessageW(&msg);
    }
    return 7;
}
'@ | Set-Content -LiteralPath $source -Encoding ascii
& $compiler -std=c11 -O2 -Wall -Wextra -Werror -mwindows $source -o $prog -ld3d11 -ldwrite -lole32 -limm32
if($LASTEXITCODE){throw 'Cannot build the Win32 control'}
$imports=@(& "$tools\objdump.exe" -p $prog | ForEach-Object {
  if($_ -match 'DLL Name:\s+([\w.-]+\.dll)\s*$'){$Matches[1].ToLowerInvariant()}
} | Sort-Object -Unique)
if($LASTEXITCODE -or !$imports.Count -or 'user32.dll' -notin $imports -or
    ($imports | Where-Object {$_ -notin 'kernel32.dll','msvcrt.dll','user32.dll','ole32.dll','imm32.dll','d3d11.dll','dwrite.dll'})){
  throw 'Unexpected Win32 control import'
}
function Invoke-SearchWin32Control([string]$Mode,[int]$Trial){
  $profile=(New-Item -ItemType Directory -Path "$work\$Trial-$Mode").FullName
  $info=[Diagnostics.ProcessStartInfo]::new($prog)
  $info.Arguments=$Mode
  $info.UseShellExecute=$false
  $info.RedirectStandardError=$true
  $info.WorkingDirectory=$profile
  $info.Environment.Clear()
  $os=[Environment]::GetFolderPath('Windows')
  $info.Environment['SystemRoot']=$info.Environment['WINDIR']=$os
  $info.Environment['SystemDrive']=[IO.Path]::GetPathRoot($os).TrimEnd('\')
  $info.Environment['PATH']="$os\System32;$os"
  $info.Environment['USERPROFILE']=$profile
  foreach($name in 'APPDATA','LOCALAPPDATA','TEMP','ProgramData'){
    $info.Environment[$name]=(New-Item -ItemType Directory -Path "$profile\$name").FullName
  }
  $info.Environment['TMP']=$info.Environment['TEMP']
  $info.Environment['ALLUSERSPROFILE']=$info.Environment['ProgramData']
  $child=[Diagnostics.Process]::Start($info)
  try {
    $read=$child.StandardError.ReadToEndAsync()
    if(!$child.WaitForExit(9000) -or $child.ExitCode){throw "Control $mode did not finish correctly ($($child.ExitCode))"}
    $diagnostics=$read.GetAwaiter().GetResult() -split '\r?\n' | Where-Object {$_}
    $count=@($diagnostics |Where-Object {$_ -ceq 'libpng warning: iCCP: known incorrect sRGB profile'}).Count
    $other=@($diagnostics).Count-$count
    if(!$diagnostics){$other=0}
    Write-Host "PASS $Trial $Mode ($count PNG warnings and $other other lines)"
    [ordered]@{trial=$Trial;mode=$Mode;pngWarnings=$count;others=$other;exit=$child.ExitCode}
  }finally{
    if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(3000)}
    $child.Dispose()
  }
}
$samples=@(
  foreach($mode in 'process','hidden','visible','ole','input','fonts','graphics'){Invoke-SearchWin32Control $mode 1}
  foreach($mode in 'graphics','fonts','input','ole','visible','hidden','process'){Invoke-SearchWin32Control $mode 2}
)
$results=[ordered]@{
  control=(Get-FileHash -LiteralPath $PSCommandPath).Hash.ToLowerInvariant()
  program=(Get-FileHash -LiteralPath $prog).Hash.ToLowerInvariant()
  imports=$imports
  windows=[Environment]::OSVersion.Version.ToString()
  samples=$samples
}
$results|ConvertTo-Json -Depth 5|Set-Content -LiteralPath "$work\result.json" -Encoding utf8
Write-Host "Saved $work\result.json"
