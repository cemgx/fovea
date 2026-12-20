<#
.SYNOPSIS
    Idempotently downloads, SHA-256 verifies, and extracts pinned Fovea AI engines and permissively licensed models.

.DESCRIPTION
    Fetches official GitHub release archives for:
      - Video2X 6.4.0 (Windows amd64 CLI + bundled models) -> <TargetDir>\video2x\
      - upscayl-bin 20251207-174704 (Windows)               -> <TargetDir>\upscayl-bin\
      - Real-ESRGAN v0.2.5.0 BSD-3 ncnn models              -> <TargetDir>\models\

    Every downloaded archive is verified against its pinned SHA-256 digest before extraction.
    Re-running the script is safe and skips already-installed components unless -Force is specified.

.PARAMETER TargetDir
    Destination root directory for extracted engines and models. Defaults to C:\Tools.

.PARAMETER CacheDir
    Directory used to cache downloaded archives. Defaults to <TargetDir>\downloads.

.PARAMETER Force
    Re-verify and re-extract even if target binaries/models already exist with matching versions.

.PARAMETER CleanCache
    Delete cached zip archives after successful verification and extraction.

.PARAMETER AddToUserPath
    Idempotently append <TargetDir>\video2x and <TargetDir>\upscayl-bin to the current user's PATH.

.EXAMPLE
    .\scripts\fetch-engines.ps1
.EXAMPLE
    .\scripts\fetch-engines.ps1 -TargetDir "D:\fovea-sidecars" -CleanCache
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$TargetDir = 'C:\Tools',

    [string]$CacheDir = '',

    [switch]$Force,

    [switch]$CleanCache,

    [switch]$AddToUserPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Ensure TLS 1.2 for Windows PowerShell 5.1
try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
    # Ignore on platforms where SecurityProtocol is managed by the OS
}

Add-Type -AssemblyName System.IO.Compression.FileSystem

if ([string]::IsNullOrWhiteSpace($CacheDir)) {
    $CacheDir = Join-Path $TargetDir 'downloads'
}

# Pinned official GitHub releases (verified in Phase 0)
$Components = @(
    [ordered]@{
        Id           = 'video2x'
        Version      = '6.4.0'
        License      = 'AGPL-3.0 (Video2X) + upstream model licenses'
        ArchiveName  = 'video2x-windows-amd64.zip'
        Url          = 'https://github.com/k4yt3x/video2x/releases/download/6.4.0/video2x-windows-amd64.zip'
        Sha256       = '0337b6dcae2bad2fd13e43fbdb73ef728d2f6289f37cc3617e87ac3a1a5cf793'
        ExpectedSize = 196989277
        SubDir       = 'video2x'
        Sentinel     = 'video2x.exe'
        ExtractMode  = 'Full'
    },
    [ordered]@{
        Id           = 'upscayl-bin'
        Version      = '20251207-174704'
        License      = 'MIT / AGPL-3.0 (upscayl-ncnn)'
        ArchiveName  = 'upscayl-bin-20251207-174704-windows.zip'
        Url          = 'https://github.com/upscayl/upscayl-ncnn/releases/download/20251207-174704/upscayl-bin-20251207-174704-windows.zip'
        Sha256       = '1f0f65c5d2ade866555e2ac467d35952c35a47080a4060fe56a1ab028f67258a'
        ExpectedSize = 2421760
        SubDir       = 'upscayl-bin'
        Sentinel     = 'upscayl-bin.exe'
        ExtractMode  = 'FlattenFiles'
    },
    [ordered]@{
        Id             = 'realesrgan-models'
        Version        = 'v0.2.5.0-20220424'
        License        = 'BSD-3-Clause'
        ArchiveName    = 'realesrgan-ncnn-vulkan-20220424-windows.zip'
        Url            = 'https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-windows.zip'
        Sha256         = 'abc02804e17982a3be33675e4d471e91ea374e65b70167abc09e31acb412802d'
        ExpectedSize   = 45474481
        SubDir         = 'models'
        Sentinel       = 'realesrgan-x4plus.bin'
        ExtractMode    = 'AllowlistedModels'
        AllowedModels  = @(
            'realesrgan-x4plus.bin',
            'realesrgan-x4plus.param',
            'realesrgan-x4plus-anime.bin',
            'realesrgan-x4plus-anime.param',
            'realesr-animevideov3-x2.bin',
            'realesr-animevideov3-x2.param',
            'realesr-animevideov3-x3.bin',
            'realesr-animevideov3-x3.param',
            'realesr-animevideov3-x4.bin',
            'realesr-animevideov3-x4.param'
        )
    }
)

