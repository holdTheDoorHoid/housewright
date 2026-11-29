package app.housewright.reminders

import android.content.Context
import android.os.Build
import android.os.UserManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.security.KeyStore
import java.security.ProviderException
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The device-local key that seals this device's sync secrets in the
 * database (security review SH-1). 32 random bytes, wrapped by a
 * non-exportable AES-256-GCM key in AndroidKeyStore (StrongBox when the
 * phone has it) and kept in `noBackupFilesDir`: neither the wrapping key
 * nor the wrapped bytes go into a cloud backup, `adb backup` or a
 * phone-to-phone transfer. No user authentication is required, because
 * "Done" on a reminder must work while the phone is locked.
 *
 * This file decides nothing about what a missing or different key means;
 * the Rust core does. Its one rule: a new key is made only when this phone
 * definitely has none (no wrapped file, or a file whose Keystore key does
 * not exist). Any failure (the key store throwing, the storage not
 * unlocked yet) is reported as "not now", never as a new key, because a
 * new key makes the core treat this phone's own data as a copy from
 * elsewhere.
 */
object DeviceKey {
    private const val ALIAS = "housewright_device_key"
    private const val FILE = "housewright-device-key.bin"
    private const val IV_LEN = 12
    private const val TAG_BITS = 128

    /** The core has the key in this process. */
    @Volatile
    private var handed = false

    /**
     * Hand the key to the core, once per process. While it could not be
     * given, every call tries again (the next reminder, the next return to
     * the app).
     */
    @Synchronized
    fun ensure(ctx: Context) {
        if (handed) return
        val app = ctx.applicationContext
        val key: ByteArray? = try {
            load(app)
        } catch (e: Exception) {
            Log.w(Scheduler.TAG, "device key not available now: ${e.javaClass.simpleName}")
            null
        }
        val args = JSONObject()
        args.put("key", if (key != null) Base64.encodeToString(key, Base64.NO_WRAP) else JSONObject.NULL)
        key?.fill(0)
        val out = try {
            JSONObject(NativeCore.call(NativeCore.dbPath(app), "native_device_key", args.toString()))
        } catch (e: Exception) {
            Log.w(Scheduler.TAG, "could not hand the device key to the core: ${e.javaClass.simpleName}")
            return
        }
        if (key != null && out.has("ok")) handed = true
    }

    private fun load(ctx: Context): ByteArray? {
        // Before the first unlock the app's storage is not readable; a
        // missing file then means nothing.
        val um = ctx.getSystemService(Context.USER_SERVICE) as UserManager
        if (!um.isUserUnlocked) return null
        val dir = ctx.noBackupFilesDir
        val file = File(dir, FILE)
        val ks = KeyStore.getInstance("AndroidKeyStore")
        ks.load(null)
        val wrapping = ks.getKey(ALIAS, null) as SecretKey?
        if (file.exists() && wrapping != null) {
            // The usual case. A failure here is "not now"; it throws.
            return unwrap(wrapping, file.readBytes())
        }
        // No key on this phone: the first start, or a copy brought from
        // another phone (whose Keystore key never travels). A wrapped file
        // whose Keystore key is gone can never be opened again, so it is
        // replaced too.
        val w = wrapping ?: generate()
        val key = ByteArray(32)
        SecureRandom().nextBytes(key)
        val tmp = File(dir, "$FILE.tmp")
        FileOutputStream(tmp).use { o ->
            o.write(wrap(w, key))
            o.fd.sync()
        }
        if (!tmp.renameTo(file)) {
            tmp.delete()
            key.fill(0)
            throw IOException("could not save the device key")
        }
        return key
    }

    private fun generate(): SecretKey {
        fun spec(strongBox: Boolean): KeyGenParameterSpec {
            val b = KeyGenParameterSpec.Builder(
                ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true)
            if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                b.setIsStrongBoxBacked(true)
            }
            return b.build()
        }
        val g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            try {
                g.init(spec(true))
                return g.generateKey()
            } catch (e: ProviderException) {
                // No StrongBox on this phone (StrongBoxUnavailableException
                // is a ProviderException, and exists only from API 28): the
                // ordinary key store.
            }
        }
        g.init(spec(false))
        return g.generateKey()
    }

    /** `iv(12) || AES-GCM(key)`; the key store picks the IV. */
    private fun wrap(w: SecretKey, key: ByteArray): ByteArray {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, w)
        val iv = c.iv
        check(iv.size == IV_LEN) { "unexpected IV length" }
        return iv + c.doFinal(key)
    }

    private fun unwrap(w: SecretKey, blob: ByteArray): ByteArray {
        if (blob.size <= IV_LEN) throw IOException("the wrapped device key is damaged")
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, w, GCMParameterSpec(TAG_BITS, blob, 0, IV_LEN))
        val key = c.doFinal(blob, IV_LEN, blob.size - IV_LEN)
        if (key.size != 32) {
            key.fill(0)
            throw IOException("the wrapped device key is damaged")
        }
        return key
    }
}
