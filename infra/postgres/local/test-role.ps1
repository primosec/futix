param(
    [string]$EnvFile = (Join-Path $PSScriptRoot '..\..\..\back-game\.env'),
    [string]$Psql = 'D:\db_postgres\bin\psql.exe'
)

$ErrorActionPreference = 'Stop'

$testPattern = '^TEST_DATABASE_URL='

function New-HexPassword {
    $bytes = New-Object byte[] 24
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    ($bytes | ForEach-Object { $_.ToString('x2') }) -join ''
}

$envPath = (Resolve-Path $EnvFile).Path
$lines = [IO.File]::ReadAllLines($envPath)

$password = New-HexPassword

$env:GAMEFUT_TEST_PASSWORD = $password
try {
    & $Psql -U postgres -h localhost -d postgres -X -q -f (Join-Path $PSScriptRoot 'test-role.sql')
    if ($LASTEXITCODE -ne 0) { throw "psql falhou (codigo $LASTEXITCODE). O .env nao foi alterado." }
}
finally {
    Remove-Item Env:GAMEFUT_TEST_PASSWORD -ErrorAction SilentlyContinue
}

$url = "TEST_DATABASE_URL=postgres://gamefut_test:$password@127.0.0.1:5432/gamefut_test"
$found = $false
$updated = foreach ($line in $lines) {
    if ($line -match $testPattern) { $found = $true; $url }
    else { $line }
}
if (-not $found) { $updated = @($updated) + $url }

[IO.File]::WriteAllText($envPath, ((@($updated) -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
Write-Output "Papel gamefut_test pronto e TEST_DATABASE_URL gravada em $envPath"
