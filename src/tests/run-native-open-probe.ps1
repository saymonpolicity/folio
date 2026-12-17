param(
    [Parameter(Mandatory = $true)][string] $Probe,
    [int[]] $SizeMiB = @(5, 20, 50, 100),
    [ValidateSet('rows','paragraphs','unbroken')][string[]] $Shape = @('rows','unbroken'),
    [ValidateSet('utf8','utf16')][string[]] $Encoding = @('utf8','utf16'),
    [ValidateSet('wrap','nowrap')][string[]] $Wrapping = @('wrap','nowrap'),
    [ValidateRange(1,100)][int] $Repetitions = 1,
    [ValidateRange(5,180)][int] $TimeoutSeconds = 45,
    [switch] $CompareLateResize,
    [string] $OutputDirectory
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Probe).Path
if (-not $OutputDirectory) {
    $OutputDirectory = Join-Path $env:TEMP ('folio-native-' + [Guid]::NewGuid().ToString('N'))
}
New-Item -ItemType Directory -Path $OutputDirectory | Out-Null
$summary = @()
foreach ($mib in $SizeMiB) {
    if ($mib -lt 1 -or $mib -gt 128) { throw "Invalid synthetic sample size $mib MiB" }
    foreach ($case in $Shape) {
        foreach ($codec in $Encoding) {
            foreach ($wrap in $Wrapping) {
                $variants = @('normal')
                if ($CompareLateResize) { $variants += 'late-size' }
                foreach ($variant in $variants) {
                    for ($i = 1; $i -le $Repetitions; $i++) {
                        foreach ($engine in @('edit','rich')) {
                            $id = "$mib-$case-$codec-$wrap-$variant-$i-$engine"
                            $stdout = Join-Path $OutputDirectory "$id.out.log"
                            $stderr = Join-Path $OutputDirectory "$id.err.log"
                            $command = @($engine, [string]($mib * 1048576), $case, $wrap, $codec)
                            if ($variant -eq 'late-size') { $command += $variant }
                            $p = Start-Process -FilePath $exe -ArgumentList $command -PassThru -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr
                            if ($p.WaitForExit($TimeoutSeconds * 1000)) {
                                $outcome = if ($p.ExitCode -eq 0) { 'pass' } else { "exit_$($p.ExitCode)" }
                            } else {
                                # Only the synthetic probe process created above.
                                try { $p.Kill() } catch { if (-not $p.HasExited) { throw } }
                                $p.WaitForExit()
                                $outcome = 'censored_timeout'
                            }
                            $phases = @(Get-Content -LiteralPath $stdout | Where-Object { $_ -like 'start *' })
                            $last = if ($phases.Count) { $phases[-1] } else { 'not_started' }
                            $row = [pscustomobject]@{ case=$id; result=$outcome; last_phase=$last; raw_log=$stdout }
                            $summary += $row
                            Write-Output $row
                        }
                    }
                }
            }
        }
    }
}
$summary | Export-Csv -NoTypeInformation -Encoding UTF8 -Path (Join-Path $OutputDirectory 'cases.csv')
