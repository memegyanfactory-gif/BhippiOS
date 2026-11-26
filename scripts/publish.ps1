# Publishes a new Bhippi version from this PC, signed with the local key.
#
#   .\scripts\publish.ps1 0.1.1                 # bump, check, build, sign, push, release
#   .\scripts\publish.ps1 0.2.0-beta.1          # a pre-release (Beta channel only)
#   .\scripts\publish.ps1 0.1.1 -DryRun         # show what would happen, change nothing
#   .\scripts\publish.ps1 0.1.1 -SkipChecks     # skip fmt, clippy and tests
#
# Steps:
#   1. `cargo xtask release <version>`: bumps the version, runs the checks,
#      commits "Release vX.Y.Z" and tags it locally.
#   2. `cargo xtask dist --sign`: builds the installer, portable zip and
#      updater exe, each with .sha256 and .sig, signed with
#      %USERPROFILE%\.bhippi\release-signing.key.
#   3. Pushes main and the tag.
#   4. Creates the GitHub release and uploads every file in target\dist.
#      The GitHub token comes from Git's credential manager (the same login
#      `git push` uses); it is only sent to api.github.com / uploads.github.com.
# Installed copies of Bhippi then offer the update (they need a read token in
# Settings > Updates). The GitHub Release workflow skips tags this script has
# already published.

param(
    [Parameter(Mandatory = $true, Position = 0)][string]$Version,
    [string]$Notes = "",
    [switch]$DryRun,
    [switch]$SkipChecks,
    # Only create the GitHub release from the files already in target\dist
    # (after an earlier run that stopped once main was pushed).
    [switch]$ReleaseOnly
)

$ErrorActionPreference = "Stop"
$Repo = "memegyanfactory-gif/BhippiOS"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Version = $Version.TrimStart("v")
$Tag = "v$Version"
$Pre = $Version.Contains("-")

function Invoke-Step([string]$Label, [scriptblock]$Body) {
    Write-Host "==> $Label" -ForegroundColor Cyan
    & $Body
    if ($LASTEXITCODE -ne 0 -and $null -ne $LASTEXITCODE) { throw "$Label failed (exit $LASTEXITCODE)" }
}

if ($DryRun) {
    Invoke-Step "Release dry run" { cargo xtask release $Version --dry-run }
    Write-Host "Would then: cargo xtask dist --sign; git push origin main; create release $Tag (and its tag) on $Repo and upload target\dist\*."
    exit 0
}

$Key = Join-Path $env:USERPROFILE ".bhippi\release-signing.key"
if (-not (Test-Path $Key) -and -not $env:BHIPPI_SIGNING_KEY) {
    throw "No signing key at $Key. Releases must be signed or installed copies refuse them."
}

if (-not $ReleaseOnly) {
    # 1. Bump, check, commit, tag.
    $releaseArgs = @($Version)
    if ($SkipChecks) { $releaseArgs += "--skip-checks" }
    Invoke-Step "Bump to $Version and tag $Tag" { cargo xtask release @releaseArgs }

    # 2. Build and sign.
    Invoke-Step "Build and sign" { cargo xtask dist --sign }

    # 3. Push the release commit. The tag itself is created on GitHub together
    # with the release (step 4), so the Release workflow it may start always
    # finds the release already there and skips; the local tag is then
    # replaced by GitHub's.
    Invoke-Step "Push main" { git push origin main }
}
$Files = Get-ChildItem (Join-Path $Root "target\dist") -File
if (-not ($Files | Where-Object Name -eq "bhippi-x64.exe.sig")) { throw "target\dist has no signed updater exe" }
if (-not ($Files | Where-Object Name -eq "BhippiOS-Setup-$Version.exe")) { throw "target\dist holds another version's files" }
$Commit = (git rev-parse "$Tag^{commit}").Trim()

# 4. Release.
# Fed from a file with LF endings and no byte-order mark: Windows
# PowerShell's pipe to native programs garbles the "protocol" field.
$query = [System.IO.Path]::GetTempFileName()
[System.IO.File]::WriteAllText($query, "protocol=https`nhost=github.com`n`n")
$cred = cmd /c "git credential fill < `"$query`""
Remove-Item $query -ErrorAction SilentlyContinue
$Token = ($cred | Where-Object { $_ -like "password=*" }) -replace "^password=", ""
if (-not $Token) { throw "No GitHub login in Git's credential manager. Run a git push once to sign in." }
$Headers = @{
    Authorization          = "Bearer $Token"
    Accept                 = "application/vnd.github+json"
    "X-GitHub-Api-Version" = "2022-11-28"
}
if (-not $Notes) { $Notes = "Bhippi OS $Version. Installed copies offer this update in Settings > Updates." }
$body = @{
    tag_name         = $Tag
    target_commitish = $Commit
    name             = "Bhippi OS $Version"
    body        = $Notes
    prerelease  = $Pre
    make_latest = $(if ($Pre) { "false" } else { "true" })
} | ConvertTo-Json

$release = $null
for ($i = 1; $i -le 4 -and -not $release; $i++) {
    try {
        $release = Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$Repo/releases" -Headers $Headers -Body $body -ContentType "application/json"
    } catch {
        try { $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/tags/$Tag" -Headers $Headers } catch { Start-Sleep -Seconds 8 }
    }
}
if (-not $release) { throw "Could not create the GitHub release $Tag" }
Write-Host "==> Release $Tag (id $($release.id))" -ForegroundColor Cyan

foreach ($file in $Files) {
    $uri = "https://uploads.github.com/repos/$Repo/releases/$($release.id)/assets?name=$([uri]::EscapeDataString($file.Name))"
    $done = $false
    for ($i = 1; $i -le 3 -and -not $done; $i++) {
        try {
            Invoke-RestMethod -Method Post -Uri $uri -Headers $Headers -InFile $file.FullName -ContentType "application/octet-stream" | Out-Null
            $done = $true
            Write-Host "    uploaded $($file.Name)"
        } catch {
            Write-Host "    retry $($file.Name): $($_.Exception.Message)" -ForegroundColor Yellow
            Start-Sleep -Seconds 10
        }
    }
    if (-not $done) { throw "Upload failed: $($file.Name)" }
}

git tag -d $Tag | Out-Null
git fetch --quiet origin "refs/tags/${Tag}:refs/tags/${Tag}"

Write-Host "Published $Tag. Installed copies will offer it in Settings > Updates." -ForegroundColor Green
