# Ajustes del repo de Axolot en GitHub: issues, pull requests, Actions, seguridad y etiquetas.
#
# Uso:  powershell -ExecutionPolicy Bypass -File scripts/configurar-github.ps1 -Repo Josue2727/Axolot
#       (mientras Axolot sea un espejo privado: agregar -SinActions)
#
# Necesita `gh` con sesión iniciada (alcances repo y workflow). Se puede repetir sin problema:
# cada paso deja el ajuste como debe quedar. Algunos solo existen en repos públicos (o con
# GitHub Pro); en un repo privado avisan y siguen.

param(
    [Parameter(Mandatory)] [string]$Repo,
    # Rama protegida contra borrado y force-push.
    [string]$Rama = "",
    # Deja Actions apagado (el espejo privado: el CI ya corre en el repo de desarrollo y así no
    # gasta minutos dos veces). Lo demás de Actions se configura igual al encenderlo.
    [switch]$SinActions
)

# Los fallos de gh se miran con $LASTEXITCODE; "Stop" cortaría el script en PowerShell 5.1 con
# cualquier texto que gh escriba en stderr.
$ErrorActionPreference = "Continue"

function Invoke-Gh {
    param([string]$Que, [scriptblock]$Hacer)
    $salida = & $Hacer 2>&1
    if ($LASTEXITCODE -eq 0) {
        Write-Host "ok     $Que"
    } else {
        Write-Warning "$Que`: $($salida | Select-Object -Last 1)"
    }
}

# Manda un JSON a la API desde un archivo: por tubería, PowerShell 5.1 lo cambia en el camino.
function Invoke-GhJson {
    param([string]$Que, [string]$Metodo, [string]$Ruta, [string]$Json)
    $tmp = [IO.Path]::GetTempFileName()
    try {
        [IO.File]::WriteAllText($tmp, $Json, (New-Object Text.UTF8Encoding $false))
        Invoke-Gh $Que { gh api -X $Metodo $Ruta --input $tmp }
    } finally {
        Remove-Item $tmp -Force -ErrorAction SilentlyContinue
    }
}

$info = gh repo view $Repo --json visibility,defaultBranchRef | ConvertFrom-Json
if (-not $Rama) { $Rama = $info.defaultBranchRef.name }
$publico = $info.visibility -eq "PUBLIC"
Write-Host "$Repo ($($info.visibility)), rama $Rama"

# --- Funciones del repo -------------------------------------------------------------------
# Issues y Discussions sí; Wiki y Projects no (la documentación vive en el repo).
# Pull requests: solo squash (un commit por PR con su título), botón para actualizar la rama
# y borrar la rama al fusionar.
Invoke-Gh "funciones y fusión" {
    gh repo edit $Repo --enable-issues --enable-discussions --enable-wiki=false --enable-projects=false `
        --enable-squash-merge --enable-merge-commit=false --enable-rebase-merge=false `
        --delete-branch-on-merge --allow-update-branch
}
Invoke-Gh "mensaje del squash = título y descripción del PR" {
    gh api -X PATCH "repos/$Repo" -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY
}
# Temas: para que se encuentre en GitHub (como mucho 20).
$temas = "rust", "remote-play", "ps5", "ps4", "game-streaming", "capture-card", "obs-studio",
    "discord-rpc", "gpui", "windows", "linux", "gamepad", "game-capture", "clips"
$campos = foreach ($t in $temas) { "-f"; "names[]=$t" }
Invoke-Gh "temas" { gh api -X PUT "repos/$Repo/topics" @campos }

# --- Actions ------------------------------------------------------------------------------
# Solo acciones de GitHub y las dos de terceros que usamos, siempre fijadas por commit.
if ($SinActions) {
    Invoke-GhJson "Actions: apagado (-SinActions)" PUT "repos/$Repo/actions/permissions" '{"enabled":false}'
} else {
Invoke-GhJson "Actions: solo acciones permitidas y fijadas por SHA" PUT "repos/$Repo/actions/permissions" `
    '{"enabled":true,"allowed_actions":"selected","sha_pinning_required":true}'
Invoke-GhJson "Actions: lista de acciones de terceros" PUT "repos/$Repo/actions/permissions/selected-actions" `
    '{"github_owned_allowed":true,"verified_allowed":false,"patterns_allowed":["Swatinem/rust-cache@*","softprops/action-gh-release@*"]}'
# El GITHUB_TOKEN solo lee por defecto y no puede aprobar pull requests.
Invoke-GhJson "Actions: token de solo lectura" PUT "repos/$Repo/actions/permissions/workflow" `
    '{"default_workflow_permissions":"read","can_approve_pull_request_reviews":false}'
if ($publico) {
    # Los PR de gente de fuera no corren workflows hasta que el mantenedor los aprueba.
    Invoke-GhJson "Actions: aprobar workflows de colaboradores externos" PUT `
        "repos/$Repo/actions/permissions/fork-pr-contributor-approval" '{"approval_policy":"all_external_contributors"}'
}
}

