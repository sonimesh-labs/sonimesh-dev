package com.sonimesh.opusspike

import com.sonimesh.sender.pairing.PairingConnectTimeoutException
import java.io.IOException
import java.net.ConnectException

internal fun <T> connectPairedWithRetry(
    running: () -> Boolean,
    wait: (Long) -> Unit,
    onRetry: () -> Unit = {},
    connect: () -> T,
): T {
    repeat(6) { attempt ->
        check(running()) { "capture stopped before pairing" }
        try {
            return connect()
        } catch (error: IOException) {
            if (error !is ConnectException && error !is PairingConnectTimeoutException) throw error
            if (attempt == 5 || !running()) throw error
            onRetry()
            repeat(20) {
                check(running()) { "capture stopped before pairing" }
                wait(50)
            }
        }
    }
    error("unreachable")
}
