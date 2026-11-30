package pl.techkrzysiek.magicdab

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Bundle
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import org.json.JSONObject
import java.util.concurrent.Executors

/**
 * The phone's GPS as the receiver's position (Settings > Station > GPS: the
 * phone, crates/server/src/gps.rs): its fixes go to the server's
 * /desktop/location, a problem (no permission, location off) too. With the
 * app out of sight as well: the service is a location foreground service then
 * (RadioService.foreground).
 */
class PhoneLocation(private val context: Context) {
    companion object {
        /** A fix at most this often (the server moves the receiver every 15 s at most). */
        private const val EVERY_MS = 2000L

        /** The last known fix of the phone, if it is no older than this. */
        private const val FRESH_NS = 120_000_000_000L

        fun allowed(context: Context): Boolean = fine(context) ||
            context.checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

        private fun fine(context: Context): Boolean =
            context.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
    }

    private val manager = context.getSystemService(LocationManager::class.java)

    /** One request at a time, in order, off the main thread. */
    private val sender = Executors.newSingleThreadExecutor()
    private var running = false

    // (every method: Android 10 and older have no defaults for them)
    private val listener = object : LocationListener {
        override fun onLocationChanged(location: Location) = send(location)
        override fun onProviderEnabled(provider: String) = problem("")
        override fun onProviderDisabled(provider: String) = problem("phone_disabled")

        @Deprecated("Android 10 and older call it")
        override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) {
        }
    }

    /** The fixes start (again: a permission given meanwhile). */
    @SuppressLint("MissingPermission")
    fun start() {
        if (running) return
        if (!allowed(context)) {
            problem("phone_permission")
            return
        }
        // (only the approximate location allowed: the network's)
        val provider = if (fine(context)) LocationManager.GPS_PROVIDER else LocationManager.NETWORK_PROVIDER
        try {
            manager.requestLocationUpdates(provider, EVERY_MS, 0f, listener, Looper.getMainLooper())
        } catch (e: Exception) {
            Log.w(MagicDab.TAG, "location: $e")
            problem("phone_permission")
            return
        }
        running = true
        Log.i(MagicDab.TAG, "location: the phone's $provider for the receiver's position")
        problem(if (manager.isProviderEnabled(provider)) "" else "phone_disabled")
        try {
            manager.getLastKnownLocation(provider)?.takeIf { SystemClock.elapsedRealtimeNanos() - it.elapsedRealtimeNanos < FRESH_NS }?.let { send(it) }
        } catch (e: Exception) {
        }
    }

    fun stop() {
        if (!running) return
        running = false
        manager.removeUpdates(listener)
        Log.i(MagicDab.TAG, "location: off")
    }

    fun close() {
        stop()
        sender.shutdown()
    }

    private fun send(l: Location) {
        val fix = JSONObject().put("lat", l.latitude).put("lon", l.longitude)
        if (l.hasAccuracy()) fix.put("accuracy", l.accuracy.toDouble())
        post(fix)
    }

    /** "phone_permission", "phone_disabled" (web/src/views/GpsSettings.tsx), "": none. */
    private fun problem(what: String) = post(JSONObject().put("problem", what))

    private fun post(body: JSONObject) {
        if (sender.isShutdown) return
        sender.execute { MagicDab.local(context, "/desktop/location", body.toString()) }
    }
}
