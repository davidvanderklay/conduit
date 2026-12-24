package media.conduit.mobile.account

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.convert
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.usePinned
import platform.CoreCrypto.CCKeyDerivationPBKDF
import platform.CoreCrypto.kCCPBKDF2
import platform.CoreCrypto.kCCPRFHmacAlgSHA256

@OptIn(ExperimentalForeignApi::class)
internal actual fun pbkdf2Sha256(password: String, salt: ByteArray, iterations: Int): ByteArray {
    val key = ByteArray(32)
    val status = salt.usePinned { pinnedSalt ->
        key.usePinned { pinnedKey ->
            CCKeyDerivationPBKDF(
                kCCPBKDF2.convert(),
                password,
                password.encodeToByteArray().size.convert(),
                pinnedSalt.addressOf(0).reinterpret(),
                salt.size.convert(),
                kCCPRFHmacAlgSHA256.convert(),
                iterations.convert(),
                pinnedKey.addressOf(0).reinterpret(),
                key.size.convert(),
            )
        }
    }
    check(status == 0) { "Could not derive a key" }
    return key
}