function Get-FileSha256Lower {
    param([Parameter(Mandatory = $true)][string]$Path)
    return (Get-FileHash -Path $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Test-ComponentInstalled {
    param(
        [hashtable]$Component,
        [string]$DestDir
    )
    $markerPath = Join-Path $DestDir '.fovea-component.json'
    $sentinelPath = Join-Path $DestDir $Component.Sentinel
    if (-not (Test-Path -LiteralPath $sentinelPath)) {
        return $false
    }
    if ($Component.ExtractMode -eq 'AllowlistedModels') {
        foreach ($f in $Component.AllowedModels) {
            if (-not (Test-Path -LiteralPath (Join-Path $DestDir $f))) {
                return $false
            }
        }
    }
    if (Test-Path -LiteralPath $markerPath) {
        try {
            $meta = Get-Content -LiteralPath $markerPath -Raw | ConvertFrom-Json
            if ($meta.id -eq $Component.Id -and
                $meta.version -eq $Component.Version -and
                $meta.sha256 -eq $Component.Sha256) {
                return $true
            }
            return $false
        } catch {
            return $false
        }
    }
    # Sentinel exists without marker (e.g. pre-existing manual install); verify via archive or re-mark if -Force
    return $false
}

function Invoke-VerifiedDownload {
    param(
        [hashtable]$Component,
        [string]$ArchivePath
    )

    if (Test-Path -LiteralPath $ArchivePath) {
        $existingHash = Get-FileSha256Lower -Path $ArchivePath
        if ($existingHash -eq $Component.Sha256) {
            Write-Host "  [cache] $($Component.ArchiveName) SHA-256 verified ($existingHash)"
            return
        }
        Write-Warning "  [cache] Hash mismatch on cached $($Component.ArchiveName) (got $existingHash); re-downloading."
        Remove-Item -LiteralPath $ArchivePath -Force
    }

    $partPath = "$ArchivePath.part"
    if (Test-Path -LiteralPath $partPath) {
        Remove-Item -LiteralPath $partPath -Force
    }

    Write-Host "  [download] $($Component.Url)"
    $curl = Get-Command curl.exe -ErrorAction SilentlyContinue
    if ($curl) {
        & $curl.Source -fL --retry 3 --retry-delay 2 -o $partPath $Component.Url
        if ($LASTEXITCODE -ne 0) {
            throw "curl.exe failed with exit code $LASTEXITCODE downloading $($Component.Url)"
        }
    } else {
        $prevProgress = $ProgressPreference
        $ProgressPreference = 'SilentlyContinue'
        try {
            Invoke-WebRequest -Uri $Component.Url -OutFile $partPath -UseBasicParsing
        } finally {
            $ProgressPreference = $prevProgress
        }
    }

    $actualSize = (Get-Item -LiteralPath $partPath).Length
    if ($actualSize -ne $Component.ExpectedSize) {
        Remove-Item -LiteralPath $partPath -Force -ErrorAction SilentlyContinue
        throw "Size mismatch for $($Component.ArchiveName): expected $($Component.ExpectedSize) bytes, got $actualSize bytes."
    }

    $actualHash = Get-FileSha256Lower -Path $partPath
    if ($actualHash -ne $Component.Sha256) {
        Remove-Item -LiteralPath $partPath -Force -ErrorAction SilentlyContinue
        throw "SHA-256 mismatch for $($Component.ArchiveName): expected $($Component.Sha256), got $actualHash."
    }

    Move-Item -LiteralPath $partPath -Destination $ArchivePath -Force
    Write-Host "  [verified] SHA-256 OK ($actualHash, $actualSize bytes)"
}

function Expand-ComponentArchive {
    param(
        [hashtable]$Component,
        [string]$ArchivePath,
        [string]$DestDir
    )

    if (-not (Test-Path -LiteralPath $DestDir)) {
        New-Item -ItemType Directory -Force -Path $DestDir | Out-Null
    }

    Write-Host "  [extract] -> $DestDir ($($Component.ExtractMode))"
    $zip = [System.IO.Compression.ZipFile]::OpenRead($ArchivePath)
    try {
        switch ($Component.ExtractMode) {
            'Full' {
                foreach ($entry in $zip.Entries) {
                    $targetPath = Join-Path $DestDir $entry.FullName
                    # Guard against zip-slip path traversal
                    $fullDest = [System.IO.Path]::GetFullPath($DestDir)
                    $fullTarget = [System.IO.Path]::GetFullPath($targetPath)
                    if (-not $fullTarget.StartsWith($fullDest, [System.StringComparison]::OrdinalIgnoreCase)) {
                        throw "Unsafe archive entry path detected: $($entry.FullName)"
                    }
                    if ([string]::IsNullOrEmpty($entry.Name)) {
                        New-Item -ItemType Directory -Force -Path $fullTarget | Out-Null
                    } else {
                        $parent = Split-Path -Parent $fullTarget
                        if (-not (Test-Path -LiteralPath $parent)) {
                            New-Item -ItemType Directory -Force -Path $parent | Out-Null
                        }
                        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $fullTarget, $true)
                    }
                }
            }
            'FlattenFiles' {
                foreach ($entry in $zip.Entries) {
                    if (-not [string]::IsNullOrEmpty($entry.Name)) {
                        $outFile = Join-Path $DestDir $entry.Name
                        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $outFile, $true)
                    }
                }
            }
            'AllowlistedModels' {
                $allowed = $Component.AllowedModels
                $extracted = 0
                foreach ($entry in $zip.Entries) {
                    if ($entry.FullName -like 'models/*' -and ($allowed -contains $entry.Name)) {
                        $outFile = Join-Path $DestDir $entry.Name
                        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $outFile, $true)
                        $extracted++
                    }
                }
                if ($extracted -ne $allowed.Count) {
                    throw "Expected $($allowed.Count) allowlisted model files, extracted $extracted."
                }
            }
            default {
                throw "Unknown ExtractMode: $($Component.ExtractMode)"
            }
        }
    } finally {
        $zip.Dispose()
    }

    $marker = [ordered]@{
        id          = $Component.Id
        version     = $Component.Version
        url         = $Component.Url
        sha256      = $Component.Sha256
        size        = $Component.ExpectedSize
        license     = $Component.License
        installedAt = (Get-Date).ToUniversalTime().ToString('o')
    }
    $marker | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $DestDir '.fovea-component.json') -Encoding UTF8
}

