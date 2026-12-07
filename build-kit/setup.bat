@echo off
setlocal enabledelayedexpansion

REM Windows target-system node installer & bootstrapper.
REM Mirrors setup.sh: generates a new key + requests sigil.<SigilID>, or imports
REM an existing key + scope, verifies its spot in the scope, rehydrates cache,
REM writes config.json, and launches usher-iroh.exe (and optionally lgateway.exe).

set "SCRIPT_DIR=%~dp0"
set "BIN_DIR=%SCRIPT_DIR%bin"
set "KEYTOOL=%BIN_DIR%\keytool.exe"
set "RHEX_CRAFT=%BIN_DIR%\rhex-craft.exe"
set "USHER_IROH=%BIN_DIR%\usher-iroh.exe"
set "LGATEWAY=%BIN_DIR%\lgateway.exe"

set "INSTALL_DIR=.\lattice-node"
set "SEED_USHER="
set "KEY_MODE="
set "EXISTING_SECRET="
set "TARGET_SCOPE="
set "PARENT_SCOPE="
set "SHARE_MEDIUM=disk"
set "SHARE_PERCENT=15"
set "START_GATEWAY=no"

:parse_args
if "%~1"=="" goto after_args
if "%~1"=="--dir" (set "INSTALL_DIR=%~2" & shift & shift & goto parse_args)
if "%~1"=="--seed" (set "SEED_USHER=%~2" & shift & shift & goto parse_args)
if "%~1"=="--generate-key" (set "KEY_MODE=generate" & shift & goto parse_args)
if "%~1"=="--secret-key" (set "KEY_MODE=import" & set "EXISTING_SECRET=%~2" & shift & shift & goto parse_args)
if "%~1"=="--scope" (set "TARGET_SCOPE=%~2" & shift & shift & goto parse_args)
if "%~1"=="--parent-scope" (set "PARENT_SCOPE=%~2" & shift & shift & goto parse_args)
if "%~1"=="--medium" (set "SHARE_MEDIUM=%~2" & shift & shift & goto parse_args)
if "%~1"=="--percent" (set "SHARE_PERCENT=%~2" & shift & shift & goto parse_args)
if "%~1"=="--with-gateway" (set "START_GATEWAY=yes" & shift & goto parse_args)
shift
goto parse_args

:after_args
if "%SEED_USHER%"=="" set /p "SEED_USHER=Seed Usher PublicKey (base64url): "
if "%KEY_MODE%"=="" (
    set /p "CHOICE=Key setup - [1] Generate new key & request sigil.<SigilID>, [2] Provide existing secret key: "
    if "!CHOICE!"=="2" (
        set "KEY_MODE=import"
        set /p "EXISTING_SECRET=Secret Key (base64url): "
    ) else (
        set "KEY_MODE=generate"
    )
)

mkdir "%INSTALL_DIR%\keys" 2>nul
mkdir "%INSTALL_DIR%\scopes" 2>nul
mkdir "%INSTALL_DIR%\trans" 2>nul
mkdir "%INSTALL_DIR%\bootstrap" 2>nul
mkdir "%INSTALL_DIR%\tmp" 2>nul

if "%KEY_MODE%"=="import" (
    "%KEYTOOL%" --enclave-path "%INSTALL_DIR%\keys" -k "%EXISTING_SECRET%" import --name node > "%INSTALL_DIR%\tmp\keyout.txt"
) else (
    "%KEYTOOL%" --enclave-path "%INSTALL_DIR%\keys" generate --name node > "%INSTALL_DIR%\tmp\keyout.txt"
)
type "%INSTALL_DIR%\tmp\keyout.txt"

for /f "usebackq delims=" %%A in (`powershell -NoProfile -Command "$t = Get-Content -Raw '%INSTALL_DIR%\tmp\keyout.txt'; if ($t -match 'Public Key: BASE64\(([^)]+)\)') { $matches[1] }"`) do set "NODE_PUBKEY=%%A"
for /f "usebackq delims=" %%A in (`powershell -NoProfile -Command "$t = Get-Content -Raw '%INSTALL_DIR%\tmp\keyout.txt'; if ($t -match 'SigilID: .*?([A-Za-z0-9-]+)') { $matches[1] }"`) do set "SIGIL_ID=%%A"

