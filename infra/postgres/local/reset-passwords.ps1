param(
    [string]$EnvFile = (Join-Path $PSScriptRoot '..\..\..\back-game\.env'),
    [string]$Psql = 'D:\db_postgres\bin\psql.exe'
)

$ErrorActionPreference = 'Stop'

$appPattern = '^(DATABASE_URL=postgres://gamefut_app:)[^@]*(@.*)$'
$migratorPattern = '^(MIGRATOR_DATABASE_URL=postgres://gamefut_migrator:)[^@]*(@.*)$'

function New-HexPassword {
    $bytes = New-Object byte[] 24
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    ($bytes | ForEach-Object { $_.ToString('x2') }) -join ''
}

$envPath = (Resolve-Path $EnvFile).Path
$lines = [IO.File]::ReadAllLines($envPath)

if (-not ($lines -match $appPattern)) { throw "DATABASE_URL do gamefut_app nao encontrada em $envPath" }
if (-not ($lines -match $migratorPattern)) { throw "MIGRATOR_DATABASE_URL do gamefut_migrator nao encontrada em $envPath" }

$appPassword = New-HexPassword
$migratorPassword = New-HexPassword

$env:GAMEFUT_APP_PASSWORD = $appPassword
$env:GAMEFUT_MIGRATOR_PASSWORD = $migratorPassword
try {
    & $Psql -U postgres -h localhost -d postgres -X -q -f (Join-Path $PSScriptRoot 'reset-passwords.sql')
    if ($LASTEXITCODE -ne 0) { throw "psql falhou (codigo $LASTEXITCODE). O .env nao foi alterado." }
}
finally {
    Remove-Item Env:GAMEFUT_APP_PASSWORD, Env:GAMEFUT_MIGRATOR_PASSWORD -ErrorAction SilentlyContinue
}

$updated = foreach ($line in $lines) {
    if ($line -match $appPattern) { $Matches[1] + $appPassword + $Matches[2] }
    elseif ($line -match $migratorPattern) { $Matches[1] + $migratorPassword + $Matches[2] }
    else { $line }
}

[IO.File]::WriteAllText($envPath, (($updated -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
Write-Output "Senhas dos papeis trocadas no banco e no $envPath"