New-Item -ItemType Directory -Force -Path $TargetDir, $CacheDir | Out-Null

Write-Host "Fovea Engine Fetcher -> TargetDir: $TargetDir"
foreach ($comp in $Components) {
    $destDir = Join-Path $TargetDir $comp.SubDir
    Write-Host "`n[$($comp.Id) $($comp.Version)]"

    if (-not $Force -and (Test-ComponentInstalled -Component $comp -DestDir $destDir)) {
        Write-Host "  [skip] Already installed and matches pinned version/SHA-256 at $destDir"
        continue
    }

    $archivePath = Join-Path $CacheDir $comp.ArchiveName
    Invoke-VerifiedDownload -Component $comp -ArchivePath $archivePath
    Expand-ComponentArchive -Component $comp -ArchivePath $archivePath -DestDir $destDir

    if ($CleanCache -and (Test-Path -LiteralPath $archivePath)) {
        Remove-Item -LiteralPath $archivePath -Force
        Write-Host "  [clean] Removed cached archive $archivePath"
    }
}

if ($AddToUserPath) {
    $current = [Environment]::GetEnvironmentVariable('Path', 'User')
    $parts = @($current -split ';' | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    $entries = @(
        (Join-Path $TargetDir 'video2x'),
        (Join-Path $TargetDir 'upscayl-bin')
    )
    $added = @()
    foreach ($entry in $entries) {
        if ($parts -notcontains $entry) {
            $parts += $entry
            $added += $entry
        }
    }
    if ($added.Count -gt 0) {
        [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User')
        Write-Host "`n[path] Added to User PATH: $($added -join ', ')"
    } else {
        Write-Host "`n[path] User PATH already contains engine directories."
    }
}

Write-Host "`nDone. Installed engines under $TargetDir"
