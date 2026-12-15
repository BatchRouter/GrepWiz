"""Exercise the native installer against local copies of the release downloads."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from release import BINARY, CHECKSUMS, COMMANDS, PRODUCT, ROOT, TARGETS, binary_name, checked_contents, checksum_manifest, manifest_version, sha256sum


SHELL_DOWNLOAD = """#!/bin/sh
set -eu
while [ "$1" != --output ]; do shift; done
shift
case "$2" in
    "$WIZ_RELEASE_URL/"*) cp "$WIZ_RELEASE_FILES/${2##*/}" "$1" ;;
    *) exit 2 ;;
esac
"""

POWERSHELL_DOWNLOAD = r"""
$ErrorActionPreference = 'Stop'
function curl.exe {
    $location = $args[-1]
    if (!$location.StartsWith($env:WIZ_RELEASE_URL + '/')) { throw "Unexpected URL $location" }
    $name = ([uri] $location).Segments[-1]
    Copy-Item -LiteralPath (Join-Path $env:WIZ_RELEASE_FILES $name) -Destination $args[-2]
    $global:LASTEXITCODE = 0
}
& $env:WIZ_INSTALLER $env:WIZ_TAG
$programs = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$link = Join-Path $programs 'GrepWiz.lnk'
if (!(Test-Path -LiteralPath $link)) { throw 'The GrepWiz shortcut is missing.' }
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$expected = Join-Path (Join-Path $env:LOCALAPPDATA 'GrepWiz') 'gwz.exe'
if ($shortcut.TargetPath -ne $expected -or $shortcut.Arguments -ne 'desktop') {
    throw 'The GrepWiz shortcut points to the wrong command.'
}
"""


def smoke_install(archive, target):
    contents = checked_contents(archive, target)
    executables = [binary_name(target, command) for command in COMMANDS]
    expected = {name: contents[name] for name in executables}
    tag = "v" + manifest_version()
    with tempfile.TemporaryDirectory(prefix=f"{BINARY}-installer-") as temp:
        # Windows shortcuts expand 8.3 profile aliases such as RUNNER~1.
        work = Path(temp).resolve()
        downloads = work / "release files"
        downloads.mkdir()
        local_archive = downloads / archive.name
        shutil.copyfile(archive, local_archive)
        sums = downloads / CHECKSUMS
        sums.write_bytes(checksum_manifest({archive.name: sha256sum(local_archive)}))
        env = os.environ | {
            "WIZ_RELEASE_URL": f"https://github.com/BatchRouter/{PRODUCT}/releases/download/{tag}",
            "WIZ_RELEASE_FILES": str(downloads),
        }
        if "-windows-" in target:
            profile = work / "user data"
            wrapper = work / "download.ps1"
            wrapper.write_text(POWERSHELL_DOWNLOAD, encoding="ascii")
            env.update({
                "LOCALAPPDATA": str(profile),
                "APPDATA": str(work / "roaming data"),
                "USERPROFILE": str(work),
                "WIZ_INSTALLER": str(ROOT / "scripts/install.ps1"),
                "WIZ_TAG": tag,
            })
            command = ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(wrapper)]
            installed = profile / PRODUCT
        else:
            stub = work / "curl"
            stub.write_text(SHELL_DOWNLOAD, encoding="ascii")
            stub.chmod(0o755)
            bin_dir = work / "user bin"
            env.update({"PATH": f"{work}{os.pathsep}{os.environ['PATH']}", "XDG_BIN_HOME": str(bin_dir)})
            command = ["sh", str(ROOT / "scripts/install.sh"), tag]
            installed = bin_dir

        subprocess.run(command, env=env, check=True)
        for name, body in expected.items():
            if (installed / name).read_bytes() != body:
                raise ValueError(f"Fresh installation did not install the verified {name}")
            (installed / name).write_bytes(b"old version")
        subprocess.run(command, env=env, check=True)
        for name, body in expected.items():
            if (installed / name).read_bytes() != body:
                raise ValueError(f"An upgrade did not replace {name}")

        local_archive.write_bytes(b"corrupt download")
        result = subprocess.run(command, env=env, capture_output=True, text=True)
        if result.returncode == 0 or f"Checksum mismatch for {archive.name}" not in result.stderr:
            raise ValueError(f"Expected a checksum failure, got {result.returncode} with {result.stderr!r}")
        for name, body in expected.items():
            if (installed / name).read_bytes() != body:
                raise ValueError(f"A failed upgrade changed {name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=TARGETS)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    smoke_install(args.archive, args.target)
