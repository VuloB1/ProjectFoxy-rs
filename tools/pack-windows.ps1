param(
    [string]$Version = "0.1.0",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path $vswhere)) { throw "cl.exe is not on the PATH and Visual Studio was not found." }
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $bat = Join-Path $vs "VC\Auxiliary\Build\vcvars64.bat"
    cmd /c "`"$bat`" >nul 2>nul && set" | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { Set-Item -Path "env:$($Matches[1])" -Value $Matches[2] }
    }
}

$installed = Join-Path $root "vcpkg_installed"
$vcpkgBin = Join-Path $installed "x64-windows\bin"
if (-not (Test-Path (Join-Path $vcpkgBin "vips-42.dll"))) { throw "Faltan las dependencias nativas: ejecuta 'vcpkg install --triplet x64-windows' en $root" }
$env:FOXY_VERSION = $Version
if (-not $SkipBuild) {
    # Windows PowerShell turns redirected stderr into errors.
    $ErrorActionPreference = "Continue"
    cargo build -p foxy-app --release
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE) { throw "cargo build failed" }
}

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
$exe = Join-Path $target "release\ProjectFoxy.exe"
if (-not (Test-Path $exe)) { throw "No esta $exe" }

$dist = Join-Path $root "dist"
$app = Join-Path $dist "ProjectFoxy"
if (Test-Path $app) { Remove-Item $app -Recurse -Force }
New-Item -ItemType Directory -Force $app | Out-Null
Copy-Item $exe $app
Copy-Item (Join-Path $root "LICENCIAS.md") $app
Copy-Item (Join-Path $root "LICENSE") (Join-Path $app "LICENSE.txt")
Copy-Item (Join-Path $root "assets\lensfun") (Join-Path $app "lensfun") -Recurse
Copy-Item (Join-Path $root "assets\festive") (Join-Path $app "festive") -Recurse

$meta = Get-ChildItem -Path (Join-Path $target "release\build") -Recurse -Filter foxy_meta.dll -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $meta) { throw "No esta foxy_meta.dll" }
Copy-Item $meta.FullName $app

$crt = Get-ChildItem (Join-Path $env:VCToolsRedistDir "x64") -Directory -Filter "Microsoft.VC*.CRT" | Select-Object -First 1
if (-not $crt) { throw "No se encontro el runtime de Visual C++ en $env:VCToolsRedistDir" }
$queue = New-Object System.Collections.Queue
foreach ($dll in "vips-42.dll", "heif.dll", "raw_r.dll", "libwebp.dll") { $queue.Enqueue($dll) }
$scan = New-Object System.Collections.Queue
$scan.Enqueue($exe); $scan.Enqueue($meta.FullName)
while ($queue.Count -or $scan.Count) {
    while ($queue.Count) {
        $dll = $queue.Dequeue()
        $dest = Join-Path $app $dll
        if (Test-Path $dest) { continue }
        $src = @((Join-Path $vcpkgBin $dll), (Join-Path $crt.FullName $dll)) | Where-Object { Test-Path $_ } | Select-Object -First 1
        if ($src) { Copy-Item $src $dest; $scan.Enqueue($dest) }
    }
    while ($scan.Count) {
        dumpbin /nologo /dependents $scan.Dequeue() | ForEach-Object { if ($_ -match '^\s+(\S+\.dll)\s*$') { $queue.Enqueue($Matches[1]) } }
    }
}
if (-not (Test-Path (Join-Path $app "exiv2.dll"))) { throw "Faltan las DLL de vcpkg en $app" }
if (Test-Path (Join-Path $app "libx265.dll")) { throw "libx265.dll no debe ir en el paquete (ver LICENCIAS.md)." }

$rule = "=" * 78
$notices = New-Object System.Text.StringBuilder
$baseline = (Get-Content (Join-Path $root "vcpkg.json") -Raw | ConvertFrom-Json).'builtin-baseline'
[void]$notices.AppendLine("Foxy Viewer RS - third-party software notices`n")
[void]$notices.AppendLine("The native libraries below are separate DLLs built with vcpkg. Their source code and build recipes are at https://github.com/microsoft/vcpkg/tree/$baseline/ports`nLibRaw is used under the LGPL-2.1.`n")
foreach ($list in Get-ChildItem (Join-Path $installed "vcpkg\info") -Filter "*_x64-windows.list") {
    $port, $ver = $list.BaseName -split "_"
    $file = Join-Path $installed "x64-windows\share\$port\copyright"
    if ($port -like "vcpkg-*" -or $port -eq "gettext" -or -not (Test-Path $file)) { continue }
    [void]$notices.AppendLine("$rule`n$port $ver`n$rule")
    [void]$notices.AppendLine([IO.File]::ReadAllText($file).TrimEnd() + "`n")
}
[void]$notices.AppendLine("$rule`nLensfun lens-correction database (lensfun/*.xml)`n$rule")
[void]$notices.AppendLine("(c) the Lensfun contributors, https://lensfun.github.io/ - CC BY-SA 3.0, https://creativecommons.org/licenses/by-sa/3.0/legalcode")

