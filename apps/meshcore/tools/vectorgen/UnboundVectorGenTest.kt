// SPDX-License-Identifier: GPL-3.0-or-later
// Generador de vectores dorados para la capa de compatibilidad de Unbound OS
// (apps/meshcore). Se ejecuta SOBRE UNA COPIA de freedom-mesh; no modifica
// ningún archivo de la biblioteca de referencia: solo añade este test.

package com.neomambi.freedom.mesh.vectors

import com.neomambi.freedom.mesh.core.IncomingChatMessage
import com.neomambi.freedom.mesh.core.DeliveryAck
import com.neomambi.freedom.mesh.core.MeshService
import com.neomambi.freedom.mesh.core.MessageDeduplicator
import com.neomambi.freedom.mesh.core.PeerManager
import com.neomambi.freedom.mesh.core.RecentPacketStore
import com.neomambi.freedom.mesh.core.RelayPolicy
import com.neomambi.freedom.mesh.core.StoreAndForwardCache
import com.neomambi.freedom.mesh.crypto.KeyPair
import com.neomambi.freedom.mesh.crypto.PrimitivesProvider
import com.neomambi.freedom.mesh.crypto.noise.HandshakeState
import com.neomambi.freedom.mesh.crypto.noise.NoiseSession
import com.neomambi.freedom.mesh.crypto.noise.NoiseSessionManager
import com.neomambi.freedom.mesh.domain.PeerID
import com.neomambi.freedom.mesh.identity.ContactShareUrl
import com.neomambi.freedom.mesh.identity.DeviceIdentity
import com.neomambi.freedom.mesh.platform.InMemoryFileSystem
import com.neomambi.freedom.mesh.protocol.BinaryProtocol
import com.neomambi.freedom.mesh.protocol.BitchatPacket
import com.neomambi.freedom.mesh.protocol.FragmentManager
import com.neomambi.freedom.mesh.protocol.MessageType
import com.neomambi.freedom.mesh.protocol.PacketSigning
import com.neomambi.freedom.mesh.protocol.PayloadCompression
import com.neomambi.freedom.mesh.protocol.Tlv
import com.neomambi.freedom.mesh.protocol.TlvEntry
import com.neomambi.freedom.mesh.protocol.packets.AnnouncementPacket
import com.neomambi.freedom.mesh.protocol.packets.BitchatFilePacket
import com.neomambi.freedom.mesh.protocol.packets.NoisePayload
import com.neomambi.freedom.mesh.protocol.packets.PrivateMessagePacket
import com.neomambi.freedom.mesh.transport.InMemoryNet
import com.neomambi.freedom.mesh.transport.Transport
import com.neomambi.freedom.mesh.transport.TransportFrame
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals

private fun hex(b: ByteArray): String = b.joinToString("") { ((it.toInt() and 0xFF) + 0x100).toString(16).substring(1) }

/** Escritor JSON mínimo (solo lo que necesitan los vectores). */
private class Json {
    private val sb = StringBuilder()
    private val first = ArrayList<Boolean>()
    private fun sep() {
        if (first.isEmpty()) return
        if (first.last()) first[first.size - 1] = false else sb.append(",")
        sb.append("\n").append("  ".repeat(first.size))
    }
    fun obj(key: String? = null, block: Json.() -> Unit): Json {
        sep(); key?.let { sb.append(q(it)).append(": ") }
        sb.append("{"); first.add(true); block(); first.removeAt(first.size - 1)
        sb.append("\n").append("  ".repeat(first.size)).append("}")
        return this
    }
    fun arr(key: String? = null, block: Json.() -> Unit): Json {
        sep(); key?.let { sb.append(q(it)).append(": ") }
        sb.append("["); first.add(true); block(); first.removeAt(first.size - 1)
        sb.append("\n").append("  ".repeat(first.size)).append("]")
        return this
    }
    fun str(key: String?, v: String?) { sep(); key?.let { sb.append(q(it)).append(": ") }; sb.append(if (v == null) "null" else q(v)) }
    fun num(key: String?, v: Long) { sep(); key?.let { sb.append(q(it)).append(": ") }; sb.append(v) }
    fun bool(key: String?, v: Boolean) { sep(); key?.let { sb.append(q(it)).append(": ") }; sb.append(v) }
    fun bytes(key: String?, v: ByteArray?) = str(key, v?.let { hex(it) })
    override fun toString() = sb.toString() + "\n"
    private fun q(s: String): String {
        val o = StringBuilder("\"")
        for (c in s) {
            when {
                c == '"' -> o.append("\\\"")
                c == '\\' -> o.append("\\\\")
                c.code < 0x20 || c.code > 0x7E -> o.append("\\u").append((c.code + 0x10000).toString(16).substring(1))
                else -> o.append(c)
            }
        }
        return o.append("\"").toString()
    }
}

