package com.sonimesh.sender.pairing

import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketAddress
import java.net.SocketTimeoutException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingSocketTest {
    @Test
    fun tcpConnectUsesTheRequestedBoundAndPropagatesTimeout() {
        var observedTimeout = 0
        val socket = object : Socket() {
            override fun connect(endpoint: SocketAddress, timeout: Int) {
                observedTimeout = timeout
                throw SocketTimeoutException("simulated unreachable listener")
            }
        }
        val address = InetSocketAddress("127.0.0.1", 1234)
        val error = assertThrows(PairingConnectTimeoutException::class.java) {
            connectPairingSocket(socket, address, 3_000)
        }
        assertTrue(error.cause is SocketTimeoutException)
        assertEquals(3_000, observedTimeout)
        assertThrows(IllegalArgumentException::class.java) { connectPairingSocket(socket, address, 0) }
        assertThrows(IllegalArgumentException::class.java) { connectPairingSocket(socket, address, 30_001) }
    }

    @Test
    fun stalled_control_read_times_out_and_restores_socket_timeout() {
        ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { server ->
            Socket("127.0.0.1", server.localPort).use { client ->
                server.accept().use {
                    assertThrows(SocketTimeoutException::class.java) {
                        withControlReadTimeout(client, 100) { client.inputStream.read() }
                    }
                    assertEquals(0, client.soTimeout)
                    assertEquals(7, withControlReadTimeout(client, 100) {
                        assertEquals(100, client.soTimeout)
                        7
                    })
                    assertEquals(0, client.soTimeout)
                    assertThrows(IllegalArgumentException::class.java) {
                        withControlReadTimeout(client, 0) { }
                    }
                    assertThrows(IllegalArgumentException::class.java) {
                        withControlReadTimeout(client, 30_001) { }
                    }
                }
            }
        }
    }

    @Test
    fun invalidInvitationClosesCallerSuppliedSocket() {
        val socket = Socket()
        try {
            PairingClient.connect(byteArrayOf(), socket)
            throw AssertionError("invalid invitation accepted")
        } catch (_: IllegalArgumentException) {
            assertTrue(socket.isClosed)
        }
    }
}
