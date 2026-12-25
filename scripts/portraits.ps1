# Riot Data Dragon. Review the generated diff before committing a patch update.
param([ValidatePattern('^\d+\.\d+\.\d+$')][string]$Patch='16.24.1')
$ErrorActionPreference='Stop'
$cdn="https://ddragon.leagueoflegends.com/cdn/$Patch"
$dir=Join-Path $PSScriptRoot '../assets'
$data=Invoke-RestMethod "$cdn/data/en_US/champion.json"
$rows=foreach($p in $data.data.PSObject.Properties){
    $c=$p.Value
    $i=$c.image
    if ($i.sprite -cnotmatch '^champion([0-5])\.png$' -or $i.w -ne 48 -or $i.h -ne 48){throw 'Review sprite layout'}
    [ordered]@{id=$c.id;name=$c.name;sheet=[int]$Matches[1];x=$i.x;y=$i.y} | ConvertTo-Json -Compress
}
if ($rows.Count -lt 170){throw 'Incomplete roster'}
foreach ($n in 0..5){
    Invoke-WebRequest -UseBasicParsing "$cdn/img/sprite/champion$n.png" -OutFile "$dir/champion$n.png"
}
[IO.File]::WriteAllText("$dir/champions.json", "[`n"+($rows -join ",`n")+"`n]`n")
