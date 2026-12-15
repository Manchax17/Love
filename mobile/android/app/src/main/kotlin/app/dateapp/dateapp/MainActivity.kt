package app.dateapp.dateapp

import android.content.Context
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(
            flutterEngine.dartExecutor.binaryMessenger,
            "app.dateapp.dateapp/session_generation",
        ).setMethodCallHandler { call, result ->
            if (call.method != "read" && call.method != "advance") {
                result.notImplemented()
                return@setMethodCallHandler
            }

            // The default channel handler runs on the platform thread, so no
            // other read/advance can interleave with this synchronous commit.
            try {
                val prefs = getSharedPreferences("dateapp_session_generation", Context.MODE_PRIVATE)
                val floor = prefs.getLong("floor", 0L)
                check(floor >= 0)
                if (call.method == "read") {
                    check(call.arguments == null)
                    result.success(floor)
                } else {
                    val expected = when (val value = call.arguments) {
                        is Int -> value.toLong()
                        is Long -> value
                        else -> error("Invalid session generation")
                    }
                    check(expected == floor && floor < Long.MAX_VALUE)
                    val next = floor + 1
                    check(prefs.edit().putLong("floor", next).commit())
                    result.success(next)
                }
            } catch (_: RuntimeException) {
                result.error("generation_unavailable", null, null)
            }
        }
    }
}
