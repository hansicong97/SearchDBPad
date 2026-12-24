# Isolate the real Security plugin in the throwaway node. Generate a unique
# transport key and one bcrypt test account. Never run a demo installer.
function New-SearchFixtureRealm {
    param(
        [Parameter(Mandatory)][string]$RunPath,
        [Parameter(Mandatory)][string]$Distribution,
        [Parameter(Mandatory)][string]$Version,
        [Parameter(Mandatory)][string]$FixtureName,
        [Parameter(Mandatory)][string]$JavaHome,
        [Parameter(Mandatory)][string]$Secret
    )
    $testRoot=(Resolve-Path "$PSScriptRoot\..\..\.orca\gpui-rc2").Path
    if ($FixtureName -notmatch '^sdbp-[0-9a-f]{32}$' -or (Resolve-Path $RunPath).Path -ne "$testRoot\runs\$FixtureName") {
        throw 'Expected fresh private fixture directory'
    }
    $configPath="$RunPath\config"
    $pluginHome="$RunPath\plugins\opensearch-security"
    $legacy=$Version.StartsWith('1.')
    $source=if ($legacy) {"$PSScriptRoot\..\..\.orca\gpui-replacement\engines\os1security"} else {$Distribution}
    $pluginSource="$source\plugins\opensearch-security"
    if (!(Select-String -LiteralPath "$pluginSource\plugin-descriptor.properties" -Pattern ('^opensearch.version='+[regex]::Escape($Version)+'$') -Quiet)) {throw 'Wrong plugin version'}
    New-Item -ItemType Directory -Path $pluginHome|Out-Null
    Get-ChildItem -LiteralPath $pluginSource -File | Where-Object {$_.Extension -in '.jar','.properties','.policy'} | Copy-Item -Destination $pluginHome
    $realm=if($legacy){"$pluginHome\securityconfig"}else{"$configPath\opensearch-security"}
    New-Item -ItemType Directory -Path $realm|Out-Null
    # Keep all credentials out of process arguments and plain configuration.
    $env:SDBP_FIXTURE_TLS=[Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(32))
    $keytool="$JavaHome\bin\keytool.exe"
    & $keytool -genkeypair -alias fixture -dname 'CN=sdbp-local' -keyalg RSA -keysize 2048 -ext 'SAN=IP:127.0.0.1,DNS:localhost' -validity 2 -storetype PKCS12 -keystore "$configPath\fixture.p12" -storepass:env SDBP_FIXTURE_TLS -noprompt *> $null
    if($LASTEXITCODE){throw 'Cannot provision isolated transport key'}
    & $keytool -exportcert -alias fixture -keystore "$configPath\fixture.p12" -storepass:env SDBP_FIXTURE_TLS -file "$configPath\fixture.cer" *> $null
    if($LASTEXITCODE){throw 'No public transport certificate'}
    & $keytool -importcert -noprompt -alias fixture -storetype PKCS12 -keystore "$configPath\trust.p12" -storepass:env SDBP_FIXTURE_TLS -file "$configPath\fixture.cer" *> $null
    if($LASTEXITCODE){throw 'Cannot create isolated trust store'}
    $digest=Get-SearchFixtureHash -RunPath $RunPath -JavaHome $JavaHome -Secret $Secret
    $types=@{config='config';internal_users='internalusers';roles_mapping='rolesmapping';roles='roles';action_groups='actiongroups';tenants='tenants';nodes_dn='nodesdn';audit='audit';whitelist='whitelist';allowlist='allowlist'}
    $settings=@{
        config=@{config=@{dynamic=@{http=@{anonymous_auth_enabled=$false};authc=@{basic_internal_auth_domain=@{http_enabled=$true;transport_enabled=$true;order=0;http_authenticator=@{type='basic';challenge=$true};authentication_backend=@{type='intern'}}}}}}
        internal_users=@{sdbp_local=@{hash=$digest;reserved=$true;backend_roles=@('sdbp_fixture')}}
        roles=@{fixture_rw=@{cluster_permissions=@('cluster:monitor/*','cluster_composite_ops_ro','indices:data/write/bulk');index_permissions=@(@{index_patterns=@($FixtureName);allowed_actions=@('indices:admin/create','indices:admin/mapping/put','indices:admin/mappings/get*','indices:monitor/*','indices:data/write/index*','indices:data/write/bulk*','indices:data/read/*')})}}
        roles_mapping=@{fixture_rw=@{backend_roles=@('sdbp_fixture')}}
        audit=@{config=@{enabled=$false}}
        whitelist=@{config=@{enabled=$false;requests=@{}}}
        allowlist=@{config=@{enabled=$false;requests=@{}}}
    }
    foreach($key in $types.Keys) {
        $doc=@{_meta=@{type=$types[$key];config_version=2}}
        if($settings.ContainsKey($key)){$doc+=$settings[$key]}
        # JSON is a YAML subset. Retain no demo users, groups or mappings.
        $doc|ConvertTo-Json -Depth 12|Set-Content -LiteralPath "$realm\$key.yml" -Encoding utf8NoBOM
    }
    @(
        'plugins.security.ssl.transport.keystore_type: PKCS12',
        'plugins.security.ssl.transport.keystore_filepath: fixture.p12',
        'plugins.security.ssl.transport.keystore_password: ${SDBP_FIXTURE_TLS}',
        'plugins.security.ssl.transport.truststore_type: PKCS12',
        'plugins.security.ssl.transport.truststore_filepath: trust.p12',
        'plugins.security.ssl.transport.truststore_password: ${SDBP_FIXTURE_TLS}',
        'plugins.security.ssl.http.enabled: false',
        'plugins.security.allow_default_init_securityindex: true',
        'plugins.security.nodes_dn: ["CN=sdbp-local"]',
        'plugins.security.authcz.admin_dn: ["CN=unused-test-admin"]'
    )
}

function Get-SearchFixtureHash {
    param([string]$RunPath,[string]$JavaHome,[string]$Secret)
    $testRoot=(Resolve-Path "$PSScriptRoot\..\..\.orca\gpui-rc2").Path
    # Reuse password4j from the verified 2.19.3 distribution for isolated security realms.
    $passwordJar=(Get-Item "$PSScriptRoot\..\..\.orca\gpui-replacement\engines\os2\plugins\opensearch-security\password4j-*.jar").FullName
    $loggingJar=(Get-Item "$PSScriptRoot\..\..\.orca\gpui-replacement\engines\os2\plugins\opensearch-security\slf4j-api-*.jar").FullName
    @'
import com.password4j.BcryptFunction;
import com.password4j.types.Bcrypt;
class TestAccount {
    public static void main(String[] args) throws Exception {
        var source = new java.io.BufferedReader(new java.io.InputStreamReader(System.in));
        var password = source.readLine();
        if (!password.matches("[A-F0-9]{48}")) throw new IllegalStateException();
        var hash = BcryptFunction.getInstance(Bcrypt.A, 12).hash(password);
        System.out.print(hash.getResult());
    }
}
'@ | Set-Content -LiteralPath "$RunPath\TestAccount.java" -Encoding utf8NoBOM
    $digest=$Secret | & "$JavaHome\bin\java.exe" "-Djava.io.tmpdir=$RunPath\tmp" -cp "$passwordJar;$loggingJar" "$RunPath\TestAccount.java" 2>$null
    if($LASTEXITCODE -or $digest -notmatch '^\$2a\$12\$[a-zA-Z0-9./]{53}$'){throw 'Cannot initialize test account'}
    return $digest
}
