# Dot source before cargo build when fxc.exe isn't available.
param([string]$Destination = "$PSScriptRoot\..\..\.orca\gpui\shaders", [switch]$ReuseIdentical)
$ErrorActionPreference = 'Stop'
$renderer = Get-Item "$env:CARGO_HOME\registry\src\*\gpui_renderer_d3d11-0.3.0\src\shaders.hlsl"
if (@($renderer).Count -ne 1) { throw 'Fetch the locked Windows dependencies into one Cargo registry first' }
$folder = New-Item -ItemType Directory -Path $Destination -Force
if (-not ('WorkbenchShader' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class WorkbenchShader {
    [DllImport("d3dcompiler_47.dll", CharSet=CharSet.Ansi, ExactSpelling=true)]
    static extern int D3DCompile(byte[] data, UIntPtr length, string name, IntPtr macros,
        IntPtr include, string entry, string profile, uint flags, uint fx, out IntPtr code, out IntPtr errors);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate IntPtr GetPointer(IntPtr blob);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate UIntPtr GetSize(IntPtr blob);
    static byte[] Bytes(IntPtr blob) {
        var table = Marshal.ReadIntPtr(blob);
        var data = Marshal.GetDelegateForFunctionPointer<GetPointer>(Marshal.ReadIntPtr(table,3*IntPtr.Size))(blob);
        var size = Marshal.GetDelegateForFunctionPointer<GetSize>(Marshal.ReadIntPtr(table,4*IntPtr.Size))(blob);
        byte[] result = new byte[checked((int)size)];
        Marshal.Copy(data, result, 0, result.Length);
        return result;
    }
    public static byte[] Compile(byte[] source,string entry,string profile) {
        IntPtr code, errors;
        var hr = D3DCompile(source, (UIntPtr)source.Length, "shaders.hlsl", IntPtr.Zero,
            IntPtr.Zero, entry, profile, 1u<<15, 0, out code, out errors);
        try {
            if(hr < 0 && errors != IntPtr.Zero) throw new Exception(System.Text.Encoding.UTF8.GetString(Bytes(errors)));
            Marshal.ThrowExceptionForHR(hr);
            return Bytes(code);
        } finally {
            if(errors!=IntPtr.Zero) Marshal.Release(errors);
            if(code!=IntPtr.Zero) Marshal.Release(code);
        }
    }
}
'@
}
$bytes = [IO.File]::ReadAllBytes($renderer.FullName)
foreach ($part in 'quad','opaque_quad','shadow','path_tile','underline','monochrome_sprite','subpixel_sprite','polychrome_sprite') {
    foreach ($stage in 'vs','ps') {
        $entry = $part + $(if ($stage -eq 'vs') { '_vertex' } else { '_fragment' })
        $code = [WorkbenchShader]::Compile($bytes,$entry,$stage+'_4_1')
        if ([Text.Encoding]::ASCII.GetString($code,0,4) -ne 'DXBC') { throw "Missing bytecode for $entry" }
        $shaderPath = Join-Path $folder.FullName ($part+'_'+$stage+'.cso')
        # Cargo watches shader mtimes. Preserve them for byte-identical output.
        if ($ReuseIdentical -and [IO.File]::Exists($shaderPath) -and
            [Linq.Enumerable]::SequenceEqual([IO.File]::ReadAllBytes($shaderPath),[byte[]]$code)) { continue }
        [IO.File]::WriteAllBytes($shaderPath, $code)
    }
}
$env:GPUI_SHADERS_DIR = $folder.FullName
Write-Host "Compiled 16 DXBC shaders in $env:GPUI_SHADERS_DIR"
