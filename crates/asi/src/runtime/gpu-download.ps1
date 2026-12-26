& {
    $ErrorActionPreference = 'Stop';
    $dir = '{{directory}}';
    [void][IO.Directory]::CreateDirectory($dir);
    function Get-ModelDigest([string]$path) {
        $sha = [Security.Cryptography.SHA256]::Create();
        $stream = [IO.File]::OpenRead($path);
        try { [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose(); $sha.Dispose() }
    };
    foreach ($row in @({{files}})) {
        $name, $hash, $url = $row.Split(' ');
        $file = [IO.Path]::Combine($dir, $name);
        if ([IO.File]::Exists($file) -and (Get-ModelDigest $file) -eq $hash) { continue };
        $temp = $file + '.download';
        $name;
        curl.exe --fail --location --retry 3 --output $temp $url;
        if ($LASTEXITCODE -ne 0) { throw "Download failed for $name" };
        if ((Get-ModelDigest $temp) -ne $hash) { throw "Checksum mismatch for $name" };
        Move-Item -LiteralPath $temp -Destination $file -Force;
    };
    'Files ready. Restart the game and select NVIDIA GPU.'
}
