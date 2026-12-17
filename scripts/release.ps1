# Builds the signed installer and the files to upload to a GitHub release.
# The private key stays in the user folder, outside the repository.
param(
    [string]$Repo = "JaxonRailey/rust-text-editor",
    [string]$Key = "$env:USERPROFILE\.tauri\text-editor.key"
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$utf8 = New-Object System.Text.UTF8Encoding($false)
$confPath = Join-Path $root "src-tauri\tauri.conf.json"

# The password is stored next to the key, encrypted for this Windows user (DPAPI).
$passFile = "$Key.pass"
function Get-Plain([Security.SecureString]$Value) {
    return (New-Object Net.NetworkCredential("", $Value)).Password
}

if (-not (Test-Path $Key)) {
    New-Item -ItemType Directory -Force (Split-Path $Key) | Out-Null
    $chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789"
    $bytes = New-Object byte[] 40
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    $new = -join ($bytes | ForEach-Object { $chars[$_ % $chars.Length] })
    ConvertTo-SecureString $new -AsPlainText -Force | ConvertFrom-SecureString | Set-Content $passFile -Encoding ascii
    Write-Host "Creo la chiave di firma. Password salvata (cifrata) in $passFile"
    # Not through pnpm: it prints the arguments, password included.
    & "$root\node_modules\.bin\tauri.cmd" signer generate --ci -w $Key -p $new
    $new = $null
    if ($LASTEXITCODE -ne 0) { throw "Generazione della chiave non riuscita." }
}

# A copy in clear text in PROJECT.md, only while Git ignores that file.
$notes = Join-Path $root "PROJECT.md"
if ((Test-Path $passFile) -and (Test-Path $notes)) {
    $label = "- Password della chiave di firma:"
    if (-not [IO.File]::ReadAllText($notes).Contains($label)) {
        git check-ignore -q PROJECT.md
        if ($LASTEXITCODE -ne 0) { throw "PROJECT.md non e' escluso da Git: password non scritta." }
        $plain = Get-Plain (Get-Content $passFile | ConvertTo-SecureString)
        [IO.File]::AppendAllText($notes, "`n## Segreti`n$label ``$plain```n", $utf8)
        $plain = $null
        Write-Host "Password scritta in PROJECT.md."
    }
}

# The public key goes into the app: it is safe to commit.
$pub = (Get-Content "$Key.pub" -Raw).Trim()
$text = [IO.File]::ReadAllText($confPath)
if ($text.Contains('"pubkey": ""')) {
    [IO.File]::WriteAllText($confPath, $text.Replace('"pubkey": ""', "`"pubkey`": `"$pub`""), $utf8)
} elseif (-not $text.Contains($pub)) {
    throw "La chiave pubblica in tauri.conf.json non corrisponde a $Key.pub."
}

$conf = [IO.File]::ReadAllText($confPath) | ConvertFrom-Json
$version = $conf.version
# Installed apps only look here: a different repository would never reach them.
if (-not $conf.plugins.updater.endpoints[0].Contains("/$Repo/")) {
    throw "L'endpoint in tauri.conf.json non punta a $Repo."
}
if (Test-Path $passFile) {
    $secure = Get-Content $passFile | ConvertTo-SecureString
} else {
    $secure = Read-Host "Password della chiave di firma" -AsSecureString
}
try {
    $env:TAURI_SIGNING_PRIVATE_KEY = $Key
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Get-Plain $secure
    pnpm tauri build
    if ($LASTEXITCODE -ne 0) { throw "Build non riuscita." }
} finally {
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
}

$built = Join-Path $root "src-tauri\target\release\bundle\nsis\$($conf.productName)_${version}_x64-setup.exe"
if (-not (Test-Path "$built.sig")) { throw "Firma non trovata: $built.sig" }

# GitHub renames assets that contain spaces, so the copy has none.
$name = "$($conf.productName)_${version}_x64-setup.exe".Replace(" ", "-")
$out = Join-Path $root "release\v$version"
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item $built (Join-Path $out $name) -Force
Copy-Item "$built.sig" (Join-Path $out "$name.sig") -Force

node scripts\verify-release.mjs (Join-Path $out $name)
if ($LASTEXITCODE -ne 0) { throw "La firma non corrisponde alla chiave pubblica." }

$latest = [ordered]@{
    version   = $version
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = @{
        "windows-x86_64" = @{
            signature = (Get-Content (Join-Path $out "$name.sig") -Raw).Trim()
            url       = "https://github.com/$Repo/releases/download/v$version/$name"
        }
    }
}
[IO.File]::WriteAllText((Join-Path $out "latest.json"), ($latest | ConvertTo-Json -Depth 4), $utf8)
$hash = (Get-FileHash (Join-Path $out $name) -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText((Join-Path $out "SHA256SUMS"), "$hash  $name`n", $utf8)

Write-Host ""
Write-Host "Release pronta in $out"
Write-Host "Carica tutti i file di quella cartella nella release v$version di $Repo."
