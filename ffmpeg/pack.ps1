# Compresses target\ffmpeg\ffmpeg.exe into assets\ffmpeg.lzms with Windows' own compression, and notes its SHA-256. PDM checks that before it runs it.
param([string]$Exe = "$PSScriptRoot\..\target\ffmpeg\ffmpeg.exe")
$ErrorActionPreference = 'Stop'; $assets = "$PSScriptRoot\..\assets"
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Lzms { [DllImport("cabinet.dll", SetLastError=true)] static extern bool CreateCompressor(uint a, IntPtr r, out IntPtr h); [DllImport("cabinet.dll", SetLastError=true)] static extern bool Compress(IntPtr h, byte[] u, UIntPtr n, byte[] c, UIntPtr m, out UIntPtr o); [DllImport("cabinet.dll")] static extern bool CloseCompressor(IntPtr h);
 public static byte[] Pack(byte[] d) { IntPtr h; if (!CreateCompressor(5, IntPtr.Zero, out h)) throw new Exception("compressor " + Marshal.GetLastWin32Error()); byte[] o = new byte[d.Length + 4096]; UIntPtr n; if (!Compress(h, d, (UIntPtr)d.Length, o, (UIntPtr)o.Length, out n)) throw new Exception("compress " + Marshal.GetLastWin32Error()); CloseCompressor(h); Array.Resize(ref o, (int)n); return o; } }
"@
$b = [IO.File]::ReadAllBytes((Resolve-Path $Exe)); $c = [Lzms]::Pack($b); [IO.File]::WriteAllBytes("$((Resolve-Path $assets).Path)\ffmpeg.lzms", $c); [IO.File]::WriteAllBytes("$((Resolve-Path $assets).Path)\ffmpeg.sha256", [Security.Cryptography.SHA256]::Create().ComputeHash($b)); "$($b.Length) bytes packed into $($c.Length)"