private fun seed(label: String): ByteArray = PrimitivesProvider.sha256("unbound-vectors/$label".encodeToByteArray())

/** Lee por reflexión la clave efímera de un HandshakeState (sin tocar la biblioteca). */
private fun ephemeralOf(hs: HandshakeState): ByteArray? {
    val f = HandshakeState::class.java.getDeclaredField("localEphemeral")
    f.isAccessible = true
    return (f.get(hs) as KeyPair?)?.privateKey
}

private fun ephemeralOfSession(session: NoiseSession?): ByteArray? {
    if (session == null) return null
    val f = NoiseSession::class.java.getDeclaredField("state")
    f.isAccessible = true
    val st = f.get(session) ?: return null
    val hf = st.javaClass.declaredFields.firstOrNull { it.name == "handshake" } ?: return null
    hf.isAccessible = true
    return ephemeralOf(hf.get(st) as HandshakeState)
}

/** Datos estructurales de un paquete para que el test Java compare campo a campo. */
private fun Json.packet(name: String, p: BitchatPacket, signer: ByteArray? = null, note: String? = null) {
    val wire = BinaryProtocol.encode(p)
    val decoded = BinaryProtocol.decode(wire)!!
    obj {
        str("name", name)
        note?.let { str("note", it) }
        bytes("wire", wire)
        num("version", decoded.version.toLong())
        num("type", (decoded.type.value.toInt() and 0xFF).toLong())
        num("ttl", (decoded.ttl.toInt() and 0xFF).toLong())
        num("timestamp", decoded.timestampMs)
        num("wire_flags", (wire[11].toInt() and 0xFF).toLong())
        bytes("sender", decoded.senderID.bytes)
        bytes("recipient", decoded.recipientID?.bytes)
        bytes("payload", decoded.payload)
        bytes("signature", decoded.signature)
        bool("compressed", (wire[11].toInt() and 0x04) != 0)
        bytes("packet_id", decoded.packetId())
        signer?.let { bytes("signing_preimage", PacketSigning.signingPreimage(decoded)) }
        signer?.let { bool("signature_valid", PacketSigning.verify(decoded, it)) }
    }
}

