package dev.arcpi.android

import android.content.Context
import dev.arcpi.kit.NoiseKeyPair
import java.util.Base64

data class PairedHostRecord(
    val hostPublicKey: String,
    val hostName: String,
    val addresses: List<String>,
    val deviceName: String,
)

class RemoteStore(context: Context) {
    private val prefs = context.getSharedPreferences("arcpi_remote_prefs", Context.MODE_PRIVATE)
    private val encoder = Base64.getUrlEncoder().withoutPadding()
    private val decoder = Base64.getUrlDecoder()

    fun loadOrCreateDeviceKeys(): NoiseKeyPair {
        val privB64 = prefs.getString(KEY_DEV_PRIV, null)
        val pubB64 = prefs.getString(KEY_DEV_PUB, null)
        if (!privB64.isNullOrBlank() && !pubB64.isNullOrBlank()) {
            return try {
                NoiseKeyPair(decoder.decode(privB64), decoder.decode(pubB64))
            } catch (_: IllegalArgumentException) {
                createAndSaveKeys()
            }
        }
        return createAndSaveKeys()
    }

    private fun createAndSaveKeys(): NoiseKeyPair {
        val kp = NoiseKeyPair.generate()
        prefs.edit()
            .putString(KEY_DEV_PRIV, encoder.encodeToString(kp.privateKey))
            .putString(KEY_DEV_PUB, encoder.encodeToString(kp.publicKey))
            .apply()
        return kp
    }

    fun loadPairedHost(): PairedHostRecord? {
        val pub = prefs.getString(KEY_HOST_PUB, null) ?: return null
        val name = prefs.getString(KEY_HOST_NAME, null) ?: "ArcPi"
        val addrsRaw = prefs.getString(KEY_HOST_ADDRS, null) ?: return null
        val addrs = addrsRaw.split('\n').map { it.trim() }.filter { it.isNotEmpty() }
        if (addrs.isEmpty()) return null
        val deviceName = prefs.getString(KEY_DEVICE_NAME, null) ?: "ArcPi Android"
        return PairedHostRecord(pub, name, addrs, deviceName)
    }

    fun savePairedHost(record: PairedHostRecord) {
        prefs.edit()
            .putString(KEY_HOST_PUB, record.hostPublicKey)
            .putString(KEY_HOST_NAME, record.hostName)
            .putString(KEY_HOST_ADDRS, record.addresses.joinToString("\n"))
            .putString(KEY_DEVICE_NAME, record.deviceName)
            .apply()
    }

    fun clearPairedHost() {
        prefs.edit()
            .remove(KEY_HOST_PUB)
            .remove(KEY_HOST_NAME)
            .remove(KEY_HOST_ADDRS)
            .remove(KEY_LAST_SEQ)
            .apply()
    }

    fun loadLastSeq(): Long = prefs.getLong(KEY_LAST_SEQ, 0L)

    fun saveLastSeq(seq: Long) {
        if (seq > loadLastSeq()) {
            prefs.edit().putLong(KEY_LAST_SEQ, seq).apply()
        }
    }

    private companion object {
        const val KEY_DEV_PRIV = "device_priv"
        const val KEY_DEV_PUB = "device_pub"
        const val KEY_HOST_PUB = "host_pub"
        const val KEY_HOST_NAME = "host_name"
        const val KEY_HOST_ADDRS = "host_addrs"
        const val KEY_DEVICE_NAME = "device_name"
        const val KEY_LAST_SEQ = "last_seq"
    }
}
