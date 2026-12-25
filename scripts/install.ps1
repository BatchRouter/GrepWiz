[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string] $Tag
)

$ErrorActionPreference = 'Stop'
if ($Tag -cnotmatch '\Av[0-9]+\.[0-9]+\.[0-9]+\z') {
    throw 'Usage: .\install.ps1 vMAJOR.MINOR.PATCH'
}
$target = switch ($env:PROCESSOR_ARCHITECTURE) {
    'AMD64' { 'x86_64-pc-windows-msvc' }
    'ARM64' { 'aarch64-pc-windows-msvc' }
}
if ($env:OS -ne 'Windows_NT' -or $env:PROCESSOR_ARCHITEW6432 -or !$target) {
    throw 'GrepWiz requires 64-bit PowerShell on Windows for this installer.'
}

$version = $Tag.Substring(1)
$archive = "grepwiz-$version-$target.zip"
$release = "https://github.com/BatchRouter/GrepWiz/releases/download/$Tag"
$directory = Join-Path $env:LOCALAPPDATA 'GrepWiz'
$commands = if ($version -like '0.1.*') { @('grepwiz') } else { @('gwz', 'grepwiz') }
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('grepwiz-install-' + [Guid]::NewGuid().ToString('N'))
$staged = @{}

function Receive-ReleaseFile([string] $Url, [string] $Path) {
    curl.exe -q --proto '=https' --proto-redir '=https' --fail --silent --show-error `
        --location --retry 3 --output $Path $Url
    if ($LASTEXITCODE -ne 0) {
        throw "Could not download $Url"
    }
}

function Get-ArchiveDigest([string] $Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $sha256 = [Security.Cryptography.SHA256]::Create()
        try {
            [BitConverter]::ToString($sha256.ComputeHash($stream)).Replace('-', '')
        } finally {
            $sha256.Dispose()
        }
    } finally {
        $stream.Dispose()
    }
}

New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    $checksums = Join-Path $scratch 'SHA256SUMS'
    Receive-ReleaseFile "$release/SHA256SUMS" $checksums
    $name = [regex]::Escape($archive)
    $records = @(Select-String -CaseSensitive -LiteralPath $checksums -Pattern "[ \t]+$name\z")
    if ($records.Count -ne 1 -or $records[0].Line -cnotmatch "\A([0-9a-f]{64})[ \t]+$name\z") {
        throw "Invalid or missing checksum for $archive."
    }
    $digest = $Matches[1]
    $download = Join-Path $scratch $archive
    Receive-ReleaseFile "$release/$archive" $download
    if ((Get-ArchiveDigest $download) -ne $digest) {
        throw "Checksum mismatch for $archive."
    }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($download, $scratch)
    foreach ($command in $commands) {
        $binary = Join-Path $scratch "$command.exe"
        $reported = & $binary --version
        if ($LASTEXITCODE -ne 0 -or $reported -cne "$command $version") {
            throw "The downloaded executable did not report $command $version."
        }
        $destination = Join-Path $directory "$command.exe"
        if ([IO.Directory]::Exists($destination)) {
            throw "The installation destination $destination is a directory."
        }
    }

    New-Item -ItemType Directory -Path $directory -Force | Out-Null
    foreach ($command in $commands) {
        $temporary = Join-Path $directory (".$command-" + [Guid]::NewGuid().ToString('N') + '.tmp')
        $staged[$command] = $temporary
        Copy-Item -LiteralPath (Join-Path $scratch "$command.exe") -Destination $temporary
    }
    foreach ($command in $commands) {
        $destination = Join-Path $directory "$command.exe"
        if ([IO.File]::Exists($destination)) {
            [IO.File]::Replace($staged[$command], $destination, [NullString]::Value)
        } else {
            [IO.File]::Move($staged[$command], $destination)
        }
        Write-Output "Installed $destination"
    }

    if ($commands -contains 'gwz') {
        $programs = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
        New-Item -ItemType Directory -Path $programs -Force | Out-Null
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut((Join-Path $programs 'GrepWiz.lnk'))
        $shortcut.TargetPath = Join-Path $directory 'gwz.exe'
        $shortcut.Arguments = 'desktop'
        $shortcut.WorkingDirectory = $env:USERPROFILE
        $shortcut.Description = 'Search file contents with GrepWiz'
        $shortcut.WindowStyle = 7
        $shortcut.IconLocation = "$(Join-Path $directory 'gwz.exe'),0"
        $shortcut.Save()
    }
} finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force
    foreach ($temporary in $staged.Values) {
        if (Test-Path -LiteralPath $temporary) {
            Remove-Item -LiteralPath $temporary -Force
        }
    }
}