private class RecordingTransport(
    private val name: String,
    private val delegate: Transport,
    private val log: MutableList<Triple<String, ByteArray, ByteArray?>>,
    private val ephemeralProbe: () -> ByteArray?,
) : Transport {
    override val incoming: SharedFlow<TransportFrame> get() = delegate.incoming
    override val connectedLinks: StateFlow<Set<String>> get() = delegate.connectedLinks
    override suspend fun broadcast(bytes: ByteArray, excludeLinkId: String?) {
        val isHandshake = bytes.size > 1 && bytes[1] == MessageType.NOISE_HANDSHAKE.value
        log.add(Triple(name, bytes.copyOf(), if (isHandshake) ephemeralProbe() else null))
        delegate.broadcast(bytes, excludeLinkId)
    }
    override suspend fun sendTo(linkId: String, bytes: ByteArray): Boolean {
        log.add(Triple(name, bytes.copyOf(), null))
        return delegate.sendTo(linkId, bytes)
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class UnboundVectorGenTest {

    private val ts = 1_765_600_000_000L
    private val alice = DeviceIdentity(seed("alice/noise"), seed("alice/sign"))
    private val bob = DeviceIdentity(seed("bob/noise"), seed("bob/sign"))
    private val aliceNick = "José Martí"
    private val bobNick = "Bárbara Ñ 2.0"

    @Test
    fun generate() = runTest(UnconfinedTestDispatcher()) {
        val out = System.getenv("UNBOUND_VECTORS_OUT") ?: "build/neomambi-v2.json"
        val j = Json()
        val transcript = mutableListOf<Triple<String, ByteArray, ByteArray?>>()
        val received = mutableListOf<IncomingChatMessage>()
        val acks = mutableListOf<DeliveryAck>()

        // ---------- 1) Transcripción real de MeshService (dos nodos en memoria) ----------
        val net = InMemoryNet()
        val ta = net.createNode("A")
        val tb = net.createNode("B")
        net.wire("A", "B")
        var clock = ts
        val aliceKp = KeyPair(alice.noiseStaticPrivate, alice.noiseStaticPublic)
        val bobKp = KeyPair(bob.noiseStaticPrivate, bob.noiseStaticPublic)
        val aliceSessions = NoiseSessionManager { aliceKp }
        val bobSessions = NoiseSessionManager { bobKp }
        fun service(t: Transport, id: DeviceIdentity, nick: String, kp: KeyPair, sessions: NoiseSessionManager) = MeshService(
            transport = t,
            deduplicator = MessageDeduplicator(capacity = 256),
            recentPackets = RecentPacketStore(capacity = 64),
            peerManager = PeerManager(nowMs = { clock }),
            relayPolicy = RelayPolicy(),
            noiseSessions = sessions,
            fragmentManager = FragmentManager(now = { clock }),
            storeAndForward = StoreAndForwardCache(now = { clock }),
            fileSystem = InMemoryFileSystem(cachePath = "/c-$nick", documentsPath = "/d-$nick"),
            nowMs = { clock },
            scope = this,
            myPeerId = id.peerID,
            myNickname = { nick },
            myNoisePublicKey = id.noiseStaticPublic,
            mySigningPublicKey = id.signingPublic,
            mySigningPrivateSeed = { id.signingPrivateSeed },
            myNoiseStaticKeyPair = { kp },
            randomUuid = { "00000000000000000000000000000000" },
        )
        val sa = service(RecordingTransport("alice", ta, transcript) { ephemeralOfSession(aliceSessions.get(bob.peerID)) },
            alice, aliceNick, aliceKp, aliceSessions)
        val sb = service(RecordingTransport("bob", tb, transcript) { ephemeralOfSession(bobSessions.get(alice.peerID)) },
            bob, bobNick, bobKp, bobSessions)
        sa.start(periodicAnnounceMs = 0L, periodicGossipMs = 0L, periodicMaintenanceMs = 0L)
        sb.start(periodicAnnounceMs = 0L, periodicGossipMs = 0L, periodicMaintenanceMs = 0L)
        advanceUntilIdle()
        val jobB = launch { sb.incomingChat.collect { if (!it.isOwnEcho) received += it } }
        val jobA = launch { sa.deliveryAcks.collect { acks += it } }
        advanceUntilIdle()

        clock = ts + 1_000; sa.announceSelf(); advanceUntilIdle()
        clock = ts + 2_000; sb.announceSelf(); advanceUntilIdle()
        clock = ts + 3_000; sa.sendBroadcast("Hola a todos desde Centro Habana"); advanceUntilIdle()
        clock = ts + 4_000
        val pmId = "556e626f756e642d766563746f722d31"
        sa.sendPrivate(to = bob.peerID, content = "Hola, Bárbara. Mensaje privado de prueba.", messageId = pmId, originalTimestampMs = ts + 3_500)
        advanceUntilIdle()
        clock = ts + 5_000; sb.sendAck(alice.peerID, pmId, DeliveryAck.Kind.READ); advanceUntilIdle()
        clock = ts + 6_000
        val longText = buildString { repeat(40) { append("Línea $it: la malla sigue viva sin Internet. ") } }
        sa.sendPrivate(to = bob.peerID, content = longText, messageId = "556e626f756e642d766563746f722d32")
        advanceUntilIdle()
        clock = ts + 7_000; sb.announceLeave(); advanceUntilIdle()
        jobA.cancelAndJoin(); jobB.cancelAndJoin()
        sa.stop(); sb.stop()

        assertEquals(listOf(pmId, "556e626f756e642d766563746f722d32"), received.filter { it.isEncrypted }.map { it.messageId })
        assertEquals(true, acks.any { it.kind == DeliveryAck.Kind.DELIVERED && it.messageId == pmId })

        j.obj {
            str("generator", "UnboundVectorGenTest (copia de freedom-mesh 0.1.0, commit 57e8332cfb1ab9718e2fbc29e8f0c4e4affc6749)")
            str("license", "GPL-3.0-or-later (salida generada por freedom-mesh)")
            num("base_timestamp", ts)
            arr("identities") {
                for ((name, id, nick) in listOf(Triple("alice", alice, aliceNick), Triple("bob", bob, bobNick))) {
                    obj {
                        str("name", name)
                        str("nickname", nick)
                        bytes("noise_private", id.noiseStaticPrivate)
                        bytes("noise_public", id.noiseStaticPublic)
                        bytes("signing_seed", id.signingPrivateSeed)
                        bytes("signing_public", id.signingPublic)
                        bytes("peer_id", id.peerID.bytes)
                        str("fingerprint", id.fingerprint)
                        str("contact_url", ContactShareUrl(id.peerID.toHex(), id.fingerprint, nick, hex(id.noiseStaticPublic), hex(id.signingPublic)).encode())
                    }
                }
            }
            // ---------- Paquetes sueltos construidos con la API de bajo nivel ----------
            arr("packets") {
                val ann = AnnouncementPacket(aliceNick, alice.noiseStaticPublic, alice.signingPublic, capabilities = AnnouncementPacket.CAP_SIGNED_PUBLIC)
                packet("announce_signed", PacketSigning.sign(BitchatPacket.broadcast(MessageType.ANNOUNCE, alice.peerID, ann.encode(), timestampMs = ts), alice.signingPrivateSeed), alice.signingPublic)
                val longNick = "ñ".repeat(150) // 300 bytes UTF-8: TLV-8 partido y payload comprimido
                val annLong = AnnouncementPacket(longNick, bob.noiseStaticPublic, bob.signingPublic, capabilities = AnnouncementPacket.CAP_SIGNED_PUBLIC)
                packet("announce_long_nickname_compressed", PacketSigning.sign(BitchatPacket.broadcast(MessageType.ANNOUNCE, bob.peerID, annLong.encode(), timestampMs = ts + 1), bob.signingPrivateSeed), bob.signingPublic)
                val annNoCaps = AnnouncementPacket("x", bob.noiseStaticPublic, bob.signingPublic)
                packet("announce_no_capabilities", PacketSigning.sign(BitchatPacket.broadcast(MessageType.ANNOUNCE, bob.peerID, annNoCaps.encode(), timestampMs = ts + 2), bob.signingPrivateSeed), bob.signingPublic)
                packet("leave_signed", PacketSigning.sign(BitchatPacket.broadcast(MessageType.LEAVE, alice.peerID, ByteArray(0), timestampMs = ts + 3), alice.signingPrivateSeed), alice.signingPublic)
                packet("message_broadcast_signed", PacketSigning.sign(BitchatPacket.broadcast(MessageType.MESSAGE, alice.peerID, "Hola desde La Habana".encodeToByteArray(), timestampMs = ts + 4), alice.signingPrivateSeed), alice.signingPublic)
                val big = buildString { repeat(30) { append("Mensaje público repetido número $it. ") } }
                packet("message_broadcast_compressed_signed", PacketSigning.sign(BitchatPacket.broadcast(MessageType.MESSAGE, alice.peerID, big.encodeToByteArray(), timestampMs = ts + 5), alice.signingPrivateSeed), alice.signingPublic)
                packet("message_directed_unsigned_ttl3", BitchatPacket.directed(MessageType.MESSAGE, alice.peerID, bob.peerID, "privado sin cifrar".encodeToByteArray(), ttl = 3, timestampMs = ts + 6))
                packet("message_v1_signed", PacketSigning.sign(BitchatPacket(version = 1, type = MessageType.MESSAGE, ttl = 7, timestampMs = ts + 7, flags = 0, senderID = alice.peerID, payload = "cabecera v1".encodeToByteArray()), alice.signingPrivateSeed), alice.signingPublic)
                packet("message_v1_unsigned_ttl15", BitchatPacket(version = 1, type = MessageType.MESSAGE, ttl = 15, timestampMs = ts + 8, flags = 0, senderID = bob.peerID, payload = "v1".encodeToByteArray()))
                val file = BitchatFilePacket("nota.txt", "text/plain", 5, "hola\n".encodeToByteArray(), "66696c652d6d6573736167652d696431")
                packet("file_transfer_broadcast_signed", PacketSigning.sign(BitchatPacket.broadcast(MessageType.FILE_TRANSFER, alice.peerID, file.encode(), timestampMs = ts + 9), alice.signingPrivateSeed), alice.signingPublic)
                packet("request_sync_ttl0", BitchatPacket.broadcast(MessageType.REQUEST_SYNC, bob.peerID, byteArrayOf(19, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0), ttl = 0, timestampMs = ts + 10))
            }
            // ---------- Fragmentación ----------
            run {
                var x = seed("fragment/content")
                val content = ByteArray(900).also { b -> for (i in b.indices) { if (i % 32 == 0) x = PrimitivesProvider.sha256(x); b[i] = x[i % 32] } }
                val file = BitchatFilePacket("foto.bin", "application/octet-stream", content.size.toLong(), content)
                val original = PacketSigning.sign(BitchatPacket.broadcast(MessageType.FILE_TRANSFER, alice.peerID, file.encode(), timestampMs = ts + 20), alice.signingPrivateSeed)
                val frags = FragmentManager(now = { ts }).fragment(original)
                obj("fragmentation") {
                    bytes("original_wire", BinaryProtocol.encode(original))
                    bytes("fragment_id", frags.first().fragmentID)
                    arr("fragments") {
                        for (f in frags) {
                            val fp = BitchatPacket.broadcast(MessageType.FRAGMENT, alice.peerID, f.encode(), ttl = original.ttl, timestampMs = original.timestampMs)
                            packet("fragment_${f.index}_of_${f.total}", fp)
                        }
                    }
                }
            }
            // ---------- TLV y compresión aislados ----------
            obj("tlv8_split") {
                val v = ByteArray(300) { it.toByte() }
                bytes("value", v)
                num("type", 1)
                bytes("encoded", Tlv.encode8(listOf(TlvEntry(1, v), TlvEntry(2, byteArrayOf()), TlvEntry(3, byteArrayOf(9)))))
            }
            obj("compression") {
                val p = buildString { repeat(20) { append("compresión DEFLATE sin envoltura $it; ") } }.encodeToByteArray()
                bytes("input", p)
                val (c, did) = PayloadCompression.maybeCompress(p)
                bool("compressed", did)
                bytes("output", c)
            }
            // ---------- Noise XX de bajo nivel (HandshakeState) ----------
            obj("noise_xx") {
                str("protocol", HandshakeState.PROTOCOL_NAME)
                val hi = HandshakeState.initiator(aliceKp)
                val hr = HandshakeState.responder(bobKp)
                val m1 = hi.writeMessage(ByteArray(0))
                val eI = ephemeralOf(hi)!!
                hr.readMessage(m1.message)
                val m2 = hr.writeMessage(ByteArray(0))
                val eR = ephemeralOf(hr)!!
                hi.readMessage(m2.message)
                val m3 = hi.writeMessage(ByteArray(0))
                val r3 = hr.readMessage(m3.message)
                bytes("initiator_static", alice.noiseStaticPrivate)
                bytes("initiator_ephemeral", eI)
                bytes("responder_static", bob.noiseStaticPrivate)
                bytes("responder_ephemeral", eR)
                bytes("msg1", m1.message)
                bytes("msg2", m2.message)
                bytes("msg3", m3.message)
                bytes("handshake_hash", m3.handshakeHash)
                val iSend = m3.transport!!.sendCipher
                val rSend = r3.transport!!.sendCipher
                val pm = NoisePayload(NoisePayload.Type.PRIVATE_MESSAGE, PrivateMessagePacket("0123456789abcdef0123456789abcdef", "¡Hola Bárbara!", ts + 30).encode()).encode()
                val longPm = NoisePayload(NoisePayload.Type.PRIVATE_MESSAGE, PrivateMessagePacket("fedcba9876543210fedcba9876543210", "x".repeat(600)).encode()).encode()
                val delivered = NoisePayload(NoisePayload.Type.DELIVERED, "0123456789abcdef0123456789abcdef".encodeToByteArray()).encode()
                val read = NoisePayload(NoisePayload.Type.READ_RECEIPT, "0123456789abcdef0123456789abcdef".encodeToByteArray()).encode()
                val fileInner = NoisePayload(NoisePayload.Type.FILE_TRANSFER, BitchatFilePacket("a.txt", "text/plain", 2, "ok".encodeToByteArray(), "aa".repeat(16)).encode()).encode()
                arr("transport") {
                    for ((dir, plain) in listOf("i2r" to pm, "r2i" to delivered, "r2i" to read, "i2r" to longPm, "i2r" to fileInner)) {
                        val ct = if (dir == "i2r") iSend.encryptWithAd(ByteArray(0), plain) else rSend.encryptWithAd(ByteArray(0), plain)
                        obj { str("dir", dir); bytes("plaintext", plain); bytes("ciphertext", ct) }
                    }
                }
                arr("handshake_packets") {
                    packet("noise_handshake_msg1", BitchatPacket.directed(MessageType.NOISE_HANDSHAKE, alice.peerID, bob.peerID, m1.message, timestampMs = ts + 40))
                    packet("noise_handshake_msg2", BitchatPacket.directed(MessageType.NOISE_HANDSHAKE, bob.peerID, alice.peerID, m2.message, timestampMs = ts + 41))
                    packet("noise_handshake_msg3", BitchatPacket.directed(MessageType.NOISE_HANDSHAKE, alice.peerID, bob.peerID, m3.message, timestampMs = ts + 42))
                }
            }
            // ---------- Transcripción de MeshService ----------
            obj("meshservice_transcript") {
                str("note", "Tramas emitidas por dos MeshService reales (A=alice, B=bob) sobre InMemoryNet, en orden de emisión.")
                bytes("private_message_id", pmId.encodeToByteArray())
                arr("frames") {
                    for ((from, bytes, eph) in transcript) {
                        obj {
                            str("from", from)
                            bytes("wire", bytes)
                            if (eph != null) bytes("sender_ephemeral_private", eph)
                        }
                    }
                }
            }
        }
        File(out).writeText(j.toString())
    }
}