# --- Seguridad ----------------------------------------------------------------------------
Invoke-Gh "alertas de Dependabot" { gh api -X PUT "repos/$Repo/vulnerability-alerts" }
Invoke-Gh "arreglos de seguridad de Dependabot" { gh api -X PUT "repos/$Repo/automated-security-fixes" }
if ($publico) {
    Invoke-Gh "reporte privado de vulnerabilidades" { gh api -X PUT "repos/$Repo/private-vulnerability-reporting" }
    Invoke-GhJson "escaneo de secretos y bloqueo al hacer push" PATCH "repos/$Repo" `
        '{"security_and_analysis":{"secret_scanning":{"status":"enabled"},"secret_scanning_push_protection":{"status":"enabled"}}}'
} else {
    Write-Host "omitido reporte privado y escaneo de secretos (solo en repos públicos)"
}

# --- Reglas: la rama principal y las etiquetas de versión no se borran ni se reescriben -----
$reglas = @(
    @{ name = "Rama principal"; target = "branch"; include = "refs/heads/$Rama"
       rules = @(@{ type = "deletion" }, @{ type = "non_fast_forward" }) },
    @{ name = "Versiones"; target = "tag"; include = "refs/tags/v*"
       rules = @(@{ type = "deletion" }, @{ type = "update" }, @{ type = "non_fast_forward" }) }
)
$existentes = @()
$lista = gh api "repos/$Repo/rulesets" 2>$null
if ($LASTEXITCODE -eq 0) { $existentes = @($lista | ConvertFrom-Json) }
foreach ($r in $reglas) {
    $cuerpo = @{
        name = $r.name; target = $r.target; enforcement = "active"
        conditions = @{ ref_name = @{ include = @($r.include); exclude = @() } }
        rules = $r.rules
    } | ConvertTo-Json -Depth 6
    $ya = $existentes | Where-Object { $_.name -eq $r.name } | Select-Object -First 1
    if ($ya) {
        Invoke-GhJson "regla «$($r.name)»" PUT "repos/$Repo/rulesets/$($ya.id)" $cuerpo
    } else {
        Invoke-GhJson "regla «$($r.name)»" POST "repos/$Repo/rulesets" $cuerpo
    }
}

# --- Etiquetas (bilingües) ----------------------------------------------------------------
$etiquetas = @(
    @("bug", "d73a4a", "Something doesn't work / Algo no funciona"),
    @("enhancement", "a2eeef", "New feature or idea / Función nueva o idea"),
    @("translation", "8B5CF6", "Translations and texts / Traducciones y textos"),
    @("documentation", "0075ca", "README and guides / README y guías"),
    @("question", "d876e3", "Question / Pregunta"),
    @("needs-info", "FFD36E", "Waiting for more details / Falta información"),
    @("remote-play", "FF4F9A", "PS5/PS4 Remote Play"),
    @("capture-card", "FF9F45", "Capture-card viewer / Visor de capturadora"),
    @("obs", "22D3EE", "Clips, recording and OBS / Clips, grabación y OBS"),
    @("controller", "FF8CC0", "Controllers and keyboard / Controles y teclado"),
    @("steam", "1B2838", "Steam and Steam Input"),
    @("good first issue", "7057ff", "Good for newcomers / Bueno para empezar"),
    @("help wanted", "008672", "Help is welcome / Se agradece ayuda"),
    @("duplicate", "cfd3d7", "Already reported / Ya está reportado"),
    @("wontfix", "ffffff", "Won't be done / No se hará")
)
foreach ($e in $etiquetas) {
    Invoke-Gh "etiqueta $($e[0])" { gh label create $e[0] --repo $Repo --color $e[1] --description $e[2] --force }
}
Invoke-Gh "borrar etiqueta invalid" {
    $hay = gh label list --repo $Repo --search invalid --json name | ConvertFrom-Json
    if ($hay | Where-Object { $_.name -eq "invalid" }) { gh label delete invalid --repo $Repo --yes } else { cmd /c "exit 0" }
}

Write-Host "Listo."
