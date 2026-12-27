$counter = 0
while ($true) {
    $counter += 1
    Write-Output "SERVICE_HEARTBEAT $counter"
    Start-Sleep -Seconds 1
}