if "%NODE_PUBKEY%"=="" (
    echo Failed to parse PublicKey from keytool output.
    exit /b 1
)

if "%TARGET_SCOPE%"=="" (
    if "%KEY_MODE%"=="generate" (
        set "TARGET_SCOPE=sigil.%SIGIL_ID%"
    ) else (
        set /p "TARGET_SCOPE=Target scope to verify & join (default sigil.%SIGIL_ID%): "
        if "!TARGET_SCOPE!"=="" set "TARGET_SCOPE=sigil.%SIGIL_ID%"
    )
)

echo Node Pubkey : %NODE_PUBKEY%
echo SigilID     : %SIGIL_ID%
echo Target Scope: %TARGET_SCOPE%

if "%KEY_MODE%"=="generate" if not "%SEED_USHER%"=="" (
    echo === Requesting scope '%TARGET_SCOPE%' from seed usher ===
    > "%INSTALL_DIR%\tmp\scope_req.json" echo {"scope":"%TARGET_SCOPE%","token":"c3dhcm0","ushers":["%NODE_PUBKEY%","%SEED_USHER%"]}
    "%RHEX_CRAFT%" build --scope "%PARENT_SCOPE%" --author "%NODE_PUBKEY%" --usher "%SEED_USHER%" --rt "scope:request" --json "%INSTALL_DIR%\tmp\scope_req.json" --get-head "%INSTALL_DIR%\tmp\scope_req.rhex"
    "%RHEX_CRAFT%" submit --rhex "%INSTALL_DIR%\tmp\scope_req.rhex" --address "%SEED_USHER%" --enclave "%INSTALL_DIR%\keys" --request all
)

powershell -NoProfile -Command ^
  "$cfg = @{ config='%INSTALL_DIR%\config.json'; bind='0.0.0.0'; port=1984; root='%INSTALL_DIR%\'; enclave='%INSTALL_DIR%\keys\'; usher_key='%NODE_PUBKEY%'; i_am='%INSTALL_DIR%\iam.cbor'; scopes='%INSTALL_DIR%\scopes\'; usher_map='%INSTALL_DIR%\ushers.cbor'; trans_registry='%INSTALL_DIR%\trans.cbor'; trans_store='%INSTALL_DIR%\trans\'; bootstrap='%INSTALL_DIR%\bootstrap\'; bootstrap_usher='%SEED_USHER%'; join='%SEED_USHER%'; sync_scope='%TARGET_SCOPE%'; storage_share=@{ medium='%SHARE_MEDIUM%'; allocation=@{ mode='percent'; percent=[double]%SHARE_PERCENT% } } }; $cfg | ConvertTo-Json -Depth 4 | Set-Content '%INSTALL_DIR%\config.json'"

echo === Starting usher-iroh (verifying '%TARGET_SCOPE%' & rehydrating cache) ===
start "usher-iroh" /b cmd /c ""%USHER_IROH%" -v --enclave "%INSTALL_DIR%\keys" listen --config "%INSTALL_DIR%\config.json" --join "%SEED_USHER%" --sync-scope "%TARGET_SCOPE%" --share-medium "%SHARE_MEDIUM%" --share-percent %SHARE_PERCENT% > "%INSTALL_DIR%\usher.log" 2>&1"

if "%START_GATEWAY%"=="yes" (
    set "LGATEWAY_ADDR=127.0.0.1:1978"
    set "LGATEWAY_ENCLAVE=%INSTALL_DIR%\keys"
    set "LGATEWAY_USHER=%NODE_PUBKEY%"
    start "lgateway" /b cmd /c ""%LGATEWAY%" > "%INSTALL_DIR%\lgateway.log" 2>&1"
    echo LGateway listening on http://127.0.0.1:1978
)

echo Node started! View logs at %INSTALL_DIR%\usher.log
endlocal
