[CmdletBinding()]
param(
    [ValidatePattern('^[A-Za-z0-9.-]{3,50}$')]
    [string]$IdentityName = 'NortheasternSoftwareServi.A1152MousePerformance',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$app = Get-Content -LiteralPath (Join-Path $root 'src-tauri\tauri.conf.json') -Raw -Encoding UTF8 | ConvertFrom-Json
if ($app.version -notmatch '^\d+\.\d+\.\d+$') { throw 'A Store release requires a numeric major.minor.patch version.' }
$version = "$($app.version).0"
$release = Join-Path $root 'src-tauri\target\release'
$exe = Join-Path $release 'a1152-performance.exe'
$output = Join-Path $release 'bundle\msix'
$filename = "A1152MousePerformance_${version}_x64.msix"
$sdk = Get-ChildItem -LiteralPath "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Directory |
    Where-Object { $_.Name -match '^10\.0\.\d+\.0$' -and
        (Test-Path (Join-Path $_.FullName 'x64\makeappx.exe')) -and
        (Test-Path (Join-Path $_.FullName 'x64\makepri.exe')) } |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (!$sdk) { throw 'Install a Windows 10 or 11 SDK with MakeAppx and MakePri.' }
$makeAppx = Join-Path $sdk.FullName 'x64\makeappx.exe'
$makePri = Join-Path $sdk.FullName 'x64\makepri.exe'

function Write-Logos($assets) {
    Add-Type -AssemblyName System.Drawing
    $icon = [Drawing.Image]::FromFile((Join-Path $root 'src-tauri\icons\128x128@2x.png'))
    $sizes = @{
        'StoreLogo' = 50; 'Square44x44Logo' = 44; 'Square150x150Logo' = 150
        'Square310x310Logo' = 310; 'Wide310x150Logo' = 150
    }
    try {
        foreach ($name in $sizes.Keys) {
            $size = $sizes[$name]
            $width = if ($name -eq 'Wide310x150Logo') { 310 } else { $size }
            $bitmap = [Drawing.Bitmap]::new($width, $size)
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.Clear([Drawing.ColorTranslator]::FromHtml('#18191F'))
                $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
                $graphics.DrawImage($icon, [int](($width - $size) / 2), 0, $size, $size)
                $bitmap.Save((Join-Path $assets "$name.png"), [Drawing.Imaging.ImageFormat]::Png)
            } finally {
                $graphics.Dispose()
                $bitmap.Dispose()
            }
        }
    } finally { $icon.Dispose() }
}

if (!$SkipBuild) {
    Push-Location $root
    try {
        & npm.cmd run build -- --no-bundle
        if ($LASTEXITCODE) { throw "Tauri build failed ($LASTEXITCODE)" }
    } finally { Pop-Location }
}

$info = (Get-Item -LiteralPath $exe).VersionInfo
if ($info.ProductName -cne $app.productName -or $info.ProductVersion -notin @($app.version, $version)) {
    throw "Expected $($app.productName) $version, found $($info.ProductName) $($info.ProductVersion). Rebuild before packaging."
}
# The MSIX architecture must match the release executable, including with -SkipBuild.
$stream = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
try {
    $stream.BaseStream.Position = 0x3c
    $stream.BaseStream.Position = $stream.ReadUInt32()
    if ($stream.ReadUInt32() -ne 0x4550 -or $stream.ReadUInt16() -ne 0x8664) {
        throw 'The Store package requires an x64 Windows executable.'
    }
} finally { $stream.Dispose() }

$work = Join-Path $output ([guid]::NewGuid().ToString('N'))
$stage = Join-Path $work 'staging'
$manifestPath = Join-Path $stage 'AppxManifest.xml'
$priConfig = Join-Path $work 'priconfig.xml'
$package = Join-Path $work $filename
$validation = Join-Path $work 'validation'
New-Item -ItemType Directory -Path (Join-Path $stage 'Assets') -Force | Out-Null
try {
    Copy-Item -LiteralPath $exe -Destination $stage
    Write-Logos (Join-Path $stage 'Assets')
    $template = Get-Content -LiteralPath (Join-Path $root 'package\msix\AppxManifest.xml') -Raw -Encoding UTF8
    $manifest = $template.Replace('__IDENTITY_NAME__', $IdentityName).Replace('__VERSION__', $version)
    Set-Content -LiteralPath $manifestPath -Value $manifest -Encoding UTF8

    & $makePri createconfig /cf $priConfig /dq en-US
    if ($LASTEXITCODE) { throw "MakePri createconfig failed ($LASTEXITCODE)" }
    & $makePri new /pr $stage /cf $priConfig /mn $manifestPath /of (Join-Path $stage 'resources.pri') /o
    if ($LASTEXITCODE) { throw "MakePri new failed ($LASTEXITCODE)" }
    & $makeAppx pack /d $stage /p $package /o
    if ($LASTEXITCODE) { throw "MakeAppx pack failed ($LASTEXITCODE)" }
    & $makeAppx unpack /p $package /d $validation
    if ($LASTEXITCODE) { throw "MakeAppx unpack failed ($LASTEXITCODE)" }

    $xml = [xml](Get-Content -LiteralPath (Join-Path $validation 'AppxManifest.xml') -Raw -Encoding UTF8)
    $identity = $xml.Package.Identity
    $application = $xml.Package.Applications.Application
    if ($identity.Name -cne $IdentityName -or $identity.Version -ne $version -or $identity.ProcessorArchitecture -ne 'x64' -or
        $xml.Package.Properties.DisplayName -cne $app.productName -or $application.VisualElements.DisplayName -cne $app.productName -or
        $xml.Package.Properties.PublisherDisplayName -cne $app.bundle.publisher) {
        throw 'The unpacked Store identity or product details do not match the release.'
    }
    foreach ($file in @($application.Executable, 'resources.pri', $xml.Package.Properties.Logo,
            $application.VisualElements.Square44x44Logo, $application.VisualElements.Square150x150Logo,
            $application.VisualElements.DefaultTile.Wide310x150Logo, $application.VisualElements.DefaultTile.Square310x310Logo)) {
        if (!(Get-Item -LiteralPath (Join-Path $validation $file)).Length) { throw "Empty package file: $file" }
    }
    if (Test-Path -LiteralPath (Join-Path $validation 'AppxSignature.p7x')) { throw 'Expected an unsigned package.' }
    $destination = Join-Path $output $filename
    Move-Item -LiteralPath $package -Destination $destination -Force
    Write-Host "Validated unsigned package: $destination"
    Write-Host "Confirm Partner Center identity: $IdentityName / $($identity.Publisher)"
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