[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ErrorActionPreference = "Continue"
$json = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | Out-String
$ErrorActionPreference = "Stop"
if ($LASTEXITCODE) { throw "cargo metadata failed" }
$cargo = $json | ConvertFrom-Json
$packages = @{}; foreach ($p in $cargo.packages) { $packages[$p.id] = $p }
$nodes = @{}; foreach ($n in $cargo.resolve.nodes) { $nodes[$n.id] = $n }
$seen = @{}
$todo = New-Object System.Collections.Stack
$todo.Push(($cargo.packages | Where-Object name -eq "foxy-app").id)
while ($todo.Count) {
    $id = $todo.Pop()
    if ($seen.ContainsKey($id)) { continue }
    $seen[$id] = $true
    foreach ($d in $nodes[$id].deps) { if (@($d.dep_kinds | Where-Object { -not $_.kind }).Count) { $todo.Push($d.pkg) } }
}
# Identical licence texts are printed once, after the list of crates that use them.
$texts = [ordered]@{}
[void]$notices.AppendLine("`n$rule`nRust libraries`n$rule")
foreach ($p in $seen.Keys | ForEach-Object { $packages[$_] } | Where-Object source | Sort-Object name, version) {
    $refs = @()
    foreach ($f in Get-ChildItem -LiteralPath (Split-Path $p.manifest_path) -File | Where-Object Name -match '^(licen[cs]e|copying|notice|unlicense|copyright)') {
        $text = [IO.File]::ReadAllText($f.FullName).Trim()
        if (-not $texts.Contains($text)) { $texts[$text] = $texts.Count + 1 }
        $refs += "[$($texts[$text])]"
    }
    [void]$notices.AppendLine("$($p.name) $($p.version) - $($p.license) - $($p.authors -join ', ') $($p.repository) $($refs -join ' ')")
}
foreach ($e in $texts.GetEnumerator()) { [void]$notices.AppendLine("`n$rule`n[$($e.Value)]`n$rule`n$($e.Key)") }
[IO.File]::WriteAllText((Join-Path $app "THIRD_PARTY_NOTICES.txt"), $notices.ToString())

$stage = Join-Path $dist "portable-stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
Copy-Item $app (Join-Path $stage "ProjectFoxy") -Recurse
Copy-Item (Join-Path $root "installer\portable.txt") (Join-Path $stage "ProjectFoxy\portable.txt")
$zip = Join-Path $dist "ProjectFoxy-portable-$Version.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $stage "ProjectFoxy") -DestinationPath $zip -CompressionLevel Optimal
Remove-Item $stage -Recurse -Force
Write-Host "Portable: $zip"

$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    foreach ($guess in @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles}\Inno Setup 6\ISCC.exe",
        "${env:LOCALAPPDATA}\Programs\Inno Setup 6\ISCC.exe"
    )) {
        if (Test-Path $guess) { $iscc = $guess; break }
    }
}
if ($iscc) {
    & $iscc "/DAppVersion=$Version" (Join-Path $root "installer\ProjectFoxy.iss")
    if ($LASTEXITCODE) { throw "ISCC failed" }
} else {
    Write-Host "Inno Setup no esta instalado: queda el zip portable."
}

$sums = Get-ChildItem $dist -Recurse -Include "*-$Version.zip", "*-$Version.exe" | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
}
[IO.File]::WriteAllLines((Join-Path $dist "SHA256SUMS.txt"), [string[]]$sums)
