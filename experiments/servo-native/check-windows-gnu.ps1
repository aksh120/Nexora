param([switch]$PrepareOnly)
$ErrorActionPreference="Stop"
# Windows GNU only. Work on copies so the locked sources and Cargo registry stay intact.
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
Push-Location -LiteralPath $root
try {
if (!(Test-Path "$root\target\native-toolchain\mingw64\bin\g++.exe")) {throw "Set up the portable MinGW toolchain first."}
$env:PATH="$root\target\native-toolchain\mingw64\bin;$env:PATH"
$env:LIBCLANG_PATH="$root\target\native-toolchain\mingw64\bin"
if (Test-Path "$env:LOCALAPPDATA\Programs\Python\Python312\python.exe") { $env:PYTHON3="$env:LOCALAPPDATA\Programs\Python\Python312\python.exe" }
$env:CARGO_TARGET_DIR="$root\experiments\servo-native\target"
$dir="$root\target\servo-source-$([guid]::NewGuid())"
New-Item -ItemType Directory -Force -Path "$dir\src" | Out-Null
Copy-Item experiments/servo-native/Cargo.* $dir
Copy-Item experiments/servo-native/src/main.rs "$dir\src"
$meta = cargo metadata --filter-platform x86_64-pc-windows-gnu --format-version 1 --offline --locked --manifest-path experiments/servo-native/Cargo.toml | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Fetch the locked native probe dependencies first." }
$pkg = $meta.packages | Where-Object { $_.name -eq 'glslopt' -and $_.version -eq '0.1.14' }
$src = Get-Item -LiteralPath (Split-Path $pkg.manifest_path)
if (!(Test-Path "$dir\glslopt")) { Copy-Item $src.FullName "$dir\glslopt" -Recurse }
$file="$dir\glslopt\glsl-optimizer\src\compiler\glsl\ir_print_glsl_visitor.cpp"
$cpp=[IO.File]::ReadAllText("$($src.FullName)\glsl-optimizer\src\compiler\glsl\ir_print_glsl_visitor.cpp")
if (!$cpp.Contains('(long)entry->data')) {throw 'Unexpected glslopt input'}
[IO.File]::WriteAllText($file,('#include <stdint.h>' + [Environment]::NewLine + $cpp.Replace('long id =','uintptr_t id =').Replace('(long)entry->data','reinterpret_cast<uintptr_t>(entry->data)')))
# MinGW has compiler intrinsics, but does not provide libc ffs for WebRender.
$bits="$dir\glslopt\glsl-optimizer\src\util\bitscan.h"
$header=[IO.File]::ReadAllText($bits)
if (!$header.Contains('#ifdef HAVE___BUILTIN_FFS')) {throw "Unexpected bitscan header"}
[IO.File]::WriteAllText($bits,("#define HAVE___BUILTIN_FFS 1`n#define HAVE___BUILTIN_FFSLL 1`n" + $header))
Add-Content -Path "$dir\Cargo.toml" -Value '[patch.crates-io]'
Add-Content -Path "$dir\Cargo.toml" -Value 'glslopt = { path = "glslopt" }'
Write-Host "Temporary probe manifest: $dir\Cargo.toml"
if ($PrepareOnly) { return }
$ErrorActionPreference="Continue"
cargo check -j 2 --offline --manifest-path "$dir\Cargo.toml"
$code=$LASTEXITCODE

if ($code) { throw "Native probe check failed ($code)" }
} finally { Pop-Location }
