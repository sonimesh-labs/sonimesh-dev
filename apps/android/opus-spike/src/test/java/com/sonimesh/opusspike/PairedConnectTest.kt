package com.sonimesh.opusspike

import com.sonimesh.sender.pairing.PairingConnectTimeoutException
import java.io.IOException
import java.net.ConnectException
import java.net.SocketTimeoutException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Test

class PairedConnectTest {
    @Test fun retriesTcpTimeoutButNotHandshakeTimeout() {
        var attempts = 0
        var waited = 0L
        val result = connectPairedWithRetry({ true }, { waited += it }) {
            if (++attempts == 1) throw PairingConnectTimeoutException(SocketTimeoutException())
            "connected"
        }
        assertEquals("connected", result)
        assertEquals(2, attempts)
        assertEquals(1_000L, waited)

        attempts = 0
        assertThrows(SocketTimeoutException::class.java) {
            connectPairedWithRetry({ true }, {}) { attempts++; throw SocketTimeoutException("handshake") }
        }
        assertEquals(1, attempts)
    }

    @Test fun tcpTimeoutRetriesStopAtTheExistingLimit() {
        var attempts = 0
        assertThrows(PairingConnectTimeoutException::class.java) {
            connectPairedWithRetry({ true }, {}) {
                attempts++
                throw PairingConnectTimeoutException(SocketTimeoutException())
            }
        }
        assertEquals(6, attempts)
    }

    @Test fun retriesRefusalAndReturnsTheConnection() {
        var attempts = 0
        var waited = 0L
        var notices = 0
        val connection = Any()
        val result = connectPairedWithRetry({ true }, { waited += it }, { notices++ }) {
            if (++attempts < 3) throw ConnectException("refused")
            connection
        }
        assertSame(connection, result)
        assertEquals(3, attempts)
        assertEquals(2_000L, waited)
        assertEquals(2, notices)
    }

    @Test fun refusalHasAFixedLimitAndOtherFailuresAreNotRetried() {
        var attempts = 0
        var waited = 0L
        assertThrows(ConnectException::class.java) {
            connectPairedWithRetry({ true }, { waited += it }) { attempts++; throw ConnectException() }
        }
        assertEquals(6, attempts)
        assertEquals(5_000L, waited)
        attempts = 0
        assertThrows(IOException::class.java) {
            connectPairedWithRetry({ true }, {}) { attempts++; throw IOException() }
        }
        assertEquals(1, attempts)
    }

    @Test fun stoppingDuringWaitPreventsAnotherAttempt() {
        var running = true
        var attempts = 0
        assertThrows(IllegalStateException::class.java) {
            connectPairedWithRetry({ running }, { running = false }) { attempts++; throw ConnectException() }
        }
        assertEquals(1, attempts)
    }
}
