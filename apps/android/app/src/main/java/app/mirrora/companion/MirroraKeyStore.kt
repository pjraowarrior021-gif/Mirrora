package app.mirrora.companion

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.math.BigInteger
import java.net.Socket
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.Principal
import java.security.PrivateKey
import java.security.Signature
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import java.util.Calendar
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.net.ssl.KeyManager
import javax.net.ssl.SSLEngine
import javax.net.ssl.X509ExtendedKeyManager
import javax.security.auth.x500.X500Principal

/**
 * Manages the device's cryptographic identity and local encryption key inside Android Keystore.
 *
 * - Identity: ECDSA P-256 keypair with self-signed X.509 certificate (`CN=mirrora-link`),
 *   used for mutual TLS 1.3 authentication with MIRRORA Desktop.
 * - Storage key: AES-256-GCM secret key for encrypting clipboard history and paired peer metadata.
 *
 * Private keys never leave the Android Keystore. Zero third-party dependencies.
 */
object MirroraKeyStore {
    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val IDENTITY_ALIAS = "mirrora_link_identity_v1"
    private const val STORAGE_KEY_ALIAS = "mirrora_storage_key_v1"

    data class DeviceIdentityHandle(
        val certificate: X509Certificate,
        val fingerprintHex: String,
        val keyManagers: Array<KeyManager>,
        val autoUpgraded: Boolean = false,
    )

    @Synchronized
    fun getOrCreateIdentity(): DeviceIdentityHandle {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        var autoUpgraded = false
        if (!ks.containsAlias(IDENTITY_ALIAS)) {
            generateIdentityKeyPair()
            ks.load(null)
        }
        var cert = ks.getCertificate(IDENTITY_ALIAS) as? X509Certificate
        var privateKey = ks.getKey(IDENTITY_ALIAS, null) as? PrivateKey
        // Existing v1 keys created without KeyProperties.DIGEST_NONE fail TLS 1.3
        // CertificateVerify signing in Conscrypt (CryptoUpcalls -> NONEwithECDSA ->
        // Keystore Error::Km(INCOMPATIBLE_DIGEST)). Auto-upgrade once transparently.
        if (cert == null || privateKey == null || !supportsRawEcdsaSign(privateKey)) {
            if (ks.containsAlias(IDENTITY_ALIAS)) {
                ks.deleteEntry(IDENTITY_ALIAS)
                autoUpgraded = true
            }
            generateIdentityKeyPair()
            ks.load(null)
            cert = ks.getCertificate(IDENTITY_ALIAS) as X509Certificate
            privateKey = ks.getKey(IDENTITY_ALIAS, null) as PrivateKey
        }
        val chain = arrayOf(cert)
        val km = SingleIdentityKeyManager(IDENTITY_ALIAS, privateKey, chain)
        return DeviceIdentityHandle(
            certificate = cert,
            fingerprintHex = LinkProtocol.sha256Hex(cert.encoded),
            keyManagers = arrayOf(km),
            autoUpgraded = autoUpgraded,
        )
    }

    private fun supportsRawEcdsaSign(privateKey: PrivateKey): Boolean {
        return try {
            val sig = Signature.getInstance("NONEwithECDSA")
            sig.initSign(privateKey)
            // Probe with a dummy 32-byte digest because some KeyMint backends validate
            // digest authorization lazily on update/sign.
            sig.update(ByteArray(32))
            sig.sign().isNotEmpty()
        } catch (_: Exception) {
            false
        }
    }

    @Synchronized
    fun rotateIdentity(): DeviceIdentityHandle {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        if (ks.containsAlias(IDENTITY_ALIAS)) {
            ks.deleteEntry(IDENTITY_ALIAS)
        }
        generateIdentityKeyPair()
        ks.load(null)
        val cert = ks.getCertificate(IDENTITY_ALIAS) as X509Certificate
        val privateKey = ks.getKey(IDENTITY_ALIAS, null) as PrivateKey
        val chain = arrayOf(cert)
        val km = SingleIdentityKeyManager(IDENTITY_ALIAS, privateKey, chain)
        return DeviceIdentityHandle(
            certificate = cert,
            fingerprintHex = LinkProtocol.sha256Hex(cert.encoded),
            keyManagers = arrayOf(km),
        )
    }

    @Synchronized
    fun getOrCreateStorageKey(): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = ks.getKey(STORAGE_KEY_ALIAS, null) as? SecretKey
        if (existing != null) return existing

        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            STORAGE_KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setKeySize(256)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setRandomizedEncryptionRequired(false) // Nonce provided explicitly per message
            .build()
        generator.init(spec)
        return generator.generateKey()
    }

    private fun generateIdentityKeyPair() {
        val start = Calendar.getInstance()
        val end = Calendar.getInstance().apply { add(Calendar.YEAR, 10) }

        val kpg = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, ANDROID_KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            IDENTITY_ALIAS,
            KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY,
        )
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            // DIGEST_NONE is required for Android Keystore EC keys used in Conscrypt/BoringSSL
            // TLS 1.3 CertificateVerify signing (CryptoUpcalls invokes NONEwithECDSA with the
            // pre-computed transcript digest).
            .setDigests(
                KeyProperties.DIGEST_NONE,
                KeyProperties.DIGEST_SHA256,
                KeyProperties.DIGEST_SHA384,
            )
            .setCertificateSubject(X500Principal("CN=mirrora-link"))
            .setCertificateSerialNumber(BigInteger.valueOf(System.currentTimeMillis().coerceAtLeast(1L)))
            .setCertificateNotBefore(start.time)
            .setCertificateNotAfter(end.time)
            .build()
        kpg.initialize(spec)
        kpg.generateKeyPair()
    }

    private class SingleIdentityKeyManager(
        private val alias: String,
        private val privateKey: PrivateKey,
        private val chain: Array<X509Certificate>,
    ) : X509ExtendedKeyManager() {
        override fun getClientAliases(keyType: String?, issuers: Array<out Principal>?): Array<String> = arrayOf(alias)
        override fun chooseClientAlias(keyType: Array<out String>?, issuers: Array<out Principal>?, socket: Socket?): String = alias
        override fun chooseEngineClientAlias(keyType: Array<out String>?, issuers: Array<out Principal>?, engine: SSLEngine?): String = alias
        override fun getServerAliases(keyType: String?, issuers: Array<out Principal>?): Array<String> = arrayOf(alias)
        override fun chooseServerAlias(keyType: String?, issuers: Array<out Principal>?, socket: Socket?): String = alias
        override fun chooseEngineServerAlias(keyType: String?, issuers: Array<out Principal>?, engine: SSLEngine?): String = alias
        override fun getCertificateChain(requestedAlias: String?): Array<X509Certificate>? =
            if (requestedAlias == alias) chain else null
        override fun getPrivateKey(requestedAlias: String?): PrivateKey? =
            if (requestedAlias == alias) privateKey else null
    }
}
